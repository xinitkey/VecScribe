//! The calibration dialog of the page (`dialog#dialog` and its handlers in `web/app.js`): the pen heights by hand,
//! the axes and the area, the speeds.

use iced::widget::{Space, button, column, container, pick_list, row, rule, scrollable, text, text_input};
use iced::{Center, Color, Element, Fill, Theme, color};
use serde_json::{Value, json};
use vecscribe_device::plotter::{Command, Plotter, PlotterError, PlotterStatus};
use vecscribe_machine::profile::{Corner, Direction, MachineProfile, PenMechanism};

use crate::app::Choice;
use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::units::{MM_PER_INCH, Units};
use crate::wizard::{
    CORNERS, Stage, corner_key, corner_name, direction_key, direction_name, js_number, js_number_of, plain, tenth,
};

/// A field one types into.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Field {
    Up,
    Down,
    ZFeed,
    DelayUp,
    DelayDown,
    TravelX,
    TravelY,
    DrawFeed,
    TravelFeed,
    Simplify,
}

/// What can be reset.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Part {
    Pen,
    Axes,
    Speed,
}

impl Part {
    pub fn name(self) -> &'static str {
        match self {
            Self::Pen => "pen",
            Self::Axes => "axes",
            Self::Speed => "speed",
        }
    }
}

#[derive(Debug, Clone)]
pub enum Msg {
    Close,
    Stop,
    Wizard(Stage),
    Mechanism(PenMechanism),
    ZeroZ,
    Probe(i32),
    TakeUp,
    TakeDown,
    Field(Field, String),
    SavePen,
    /// Asks first.
    Reset(Part),
    ResetNow(Part),
    XTest,
    YTest,
    XDir(Direction),
    YDir(Direction),
    Corner(Corner),
    SaveAxes,
    SaveSpeed,
    /// Asks first.
    RestoreG54,
    RestoreNow,
    /// Asks first.
    KeepMotors,
    KeepMotorsNow,
    FreeMotors,
}

/// What a plotter action of the dialog came to.
#[derive(Debug, Clone, PartialEq)]
pub enum Done {
    /// The pen went to this raw value.
    Probed(f64),
    Saved,
    Reset,
    Moved,
}

pub type Work = Box<dyn FnOnce(&Plotter) -> Result<Done, PlotterError> + Send>;

/// What the window does for the dialog.
pub enum Step {
    Nothing,
    /// A word of the dialog, a refusal.
    Refused(String),
    Run(Work),
    /// A question first; yes sends the message.
    Ask(String, Msg),
    Close,
    Stop,
    Wizard(Stage),
}

/// The values of the dialog, as typed.
#[derive(Debug, Clone, PartialEq)]
pub struct Calibration {
    pub mechanism: PenMechanism,
    pub up: String,
    pub down: String,
    pub z_feed: String,
    pub delay_up: String,
    pub delay_down: String,
    /// Where the pen was sent last; unknown at first.
    pub probe: Option<f64>,
    pub x_dir: Direction,
    pub y_dir: Direction,
    pub corner: Corner,
    pub travel_x: String,
    pub travel_y: String,
    pub draw_feed: String,
    pub travel_feed: String,
    pub simplify: String,
    /// Lengths and speeds are shown in these.
    pub units: Units,
    /// Each length as it was shown, with its millimetres: a field left as it was keeps them to the last digit.
    shown: Vec<(Field, String, f64)>,
}

fn number(t: &str) -> Value {
    plain(js_number_of(t))
}

impl Calibration {
    /// `renderProfile`.
    pub fn new(profile: &MachineProfile, units: Units) -> Self {
        let mut c = Self {
            mechanism: profile.pen.mechanism,
            up: String::new(),
            down: String::new(),
            z_feed: String::new(),
            delay_up: js_number(profile.pen.delay_up),
            delay_down: js_number(profile.pen.delay_down),
            probe: None,
            x_dir: profile.axes.x_dir,
            y_dir: profile.axes.y_dir,
            corner: profile.axes.corner,
            travel_x: String::new(),
            travel_y: String::new(),
            draw_feed: String::new(),
            travel_feed: String::new(),
            simplify: String::new(),
            units,
            shown: Vec::new(),
        };
        c.z_feed = c.show(Field::ZFeed, profile.pen.z_feed);
        c.travel_x = c.show(Field::TravelX, profile.travel_x);
        c.travel_y = c.show(Field::TravelY, profile.travel_y);
        c.draw_feed = c.show(Field::DrawFeed, profile.motion.draw_feed);
        c.travel_feed = c.show(Field::TravelFeed, profile.motion.travel_feed);
        c.simplify = c.show(Field::Simplify, profile.motion.simplify);
        c.pen_values(profile);
        c
    }

