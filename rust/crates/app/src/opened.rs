//! The settings of a photo or a drawing opened on its own: `photoRow` and `drawingRow` of the page.
//!
//! The fields say what the page's fields say and are read by the same `build` the files of settings go through, so a
//! value the window offers is always one the layout knows.

use iced::widget::{column, pick_list, row, slider, text};
use iced::{Element, Fill};
use serde_json::{Map, Value};
use vecscribe_drawings::DrawingOptions;
use vecscribe_photos::{Mode, PhotoOptions, Setting};

use crate::app::Choice;
use crate::figures::{DETAILS, MODES, TURNS};
use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::reach::{Kind, arrows, checkbox};

const FITS: [(&str, &str); 3] = [("whole", "fitWhole"), ("fill", "fitFill"), ("stretch", "fitStretch")];
/// The scales of a drawing the page offers, as 10:1 … 1:100; nought is as large as the sheet allows.
const SCALES: [&str; 14] = ["10", "5", "4", "2.5", "2", "1", "0.5", "0.4", "0.25", "0.2", "0.1", "0.05", "0.02", "0.01"];
const LETTERINGS: [(&str, &str); 2] = [("technical", "letteringTechnical"), ("chosen", "letteringChosen")];

/// What the fields say. They are kept while the program runs, as the page keeps its own: the next photo is drawn as
/// the last one was.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Settings {
    mode: String,
    detail: String,
    rotate: String,
    fit: String,
    dark: i32,
    size: i32,
    scale: String,
    turn: String,
    lettering: String,
    thick: bool,
}

impl Default for Settings {
    fn default() -> Self {
        let own = str::to_owned;
        Self {
            mode: own("auto"),
            detail: own("finest"),
            rotate: own("0"),
            fit: own("whole"),
            dark: 0,
            size: 100,
            scale: own("0"),
            turn: own("0"),
            lettering: own("technical"),
            thick: true,
        }
    }
}

/// A field changed.
#[derive(Debug, Clone)]
pub enum Set {
    Mode(Choice),
    Detail(Choice),
    Rotate(Choice),
    Fit(Choice),
    Dark(i32),
    Size(i32),
    /// Of a drawing.
    Scale(Choice),
    /// Of a drawing.
    Turn(Choice),
    Lettering(Choice),
    Thick(bool),
}

/// When the note is laid out again after a change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Then {
    /// A choice: at once.
    Now,
    /// A slider: once the hand rests, not at every step of it.
    Soon,
}

impl Settings {
    pub fn set(&mut self, set: Set) -> Then {
        match set {
            Set::Mode(c) => self.mode = c.key,
            Set::Detail(c) => self.detail = c.key,
            Set::Rotate(c) => self.rotate = c.key,
            Set::Fit(c) => self.fit = c.key,
            Set::Scale(c) => self.scale = c.key,
            Set::Turn(c) => self.turn = c.key,
            Set::Lettering(c) => self.lettering = c.key,
            Set::Thick(on) => self.thick = on,
            Set::Dark(dark) => {
                self.dark = dark;
                return Then::Soon;
            }
            Set::Size(size) => {
                self.size = size;
                return Then::Soon;
            }
        }
        Then::Now
    }

    /// The photo made so many times as large as it is, as its frame was stretched; within what the field allows.
    pub fn grow(&mut self, by: f64) {
        let size = (f64::from(self.size) * by + 0.5).floor().clamp(10.0, 100.0);
        self.size = size as i32;
    }

    /// How far the photo is turned clockwise, in degrees: its text is read so.
    pub fn rotate(&self) -> i32 {
        self.rotate.parse().unwrap_or(0)
    }

    /// How a photo is drawn.
    pub fn photo(&self) -> PhotoOptions {
        let text = |key: &str, value: &str| (key.to_owned(), Setting::Text(value.to_owned()));
        let number = |key: &str, value: i32| (key.to_owned(), Setting::Number(f64::from(value)));
        let values = [
            text("mode", &self.mode),
            text("detail", &self.detail),
            text("rotate", &self.rotate),
            text("fit", &self.fit),
            number("dark", self.dark),
            number("size", self.size),
        ];
        PhotoOptions::build(&values).unwrap_or_default()
    }

