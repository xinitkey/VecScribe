//! The edges a person pulls to give the panels and the text field a size of their own.
use super::Message;
use crate::look::Look;
use iced::advanced::mouse::{Click, click};
use iced::widget::canvas::{Action, Frame, Geometry, Path, Program};
use iced::{Element, Event, Fill, Point, Rectangle, Renderer, Size, Theme, mouse};
use serde_json::{Value, json};

/// The room an edge takes under the text field.
const UNDER_TEXT: f32 = 14.0;
/// The mark of an edge of a panel stands no lower, so that it is beside a short panel too.
const LOWEST: f32 = 190.0;

/// What is pulled.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    /// The right edge of the left panel.
    Left,
    /// The left edge of the right panel.
    Right,
    /// The bottom of the text field.
    Text,
}

/// The sizes a person has given, in points of the window; what has none is as big as suits the window.
#[derive(Debug, Clone, Copy, PartialEq, Default)]
pub(crate) struct Panels {
    pub left: Option<f32>,
    pub right: Option<f32>,
    pub text: Option<f32>,
}

impl Panels {
    /// The name the sizes are kept under.
    pub const KEY: &'static str = "panels";

    pub fn from_json(kept: &Value) -> Self {
        let size = |name: &str| kept.get(name).and_then(Value::as_f64).filter(|n| (1.0..=10_000.0).contains(n)).map(|n| n as f32);
        Self { left: size("left"), right: size("right"), text: size("text") }
    }

    pub fn to_json(self) -> Value {
        json!({ "left": self.left, "right": self.right, "text": self.text })
    }

    pub fn set(&mut self, edge: Edge, size: Option<f32>) {
        let size = size.map(f32::round);
        match edge {
            Edge::Left => self.left = size,
            Edge::Right => self.right = size,
            Edge::Text => self.text = size,
        }
    }
}

/// The strip that is pulled, for a thing of that size now.
pub(super) fn strip(edge: Edge, size: f32, gap: f32, look: Look) -> Element<'static, Message> {
    let strip = iced::widget::canvas(Strip { edge, size, look });
    match edge {
        Edge::Left | Edge::Right => strip.width(gap).height(Fill).into(),
        Edge::Text => strip.width(Fill).height(UNDER_TEXT).into(),
    }
}

struct Strip {
    edge: Edge,
    size: f32,
    look: Look,
}

/// The hand that pulls.
struct Held {
    /// Where the mouse was when it took the strip, and how big the thing was.
    from: Point,
    size: f32,
    moved: bool,
}

/// What a strip knows of the mouse. Places are those of the window: what scrolls under the hand does not count.
#[derive(Default)]
struct Hand {
    seen: Option<Point>,
    held: Option<Held>,
    click: Option<Click>,
}

impl Program<Message> for Strip {
    type State = Hand;

    fn update(&self, hand: &mut Hand, event: &Event, bounds: Rectangle, cursor: mouse::Cursor) -> Option<Action<Message>> {
        let Event::Mouse(event) = event else { return None };
        match *event {
            mouse::Event::CursorMoved { position } => {
                hand.seen = Some(position);
                let held = hand.held.as_mut()?;
                held.moved |= position != held.from;
                let by = position - held.from;
                let size = held.size
                    + match self.edge {
                        Edge::Left => by.x,
                        Edge::Right => -by.x,
                        Edge::Text => by.y,
                    };
                Some(Action::publish(Message::Pull(self.edge, Some(size))).and_capture())
            }
            mouse::Event::ButtonPressed(mouse::Button::Left) if cursor.is_over(bounds) => {
                let from = hand.seen.or(cursor.position())?;
                let click = Click::new(from, mouse::Button::Left, hand.click);
                hand.click = Some(click);
                if click.kind() == click::Kind::Double {
                    return Some(Action::publish(Message::Pull(self.edge, None)).and_capture());
                }
                hand.held = Some(Held { from, size: self.size, moved: false });
                Some(Action::request_redraw().and_capture())
            }
            mouse::Event::ButtonReleased(mouse::Button::Left) => {
                let held = hand.held.take()?;
                let done = if held.moved { Action::publish(Message::Pulled) } else { Action::request_redraw() };
                Some(done.and_capture())
            }
            _ => None,
        }
    }

