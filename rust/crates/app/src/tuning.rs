//! The sheet's own sizes and the hand's: the fields the page has under the sheet, «Клетка и поля» and «Почерк».
//!
//! What is typed goes into the overrides of the sheet and into the style as the page keeps them, so the page and the
//! window read each other's. Unlike the page, a number out of its range is not handed to the layout: the field turns
//! red and the sheet stays as it was, so a width half typed does not throw the sheet away.

use crate::i18n::Lang;
use crate::kept::Choices;
use crate::look::{self, Look};
use crate::units::Units;
use crate::wizard::{js_number, plain};
use iced::widget::{Space, button, checkbox, column, row, text, text_input};
use iced::{Center, Element, Fill};
use serde_json::{Map, Value};
use std::collections::HashMap;
use vecscribe_layout::{HandStyleData, SheetSpec};

/// The fields shown together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Group {
    /// Under the sheet, always shown.
    Sheet,
    /// «Клетка и поля».
    Grid,
    /// «Почерк».
    Hand,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Kind {
    /// Millimetres, or inches when the window shows them.
    Length,
    /// A plain number.
    Number,
    /// A whole number.
    Whole,
}

struct Field {
    key: &'static str,
    label: &'static str,
    group: Group,
    kind: Kind,
    least: f64,
    most: f64,
}

const fn field(key: &'static str, label: &'static str, group: Group, kind: Kind, least: f64, most: f64) -> Field {
    Field { key, label, group, kind, least, most }
}

const ANY: f64 = 1e9;

/// As the checks of the sheet and of the style; the first line of the grid may be anywhere.
const FIELDS: [Field; 19] = [
    field("width", "width", Group::Sheet, Kind::Length, 20.0, 600.0),
    field("height", "height", Group::Sheet, Kind::Length, 20.0, 600.0),
    field("line_step", "lineStep", Group::Sheet, Kind::Length, 2.0, 50.0),
    field("skip", "skipLines", Group::Sheet, Kind::Whole, 0.0, 200.0),
    field("cell", "cell", Group::Grid, Kind::Length, 0.0, 50.0),
    field("grid_x", "gridX", Group::Grid, Kind::Length, -ANY, ANY),
    field("grid_y", "gridY", Group::Grid, Kind::Length, -ANY, ANY),
    field("left", "left", Group::Grid, Kind::Length, 0.0, 600.0),
    field("right", "right", Group::Grid, Kind::Length, 0.0, 600.0),
    field("top", "top", Group::Grid, Kind::Length, 0.0, 600.0),
    field("bottom", "bottom", Group::Grid, Kind::Length, 0.0, 600.0),
    field("x_height", "xHeight", Group::Hand, Kind::Length, 0.8, 15.0),
    field("letter_gap", "letterGap", Group::Hand, Kind::Number, -0.5, 2.0),
    field("word_gap", "wordGap", Group::Hand, Kind::Number, 0.3, 6.0),
    field("slant", "slant", Group::Hand, Kind::Number, -30.0, 45.0),
    field("indent", "indent", Group::Hand, Kind::Length, 0.0, 60.0),
    field("seed", "seed", Group::Hand, Kind::Whole, -ANY, ANY),
    field("jitter", "jitter", Group::Hand, Kind::Number, 0.0, 2.0),
    field("variety", "variety", Group::Hand, Kind::Number, 0.0, 2.0),
];

fn find(key: &str) -> &'static Field {
    FIELDS.iter().find(|f| f.key == key).expect("every field asked for is in the table")
}