    /// Mm as the field shows them, remembered.
    fn show(&mut self, field: Field, mm: f64) -> String {
        let shown = self.units.number(mm);
        self.shown.retain(|(f, _, _)| *f != field);
        self.shown.push((field, shown.clone(), mm));
        shown
    }

    /// The millimetres of a length field: as the page reads them, or, in inches, the remembered ones when the
    /// field is as it was shown.
    fn length(&self, field: Field, typed: &str) -> Value {
        if self.units == Units::Mm {
            return number(typed);
        }
        match self.shown.iter().find(|(f, t, _)| *f == field && t == typed) {
            Some((_, _, mm)) => plain(*mm),
            None => plain(self.units.parse(typed)),
        }
    }

    /// `renderPen`: the heights of the mechanism chosen.
    fn pen_values(&mut self, profile: &MachineProfile) {
        let pen = &profile.pen;
        (self.up, self.down) = if self.by_z() {
            (self.show(Field::Up, pen.z_up), self.show(Field::Down, pen.z_down))
        } else {
            (pen.s_up.to_string(), pen.s_down.to_string())
        };
        self.probe = None;
    }

    fn by_z(&self) -> bool {
        self.mechanism == PenMechanism::Z
    }

    /// What the pen's output shows.
    pub fn probe_text(&self) -> String {
        match self.probe {
            None => "?".to_owned(),
            Some(v) if self.by_z() && self.units == Units::Mm => format!("Z {v:.1}"),
            Some(v) if self.by_z() => format!("Z {:.3}″", v / MM_PER_INCH),
            Some(v) => format!("S {}", js_number(v)),
        }
    }

    /// The step of a probe button, as its label.
    fn probe_label(&self, steps: i32) -> String {
        let step = f64::from(steps) * if self.by_z() { 0.1 } else { 1.0 };
        let size = if self.by_z() { self.units.bare(step.abs()) } else { js_number(step.abs()) };
        format!("{}{size}", if step > 0.0 { "+" } else { "−" })
    }

