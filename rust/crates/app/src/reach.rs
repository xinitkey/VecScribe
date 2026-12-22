//! Everything that can be pressed can be reached from the keyboard: Tab goes on, Shift+Tab goes back, Enter or Space
//! presses, the arrows change a list or a slider. The library itself gives the keyboard to fields of text only.
//!
//! [`button`] and [`checkbox`] stand in for those of `iced::widget`; a list or a slider goes into [`arrows`].

use std::fmt::{self, Debug, Write};
use std::hash::{DefaultHasher, Hasher};

use iced::advanced::layout::{self, Layout};
use iced::advanced::widget::operation::{Focusable, Operation, Outcome, Scrollable};
use iced::advanced::widget::{Id, Tree, Widget, operate, tree};
use iced::advanced::{Clipboard, Shell, input_method, mouse, overlay, renderer};
use iced::keyboard::key::Named;
use iced::keyboard::{self, Key, Modifiers};
use iced::widget::scrollable::AbsoluteOffset;
use iced::widget::{
    self,
    button::{self},
    checkbox::{self},
};
use iced::{Border, Element, Event, Length, Padding, Pixels, Point, Rectangle, Size, Task, Theme, Vector};

/// What has the keyboard is brought into sight with so much room around it.
const ROOM: f32 = 14.0;

/// A button that Tab reaches.
pub struct Button<'a, Message> {
    inner: button::Button<'a, Message>,
    does: Option<u64>,
}

/// As `iced::widget::button`.
pub fn button<'a, Message>(content: impl Into<Element<'a, Message>>) -> Button<'a, Message> {
    Button { inner: widget::button(content), does: None }
}

impl<'a, Message: Clone + Debug + 'a> Button<'a, Message> {
    pub fn padding(self, padding: impl Into<Padding>) -> Self {
        Self { inner: self.inner.padding(padding), ..self }
    }

    pub fn width(self, width: impl Into<Length>) -> Self {
        Self { inner: self.inner.width(width), ..self }
    }

    pub fn height(self, height: impl Into<Length>) -> Self {
        Self { inner: self.inner.height(height), ..self }
    }

    pub fn clip(self, clip: bool) -> Self {
        Self { inner: self.inner.clip(clip), ..self }
    }

    pub fn style(self, style: impl Fn(&Theme, button::Status) -> button::Style + 'a) -> Self {
        Self { inner: self.inner.style(style), ..self }
    }

    pub fn on_press(self, message: Message) -> Self {
        self.on_press_maybe(Some(message))
    }

    pub fn on_press_maybe(self, message: Option<Message>) -> Self {
        let does = message.as_ref().map(known);
        Self { inner: self.inner.on_press_maybe(message), does }
    }
}

impl<'a, Message: Clone + 'a> From<Button<'a, Message>> for Element<'a, Message> {
    fn from(b: Button<'a, Message>) -> Self {
        Element::new(Stop { inner: b.inner.into(), kind: Kind::Pressed, live: b.does.is_some(), does: b.does })
    }
}

/// A box to tick that Tab reaches.
pub struct Checkbox<'a, Message> {
    inner: checkbox::Checkbox<'a, Message>,
    label: Option<u64>,
    live: bool,
}

/// As `iced::widget::checkbox`.
pub fn checkbox<'a, Message>(is_checked: bool) -> Checkbox<'a, Message> {
    Checkbox { inner: widget::checkbox(is_checked), label: None, live: false }
}

impl<'a, Message: 'a> Checkbox<'a, Message> {
    pub fn label(self, label: impl Into<String>) -> Self {
        let label = label.into();
        Self { label: Some(known(label.as_str())), inner: self.inner.label(label), ..self }
    }

    pub fn text_size(self, size: impl Into<Pixels>) -> Self {
        Self { inner: self.inner.text_size(size), ..self }
    }

    pub fn width(self, width: impl Into<Length>) -> Self {
        Self { inner: self.inner.width(width), ..self }
    }

    pub fn on_toggle(self, toggled: impl Fn(bool) -> Message + 'a) -> Self {
        self.on_toggle_maybe(Some(toggled))
    }

    pub fn on_toggle_maybe(self, toggled: Option<impl Fn(bool) -> Message + 'a>) -> Self {
        Self { live: toggled.is_some(), inner: self.inner.on_toggle_maybe(toggled), ..self }
    }
}

