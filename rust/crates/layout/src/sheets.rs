//! Formats of sheets, and the style of a hand.

use std::ops::Deref;

use serde_json::{Map, Value};

use crate::settings::{SheetError, Slot, put, require};

/// Sides of a sheet, mm.
const SIDES: std::ops::RangeInclusive<f64> = 20.0..=600.0;
/// The narrowest a text may be, mm.
const LEAST_TEXT: f64 = 20.0;

/// The part of a sheet the pen gets to, mm from its top left corner.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Reach {
    /// Its left edge.
    pub left: f64,
    /// Its upper edge.
    pub top: f64,
    /// Its right edge.
    pub right: f64,
    /// Its lower edge.
    pub bottom: f64,
}

/// The values of a sheet, not looked at yet; millimetres.
#[derive(Debug, Clone, PartialEq)]
pub struct SheetSpecData {
    /// What it is called.
    pub name: String,
    /// Its width.
    pub width: f64,
    /// Its height.
    pub height: f64,
    /// Step of the printed grid; 0 is blank paper.
    pub cell: f64,
    /// Distance of the lines of text.
    pub line_step: f64,
    /// Where the first printed vertical line is, from the left edge.
    pub grid_x: f64,
    /// Where the first printed horizontal line is, from the top edge.
    pub grid_y: f64,
    /// Left margin.
    pub left: f64,
    /// Right margin.
    pub right: f64,
    /// Top margin.
    pub top: f64,
    /// Bottom margin.
    pub bottom: f64,
    /// Lines left free at the top of the first sheet, for one that is written already.
    pub skip: i64,
    /// Whether the left and right margins are swapped on even pages.
    pub mirror: bool,
    /// Whether the text starts in the very corner, without left and top margin.
    pub from_zero: bool,
    /// Strip along the left edge the plotter cannot reach, on every page.
    pub min_left: f64,
    /// The same along the right edge.
    pub min_right: f64,
    /// The same along the top edge.
    pub min_top: f64,
    /// The same along the bottom edge.
    pub min_bottom: f64,
}

impl Default for SheetSpecData {
    fn default() -> Self {
        Self {
            name: "notebook".to_owned(),
            width: 165.0,
            height: 205.0,
            cell: 5.0,
            line_step: 10.0,
            grid_x: 0.0,
            grid_y: 0.0,
            left: 15.0,
            right: 8.0,
            top: 10.0,
            bottom: 8.0,
            skip: 0,
            mirror: false,
            from_zero: false,
            min_left: 0.0,
            min_right: 0.0,
            min_top: 0.0,
            min_bottom: 0.0,
        }
    }
}

impl SheetSpecData {
    /// A format that is known by name.
    fn known(name: &str) -> Option<Self> {
        let base = Self { name: name.to_owned(), ..Self::default() };
        let blank = Self { cell: 0.0, ..base.clone() };
        Some(match name {
            "notebook" => base,
            "notebook-dense" => Self { line_step: 5.0, ..base },
            "spiral-a5" => Self { width: 148.0, ..base },
            "spiral-a4" => Self { width: 205.0, height: 290.0, left: 20.0, right: 10.0, top: 10.0, bottom: 10.0, ..base },
            "ruled" => Self { cell: 8.0, line_step: 8.0, ..base },
            "a4" => {
                Self { width: 210.0, height: 297.0, line_step: 9.0, left: 25.0, right: 15.0, top: 20.0, bottom: 20.0, ..blank }
            }
            "a5" => {
                Self { width: 148.0, height: 210.0, line_step: 8.0, left: 15.0, right: 10.0, top: 12.0, bottom: 12.0, ..blank }
            }
            // US Letter, 8.5 × 11 inches; margins and lines as A4
            "letter" => {
                Self { width: 215.9, height: 279.4, line_step: 9.0, left: 25.0, right: 15.0, top: 20.0, bottom: 20.0, ..blank }
            }
            _ => return None,
        })
    }

