//! Whatever comes in, every part answers or refuses, and none of them panics or hangs.

use std::time::{Duration, Instant};

use vecscribe_parts::expression::{DecimalSign, Expression, constant, is_russian, written};
use vecscribe_parts::hyphenation::break_points;
use vecscribe_parts::numbers::{DateSystem, format_number};
use vecscribe_parts::qr::{Level, LevelChoice, QrText, draw_qr, encode};
use vecscribe_parts::random::PythonRandom;
use vecscribe_parts::scan_text::{Line, paragraphs};

/// Characters that mean something to one of the parts, and some that mean nothing.
const SIGNS: &str =
    "0123456789.,;:eE+-_ #?%/\\\"*[]()|^√²⁻¹π$₽€@ymdhsгдчсſᲀᲁİıKйьъаеёиоуыбвгxXсинtglog\n\t\u{1f}\u{a0}\u{301}٣🙂";

struct Words {
    random: PythonRandom,
    signs: Vec<char>,
}

impl Words {
    fn number(&mut self, below: usize) -> usize {
        (self.random.random() * below as f64) as usize
    }

    fn text(&mut self) -> String {
        let length = [self.number(8), self.number(40), self.number(400)][self.number(3)];
        (0..length)
            .map(|_| match self.number(20) {
                0 => char::from_u32(self.number(0x11_0000) as u32).unwrap_or('?'),
                _ => {
                    let at = self.number(self.signs.len());
                    self.signs[at]
                }
            })
            .collect()
    }

    fn float(&mut self) -> f64 {
        let special = [0.0, -0.0, f64::NAN, f64::INFINITY, -1e308, 1e-320, 0.7, 30.0, 1e6];
        match self.number(3) {
            0 => special[self.number(special.len())],
            1 => self.random.uniform(-1e3, 1e3),
            _ => f64::from_bits((self.random.random() * u64::MAX as f64) as u64),
        }
    }
}

#[test]
fn nothing_panics() {
    let mut words = Words { random: PythonRandom::new(7), signs: SIGNS.chars().collect() };
    let began = Instant::now();
    for round in 0..4000 {
        let text = words.text();
        let other = words.text();
        let _ = break_points(&text);
        let _ = is_russian(&text);
        let _ = written(&text, Some('x'), DecimalSign::Comma);
        let _ = constant(&text);
        if let Ok(found) = Expression::new(&text, Some('x')) {
            let _ = found.values(&[words.float(), words.float(), 0.0, -1.0]);
        }
        let _ = format_number(&text, &other, DateSystem::From1900);
        let _ = format_number(&format!("{}", words.float()), &text, DateSystem::From1904);
        let level = Level::ALL[round % 4];
        let _ = encode(&text, LevelChoice::AtLeast(level));
        let wanted = QrText { text: text.chars().take(60).collect(), width: Some(words.float()), level: Some(level) };
        let _ = draw_qr(&wanted, words.float(), words.float(), (round % 3 == 0).then(|| words.float()));
        let lines: Vec<Line> = (0..words.number(12))
            .map(|_| Line {
                text: words.text(),
                left: words.float(),
                top: words.float(),
                right: words.float(),
                bottom: words.float(),
            })
            .collect();
        let _ = paragraphs(&lines);
    }
    assert!(began.elapsed() < Duration::from_secs(120), "{:?}", began.elapsed());
}
