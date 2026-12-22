//! Pictures that stand in the text (`web/picture.js`): `![caption](file.jpg){width=60 mode=waves align=right}`.
//!
//! The same line is read by the text crate when the note is laid out.

use iced::widget::{Space, column, container, pick_list, row, slider, text, text_input};
use iced::{Center, Element, Fill};

use crate::app::Choice;
use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::reach::{Kind, arrows, button};

/// The options a picture line keeps, in the order they are written.
const ORDER: [&str; 10] = ["width", "dark", "detail", "mode", "rotate", "thick", "x", "y", "sheet", "align"];

/// A picture line.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Figure {
    pub caption: String,
    /// The name of its file among the pictures the program keeps.
    pub name: String,
    /// `width=60` and so on; the last of a key counts.
    options: Vec<(String, String)>,
}

impl Figure {
    pub fn new(name: &str) -> Self {
        Self { caption: String::new(), name: name.to_owned(), options: Vec::new() }
    }

    /// What an option says; empty when nothing.
    pub fn get(&self, key: &str) -> &str {
        self.options.iter().find(|(k, _)| k == key).map_or("", |(_, v)| v.as_str())
    }

    /// Sets an option; empty takes it away.
    pub fn set(&mut self, key: &str, value: &str) {
        self.options.retain(|(k, _)| k != key);
        if !value.is_empty() {
            self.options.push((key.to_owned(), value.to_owned()));
        }
    }

    /// Puts it at a place of its own on a sheet, counted from 1; none: back into the text.
    pub fn put(&mut self, spot: Option<Spot>) {
        let say = |v: Option<String>| v.unwrap_or_default();
        self.set("x", &say(spot.map(|s| s.x.to_string())));
        self.set("y", &say(spot.map(|s| s.y.to_string())));
        self.set("sheet", &say(spot.map(|s| s.sheet.to_string())));
        if spot.is_some() {
            self.set("align", "");
        }
    }

    /// Whether the line says a place of its own.
    fn is_free(&self) -> bool {
        let says = |key| millimetres(self.get(key)).is_some();
        says("x") && says("y")
    }

    /// A drawing, not a photo: it has no options of a photo.
    pub fn is_drawing(&self) -> bool {
        let lower = self.name.to_lowercase();
        lower.ends_with(".dxf") || lower.ends_with(".svg")
    }

    /// The line of the picture in the text.
    pub fn write(&self) -> String {
        let caption: String = self.caption.chars().filter(|c| !matches!(c, '[' | ']' | '\n')).collect();
        let options: Vec<String> = ORDER
            .iter()
            .filter(|&&key| !self.get(key).is_empty() && !(key == "align" && self.get(key) == "center"))
            .map(|key| format!("{key}={}", self.get(key)))
            .collect();
        let options = if options.is_empty() { String::new() } else { format!("{{{}}}", options.join(" ")) };
        format!("![{caption}]({}){options}", self.name)
    }
}

/// A place of its own on a sheet: mm from its left edge and its top.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Spot {
    /// Counted from 1.
    pub sheet: usize,
    pub x: f64,
    pub y: f64,
}

/// Whether a name is of a picture the program draws.
pub fn is_picture_file(name: &str) -> bool {
    let lower = name.to_lowercase();
    [".jpg", ".jpeg", ".png", ".webp", ".bmp", ".gif", ".tif", ".tiff", ".dxf", ".svg"].iter().any(|end| lower.ends_with(end))
}

