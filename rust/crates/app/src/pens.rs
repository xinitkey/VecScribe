//! «Ручки»: which of the pens writes the headings, the formulas and the rest, and how each of them looks. The plotter holds
//! one pen, so it stops and asks for the next one.

use iced::widget::{Space, column, container, row, text, text_input};
use iced::{Border, Center, Color, Element, Fill};
use vecscribe_device::job::PenChange;
use vecscribe_layout::{Part, Pens};

use crate::i18n::{Lang, fill};
use crate::look::{self, Look};
use crate::reach::button;

/// The inks to choose from: blue, black, red, green, violet, orange.
const INKS: [[u8; 3]; 6] =
    [[0x1b, 0x2f, 0x86], [0x1c, 0x1c, 0x1c], [0xc0, 0x39, 0x2b], [0x2e, 0x7d, 0x32], [0x6a, 0x3f, 0xa0], [0xc7, 0x68, 0x0f]];
/// Letters of a name.
const LONGEST: usize = 24;

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Msg {
    /// This part is written with this pen.
    Give(Part, u8),
    Name(u8, String),
    Ink(u8, [u8; 3]),
    /// One pen for everything again.
    One,
}

/// Changes what was chosen.
pub fn update(pens: &mut Pens, msg: Msg) {
    let at = |pen: u8| usize::from(pen).wrapping_sub(1);
    match msg {
        Msg::Give(part, pen) => {
            pens.give(part, pen);
        }
        Msg::Name(pen, name) => {
            if let Some(look) = pens.looks.get_mut(at(pen)) {
                look.name = name.chars().filter(|c| !c.is_control()).take(LONGEST).collect();
            }
        }
        Msg::Ink(pen, ink) => {
            if let Some(look) = pens.looks.get_mut(at(pen)) {
                look.colour = ink;
            }
        }
        Msg::One => Part::ALL.into_iter().for_each(|part| {
            pens.give(part, 1);
        }),
    }
}

/// The colours of the pens on the sheet, the first of them is pen 1.
pub fn inks(pens: &Pens) -> [Color; Pens::COUNT] {
    std::array::from_fn(|n| colour(pens.looks[n].colour))
}

fn colour([r, g, b]: [u8; 3]) -> Color {
    Color::from_rgb8(r, g, b)
}

fn part_name(lang: Lang, part: Part) -> &'static str {
    match part {
        Part::Text => lang.own("Текст", "Text"),
        Part::Heading => lang.own("Заголовки", "Headings"),
        Part::Formula => lang.own("Формулы", "Formulas"),
        Part::Table => lang.own("Линии таблиц", "Table lines"),
        Part::Picture => lang.own("Рисунки", "Pictures"),
    }
}

/// «ручку 2» or «ручку 2, красная», as it is asked for.
fn pen_name(lang: Lang, change: &PenChange) -> String {
    let pen = fill(lang.own("ручку {n}", "pen {n}").to_owned(), &[("n", change.pen.to_string())]);
    if change.name.trim().is_empty() { pen } else { format!("{pen} ({})", change.name.trim()) }
}

/// What the plotter waits for, in one line.
pub fn asked(lang: Lang, change: &PenChange) -> String {
    fill(lang.own("Поставьте {pen}", "Put in {pen}").to_owned(), &[("pen", pen_name(lang, change))])
}

/// What to do about it.
pub fn how(lang: Lang) -> &'static str {
    lang.own(
        "Перо поднято, каретка стоит в нуле. Поменяйте ручку, не сдвигая каретку, и закрепите её на той же высоте.",
        "The pen is raised and the carriage is at the zero. Change the pen without moving the carriage and fix it at the same height.",
    )
}

/// A round button in the colour of an ink; the chosen one is full, the others are rings.
fn dot<'a>(face: String, ink: Color, chosen: bool, look: Look, size: f32, say: Msg) -> Element<'a, Msg> {
    let style = move |_: &iced::Theme, _| iced::widget::button::Style {
        background: chosen.then(|| ink.into()),
        text_color: if chosen { Color::WHITE } else { look.soft() },
        border: Border { color: if chosen { look.soft() } else { look.line() }, width: 1.0, radius: (size / 2.0).into() },
        ..Default::default()
    };
    button(text(face).size(12).center().width(Fill).height(Fill))
        .padding(0)
        .width(size)
        .height(size)
        .style(style)
        .on_press(say)
        .into()
}

