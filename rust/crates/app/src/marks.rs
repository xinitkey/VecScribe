//! The formatting bar and the formula palette above the editor (`web/tools.js`).
//!
//! The editing is done by pure functions: (text, start, end, ...) -> [`Edit`], where start and end are the selection
//! after the change. Positions are bytes of the text; every mark is ASCII but the place to fill in, «□».

/// A place in a template to fill in; Tab goes to the next one.
pub const PLACE: &str = "□";

/// A text with its selection.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Edit {
    pub text: String,
    pub start: usize,
    pub end: usize,
}

impl Edit {
    fn new(text: String, start: usize, end: usize) -> Self {
        let fix = |pos: usize| {
            let mut pos = pos.min(text.len());
            while !text.is_char_boundary(pos) {
                pos -= 1;
            }
            pos
        };
        let (start, end) = (fix(start), fix(end));
        Self { text, start, end }
    }

    fn same(text: &str, start: usize, end: usize) -> Self {
        Self::new(text.to_owned(), start, end)
    }
}

fn is_space(c: char) -> bool {
    c.is_whitespace()
}

fn line_start(text: &str, pos: usize) -> usize {
    if pos > 0 { text[..pos.min(text.len())].rfind('\n').map_or(0, |i| i + 1) } else { 0 }
}

fn line_end(text: &str, pos: usize) -> usize {
    text[pos.min(text.len())..].find('\n').map_or(text.len(), |i| pos + i)
}

fn byte_at(text: &str, i: isize) -> Option<u8> {
    usize::try_from(i).ok().and_then(|i| text.as_bytes().get(i).copied())
}

/// How many of `ch` stand from `i` on, going by `step`, at most `limit`.
fn run_of(text: &str, i: isize, step: isize, ch: u8, limit: usize) -> usize {
    let mut n = 0;
    while n < limit && byte_at(text, i + step * n as isize) == Some(ch) {
        n += 1;
    }
    n
}

fn slice_is(text: &str, from: isize, to: isize, mark: &str) -> bool {
    match (usize::try_from(from), usize::try_from(to)) {
        (Ok(a), Ok(b)) if a <= b => text.as_bytes().get(a..b) == Some(mark.as_bytes()),
        _ => false,
    }
}

// ---- marks around words: ** * ~~ $ ----------------------------------------------------------------------------------