/// `^\s*!\[([^\]]*)\]\(([^()\s]+)\)(?:\{([^{}]*)\})?\s*$` with a file of a picture.
pub fn picture_line(line: &str) -> Option<Figure> {
    let (caption, rest) = line.trim().strip_prefix("![")?.split_once(']')?;
    let rest = rest.strip_prefix('(')?;
    let (name, rest) = rest.split_at(rest.find(|c: char| matches!(c, '(' | ')') || c.is_whitespace())?);
    let rest = rest.strip_prefix(')').filter(|_| !name.is_empty())?;
    let options = match rest {
        "" => "",
        _ => rest.strip_prefix('{')?.strip_suffix('}').filter(|inside| !inside.contains(['{', '}']))?,
    };
    if name.contains("://") || !is_picture_file(name) {
        return None;
    }
    let mut figure = Figure::new(name);
    figure.caption = caption.to_owned();
    for part in options.split_whitespace() {
        if let Some((key, value)) = part.split_once('=').filter(|(key, _)| !key.is_empty()) {
            match figure.options.iter_mut().find(|(k, _)| k == key) {
                Some(kept) => kept.1 = value.to_owned(),
                None => figure.options.push((key.to_owned(), value.to_owned())),
            }
        }
    }
    Some(figure)
}

/// The pictures of a text and their lines.
pub fn pictures_of(text: &str) -> Vec<(usize, Figure)> {
    text.split('\n').enumerate().filter_map(|(at, line)| picture_line(line).map(|figure| (at, figure))).collect()
}

/// The text with line `at` put as `line`, or taken away.
pub fn changed_line(text: &str, at: usize, line: Option<&str>) -> String {
    let Some(line) = line else { return remove_lines(text, at, at + 1) };
    let mut lines: Vec<&str> = text.split('\n').collect();
    if let Some(old) = lines.get_mut(at) {
        *old = line;
    }
    lines.join("\n")
}

/// The text without lines `a..b`; of the blank lines around them one is left.
pub fn remove_lines(text: &str, a: usize, b: usize) -> String {
    let mut lines: Vec<&str> = text.split('\n').collect();
    let (a, b) = (a.min(lines.len()), b.min(lines.len()));
    lines.drain(a..b);
    let blank = |line: Option<&&str>| line.is_none_or(|line| line.trim().is_empty());
    if a > 0 && blank(lines.get(a - 1)) && blank(lines.get(a)) && lines.len() > 1 {
        lines.remove(a - 1);
    }
    lines.join("\n")
}

// ---- the dialog ---------------------------------------------------------------------------------------------------

/// Of the choice of places: anywhere on the sheet.
const FREE: &str = "free";
const ALIGNS: [(&str, &str); 3] = [("left", "alignLeft"), ("center", "alignCenter"), ("right", "alignRight")];
pub(crate) const TURNS: [&str; 4] = ["0", "90", "180", "270"];
pub(crate) const MODES: [(&str, &str); 7] = [
    ("auto", "photoAuto"),
    ("pen", "photoPen"),
    ("contours", "photoContours"),
    ("lines", "photoLines"),
    ("waves", "photoWaves"),
    ("hatch", "photoHatch"),
    ("shade", "photoShade"),
];
pub(crate) const DETAILS: [(&str, &str); 4] =
    [("coarse", "detailCoarse"), ("normal", "detailNormal"), ("fine", "detailFine"), ("finest", "detailFinest")];

/// The settings of one picture of the text.
pub struct Dialog {
    /// The line of the picture in the text.
    pub at: usize,
    figure: Figure,
    caption: String,
    width: String,
    /// A side, or [`FREE`].
    align: String,
    /// What the fields of a free place say: from the left, from the top, the sheet.
    x: String,
    y: String,
    sheet: String,
    rotate: String,
    mode: String,
    detail: String,
    dark: i32,
    /// Its text is being read.
    pub reading: bool,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Caption(String),
    Width(String),
    Align(Choice),
    X(String),
    Y(String),
    Sheet(String),
    Rotate(Choice),
    Mode(Choice),
    Detail(Choice),
    Dark(i32),
    Save,
    Remove,
    /// The picture drawn on its own, out of the text.
    Alone,
    /// What is written on it in its place.
    Read,
    Cancel,
}

/// What the window does after a message of the dialog.
pub enum Outcome {
    Stay,
    /// The new line of the picture.
    Save(String),
    Remove,
    /// The line taken away and the picture of this name opened.
    Alone(String),
    /// The text of the picture of this name, turned so many degrees, is read.
    Read(String, i32),
    Cancel,
}