impl<'a, Message: 'a> From<Checkbox<'a, Message>> for Element<'a, Message> {
    fn from(c: Checkbox<'a, Message>) -> Self {
        Element::new(Stop { inner: c.inner.into(), kind: Kind::Pressed, live: c.live, does: c.label })
    }
}

/// What the arrows change.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Kind {
    /// Enter and Space press it.
    Pressed,
    /// A list to choose from: the next one, or the one before.
    List,
    /// A slider: a step more or less.
    Slider,
}

/// A list or a slider that Tab reaches and the arrows change. Its width is set before it comes here.
pub fn arrows<'a, Message: 'a>(kind: Kind, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Stop { inner: inner.into(), kind, live: true, does: None })
}

/// What tells one thing to press from another. Numbers and yes or no do not: a button that makes the letters bigger by a
/// step, or turns something on and off, is the same one after every press.
fn known(what: &(impl Debug + ?Sized)) -> u64 {
    struct Traits(DefaultHasher);
    impl Write for Traits {
        fn write_str(&mut self, s: &str) -> fmt::Result {
            if !matches!(s, "true" | "false") {
                s.bytes().filter(|b| !b.is_ascii_digit() && *b != b'.').for_each(|b| self.0.write_u8(b));
            }
            Ok(())
        }
    }
    let mut traits = Traits(DefaultHasher::new());
    // nothing above refuses
    let _ = write!(traits, "{what:?}");
    traits.0.finish()
}

/// Whether the keyboard is here.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
enum Focus {
    #[default]
    No,
    /// It was, until something else came to stand in this place: Tab goes on from here, but no key presses what the person
    /// has not chosen. Another button may move the pen.
    Was,
    Yes,
}

#[derive(Debug, Default)]
struct State {
    focus: Focus,
    does: Option<u64>,
}

impl Focusable for State {
    fn is_focused(&self) -> bool {
        self.focus != Focus::No
    }

    fn focus(&mut self) {
        self.focus = Focus::Yes;
    }

    fn unfocus(&mut self) {
        self.focus = Focus::No;
    }
}

/// A widget at which Tab stops. A key does to it what the mouse would, so that both always do the same.
struct Stop<'a, Message, R = iced::Renderer> {
    inner: Element<'a, Message, Theme, R>,
    kind: Kind,
    /// It can be used now.
    live: bool,
    /// What it does, to tell it from another in its place.
    does: Option<u64>,
}

impl<Message, R: renderer::Renderer> Stop<'_, Message, R> {
    /// The events that do what the key asks for; none for a key that is not for this widget.
    fn meant(&self, key: &Key, repeat: bool) -> Vec<Event> {
        let named = |n: Named| *key == Key::Named(n);
        let less = named(Named::ArrowUp) || named(Named::ArrowLeft);
        let more = named(Named::ArrowDown) || named(Named::ArrowRight);
        let left = iced::mouse::Button::Left;
        match self.kind {
            Kind::Pressed if !repeat && (named(Named::Enter) || named(Named::Space)) => {
                vec![Event::Mouse(mouse::Event::ButtonPressed(left)), Event::Mouse(mouse::Event::ButtonReleased(left))]
            }
            // a list goes to its next entry when the wheel turns over it with this key held
            Kind::List if less || more => {
                let y = if more { -1.0 } else { 1.0 };
                vec![
                    Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::COMMAND)),
                    Event::Mouse(mouse::Event::WheelScrolled { delta: mouse::ScrollDelta::Lines { x: 0.0, y } }),
                    Event::Keyboard(keyboard::Event::ModifiersChanged(Modifiers::empty())),
                ]
            }
            Kind::Slider if less || more => {
                let up = named(Named::ArrowUp) || named(Named::ArrowRight);
                let key = Key::Named(if up { Named::ArrowUp } else { Named::ArrowDown });
                vec![Event::Keyboard(keyboard::Event::KeyPressed {
                    modified_key: key.clone(),
                    key,
                    physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
                    location: keyboard::Location::Standard,
                    modifiers: Modifiers::empty(),
                    text: None,
                    repeat: false,
                })]
            }
            _ => Vec::new(),
        }
    }
}

