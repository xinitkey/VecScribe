//! The screens of the wizard, as `SCREENS` of `web/wizard.js` builds them.

use iced::widget::canvas::{self, Frame, Geometry, Path, Stroke};
use iced::widget::{Space, canvas as picture, column, container, pick_list, row, text, text_input};
use iced::{Center, Color, Element, Fill, Point, Rectangle, Renderer, Theme, Vector, color, mouse};
use vecscribe_device::plotter::PlotterStatus;
use vecscribe_machine::profile::{Corner, Direction, MachineProfile, PenMechanism};

use super::{
    ARROW_STEP, Act, CORNERS, DIRECTIONS, Edit, MARGIN, PEN_TRY, Phase, Screen, TESTS, Wizard, arrow, corner_key, far_corner,
    js_number, ready,
};
use crate::app::Choice;
use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::reach::{Kind, arrows, button, checkbox};

/// What the wizard says to the window.
#[derive(Debug, Clone)]
pub enum Msg {
    Press(Act),
    Edit(Edit),
    Close,
    Stop,
}

/// What a screen is drawn from besides the wizard.
pub struct Seen<'a> {
    pub lang: Lang,
    pub look: Look,
    pub status: &'a PlotterStatus,
    pub profile: &'a MachineProfile,
    /// The sheet of the note, mm, for the outline.
    pub sheet: (f64, f64),
}

const RED: Color = color!(0xc0271f);
const BLUE: Color = color!(0x1d46c4);

type Part<'a> = Element<'a, Msg>;

struct Draw<'a, 'w> {
    w: &'w Wizard,
    seen: &'w Seen<'a>,
    body: Vec<Part<'a>>,
    foot: Vec<Part<'a>>,
}