/// `![...](...)`, with what the field says: a width in mm more than nothing, comma or point.
fn width_of(typed: &str) -> Option<f64> {
    length_of(typed).filter(|w| *w > 0.0)
}

/// A number of mm, with a comma or a point.
fn millimetres(typed: &str) -> Option<f64> {
    let typed = typed.trim();
    let bare = typed.strip_suffix("mm").unwrap_or(typed).replace(',', ".");
    bare.parse::<f64>().ok().filter(|v| v.is_finite())
}

/// The same from an edge of the sheet inwards.
fn length_of(typed: &str) -> Option<f64> {
    millimetres(typed).filter(|v| *v >= 0.0)
}

fn sheet_of(typed: &str) -> Option<usize> {
    typed.trim().parse().ok().filter(|n| *n > 0)
}

impl Dialog {
    /// `spot` is where it stands on its sheet now: there it stays when it is taken out of the text.
    pub fn new(at: usize, figure: Figure, spot: Option<Spot>) -> Self {
        let or = |value: &str, default: &str| if value.is_empty() { default.to_owned() } else { value.to_owned() };
        let tenth = |v: f64| ((v * 10.0).round() / 10.0).to_string();
        let now = |v: Option<String>, default: &str| v.unwrap_or_else(|| default.to_owned());
        let free = figure.is_free();
        Self {
            x: or(figure.get("x"), &now(spot.map(|s| tenth(s.x)), "20")),
            y: or(figure.get("y"), &now(spot.map(|s| tenth(s.y)), "20")),
            sheet: or(figure.get("sheet"), &now(spot.filter(|_| !free).map(|s| s.sheet.to_string()), "1")),
            at,
            caption: figure.caption.clone(),
            width: figure.get("width").to_owned(),
            align: if free { FREE.to_owned() } else { or(figure.get("align"), "center") },
            rotate: or(figure.get("rotate"), "0"),
            mode: or(figure.get("mode"), "auto"),
            detail: or(figure.get("detail"), "normal"),
            dark: figure.get("dark").parse().unwrap_or(0),
            reading: false,
            figure,
        }
    }

    pub fn update(&mut self, msg: Msg) -> Outcome {
        match msg {
            Msg::Caption(caption) => self.caption = caption,
            Msg::Width(width) => self.width = width,
            Msg::Align(choice) => self.align = choice.key,
            Msg::X(x) => self.x = x,
            Msg::Y(y) => self.y = y,
            Msg::Sheet(sheet) => self.sheet = sheet,
            Msg::Rotate(choice) => self.rotate = choice.key,
            Msg::Mode(choice) => self.mode = choice.key,
            Msg::Detail(choice) => self.detail = choice.key,
            Msg::Dark(dark) => self.dark = dark,
            Msg::Save => return Outcome::Save(self.written()),
            Msg::Remove => return Outcome::Remove,
            Msg::Alone => return Outcome::Alone(self.figure.name.clone()),
            Msg::Read if self.reading => {}
            Msg::Read => {
                self.reading = true;
                return Outcome::Read(self.figure.name.clone(), self.rotate.parse().unwrap_or(0));
            }
            Msg::Cancel => return Outcome::Cancel,
        }
        Outcome::Stay
    }