    /// Something pressed or typed in the dialog.
    pub fn update(&mut self, msg: Msg, lang: Lang, profile: &MachineProfile, status: &PlotterStatus) -> Step {
        match msg {
            Msg::Close => return Step::Close,
            Msg::Stop => return Step::Stop,
            Msg::Wizard(stage) => return Step::Wizard(stage),
            Msg::Mechanism(m) => {
                self.mechanism = m;
                self.pen_values(profile);
            }
            Msg::ZeroZ => {
                return Step::Run(Box::new(|p| {
                    p.command(Command::ZeroZ)?;
                    Ok(Done::Probed(0.0))
                }));
            }
            Msg::Probe(steps) => return Step::Run(self.probe(steps, profile, status)),
            Msg::TakeUp | Msg::TakeDown => {
                let Some(v) = self.probe else { return Step::Refused(lang.t("moveFirst")) };
                let up = matches!(msg, Msg::TakeUp);
                let shown =
                    if self.by_z() { self.show(if up { Field::Up } else { Field::Down }, tenth(v)) } else { js_number(v) };
                if up {
                    self.up = shown;
                } else {
                    self.down = shown;
                }
            }
            Msg::Field(field, t) => *self.field_mut(field) = t,
            Msg::SavePen => {
                let mut pen = serde_json::Map::new();
                pen.insert("mechanism".into(), json!(if self.by_z() { "z" } else { "spindle" }));
                if self.by_z() {
                    pen.insert("z_up".into(), self.length(Field::Up, &self.up));
                    pen.insert("z_down".into(), self.length(Field::Down, &self.down));
                } else {
                    pen.insert("s_up".into(), number(&self.up));
                    pen.insert("s_down".into(), number(&self.down));
                }
                pen.insert("z_feed".into(), self.length(Field::ZFeed, &self.z_feed));
                pen.insert("delay_up".into(), number(&self.delay_up));
                pen.insert("delay_down".into(), number(&self.delay_down));
                pen.insert("calibrated".into(), json!(true));
                return save(json!({ "pen": pen }));
            }
            Msg::Reset(part) => return Step::Ask(lang.t(&format!("resetConfirm.{}", part.name())), Msg::ResetNow(part)),
            Msg::ResetNow(part) => {
                return Step::Run(Box::new(move |p| {
                    p.reset_profile(part.name())?;
                    Ok(Done::Reset)
                }));
            }
            Msg::XTest | Msg::YTest => {
                let (dx, dy) = if matches!(msg, Msg::XTest) { (10.0, 0.0) } else { (0.0, 10.0) };
                return Step::Run(Box::new(move |p| {
                    p.command(Command::Jog { dx, dy, dz: 0.0 })?;
                    Ok(Done::Moved)
                }));
            }
            Msg::XDir(d) => self.x_dir = d,
            Msg::YDir(d) => self.y_dir = d,
            Msg::Corner(c) => self.corner = c,
            Msg::SaveAxes => {
                if self.x_dir.is_horizontal() == self.y_dir.is_horizontal() {
                    return Step::Refused(lang.t("sameEdge"));
                }
                return save(json!({
                    "axes": { "x_dir": direction_name(self.x_dir), "y_dir": direction_name(self.y_dir),
                              "corner": corner_name(self.corner), "calibrated": true },
                    "travel_x": self.length(Field::TravelX, &self.travel_x),
                    "travel_y": self.length(Field::TravelY, &self.travel_y),
                }));
            }
            Msg::SaveSpeed => {
                return save(json!({ "motion": {
                    "draw_feed": self.length(Field::DrawFeed, &self.draw_feed),
                    "travel_feed": self.length(Field::TravelFeed, &self.travel_feed),
                    "simplify": self.length(Field::Simplify, &self.simplify) } }));
            }
            Msg::RestoreG54 => return Step::Ask(lang.t("restoreConfirm"), Msg::RestoreNow),
            Msg::KeepMotors => return Step::Ask(lang.t("motorsConfirm"), Msg::KeepMotorsNow),
            Msg::RestoreNow | Msg::KeepMotorsNow | Msg::FreeMotors => {
                let command = match msg {
                    Msg::RestoreNow => Command::RestoreG54,
                    Msg::KeepMotorsNow => Command::KeepMotorsOn,
                    _ => Command::FreeMotors,
                };
                return Step::Run(Box::new(move |p| {
                    p.command(command)?;
                    Ok(Done::Moved)
                }));
            }
        }
        Step::Nothing
    }

    /// `probe(steps)`: from where the pen was sent last, or from where Z is, a few steps on, within the limits.
    fn probe(&self, steps: i32, profile: &MachineProfile, status: &PlotterStatus) -> Work {
        let z = self.by_z();
        let wpos = status.machine.wpos.as_ref().filter(|w| w.len() >= 3).map(|w| w[2]);
        let from = match (self.probe, wpos) {
            (Some(v), _) => v,
            (None, Some(w)) if z => tenth(w),
            _ => 0.0,
        };
        let limit = if z { profile.pen.z_limit } else { profile.pen.s_max as f64 };
        let next = if z { tenth(from + f64::from(steps) * 0.1) } else { from + f64::from(steps) };
        let lowest = if z { -limit } else { 0.0 };
        let value = next.max(lowest).min(limit);
        let mechanism = self.mechanism;
        Box::new(move |p| {
            p.command(Command::PenProbe { mechanism, value })?;
            Ok(Done::Probed(value))
        })
    }

    fn field_mut(&mut self, field: Field) -> &mut String {
        match field {
            Field::Up => &mut self.up,
            Field::Down => &mut self.down,
            Field::ZFeed => &mut self.z_feed,
            Field::DelayUp => &mut self.delay_up,
            Field::DelayDown => &mut self.delay_down,
            Field::TravelX => &mut self.travel_x,
            Field::TravelY => &mut self.travel_y,
            Field::DrawFeed => &mut self.draw_feed,
            Field::TravelFeed => &mut self.travel_feed,
            Field::Simplify => &mut self.simplify,
        }
    }