impl<'a> Draw<'a, '_> {
    /// A text with its unit filled in.
    fn t(&self, key: &str) -> String {
        self.w.units.t(self.seen.lang, key)
    }

    fn tf(&self, key: &str, values: &[(&str, String)]) -> String {
        self.w.units.tf(self.seen.lang, key, values)
    }

    /// A length with its unit.
    fn length(&self, mm: f64) -> String {
        self.w.units.length(mm, self.seen.lang)
    }

    /// A move the page tells in centimetres.
    fn rough(&self, mm: f64) -> String {
        self.w.units.rough(mm, self.seen.lang)
    }

    fn line(&mut self, words: String) {
        self.body.push(text(words).size(14).into());
    }

    fn ask(&mut self, words: String) {
        self.body.push(text(words).size(18).width(Fill).center().into());
    }

    fn hint(&mut self, words: String) {
        self.body.push(text(words).size(12).color(self.seen.look.soft()).into());
    }

    fn count(&mut self, words: String) {
        self.body.push(text(words).size(13).color(self.seen.look.soft()).width(Fill).center().into());
    }

    fn note(&mut self, words: String, colour: Color) {
        self.body.push(boxed(text(words).size(13).color(colour).into(), colour));
    }

    fn todo(&mut self, keys: &[&str]) {
        let items = keys.iter().enumerate().map(|(i, k)| {
            row![
                text(format!("{}.", i + 1)).size(14).color(self.seen.look.theme().palette().primary).width(22),
                text(self.t(k)).size(14).width(Fill)
            ]
            .into()
        });
        self.body.push(column(items).spacing(6).into());
    }

    fn free(&self) -> bool {
        !self.w.busy
    }

    fn button(&self, label: String, act: Act) -> Part<'a> {
        button(text(label).size(14).center())
            .padding([9, 16])
            .style(look::quiet(self.seen.look))
            .on_press_maybe(self.free().then_some(Msg::Press(act)))
            .into()
    }

    fn primary(&self, label: String, act: Option<Act>) -> Part<'a> {
        button(text(label).size(14).center())
            .padding([9, 16])
            .style(look::main)
            .on_press_maybe(act.filter(|_| self.free()).map(Msg::Press))
            .into()
    }

    /// Answers side by side.
    fn options(&mut self, parts: Vec<Part<'a>>) {
        self.body.push(row(parts).spacing(8).into());
    }

    /// The sheet as the reader sees it, with four big answers around it.
    fn compass(&mut self, work: fn(Direction) -> Act, enabled: bool, goal: Option<Corner>) {
        let side = |d: Direction, wide: bool| -> Part<'a> {
            let b = button(text(arrow(d)).size(26).width(Fill).center())
                .padding([8, 0])
                .style(look::quiet(self.seen.look))
                .on_press_maybe((enabled && self.free()).then_some(Msg::Press(work(d))));
            if wide { b.width(176).into() } else { b.width(64).height(208).into() }
        };
        let w = self.w;
        let dot = (goal.is_none()).then(|| {
            let live = self.seen.status.simulated;
            let mpos = self.seen.status.machine.mpos.as_ref().filter(|m| m.len() >= 2);
            match (live, mpos, w.centre) {
                (true, Some(m), Some(c)) => Vector::new(((m[0] - c.x) * 0.5) as f32, ((m[1] - c.y) * 0.5) as f32),
                _ => Vector::ZERO,
            }
        });
        let page = picture(Page { top: self.t("wPageTop"), goal, dot }).width(176).height(208);
        let gap = || Space::new().width(64);
        let [up, left, right, down] = DIRECTIONS;
        self.body.push(
            container(
                column![
                    row![gap(), side(up, true), gap()].spacing(10),
                    row![side(left, false), page, side(right, false)].spacing(10).align_y(Center),
                    row![gap(), side(down, true), gap()].spacing(10),
                ]
                .spacing(10),
            )
            .width(Fill)
            .center_x(Fill)
            .into(),
        );
    }

    fn step_picker(&mut self) {
        let steps: Vec<Choice> =
            self.w.units.wizard_steps().iter().map(|n| Choice::new(js_number(*n), self.length(*n))).collect();
        let chosen = steps.iter().find(|c| c.key == js_number(self.w.step)).cloned();
        let list = arrows(
            Kind::List,
            pick_list(steps, chosen, |c: Choice| Msg::Edit(Edit::Step(c.key.parse().unwrap_or(10.0))))
                .text_size(13)
                .padding([7, 10])
                .style(look::pick(self.seen.look)),
        );
        self.body.push(row![text(self.t("step")).size(13), list].spacing(8).align_y(Center).into());
    }

    fn corner_picker(&mut self) {
        let pick = |c: Corner| {
            let on = self.w.corner == c;
            button(text(self.t(corner_key(c))).size(13).width(Fill).center())
                .padding([10, 6])
                .width(Fill)
                .style(if on { look::main } else { look::paper_button })
                .on_press_maybe(self.free().then_some(Msg::Edit(Edit::Corner(c))))
        };
        let [a, b, c, d] = CORNERS;
        self.body.push(
            container(
                container(column![row![pick(a), pick(b)].spacing(32), row![pick(c), pick(d)].spacing(32)].spacing(72))
                    .padding(10)
                    .max_width(320)
                    .style(|_| container::Style { background: Some(look::PAPER.into()), ..container::Style::default() }),
            )
            .center_x(Fill)
            .into(),
        );
    }

    fn motors_note(&mut self) {
        let s = self.seen.status;
        if s.motors != "released" || self.seen.profile.pen.mechanism != PenMechanism::Z {
            return;
        }
        let parts: Vec<Part<'a>> = if self.w.asking_motors {
            vec![
                text(self.t("motorsConfirm")).size(13).into(),
                row![
                    button(text(self.seen.lang.own("Нет", "No")).size(13))
                        .padding([6, 12])
                        .style(look::quiet(self.seen.look))
                        .on_press(Msg::Edit(Edit::AskMotors(false))),
                    button(text(self.t("keepMotors")).size(13))
                        .padding([6, 12])
                        .style(look::main)
                        .on_press_maybe(self.free().then_some(Msg::Press(Act::KeepMotors))),
                ]
                .spacing(8)
                .into(),
            ]
        } else {
            vec![
                text(self.t("motorsHint")).size(13).color(self.seen.look.warn()).into(),
                button(text(self.t("keepMotors")).size(13))
                    .padding([6, 12])
                    .style(look::quiet(self.seen.look))
                    .on_press_maybe(self.free().then_some(Msg::Edit(Edit::AskMotors(true))))
                    .into(),
            ]
        };
        self.body.push(boxed(column(parts).spacing(8).into(), self.seen.look.warn()));
    }

    /// The pen's way of moving: `−0.5 −0.1 [depth] +0.1 +0.5`.
    fn probe(&mut self, parts: Vec<Part<'a>>) {
        self.body.push(row(parts).spacing(8).align_y(Center).into());
    }
}