    /// The line as the fields say.
    fn written(&self) -> String {
        let mut f = self.figure.clone();
        f.caption = self.caption.clone();
        if !f.is_drawing() {
            f.set("mode", if self.mode == "auto" { "" } else { &self.mode });
            f.set("detail", if self.detail == "normal" { "" } else { &self.detail });
            f.set("dark", &if self.dark == 0 { String::new() } else { self.dark.to_string() });
        }
        f.set("width", &width_of(&self.width).map(|w| format!("{w}")).unwrap_or_default());
        if self.align == FREE {
            // a field that says nothing leaves its place as it was
            let x = length_of(&self.x).or_else(|| length_of(f.get("x"))).unwrap_or(0.0);
            let y = length_of(&self.y).or_else(|| length_of(f.get("y"))).unwrap_or(0.0);
            let sheet = sheet_of(&self.sheet).or_else(|| sheet_of(f.get("sheet"))).unwrap_or(1);
            f.put(Some(Spot { sheet, x, y }));
        } else {
            f.put(None);
            f.set("align", &self.align);
        }
        f.set("rotate", if self.rotate == "0" { "" } else { &self.rotate });
        f.write()
    }

    pub fn view(&self, lang: Lang, look: Look) -> Element<'_, Msg> {
        let soft = look.soft();
        let label = |key: &str| text(lang.t(key)).size(12).color(soft);
        let choices = |list: &[(&str, &str)]| -> Vec<Choice> {
            list.iter().map(|(key, name)| Choice::new((*key).to_owned(), lang.t(name))).collect()
        };
        let pick = |list: Vec<Choice>, key: &str, on: fn(Choice) -> Msg, width: iced::Length| {
            let chosen = list.iter().find(|c| c.key == key).cloned();
            arrows(Kind::List, pick_list(list, chosen, on).width(width).text_size(13).padding([7, 10]).style(look::pick(look)))
        };
        let wrong = !self.width.trim().is_empty() && width_of(&self.width).is_none();
        let width = text_input(&lang.t("pictureAuto"), &self.width)
            .on_input(Msg::Width)
            .size(13)
            .padding(6)
            .width(110)
            .style(look::number(look, wrong));
        let mut aligns = choices(&ALIGNS);
        aligns.push(Choice::new(FREE.to_owned(), lang.own("свободно на листе", "anywhere on the sheet").to_owned()));
        let turns = TURNS.iter().map(|t| Choice::new((*t).to_owned(), format!("{t}°"))).collect();
        let mut body = column![
            row![text(lang.t("pictureTitle")).size(19), text(self.figure.name.as_str()).size(12).color(soft).width(Fill),]
                .spacing(12)
                .align_y(Center),
            column![
                label("pictureCaption"),
                text_input("", &self.caption).style(look::input(look)).on_input(Msg::Caption).size(14).padding(7)
            ]
            .spacing(4),
            row![
                column![label("pictureWidth"), width].spacing(4),
                column![label("pictureAlign"), pick(aligns, &self.align, Msg::Align, iced::Shrink)].spacing(4),
                column![label("photoRotate"), pick(turns, &self.rotate, Msg::Rotate, iced::Shrink)].spacing(4),
            ]
            .spacing(12),
        ]
        .spacing(14);
        if self.align == FREE {
            let own = |ru, en| text(lang.own(ru, en)).size(12).color(soft);
            let field = |value: &str, wrong: bool, on: fn(String) -> Msg| {
                text_input("", value).on_input(on).size(13).padding(6).width(110).style(look::number(look, wrong))
            };
            body = body.push(
                row![
                    column![own("От левого края, мм", "From the left, mm"), field(&self.x, length_of(&self.x).is_none(), Msg::X)]
                        .spacing(4),
                    column![own("От верха, мм", "From the top, mm"), field(&self.y, length_of(&self.y).is_none(), Msg::Y)]
                        .spacing(4),
                    column![own("Лист", "Sheet"), field(&self.sheet, sheet_of(&self.sheet).is_none(), Msg::Sheet)].spacing(4),
                ]
                .spacing(12),
            );
            body = body.push(own(
                "Текст обходит рисунок. Его можно и просто перетащить на листе.",
                "The text goes around the picture. It can also be dragged on the sheet.",
            ));
        }
        if !self.figure.is_drawing() {
            body = body.push(column![label("photoMode"), pick(choices(&MODES), &self.mode, Msg::Mode, Fill)].spacing(4));
            let read = lang.t(if self.reading { "readingText" } else { "pictureRead" });
            body = body.push(
                column![
                    button(text(read).size(13).width(Fill).center())
                        .padding([7, 12])
                        .width(Fill)
                        .style(look::quiet(look))
                        .on_press_maybe((!self.reading).then_some(Msg::Read)),
                    text(lang.t("readTextHint")).size(12).color(soft),
                ]
                .spacing(4),
            );
            body = body.push(
                row![
                    column![label("photoDetail"), pick(choices(&DETAILS), &self.detail, Msg::Detail, iced::Shrink)].spacing(4),
                    column![
                        row![label("photoDark").width(Fill), text(format!("{:+}", self.dark)).size(12).color(soft)],
                        arrows(Kind::Slider, slider(-50..=50, self.dark, Msg::Dark).step(5)),
                    ]
                    .spacing(8)
                    .width(Fill),
                ]
                .spacing(16)
                .align_y(Center),
            );
        }
        let quiet = |key: String, msg: Msg| button(text(key).size(13)).padding([7, 12]).style(look::quiet(look)).on_press(msg);
        body = body.push(
            row![
                quiet(lang.t("pictureRemove"), Msg::Remove),
                quiet(lang.own("Рисовать отдельно", "Draw it on its own").to_owned(), Msg::Alone),
                Space::new().width(Fill),
                quiet(lang.t("tableCancel"), Msg::Cancel),
                button(text(lang.t("tableSave")).size(13)).padding([7, 18]).style(look::main).on_press(Msg::Save),
            ]
            .spacing(8)
            .align_y(Center),
        );
        container(body).padding(22).width(560).style(look::dialog(look)).into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::tabler::put_lines;
    use vecscribe_text::markdown::parse_markdown;
    use vecscribe_text::model::{Figure as Drawn, Kind};