    /// How a drawing is drawn.
    pub fn drawing(&self) -> DrawingOptions {
        let mut values = Map::new();
        values.insert("scale".to_owned(), Value::from(self.scale.as_str()));
        values.insert("rotate".to_owned(), Value::from(self.turn.as_str()));
        values.insert("lettering".to_owned(), Value::from(self.lettering.as_str()));
        values.insert("thick".to_owned(), Value::from(self.thick));
        DrawingOptions::build(&values).unwrap_or_default()
    }

    /// The fields of a photo; `chosen` is the way an "auto" photo was drawn.
    pub fn photo_view(&self, lang: Lang, look: Look, chosen: Option<Mode>) -> Element<'_, Set> {
        let soft = look.soft();
        let label = |key: &str| text(lang.t(key)).size(12).color(soft);
        let mut mode = column![label("photoMode"), pick(lang, look, &MODES, &self.mode, Set::Mode)].spacing(4);
        if let (Some(chosen), "auto") = (chosen, self.mode.as_str()) {
            let name = MODES.iter().find(|(key, _)| *key == chosen.as_str()).map_or(chosen.as_str().to_owned(), |(_, name)| {
                let name = lang.t(name);
                name.split(':').next().unwrap_or_default().to_lowercase()
            });
            mode = mode.push(text(lang.t("photoChose").replace("{mode}", &name)).size(12).color(soft));
        }
        let turns: Vec<Choice> = TURNS.iter().map(|t| Choice::new((*t).to_owned(), format!("{t}°"))).collect();
        let turned = turns.iter().find(|c| c.key == self.rotate).cloned();
        column![
            mode,
            row![
                column![label("photoDetail"), pick(lang, look, &DETAILS, &self.detail, Set::Detail)].spacing(4).width(Fill),
                column![
                    label("photoRotate"),
                    arrows(
                        Kind::List,
                        pick_list(turns, turned, Set::Rotate).width(Fill).text_size(13).padding([7, 10]).style(look::pick(look))
                    )
                ]
                .spacing(4)
                .width(Fill),
            ]
            .spacing(10),
            column![label("photoFit"), pick(lang, look, &FITS, &self.fit, Set::Fit)].spacing(4),
            row![
                column![
                    row![label("photoDark").width(Fill), text(format!("{:+}", self.dark)).size(12).color(soft)],
                    arrows(Kind::Slider, slider(-50..=50, self.dark, Set::Dark).step(5)),
                ]
                .spacing(6)
                .width(Fill),
                column![
                    row![label("photoSize").width(Fill), text(format!("{} %", self.size)).size(12).color(soft)],
                    arrows(Kind::Slider, slider(10..=100, self.size, Set::Size)),
                ]
                .spacing(6)
                .width(Fill),
            ]
            .spacing(16),
            text(lang.t("photoHint")).size(12).color(soft),
        ]
        .spacing(10)
        .into()
    }

    /// The fields of a drawing.
    pub fn drawing_view(&self, lang: Lang, look: Look) -> Element<'_, Set> {
        let soft = look.soft();
        let label = |key: &str| text(lang.t(key)).size(12).color(soft);
        let scales: Vec<Choice> = std::iter::once(Choice::new("0".to_owned(), lang.t("scaleFit")))
            .chain(SCALES.iter().map(|s| Choice::new((*s).to_owned(), scale_name(s))))
            .collect();
        let scale = scales.iter().find(|c| c.key == self.scale).cloned();
        let turns: Vec<Choice> = TURNS.iter().map(|t| Choice::new((*t).to_owned(), format!("{t}°"))).collect();
        let turned = turns.iter().find(|c| c.key == self.turn).cloned();
        column![
            row![
                column![
                    label("drawingScale"),
                    arrows(
                        Kind::List,
                        pick_list(scales, scale, Set::Scale).width(Fill).text_size(13).padding([7, 10]).style(look::pick(look))
                    )
                ]
                .spacing(4)
                .width(Fill),
                column![
                    label("photoRotate"),
                    arrows(
                        Kind::List,
                        pick_list(turns, turned, Set::Turn).width(Fill).text_size(13).padding([7, 10]).style(look::pick(look))
                    )
                ]
                .spacing(4)
                .width(Fill),
            ]
            .spacing(10),
            column![label("drawingLettering"), pick(lang, look, &LETTERINGS, &self.lettering, Set::Lettering)].spacing(4),
            checkbox(self.thick).label(lang.t("drawingThick")).text_size(13).on_toggle(Set::Thick),
            text(lang.t("drawingHint")).size(12).color(soft),
        ]
        .spacing(10)
        .into()
    }
}

