//! `draw_photo`: the settings of a photo, and the photo turned, sized and drawn the way they ask.

use vecscribe_imaging::{Grey, Turn};

use vecscribe_geometry::python::{python_float, python_int};

use crate::kept::{Asked, KEPT};
use crate::open::{PhotoError, open_photo};
use crate::{
    Detail, Stroke, contours, even_drawing, hatch, is_line_art, lines, pen_drawing, py_max, py_min, shade, sharp_contours, waves,
};

/// How a photo is drawn.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Mode {
    /// Lines for a drawing, a pen drawing for everything else.
    #[default]
    Auto,
    /// Dark lines on light paper, traced.
    Lines,
    /// Only the lines of the features.
    Contours,
    /// A drawing with a pen: features, then strokes for the tones.
    Pen,
    /// One swinging line per row.
    Waves,
    /// Crossed parallel lines.
    Hatch,
    /// Rows as close as the pen is wide.
    Shade,
}

impl Mode {
    /// The word of the settings.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::Auto => "auto",
            Self::Lines => "lines",
            Self::Contours => "contours",
            Self::Pen => "pen",
            Self::Waves => "waves",
            Self::Hatch => "hatch",
            Self::Shade => "shade",
        }
    }
}

/// How a photo fills the room it is given.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Fit {
    /// All of the picture.
    #[default]
    Whole,
    /// Its edges cut off.
    Fill,
    /// Its shape changed.
    Stretch,
}

/// The settings of a photo, as `PhotoOptions` of Python.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct PhotoOptions {
    /// How it is drawn.
    pub mode: Mode,
    /// How fine.
    pub detail: Detail,
    /// -50 (lighter) to 50 (darker).
    pub dark: f64,
    /// Percent of the room on the sheet, 10 to 100.
    pub size: f64,
    /// Degrees, clockwise: 0, 90, 180 or 270.
    pub rotate: u32,
    /// How it fills the room.
    pub fit: Fit,
}

impl Default for PhotoOptions {
    fn default() -> Self {
        Self { mode: Mode::Auto, detail: Detail::Normal, dark: 0.0, size: 100.0, rotate: 0, fit: Fit::Whole }
    }
}

/// A value of a setting: written in a text, or a number of the program.
#[derive(Debug, Clone, PartialEq)]
pub enum Setting {
    /// As written.
    Text(String),
    /// A number.
    Number(f64),
}

impl PhotoOptions {
    /// `PhotoOptions.build`: from settings by name.
    ///
    /// # Errors
    /// An unknown setting or value, a number that is none, darkness or size out of range.
    pub fn build(values: &[(String, Setting)]) -> Result<Self, PhotoError> {
        const KNOWN: [&str; 6] = ["mode", "detail", "dark", "size", "rotate", "fit"];
        let mut unknown: Vec<&str> = values.iter().map(|(k, _)| k.as_str()).filter(|k| !KNOWN.contains(k)).collect();
        unknown.sort_unstable();
        if let Some(first) = unknown.first() {
            return Err(PhotoError::new(None, format!("unknown photo setting: {first}")));
        }
        let not_a_number = || PhotoError::new(None, "a photo setting is not a number");
        let (mut mode, mut detail, mut fit) = ("auto".to_owned(), "normal".to_owned(), "whole".to_owned());
        let (mut dark, mut size, mut rotate) = (0.0, 100.0, 0_i64);
        for (key, value) in values {
            let text = || match value {
                Setting::Text(t) => t.clone(),
                Setting::Number(n) => format!("{n}"),
            };
            let number = || match value {
                Setting::Text(t) => python_float(t).ok_or_else(not_a_number),
                Setting::Number(n) => Ok(*n),
            };
            match key.as_str() {
                "mode" => mode = text(),
                "detail" => detail = text(),
                "fit" => fit = text(),
                "dark" => dark = number()?,
                "size" => size = number()?,
                _ => {
                    rotate = match value {
                        Setting::Text(t) => python_int(t).ok_or_else(not_a_number)?,
                        Setting::Number(n) if n.is_finite() => n.trunc() as i64,
                        Setting::Number(_) => return Err(not_a_number()),
                    }
                }
            }
        }
        let mode = match mode.as_str() {
            "auto" => Some(Mode::Auto),
            "lines" => Some(Mode::Lines),
            "contours" => Some(Mode::Contours),
            "pen" => Some(Mode::Pen),
            "waves" => Some(Mode::Waves),
            "hatch" => Some(Mode::Hatch),
            "shade" => Some(Mode::Shade),
            _ => None,
        };
        let detail = match detail.as_str() {
            "coarse" => Some(Detail::Coarse),
            "normal" => Some(Detail::Normal),
            "fine" => Some(Detail::Fine),
            "finest" => Some(Detail::Finest),
            _ => None,
        };
        let fit = match fit.as_str() {
            "whole" => Some(Fit::Whole),
            "fill" => Some(Fit::Fill),
            "stretch" => Some(Fit::Stretch),
            _ => None,
        };
        let (Some(mode), Some(detail), Some(fit), true) = (mode, detail, fit, [0, 90, 180, 270].contains(&rotate)) else {
            return Err(PhotoError::new(None, "unknown photo setting"));
        };
        if !((-50.0..=50.0).contains(&dark) && (10.0..=100.0).contains(&size)) {
            return Err(PhotoError::new(None, "photo: darkness must be within -50..50, size within 10..100 %"));
        }
        Ok(Self { mode, detail, dark, size, rotate: rotate as u32, fit })
    }
}