fn good_run(mark: &str, n: usize) -> bool {
    match mark {
        "*" => n % 2 == 1,
        "$" => n == 1,
        _ => n >= 2,
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Side {
    /// The selection holds the mark.
    In,
    /// The mark is just outside.
    Out,
    None,
}

/// How a mark stands at the left (or right) edge of text[a, b).
fn mark_side(text: &str, a: usize, b: usize, mark: &str, right: bool) -> Side {
    let (m, ch, size) = (mark.len() as isize, mark.as_bytes()[0], b - a);
    let (a, b) = (a as isize, b as isize);
    let inside = if right {
        slice_is(text, b - m, b, mark) && good_run(mark, run_of(text, b - 1, -1, ch, size))
    } else {
        slice_is(text, a, a + m, mark) && good_run(mark, run_of(text, a, 1, ch, size))
    };
    if inside {
        return Side::In;
    }
    let outside = if right {
        slice_is(text, b, b + m, mark) && good_run(mark, run_of(text, b, 1, ch, usize::MAX))
    } else {
        slice_is(text, a - m, a, mark) && good_run(mark, run_of(text, a - 1, -1, ch, usize::MAX))
    };
    if outside { Side::Out } else { Side::None }
}

/// Puts a mark around each line of the selection, or takes it away when every one has it.
pub fn toggle_marks(text: &str, start: usize, end: usize, mark: &str) -> Edit {
    let m = mark.len();
    if start == end {
        if mark_side(text, start, start, mark, false) == Side::Out && mark_side(text, start, start, mark, true) == Side::Out {
            let out = format!("{}{}", &text[..start - m], &text[start + m..]);
            return Edit::new(out, start - m, start - m);
        }
        let out = format!("{}{mark}{mark}{}", &text[..start], &text[start..]);
        return Edit::new(out, start + m, start + m);
    }
    // the pieces to mark: each line, without its blanks ($ takes all at once)
    let mut parts: Vec<(usize, usize)> = Vec::new();
    let selected = &text[start..end];
    let lines: Vec<&str> = if mark == "$" { vec![selected] } else { selected.split('\n').collect() };
    let mut pos = start;
    for line in lines {
        let lead = line.len() - line.trim_start_matches(is_space).len();
        let body = line.trim_matches(is_space);
        if !body.is_empty() {
            parts.push((pos + lead, pos + lead + body.len()));
        }
        pos += line.len() + 1;
    }
    if parts.is_empty() {
        return Edit::same(text, start, end);
    }
    let sides: Vec<(Side, Side)> =
        parts.iter().map(|&(a, b)| (mark_side(text, a, b, mark, false), mark_side(text, a, b, mark, true))).collect();
    let wrapped: Vec<bool> = sides.iter().map(|&(l, r)| l != Side::None && r != Side::None).collect();
    let remove = wrapped.iter().all(|&w| w);
    let (mut out, mut at, mut first, mut last) = (String::new(), 0, 0, 0);
    for (i, &(a, b)) in parts.iter().enumerate() {
        let (l, r) = sides[i];
        let (mut from, mut to, mut body) = (a, b, &text[a..b]);
        if remove {
            if l == Side::Out {
                from = a - m;
            }
            if r == Side::Out {
                to = b + m;
            }
            let x = a + if l == Side::In { m } else { 0 };
            let y = b - if r == Side::In { m } else { 0 };
            body = &text[x..y.max(x)];
        }
        out.push_str(&text[at..from]);
        if !remove && !wrapped[i] {
            out.push_str(mark);
        }
        if i == 0 {
            first = out.len();
        }
        out.push_str(body);
        if i == parts.len() - 1 {
            last = out.len();
        }
        if !remove && !wrapped[i] {
            out.push_str(mark);
        }
        at = to;
    }
    out.push_str(&text[at..]);
    Edit::new(out, first, last)
}

// ---- marks at the start of lines: headings, lists, quote, centre ------------------------------------------------

/// What a line starts with.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Lines {
    H1,
    H2,
    /// None, #, ## in turn.
    HCycle,
    Ul,
    Ol,
    Task,
    Quote,
    Centre,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    Heading(usize),
    Task,
    Ul,
    Ol,
    Plain,
}

/// How long the blanks at the start are.
fn blanks(line: &str) -> usize {
    line.len() - line.trim_start_matches(is_space).len()
}

/// How long a run of blanks from `at` is.
fn blanks_at(line: &str, at: usize) -> usize {
    blanks(&line[at..])
}

/// `[-*+]` with blanks after it, from `at`: its end.
fn bullet_at(line: &str, at: usize) -> Option<usize> {
    let b = *line.as_bytes().get(at)?;
    if !matches!(b, b'-' | b'*' | b'+') {
        return None;
    }
    let n = blanks_at(line, at + 1);
    (n > 0).then_some(at + 1 + n)
}

/// One to three digits and `.` or `)`, from `at`: the digits and the sign.
fn number_at(line: &str, at: usize) -> Option<(&str, u8)> {
    let digits = line.as_bytes()[at..].iter().take_while(|b| b.is_ascii_digit()).count();
    let sign = *line.as_bytes().get(at + digits)?;
    ((1..=3).contains(&digits) && matches!(sign, b'.' | b')')).then(|| (&line[at..at + digits], sign))
}

/// `\[[ xXхХ]\]` with blanks after it, from `at`: its end.
fn task_box_at(line: &str, at: usize) -> Option<usize> {
    let rest = line.get(at..)?;
    let inner = rest.strip_prefix('[')?;
    let c = inner.chars().next()?;
    if !matches!(c, ' ' | 'x' | 'X' | 'х' | 'Х') {
        return None;
    }
    let after = inner[c.len_utf8()..].strip_prefix(']')?;
    let end = at + 1 + c.len_utf8() + 1;
    let n = blanks(after);
    (n > 0).then_some(end + n)
}

/// The kind of a line, its blanks before and how long its mark is (0 for none).
fn line_kind(line: &str) -> (Kind, &str, usize) {
    let hashes = line.bytes().take_while(|&b| b == b'#').count();
    if (1..=6).contains(&hashes) {
        let n = blanks_at(line, hashes);
        if n > 0 {
            return (Kind::Heading(hashes), "", hashes + n);
        }
    }
    let indent = blanks(line);
    if let Some(after) = bullet_at(line, indent) {
        if let Some(end) = task_box_at(line, after) {
            return (Kind::Task, &line[..indent], end);
        }
        return (Kind::Ul, &line[..indent], after);
    }
    if let Some((digits, _)) = number_at(line, indent) {
        let at = indent + digits.len() + 1;
        let n = blanks_at(line, at);
        if n > 0 {
            return (Kind::Ol, &line[..indent], at + n);
        }
    }
    (Kind::Plain, &line[..indent], 0)
}

/// `^->\s?(.*?)\s?<-$` of a trimmed line: what stands between the arrows.
fn centred(line: &str) -> Option<&str> {
    if line.len() < 4 || !line.starts_with("->") || !line.ends_with("<-") {
        return None;
    }
    let mut inner = &line[2..line.len() - 2];
    if let Some(c) = inner.chars().next().filter(|&c| is_space(c)) {
        inner = &inner[c.len_utf8()..];
    }
    if let Some(c) = inner.chars().next_back().filter(|&c| is_space(c)) {
        inner = &inner[..inner.len() - c.len_utf8()];
    }
    Some(inner)
}

/// `^>\s?`: how long it is.
fn quote_mark(line: &str) -> Option<usize> {
    let rest = line.strip_prefix('>')?;
    Some(1 + rest.chars().next().filter(|&c| is_space(c)).map_or(0, char::len_utf8))
}

struct LineEdit {
    at: usize,
    n: usize,
    d: isize,
    k: isize,
}

/// Where the old position goes when the lines before it grew or shrank.
fn shifted(pos: usize, edits: &[LineEdit]) -> usize {
    let mut delta: isize = 0;
    let pos_i = pos as isize;
    for e in edits {
        if pos < e.at {
            break;
        }
        if pos <= e.at + e.n {
            // in this line: only what comes before it counts
            let to = if pos == e.at { pos_i + delta } else { (e.at as isize + delta).max(pos_i + delta + e.k) };
            return to.max(0) as usize;
        }
        delta += e.d;
    }
    (pos_i + delta).max(0) as usize
}

/// `change(lines)` gives each new line and how far its text moved at the start, for the whole lines the selection
/// touches.
fn edit_lines(text: &str, start: usize, end: usize, change: impl FnOnce(&[&str]) -> Vec<(String, isize)>) -> Edit {
    let first = line_start(text, start);
    let stop = if end > start && text.as_bytes().get(end - 1) == Some(&b'\n') { end - 1 } else { end };
    let last = line_end(text, stop);
    let old: Vec<&str> = text[first..last].split('\n').collect();
    let next = change(&old);
    let mut edits = Vec::new();
    let mut at = first;
    for (line, (new, k)) in old.iter().zip(&next) {
        edits.push(LineEdit { at, n: line.len(), d: new.len() as isize - line.len() as isize, k: *k });
        at += line.len() + 1;
    }
    let joined: Vec<&str> = next.iter().map(|(l, _)| l.as_str()).collect();
    let out = format!("{}{}{}", &text[..first], joined.join("\n"), &text[last..]);
    Edit::new(out, shifted(start, &edits), shifted(end, &edits))
}

fn kind_named(kind: Lines) -> Kind {
    match kind {
        Lines::H1 => Kind::Heading(1),
        Lines::H2 => Kind::Heading(2),
        Lines::Ul => Kind::Ul,
        Lines::Ol => Kind::Ol,
        Lines::Task => Kind::Task,
        _ => Kind::Plain,
    }
}

/// Makes the lines of the selection headings, list items, a quote or centred, or plain again when all are.
pub fn toggle_lines(text: &str, start: usize, end: usize, kind: Lines) -> Edit {
    edit_lines(text, start, end, |lines| {
        let used: Vec<&str> = lines.iter().copied().filter(|l| !l.trim().is_empty()).collect();
        if kind == Lines::Quote {
            let on = used.iter().all(|l| l.starts_with('>'));
            return lines
                .iter()
                .map(|l| {
                    if l.trim().is_empty() {
                        ((*l).to_owned(), 0)
                    } else if on {
                        let n = quote_mark(l).unwrap_or(0);
                        (l[n..].to_owned(), -(n as isize))
                    } else {
                        (format!("> {l}"), 2)
                    }
                })
                .collect();
        }
        if kind == Lines::Centre {
            let on = used.iter().all(|l| centred(l.trim_matches(is_space)).is_some());
            return lines
                .iter()
                .map(|l| {
                    let body = l.trim_matches(is_space);
                    if body.is_empty() {
                        ((*l).to_owned(), 0)
                    } else if on {
                        let lead = blanks(l);
                        let rest = &l[lead + 2..];
                        let gap = rest.chars().next().filter(|&c| is_space(c)).map_or(0, char::len_utf8);
                        (centred(body).unwrap_or(body).to_owned(), -((lead + 2 + gap) as isize))
                    } else {
                        (format!("-> {body} <-"), 3 - blanks(l) as isize)
                    }
                })
                .collect();
        }
        let kinds: Vec<Kind> = used.iter().map(|l| line_kind(l).0).collect();
        let target = match kind {
            Lines::HCycle if !kinds.is_empty() && kinds.iter().all(|&k| k == Kind::Heading(1)) => Kind::Heading(2),
            Lines::HCycle if !kinds.is_empty() && kinds.iter().all(|&k| k == Kind::Heading(2)) => Kind::Plain,
            Lines::HCycle => Kind::Heading(1),
            _ if kinds.iter().all(|&k| k == kind_named(kind)) => Kind::Plain,
            _ => kind_named(kind),
        };
        let mut n = 0;
        lines
            .iter()
            .map(|l| {
                if l.trim().is_empty() {
                    return ((*l).to_owned(), 0);
                }
                let (was, indent, length) = line_kind(l);
                let rest = &l[if length > 0 { length } else { indent.len() }..];
                let list = matches!(target, Kind::Ul | Kind::Ol | Kind::Task)
                    || (target == Kind::Plain && !matches!(was, Kind::Plain | Kind::Heading(_)));
                let lead = if list { indent } else { "" };
                n += 1;
                let mark = match target {
                    Kind::Heading(1) => "# ".to_owned(),
                    Kind::Heading(_) => "## ".to_owned(),
                    Kind::Ul => "- ".to_owned(),
                    Kind::Task => "- [ ] ".to_owned(),
                    Kind::Ol => format!("{n}. "),
                    Kind::Plain => String::new(),
                };
                let line = format!("{lead}{mark}{rest}");
                let k = line.len() as isize - l.len() as isize;
                (line, k)
            })
            .collect()
    })
}

// ---- lists: Enter goes on, Tab moves in -------------------------------------------------------------------------

/// `^(\s*)([-*+]|(\d{1,3})([.)]))(\s+)(\[[ xXхХ]\]\s+)?` of a line: the prefix of its next item and its length.
fn item(line: &str) -> Option<(String, usize)> {
    let indent = blanks(line);
    let (marker, at) = if let Some(b) = line.as_bytes().get(indent).filter(|b| matches!(b, b'-' | b'*' | b'+')) {
        ((*b as char).to_string(), indent + 1)
    } else {
        let (digits, sign) = number_at(line, indent)?;
        let next: u64 = digits.parse::<u64>().ok()? + 1;
        (format!("{next}{}", sign as char), indent + digits.len() + 1)
    };
    let gap = blanks_at(line, at);
    if gap == 0 {
        return None;
    }
    let after = at + gap;
    let (task, length) = match task_box_at(line, after) {
        Some(end) => ("[ ] ", end),
        None => ("", after),
    };
    Some((format!("{}{marker}{}{task}", &line[..indent], &line[at..after]), length))
}

/// Whether the line of `pos` is a list item.
pub fn is_item_line(text: &str, pos: usize) -> bool {
    item(&text[line_start(text, pos)..line_end(text, pos)]).is_some()
}

/// Enter in a list item: the next item, or the end of the list after an empty one.
pub fn continue_list(text: &str, pos: usize) -> Option<Edit> {
    let (a, b) = (line_start(text, pos), line_end(text, pos));
    let line = &text[a..b];
    let (prefix, length) = item(line)?;
    if pos - a < length || (pos - a == length && b > pos) {
        return None;
    }
    if line[length..].trim().is_empty() && pos == b {
        // empty: the list ends
        return Some(Edit::new(format!("{}{}", &text[..a], &text[b..]), a, a));
    }
    let caret = pos + 1 + prefix.len();
    Some(Edit::new(format!("{}\n{prefix}{}", &text[..pos], &text[pos..]), caret, caret))
}

/// Moves the list items of the selection by 3 spaces; none when no line is a list item.
pub fn indent_list(text: &str, start: usize, end: usize, outdent: bool) -> Option<Edit> {
    let is_item = |l: &str| {
        let at = blanks(l);
        let after = bullet_at(l, at).or_else(|| {
            let (digits, _) = number_at(l, at)?;
            let n = blanks_at(l, at + digits.len() + 1);
            (n > 0).then_some(0)
        });
        after.is_some()
    };
    let touched = &text[line_start(text, start)..start.max(end)];
    if !touched.split('\n').any(is_item) {
        return None;
    }
    Some(edit_lines(text, start, end, |lines| {
        lines
            .iter()
            .map(|l| {
                let line = if !is_item(l) {
                    (*l).to_owned()
                } else if outdent {
                    let spaces = l.bytes().take_while(|&b| b == b' ').count().min(3);
                    if spaces > 0 { l[spaces..].to_owned() } else { l.strip_prefix('\t').unwrap_or(l).to_owned() }
                } else {
                    format!("   {l}")
                };
                let k = line.len() as isize - l.len() as isize;
                (line, k)
            })
            .collect()
    }))
}

// ---- formulas ---------------------------------------------------------------------------------------------------

/// A formula: the text between its dollars.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Formula {
    pub from: usize,
    pub to: usize,
    pub display: bool,
}

