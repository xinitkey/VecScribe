//! The file of a stroke font.
//!
//! It is plain JSON, so a font can be inspected, edited or generated with any tool:
//!
//! ```json
//! {"format": "strokefont", "version": 1, "name": "...", "license": "...", "source": "...", "units": 1000,
//!  "glyphs": {"a": [[0, 0, 10, -20]]}, "more": {"a": [[[0, 0, 11, -19]]]}}
//! ```
//!
//! Coordinates are whole numbers of font units, y grows downwards and the baseline is y = 0, so capitals have a negative
//! y. Spaces have no glyph. `more` has other ways to write a letter, and may be left out.

use std::collections::BTreeMap;

use serde_json::{Map, Value, json};
use vecscribe_geometry::{Point, Stroke};

use crate::FontError;

/// How the files of stroke fonts end.
pub const EXTENSION: &str = ".strokefont";

/// Letters as pen strokes, in units of the font.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct StrokeFont {
    /// What the font is called.
    pub name: String,
    /// The strokes by the letter they draw.
    pub glyphs: BTreeMap<String, Vec<Stroke>>,
    /// Other ways to write some of the letters: a hand never writes one twice the same.
    pub more: BTreeMap<String, Vec<Vec<Stroke>>>,
    /// Units of the letters' size.
    pub units: i64,
    /// Under what terms it may be used.
    pub license: String,
    /// Where it comes from.
    pub source: String,
}

impl StrokeFont {
    /// Whether there is a glyph of a letter.
    #[must_use]
    pub fn has(&self, ch: char) -> bool {
        self.glyphs.contains_key(ch.encode_utf8(&mut [0; 4]) as &str)
    }

    /// The strokes of a letter, none when it is not there.
    #[must_use]
    pub fn strokes(&self, ch: char) -> &[Stroke] {
        self.glyphs.get(ch.encode_utf8(&mut [0; 4]) as &str).map_or(&[], Vec::as_slice)
    }

    /// Other ways to write a letter, besides [`strokes`](Self::strokes).
    #[must_use]
    pub fn others(&self, ch: char) -> &[Vec<Stroke>] {
        self.more.get(ch.encode_utf8(&mut [0; 4]) as &str).map_or(&[], Vec::as_slice)
    }

    /// The text of the file; coordinates become whole numbers.
    #[must_use]
    pub fn to_text(&self) -> String {
        let flat =
            |s: &Stroke| -> Value { s.iter().flat_map(|p| [p.x, p.y]).map(|v| json!(v.round_ties_even() as i64)).collect() };
        let glyphs: Map<String, Value> =
            self.glyphs.iter().map(|(ch, strokes)| (ch.clone(), strokes.iter().map(flat).collect())).collect();
        let mut data = json!({"format": "strokefont", "version": 1, "name": self.name, "license": self.license,
                          "source": self.source, "units": self.units, "glyphs": glyphs});
        if !self.more.is_empty() {
            let ways =
                |ways: &Vec<Vec<Stroke>>| -> Value { ways.iter().map(|w| w.iter().map(flat).collect::<Value>()).collect() };
            data["more"] = self.more.iter().map(|(ch, all)| (ch.clone(), ways(all))).collect::<Map<_, _>>().into();
        }
        format!("{data}\n")
    }

    /// Reads the text of a file; `file` is only named in errors.
    ///
    /// # Errors
    ///
    /// When it is no stroke font of a version that is known.
    pub fn from_text(text: &str, file: &str) -> Result<Self, FontError> {
        let wrong = |why: String| FontError::NotAFont { file: file.to_owned(), why };
        let data: Value = serde_json::from_str(text).map_err(|e| wrong(e.to_string()))?;
        let field = |name: &str| data.get(name).ok_or_else(|| wrong(format!("no {name}")));
        if field("format")? != "strokefont" || field("version")?.as_f64() != Some(1.0) {
            return Err(FontError::UnknownFormat(file.to_owned()));
        }
        let glyphs = field("glyphs")?.as_object().ok_or_else(|| wrong("the glyphs are no object".to_owned()))?;
        let read = |(ch, strokes): (&String, &Value)| {
            let strokes = strokes.as_array()?.iter().map(points).collect::<Option<_>>()?;
            Some((ch.clone(), strokes))
        };
        let glyphs = glyphs
            .iter()
            .map(|g| read(g).ok_or_else(|| wrong(format!("{:?}: a stroke must hold x, y pairs", g.0))))
            .collect::<Result<_, _>>()?;
        let more = match data.get("more").and_then(Value::as_object) {
            Some(more) => more
                .iter()
                .map(|(ch, ways)| {
                    let way = |way: &Value| way.as_array()?.iter().map(points).collect::<Option<Vec<Stroke>>>();
                    let ways = ways.as_array().and_then(|ways| ways.iter().map(way).collect::<Option<_>>());
                    Ok((ch.clone(), ways.ok_or_else(|| wrong(format!("{ch:?}: a stroke must hold x, y pairs")))?))
                })
                .collect::<Result<_, _>>()?,
            None => BTreeMap::new(),
        };
        let text = |v: &Value| v.as_str().map_or_else(|| v.to_string(), str::to_owned);
        let units = field("units")?;
        Ok(Self {
            name: text(field("name")?),
            glyphs,
            more,
            units: units
                .as_i64()
                .or_else(|| units.as_f64().map(|v| v as i64))
                .ok_or_else(|| wrong("the units are no number".to_owned()))?,
            license: data.get("license").map(text).unwrap_or_default(),
            source: data.get("source").map(text).unwrap_or_default(),
        })
    }
}

/// The points of x, y, x, y, ...; at least one.
pub(crate) fn points(flat: &Value) -> Option<Stroke> {
    let flat = flat.as_array()?.iter().map(Value::as_f64).collect::<Option<Vec<f64>>>()?;
    let (pairs, rest) = flat.as_chunks();
    let whole = rest.is_empty() && !pairs.is_empty();
    whole.then(|| pairs.iter().map(|&[x, y]| Point::new(x, y)).collect())
}