impl<Message, R: renderer::Renderer> Widget<Message, Theme, R> for Stop<'_, Message, R> {
    fn tag(&self) -> tree::Tag {
        tree::Tag::of::<State>()
    }

    fn state(&self) -> tree::State {
        tree::State::new(State { focus: Focus::No, does: self.does })
    }

    fn children(&self) -> Vec<Tree> {
        vec![Tree::new(&self.inner)]
    }

    fn diff(&self, tree: &mut Tree) {
        let state = tree.state.downcast_mut::<State>();
        if state.does != self.does {
            state.does = self.does;
            if state.focus == Focus::Yes {
                state.focus = Focus::Was;
            }
        }
        tree.diff_children(std::slice::from_ref(&self.inner));
    }

    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.inner.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &R, limits: &layout::Limits) -> layout::Node {
        self.inner.as_widget_mut().layout(&mut tree.children[0], renderer, limits)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &R, operation: &mut dyn Operation) {
        let state = tree.state.downcast_mut::<State>();
        if self.live || state.is_focused() {
            operation.focusable(None, layout.bounds(), state);
        }
        self.inner.as_widget_mut().operate(&mut tree.children[0], layout, renderer, operation);
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &R,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        let state = tree.state.downcast_mut::<State>();
        let inner = &mut tree.children[0];
        match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, repeat, .. })
                if state.focus == Focus::Yes && self.live && modifiers.is_empty() && !shell.is_event_captured() =>
            {
                let meant = self.meant(key, *repeat);
                if !meant.is_empty() {
                    let here = mouse::Cursor::Available(layout.bounds().center());
                    for event in &meant {
                        // each is an event of its own: a button that has taken the press does not look at the release
                        let mut said = Vec::new();
                        let mut own = Shell::new(&mut said);
                        self.inner.as_widget_mut().update(inner, event, layout, here, renderer, clipboard, &mut own, viewport);
                        shell.merge(own, |message| message);
                    }
                    shell.capture_event();
                    return;
                }
            }
            // whoever takes the mouse has no need of the ring
            Event::Mouse(mouse::Event::ButtonPressed(_)) | Event::Touch(iced::touch::Event::FingerPressed { .. })
                if state.is_focused() =>
            {
                state.unfocus();
                shell.request_redraw();
            }
            _ => {}
        }
        self.inner.as_widget_mut().update(inner, event, layout, cursor, renderer, clipboard, shell, viewport);
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut R,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.inner.as_widget().draw(&tree.children[0], renderer, theme, style, layout, cursor, viewport);
        if tree.state.downcast_ref::<State>().focus == Focus::Yes {
            let ring = renderer::Quad {
                bounds: layout.bounds().expand(2.0),
                border: Border { color: iced::color!(0xf08a24), width: 2.0, radius: 9.0.into() },
                ..renderer::Quad::default()
            };
            // above the button itself, which is a quad too
            renderer.with_layer(*viewport, |renderer| renderer.fill_quad(ring, iced::Color::TRANSPARENT));
        }
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &R,
    ) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(&tree.children[0], layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &R,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, R>> {
        self.inner.as_widget_mut().overlay(&mut tree.children[0], layout, renderer, viewport, translation)
    }
}