/// Whether a blank line begins at `at`, a line break: only blanks up to the next one.
fn blank_line_at(text: &str, at: usize) -> bool {
    text[at + 1..].chars().take_while(|&c| is_space(c)).any(|c| c == '\n')
}

/// The formula that holds `pos`, if one does.
pub fn inside_formula(text: &str, pos: usize) -> Option<Formula> {
    let b = text.as_bytes();
    let mut i = 0;
    while i < b.len() {
        if b[i] == b'\\' {
            i += 2;
            continue;
        }
        if b[i] != b'$' {
            i += 1;
            continue;
        }
        let display = b.get(i + 1) == Some(&b'$');
        let open = i + if display { 2 } else { 1 };
        if open > pos {
            return None;
        }
        let (mut close, mut found) = (open, false);
        while close < b.len() {
            if b[close] == b'\\' {
                close += 2;
                continue;
            }
            if b[close] == b'$' && (!display || b.get(close + 1) == Some(&b'$')) {
                found = true;
                break;
            }
            if !display && b[close] == b'\n' && blank_line_at(text, close) {
                break;
            }
            close += 1;
        }
        let close = close.min(b.len());
        if found {
            if pos <= close {
                return Some(Formula { from: open, to: close, display });
            }
            i = close + if display { 2 } else { 1 };
        } else if display {
            return Some(Formula { from: open, to: b.len(), display });
        } else {
            i = open;
        }
    }
    None
}

