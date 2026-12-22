//! A Grbl_ESP32 controller simulated in software, for use without hardware: `device/simulator.py`.
//!
//! What matters for a sender is as on the board: the 127-byte receive buffer (bytes beyond it are lost), a planner of
//! 15 blocks, one "ok" per line terminator (so CRLF earns two), real-time bytes, alarms and soft reset. Time comes
//! from a clock that is given, and nothing waits here: the port around the board does the waiting.

use std::collections::{HashMap, VecDeque};

use vecscribe_machine::numbers::general;
use vecscribe_text::is_space;

/// `$$` of a real Grbl_ESP32 plotter, in its order.
const SETTINGS: &[(u32, &str)] = &[
    (0, "3"),
    (1, "25"),
    (2, "0"),
    (3, "7"),
    (4, "0"),
    (5, "1"),
    (6, "1"),
    (10, "1"),
    (11, "0.010"),
    (12, "0.002"),
    (13, "0"),
    (20, "0"),
    (21, "0"),
    (22, "0"),
    (23, "7"),
    (24, "200.000"),
    (25, "2000.000"),
    (26, "250"),
    (27, "1.000"),
    (30, "25"),
    (31, "0"),
    (32, "0"),
    (100, "80.000"),
    (101, "80.000"),
    (102, "100.000"),
    (110, "5000.000"),
    (111, "5000.000"),
    (112, "8000.000"),
    (120, "3000.000"),
    (121, "3000.000"),
    (122, "8000.000"),
    (130, "300.000"),
    (131, "300.000"),
    (132, "300.000"),
];

const RX_SIZE: usize = 127;
const PLANNER_BLOCKS: usize = 15;
/// What the board says when it starts.
pub const BANNER: &str = "Grbl 1.3a ['$' for help]";

/// One planned motion.
#[derive(Debug, Clone)]
struct Block {
    target: [f64; 3],
    left: f64,
}

/// A letter and its number in a line of G-code, as `_WORD` finds them.
type Word = (char, String);

/// The words of a line: `([A-Z])([-+]?(?:\d+\.?\d*|\.\d+))`.
fn words(line: &str) -> Vec<Word> {
    let s: Vec<char> = line.chars().collect();
    let digit = |k: usize| s.get(k).is_some_and(char::is_ascii_digit);
    let mut out = Vec::new();
    let mut i = 0;
    while i < s.len() {
        if s[i].is_ascii_uppercase() {
            let mut j = i + 1;
            if s.get(j).is_some_and(|c| *c == '+' || *c == '-') {
                j += 1;
            }
            let start = j;
            if digit(j) {
                while digit(j) {
                    j += 1;
                }
                if s.get(j) == Some(&'.') {
                    j += 1;
                    while digit(j) {
                        j += 1;
                    }
                }
            } else if s.get(j) == Some(&'.') && digit(j + 1) {
                j += 1;
                while digit(j) {
                    j += 1;
                }
            }
            if j > start {
                out.push((s[i], s[i + 1..j].iter().collect()));
                i = j;
                continue;
            }
        }
        i += 1;
    }
    out
}

fn number(text: &str) -> f64 {
    text.parse().unwrap_or(f64::NAN)
}

/// `int(value)` of Python for a number of the board.
fn whole(value: f64) -> i64 {
    value.trunc() as i64
}

/// The line as Grbl reads it: without comments and spaces, in capitals.
fn cleaned(raw: &str) -> String {
    let s: Vec<char> = raw.chars().collect();
    let mut kept = String::new();
    let mut i = 0;
    while i < s.len() {
        if s[i] == '('
            && let Some(close) = s[i..].iter().position(|c| *c == ')')
        {
            i += close + 1;
            continue;
        }
        if s[i] == ';' {
            break;
        }
        kept.push(s[i]);
        i += 1;
    }
    kept.chars().filter(|c| !is_space(*c)).collect::<String>().to_uppercase()
}