/// What lies under a dialog: neither Tab nor another key gets there. Always the same widget, dialog or not, so that what is
/// under it stays as it was.
struct Under<'a, Message, R = iced::Renderer> {
    inner: Element<'a, Message, Theme, R>,
    hidden: bool,
    hears: Option<Hears<'a, Message>>,
}

/// What is done with a key before what is inside hears of it.
type Hears<'a, Message> = Box<dyn Fn(&keyboard::Event) -> Taken<Message> + 'a>;

/// Whether a key was taken, and what it says.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Taken<Message> {
    No,
    Yes(Option<Message>),
}

/// A layer of the window, `hidden` while a dialog lies over it.
pub fn under<'a, Message: 'a>(hidden: bool, inner: impl Into<Element<'a, Message>>) -> Element<'a, Message> {
    Element::new(Under { inner: inner.into(), hidden, hears: None })
}

/// The whole window, whose keys are heard first by `hears`, whatever has the keyboard.
pub fn heard<'a, Message: 'a>(
    hears: impl Fn(&keyboard::Event) -> Taken<Message> + 'a,
    inner: impl Into<Element<'a, Message>>,
) -> Element<'a, Message> {
    Element::new(Under { inner: inner.into(), hidden: false, hears: Some(Box::new(hears)) })
}

impl<Message, R: renderer::Renderer> Widget<Message, Theme, R> for Under<'_, Message, R> {
    fn tag(&self) -> tree::Tag {
        self.inner.as_widget().tag()
    }

    fn state(&self) -> tree::State {
        self.inner.as_widget().state()
    }

    fn children(&self) -> Vec<Tree> {
        self.inner.as_widget().children()
    }

    fn diff(&self, tree: &mut Tree) {
        self.inner.as_widget().diff(tree);
    }

    fn size(&self) -> Size<Length> {
        self.inner.as_widget().size()
    }

    fn size_hint(&self) -> Size<Length> {
        self.inner.as_widget().size_hint()
    }

    fn layout(&mut self, tree: &mut Tree, renderer: &R, limits: &layout::Limits) -> layout::Node {
        self.inner.as_widget_mut().layout(tree, renderer, limits)
    }

    fn operate(&mut self, tree: &mut Tree, layout: Layout<'_>, renderer: &R, operation: &mut dyn Operation) {
        if !self.hidden {
            self.inner.as_widget_mut().operate(tree, layout, renderer, operation);
        }
    }

    fn update(
        &mut self,
        tree: &mut Tree,
        event: &Event,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        renderer: &R,
        clipboard: &mut dyn Clipboard,
        shell: &mut Shell<'_, Message>,
        viewport: &Rectangle,
    ) {
        if let (Some(hears), Event::Keyboard(key)) = (&self.hears, event)
            && let Taken::Yes(says) = hears(key)
        {
            if let Some(says) = says {
                shell.publish(says);
            }
            shell.capture_event();
            return;
        }
        let typed = matches!(
            event,
            Event::Keyboard(keyboard::Event::KeyPressed { .. }) | Event::InputMethod(input_method::Event::Commit(_))
        );
        if !(self.hidden && typed) {
            self.inner.as_widget_mut().update(tree, event, layout, cursor, renderer, clipboard, shell, viewport);
        }
    }

    fn draw(
        &self,
        tree: &Tree,
        renderer: &mut R,
        theme: &Theme,
        style: &renderer::Style,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
    ) {
        self.inner.as_widget().draw(tree, renderer, theme, style, layout, cursor, viewport);
    }

    fn mouse_interaction(
        &self,
        tree: &Tree,
        layout: Layout<'_>,
        cursor: mouse::Cursor,
        viewport: &Rectangle,
        renderer: &R,
    ) -> mouse::Interaction {
        self.inner.as_widget().mouse_interaction(tree, layout, cursor, viewport, renderer)
    }

    fn overlay<'b>(
        &'b mut self,
        tree: &'b mut Tree,
        layout: Layout<'b>,
        renderer: &R,
        viewport: &Rectangle,
        translation: Vector,
    ) -> Option<overlay::Element<'b, Message, Theme, R>> {
        self.inner.as_widget_mut().overlay(tree, layout, renderer, viewport, translation)
    }
}