/// The group in the panel of the text.
pub fn view(pens: &Pens, lang: Lang, look: Look) -> Element<'_, Msg> {
    let soft = look.soft();
    let hint = lang.own(
        "Плоттер напишет всё одной ручкой, остановится и попросит поставить следующую.",
        "The plotter writes all of one pen, then stops and asks for the next one.",
    );
    let mut parts = column![text(hint).size(12).color(soft)].spacing(7);
    for part in Part::ALL {
        let choice = (1..=Pens::COUNT as u8).map(|pen| {
            dot(pen.to_string(), colour(pens.look(pen).colour), pens.of(part) == pen, look, 24.0, Msg::Give(part, pen))
        });
        parts = parts.push(row![text(part_name(lang, part)).size(13.5).width(Fill), row(choice).spacing(5)].align_y(Center));
    }
    let used = pens.used();
    parts = parts.push(Space::new().height(2));
    for &pen in &used {
        let look_of = pens.look(pen);
        let number = container(text(pen.to_string()).size(12).color(Color::WHITE)).center(22).style({
            let ink = colour(look_of.colour);
            move |_| container::Style {
                background: Some(ink.into()),
                border: Border { color: look.line(), width: 1.0, radius: 11.0.into() },
                ..Default::default()
            }
        });
        let placeholder = fill(lang.own("Ручка {n}", "Pen {n}").to_owned(), &[("n", pen.to_string())]);
        let name = text_input(&placeholder, &look_of.name)
            .on_input(move |name| Msg::Name(pen, name))
            .size(13)
            .padding([5, 8])
            .style(look::input(look));
        let inks = INKS.into_iter().map(|ink| {
            let chosen = ink == look_of.colour;
            swatch(colour(ink), chosen, look, Msg::Ink(pen, ink))
        });
        parts = parts.push(row![number, name.width(Fill), row(inks).spacing(3)].spacing(7).align_y(Center));
    }
    if used != [1] {
        let one = button(text(lang.own("Писать всё одной ручкой", "Write everything with one pen")).size(13.5));
        parts = parts.push(one.padding([6, 10]).style(look::link).on_press(Msg::One));
    }
    parts.into()
}

/// An ink to choose: a small circle, with a ring around the one the pen has.
fn swatch<'a>(ink: Color, chosen: bool, look: Look, say: Msg) -> Element<'a, Msg> {
    let ring = look.theme().palette().primary;
    let style = move |_: &iced::Theme, _| iced::widget::button::Style {
        background: Some(ink.into()),
        border: Border {
            color: if chosen { ring } else { look.line() },
            width: if chosen { 2.5 } else { 1.0 },
            radius: 9.0.into(),
        },
        ..Default::default()
    };
    button(Space::new()).padding(0).width(18).height(18).style(style).on_press(say).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_part_gets_its_pen_and_all_can_go_back_to_one() {
        let mut pens = Pens::default();
        update(&mut pens, Msg::Give(Part::Heading, 2));
        update(&mut pens, Msg::Give(Part::Table, 9));
        assert_eq!((pens.of(Part::Heading), pens.of(Part::Table), pens.used()), (2, 1, vec![1, 2]));
        update(&mut pens, Msg::Name(2, format!("красная\n{}", "а".repeat(99))));
        update(&mut pens, Msg::Name(0, "никакая".into()));
        update(&mut pens, Msg::Ink(2, INKS[4]));
        assert_eq!((pens.look(2).name.chars().count(), pens.look(2).colour), (LONGEST, INKS[4]));
        assert!(!pens.look(2).name.contains('\n'));
        update(&mut pens, Msg::One);
        assert_eq!(pens.used(), [1]);
    }

    #[test]
    fn the_first_ink_is_the_one_sheets_were_always_shown_in() {
        assert_eq!(inks(&Pens::default())[0], look::INK);
        assert!(Pens::default().looks.iter().all(|look| INKS.contains(&look.colour)));
    }

    #[test]
    fn a_pen_is_asked_for_by_its_number_and_its_name() {
        let change = |name: &str| PenChange { pen: 2, name: name.to_owned(), more: 0 };
        assert_eq!(asked(Lang::Ru, &change("")), "Поставьте ручку 2");
        assert_eq!(asked(Lang::En, &change("red ")), "Put in pen 2 (red)");
    }
}
