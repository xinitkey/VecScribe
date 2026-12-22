//! Choosing a font by its look (`web/fonts.js`): a phrase written in every font on a strip of paper, and a click on
//! a strip takes its font.

use iced::widget::canvas::{self, Cache, Geometry, Path, Program, Stroke as Pencil};
use iced::widget::{Canvas, Row, column, container, row, text, text_input};
use iced::{Border, Center, Element, Fill, Point, Rectangle, Renderer, Theme, mouse};
use vecscribe_fonts::{FontInfo, FontOrigin};

use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::reach::button;
use crate::work::{SAMPLE, Sample, Stroke};

/// A strip is this wide on the window, in points; three stand side by side.
const STRIP: f32 = 320.0;
/// Of the dialog, in points: three strips with their frames, the gaps between them and the scroll bar.
const WIDTH: f32 = 1092.0;
/// As the field of the page.
const LONGEST: usize = 60;
/// The ink of the page: 0.4 mm.
const NIB: f32 = 0.4;

/// A font written out.
struct Card {
    id: String,
    name: String,
    strokes: Vec<Stroke>,
    /// Drawn once: the window is redrawn far more often than the samples change.
    cache: Cache,
}

/// The dialog of fonts.
pub struct Dialog {
    /// What the samples say.
    pub text: String,
    /// How many times the samples were asked for: an answer to an older question is dropped.
    pub asked: u64,
    cards: Vec<Card>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Text(String),
    /// The font of this id is taken.
    Take(String),
    Close,
}

/// What the window does after a message of the dialog.
pub enum Outcome {
    /// The text has changed: the samples are written again once the hand rests.
    Changed,
    Take(String),
    Close,
}

impl Dialog {
    pub fn new(text: String) -> Self {
        Self { text, asked: 0, cards: Vec::new() }
    }

    pub fn update(&mut self, msg: Msg) -> Outcome {
        match msg {
            Msg::Text(typed) => {
                self.text = typed.chars().take(LONGEST).collect();
                self.asked += 1;
                Outcome::Changed
            }
            Msg::Take(id) => Outcome::Take(id),
            Msg::Close => Outcome::Close,
        }
    }

    /// The samples written; the fonts give their names.
    pub fn show(&mut self, samples: Vec<Sample>, fonts: &[FontInfo], lang: Lang) {
        self.cards = samples
            .into_iter()
            .map(|sample| {
                let font = fonts.iter().find(|f| f.id == sample.id);
                let name = font.map_or_else(|| sample.id.clone(), |f| f.name.clone());
                let name = match font {
                    Some(f) if f.origin == FontOrigin::User => format!("{name} ({})", lang.t("mine")),
                    _ => name,
                };
                Card { id: sample.id, name, strokes: sample.strokes, cache: Cache::new() }
            })
            .collect();
    }

    /// The fonts shown, by id.
    #[cfg(test)]
    pub fn shown(&self) -> Vec<&str> {
        self.cards.iter().map(|card| card.id.as_str()).collect()
    }

    pub fn view(&self, lang: Lang, look: Look, current: &str) -> Element<'_, Msg> {
        let soft = look.soft();
        let head = row![
            text(lang.t("fontTitle")).size(19).width(Fill),
            button(text(lang.t("close")).size(13)).padding([7, 12]).style(look::quiet(look)).on_press(Msg::Close),
        ]
        .align_y(Center);
        let field = column![
            text(lang.t("fontText")).size(12).color(soft),
            text_input(&lang.t("fontSample"), &self.text).on_input(Msg::Text).style(look::input(look)).size(14).padding(7),
        ]
        .spacing(4);
        let cards = self.cards.iter().map(|card| {
            let strip = Canvas::new(card).width(STRIP).height(STRIP * SAMPLE.1 / SAMPLE.0);
            let chosen = card.id == current;
            button(column![strip, text(card.name.as_str()).size(13)].spacing(6))
                .padding(8)
                .style(move |theme, status| {
                    let mut style = look::paper_button(theme, status);
                    if chosen {
                        style.border = Border::default().color(theme.palette().primary).width(2.0).rounded(8.0);
                    }
                    style
                })
                .on_press(Msg::Take(card.id.clone()))
                .into()
        });
        let grid = Row::with_children(cards).spacing(12).wrap().vertical_spacing(12);
        let body = column![head, field, look::scrolled(grid, look).spacing(6)].spacing(14);
        container(body).padding(22).width(WIDTH).max_height(640.0).style(look::dialog(look)).into()
    }
}

impl Program<Msg> for Card {
    type State = ();

    fn draw(&self, _state: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        vec![self.cache.draw(renderer, bounds.size(), |frame| {
            let k = bounds.width / SAMPLE.0;
            let path = Path::new(|b| {
                for stroke in &self.strokes {
                    let Some(first) = stroke.first() else { continue };
                    b.move_to(Point::new(first.x * k, first.y * k));
                    if stroke.len() == 1 {
                        b.line_to(Point::new(first.x * k + 0.01, first.y * k)); // a dot
                    }
                    stroke[1..].iter().for_each(|p| b.line_to(Point::new(p.x * k, p.y * k)));
                }
            });
            let line = Pencil::default()
                .with_color(look::INK)
                .with_width((NIB * k).max(0.8))
                .with_line_cap(canvas::LineCap::Round)
                .with_line_join(canvas::LineJoin::Round);
            frame.stroke(&path, line);
        })]
    }
}