/// Blank lines to put before and after a block that stands on its own lines.
fn around(before: &str, after: &str) -> (&'static str, &'static str) {
    let pre = if before.is_empty() || before.ends_with("\n\n") {
        ""
    } else if before.ends_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let post = if after.is_empty() || after.starts_with("\n\n") {
        ""
    } else if after.starts_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    (pre, post)
}

/// Puts a template (with □ for the places to fill in) at the cursor; outside a formula it gets its dollars. The
/// selected text goes into the first place; the next place (or the end) is selected.
pub fn insert_template(text: &str, start: usize, end: usize, template: &str, display: bool) -> Edit {
    let inside = inside_formula(text, start);
    let selected = text[start..end].replace(PLACE, ""); // a place to fill in is nothing yet
    let p = template.find(PLACE);
    let filled = match p {
        Some(p) if !selected.is_empty() => format!("{}{selected}{}", &template[..p], &template[p + PLACE.len()..]),
        _ => template.to_owned(),
    };
    let from = match p {
        Some(p) if !selected.is_empty() => p + selected.len(),
        _ => 0,
    };
    let (at, to) = match filled[from.min(filled.len())..].find(PLACE) {
        Some(i) => (from + i, from + i + PLACE.len()),
        None => (filled.len(), filled.len()),
    };
    let (before, after) = (&text[..start], &text[end..]);
    let (mut lead, mut tail) = (String::new(), String::new());
    if !inside.is_some_and(|f| end <= f.to) {
        if display {
            let (pre, post) = around(before, after);
            lead = format!("{pre}$$\n");
            tail = format!("\n$${post}");
        } else {
            lead = "$".to_owned();
            tail = "$".to_owned();
        }
    }
    let out = format!("{before}{lead}{filled}{tail}{after}");
    Edit::new(out, start + lead.len() + at, start + lead.len() + to)
}

