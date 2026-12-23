//! The colours of VecScribe: a cutting mat with a sheet on it, and one accent.

use iced::font::{Font, Weight};
use iced::theme::Palette;
use iced::widget::{Scrollable, button, container, pick_list, scrollable, text_editor, text_input};
use iced::{Border, Color, Element, Shadow, Theme, Vector, color};

/// The corners of buttons and fields.
const ROUND: f32 = 8.0;
/// Headings and what matters.
pub const BOLD: Font = Font { weight: Weight::Semibold, ..Font::DEFAULT };
pub const ITALIC: Font = Font { style: iced::font::Style::Italic, ..Font::DEFAULT };

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Look {
    Light,
    Dark,
}

impl Look {
    pub fn theme(self) -> Theme {
        let (name, palette) = match self {
            Self::Light => (
                "VecScribe",
                Palette {
                    background: color!(0xffffff),
                    text: color!(0x192740),
                    primary: color!(0x3257c6),
                    success: color!(0x1d7044),
                    warning: color!(0x875400),
                    danger: color!(0xc0271f),
                },
            ),
            Self::Dark => (
                "VecScribe, dark",
                Palette {
                    background: color!(0x1c2636),
                    text: color!(0xedf2fd),
                    primary: color!(0x93b1ff),
                    success: color!(0x6fce97),
                    warning: color!(0xe6b45c),
                    danger: color!(0xe0463c),
                },
            ),
        };
        Theme::custom(name, palette)
    }

    pub fn mat(self) -> Color {
        match self {
            Self::Light => color!(0xe8edf5),
            Self::Dark => color!(0x121b29),
        }
    }

    /// Thin and bold lines of the mat.
    pub fn mat_lines(self) -> (Color, Color) {
        match self {
            Self::Light => (color!(0x425d88, 0.055), color!(0x425d88, 0.085)),
            Self::Dark => (color!(0xa4bbdc, 0.07), color!(0xa4bbdc, 0.14)),
        }
    }

    /// What cannot be taken: a refusal, a number out of its range.
    pub fn bad(self) -> Color {
        match self {
            Self::Light => color!(0xc0271f),
            Self::Dark => color!(0xe0463c),
        }
    }

    /// What the person should know of.
    pub fn warn(self) -> Color {
        match self {
            Self::Light => color!(0x875400),
            Self::Dark => color!(0xe6b45c),
        }
    }

    pub fn text(self) -> Color {
        self.theme().palette().text
    }

    /// Behind what is typed and what is pressed.
    pub fn field(self) -> Color {
        match self {
            Self::Light => color!(0xffffff),
            Self::Dark => color!(0x141d2c),
        }
    }

    /// Behind what is pointed at or comes next.
    pub fn tint(self) -> Color {
        match self {
            Self::Light => color!(0xedf3ff),
            Self::Dark => color!(0x243650),
        }
    }

    pub fn soft(self) -> Color {
        match self {
            Self::Light => color!(0x52637c),
            Self::Dark => color!(0xacbdd4),
        }
    }

    pub fn line(self) -> Color {
        match self {
            Self::Light => color!(0xd5dfea),
            Self::Dark => color!(0x35465f),
        }
    }
}

/// The colours of the sheet are those of the page.
pub const PAPER: Color = color!(0xfefefe);
pub const GRID: Color = color!(0xcfe0ee);
pub const INK: Color = color!(0x1b2f86);
/// What is still to be written.
pub const PENCIL: Color = color!(0xb9c3d6);
/// Where the pen goes on.
pub const NEXT: Color = color!(0xc2532f);
/// The ring where the pen is now.
pub const PEN: Color = color!(0xc0271f);
/// Over what the carriage does not get to.
pub const BEYOND: Color = Color { r: 90.0 / 255.0, g: 85.0 / 255.0, b: 70.0 / 255.0, a: 0.16 };

pub fn panel(look: Look) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: Some(theme.palette().background.into()),
        border: Border::default().color(look.line()).width(1.0),
        ..container::Style::default()
    }
}

pub fn dialog(look: Look) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: Some(theme.palette().background.into()),
        border: Border::default().color(look.line()).width(1.0).rounded(10.0),
        shadow: Shadow { color: color!(0x0a281e, 0.35), offset: Vector::new(0.0, 10.0), blur_radius: 30.0 },
        ..container::Style::default()
    }
}