    /// A saved profile is shown again from what was saved; a probe is kept.
    pub fn done(&mut self, done: &Done, profile: &MachineProfile) {
        match done {
            Done::Probed(v) => self.probe = Some(*v),
            Done::Saved | Done::Reset => *self = Self::new(profile, self.units),
            Done::Moved => {}
        }
    }
}

fn save(patch: Value) -> Step {
    Step::Run(Box::new(move |p| {
        p.update_profile(&patch)?;
        Ok(Done::Saved)
    }))
}

const AMBER: Color = color!(0x875400);

/// What the dialog is drawn from besides itself.
pub struct Seen<'a> {
    pub lang: Lang,
    pub look: Look,
    pub status: &'a PlotterStatus,
    pub profile: &'a MachineProfile,
    /// A plotter action is under way.
    pub acting: bool,
}

impl Calibration {
    #[expect(clippy::too_many_lines, reason = "three sections of one dialog, as on the page")]
    pub fn view<'a>(&'a self, seen: &Seen<'a>) -> Element<'a, Msg> {
        let lang = seen.lang;
        let units = self.units;
        let t = |k: &str| units.t(lang, k);
        let soft = seen.look.soft();
        let free = !seen.acting;
        let quiet = |label: String, msg: Option<Msg>| {
            button(text(label).size(13).center()).padding([8, 12]).style(look::quiet(seen.look)).on_press_maybe(msg)
        };
        let primary =
            |label: String, msg: Msg| button(text(label).size(13).center()).padding([8, 14]).style(look::main).on_press(msg);
        let labelled = |label: String, inner: Element<'a, Msg>| -> Element<'a, Msg> {
            column![text(label).size(12).color(soft), inner].spacing(4).width(Fill).into()
        };
        let input = |value: &str, field: Field| -> Element<'a, Msg> {
            text_input("", value).on_input(move |v| Msg::Field(field, v)).size(13).padding(7).style(look::input(seen.look)).into()
        };
        let hint = |k: &str| text(lang.t(k)).size(12).color(soft);
        let heading = |n: u8, k: &str| text(format!("{n}. {}", lang.t(k))).size(16);

        // 1. the pen
        let mechanisms = vec![Choice::new("z".to_owned(), t("mechZ")), Choice::new("spindle".to_owned(), t("mechS"))];
        let chosen = mechanisms.iter().find(|c| (c.key == "z") == self.by_z()).cloned();
        let mechanism = pick_list(mechanisms, chosen, |c: Choice| {
            Msg::Mechanism(if c.key == "z" { PenMechanism::Z } else { PenMechanism::Spindle })
        })
        .text_size(13)
        .padding([7, 10])
        .style(look::pick(seen.look));
        let mut mech_row = row![labelled(t("mechanism"), mechanism.into())].spacing(10).align_y(iced::Bottom);
        if self.by_z() {
            mech_row = mech_row.push(quiet(t("zeroZ"), free.then_some(Msg::ZeroZ)));
        }
        let probe_button = |steps: i32| quiet(self.probe_label(steps), free.then_some(Msg::Probe(steps))).width(Fill);
        let probe = row![
            probe_button(-5),
            probe_button(-1),
            text(self.probe_text()).size(19).width(Fill).center(),
            probe_button(1),
            probe_button(5),
        ]
        .spacing(8)
        .align_y(Center);
        let mut pen = vec![heading(1, "calPen").into(), quiet(t("byStepsPen"), Some(Msg::Wizard(Stage::Pen))).into()];
        let on_z = self.by_z();
        // a height on Z has a unit, a servo's S has none
        let height_label = |k: &str| if on_z { format!("{}, {}", t(k), units.name(lang)) } else { t(k) };
        if seen.status.motors == "released" && on_z {
            pen.push(note(
                column![text(t("motorsHint")).size(13).color(AMBER), quiet(t("keepMotors"), free.then_some(Msg::KeepMotors))]
                    .spacing(8)
                    .into(),
                AMBER,
            ));
        }
        if seen.status.motors == "held" && on_z {
            pen.push(
                row![hint("motorsHeld").width(Fill), quiet(t("freeMotors"), free.then_some(Msg::FreeMotors))]
                    .spacing(8)
                    .align_y(Center)
                    .into(),
            );
        }
        pen.extend([
            hint("calPenHint").into(),
            mech_row.into(),
            probe.into(),
            row![
                labelled(height_label("up"), input(&self.up, Field::Up)),
                quiet(t("takeUp"), Some(Msg::TakeUp)),
                labelled(height_label("down"), input(&self.down, Field::Down)),
                quiet(t("takeDown"), Some(Msg::TakeDown)),
            ]
            .spacing(10)
            .align_y(iced::Bottom)
            .into(),
            row![
                labelled(t("zFeed"), input(&self.z_feed, Field::ZFeed)),
                labelled(t("delayUp"), input(&self.delay_up, Field::DelayUp)),
                labelled(t("delayDown"), input(&self.delay_down, Field::DelayDown)),
            ]
            .spacing(10)
            .into(),
            row![primary(t("savePen"), Msg::SavePen), quiet(t("resetPen"), Some(Msg::Reset(Part::Pen)))].spacing(8).into(),
        ]);