/// The simulated board.
pub struct Simulator {
    /// None runs motion instantly; N runs it N times faster than real time.
    pub speed: Option<f64>,
    clock: Box<dyn Fn() -> f64 + Send>,
    out: Vec<u8>,
    rx: Vec<u8>,
    /// Of the line; a shorter one leaves the end of the one before.
    buffer: Vec<char>,
    planner: VecDeque<Block>,
    last_tick: f64,
    held: bool,
    dwell_until: Option<f64>,
    alarm: bool,
    jogging: bool,
    /// The lines it executed, as it read them.
    pub received_lines: Vec<String>,
    /// Bytes that did not fit into its buffer.
    pub lost_bytes: usize,
    /// The fullest its buffer has been.
    pub max_rx_used: usize,
    /// x, y, z, s after each motion.
    pub trace: Vec<(f64, f64, f64, i64)>,
    /// A line, and the reply it gets instead of being executed.
    pub fail_on: HashMap<String, String>,
    /// Stops answering, like a pulled cable.
    pub silent: bool,
    /// `$$`, in its order.
    pub settings: Vec<(u32, String)>,
    /// Whether the motors hold their place.
    pub motors_on: bool,
    motion: i64,
    absolute: bool,
    feed: f64,
    s: i64,
    spindle: bool,
    g92: [f64; 3],
    /// Where the carriage is, in machine coordinates.
    pub mpos: [f64; 3],
    /// The work offset, kept in flash.
    pub g54: [f64; 3],
}

impl Simulator {
    /// A board at rest; `clock` gives the time in seconds.
    pub fn new(speed: Option<f64>, clock: Box<dyn Fn() -> f64 + Send>) -> Self {
        let now = clock();
        Self {
            speed,
            clock,
            out: Vec::new(),
            rx: Vec::new(),
            buffer: Vec::new(),
            planner: VecDeque::new(),
            last_tick: now,
            held: false,
            dwell_until: None,
            alarm: false,
            jogging: false,
            received_lines: Vec::new(),
            lost_bytes: 0,
            max_rx_used: 0,
            trace: Vec::new(),
            fail_on: HashMap::new(),
            silent: false,
            settings: SETTINGS.iter().map(|(k, v)| (*k, (*v).to_owned())).collect(),
            motors_on: false,
            motion: 0,
            absolute: true,
            feed: 0.0,
            s: 0,
            spindle: false,
            g92: [0.0; 3],
            mpos: [0.0; 3],
            g54: [0.0, -397.3, 0.0],
        }
    }

    // -- the serial port ----------------------------------------------------- //

    /// Bytes from the computer.
    pub fn write(&mut self, data: &[u8]) -> usize {
        for &byte in data {
            self.receive(byte);
        }
        data.len()
    }

    /// Up to `size` bytes for the computer; nothing when it has nothing to say.
    pub fn read(&mut self, size: usize) -> Vec<u8> {
        self.tick();
        self.run_buffer();
        let n = size.min(self.out.len());
        let out: Vec<u8> = self.out.drain(..n).collect();
        if self.silent { Vec::new() } else { out }
    }

    // -- receiving ----------------------------------------------------------- //

    fn receive(&mut self, byte: u8) {
        match byte {
            b'?' => {
                self.tick();
                let status = self.status();
                self.reply(&status);
            }
            b'!' => {
                self.tick();
                self.held = !self.alarm; // Grbl 1.1 holds even when idle
            }
            b'~' => {
                self.tick();
                self.held = false;
            }
            0x18 => self.soft_reset(),
            _ if self.rx.len() >= RX_SIZE => self.lost_bytes += 1,
            _ => {
                self.rx.push(byte);
                self.max_rx_used = self.max_rx_used.max(self.rx.len());
            }
        }
    }

    /// Parses buffered lines until something has to wait.
    fn run_buffer(&mut self) {
        while self.dwell_until.is_none() && !self.held {
            let Some(cut) = self.rx.iter().position(|b| *b == b'\n' || *b == b'\r') else { return };
            if self.planner.len() >= PLANNER_BLOCKS {
                return;
            }
            let raw: String = self.rx[..cut].iter().map(|&b| if b < 0x80 { char::from(b) } else { '\u{fffd}' }).collect();
            let mut line = cleaned(&raw);
            if !raw.starts_with('$') {
                line = line.replace(')', ""); // a bracket that closes nothing is skipped
            }
            if (line.starts_with("G4") || line == "M0") && !self.planner.is_empty() {
                return; // a dwell and a stop first drain the planner
            }
            self.rx.drain(..=cut);
            let raw_chars: Vec<char> = raw.chars().collect();
            let rest: Vec<char> = self.buffer.iter().skip(raw_chars.len() + 1).copied().collect();
            self.buffer = raw_chars.iter().copied().chain(std::iter::once('\0')).chain(rest).collect();
            if line.starts_with('$') && !raw.starts_with('$') {
                // taken for a jog, whose words are looked for after "$J=": in what an earlier line left there
                let line_chars: Vec<char> = line.chars().collect();
                let joined: Vec<char> = line_chars
                    .iter()
                    .copied()
                    .chain(std::iter::once('\0'))
                    .chain(self.buffer.iter().skip(line_chars.len() + 1).copied())
                    .collect();
                let left: String = joined.iter().skip(3).take_while(|c| **c != '\0').collect();
                line = format!("$J={left}");
            }
            if !line.is_empty() {
                self.received_lines.push(line.clone());
            }
            self.execute(&line);
        }
    }