/// The notice of a new version across the top of the window, as the page's `.news`.
pub fn news(look: Look) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: Some(theme.palette().primary.scale_alpha(0.1).into()),
        border: Border::default().color(look.line()).width(1.0),
        ..container::Style::default()
    }
}

/// [`quiet`] as a plain function of the look, for where one style or another is picked.
pub fn quiet_button(look: Look) -> fn(&Theme, button::Status) -> button::Style {
    match look {
        Look::Light => |theme, status| quiet(Look::Light)(theme, status),
        Look::Dark => |theme, status| quiet(Look::Dark)(theme, status),
    }
}

fn pointed(status: button::Status) -> bool {
    matches!(status, button::Status::Hovered | button::Status::Pressed)
}

/// The same button, faint: it cannot be pressed now.
fn faint(mut style: button::Style, status: button::Status) -> button::Style {
    if status == button::Status::Disabled {
        style.background = style.background.map(|b| b.scale_alpha(0.45));
        style.text_color = style.text_color.scale_alpha(0.45);
        style.border.color = style.border.color.scale_alpha(0.6);
    }
    style
}

/// A button of the page: a field with a line around it.
pub fn quiet(look: Look) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| {
        let on = pointed(status);
        faint(
            button::Style {
                background: Some(if on { look.tint() } else { look.field() }.into()),
                text_color: theme.palette().text,
                border: Border::default().color(if on { theme.palette().primary } else { look.line() }).width(1.0).rounded(ROUND),
                ..button::Style::default()
            },
            status,
        )
    }
}

/// The button that does the main thing of its place.
pub fn main(theme: &Theme, status: button::Status) -> button::Style {
    let p = theme.palette();
    let k = if pointed(status) { 0.88 } else { 1.0 };
    let mix = |a: f32, b: f32| a * k + b * (1.0 - k);
    let back = Color::from_rgb(mix(p.primary.r, p.text.r), mix(p.primary.g, p.text.g), mix(p.primary.b, p.text.b));
    let light = p.primary.r + p.primary.g + p.primary.b > 1.5;
    faint(
        button::Style {
            background: Some(back.into()),
            text_color: if light { color!(0x0b1733) } else { Color::WHITE },
            border: Border::default().rounded(ROUND),
            ..button::Style::default()
        },
        status,
    )
}

/// The red one that stops the plotter.
pub fn stop(_theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        background: Some(if pointed(status) { color!(0xa3211a) } else { color!(0xc0271f) }.into()),
        text_color: Color::WHITE,
        border: Border::default().rounded(ROUND),
        ..button::Style::default()
    }
}

/// Words that can be pressed, in the colour of the accent.
pub fn link(theme: &Theme, status: button::Status) -> button::Style {
    let primary = theme.palette().primary;
    let style = button::Style {
        background: pointed(status).then(|| primary.scale_alpha(0.1).into()),
        text_color: primary,
        border: Border::default().rounded(ROUND),
        ..button::Style::default()
    };
    faint(style, status)
}

/// Words that can be pressed, in the colour of the text.
pub fn plain(theme: &Theme, status: button::Status) -> button::Style {
    button::Style { text_color: theme.palette().text, ..link(theme, status) }
}

/// A button on the white of a sheet, in either look.
pub fn paper_button(_theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        background: Some(
            if matches!(status, button::Status::Hovered | button::Status::Pressed) { color!(0xe3ebf6) } else { PAPER }.into(),
        ),
        text_color: color!(0x192740),
        border: Border::default().color(color!(0xd5dfea)).width(1.0).rounded(8.0),
        ..button::Style::default()
    }
}

/// The cross of a card that lies on the paper.
pub fn paper_cross(theme: &Theme, status: button::Status) -> button::Style {
    let plain = paper_button(theme, status);
    let on = matches!(status, button::Status::Hovered | button::Status::Pressed);
    button::Style {
        background: plain.background.filter(|_| on),
        text_color: color!(0x435776),
        border: Border::default().rounded(8.0),
        ..plain
    }
}

fn around(look: Look, theme: &Theme, on: bool) -> Border {
    Border::default().color(if on { theme.palette().primary } else { look.line() }).width(1.0).rounded(ROUND)
}

/// A field of the page.
pub fn input(look: Look) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |theme, status| {
        let on = matches!(status, text_input::Status::Focused { .. } | text_input::Status::Hovered);
        text_input::Style {
            background: look.field().into(),
            border: around(look, theme, on),
            placeholder: look.soft(),
            value: theme.palette().text,
            ..text_input::default(theme, status)
        }
    }
}

