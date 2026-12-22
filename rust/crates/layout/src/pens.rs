//! What a stroke of a sheet belongs to, and which pen each kind of it is written with.

use serde_json::{Map, Value, json};

/// What a stroke of a sheet belongs to.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub enum Part {
    /// Ordinary text, with the lines under it and through it; also in the cells of a table and below a picture.
    #[default]
    Text,
    /// A heading, with the line under it.
    Heading,
    /// A formula, wherever it stands.
    Formula,
    /// The ruled lines of a table.
    Table,
    /// A drawing, a graph, a photo or a QR code.
    Picture,
}

impl Part {
    /// All of them, in the order they are shown.
    pub const ALL: [Self; 5] = [Self::Text, Self::Heading, Self::Formula, Self::Table, Self::Picture];

    /// The word the files and the command line know it by.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Text => "text",
            Self::Heading => "heading",
            Self::Formula => "formula",
            Self::Table => "table",
            Self::Picture => "picture",
        }
    }

    /// The part known by a word.
    #[must_use]
    pub fn named(word: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|part| part.as_str() == word)
    }
}

/// How a person tells a pen from the others.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct PenLook {
    /// What it is called; empty until the person names it.
    pub name: String,
    /// Red, green and blue of its ink, for the screen.
    pub colour: [u8; 3],
}

/// Which part of a note is written with which pen. As long as nobody chose anything, pen 1 writes everything.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Pens {
    /// The pens, the first of them is pen 1.
    pub looks: [PenLook; Self::COUNT],
    /// By the place of the part in [`Part::ALL`].
    of: [u8; Part::ALL.len()],
}

impl Default for Pens {
    fn default() -> Self {
        // the ink the window has always drawn, then red, green and black, as the pens in a pencil case
        let looks = [[0x1b, 0x2f, 0x86], [0xc0, 0x39, 0x2b], [0x2e, 0x7d, 0x32], [0x1c, 0x1c, 0x1c]];
        Self { looks: looks.map(|colour| PenLook { name: String::new(), colour }), of: [1; Part::ALL.len()] }
    }
}

impl Pens {
    /// How many pens there are.
    pub const COUNT: usize = 4;
    /// The preference they are kept under.
    pub const KEY: &'static str = "pens";

    /// The number of the pen that writes a part, from 1.
    #[must_use]
    pub fn of(&self, part: Part) -> u8 {
        self.of[part as usize]
    }

    /// How a pen looks, by its number from 1; the first one for a pen that is not there.
    #[must_use]
    pub fn look(&self, pen: u8) -> &PenLook {
        usize::from(pen).checked_sub(1).and_then(|n| self.looks.get(n)).unwrap_or(&self.looks[0])
    }

    /// The numbers of the pens that have something to write, in their order.
    #[must_use]
    pub fn used(&self) -> Vec<u8> {
        (1..=Self::COUNT as u8).filter(|pen| self.of.contains(pen)).collect()
    }

    /// Gives a part to a pen; false, and nothing changes, when there is no such pen.
    pub fn give(&mut self, part: Part, pen: u8) -> bool {
        let known = (1..=Self::COUNT).contains(&usize::from(pen));
        if known {
            self.of[part as usize] = pen;
        }
        known
    }

    /// As it is kept: `{"parts": {"heading": 2, …}, "pens": [{"name": "", "colour": "#1c1c1c"}, …]}`.
    #[must_use]
    pub fn to_json(&self) -> Value {
        let parts: Map<String, Value> = Part::ALL.iter().map(|&p| (p.as_str().to_owned(), self.of(p).into())).collect();
        let looks: Vec<Value> = self
            .looks
            .iter()
            .map(|look| {
                let [r, g, b] = look.colour;
                json!({ "name": look.name, "colour": format!("#{r:02x}{g:02x}{b:02x}") })
            })
            .collect();
        json!({ "parts": parts, "pens": looks })
    }

    /// What was kept. Whatever is missing or cannot be is as if nobody had chosen it: that must never stop a sheet.
    #[must_use]
    pub fn from_json(kept: &Value) -> Self {
        let mut pens = Self::default();
        for part in Part::ALL {
            if let Some(pen) = kept["parts"][part.as_str()].as_u64().and_then(|n| u8::try_from(n).ok()) {
                pens.give(part, pen);
            }
        }
        for (look, kept) in pens.looks.iter_mut().zip(kept["pens"].as_array().into_iter().flatten()) {
            if let Some(name) = kept["name"].as_str() {
                name.clone_into(&mut look.name);
            }
            if let Some(colour) = kept["colour"].as_str().and_then(colour) {
                look.colour = colour;
            }
        }
        pens
    }
}

/// `#1f4fbf`.
fn colour(text: &str) -> Option<[u8; 3]> {
    let digits = text.strip_prefix('#').filter(|d| d.len() == 6 && d.bytes().all(|b| b.is_ascii_hexdigit()))?;
    let [_, r, g, b] = u32::from_str_radix(digits, 16).ok()?.to_be_bytes();
    Some([r, g, b])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn one_pen_writes_everything_until_somebody_chooses() {
        let pens = Pens::default();
        assert!(Part::ALL.iter().all(|&part| pens.of(part) == 1));
        assert_eq!(Pens::from_json(&Value::Null), pens);
    }

    #[test]
    fn what_was_chosen_is_kept() {
        let mut pens = Pens::default();
        assert!(pens.give(Part::Heading, 2) && pens.give(Part::Picture, 4));
        assert!(!pens.give(Part::Text, 0) && !pens.give(Part::Text, 5));
        pens.looks[1] = PenLook { name: "синяя".to_owned(), colour: [1, 2, 0xff] };
        let kept = pens.to_json();
        assert_eq!(kept["parts"], json!({"text": 1, "heading": 2, "formula": 1, "table": 1, "picture": 4}));
        assert_eq!(kept["pens"][1], json!({"name": "синяя", "colour": "#0102ff"}));
        assert_eq!(Pens::from_json(&kept), pens);
    }

    #[test]
    fn what_cannot_be_is_as_if_it_was_not_chosen() {
        let kept = json!({"parts": {"heading": 9, "formula": "2", "table": 3, "wings": 2}, "pens": [{"colour": "#+12345"}, 5]});
        let pens = Pens::from_json(&kept);
        assert_eq!(Part::ALL.map(|part| pens.of(part)), [1, 1, 1, 3, 1]);
        assert_eq!(pens.looks, Pens::default().looks);
        for kept in [json!([]), json!("x"), json!({"parts": [1], "pens": {"name": 1}})] {
            assert_eq!(Pens::from_json(&kept), Pens::default());
        }
    }

    #[test]
    fn every_part_is_found_by_its_word() {
        assert!(Part::ALL.iter().enumerate().all(|(n, &p)| Part::named(p.as_str()) == Some(p) && p as usize == n));
        assert_eq!(Part::named("wings"), None);
    }
}