    // -- executing ----------------------------------------------------------- //

    fn execute(&mut self, line: &str) {
        if let Some(reply) = self.fail_on.get(line).cloned() {
            if reply.starts_with("ALARM") {
                self.alarm = true;
                self.planner.clear();
            }
            return self.reply(&reply);
        }
        if line.is_empty() {
            return self.reply("ok");
        }
        if line.starts_with('$') {
            return self.system(line);
        }
        if self.alarm || self.jogging {
            return self.reply("error:9");
        }
        let found = words(line);
        if found.iter().map(|(a, n)| format!("{a}{n}")).collect::<String>() != line {
            return self.reply("error:2");
        }
        let gs: Vec<f64> = found.iter().filter(|(a, _)| *a == 'G').map(|(_, n)| number(n)).collect();
        let ms: Vec<f64> = found.iter().filter(|(a, _)| *a == 'M').map(|(_, n)| number(n)).collect();
        let mut v: Vec<(char, f64)> = Vec::new();
        for (a, n) in found.iter().filter(|(a, _)| *a != 'G' && *a != 'M') {
            match v.iter_mut().find(|(k, _)| k == a) {
                Some(entry) => entry.1 = number(n),
                None => v.push((*a, number(n))),
            }
        }
        let known = [0.0, 1.0, 4.0, 10.0, 17.0, 21.0, 54.0, 90.0, 91.0, 92.0, 92.1, 94.0];
        if gs.iter().any(|g| !known.contains(g)) {
            return self.reply("error:20");
        }
        let get = |v: &[(char, f64)], k: char| v.iter().find(|(a, _)| *a == k).map(|(_, n)| *n);
        if ms.contains(&0.0) {
            self.held = true; // the "ok" comes at once here, and nothing after it is read before a `~`
        }
        self.modal(&gs, &ms, &v);
        if gs.contains(&4.0) {
            if let Some(speed) = self.speed {
                self.dwell_until = Some((self.clock)() + get(&v, 'P').unwrap_or(0.0) / speed);
                return;
            }
            return self.reply("ok");
        }
        if gs.contains(&10.0) {
            return self.offsets(&v);
        }
        if gs.contains(&92.1) {
            self.g92 = [0.0; 3];
        } else if gs.contains(&92.0) {
            let planned = self.planned();
            for (i, a) in ['X', 'Y', 'Z'].into_iter().enumerate() {
                if let Some(value) = get(&v, a) {
                    self.g92[i] = planned[i] - self.g54[i] - value;
                }
            }
        } else if v.iter().any(|(a, _)| matches!(a, 'X' | 'Y' | 'Z')) {
            self.motion_to(&v);
        }
        self.reply("ok");
    }

    fn modal(&mut self, gs: &[f64], ms: &[f64], v: &[(char, f64)]) {
        for &g in gs {
            if g == 0.0 || g == 1.0 {
                self.motion = whole(g);
            } else if g == 90.0 || g == 91.0 {
                self.absolute = g == 90.0;
            }
        }
        if let Some(f) = v.iter().find(|(a, _)| *a == 'F') {
            self.feed = f.1;
        }
        if let Some(s) = v.iter().find(|(a, _)| *a == 'S') {
            self.s = whole(s.1);
        }
        for &m in ms {
            if m == 3.0 || m == 5.0 {
                self.spindle = m == 3.0;
            }
        }
    }

    fn planned(&self) -> [f64; 3] {
        self.planner.back().map_or(self.mpos, |b| b.target)
    }