/// [`input`]; red around what cannot be taken.
pub fn number(look: Look, wrong: bool) -> impl Fn(&Theme, text_input::Status) -> text_input::Style {
    move |theme, status| {
        let mut style = input(look)(theme, status);
        if wrong {
            style.border = style.border.color(theme.palette().danger).width(1.5);
        }
        style
    }
}

/// The text of the note.
pub fn editor(look: Look) -> impl Fn(&Theme, text_editor::Status) -> text_editor::Style {
    move |theme, status| {
        let on = matches!(status, text_editor::Status::Focused { .. } | text_editor::Status::Hovered);
        text_editor::Style {
            background: look.field().into(),
            border: around(look, theme, on),
            placeholder: look.soft(),
            value: theme.palette().text,
            ..text_editor::default(theme, status)
        }
    }
}

/// A list to choose from.
pub fn pick(look: Look) -> impl Fn(&Theme, pick_list::Status) -> pick_list::Style {
    move |theme, status| {
        let on = matches!(status, pick_list::Status::Opened { .. } | pick_list::Status::Hovered);
        pick_list::Style {
            background: look.field().into(),
            border: around(look, theme, on),
            text_color: theme.palette().text,
            placeholder_color: look.soft(),
            handle_color: look.soft(),
        }
    }
}

/// A panel beside the sheet.
pub fn well(look: Look) -> impl Fn(&Theme) -> container::Style {
    move |_| container::Style {
        background: Some(look.tint().into()),
        border: Border::default().rounded(10.0),
        ..container::Style::default()
    }
}

pub fn card(look: Look) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: Some(theme.palette().background.into()),
        border: Border::default().color(look.line()).width(1.0).rounded(14.0),
        shadow: Shadow { color: color!(0x11213c, 0.08), offset: Vector::new(0.0, 3.0), blur_radius: 12.0 },
        ..container::Style::default()
    }
}

/// What is told in a place of its own, with a line of its colour around.
pub fn note(colour: Color) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: Some(theme.palette().background.into()),
        border: Border::default().color(colour).width(1.0).rounded(ROUND),
        ..container::Style::default()
    }
}

/// A step before writing; the next one to take stands out.
pub fn step(look: Look, next: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| container::Style {
        background: next.then(|| look.tint().into()),
        border: around(look, theme, next),
        ..container::Style::default()
    }
}

/// The mark of a step: full once it is taken.
pub fn mark(look: Look, done: bool, next: bool) -> impl Fn(&Theme) -> container::Style {
    move |theme| {
        let p = theme.palette();
        let colour = if done {
            p.success
        } else if next {
            p.primary
        } else {
            look.line()
        };
        container::Style {
            background: done.then(|| colour.into()),
            border: Border::default().color(colour).width(2.0).rounded(10.0),
            ..container::Style::default()
        }
    }
}

/// What scrolls down when it is long, with a thin bar at its side.
pub fn scrolled<'a, M: 'a>(inner: impl Into<Element<'a, M>>, look: Look) -> Scrollable<'a, M> {
    let bar = scrollable::Scrollbar::new().width(5).scroller_width(5).margin(4);
    scrollable(inner).direction(scrollable::Direction::Vertical(bar)).style(scroll(look))
}

/// A line of a list to choose from; `on` is the one chosen.
pub fn line(look: Look, on: bool) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| button::Style {
        background: (on || pointed(status)).then(|| look.tint().into()),
        text_color: theme.palette().text,
        border: Border::default().rounded(8.0),
        ..button::Style::default()
    }
}

/// A button on the colour of a message.
pub fn on_colour(_theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        background: Some(Color::WHITE.scale_alpha(if pointed(status) { 0.34 } else { 0.2 }).into()),
        text_color: Color::WHITE,
        border: Border::default().rounded(8.0),
        ..button::Style::default()
    }
}

/// A bar that scrolls a panel: faint until it is wanted.
pub fn scroll(look: Look) -> impl Fn(&Theme, scrollable::Status) -> scrollable::Style {
    move |theme, status| {
        let wanted = !matches!(status, scrollable::Status::Active { .. });
        let mut style = scrollable::default(theme, status);
        for rail in [&mut style.vertical_rail, &mut style.horizontal_rail] {
            rail.background = None;
            rail.border = Border::default();
            rail.scroller.background = if wanted { look.soft().scale_alpha(0.6) } else { look.line() }.into();
            rail.scroller.border = Border::default().rounded(3.0);
        }
        style
    }
}
