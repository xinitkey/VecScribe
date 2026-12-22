//! The rest of a sheet that was not finished (`web/rest.js`). The plotter offers it after a cancel, a stop or a failure;
//! opened, the sheet shows in ink what should be on the paper, the rest in pencil and a red dot where the pen goes on,
//! and the border can be moved before writing from there.

use iced::widget::{column, container, row, slider, text};
use iced::{Border, Center, Element, Fill};
use vecscribe_device::unfinished::{Left, SheetPlan};
use vecscribe_machine::pens::SheetPens;

use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::reach::{Kind, arrows, button};
use crate::work::{Mm, Stroke};

/// What the box asks for.
#[derive(Debug, Clone, Copy, PartialEq)]
pub enum Msg {
    Open,
    Close,
    Forget,
    /// Write from the border.
    Go,
    /// The slider: the border at this stroke.
    At(f64),
    /// The border so many strokes on, or back.
    By(isize),
}

/// The sheet opened to go on with.
#[derive(Debug)]
pub struct Rest {
    plan: SheetPlan,
    /// The first stroke to write; those before it should be on the paper.
    first: usize,
}

impl Rest {
    /// From where the plotter says it ended.
    pub fn new(plan: SheetPlan, drawn: usize) -> Self {
        let mut rest = Self { plan, first: 0 };
        rest.set(drawn);
        rest
    }

    pub fn first(&self) -> usize {
        self.first
    }

    /// The border at this stroke, or the nearest there is.
    pub fn set(&mut self, first: usize) {
        self.first = first.min(self.plan.strokes.len().saturating_sub(1));
    }

    pub fn by(&mut self, strokes: isize) {
        self.set(self.first.saturating_add_signed(strokes));
    }

    /// Of the sheet, mm.
    pub fn size(&self) -> (f32, f32) {
        (self.plan.width as f32, self.plan.height as f32)
    }

    /// Which pen writes each of the strokes.
    pub fn pens(&self) -> &SheetPens {
        &self.plan.pens
    }

    /// For the sheet view.
    pub fn strokes(&self) -> Vec<Stroke> {
        self.plan.strokes.iter().map(|s| s.iter().map(|p| Mm { x: p.x as f32, y: p.y as f32 }).collect()).collect()
    }
}

/// What the window calls a sheet: "sheet 3" and "sheet 3 part" are the third, anything else is as it was named.
pub fn name(lang: Lang, label: &str) -> String {
    let number = label
        .strip_prefix("sheet ")
        .map(|rest| rest.strip_suffix(" part").unwrap_or(rest))
        .filter(|n| !n.is_empty() && n.bytes().all(|b| b.is_ascii_digit()))
        .and_then(|n| n.parse::<u64>().ok());
    match number {
        Some(n) => lang.tf("restSheet", &[("n", n.to_string())]),
        None if label == crate::own_hand::FORM => lang.own("Бланк почерка", "Handwriting form").to_owned(),
        None => label.to_owned(),
    }
}

/// The box under the write button: what was left, and once opened, where to go on from.
pub fn view<'a>(lang: Lang, look: Look, left: &Left, open: Option<&Rest>, free: bool) -> Element<'a, Msg> {
    let quiet = |label: String, message: Option<Msg>| {
        button(text(label).size(13).width(Fill).center())
            .padding([7, 6])
            .width(Fill)
            .style(look::quiet(look))
            .on_press_maybe(message)
    };
    let mut parts: Vec<Element<'a, Msg>> = Vec::new();
    let Some(rest) = open else {
        let n = [("name", name(lang, &left.label)), ("n", left.drawn.to_string()), ("all", left.strokes.to_string())];
        parts.push(text(lang.tf("restLeft", &n)).size(13).into());
        parts.push(
            row![quiet(lang.t("restOpen"), Some(Msg::Open)), quiet(lang.t("restDrop"), free.then_some(Msg::Forget))]
                .spacing(6)
                .into(),
        );
        return boxed(look, parts);
    };
    parts.push(text(lang.t("restHint")).size(13).into());
    let count = rest.plan.strokes.len();
    if count > 1 {
        parts.push(arrows(Kind::Slider, slider(0.0..=(count - 1) as f64, rest.first as f64, Msg::At).step(1.0)));
    }
    let by = |label: &'static str, strokes: isize| {
        button(text(label).size(13).center()).padding([5, 8]).style(look::quiet(look)).on_press(Msg::By(strokes))
    };
    let at = lang.tf("restCount", &[("n", rest.first.to_string()), ("all", count.to_string())]);
    parts.push(
        row![by("−10", -10), by("−1", -1), text(at).size(13).width(Fill).center(), by("+1", 1), by("+10", 10)]
            .spacing(4)
            .align_y(Center)
            .into(),
    );
    parts.push(
        row![
            button(text(lang.t("restGo")).size(13).width(Fill).center())
                .padding([7, 6])
                .width(Fill)
                .style(look::main)
                .on_press_maybe(free.then_some(Msg::Go)),
            quiet(lang.t("restClose"), Some(Msg::Close)),
        ]
        .spacing(6)
        .into(),
    );
    boxed(look, parts)
}

fn boxed<'a>(look: Look, parts: Vec<Element<'a, Msg>>) -> Element<'a, Msg> {
    container(column(parts).spacing(8))
        .padding(10)
        .width(Fill)
        .style(move |_| container::Style {
            border: Border::default().color(look.line()).width(1.0).rounded(8.0),
            ..container::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use vecscribe_machine::geometry::Point;

    fn plan(strokes: usize) -> SheetPlan {
        let strokes = (0..strokes).map(|n| vec![Point::new(n as f64, 1.0), Point::new(n as f64, 2.0)]).collect();
        SheetPlan { strokes, width: 100.0, height: 120.0, label: "sheet 2".to_owned(), pens: Default::default() }
    }

    #[test]
    fn the_border_stays_on_the_sheet() {
        let mut rest = Rest::new(plan(5), 3);
        assert_eq!(rest.first(), 3);
        rest.by(10);
        assert_eq!(rest.first(), 4); // the last stroke at most: one is always left to write
        rest.by(-10);
        assert_eq!(rest.first(), 0);
        rest.set(usize::MAX);
        assert_eq!(rest.first(), 4);
        assert_eq!(Rest::new(plan(5), 99).first(), 4);
    }

    #[test]
    fn a_sheet_is_called_as_the_page_calls_it() {
        assert_eq!(name(Lang::Ru, "sheet 3"), "лист 3");
        assert_eq!(name(Lang::En, "sheet 3 part"), "sheet 3");
        assert_eq!(name(Lang::Ru, "sheet 007"), "лист 7");
        for raw in ["outline", "sheet ", "sheet x", "sheet 3 part part", "Страница 1", "sheet -1"] {
            assert_eq!(name(Lang::Ru, raw), raw);
        }
    }
}
