//! The first-run tour, as `web/tutorial.js` has it: it works on the real window, a ring marks what to use, and a
//! lesson ends by itself once the thing is done. Lessons about what is ready already are not given.

use iced::widget::{Space, column, container, progress_bar, row, text};
use iced::{Border, Center, Element, Fill, Shadow, Theme, Vector};

use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::reach::button;
use crate::wizard::Stage;

/// What of the window a lesson marks.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Target {
    Connect,
    Pen,
    Axes,
    Origin,
    Outline,
    Paper,
    Text,
    Sheet,
    Write,
    Job,
    Tour,
}

/// What the extra button of a lesson does.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Extra {
    /// Connects the simulated plotter.
    Demo,
    Wizard(Stage),
    /// Puts a sample note in place of the text, which is kept among the notes.
    Sample,
    /// Asks for the axes again: the carriage went the wrong way.
    WrongWay,
}

/// What the tour sees of the window.
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Seen {
    pub connected: bool,
    /// Pen, axes, zero.
    pub ready: [bool; 3],
    pub running: bool,
    /// Of the last job.
    pub label: String,
    pub state: String,
    /// A text is laid out.
    pub laid: bool,
}

type Done = fn(&Seen, &Seen) -> bool;

struct Lesson {
    id: &'static str,
    target: Target,
    /// Possible without a plotter.
    offline: bool,
    /// Ends the lesson: of now and of the report before.
    done: Option<Done>,
    extra: Option<(&'static str, Extra)>,
    /// The extra button is the usual way to finish it.
    way: bool,
    /// It is not left by itself.
    stay: bool,
    /// Only read: "Next" is the main button all along.
    reading: bool,
}

const fn lesson(id: &'static str, target: Target, offline: bool, done: Option<Done>) -> Lesson {
    Lesson { id, target, offline, done, extra: None, way: false, stay: false, reading: false }
}

const LESSONS: [Lesson; 11] = [
    Lesson { extra: Some(("tDemo", Extra::Demo)), ..lesson("connect", Target::Connect, true, Some(|s, _| s.connected)) },
    Lesson {
        extra: Some(("setUp", Extra::Wizard(Stage::Pen))),
        way: true,
        ..lesson("pen", Target::Pen, false, Some(|s, _| s.ready[0]))
    },
    Lesson {
        extra: Some(("setUp", Extra::Wizard(Stage::Axes))),
        way: true,
        ..lesson("axes", Target::Axes, false, Some(|s, _| s.ready[1]))
    },
    lesson("origin", Target::Origin, false, Some(|s, _| s.ready[2])),
    Lesson {
        extra: Some(("tWrongWay", Extra::WrongWay)),
        ..lesson(
            "outline",
            Target::Outline,
            false,
            Some(|s, was| was.running && !s.running && s.label == "outline" && s.state == "done"),
        )
    },
    lesson("sheet", Target::Paper, true, None),
    Lesson {
        stay: true,
        extra: Some(("tSample", Extra::Sample)),
        way: true,
        ..lesson("text", Target::Text, true, Some(|s, _| s.laid))
    },
    lesson("look", Target::Sheet, true, None),
    lesson("write", Target::Write, false, Some(|s, _| s.running && s.label != "outline")),
    Lesson { reading: true, ..lesson("running", Target::Job, false, Some(|s, _| !s.running)) },
    lesson("end", Target::Tour, true, None),
];

/// What the person does on the card of the tour.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Msg {
    Next,
    Back,
    Close,
    Extra,
}

/// What the window does then.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Outcome {
    Stay,
    /// The tour is over: it is remembered as seen.
    End,
    Extra(Extra),
}

/// A tour going on.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Tour {
    step: usize,
    /// The lesson was not done when it was shown: once it is, the next one comes.
    waiting: bool,
}

impl Tour {
    /// From the first lesson that is not done yet.
    pub fn start(now: &Seen) -> Self {
        let mut tour = Self { step: 0, waiting: false };
        tour.go_from(0, now);
        tour
    }