/// The $ button: wraps the selection in dollars (or takes them off); nothing happens inside a formula.
pub fn insert_formula(text: &str, start: usize, end: usize) -> Edit {
    if start == end {
        return if inside_formula(text, start).is_some() {
            Edit::same(text, start, end)
        } else {
            insert_template(text, start, end, PLACE, false)
        };
    }
    toggle_marks(text, start, end, "$")
}

/// Tab: the next place to fill in, when the cursor is in a formula.
pub fn next_place(text: &str, _start: usize, end: usize) -> Option<Edit> {
    let f = inside_formula(text, end)?;
    let i = end + text[end..].find(PLACE)?;
    (i < f.to).then(|| Edit::same(text, i, i + PLACE.len()))
}

/// A page break on a line of its own.
pub fn insert_break(text: &str, _start: usize, end: usize) -> Edit {
    let (pre, _) = around(&text[..end], "");
    let after = &text[end..];
    let post = if after.starts_with("\n\n") {
        ""
    } else if after.starts_with('\n') {
        "\n"
    } else {
        "\n\n"
    };
    let skip = if after.starts_with("\n\n") {
        2
    } else if after.starts_with('\n') {
        1
    } else {
        0
    };
    let caret = end + pre.len() + "\\newpage".len() + post.len() + skip;
    Edit::new(format!("{}{pre}\\newpage{post}{after}", &text[..end]), caret, caret)
}

/// A fenced block of its own, its first line selected: a QR code or a graph; what was selected becomes its content.
pub fn insert_fence(text: &str, start: usize, end: usize, word: &str, sample: &str) -> Edit {
    let (before, after) = (&text[..start], &text[end..]);
    let (pre, post) = around(before, after);
    let chosen = text[start..end].trim();
    let body = if chosen.is_empty() { sample } else { chosen };
    let at = start + pre.len() + 3 + word.len() + 1;
    let first = body.split('\n').next().unwrap_or_default().len();
    Edit::new(format!("{before}{pre}```{word}\n{body}\n```{post}{after}"), at, at + first)
}

// ---- what the buttons hold --------------------------------------------------------------------------------------

/// What a button of the bar does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tool {
    Bold,
    Italic,
    Strike,
    Heading,
    Bullets,
    Numbers,
    Tasks,
    Quote,
    Centre,
    Break,
    Graph,
    Qr,
    Formula,
}

impl Tool {
    pub const ALL: [Self; 13] = [
        Self::Bold,
        Self::Italic,
        Self::Strike,
        Self::Heading,
        Self::Bullets,
        Self::Numbers,
        Self::Tasks,
        Self::Quote,
        Self::Centre,
        Self::Break,
        Self::Graph,
        Self::Qr,
        Self::Formula,
    ];

    /// What the button shows, the key of its name and its keys after Cmd or Ctrl.
    pub fn face(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Bold => ("B", "fmBold", "B"),
            Self::Italic => ("I", "fmItalic", "I"),
            Self::Strike => ("S", "fmStrike", "Shift+X"),
            Self::Heading => ("H", "fmHeading", "Alt+1, Alt+2"),
            Self::Bullets => ("•", "fmBullets", "Shift+8"),
            Self::Numbers => ("1.", "fmNumbers", "Shift+7"),
            Self::Tasks => ("☐", "fmTasks", ""),
            Self::Quote => ("❝", "fmQuote", ""),
            Self::Centre => ("⇔", "fmCentre", "E"),
            Self::Break => ("⤓", "fmBreak", ""),
            Self::Graph => ("y(x)", "fmGraph", ""),
            Self::Qr => ("QR", "fmQr", ""),
            Self::Formula => ("√x", "fmFormula", "M"),
        }
    }

    pub fn run(self, text: &str, start: usize, end: usize) -> Edit {
        match self {
            Self::Bold => toggle_marks(text, start, end, "**"),
            Self::Italic => toggle_marks(text, start, end, "*"),
            Self::Strike => toggle_marks(text, start, end, "~~"),
            Self::Heading => toggle_lines(text, start, end, Lines::HCycle),
            Self::Bullets => toggle_lines(text, start, end, Lines::Ul),
            Self::Numbers => toggle_lines(text, start, end, Lines::Ol),
            Self::Tasks => toggle_lines(text, start, end, Lines::Task),
            Self::Quote => toggle_lines(text, start, end, Lines::Quote),
            Self::Centre => toggle_lines(text, start, end, Lines::Centre),
            Self::Break => insert_break(text, start, end),
            Self::Graph => insert_fence(text, start, end, "graph", "y = sin(x)\nx: -6..6"),
            Self::Qr => insert_fence(text, start, end, "qr", "https://"),
            Self::Formula => insert_formula(text, start, end),
        }
    }
}