    fn motion_to(&mut self, v: &[(char, f64)]) {
        let start = self.planned();
        let mut target = start;
        for (i, a) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            if let Some(&(_, value)) = v.iter().find(|(k, _)| *k == a) {
                let offset = self.g54[i] + self.g92[i];
                target[i] = if self.absolute { value + offset } else { start[i] + value };
            }
        }
        let feed = if self.motion == 1 { self.feed } else { 5000.0 };
        let length = dist(&start, &target);
        let seconds = length / feed.max(1.0) * 60.0;
        let work: Vec<f64> = (0..3).map(|i| target[i] - self.g54[i] - self.g92[i]).collect();
        self.motors_on = true;
        self.trace.push((work[0], work[1], work[2], if self.spindle { self.s } else { 0 }));
        if self.speed.is_none() {
            self.mpos = target;
            self.come_to_rest();
        } else {
            self.planner.push_back(Block { target, left: seconds });
        }
    }

    fn offsets(&mut self, v: &[(char, f64)]) {
        let l2 = v.iter().find(|(a, _)| *a == 'L').is_some_and(|(_, n)| *n == 2.0);
        let planned = self.planned();
        for (i, a) in ['X', 'Y', 'Z'].into_iter().enumerate() {
            if let Some(&(_, value)) = v.iter().find(|(k, _)| *k == a) {
                self.g54[i] = if l2 { value } else { planned[i] - value - self.g92[i] };
            }
        }
        self.reply("ok");
    }

    fn setting(&self, number: u32) -> Option<&str> {
        self.settings.iter().find(|(k, _)| *k == number).map(|(_, v)| v.as_str())
    }

    fn system(&mut self, line: &str) {
        if let Some(rest) = line.strip_prefix("$J=") {
            if self.alarm {
                return self.reply("error:9");
            }
            if words(rest).iter().map(|(a, n)| format!("{a}{n}")).collect::<String>() != rest {
                return self.reply("error:2");
            }
            let mut found: Vec<(char, String)> = Vec::new();
            for (a, n) in words(&rest.replace("G21", "").replace("G91", "")) {
                match found.iter_mut().find(|(k, _)| *k == a) {
                    Some(entry) => entry.1 = n,
                    None => found.push((a, n)),
                }
            }
            if !found.iter().any(|(a, _)| matches!(a, 'X' | 'Y' | 'Z')) {
                return self.reply("error:16");
            }
            let (absolute, feed, motion) = (self.absolute, self.feed, self.motion);
            self.motion = 1;
            self.absolute = false;
            self.feed = found.iter().find(|(a, _)| *a == 'F').map_or(1000.0, |(_, n)| number(n));
            let axes: Vec<(char, f64)> =
                found.iter().filter(|(a, _)| matches!(a, 'X' | 'Y' | 'Z')).map(|(a, n)| (*a, number(n))).collect();
            self.motion_to(&axes);
            (self.absolute, self.feed, self.motion) = (absolute, feed, motion);
            self.jogging = !self.planner.is_empty();
        } else if let Some((setting, value)) = setting_line(line) {
            if !self.planner.is_empty() || self.held {
                return self.reply("error:8");
            }
            match self.settings.iter_mut().find(|(k, _)| *k == setting) {
                Some(entry) => entry.1 = value,
                None => self.settings.push((setting, value)),
            }
        } else if line == "$$" {
            for (k, value) in self.settings.clone() {
                self.reply(&format!("${k}={value}"));
            }
        } else if line == "$#" {
            let vec = |p: [f64; 3]| p.iter().map(|c| format!("{c:.3}")).collect::<Vec<_>>().join(",");
            let (g54, g92) = (vec(self.g54), vec(self.g92));
            self.reply(&format!("[G54:{g54}]"));
            self.reply(&format!("[G92:{g92}]"));
        } else if line == "$G" {
            let state = format!(
                "[GC:G{} G54 G17 G21 G{} G94 M{} M9 T0 F{} S{}]",
                self.motion,
                if self.absolute { 90 } else { 91 },
                if self.spindle { 3 } else { 5 },
                general(self.feed),
                self.s
            );
            self.reply(&state);
        } else if line == "$I" {
            self.reply("[VER:1.3a.20221114:]");
            self.reply("[OPT:MPHB]");
        } else if line == "$X" {
            self.alarm = false;
            self.reply("[MSG:Caution: Unlocked]");
        } else if line == "$H" {
            return self.reply("error:5");
        }
        self.reply("ok");
    }

    /// Only here the board looks at $1; a new value does nothing by itself.
    fn come_to_rest(&mut self) {
        if self.planner.is_empty() && self.setting(1) != Some("255") {
            self.motors_on = false;
        }
    }

    fn soft_reset(&mut self) {
        self.tick();
        let moving = !self.planner.is_empty() && !self.held;
        self.rx.clear();
        self.planner.clear();
        self.come_to_rest();
        self.dwell_until = None;
        self.held = false;
        self.jogging = false;
        self.reset_state();
        self.reply("");
        self.reply(BANNER);
        if moving {
            self.alarm = true;
            self.reply("ALARM:3");
        }
    }

    fn reset_state(&mut self) {
        (self.motion, self.absolute, self.feed) = (0, true, 0.0);
        (self.s, self.spindle) = (0, false);
        self.g92 = [0.0; 3];
    }

    // -- time ---------------------------------------------------------------- //

    fn tick(&mut self) {
        let now = (self.clock)();
        let mut elapsed = (now - self.last_tick) * self.speed.unwrap_or(0.0);
        self.last_tick = now;
        if self.held {
            if let (Some(until), Some(speed)) = (self.dwell_until.as_mut(), self.speed)
                && speed != 0.0
            {
                *until += elapsed / speed;
            }
            return;
        }
        if self.dwell_until.is_some_and(|until| now >= until) {
            self.dwell_until = None;
            self.reply("ok");
        }
        let ran = !self.planner.is_empty();
        while elapsed > 0.0 {
            let Some(block) = self.planner.front_mut() else { break };
            let used = elapsed.min(block.left);
            let fraction = if block.left > 0.0 { used / block.left } else { 1.0 };
            for (p, t) in self.mpos.iter_mut().zip(block.target) {
                *p += (t - *p) * fraction;
            }
            block.left -= used;
            elapsed -= used;
            if block.left <= 1e-9 {
                self.mpos = block.target;
                self.planner.pop_front();
            } else {
                break;
            }
        }
        self.jogging = self.jogging && !self.planner.is_empty();
        if ran && self.planner.is_empty() {
            self.come_to_rest();
        }
    }

    // -- replies ------------------------------------------------------------- //

    fn status(&self) -> String {
        let state = if self.alarm {
            "Alarm"
        } else if self.held {
            "Hold:0"
        } else if self.jogging {
            "Jog"
        } else if !self.planner.is_empty() || self.dwell_until.is_some() {
            "Run"
        } else {
            "Idle"
        };
        let pos = self.mpos.iter().map(|p| format!("{p:.3}")).collect::<Vec<_>>().join(",");
        let wco = (0..3).map(|i| format!("{:.3}", self.g54[i] + self.g92[i])).collect::<Vec<_>>().join(",");
        format!("<{state}|MPos:{pos}|FS:0,0|Pn:XY|WCO:{wco}>")
    }

    fn reply(&mut self, text: &str) {
        self.out.extend_from_slice(text.as_bytes());
        self.out.extend_from_slice(b"\r\n");
    }

    /// Loses the position and keeps G54 (it lives in flash).
    pub fn power_cycle(&mut self) {
        self.soft_reset();
        self.alarm = false;
        self.mpos = [0.0; 3];
    }
}