    fn lesson(&self) -> &'static Lesson {
        &LESSONS[self.step]
    }

    fn is_done(&self, now: &Seen, before: &Seen) -> bool {
        self.lesson().done.is_some_and(|done| done(now, before))
    }

    /// The first lesson from `step` on that is still to do; the last one in any case.
    fn go_from(&mut self, step: usize, now: &Seen) {
        let last = LESSONS.len() - 1;
        self.step = step.min(last);
        while self.step < last && !self.lesson().stay && self.is_done(now, now) {
            self.step += 1;
        }
        self.shown(now);
    }

    /// A lesson is shown anew: going back to a finished lesson stays there.
    fn shown(&mut self, now: &Seen) {
        self.waiting = self.lesson().done.is_some() && !self.is_done(now, now);
    }

    /// With every report of the plotter.
    pub fn status(&mut self, now: &Seen, before: &Seen) {
        if !now.connected && !self.lesson().offline && before.connected {
            self.step = 0; // the plotter went away: back to connecting
            self.shown(now);
            return;
        }
        if self.waiting && !self.lesson().stay && self.is_done(now, before) {
            self.go_from(self.step + 1, now);
        }
    }

    pub fn update(&mut self, msg: Msg, now: &Seen) -> Outcome {
        match msg {
            Msg::Next if self.step == LESSONS.len() - 1 => Outcome::End,
            Msg::Next => {
                self.go_from(self.step + 1, now);
                Outcome::Stay
            }
            Msg::Back => {
                self.step = self.step.saturating_sub(1);
                self.shown(now);
                Outcome::Stay
            }
            Msg::Close => Outcome::End,
            Msg::Extra => self.lesson().extra.map_or(Outcome::Stay, |(_, extra)| Outcome::Extra(extra)),
        }
    }

    /// What the ring marks.
    pub fn target(&self) -> Target {
        self.lesson().target
    }

    /// The card at the foot of the window.
    pub fn view(&self, lang: Lang, look: Look, now: &Seen) -> Element<'_, Msg> {
        let l = self.lesson();
        let n = LESSONS.len();
        let last = self.step == n - 1;
        let finished = l.done.is_none() || l.reading || self.is_done(now, now);
        let quiet = |label: String, msg| button(text(label).size(13)).padding([6, 12]).style(look::quiet(look)).on_press(msg);
        let strong = |label: String, msg| button(text(label).size(13)).padding([6, 12]).style(look::main).on_press(msg);
        let next_label = lang.t(if last {
            "tFinish"
        } else if finished {
            "tNext"
        } else {
            "tSkip"
        });
        let next = if finished { strong(next_label, Msg::Next) } else { quiet(next_label, Msg::Next) };
        let extra = l
            .extra
            .map(|(key, _)| if !finished && l.way { strong(lang.t(key), Msg::Extra) } else { quiet(lang.t(key), Msg::Extra) });
        let back = (self.step > 0)
            .then(|| button(text(lang.t("tBack")).size(13)).padding([6, 0]).style(look::plain).on_press(Msg::Back));
        let count = lang.tf("tCount", &[("i", (self.step + 1).to_string()), ("n", n.to_string())]);
        let close =
            button(text(lang.t("tClose")).size(12).color(look.soft())).padding([2, 4]).style(look::plain).on_press(Msg::Close);
        let body = column![
            row![text(count).size(12).color(look.soft()).width(Fill), close].align_y(Center),
            text(lang.t(&format!("t.{}", l.id))).size(18),
            text(lang.t(&format!("t.{}Text", l.id))).size(13),
            row![back, Space::new().width(Fill), extra, next].spacing(8).align_y(Center),
        ]
        .spacing(8)
        .padding([14, 18]);
        let share = (self.step + 1) as f32 / n as f32;
        let card = column![progress_bar(0.0..=1.0, share).girth(4), body];
        container(card)
            .width(Fill)
            .max_width(480)
            .clip(true)
            .style(move |theme: &Theme| container::Style {
                background: Some(theme.palette().background.into()),
                border: Border::default().color(theme.palette().primary).width(1.0).rounded(14.0),
                shadow: Shadow { color: iced::color!(0x0a281e, 0.3), offset: Vector::new(0.0, 8.0), blur_radius: 24.0 },
                ..container::Style::default()
            })
            .into()
    }
}