    const LINES: [&str; 44] = [
        "![](a.png)",
        "![cap](a.PNG)",
        "  ![cap](a.jpg){width=60}  ",
        "![c](a.jpg){width=60mm align=right mode=waves}",
        "![c](a.jpg){width=6,5 align=left}",
        "![c](a.jpg){width=-3}",
        "![c](a.jpg){width=0}",
        "![c](a.jpg){width=1e9}",
        "![c](a.jpg){align=up}",
        "![c](a.jpg){align=center}",
        "![c](http://x/a.jpg)",
        "![c](https://x/a.jpg)",
        "![c](a.txt)",
        "![c](a)",
        "![c](my file.png)",
        "![c](a.png){}",
        "![c](a.png){ width = 5 }",
        "![c](a.png){dark=10 dark=20}",
        "![c](a.png){bogus=1 thick=true rotate=90 detail=fine}",
        "![c [x]](a.png)",
        "text ![c](a.png)",
        "![c](a.png) text",
        "![c](a.png){width=60}{x}",
        "![c](dir/a.png)",
        "![c](a.svg){thick=false}",
        "![c](a.dxf){rotate=90}",
        "![](a.png){width=}",
        "![c](a.png){mode=}",
        "![c](a.heic)",
        "![c](a.pdf)",
        "![c](a.GIF)",
        "![c](a.tif)",
        "![c](a.TIFF)",
        "![c](a.webp)",
        "![c](a.bmp)",
        "![c](a.jpeg)",
        "![a](b.png){width=60 width=70}",
        "![подпись **x**](Мой-рисунок.png){width=60 dark=-10 detail=fine mode=waves rotate=90 thick=true align=right}",
        "[c](a.png)",
        "!(a.png)",
        "",
        "   ",
        "![c](a.png)\t",
        "![c](a.png){width=60 align=left mode=hatch dark=5 detail=coarse rotate=180 thick=false}",
    ];

    /// The pictures the note finds in a text.
    fn drawn(text: &str) -> Vec<String> {
        let blocks = parse_markdown(text).expect("read");
        blocks
            .iter()
            .filter_map(|b| match &b.kind {
                Kind::Picture(Drawn::Picture(p)) => Some(p.name.clone()),
                _ => None,
            })
            .collect()
    }