        // 2. the axes
        let directions: Vec<Choice> = [Direction::Right, Direction::Left, Direction::Up, Direction::Down]
            .iter()
            .map(|d| Choice::new(direction_name(*d).to_owned(), t(direction_key(*d))))
            .collect();
        let pick_dir = |d: Direction, to: fn(Direction) -> Msg| {
            let chosen = directions.iter().find(|c| c.key == direction_name(d)).cloned();
            pick_list(directions.clone(), chosen, move |c: Choice| to(direction_of(&c.key)))
                .text_size(13)
                .padding([7, 10])
                .style(look::pick(seen.look))
                .width(Fill)
        };
        let corners: Vec<Choice> = CORNERS.iter().map(|c| Choice::new(corner_name(*c).to_owned(), t(corner_key(*c)))).collect();
        let corner_chosen = corners.iter().find(|c| c.key == corner_name(self.corner)).cloned();
        let corner = pick_list(corners, corner_chosen, |c: Choice| Msg::Corner(corner_of(&c.key)))
            .text_size(13)
            .padding([7, 10])
            .style(look::pick(seen.look))
            .width(Fill);
        let axes: Vec<Element<'a, Msg>> = vec![
            heading(2, "calAxes").into(),
            row![
                quiet(t("byStepsAxes"), Some(Msg::Wizard(Stage::Axes))),
                quiet(t("measureField"), Some(Msg::Wizard(Stage::Field))),
            ]
            .spacing(8)
            .into(),
            hint("calAxesHint").into(),
            row![
                quiet(format!("X+ {}", units.bare(10.0)), free.then_some(Msg::XTest)),
                labelled(t("went"), pick_dir(self.x_dir, Msg::XDir).into()),
                quiet(format!("Y+ {}", units.bare(10.0)), free.then_some(Msg::YTest)),
                labelled(t("went"), pick_dir(self.y_dir, Msg::YDir).into()),
            ]
            .spacing(10)
            .align_y(iced::Bottom)
            .into(),
            row![
                labelled(t("corner"), corner.into()),
                labelled(t("travelX"), input(&self.travel_x, Field::TravelX)),
                labelled(t("travelY"), input(&self.travel_y, Field::TravelY)),
            ]
            .spacing(10)
            .into(),
            hint("travelHint").into(),
            row![primary(t("saveAxes"), Msg::SaveAxes), quiet(t("resetAxes"), Some(Msg::Reset(Part::Axes)))].spacing(8).into(),
        ];

        // 3. the speeds
        let mut last =
            row![primary(t("saveSpeed"), Msg::SaveSpeed), quiet(t("resetSpeed"), Some(Msg::Reset(Part::Speed)))].spacing(8);
        if seen.profile.original_g54.is_some() {
            last = last.push(Space::new().width(Fill)).push(quiet(t("restoreG54"), free.then_some(Msg::RestoreG54)));
        }
        let speed: Vec<Element<'a, Msg>> = vec![
            heading(3, "calSpeed").into(),
            row![
                labelled(t("drawFeed"), input(&self.draw_feed, Field::DrawFeed)),
                labelled(t("travelFeed"), input(&self.travel_feed, Field::TravelFeed)),
                labelled(t("simplify"), input(&self.simplify, Field::Simplify)),
            ]
            .spacing(10)
            .into(),
            last.into(),
        ];

        let head = row![
            text(t("calibrate")).size(19).width(Fill),
            stop_button(lang),
            button(text(t("close")).size(14)).padding([8, 16]).style(look::quiet(seen.look)).on_press(Msg::Close),
        ]
        .spacing(10)
        .align_y(Center);
        let sections = column![
            column(pen).spacing(10),
            rule::horizontal(1),
            column(axes).spacing(10),
            rule::horizontal(1),
            column(speed).spacing(10),
        ]
        .spacing(18)
        .padding([0, 12]);
        container(column![head, scrollable(sections).height(iced::Shrink)].spacing(16))
            .padding(22)
            .max_width(640)
            .max_height(780)
            .style(look::dialog(seen.look))
            .into()
    }
}