/// `math.dist` of Python 3.12 and later (`vector_norm` of CPython): squares and sums kept exact in two parts, then
/// one correction of the root.
fn dist(p: &[f64], q: &[f64]) -> f64 {
    let diffs: Vec<f64> = p.iter().zip(q).map(|(a, b)| (a - b).abs()).collect();
    let found_nan = diffs.iter().any(|d| d.is_nan());
    let max = diffs.iter().copied().fold(0.0_f64, |m, d| if d > m { d } else { m });
    norm(&diffs, max, found_nan)
}

/// The `e` of `frexp(x)`: `x = m * 2^e` with `0.5 <= |m| < 1`, from the bits.
fn frexp_exponent(x: f64) -> i32 {
    let bits = x.to_bits();
    let exponent = ((bits >> 52) & 0x7ff) as i32;
    if exponent == 0 {
        // below the normal numbers: made normal first
        return frexp_exponent(x * 2.0_f64.powi(54)) - 54;
    }
    exponent - 1022
}

fn norm(vec: &[f64], max: f64, found_nan: bool) -> f64 {
    let fast_sum = |a: f64, b: f64| {
        let x = a + b;
        (x, b - (x - a))
    };
    let mul = |x: f64, y: f64| {
        let z = x * y;
        (z, x.mul_add(y, -z))
    };
    if max.is_infinite() {
        return max;
    }
    if found_nan {
        return f64::NAN;
    }
    if max == 0.0 || vec.len() <= 1 {
        return max;
    }
    let max_e = frexp_exponent(max);
    if max_e < -1023 {
        let scaled: Vec<f64> = vec.iter().map(|v| v / f64::MIN_POSITIVE).collect();
        return f64::MIN_POSITIVE * norm(&scaled, max / f64::MIN_POSITIVE, found_nan);
    }
    let scale = 2.0_f64.powi(-max_e);
    let (mut csum, mut frac1, mut frac2) = (1.0, 0.0, 0.0);
    for &v in vec {
        let x = v * scale;
        let (hi, lo) = mul(x, x);
        let (sum, rest) = fast_sum(csum, hi);
        csum = sum;
        frac1 += lo;
        frac2 += rest;
    }
    let mut h = (csum - 1.0 + (frac1 + frac2)).sqrt();
    let (hi, lo) = mul(-h, h);
    let (sum, rest) = fast_sum(csum, hi);
    csum = sum;
    frac1 += lo;
    frac2 += rest;
    let x = csum - 1.0 + (frac1 + frac2);
    h += x / (2.0 * h);
    h / scale
}