#[derive(Debug, Clone)]
pub enum Msg {
    Typed(&'static str, String),
    Flag(&'static str, bool),
    Open(Group),
    Reset(Group),
}

/// What is being typed, and which group is open.
#[derive(Debug, Default)]
pub struct Tuning {
    typed: HashMap<&'static str, String>,
    open: Option<Group>,
    /// Lines already written on the first sheet: different every time, so not kept, as on the page.
    skip: i64,
}

/// What a number typed says, in millimetres for a length; `None` for what is not a number. A comma is a point.
fn read(kind: Kind, units: Units, typed: &str) -> Option<f64> {
    let typed = typed.trim().replace(',', ".");
    let n: f64 = typed.parse().ok().filter(|n: &f64| n.is_finite())?;
    Some(match kind {
        Kind::Length => units.parse(&typed),
        Kind::Number => n,
        Kind::Whole => n.round(),
    })
}

fn shown(kind: Kind, units: Units, v: f64) -> String {
    match kind {
        Kind::Length => units.number(v),
        Kind::Number => js_number(v),
        Kind::Whole => format!("{}", v as i64),
    }
}

impl Tuning {
    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// The overrides of the sheet with the lines to skip, for the layout.
    pub fn overrides(&self, kept: &Map<String, Value>) -> Map<String, Value> {
        let mut all = kept.clone();
        if self.skip > 0 {
            all.insert("skip".to_owned(), self.skip.into());
        }
        all
    }

    /// Another sheet: its own sizes, as the page writes the format into the fields.
    pub fn new_sheet(&mut self, choices: &mut Choices) {
        self.forget(Group::Sheet);
        self.forget(Group::Grid);
        self.skip = 0;
        choices.overrides.clear();
    }

    /// What was typed is shown again from the values, in the unit now chosen.
    pub fn forget_typed(&mut self) {
        self.typed.clear();
    }

    fn forget(&mut self, group: Group) {
        self.typed.retain(|key, _| find(key).group != group);
    }

    /// The value now in force.
    fn value(&self, f: &Field, choices: &Choices) -> f64 {
        if f.key == "skip" {
            return self.skip as f64;
        }
        let (kept, default) = if f.group == Group::Hand {
            let d = HandStyleData::default();
            let default = match f.key {
                "x_height" => d.x_height,
                "letter_gap" => d.letter_gap,
                "word_gap" => d.word_gap,
                "slant" => d.slant,
                "indent" => d.indent,
                "seed" => d.seed as f64,
                "jitter" => d.jitter,
                _ => d.variety,
            };
            (&choices.style, default)
        } else {
            let sheet = SheetSpec::named(&choices.sheet, &Map::new()).unwrap_or_default();
            let default = match f.key {
                "width" => sheet.width,
                "height" => sheet.height,
                "line_step" => sheet.line_step,
                "cell" => sheet.cell,
                "grid_x" => sheet.grid_x,
                "grid_y" => sheet.grid_y,
                "left" => sheet.left,
                "right" => sheet.right,
                "top" => sheet.top,
                _ => sheet.bottom,
            };
            (&choices.overrides, default)
        };
        kept.get(f.key).and_then(Value::as_f64).unwrap_or(default)
    }

    fn flag(choices: &Choices, key: &str) -> bool {
        let kept = if key == "mirror" { &choices.overrides } else { &choices.style };
        kept.get(key).and_then(Value::as_bool).unwrap_or(key == "hyphenate")
    }

    /// Whether what is typed in a field cannot be used.
    fn wrong(&self, f: &Field, units: Units) -> bool {
        self.typed
            .get(f.key)
            .is_some_and(|t| !t.trim().is_empty() && read(f.kind, units, t).is_none_or(|v| !(f.least..=f.most).contains(&v)))
    }

    /// Takes a message; true when the choices have changed and the sheet is to be laid out again.
    pub fn update(&mut self, msg: Msg, choices: &mut Choices) -> bool {
        let units = choices.units;
        match msg {
            Msg::Open(group) => {
                self.open = if self.open == Some(group) { None } else { Some(group) };
                false
            }
            Msg::Flag(key, on) => {
                let kept = if key == "mirror" { &mut choices.overrides } else { &mut choices.style };
                kept.insert(key.to_owned(), on.into());
                true
            }
            Msg::Reset(group) => {
                self.forget(group);
                match group {
                    Group::Hand => choices.style.clear(),
                    _ => {
                        self.forget(Group::Sheet);
                        self.skip = 0;
                        choices.overrides.clear();
                    }
                }
                true
            }
            Msg::Typed(key, typed) => {
                let f = find(key);
                let value = read(f.kind, units, &typed);
                let empty = typed.trim().is_empty();
                self.typed.insert(key, typed);
                if key == "skip" {
                    let lines = if empty { Some(0.0) } else { value.filter(|v| (f.least..=f.most).contains(v)) };
                    return lines.is_some_and(|lines| {
                        let changed = lines as i64 != self.skip;
                        self.skip = lines as i64;
                        changed
                    });
                }
                let kept = if f.group == Group::Hand { &mut choices.style } else { &mut choices.overrides };
                if empty {
                    // as the page: an empty field is not sent, so the format's or the style's own value counts
                    return kept.remove(key).is_some();
                }
                match value.filter(|v| (f.least..=f.most).contains(v)) {
                    Some(v) => {
                        let v = plain(v);
                        let changed = kept.get(key) != Some(&v);
                        kept.insert(key.to_owned(), v);
                        changed
                    }
                    None => false,
                }
            }
        }
    }

    fn label(lang: Lang, units: Units, f: &Field) -> String {
        let words = lang.t(f.label);
        if f.kind == Kind::Length && units == Units::Inches {
            words.replace("мм", units.name(lang)).replace("mm", units.name(lang))
        } else {
            words
        }
    }

    fn input<'a>(&'a self, f: &'static Field, choices: &Choices, lang: Lang, look: Look) -> Element<'a, Msg> {
        let units = choices.units;
        let value = self.typed.get(f.key).cloned().unwrap_or_else(|| shown(f.kind, units, self.value(f, choices)));
        let wrong = self.wrong(f, units);
        let range = if wrong {
            let (lo, hi) = (shown(f.kind, units, f.least), shown(f.kind, units, f.most));
            let words = if f.least <= -ANY {
                lang.own("нужно число", "a number is needed").to_owned()
            } else {
                format!("{lo} … {hi}")
            };
            text(words).size(11).color(look.bad()).into()
        } else {
            Element::from(Space::new())
        };
        column![
            text(Self::label(lang, units, f)).size(12).color(look.soft()),
            text_input("", &value)
                .on_input(move |t| Msg::Typed(f.key, t))
                .size(13)
                .padding(5)
                .style(move |t, st| look::field(t, st, wrong)),
            range,
        ]
        .spacing(3)
        .width(Fill)
        .into()
    }

    fn fields<'a>(&'a self, keys: &[&str], choices: &Choices, lang: Lang, look: Look) -> Element<'a, Msg> {
        let all = keys.iter().map(|k| self.input(find(k), choices, lang, look));
        row(all).spacing(8).into()
    }