/// Which way Tab goes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Way {
    On,
    Back,
}

/// The keyboard goes to the next thing that can be used, or to the one before, and that comes into sight.
pub fn go<Message: Send + 'static>(way: Way) -> Task<Message> {
    let gone = match way {
        Way::On => widget::operation::focus_next(),
        Way::Back => widget::operation::focus_previous(),
    };
    gone.chain(operate(Find { at: None }))
}

/// Looks for what has the keyboard.
struct Find {
    at: Option<Rectangle>,
}

impl<T: 'static> Operation<T> for Find {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn focusable(&mut self, _id: Option<&Id>, bounds: Rectangle, state: &mut dyn Focusable) {
        if state.is_focused() {
            self.at = Some(bounds);
        }
    }

    fn finish(&self) -> Outcome<T> {
        self.at.map_or(Outcome::None, |at| Outcome::Chain(Box::new(Show { at })))
    }
}

/// Scrolls what holds that place until it is in sight.
struct Show {
    at: Rectangle,
}

impl<T> Operation<T> for Show {
    fn traverse(&mut self, operate: &mut dyn FnMut(&mut dyn Operation<T>)) {
        operate(self);
    }

    fn scrollable(
        &mut self,
        _id: Option<&Id>,
        bounds: Rectangle,
        content: Rectangle,
        translation: Vector,
        state: &mut dyn Scrollable,
    ) {
        let by = needed(self.at, bounds, content, translation);
        if by != 0.0 {
            state.scroll_by(AbsoluteOffset { x: 0.0, y: by }, bounds, content);
        }
    }
}