/// `$<number>=<value>`, as `\$\d+=[-\d.]+` matches it whole.
fn setting_line(line: &str) -> Option<(u32, String)> {
    let (number, value) = line.strip_prefix('$')?.split_once('=')?;
    let fine = !number.is_empty()
        && number.chars().all(|c| c.is_ascii_digit())
        && !value.is_empty()
        && value.chars().all(|c| c.is_ascii_digit() || c == '-' || c == '.');
    fine.then(|| (number.parse().ok(), value.to_owned())).and_then(|(n, v)| n.map(|n| (n, v)))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn board() -> Simulator {
        Simulator::new(None, Box::new(|| 0.0))
    }

    fn said(b: &mut Simulator, sent: &[u8]) -> String {
        b.write(sent);
        String::from_utf8(b.read(4096)).expect("ASCII")
    }

    #[test]
    fn a_line_is_answered_once_per_terminator() {
        let mut b = board();
        assert_eq!(said(&mut b, b"G0X10Y10\r\n"), "ok\r\nok\r\n");
        assert_eq!(b.trace, vec![(10.0, 10.0, 0.0, 0)]);
    }

    #[test]
    fn what_does_not_fit_is_lost() {
        let mut b = board();
        b.write(&[b'G'; 200]);
        assert_eq!((b.lost_bytes, b.max_rx_used), (73, 127));
    }

    #[test]
    fn a_stop_holds_the_board_until_it_is_let_go() {
        let mut b = board();
        assert_eq!(said(&mut b, b"G0X10\nM0 (pen 2)\nG0X20\n$1=255\n"), "ok\r\nok\r\n");
        assert!(said(&mut b, b"?").starts_with("<Hold:0|"));
        assert_eq!((b.trace.len(), b.received_lines.len()), (1, 2), "neither a move nor a setting");
        assert_eq!(said(&mut b, b"~"), "ok\r\nok\r\n");
        assert_eq!(b.trace.len(), 2);
    }

    #[test]
    fn exponents_are_those_of_frexp() {
        assert_eq!(frexp_exponent(1.0), 1);
        assert_eq!(frexp_exponent(0.75), 0);
        assert_eq!(frexp_exponent(2.0 - f64::EPSILON), 1);
        assert_eq!(frexp_exponent(f64::MIN_POSITIVE), -1021);
        assert_eq!(frexp_exponent(f64::MIN_POSITIVE / 4.0), -1023);
        assert_eq!(dist(&[0.0, 0.0, 0.0], &[3.0, 4.0, 12.0]), 13.0);
    }

    #[test]
    fn connecting_does_not_repeat_what_the_board_did_last() {
        let mut b = board();
        said(&mut b, b"$J=G91X20F2000\n");
        let before = b.trace.len();
        said(&mut b, b")@\n");
        assert_eq!(b.trace.len(), before, "{:?}", b.received_lines);
    }
}