/// `_cropped`: the middle of the picture with this width to height.
fn cropped(image: &Grey, shape: f64) -> Grey {
    let (iw, ih) = (image.width(), image.height());
    let w = iw.min(((ih as f64 * shape).round_ties_even() as usize).max(1));
    let h = ih.min(((iw as f64 / shape).round_ties_even() as usize).max(1));
    image.cropped((iw - w) / 2, (ih - h) / 2, w, h)
}

/// `chosen_mode`: lines for a drawing, a pen drawing for everything else, unless one is asked for.
pub fn chosen_mode(image: &Grey, options: &PhotoOptions) -> Mode {
    match options.mode {
        Mode::Auto if is_line_art(image) => Mode::Lines,
        Mode::Auto => Mode::Pen,
        asked => asked,
    }
}

/// A photo drawn: strokes in mm from its top left corner, and its size on paper.
#[derive(Debug, Clone, PartialEq)]
pub struct DrawnPhoto {
    /// Within the size.
    pub strokes: Vec<Stroke>,
    /// mm.
    pub width: f64,
    /// mm.
    pub height: f64,
}

/// `draw_photo`: as large as `width` × `height` mm allow, turned, sized and drawn as the settings ask.
///
/// # Errors
/// What `open_photo` refuses, and a photo with nothing dark enough to draw.
pub fn draw_photo(data: &[u8], options: &PhotoOptions, width: f64, height: f64) -> Result<DrawnPhoto, PhotoError> {
    draw_opened_photo(data, open_photo(data)?, options, width, height)
}

/// [`draw_photo`] with the picture [`open_photo`] has made of the same bytes, for who has opened it already.
///
/// # Errors
/// A photo with nothing dark enough to draw.
pub fn draw_opened_photo(
    data: &[u8],
    mut image: Grey,
    options: &PhotoOptions,
    width: f64,
    height: f64,
) -> Result<DrawnPhoto, PhotoError> {
    image = match options.rotate {
        90 => image.turned(Turn::Right),
        180 => image.turned(Turn::Over),
        270 => image.turned(Turn::Left),
        _ => image,
    };
    let (mut w, mut h) = (width * options.size / 100.0, height * options.size / 100.0);
    match options.fit {
        Fit::Whole => {
            let scale = py_min(w / image.width() as f64, h / image.height() as f64);
            (w, h) = (image.width() as f64 * scale, image.height() as f64 * scale);
        }
        Fit::Fill => image = cropped(&image, w / h),
        Fit::Stretch => {}
    }
    KEPT.or_draw(Asked::new(data, *options, (w, h)), || drawn_photo(&image, options, w, h))
}

/// The photo as large as it stands on paper.
fn drawn_photo(image: &Grey, options: &PhotoOptions, w: f64, h: f64) -> Result<DrawnPhoto, PhotoError> {
    let (detail, dark) = (options.detail, options.dark);
    let drawn = match chosen_mode(image, options) {
        Mode::Lines => lines(image, detail, dark, w, h),
        Mode::Waves => waves(image, detail, dark, w, h),
        Mode::Hatch => hatch(image, detail, dark, w, h),
        Mode::Shade => shade(image, detail, dark, w, h),
        Mode::Contours if detail == Detail::Finest => sharp_contours(image, dark, w, h),
        Mode::Pen | Mode::Auto if detail == Detail::Finest => even_drawing(image, dark, w, h),
        Mode::Contours => contours(image, detail, dark, w, h),
        Mode::Pen | Mode::Auto => pen_drawing(image, detail, dark, w, h),
    };
    let strokes: Vec<Stroke> = drawn
        .into_iter()
        .filter(|s| !s.is_empty())
        .map(|s| s.into_iter().map(|(x, y)| (py_min(py_max(x, 0.0), w), py_min(py_max(y, 0.0), h))).collect())
        .collect();
    if strokes.is_empty() {
        return Err(PhotoError::new(Some("photo_faint"), "nothing dark enough to draw was found: make it darker"));
    }
    Ok(DrawnPhoto { strokes, width: w, height: h })
}
