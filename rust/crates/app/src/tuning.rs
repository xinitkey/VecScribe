//! The sheet's own sizes and the hand's: the fields the page has under the sheet, «Клетка и поля» and «Почерк».
//!
//! What is typed goes into the overrides of the sheet and into the style as the page keeps them, so the page and the
//! window read each other's. Unlike the page, a number out of its range is not handed to the layout: the field turns
//! red and the sheet stays as it was, so a width half typed does not throw the sheet away.

use crate::i18n::Lang;
use crate::kept::Choices;
use crate::look::{self, Look};
use crate::reach::{button, checkbox};
use crate::units::Units;
use crate::wizard::{js_number, plain};
use iced::widget::{Space, column, row, rule, text, text_input};
use iced::{Element, Fill};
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
    /// «Ручки».
    Pens,
    /// «Свой шрифт из TTF».
    Font,
    /// «Обновления».
    Updates,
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
const FIELDS: [Field; 20] = [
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
    field("natural", "natural", Group::Hand, Kind::Number, 0.0, 2.0),
];

/// How freely the program writes: three numbers of the hand under one name, for those who do not want numbers.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Manner {
    Neat,
    /// The usual numbers.
    Lively,
    Careless,
}

impl Manner {
    const ALL: [Self; 3] = [Self::Neat, Self::Lively, Self::Careless];

    fn name(self, lang: Lang) -> &'static str {
        match self {
            Self::Neat => lang.own("Аккуратно", "Neat"),
            Self::Lively => lang.own("Живо", "Natural"),
            Self::Careless => lang.own("Небрежно", "Careless"),
        }
    }

    /// The numbers it stands for.
    fn numbers(self) -> [(&'static str, f64); 3] {
        let usual = HandStyleData::default();
        let (jitter, variety, natural) = match self {
            Self::Neat => (0.3, 0.5, 0.5),
            Self::Lively => (usual.jitter, usual.variety, usual.natural),
            Self::Careless => (0.8, 1.2, 1.8),
        };
        [("jitter", jitter), ("variety", variety), ("natural", natural)]
    }
}

fn find(key: &str) -> &'static Field {
    FIELDS.iter().find(|f| f.key == key).expect("every field asked for is in the table")
}