/// A list of named choices with `key` chosen.
fn pick<'a>(lang: Lang, look: Look, list: &[(&str, &str)], key: &str, on: fn(Choice) -> Set) -> Element<'a, Set> {
    let choices: Vec<Choice> = list.iter().map(|(key, name)| Choice::new((*key).to_owned(), lang.t(name))).collect();
    let chosen = choices.iter().find(|c| c.key == key).cloned();
    arrows(Kind::List, pick_list(choices, chosen, on).width(Fill).text_size(13).padding([7, 10]).style(look::pick(look)))
}

/// A scale as the page names it: 2.5:1 or 1:4.
fn scale_name(scale: &str) -> String {
    let n: f64 = scale.parse().unwrap_or(1.0);
    let short = |n: f64| format!("{}", (n * 1000.0).round() / 1000.0);
    if n >= 1.0 { format!("{}:1", short(n)) } else { format!("1:{}", short(1.0 / n)) }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vecscribe_drawings::Lettering;
    use vecscribe_photos::Fit;

    #[test]
    fn the_fields_become_the_settings_the_layout_reads() {
        let mut s = Settings::default();
        assert_eq!(s.photo(), PhotoOptions { detail: vecscribe_photos::Detail::Finest, ..PhotoOptions::default() });
        assert_eq!(s.drawing(), DrawingOptions::default());
        let choice = |key: &str| Choice::new(key.to_owned(), String::new());
        assert_eq!(s.set(Set::Mode(choice("waves"))), Then::Now);
        s.set(Set::Detail(choice("fine")));
        s.set(Set::Rotate(choice("90")));
        s.set(Set::Fit(choice("fill")));
        assert_eq!(s.set(Set::Dark(-15)), Then::Soon);
        assert_eq!(s.set(Set::Size(40)), Then::Soon);
        let photo = s.photo();
        assert_eq!((photo.mode, photo.rotate, photo.fit, photo.dark, photo.size), (Mode::Waves, 90, Fit::Fill, -15.0, 40.0));
        s.set(Set::Scale(choice("0.25")));
        s.set(Set::Turn(choice("270")));
        s.set(Set::Lettering(choice("chosen")));
        s.set(Set::Thick(false));
        let drawing = s.drawing();
        assert_eq!((drawing.scale, drawing.rotate, drawing.lettering, drawing.thick), (0.25, 270, Lettering::Chosen, false));
    }

    #[test]
    fn every_offered_value_is_one_the_layout_knows() {
        let choice = |key: &str| Choice::new(key.to_owned(), String::new());
        for (mode, _) in MODES {
            let mut s = Settings::default();
            s.set(Set::Mode(choice(mode)));
            assert_eq!(s.photo().mode.as_str(), mode);
        }
        for scale in SCALES {
            let mut s = Settings::default();
            s.set(Set::Scale(choice(scale)));
            assert!((s.drawing().scale - scale.parse::<f64>().unwrap_or_default()).abs() < 1e-12, "{scale}");
        }
        let names: Vec<String> = SCALES.iter().map(|s| scale_name(s)).collect();
        assert_eq!(names[..4], ["10:1", "5:1", "4:1", "2.5:1"]);
        assert_eq!(names[names.len() - 4..], ["1:10", "1:20", "1:50", "1:100"]);
    }
}