/// The big red button.
fn stop_button<'a>(lang: Lang) -> Element<'a, Msg> {
    button(text(lang.t("stop")).size(14))
        .padding([8, 16])
        .style(|theme: &Theme, status| {
            let mut style = look::main(theme, status);
            style.background = Some(color!(0xc0271f).into());
            style.text_color = color!(0xffffff);
            style.border = iced::Border::default().rounded(8.0);
            style
        })
        .on_press(Msg::Stop)
        .into()
}

fn note(inner: Element<'_, Msg>, colour: Color) -> Element<'_, Msg> {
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

fn direction_of(name: &str) -> Direction {
    match name {
        "left" => Direction::Left,
        "up" => Direction::Up,
        "down" => Direction::Down,
        _ => Direction::Right,
    }
}

fn corner_of(name: &str) -> Corner {
    CORNERS.into_iter().find(|c| corner_name(*c) == name).unwrap_or_default()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_probe_steps_from_where_the_pen_is_within_the_limits() {
        let profile = MachineProfile::default();
        let mut c = Calibration::new(&profile, Units::Mm);
        assert_eq!((c.up.as_str(), c.down.as_str(), c.probe_text().as_str()), ("0", "2", "?"));
        assert_eq!((c.probe_label(-5), c.probe_label(1)), ("−0.5".to_owned(), "+0.1".to_owned()));
        let status = PlotterStatus::default();
        assert!(matches!(c.update(Msg::TakeUp, Lang::En, &profile, &status), Step::Refused(_)));
        c.done(&Done::Probed(0.3), &profile);
        assert_eq!(c.probe_text(), "Z 0.3");
        let _ = c.update(Msg::TakeDown, Lang::En, &profile, &status);
        assert_eq!(c.down, "0.3");
        let _ = c.update(Msg::Mechanism(PenMechanism::Spindle), Lang::En, &profile, &status);
        assert_eq!((c.up.as_str(), c.down.as_str(), c.probe), ("0", "25", None));
        assert_eq!(c.probe_label(-5), "−5");
    }

    #[test]
    fn in_inches_a_field_left_alone_keeps_its_millimetres() {
        let mut data = MachineProfile::default().into_data();
        data.travel_x = 300.0;
        let profile = MachineProfile::new(data).expect("a profile");
        let mut c = Calibration::new(&profile, Units::Inches);
        assert_eq!(c.travel_x, "11.811");
        assert_eq!(c.length(Field::TravelX, &c.travel_x), json!(300));
        c.travel_x = "12".to_owned();
        assert_eq!(c.length(Field::TravelX, &c.travel_x), json!(304.8));
        assert_eq!((c.probe_label(-5), c.probe_label(1)), ("−0.02″".to_owned(), "+0.004″".to_owned()));
        c.done(&Done::Probed(0.3), &profile);
        let status = PlotterStatus::default();
        let _ = c.update(Msg::TakeDown, Lang::En, &profile, &status);
        assert_eq!((c.down.as_str(), c.length(Field::Down, &c.down)), ("0.012", json!(0.3)));
        assert_eq!(c.probe_text(), "Z 0.012″");
    }

    #[test]
    fn axes_along_one_edge_are_refused() {
        let profile = MachineProfile::default();
        let mut c = Calibration::new(&profile, Units::Mm);
        let status = PlotterStatus::default();
        let _ = c.update(Msg::YDir(Direction::Left), Lang::En, &profile, &status);
        assert!(matches!(c.update(Msg::SaveAxes, Lang::En, &profile, &status), Step::Refused(t) if t == Lang::En.t("sameEdge")));
        let _ = c.update(Msg::YDir(Direction::Up), Lang::En, &profile, &status);
        assert!(matches!(c.update(Msg::SaveAxes, Lang::En, &profile, &status), Step::Run(_)));
    }
}