    #[test]
    fn the_editor_and_the_note_agree_on_what_is_a_picture_line() {
        let read: Vec<Option<Figure>> = LINES.iter().map(|line| picture_line(line)).collect();
        assert!(read.iter().filter(|f| f.is_some()).count() > 25 && read.iter().filter(|f| f.is_none()).count() > 10);
        for (line, figure) in LINES.iter().zip(&read) {
            let theirs = drawn(line);
            assert_eq!(figure.as_ref().map(|f| vec![f.name.clone()]).unwrap_or_default(), theirs, "{line:?}");
            if let Some(figure) = figure {
                assert_eq!(drawn(&figure.write()), theirs, "written again: {line:?}");
                assert_eq!(picture_line(&figure.write()).map(|f| f.write()), Some(figure.write()));
            }
        }
        let f = picture_line("![a](b.png){width=60 width=70 bogus=1}").expect("a picture");
        assert_eq!((f.get("width"), f.write()), ("70", "![a](b.png){width=70}".to_owned()));
        let mut f = Figure::new("a.png");
        f.caption = "a [b]\nc".to_owned();
        f.set("align", "center");
        assert_eq!(f.write(), "![a bc](a.png)");
        for (key, value) in [("align", "right"), ("thick", "false"), ("rotate", "270"), ("mode", "shade"), ("detail", "fine")] {
            f.set(key, value);
        }
        f.set("dark", "-20");
        f.set("width", "60");
        f.caption = "x".to_owned();
        assert_eq!(f.write(), "![x](a.png){width=60 dark=-20 detail=fine mode=shade rotate=270 thick=false align=right}");
    }

    #[test]
    fn the_dialog_writes_what_its_fields_say() {
        let figure = picture_line("![старая](a.png){width=60 mode=waves dark=10 bogus=1}").expect("a picture");
        let mut d = Dialog::new(4, figure, None);
        assert_eq!((d.align.as_str(), d.rotate.as_str(), d.mode.as_str(), d.dark), ("center", "0", "waves", 10));
        for msg in [
            Msg::Caption("Схема".into()),
            Msg::Width("72,5".into()),
            Msg::Align(Choice::new("right".into(), String::new())),
            Msg::Rotate(Choice::new("90".into(), String::new())),
            Msg::Mode(Choice::new("auto".into(), String::new())),
            Msg::Dark(0),
        ] {
            assert!(matches!(d.update(msg), Outcome::Stay));
        }
        let Outcome::Save(line) = d.update(Msg::Save) else { panic!("saved") };
        assert_eq!(line, "![Схема](a.png){width=72.5 rotate=90 align=right}");
        let mut d = Dialog::new(0, picture_line("![](b.svg){mode=lines}").expect("a drawing"), None);
        let _ = d.update(Msg::Width("0".into()));
        let Outcome::Save(line) = d.update(Msg::Save) else { panic!("saved") };
        assert_eq!(line, "![](b.svg){mode=lines}", "a drawing keeps what it had, a width of nothing is none");
        assert!(matches!(d.update(Msg::Alone), Outcome::Alone(name) if name == "b.svg"));
    }