    /// The fields always shown under the sheet: its size, the step of the lines and what is written already.
    pub fn sheet<'a>(&'a self, choices: &Choices, lang: Lang, look: Look) -> Element<'a, Msg> {
        self.fields(&["width", "height", "line_step"], choices, lang, look)
    }

    /// The lines to skip, beside «from the zero point».
    pub fn skip<'a>(&'a self, choices: &Choices, lang: Lang) -> Element<'a, Msg> {
        let f = find("skip");
        let units = choices.units;
        let value = self.typed.get(f.key).cloned().unwrap_or_else(|| shown(f.kind, units, self.value(f, choices)));
        let wrong = self.wrong(f, units);
        row![
            text(lang.t(f.label)).size(13).width(Fill),
            text_input("0", &value)
                .on_input(move |t| Msg::Typed(f.key, t))
                .size(13)
                .padding(4)
                .width(64)
                .style(move |t, st| look::field(t, st, wrong)),
        ]
        .spacing(6)
        .align_y(Center)
        .into()
    }

    /// The two groups that open, and the one that is open.
    pub fn groups<'a>(&'a self, choices: &Choices, lang: Lang, look: Look) -> Element<'a, Msg> {
        let toggle = |group: Group, key: &str| {
            let mark = if self.open == Some(group) { "▾" } else { "▸" };
            button(text(format!("{mark} {}", lang.t(key))).size(13))
                .padding([5, 10])
                .style(if self.open == Some(group) { button::primary } else { look::quiet_button(look) })
                .on_press(Msg::Open(group))
        };
        let mut all = column![row![toggle(Group::Grid, "gridAndMargins"), toggle(Group::Hand, "hand")].spacing(8)].spacing(10);
        let reset = |key: &str, group: Group| {
            button(text(lang.t(key)).size(12)).padding([5, 10]).style(look::quiet(look)).on_press(Msg::Reset(group))
        };
        let tick = |key: &'static str| {
            checkbox(Self::flag(choices, key))
                .label(lang.t(match key {
                    "mirror" => "mirror",
                    "joined" => "joined",
                    _ => "hyphenate",
                }))
                .text_size(13)
                .on_toggle(move |on| Msg::Flag(key, on))
        };
        match self.open {
            Some(Group::Grid) => {
                all = all
                    .push(self.fields(&["cell", "grid_x", "grid_y"], choices, lang, look))
                    .push(self.fields(&["left", "right", "top", "bottom"], choices, lang, look))
                    .push(tick("mirror"))
                    .push(reset("resetSheet", Group::Grid));
            }
            Some(Group::Hand) => {
                all = all
                    .push(self.fields(&["x_height", "letter_gap", "word_gap"], choices, lang, look))
                    .push(self.fields(&["slant", "indent", "seed"], choices, lang, look))
                    .push(self.fields(&["jitter", "variety"], choices, lang, look))
                    .push(tick("joined"))
                    .push(tick("hyphenate"))
                    .push(reset("resetStyle", Group::Hand));
            }
            _ => {}
        }
        all.into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices() -> Choices {
        crate::kept::choices(std::path::Path::new("/nonexistent"))
    }

    #[test]
    fn a_number_in_range_is_kept_and_one_out_of_it_is_not() {
        let (mut t, mut c) = (Tuning::default(), choices());
        assert!(t.update(Msg::Typed("width", "180".to_owned()), &mut c));
        assert_eq!(c.overrides.get("width"), Some(&Value::from(180)));
        assert!(!t.update(Msg::Typed("width", "1".to_owned()), &mut c), "a width half typed is not laid out");
        assert_eq!(c.overrides.get("width"), Some(&Value::from(180)));
        assert!(t.wrong(find("width"), Units::Mm));
        assert!(t.update(Msg::Typed("x_height", "3,5".to_owned()), &mut c), "a comma is a point");
        assert_eq!(c.style.get("x_height"), Some(&Value::from(3.5)));
        assert!(t.update(Msg::Typed("x_height", String::new()), &mut c), "an empty field gives the style's own");
        assert!(!c.style.contains_key("x_height"));
    }

    #[test]
    fn inches_are_typed_and_kept_as_millimetres() {
        let (mut t, mut c) = (Tuning::default(), Choices { units: Units::Inches, ..choices() });
        assert!(t.update(Msg::Typed("left", "1".to_owned()), &mut c));
        assert_eq!(c.overrides.get("left"), Some(&Value::from(25.4)));
        assert_eq!(Tuning::label(Lang::Ru, Units::Inches, find("width")), "Ширина, дюйм");
        t.forget_typed();
        assert_eq!(shown(Kind::Length, Units::Inches, t.value(find("left"), &c)), "1");
    }

    #[test]
    fn another_sheet_brings_its_own_sizes_and_lines_skipped_are_not_kept() {
        let (mut t, mut c) = (Tuning::default(), choices());
        t.update(Msg::Typed("width", "150".to_owned()), &mut c);
        t.update(Msg::Typed("skip", "4".to_owned()), &mut c);
        assert_eq!(t.overrides(&c.overrides).get("skip"), Some(&Value::from(4)));
        assert!(!c.overrides.contains_key("skip"));
        c.sheet = "a4".to_owned();
        t.new_sheet(&mut c);
        assert_eq!(t.value(find("width"), &c), 210.0);
        assert_eq!(t.value(find("skip"), &c), 0.0);
        t.update(Msg::Flag("mirror", true), &mut c);
        t.update(Msg::Typed("slant", "12".to_owned()), &mut c);
        t.update(Msg::Reset(Group::Hand), &mut c);
        assert!(c.style.is_empty() && c.overrides.get("mirror") == Some(&Value::Bool(true)));
    }
}