/// The ring around what a lesson marks: while a tour goes on its targets get room for it, so that nothing moves from
/// one lesson to the next.
pub fn ring<'a, M: 'a>(tour: Option<&Tour>, target: Target, inner: impl Into<Element<'a, M>>) -> Element<'a, M> {
    let Some(tour) = tour else { return inner.into() };
    let lit = tour.target() == target;
    container(inner)
        .padding(3)
        .style(move |theme: &Theme| container::Style {
            border: Border::default()
                .color(if lit { theme.palette().primary } else { iced::Color::TRANSPARENT })
                .width(2.5)
                .rounded(10.0),
            ..container::Style::default()
        })
        .into()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seen(connected: bool, ready: [bool; 3]) -> Seen {
        Seen { connected, ready, ..Seen::default() }
    }

    #[test]
    fn what_is_ready_is_not_taught_and_a_done_lesson_goes_on_by_itself() {
        let offline = Seen::default();
        let mut tour = Tour::start(&offline);
        assert_eq!(tour.target(), Target::Connect);
        // connected with the pen set up already: the pen lesson is passed over
        let now = seen(true, [true, false, false]);
        tour.status(&now, &offline);
        assert_eq!(tour.target(), Target::Axes);
        let axes = seen(true, [true, true, false]);
        tour.status(&axes, &now);
        assert_eq!(tour.target(), Target::Origin);
        // the plotter goes away: back to connecting
        tour.status(&offline, &axes);
        assert_eq!(tour.target(), Target::Connect);
        // all ready when it starts: from the outline on
        let ready = seen(true, [true; 3]);
        assert_eq!(Tour::start(&ready).target(), Target::Outline);
    }

    #[test]
    fn the_outline_lesson_ends_with_a_traced_sheet_and_the_text_one_stays() {
        let ready = seen(true, [true; 3]);
        let mut tour = Tour::start(&ready);
        let tracing = Seen { running: true, label: "outline".to_owned(), state: "running".to_owned(), ..ready.clone() };
        tour.status(&tracing, &ready);
        assert_eq!(tour.target(), Target::Outline);
        let traced = Seen { running: false, state: "done".to_owned(), ..tracing.clone() };
        tour.status(&traced, &tracing);
        assert_eq!(tour.target(), Target::Paper, "the paper has nothing to be done");
        assert_eq!(tour.update(Msg::Next, &traced), Outcome::Stay);
        assert_eq!(tour.target(), Target::Text);
        assert_eq!(tour.update(Msg::Extra, &traced), Outcome::Extra(Extra::Sample));
        let laid = Seen { laid: true, ..traced.clone() };
        tour.status(&laid, &traced);
        assert_eq!(tour.target(), Target::Text, "a note is looked at before going on");
        tour.update(Msg::Next, &laid);
        assert_eq!(tour.target(), Target::Sheet);
        tour.update(Msg::Back, &laid);
        assert_eq!(tour.target(), Target::Text);
    }

    #[test]
    fn the_last_lesson_ends_the_tour() {
        let offline = Seen::default();
        let mut tour = Tour::start(&offline);
        assert_eq!(tour.update(Msg::Extra, &offline), Outcome::Extra(Extra::Demo));
        let mut steps = 0;
        while tour.update(Msg::Next, &offline) == Outcome::Stay {
            steps += 1;
        }
        // nothing runs, so the lesson about a running sheet is done already and passed over
        assert_eq!((steps, tour.target()), (LESSONS.len() - 2, Target::Tour));
        assert_eq!(tour.update(Msg::Close, &offline), Outcome::End);
    }
}
