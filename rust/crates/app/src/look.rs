//! The colours of VecScribe: a cutting mat with a sheet on it, and one accent.

use iced::theme::Palette;
use iced::widget::text_input;
use iced::widget::{button, container};
use iced::{Border, Color, Shadow, Theme, Vector, color};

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
                    background: color!(0xfbfdfc),
                    text: color!(0x16211c),
                    primary: color!(0x1d46c4),
                    success: color!(0x1d7044),
                    warning: color!(0x875400),
                    danger: color!(0xc0271f),
                },
            ),
            Self::Dark => (
                "VecScribe, dark",
                Palette {
                    background: color!(0x162621),
                    text: color!(0xe7f0eb),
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
            Self::Light => color!(0xd7e3de),
            Self::Dark => color!(0x0e1c18),
        }
    }

    /// Thin and bold lines of the mat.
    pub fn mat_lines(self) -> (Color, Color) {
        match self {
            Self::Light => (color!(0x1c5442, 0.11), color!(0x1c5442, 0.2)),
            Self::Dark => (color!(0x96dcbe, 0.07), color!(0x96dcbe, 0.14)),
        }
    }

    /// What cannot be taken: a refusal, a number out of its range.
    pub fn bad(self) -> Color {
        match self {
            Self::Light => color!(0xc0271f),
            Self::Dark => color!(0xe0463c),
        }
    }

    pub fn soft(self) -> Color {
        match self {
            Self::Light => color!(0x55655d),
            Self::Dark => color!(0x9db1a7),
        }
    }

    pub fn line(self) -> Color {
        match self {
            Self::Light => color!(0xcddad4),
            Self::Dark => color!(0x2a3f37),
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

pub fn quiet(look: Look) -> impl Fn(&Theme, button::Status) -> button::Style {
    move |theme, status| button::Style {
        background: matches!(status, button::Status::Hovered | button::Status::Pressed)
            .then(|| look.line().scale_alpha(0.5).into()),
        text_color: theme.palette().text,
        border: Border::default().color(look.line()).width(1.0).rounded(8.0),
        ..button::Style::default()
    }
}

/// A button on the white of a sheet, in either look.
pub fn paper_button(_theme: &Theme, status: button::Status) -> button::Style {
    button::Style {
        background: Some(
            if matches!(status, button::Status::Hovered | button::Status::Pressed) { color!(0xe3ebf6) } else { PAPER }.into(),
        ),
        text_color: color!(0x16211c),
        border: Border::default().color(color!(0xcddad4)).width(1.0).rounded(8.0),
        ..button::Style::default()
    }
}

/// A field; red around what cannot be taken.
pub fn field(theme: &Theme, status: text_input::Status, wrong: bool) -> text_input::Style {
    let mut style = text_input::default(theme, status);
    if wrong {
        style.border = style.border.color(theme.palette().danger).width(1.5);
    }
    style
}