/// A button of the formula palette: its face, the key of its name if it has one, its TeX and whether it stands on
/// lines of its own.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Template {
    pub face: &'static str,
    pub name: Option<&'static str>,
    pub tex: String,
    pub display: bool,
}

const STRUCTURES: [(&str, &str, &str, bool); 23] = [
    ("a/b", "fmFrac", "\\frac{□}{□}", false),
    ("xⁿ", "fmPower", "□^{□}", false),
    ("xₙ", "fmIndex", "□_{□}", false),
    ("√x", "fmRoot", "\\sqrt{□}", false),
    ("ⁿ√x", "fmNRoot", "\\sqrt[□]{□}", false),
    ("( )", "fmRound", "\\left(□\\right)", false),
    ("[ ]", "fmSquare", "\\left[□\\right]", false),
    ("{ }", "fmCurly", "\\left\\{□\\right\\}", false),
    ("|x|", "fmAbs", "\\left|□\\right|", false),
    ("∑", "fmSum", "\\sum_{□=□}^{□} □", false),
    ("∫", "fmInt", "\\int_{□}^{□} □ \\, dx", false),
    ("∬", "fmIint", "\\iint_{□} □ \\, dx \\, dy", false),
    ("lim", "fmLim", "\\lim_{□ \\to □} □", false),
    ("d/dx", "fmDeriv", "\\frac{d□}{d□}", false),
    ("∂/∂x", "fmPartial", "\\frac{\\partial □}{\\partial □}", false),
    ("v→", "fmVec", "\\vec{□}", false),
    ("x̄", "fmOverline", "\\overline{□}", false),
    ("[2×2]", "fmMat2", "\\begin{pmatrix} □ & □ \\\\ □ & □ \\end{pmatrix}", true),
    ("[3×3]", "fmMat3", "\\begin{pmatrix} □ & □ & □ \\\\ □ & □ & □ \\\\ □ & □ & □ \\end{pmatrix}", true),
    ("|2×2|", "fmDet", "\\begin{vmatrix} □ & □ \\\\ □ & □ \\end{vmatrix}", true),
    ("{2", "fmSys2", "\\begin{cases} □ \\\\ □ \\end{cases}", true),
    ("{3", "fmSys3", "\\begin{cases} □ \\\\ □ \\\\ □ \\end{cases}", true),
    ("&=", "fmAligned", "\\begin{aligned} □ &= □ \\\\ □ &= □ \\end{aligned}", true),
];

const GREEK: &str = "α alpha β beta γ gamma δ delta ε varepsilon ζ zeta η eta θ theta ι iota κ kappa λ lambda μ mu ν nu ξ xi \
                     π pi ρ rho σ sigma τ tau υ upsilon φ varphi χ chi ψ psi ω omega Γ Gamma Δ Delta Θ Theta Λ Lambda Ξ Xi \
                     Π Pi Σ Sigma Φ Phi Ψ Psi Ω Omega";
const RELATIONS: &str = "≤ leq ≥ geq ≠ neq ≈ approx ≡ equiv ∼ sim ∝ propto ∈ in ∉ notin ⊂ subset ⊆ subseteq ⊃ supset \
                         ⊇ supseteq ∪ cup ∩ cap ∀ forall ∃ exists ∅ emptyset";
const SIGNS: &str = "→ to ← leftarrow ↔ leftrightarrow ⇒ Rightarrow ⇐ Leftarrow ⇔ iff ↦ mapsto ↑ uparrow ↓ downarrow \
                     ± pm ∓ mp × times ÷ div · cdot ∞ infty ∂ partial ∇ nabla ° degree ∠ angle ⊥ perp ∥ parallel \
                     ∧ wedge ∨ vee ¬ neg ∴ therefore ∵ because … ldots ⋯ cdots";