    fn numbers(&self) -> [(&'static str, f64); 14] {
        [
            ("width", self.width),
            ("height", self.height),
            ("cell", self.cell),
            ("line_step", self.line_step),
            ("grid_x", self.grid_x),
            ("grid_y", self.grid_y),
            ("left", self.left),
            ("right", self.right),
            ("top", self.top),
            ("bottom", self.bottom),
            ("min_left", self.min_left),
            ("min_right", self.min_right),
            ("min_top", self.min_top),
            ("min_bottom", self.min_bottom),
        ]
    }

    fn slot(&mut self, name: &str) -> Option<Slot<'_>> {
        Some(match name {
            "name" => Slot::Text(&mut self.name),
            "width" => Slot::Number(&mut self.width),
            "height" => Slot::Number(&mut self.height),
            "cell" => Slot::Number(&mut self.cell),
            "line_step" => Slot::Number(&mut self.line_step),
            "grid_x" => Slot::Number(&mut self.grid_x),
            "grid_y" => Slot::Number(&mut self.grid_y),
            "left" => Slot::Number(&mut self.left),
            "right" => Slot::Number(&mut self.right),
            "top" => Slot::Number(&mut self.top),
            "bottom" => Slot::Number(&mut self.bottom),
            "skip" => Slot::Whole(&mut self.skip),
            "mirror" => Slot::Flag(&mut self.mirror),
            "from_zero" => Slot::Flag(&mut self.from_zero),
            "min_left" => Slot::Number(&mut self.min_left),
            "min_right" => Slot::Number(&mut self.min_right),
            "min_top" => Slot::Number(&mut self.min_top),
            "min_bottom" => Slot::Number(&mut self.min_bottom),
            _ => return None,
        })
    }
}

/// A sheet on which there is room for text; it cannot be changed, only replaced.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct SheetSpec(SheetSpecData);

impl SheetSpec {
    /// The names of the formats that are known.
    pub const NAMES: [&'static str; 8] = ["notebook", "notebook-dense", "spiral-a5", "spiral-a4", "ruled", "a4", "a5", "letter"];

    /// # Errors
    ///
    /// For a value out of its range, and when there is no room for text.
    pub fn new(data: SheetSpecData) -> Result<Self, SheetError> {
        for (name, value) in data.numbers() {
            require(value.is_finite(), || format!("{name} must be a finite number"))?;
        }
        let spec = Self(data);
        let least = [spec.min_left, spec.min_right, spec.min_top, spec.min_bottom];
        require(least.iter().all(|&v| v >= 0.0), || "unreachable strips cannot be negative".to_owned())?;
        require(SIDES.contains(&spec.width) && SIDES.contains(&spec.height), || {
            "sheet sides must be within 20..600 mm".to_owned()
        })?;
        require((0.0..=50.0).contains(&spec.cell), || "the cell must be within 0..50 mm".to_owned())?;
        require((2.0..=50.0).contains(&spec.line_step), || "the line step must be within 2..50 mm".to_owned())?;
        let margins = [spec.left, spec.right, spec.top, spec.bottom];
        require(margins.iter().all(|&v| v >= 0.0), || "margins cannot be negative".to_owned())?;
        require((0..=200).contains(&spec.skip), || "lines to skip must be within 0..200".to_owned())?;
        let (left, right) = spec.margins(0);
        let wide = spec.width - left - right >= LEAST_TEXT;
        let high = spec.height - spec.top_edge() - spec.bottom.max(spec.min_bottom) >= spec.line_step;
        require(wide && high, || "the margins and the plotter's reach leave no room for text".to_owned())?;
        Ok(spec)
    }

    /// A format that is known, with some values replaced.
    ///
    /// # Errors
    ///
    /// For names that are not known, and when the result is no sheet.
    pub fn named(name: &str, overrides: &Map<String, Value>) -> Result<Self, SheetError> {
        let mut data = SheetSpecData::known(name).ok_or_else(|| SheetError::new(format!("unknown sheet: {name}")))?;
        for (name, value) in overrides {
            put(name, value, data.slot(name))?;
        }
        Self::new(data)
    }

    /// Where text may begin, from the top edge.
    #[must_use]
    pub fn top_edge(&self) -> f64 {
        let top = if self.from_zero { 0.0 } else { self.top };
        top.max(self.min_top)
    }

    /// Left and right margin of a page; the first page is 0.
    #[must_use]
    pub fn margins(&self, page: usize) -> (f64, f64) {
        let (left, right) = if self.mirror && page % 2 == 1 { (self.right, self.left) } else { (self.left, self.right) };
        let left = if self.from_zero { 0.0 } else { left };
        (left.max(self.min_left), right.max(self.min_right))
    }

    /// The same sheet, with everything the pen does not get to off limits.
    ///
    /// # Errors
    ///
    /// When there is no room left for text.
    pub fn within(&self, reach: Reach) -> Result<Self, SheetError> {
        Self::new(SheetSpecData {
            min_left: reach.left.max(0.0),
            min_top: reach.top.max(0.0),
            min_right: (self.width - reach.right).max(0.0),
            min_bottom: (self.height - reach.bottom).max(0.0),
            ..self.0.clone()
        })
    }
}

impl Deref for SheetSpec {
    type Target = SheetSpecData;