/// How far down the content is to be scrolled for `at` to be seen; 0 when it is, or is not in there.
fn needed(at: Rectangle, bounds: Rectangle, content: Rectangle, translation: Vector) -> f32 {
    if !content.contains(Point::new(at.center_x(), at.center_y())) {
        return 0.0;
    }
    let (top, bottom) = (at.y - translation.y - ROOM, at.y + at.height - translation.y + ROOM);
    if top < bounds.y {
        top - bounds.y
    } else if bottom > bounds.y + bounds.height {
        (bottom - bounds.y - bounds.height).min(top - bounds.y)
    } else {
        0.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use iced::advanced::clipboard;
    use iced::advanced::widget::operation::focusable;

    /// A column of widgets laid out without a window, and what they have said.
    struct Trial<'a> {
        inner: Element<'a, &'static str>,
        renderer: iced::Renderer,
        tree: Tree,
        node: layout::Node,
        said: Vec<&'static str>,
    }

    fn stop(does: &'static str, live: bool) -> Element<'static, &'static str> {
        let inner = button::Button::new(widget::Space::new()).width(100).height(20).on_press_maybe(live.then_some(does));
        Element::new(Stop { inner: inner.into(), kind: Kind::Pressed, live, does: Some(known(does)) })
    }

    fn column(does: &[(&'static str, bool)]) -> Element<'static, &'static str> {
        widget::Column::with_children(does.iter().map(|&(d, live)| stop(d, live))).into()
    }

    impl<'a> Trial<'a> {
        fn new(mut inner: Element<'a, &'static str>) -> Self {
            let mut tree = Tree::new(&inner);
            let limits = layout::Limits::new(Size::ZERO, Size::new(400.0, 300.0));
            use iced::advanced::renderer::Headless;
            let renderer = smol::block_on(iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia")))
                .expect("tiny-skia");
            let node = inner.as_widget_mut().layout(&mut tree, &renderer, &limits);
            Self { inner, renderer, tree, node, said: Vec::new() }
        }

        /// The window is built anew, as after every message.
        fn now(&mut self, inner: Element<'a, &'static str>) {
            self.tree.diff(&inner);
            self.inner = inner;
        }

        fn go(&mut self, way: Way) {
            let mut ask: Box<dyn Operation> = match way {
                Way::On => Box::new(focusable::focus_next()),
                Way::Back => Box::new(focusable::focus_previous()),
            };
            loop {
                self.inner.as_widget_mut().operate(&mut self.tree, Layout::new(&self.node), &self.renderer, &mut ask);
                match ask.finish() {
                    Outcome::Chain(next) => ask = next,
                    _ => return,
                }
            }
        }

        fn event(&mut self, event: &Event, cursor: mouse::Cursor) -> bool {
            let mut shell = Shell::new(&mut self.said);
            let all = Rectangle::with_size(Size::new(400.0, 300.0));
            self.inner.as_widget_mut().update(
                &mut self.tree,
                event,
                Layout::new(&self.node),
                cursor,
                &self.renderer,
                &mut clipboard::Null,
                &mut shell,
                &all,
            );
            shell.is_event_captured()
        }

        fn key(&mut self, key: Named, repeat: bool) -> bool {
            let key = Key::Named(key);
            let event = Event::Keyboard(keyboard::Event::KeyPressed {
                modified_key: key.clone(),
                key,
                physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
                location: keyboard::Location::Standard,
                modifiers: Modifiers::empty(),
                text: None,
                repeat,
            });
            self.event(&event, mouse::Cursor::Unavailable)
        }
    }

    #[test]
    fn tab_goes_over_the_buttons_that_can_be_pressed_and_enter_presses() {
        let mut t = Trial::new(column(&[("one", true), ("two", false), ("three", true)]));
        assert!(!t.key(Named::Enter, false), "nothing has the keyboard yet");
        t.go(Way::On);
        assert!(t.key(Named::Enter, false));
        t.go(Way::On);
        assert!(t.key(Named::Space, false), "the second cannot be pressed and is passed over");
        assert!(!t.key(Named::Enter, true), "a key held down presses once");
        t.go(Way::Back);
        t.key(Named::Enter, false);
        assert_eq!(t.said, ["one", "three", "one"]);
    }

    #[test]
    fn a_key_never_presses_another_button_that_came_to_stand_there() {
        let mut t = Trial::new(column(&[("connect", true), ("next", true)]));
        t.go(Way::On);
        t.key(Named::Enter, false);
        t.now(column(&[("write the sheet", true), ("next", true)]));
        assert!(!t.key(Named::Enter, false));
        t.now(column(&[("write the sheet", true), ("next", true)]));
        t.go(Way::On);
        t.key(Named::Enter, false);
        assert_eq!(t.said, ["connect", "next"], "Tab goes on from where it was");
    }

    #[test]
    fn a_button_is_the_same_one_when_only_its_number_has_changed() {
        assert_eq!(known(&("size", 13.5)), known(&("size", 14.0)));
        assert_eq!(known(&("show", true)), known(&("show", false)));
        assert_ne!(known(&("jog", 5)), known(&("jog", -5)), "the other way is another button");
        assert_ne!(known(&("size", 1.0)), known(&("show", 1.0)));
    }

    #[test]
    fn a_press_of_the_mouse_takes_the_keyboard_away() {
        let mut t = Trial::new(column(&[("one", true), ("two", true)]));
        t.go(Way::On);
        let press = Event::Mouse(mouse::Event::ButtonPressed(iced::mouse::Button::Left));
        t.event(&press, mouse::Cursor::Available(Point::new(300.0, 250.0)));
        assert!(!t.key(Named::Enter, false) && t.said.is_empty());
    }

    #[test]
    fn nothing_under_a_dialog_is_reached() {
        let layers = |hidden| {
            let under = Element::new(Under { inner: stop("under", true), hidden, hears: None });
            Element::from(widget::Column::with_children([under, stop("over", true)]))
        };
        let mut t = Trial::new(layers(false));
        t.go(Way::On);
        t.now(layers(true));
        assert!(!t.key(Named::Enter, false), "the dialog has opened over it");
        t.go(Way::On);
        t.key(Named::Enter, false);
        assert_eq!(t.said, ["over"]);
        t.now(layers(false));
        t.key(Named::Enter, false);
        assert_eq!(t.said.len(), 2, "one of them, not both: {:?}", t.said);
    }

    #[test]
    fn the_editor_gives_the_keyboard_up_to_the_button_after_it() {
        let content = widget::text_editor::Content::new();
        let editor = widget::TextEditor::new(&content).on_action(|_| "typed");
        let mut t = Trial::new(widget::Column::with_children([editor.into(), stop("one", true)]).into());
        t.go(Way::On);
        t.key(Named::Enter, false);
        t.go(Way::On);
        t.key(Named::Enter, false);
        assert_eq!(t.said, ["typed", "one"]);
    }

    #[test]
    fn a_key_of_the_window_is_heard_before_what_has_the_keyboard() {
        let hears = |key: &keyboard::Event| match key {
            keyboard::Event::KeyPressed { key: Key::Named(Named::F1), .. } => Taken::Yes(Some("help")),
            keyboard::Event::KeyPressed { key: Key::Named(Named::F2), .. } => Taken::Yes(None),
            _ => Taken::No,
        };
        let mut t = Trial::new(Element::new(Under { inner: stop("one", true), hidden: false, hears: Some(Box::new(hears)) }));
        t.go(Way::On);
        assert!(t.key(Named::F1, false) && t.key(Named::F2, false) && t.key(Named::Enter, false));
        assert!(!t.key(Named::F3, false));
        assert_eq!(t.said, ["help", "one"]);
    }

    #[test]
    fn a_list_and_a_slider_are_changed_by_the_arrows() {
        let list = |chosen| {
            let inner = widget::PickList::new(["a", "b", "c"], Some(chosen), |c| c);
            Element::new(Stop { inner: inner.into(), kind: Kind::List, live: true, does: None })
        };
        let mut t: Trial<'_> = Trial::new(list("b"));
        t.go(Way::On);
        assert!(t.key(Named::ArrowDown, false) && t.key(Named::ArrowUp, true) && !t.key(Named::Enter, false));
        assert_eq!(t.said, ["c", "a"]);
        let slider = widget::Slider::new(0.0..=10.0, 5.0, |v: f64| if v > 5.0 { "more" } else { "less" }).step(1.0);
        let mut t = Trial::new(Element::new(Stop { inner: slider.into(), kind: Kind::Slider, live: true, does: None }));
        t.go(Way::On);
        t.key(Named::ArrowRight, false);
        t.key(Named::ArrowLeft, false);
        t.key(Named::ArrowDown, true);
        assert_eq!(t.said, ["more", "less", "less"]);
    }

    #[test]
    fn what_has_the_keyboard_is_scrolled_into_sight() {
        let bounds = Rectangle::new(Point::new(0.0, 100.0), Size::new(200.0, 300.0));
        let content = Rectangle::new(Point::new(0.0, 100.0), Size::new(200.0, 1000.0));
        let at = |y: f32| Rectangle::new(Point::new(10.0, y), Size::new(80.0, 30.0));
        assert_eq!(needed(at(200.0), bounds, content, Vector::ZERO), 0.0);
        assert_eq!(needed(at(700.0), bounds, content, Vector::ZERO), 700.0 + 30.0 + ROOM - 400.0);
        assert_eq!(needed(at(200.0), bounds, content, Vector::new(0.0, 500.0)), 200.0 - ROOM - 500.0 - 100.0);
        let elsewhere = Rectangle::new(Point::new(500.0, 700.0), Size::new(80.0, 30.0));
        assert_eq!(needed(elsewhere, bounds, content, Vector::ZERO), 0.0);
    }
}