/// A note with a frame of its colour.
fn boxed(inner: Part<'_>, colour: Color) -> Part<'_> {
    container(inner)
        .padding([10, 12])
        .width(Fill)
        .style(move |theme: &Theme| container::Style {
            background: Some(theme.palette().background.into()),
            border: iced::Border::default().color(colour).width(1.0).rounded(8.0),
            ..container::Style::default()
        })
        .into()
}

impl Wizard {
    /// The dialog of the wizard.
    pub fn view<'a>(&'a self, seen: &Seen<'a>) -> Element<'a, Msg> {
        let mut d = Draw { w: self, seen, body: Vec::new(), foot: Vec::new() };
        d.screen();
        let lang = seen.lang;
        let head = row![
            text(lang.t(self.title())).size(19).width(Fill),
            button(text(lang.t("stop")).size(14)).padding([8, 16]).style(look::stop).on_press(Msg::Stop),
            button(text(lang.t("close")).size(14)).padding([8, 16]).style(look::quiet(seen.look)).on_press(Msg::Close),
        ]
        .spacing(10)
        .align_y(Center);
        let mut all = vec![
            head.into(),
            look::scrolled(column(d.body).spacing(14).padding(iced::Padding::new(4.0).right(14.0)), seen.look)
                .height(iced::Shrink)
                .into(),
        ];
        if !d.foot.is_empty() {
            all.push(row![Space::new().width(Fill), row(d.foot).spacing(8)].into());
        }
        container(column(all).spacing(16)).padding(22).max_width(600).max_height(780).style(look::dialog(seen.look)).into()
    }
}

impl Draw<'_, '_> {
    #[expect(clippy::too_many_lines, reason = "one screen after another, as SCREENS of the page")]
    fn screen(&mut self) {
        let w = self.w;
        let profile = self.seen.profile;
        match w.screen {
            Screen::PenKind => {
                self.line(self.t("wKind"));
                let parts = vec![
                    self.button(self.t("wKindZ"), Act::ChoosePen(PenMechanism::Z)),
                    self.button(self.t("wKindS"), Act::ChoosePen(PenMechanism::Spindle)),
                ];
                self.options(parts);
                self.hint(self.t("wKindHint"));
            }
            Screen::PenUp => {
                self.line(self.t("wUp"));
                self.todo(&["wUp1", "wUp2", "wUp3"]);
                self.motors_note();
                self.hint(self.tf("wUpStuck", &[("n", self.length(1.0))]));
                let one = w.units.bare(1.0);
                let parts =
                    vec![self.button(format!("Z −{one}"), Act::JogZ(-1.0)), self.button(format!("Z +{one}"), Act::JogZ(1.0))];
                self.options(parts);
                self.foot.push(self.primary(self.t("wIsUp"), Some(Act::IsUp)));
            }
            Screen::PenWay => {
                if w.phase != Phase::Ask {
                    let n = self.length(PEN_TRY);
                    self.line(self.tf("wWay", &[("n", n.clone())]));
                    self.foot.push(self.primary(self.tf("wWayTry", &[("n", n)]), Some(Act::WayTry)));
                    return;
                }
                self.ask(self.t("wWayAsk"));
                let parts = vec![
                    self.button(self.t("wWayDown"), Act::WayDown),
                    self.button(self.t("wWayUp"), Act::WayUp),
                    self.button(self.t("wWayNone"), Act::WayNone),
                ];
                self.options(parts);
            }
            Screen::PenDead => {
                self.line(self.t("wDead"));
                self.todo(&["wDead1", "wDead2", "wDead3"]);
                self.foot.push(self.button(self.t("wTryServo"), Act::ChoosePen(PenMechanism::Spindle)));
                self.foot.push(self.primary(self.t("wAgain"), Some(Act::Again)));
            }
            Screen::PenDown => {
                self.line(self.t("wDown"));
                let depth = w.depth_now(profile);
                let shown = w.units.height(super::tenth(depth), self.seen.lang);
                let (fine, coarse) = (w.units.bare(0.1), w.units.bare(0.5));
                let parts = vec![
                    self.button(self.tf("wHigher", &[("n", coarse.clone())]), Act::Lower(-0.5)),
                    self.button(self.tf("wHigher", &[("n", fine.clone())]), Act::Lower(-0.1)),
                    text(shown).size(18).width(Fill).center().into(),
                    self.button(self.tf("wLower", &[("n", fine)]), Act::Lower(0.1)),
                    self.button(self.tf("wLower", &[("n", coarse)]), Act::Lower(0.5)),
                ];
                self.probe(parts);
                self.hint(self.t("wDownHint"));
                self.foot.push(self.primary(self.t("wWrites"), (depth > 0.0).then_some(Act::Writes)));
            }
            Screen::PenLift => {
                self.ask(self.t("wLift"));
                self.foot.push(self.button(self.t("wLiftNo"), Act::LiftNo));
                self.foot.push(self.button(self.t("wLiftAgain"), Act::LiftAgain));
                self.foot.push(self.primary(self.t("wLiftYes"), Some(Act::LiftYes)));
            }
            Screen::Servo => {
                self.line(self.t("wServo"));
                let parts = vec![
                    self.button("−5".to_owned(), Act::Servo(-5)),
                    self.button("−1".to_owned(), Act::Servo(-1)),
                    text(format!("S {}", w.s)).size(18).width(Fill).center().into(),
                    self.button("+1".to_owned(), Act::Servo(1)),
                    self.button("+5".to_owned(), Act::Servo(5)),
                ];
                self.probe(parts);
                let taken = |key: &str, v: Option<i64>| match v {
                    Some(v) => format!("{}: {v}", self.t(key)),
                    None => self.t(key),
                };
                let parts = vec![
                    self.button(taken("takeUp", w.servo_up), Act::TakeUp),
                    self.button(taken("takeDown", w.servo_down), Act::TakeDown),
                ];
                self.options(parts);
                self.hint(self.t("wServoHint"));
                let can = matches!((w.servo_up, w.servo_down), (Some(u), Some(d)) if u != d);
                self.foot.push(self.primary(self.t("savePen"), can.then_some(Act::SaveServo)));
            }
            Screen::PenDone => {
                self.line(self.t("wPenDone"));
                self.foot.push(self.button(self.t("wToAxes"), Act::ToAxes));
                self.foot.push(self.primary(self.t("wFinish"), Some(Act::Finish)));
            }
            Screen::Middle => self.middle(),
            Screen::Tests => {
                self.count(self.tf("wCount", &[("i", (w.at + 1).to_string()), ("n", TESTS.len().to_string())]));
                if w.phase == Phase::Problem {
                    if let Some(problem) = &w.problem {
                        self.note(problem.text(self.seen.lang), self.seen.look.warn());
                    }
                    self.foot.push(self.button(self.t("wFromMiddle"), Act::FromMiddle));
                    self.foot.push(self.primary(self.t("wRepeatPair"), Some(Act::RepeatPair)));
                    return;
                }
                let asking = w.phase == Phase::Ask;
                let key = match w.phase {
                    Phase::Ask => "wAsk",
                    Phase::Back => "wBack",
                    _ => "wMoving",
                };
                self.ask(self.tf(key, &[("n", self.rough(w.distance))]));
                self.compass(Act::Answer, asking, None);
                self.hint(self.t("wAskHint"));
                if asking {
                    self.foot.push(self.button(self.t("wTrouble"), Act::Trouble));
                    self.foot.push(self.button(self.t("wRepeat"), Act::Repeat));
                }
            }
            Screen::Trouble => {
                self.line(self.t("wTroubleText"));
                self.todo(&["wTrouble1", "wTrouble2", "wTrouble3", "wTrouble4"]);
                self.foot.push(self.primary(self.t("wRestart"), Some(Act::Restart)));
            }
            Screen::Arrows => {
                self.line(self.t("wArrows"));
                self.compass(Act::Nudge, true, None);
                self.hint(self.tf("wArrowsHint", &[("n", self.rough(ARROW_STEP))]));
                self.foot.push(self.button(self.t("wArrowsNo"), Act::Restart));
                self.foot.push(self.primary(self.t("wArrowsYes"), Some(Act::ArrowsYes)));
            }
            Screen::Corner => {
                self.line(self.t("wCorner"));
                self.corner_picker();
                self.hint(self.t("wCornerHint"));
                self.foot.push(self.button(self.t("wTypeField"), Act::TypeField));
                self.foot.push(self.primary(self.t("wNext"), Some(Act::Next)));
            }
            Screen::Far => {
                let goal = far_corner(w.corner);
                let corner = self.t(corner_key(goal));
                self.count(self.tf("wCornerCount", &[("i", "1".into())]));
                self.ask(self.tf("wFar", &[("corner", corner.clone())]));
                self.note(self.t("wFarNotSheet"), self.seen.look.soft());
                self.compass(Act::Nudge, true, Some(goal));
                self.step_picker();
                self.hint(self.tf("wFarHint", &[("fine", self.length(w.units.wizard_steps()[0]))]));
                self.foot.push(self.button(self.t("wTypeField"), Act::TypeField));
                self.foot.push(self.primary(self.tf("wFarHere", &[("corner", corner)]), Some(Act::FarHere)));
            }
            Screen::Typed => {
                let units = w.units.in_words(self.seen.lang).to_owned();
                self.line(self.tf("wTyped", &[("units", units), ("margin", self.length(MARGIN))]));
                let field = |label: String, value: &str, edit: fn(String) -> Edit| {
                    column![
                        text(label).size(12).color(self.seen.look.soft()),
                        text_input("", value)
                            .on_input(move |t| Msg::Edit(edit(t)))
                            .size(14)
                            .padding(8)
                            .style(look::input(self.seen.look)),
                    ]
                    .spacing(4)
                    .width(Fill)
                };
                self.body.push(
                    row![field(self.t("wWidth"), &w.width, Edit::Width), field(self.t("wHeight"), &w.height, Edit::Height)]
                        .spacing(12)
                        .into(),
                );
                self.foot.push(self.button(self.t("wMeasure"), Act::Measure));
                self.foot.push(self.primary(self.t("wNext"), Some(Act::TypedNext)));
            }
            Screen::Park => {
                let corner = self.t(corner_key(w.corner));
                let field = w.field_now();
                self.count(self.tf("wCornerCount", &[("i", "2".into())]));
                self.ask(self.tf("wPark", &[("corner", corner.clone())]));
                self.compass(Act::Nudge, true, Some(w.corner));
                let said = w.field_text(field).text(self.seen.lang);
                self.body.push(
                    text(said)
                        .size(14)
                        .color(if field.ok { self.seen.look.theme().palette().success } else { self.seen.look.warn() })
                        .width(Fill)
                        .center()
                        .into(),
                );
                self.step_picker();
                self.hint(self.tf("wParkHint", &[("corner", corner)]));
                self.foot.push(self.button(self.t("wToFar"), Act::ToFar));
                self.foot.push(self.primary(self.t("wParkHere"), field.ok.then_some(Act::ParkHere)));
            }
            Screen::AxesDone => {
                let (width, height) = w.result;
                let corner = self.t(corner_key(w.corner));
                let size = w.units.area(width, height, self.seen.lang);
                self.line(self.tf("wAxesDone", &[("size", size), ("corner", corner)]));
                let s = self.seen.status;
                if !ready(s, "pen") {
                    self.foot.push(self.primary(self.t("wToPen"), Some(Act::ToPen)));
                } else if s.job.running() {
                    // a sheet is paused: the outline has to wait
                    self.hint(self.t("wGoOn"));
                    self.foot.push(self.primary(self.t("wFinish"), Some(Act::Finish)));
                } else {
                    self.hint(self.t("wOutlineHint"));
                    let (width, height) = self.seen.sheet;
                    self.foot.push(self.button(self.t("wFinish"), Act::Finish));
                    self.foot.push(self.primary(self.t("outline"), Some(Act::Outline { width, height })));
                }
            }
            Screen::Outline => match w.phase {
                Phase::Running => self.ask(self.t("wOutlineRuns")),
                Phase::Ask => {
                    self.ask(self.t("wOutlineAsk"));
                    self.foot.push(self.button(self.t("wOutlineNo"), Act::Restart));
                    self.foot.push(self.primary(self.t("wOutlineYes"), Some(Act::Finish)));
                }
                _ => {
                    self.line(self.t("wOutlineBroken"));
                    self.foot.push(self.primary(self.t("wRestart"), Some(Act::Restart)));
                }
            },
            Screen::Stopped => {
                self.ask(self.t("wStopped"));
                self.todo(&["wStopped1", "wStopped2", "wStopped3"]);
                self.foot.push(self.primary(self.t("wUnlock"), Some(Act::Unlock)));
            }
        }
    }

    fn middle(&mut self) {
        let w = self.w;
        self.line(self.t("wMiddle"));
        self.todo(&["wMiddle1", "wMiddle2", "wMiddle3"]);
        self.hint(self.tf("wMiddleRaw", &[("n", self.rough(10.0))]));
        let parts = vec![
            self.button("X −".to_owned(), Act::RawJog { dx: -10.0, dy: 0.0 }),
            self.button("X +".to_owned(), Act::RawJog { dx: 10.0, dy: 0.0 }),
            self.button("Y −".to_owned(), Act::RawJog { dx: 0.0, dy: -10.0 }),
            self.button("Y +".to_owned(), Act::RawJog { dx: 0.0, dy: 10.0 }),
        ];
        self.options(parts);
        let distances: Vec<Choice> = w.units.distances().0.iter().map(|n| Choice::new(js_number(*n), self.rough(*n))).collect();
        let chosen = distances.iter().find(|c| c.key == js_number(w.distance)).cloned();
        let free = self.free();
        self.body.push(
            row![
                text(self.t("wDistance")).size(13),
                arrows(
                    Kind::List,
                    pick_list(distances, chosen, move |c: Choice| Msg::Edit(Edit::Distance(c.key.parse().unwrap_or(60.0))))
                        .text_size(13)
                        .padding([7, 10])
                        .style(look::pick(self.seen.look))
                ),
            ]
            .spacing(8)
            .align_y(Center)
            .into(),
        );
        let agree = checkbox(w.agreed)
            .label(self.tf("wAgree", &[("n", self.rough(w.units.room(w.distance)))]))
            .text_size(14)
            .on_toggle_maybe(free.then_some(|on| Msg::Edit(Edit::Agree(on))));
        self.body.push(agree.into());
        self.foot.push(self.primary(self.t("wStart"), w.agreed.then_some(Act::Start)));
    }
}

/// The sheet of the compass: its top edge named, and a dot or a goal on it.
struct Page {
    top: String,
    goal: Option<Corner>,
    /// From the middle, px: where the simulated carriage is.
    dot: Option<Vector>,
}

impl canvas::Program<Msg> for Page {
    type State = ();

    fn draw(&self, _state: &(), renderer: &Renderer, _theme: &Theme, bounds: Rectangle, _cursor: mouse::Cursor) -> Vec<Geometry> {
        let mut frame = Frame::new(renderer, bounds.size());
        let size = frame.size();
        frame.fill_rectangle(Point::ORIGIN, size, look::PAPER);
        frame.stroke(&Path::rectangle(Point::ORIGIN, size), Stroke::default().with_color(color!(0x5c6a75, 0.35)).with_width(1.0));
        frame.fill_text(canvas::Text {
            content: self.top.clone(),
            position: Point::new(size.width / 2.0, 10.0),
            color: color!(0x5c6a75),
            size: 12.0.into(),
            align_x: iced::widget::text::Alignment::Center,
            ..canvas::Text::default()
        });
        if let Some(goal) = self.goal {
            let r = 13.0;
            let x = if goal.is_right() { size.width - 6.0 - r } else { 6.0 + r };
            let y = if goal.is_bottom() { size.height - 6.0 - r } else { 6.0 + r };
            let ring = Path::circle(Point::new(x, y), r - 1.5);
            frame.fill(&ring, Color { a: 0.16, ..BLUE });
            frame.stroke(&ring, Stroke::default().with_color(BLUE).with_width(3.0));
        }
        if let Some(dot) = self.dot {
            let r = 8.0;
            let x = (size.width / 2.0 + dot.x).clamp(r, size.width - r);
            let y = (size.height / 2.0 + dot.y).clamp(r, size.height - r);
            let spot = Path::circle(Point::new(x, y), r - 1.0);
            frame.fill(&spot, Color { a: 0.18, ..RED });
            frame.stroke(&spot, Stroke::default().with_color(RED).with_width(2.0));
        }
        vec![frame.into_geometry()]
    }
}