    #[test]
    fn the_dialog_takes_a_picture_out_of_the_text_and_back() {
        let free = || Msg::Align(Choice::new(FREE.into(), String::new()));
        let line = |d: &mut Dialog| match d.update(Msg::Save) {
            Outcome::Save(line) => line,
            _ => panic!("saved"),
        };
        let figure = picture_line("![a](a.png){width=60 align=right}").expect("a picture");
        let mut d = Dialog::new(0, figure, Some(Spot { sheet: 2, x: 31.26, y: 40.0 }));
        assert_eq!(line(&mut d), "![a](a.png){width=60 align=right}", "its place on the sheet is not said unasked");
        let _ = d.update(free());
        assert_eq!(line(&mut d), "![a](a.png){width=60 x=31.3 y=40 sheet=2}", "it stays where it was");
        for msg in [Msg::X("12,5".into()), Msg::Y("oops".into()), Msg::Sheet("0".into())] {
            let _ = d.update(msg);
        }
        assert_eq!(line(&mut d), "![a](a.png){width=60 x=12.5 y=0 sheet=1}");
        // the line of a free picture says more than where it is drawn, and a wrong field leaves what it said
        let figure = picture_line("![a](a.png){x=300 y=40mm sheet=7}").expect("a picture");
        let mut d = Dialog::new(0, figure.clone(), Some(Spot { sheet: 1, x: 100.0, y: 40.0 }));
        assert_eq!((d.align.as_str(), d.x.as_str(), d.sheet.as_str()), (FREE, "300", "7"));
        let _ = d.update(Msg::X("-".into()));
        assert_eq!(line(&mut d), "![a](a.png){x=300 y=40 sheet=7}");
        let _ = d.update(Msg::Align(Choice::new("left".into(), String::new())));
        assert_eq!(line(&mut d), "![a](a.png){align=left}");
    }

    #[test]
    fn the_pictures_of_a_text_are_found_by_line() {
        let text = "# Тема\n\n![один](a.png){width=60}\n\nтекст ![не](b.png) тут\n\n![](c.svg)\n![два](d.jpg){align=right}\n```\n![в коде](e.png)\n```\n\n![x](http://x/y.png)\n\n![](f.txt)\n\n  ![с отступом](g.png)  \n";
        let found = pictures_of(text);
        assert_eq!(found.iter().map(|(_, f)| f.name.as_str()).collect::<Vec<_>>(), ["a.png", "c.svg", "d.jpg", "e.png", "g.png"]);
        assert_eq!(found.iter().map(|(at, _)| *at).collect::<Vec<_>>(), [2, 6, 7, 9, 16]);
        assert!(pictures_of("").is_empty() && pictures_of("\n\n").is_empty());
        assert_eq!(changed_line("a\nb\nc", 1, None), "a\nc");
        assert_eq!(changed_line("a\n\nb\n\nc", 2, None), "a\n\nc", "one blank line is left");
        assert_eq!(changed_line("a\n\nb", 2, None), "a");
        assert_eq!(remove_lines("x\n\n| a |\n|---|\n\ny", 2, 4), "x\n\ny");
        assert_eq!(changed_line("a\nb\nc", 1, Some("x")), "a\nx\nc");
    }

    #[test]
    fn a_picture_is_put_in_a_block_of_its_own_at_the_cursor() {
        let line = "![](new.png)".to_owned();
        let texts = [
            "",
            "abc",
            "abc\ndef",
            "abc\n\ndef",
            "abc\n\n",
            "\n\n\n",
            "   ",
            "один абзац\nс двумя строками\n\nвторой",
            "a\n![](old.png)\nb",
        ];
        for text in texts {
            for cursor in [0, 1, text.len() / 2, text.len().saturating_sub(1), text.len()] {
                let result = put_lines(text, cursor, std::slice::from_ref(&line));
                let lines: Vec<&str> = result.split('\n').collect();
                assert_eq!(lines.iter().filter(|l| **l == line).count(), 1, "{text:?} {cursor}");
                let at = lines.iter().position(|l| *l == line).expect("put");
                assert!((1..=3).contains(&(lines.len() - text.split('\n').count())), "{text:?} {cursor}");
                if at > 0 && !text.trim().is_empty() {
                    assert!(lines[at - 1].trim().is_empty(), "{text:?} {cursor}: {result:?}");
                }
                if lines[at + 1..].iter().any(|l| !l.trim().is_empty()) {
                    assert!(lines[at + 1].trim().is_empty(), "{text:?} {cursor}: {result:?}");
                }
                assert_eq!(drawn(&result).iter().filter(|n| *n == "new.png").count(), 1, "{result:?}");
            }
        }
    }
}