    fn draw(&self, hand: &Hand, renderer: &Renderer, theme: &Theme, bounds: Rectangle, cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let on = hand.held.is_some() || cursor.is_over(bounds);
        let (long, colour) = if on { (56.0, theme.palette().primary) } else { (36.0, self.look.soft().scale_alpha(0.4)) };
        let (size, middle) = match self.edge {
            Edge::Text => (Size::new(long, 4.0), frame.center()),
            _ => (Size::new(4.0, long), Point::new(bounds.width / 2.0, (bounds.height / 2.0).min(LOWEST))),
        };
        let corner = Point::new(middle.x - size.width / 2.0, middle.y - size.height / 2.0);
        frame.fill(&Path::rounded_rectangle(corner, size, 2.0.into()), colour);
        vec![frame.into_geometry()]
    }

    fn mouse_interaction(&self, hand: &Hand, bounds: Rectangle, cursor: mouse::Cursor) -> mouse::Interaction {
        if hand.held.is_none() && !cursor.is_over(bounds) {
            return mouse::Interaction::default();
        }
        match self.edge {
            Edge::Text => mouse::Interaction::ResizingVertically,
            _ => mouse::Interaction::ResizingHorizontally,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const BOUNDS: Rectangle = Rectangle { x: 400.0, y: 0.0, width: 14.0, height: 800.0 };

    /// What a strip says to an event of the mouse at a place.
    fn say(edge: Edge, hand: &mut Hand, event: mouse::Event, at: Point) -> Option<(Edge, Option<f32>)> {
        let strip = Strip { edge, size: 300.0, look: Look::Light };
        let (message, ..) = strip.update(hand, &Event::Mouse(event), BOUNDS, mouse::Cursor::Available(at))?.into_inner();
        match message? {
            Message::Pull(edge, size) => Some((edge, size)),
            Message::Pulled => Some((edge, Some(0.0))),
            other => panic!("{other:?}"),
        }
    }

    #[test]
    fn an_edge_follows_the_hand_and_a_double_click_lets_it_go_back() {
        let (press, release) =
            (mouse::Event::ButtonPressed(mouse::Button::Left), mouse::Event::ButtonReleased(mouse::Button::Left));
        let to = |x: f32, y: f32| (mouse::Event::CursorMoved { position: Point::new(x, y) }, Point::new(x, y));
        for (edge, size) in [(Edge::Left, 350.0), (Edge::Right, 250.0), (Edge::Text, 270.0)] {
            let mut hand = Hand::default();
            let (over, at) = to(405.0, 100.0);
            assert_eq!(say(edge, &mut hand, over, at), None, "nothing is held yet");
            assert_eq!(say(edge, &mut hand, press, at), None);
            let (moved, there) = to(455.0, 70.0);
            assert_eq!(say(edge, &mut hand, moved, there), Some((edge, Some(size))));
            assert_eq!(say(edge, &mut hand, release, there), Some((edge, Some(0.0))), "it is kept when it is let go");
            assert_eq!(say(edge, &mut hand, over, at), None, "and stays as it is");
        }
        let mut hand = Hand::default();
        let at = Point::new(405.0, 100.0);
        assert_eq!(say(Edge::Left, &mut hand, press, at), None);
        assert_eq!(say(Edge::Left, &mut hand, release, at), None, "a click alone changes nothing");
        assert_eq!(say(Edge::Left, &mut hand, press, at), Some((Edge::Left, None)));
        // beside the strip nothing is taken
        assert_eq!(say(Edge::Left, &mut Hand::default(), press, Point::new(500.0, 100.0)), None);
    }

    #[test]
    fn the_sizes_are_kept_and_nonsense_is_not_taken() {
        let mut panels = Panels::default();
        panels.set(Edge::Left, Some(333.4));
        panels.set(Edge::Text, Some(200.0));
        assert_eq!(panels, Panels { left: Some(333.0), right: None, text: Some(200.0) });
        assert_eq!(Panels::from_json(&panels.to_json()), panels);
        assert_eq!(Panels::from_json(&json!({ "left": -4, "right": "wide", "text": 1e300 })), Panels::default());
        assert_eq!(Panels::from_json(&Value::Null), Panels::default());
    }
}