    fn deref(&self) -> &SheetSpecData {
        &self.0
    }
}

/// The values of a style, not looked at yet; lengths are multiples of the height of small letters.
#[derive(Debug, Clone, PartialEq)]
pub struct HandStyleData {
    /// Height of small letters, mm.
    pub x_height: f64,
    /// Room between letters.
    pub letter_gap: f64,
    /// Room between words.
    pub word_gap: f64,
    /// Degrees, added to the slant of the font.
    pub slant: f64,
    /// First line of a paragraph, mm.
    pub indent: f64,
    /// 0: every letter identical, 1: lively.
    pub jitter: f64,
    /// Where chance begins.
    pub seed: i64,
    /// Whether long words are divided.
    pub hyphenate: bool,
    /// How much the shape of a letter changes from one to the next.
    pub variety: f64,
    /// Whether there are lines from letter to letter.
    pub joined: bool,
    /// How much the writing lives beyond single letters: lines that rise and sink, words on a slope of their own, strokes
    /// that end early or late. 0: as the Python version writes, 1: usual.
    pub natural: f64,
}

impl Default for HandStyleData {
    fn default() -> Self {
        Self {
            x_height: 2.7,
            letter_gap: 0.28,
            word_gap: 1.9,
            slant: 6.0,
            indent: 10.0,
            jitter: 0.5,
            seed: 1,
            hyphenate: true,
            variety: 0.8,
            joined: false,
            natural: 1.0,
        }
    }
}

impl HandStyleData {
    fn slot(&mut self, name: &str) -> Option<Slot<'_>> {
        Some(match name {
            "x_height" => Slot::Number(&mut self.x_height),
            "letter_gap" => Slot::Number(&mut self.letter_gap),
            "word_gap" => Slot::Number(&mut self.word_gap),
            "slant" => Slot::Number(&mut self.slant),
            "indent" => Slot::Number(&mut self.indent),
            "jitter" => Slot::Number(&mut self.jitter),
            "seed" => Slot::Whole(&mut self.seed),
            "hyphenate" => Slot::Flag(&mut self.hyphenate),
            "variety" => Slot::Number(&mut self.variety),
            "joined" => Slot::Flag(&mut self.joined),
            "natural" => Slot::Number(&mut self.natural),
            _ => return None,
        })
    }
}

/// Size and liveliness of the letters; it cannot be changed, only replaced.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct HandStyle(HandStyleData);

impl HandStyle {
    /// # Errors
    ///
    /// For a value out of its range.
    pub fn new(data: HandStyleData) -> Result<Self, SheetError> {
        for (name, value, lo, hi) in [
            ("x_height", data.x_height, 0.8, 15.0),
            ("letter_gap", data.letter_gap, -0.5, 2.0),
            ("word_gap", data.word_gap, 0.3, 6.0),
            ("slant", data.slant, -30.0, 45.0),
            ("indent", data.indent, 0.0, 60.0),
            ("jitter", data.jitter, 0.0, 2.0),
            ("variety", data.variety, 0.0, 2.0),
            ("natural", data.natural, 0.0, 2.0),
        ] {
            require(value.is_finite(), || format!("{name} must be a finite number"))?;
            require((lo..=hi).contains(&value), || format!("{name} must be within {lo}..{hi}"))?;
        }
        Ok(Self(data))
    }

    /// The usual style with some values replaced.
    ///
    /// # Errors
    ///
    /// For names that are not known, and for a value out of its range.
    pub fn with(overrides: &Map<String, Value>) -> Result<Self, SheetError> {
        let mut data = HandStyleData::default();
        for (name, value) in overrides {
            put(name, value, data.slot(name))?;
        }
        Self::new(data)
    }

    /// How much letters are bent. Without jitter every letter is the same, whatever the variety.
    #[must_use]
    pub fn bending(&self) -> f64 {
        self.variety * (2.0 * self.jitter).min(1.0)
    }

    /// How much the writing lives beyond single letters; nor does it without jitter.
    #[must_use]
    pub fn living(&self) -> f64 {
        self.natural * (2.0 * self.jitter).min(1.0)
    }
}

impl Deref for HandStyle {
    type Target = HandStyleData;

    fn deref(&self) -> &HandStyleData {
        &self.0
    }
}