/// The groups of the palette: the key of the group's name, and its buttons.
pub fn formula_groups() -> Vec<(&'static str, Vec<Template>)> {
    let pairs = |list: &'static str| -> Vec<Template> {
        let words: Vec<&'static str> = list.split_whitespace().collect();
        words.chunks(2).map(|w| Template { face: w[0], name: None, tex: format!("\\{} ", w[1]), display: false }).collect()
    };
    let structures = STRUCTURES
        .iter()
        .map(|&(face, name, tex, display)| Template { face, name: Some(name), tex: tex.to_owned(), display })
        .collect();
    vec![("fmStructures", structures), ("fmGreek", pairs(GREEK)), ("fmRelations", pairs(RELATIONS)), ("fmSigns", pairs(SIGNS))]
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Runs a function on a text where | marks the cursor or « » the selection, and puts them back.
    fn sel(text: &str, f: impl FnOnce(&str, usize, usize) -> Option<Edit>) -> Option<String> {
        let (start, end, plain) = if let Some(a) = text.find('«') {
            let b = text.find('»').expect("an end") - '«'.len_utf8();
            (a, b, text.replace(['«', '»'], ""))
        } else {
            let a = text.find('|').expect("a cursor");
            (a, a, text.replacen('|', "", 1))
        };
        let r = f(&plain, start, end)?;
        let t = &r.text;
        Some(if r.start == r.end {
            format!("{}|{}", &t[..r.start], &t[r.start..])
        } else {
            format!("{}«{}»{}", &t[..r.start], &t[r.start..r.end], &t[r.end..])
        })
    }

    fn marks(text: &str, mark: &str) -> String {
        sel(text, |t, s, e| Some(toggle_marks(t, s, e, mark))).expect("an edit")
    }

    fn lines(text: &str, kind: Lines) -> String {
        sel(text, |t, s, e| Some(toggle_lines(t, s, e, kind))).expect("an edit")
    }

    #[test]
    fn marks_toggle_as_on_the_page() {
        for (text, mark, want) in [
            ("«word»", "**", "**«word»**"),
            ("a «word» b", "*", "a *«word»* b"),
            ("«word»", "~~", "~~«word»~~"),
            ("|", "**", "**|**"),
            ("**«word»**", "**", "«word»"),
            ("«**word**»", "**", "«word»"),
            ("**«word»**", "*", "***«word»***"),
            ("***«word»***", "*", "**«word»**"),
            ("*«word»*", "**", "***«word»***"),
            ("**|**", "**", "|"),
            ("« word »", "**", " **«word»** "),
            ("«one\ntwo»", "**", "**«one**\n**two»**"),
            ("**«one**\n**two»**", "**", "«one\ntwo»"),
            ("«one\n\ntwo»", "~~", "~~«one~~\n\n~~two»~~"),
            ("«x»", "$", "$«x»$"),
            ("$«x»$", "$", "«x»"),
            ("«слово»", "**", "**«слово»**"),
        ] {
            assert_eq!(marks(text, mark), want, "{text:?} {mark}");
        }
        for (text, mark) in [("«hello world»", "**"), ("a «b» c", "*"), ("«a\nb\nc»", "~~"), ("«**x**»", "*"), ("«x + y»", "$")]
        {
            let once = marks(text, mark);
            assert_ne!(once, text);
            assert_eq!(marks(&once, mark), text, "{text:?} twice");
        }
    }

    #[test]
    fn lines_toggle_as_on_the_page() {
        use Lines::*;
        for (text, kind, want) in [
            ("|word", Ul, "|- word"),
            ("- |word", Ul, "|word"),
            ("«a\nb»", Ul, "«- a\n- b»"),
            ("«a\n\nb»", Ol, "«1. a\n\n2. b»"),
            ("«1. a\n2. b»", Ol, "«a\nb»"),
            ("|a", Task, "|- [ ] a"),
            ("- [x] |a", Task, "|a"),
            ("- |a", Task, "- [ ] |a"),
            ("- [ ] |a", Ul, "- |a"),
            ("|a", H1, "|# a"),
            ("# |a", H1, "|a"),
            ("## |a", H1, "# |a"),
            ("|a", H2, "|## a"),
            ("|a", HCycle, "|# a"),
            ("# |a", HCycle, "## |a"),
            ("## |a", HCycle, "|a"),
            ("- |a", H1, "# |a"),
            ("# |a", Ul, "- |a"),
            ("|a", Quote, "|> a"),
            ("> |a", Quote, "|a"),
            ("«a\nb»", Quote, "«> a\n> b»"),
            ("«a\nb»", Centre, "«-> a <-\n-> b» <-"),
            ("-> a <-|", Centre, "a|"),
            ("   - |a", Ol, "   1. |a"),
            ("«a\n»", Ul, "«- a\n»"),
            ("- [х] |задача", Task, "|задача"),
        ] {
            assert_eq!(lines(text, kind), want, "{text:?} {kind:?}");
        }
        for (text, kind) in
            [("«a\nb\nc»", Ul), ("«a\nb»", Ol), ("«a\n\nb»", Task), ("«a\nb»", Quote), ("«a\nb»", Centre), ("«a\nb»", H1)]
        {
            let once = lines(text, kind);
            assert_ne!(once, text);
            assert_eq!(lines(&once, kind), text, "{text:?} twice");
        }
    }

    #[test]
    fn enter_goes_on_in_a_list_and_tab_moves_items() {
        for (text, want) in [
            ("- one|", Some("- one\n- |")),
            ("3. one|", Some("3. one\n4. |")),
            ("2) one|", Some("2) one\n3) |")),
            ("- [x] done|", Some("- [x] done\n- [ ] |")),
            ("- ab|cd", Some("- ab\n- |cd")),
            ("  - one|", Some("  - one\n  - |")),
            ("- |", Some("|")),
            ("- [ ] |", Some("|")),
            ("plain|", None),
            ("- |one", None),
            ("**bold**|", None),
            ("1. a\n2. |", Some("1. a\n|")),
        ] {
            assert_eq!(sel(text, |t, s, _| continue_list(t, s)).as_deref(), want, "{text:?}");
        }
        for (text, out, want) in [
            ("- |a", false, Some("   - |a")),
            ("   - |a", true, Some("- |a")),
            ("«- a\n- b»", false, Some("«   - a\n   - b»")),
            ("|plain", false, None),
            ("  - |a", true, Some("- |a")),
        ] {
            assert_eq!(sel(text, |t, s, e| indent_list(t, s, e, out)).as_deref(), want, "{text:?}");
        }
    }

    #[test]
    fn formulas_are_found_filled_and_wrapped() {
        for (text, pos, want) in [
            ("a $x+y$ b", 4, Some((3, 6, false))),
            ("a $x+y$ b", 2, None),
            ("a $x+y$ b", 8, None),
            ("a $x+y$ b", 3, Some((3, 6, false))),
            ("a $x+y$ b", 6, Some((3, 6, false))),
            ("$$\nx\n$$", 4, Some((2, 5, true))),
            ("a \\$ b $x$", 4, None),
            ("5 $ and\n\n6 $", 4, None),
            ("$$\nx", 4, Some((2, 4, true))),
        ] {
            assert_eq!(inside_formula(text, pos).map(|f| (f.from, f.to, f.display)), want, "{text:?} {pos}");
        }
        for (text, template, display, want) in [
            ("|", "\\frac{□}{□}", false, "$\\frac{«□»}{□}$"),
            ("$x+|$", "\\frac{□}{□}", false, "$x+\\frac{«□»}{□}$"),
            ("«x»", "\\sqrt{□}", false, "$\\sqrt{x}|$"),
            ("«x»", "\\frac{□}{□}", false, "$\\frac{x}{«□»}$"),
            ("a |", "\\alpha ", false, "a $\\alpha |$"),
            ("$a+|$", "\\alpha ", false, "$a+\\alpha |$"),
            ("a|", "\\begin{cases} □ \\\\ □ \\end{cases}", true, "a\n\n$$\n\\begin{cases} «□» \\\\ □ \\end{cases}\n$$"),
            ("|", "\\begin{pmatrix} □ \\end{pmatrix}", true, "$$\n\\begin{pmatrix} «□» \\end{pmatrix}\n$$"),
            ("$$\n|\n$$", "\\sqrt{□}", true, "$$\n\\sqrt{«□»}\n$$"),
        ] {
            let got = sel(text, |t, s, e| Some(insert_template(t, s, e, template, display)));
            assert_eq!(got.as_deref(), Some(want), "{text:?} {template}");
        }
        assert_eq!(sel("$\\frac{x|}{□}$", next_place).as_deref(), Some("$\\frac{x}{«□»}$"));
        assert_eq!(sel("$x|$ □", next_place), None);
        assert_eq!(sel("a|", next_place), None);
        let tool = |text: &str, f: fn(&str, usize, usize) -> Edit| sel(text, |t, s, e| Some(f(t, s, e))).expect("an edit");
        assert_eq!(tool("«x»", insert_formula), "$«x»$");
        assert_eq!(tool("$«x»$", insert_formula), "«x»");
        assert_eq!(tool("|", insert_formula), "$«□»$");
        assert_eq!(tool("$x|$", insert_formula), "$x|$");
        assert_eq!(tool("a|", insert_break), "a\n\n\\newpage\n\n|");
        assert_eq!(tool("a|\n\nb", insert_break), "a\n\n\\newpage\n\n|b");
        let r = insert_template("a $□$", 3, 6, "\\frac{□}{□}", false);
        assert_eq!(r.text, "a $\\frac{□}{□}$");
        assert_eq!((&r.text[..r.start], r.end - r.start), ("a $\\frac{", PLACE.len()));
    }

    #[test]
    fn a_graph_and_a_qr_code_stand_in_blocks_of_their_own() {
        let g = insert_fence("до", 4, 4, "graph", "y = x\nx: 0..1");
        assert_eq!(g.text, "до\n\n```graph\ny = x\nx: 0..1\n```");
        assert_eq!(&g.text[g.start..g.end], "y = x");
        let q = insert_fence("а https://x.org б", 3, 16, "qr", "https://");
        assert_eq!(q.text, "а \n\n```qr\nhttps://x.org\n```\n\n б");
        assert_eq!(&q.text[q.start..q.end], "https://x.org");
        let groups = formula_groups();
        assert_eq!(groups.iter().map(|g| g.1.len()).collect::<Vec<_>>(), [23, 33, 18, 28]);
        assert_eq!(groups[1].1[0].tex, "\\alpha ");
    }
}