#[derive(Debug, Clone)]
pub enum Msg {
    Typed(&'static str, String),
    Flag(&'static str, bool),
    Manner(Manner),
    Open(Group),
    Reset(Group),
}

/// What is being typed, and which groups are open.
#[derive(Debug, Default)]
pub struct Tuning {
    typed: HashMap<&'static str, String>,
    open: Vec<Group>,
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
    pub fn is_open(&self, group: Group) -> bool {
        self.open.contains(&group)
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
                "natural" => d.natural,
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
                match self.open.iter().position(|g| *g == group) {
                    Some(i) => drop(self.open.remove(i)),
                    None => self.open.push(group),
                }
                false
            }
            Msg::Flag(key, on) => {
                let kept = if key == "mirror" { &mut choices.overrides } else { &mut choices.style };
                kept.insert(key.to_owned(), on.into());
                true
            }
            Msg::Manner(manner) => {
                let changed = self.manner(choices) != Some(manner);
                for (key, value) in manner.numbers() {
                    self.typed.remove(key);
                    if manner == Manner::Lively {
                        choices.style.remove(key);
                    } else {
                        choices.style.insert(key.to_owned(), plain(value));
                    }
                }
                changed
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

    /// The manner the numbers stand for now; none when they have been set by hand.
    fn manner(&self, choices: &Choices) -> Option<Manner> {
        let now = |(key, value): (&str, f64)| (self.value(find(key), choices) - value).abs() < 1e-9;
        Manner::ALL.into_iter().find(|manner| manner.numbers().into_iter().all(now))
    }

    /// How freely to write, in words.
    pub fn manners<'a>(&self, choices: &Choices, lang: Lang, look: Look) -> Element<'a, Msg> {
        let now = self.manner(choices);
        let one = |manner: Manner| -> Element<'a, Msg> {
            let name = button(text(manner.name(lang)).size(13.5).width(Fill).center()).padding([8, 4]).width(Fill);
            let name = name.on_press(Msg::Manner(manner));
            if now == Some(manner) { name.style(look::main).into() } else { name.style(look::quiet(look)).into() }
        };
        column![
            text(lang.own("Манера письма", "Manner of writing")).size(12).color(look.soft()),
            row(Manner::ALL.map(one)).spacing(6)
        ]
        .spacing(4)
        .into()
    }

    fn label(lang: Lang, units: Units, f: &Field) -> String {
        if f.key == "natural" {
            // the page has no such number, and its words are not written by hand
            return lang.own("Неровность 0–2", "Unevenness 0–2").to_owned();
        }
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
                .size(13.5)
                .padding([7, 9])
                .style(look::number(look, wrong)),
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
    pub fn skip<'a>(&'a self, choices: &Choices, lang: Lang, look: Look) -> Element<'a, Msg> {
        self.input(find("skip"), choices, lang, look)
    }

    /// The line that opens a group and closes it, with the panel's line above.
    pub fn summary<'a>(&self, group: Group, name: String, look: Look) -> Element<'a, Msg> {
        let open = self.is_open(group);
        let face = text(format!("{}  {name}", if open { "▾" } else { "▸" })).size(13.5);
        let face = if open { face.font(look::BOLD) } else { face };
        column![
            rule::horizontal(1).style(move |_| line(look)),
            button(face).padding([2, 0]).width(Fill).style(look::plain).on_press(Msg::Open(group))
        ]
        .spacing(9)
        .into()
    }

    /// The fields of a group, when it is open.
    pub fn fields_of<'a>(&'a self, group: Group, choices: &Choices, lang: Lang, look: Look) -> Option<Element<'a, Msg>> {
        let row = |keys: &[&str]| self.fields(keys, choices, lang, look);
        let tick = |key: &'static str| {
            checkbox(Self::flag(choices, key)).label(lang.t(key)).text_size(13.5).on_toggle(move |on| Msg::Flag(key, on))
        };
        let reset =
            |key: &str| button(text(lang.t(key)).size(13.5)).padding([6, 10]).style(look::link).on_press(Msg::Reset(group));
        let fields = match group {
            _ if !self.is_open(group) => return None,
            Group::Grid => column![
                row(&["cell", "grid_x", "grid_y"]),
                row(&["left", "right", "top", "bottom"]),
                tick("mirror"),
                reset("resetSheet"),
            ],
            Group::Hand => column![
                row(&["x_height", "letter_gap", "word_gap"]),
                row(&["slant", "indent"]),
                row(&["jitter", "natural"]),
                row(&["variety", "seed"]),
                tick("joined"),
                tick("hyphenate"),
                reset("resetStyle"),
            ],
            Group::Sheet | Group::Pens | Group::Font | Group::Updates => return None,
        };
        Some(fields.spacing(10).into())
    }
}

fn line(look: Look) -> rule::Style {
    rule::Style { color: look.line(), radius: 0.0.into(), fill_mode: rule::FillMode::Full, snap: true }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn choices() -> Choices {
        crate::kept::choices(std::path::Path::new("/nonexistent"))
    }

    #[test]
    fn a_manner_of_writing_sets_its_numbers_and_the_usual_one_clears_them() {
        let (mut t, mut c) = (Tuning::default(), choices());
        assert_eq!(t.manner(&c), Some(Manner::Lively), "nothing is set yet");
        t.update(Msg::Typed("slant", "5".to_owned()), &mut c);
        t.update(Msg::Typed("jitter", "9".to_owned()), &mut c);
        for manner in [Manner::Careless, Manner::Neat] {
            assert!(t.update(Msg::Manner(manner), &mut c));
            assert_eq!(t.manner(&c), Some(manner));
            assert!(!t.wrong(find("jitter"), Units::Mm), "what was typed gives way");
            assert!(vecscribe_layout::HandStyle::with(&c.style).is_ok(), "the layout takes it");
        }
        assert!(!t.update(Msg::Manner(Manner::Neat), &mut c), "it is this one already");
        assert!(t.update(Msg::Typed("natural", "1,3".to_owned()), &mut c));
        assert_eq!(t.manner(&c), None, "numbers of one's own have no name");
        t.update(Msg::Manner(Manner::Lively), &mut c);
        assert_eq!(c.style.keys().collect::<Vec<_>>(), ["slant"], "the rest of the hand stays");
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
