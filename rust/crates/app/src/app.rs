//! The window: the note on the left, its sheet in the middle, the plotter on the right, as on the page.

use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc;
use iced::keyboard::Key;
use iced::widget::{
    Space, button, canvas, center, checkbox, container, opaque, pick_list, scrollable, stack, text, text_editor, text_input,
    tooltip,
};
use iced::{Center, Element, Event, Fill, Subscription, Task, Theme, event, keyboard, window};
use serde_json::Value;
use vecscribe_device::job::JobStatus;
use vecscribe_device::plotter::{Command, Plotter, PlotterError, PlotterStatus};
use vecscribe_device::ports::PortInfo;
use vecscribe_fonts::{DEFAULT_FONT, FontInfo, FontLibrary, FontOrigin};
use vecscribe_layout::SheetSpec;
use vecscribe_machine::geometry::Orientation;
use vecscribe_machine::profile::{Direction, MachineProfile, ProfileStore};
use vecscribe_text::Format;

use crate::calibration::{self, Calibration};
use crate::chooser::{self, Wanted};
use crate::crash::{self, Crash};
use crate::figures;
use crate::frames;
use crate::history::{History, Moment};
use crate::i18n::{self, Lang};
use crate::kept::{self, Choices, Draft};
use crate::legal::{self, Paper, Question};
use crate::look::{self, Look};
use crate::marks::{self, Tool};
use crate::notebook::{self, Notebook};
use crate::opened;
use crate::pictures::PictureStore;
use crate::report;
use crate::rest::{self, Rest};
use crate::samples;
use crate::sheet::{self, Chose, Sheet};
use crate::stats::{self, Address, Usage};
use crate::system;
use crate::tabler;
use crate::tour::{self, Target, Tour};
use crate::tuning::{self, Tuning};
use crate::units::{self, Units};
use crate::update::{self, CheckError, Release};
use crate::watch;
use crate::wizard::{self, Act, Progress, Stage, Trouble, Wizard, js_number};
use crate::work::{self, Asked, Dropped, Laid, Mm, PdfMode, Refusal, Source};

mod desk;
mod view;

/// The text is laid out once the hand rests that long.
const LAYOUT_AFTER: Duration = Duration::from_millis(250);
/// A frame stretched by the keys goes into the text once they have rested so long, as on the page.
const KEYS_AFTER: Duration = Duration::from_millis(450);
/// The samples of the fonts are written again once the text of them has rested so long, as on the page.
const SAMPLES_AFTER: Duration = Duration::from_millis(300);
/// The text is kept once the hand rests that long.
const KEEP_AFTER: Duration = Duration::from_millis(800);
/// The entry of the port list that asks for an address.
const OTHER: &str = "\u{1}other";
/// A word of the window stays that long.
const TOAST_FOR: Duration = Duration::from_secs(5);
/// A word with a button to take something back stays longer.
const UNDO_FOR: Duration = Duration::from_secs(9);
/// A layout of more sheets is not timed as a whole: that would take long and say little.
const MOST_SHEETS_TIMED: usize = 300;
/// The text editor, focused again after a button of the formatting bar.
const EDITOR: &str = "editor";

/// Keys of the editor that the formatting bar takes over in Markdown.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MarkKey {
    /// A list goes on.
    Enter,
    /// The next place of a formula, or list items move in (out with Shift).
    Tab(bool),
    /// Alt+1, Alt+2.
    Heading(u8),
}
/// The fields of the sheet and of the hand, when they scroll.
const TUNING: &str = "tuning";

/// An entry of a list: what it is asked for by, and what it is called.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Choice {
    pub key: String,
    pub label: String,
}

impl Choice {
    pub fn new(key: String, label: String) -> Self {
        Self { key, label }
    }
}

impl fmt::Display for Choice {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.label)
    }
}

/// A file shown instead of the text, with what is asked of it.
#[derive(Debug, Clone)]
struct OpenFile {
    name: String,
    data: Arc<Vec<u8>>,
    /// Of a PDF or a book, as "1,3-5"; empty for all.
    pages: String,
    /// Whether the pictures of a document are drawn.
    pictures: bool,
    /// What is done with a PDF.
    mode: PdfMode,
    /// Where a photo or a drawing was moved to on its sheet, mm.
    place: Option<(f64, f64)>,
}

impl OpenFile {
    /// A file as it is opened: nothing is asked of it yet.
    fn new(name: String, data: Arc<Vec<u8>>) -> Self {
        Self { name, data, pages: String::new(), pictures: true, mode: PdfMode::Text, place: None }
    }
}

#[derive(Debug, Clone)]
pub enum Message {
    Edited(text_editor::Action),
    FilePages(String),
    FilePictures(bool),
    /// A setting of an opened photo or drawing.
    Opened(opened::Set),
    OpenSamples,
    Samples(samples::Msg),
    /// The text of the samples has not changed for a while since it was asked for so many times.
    SamplesDue(u64),
    SamplesDrawn(u64, Vec<work::Sample>),
    /// The keys that stretched a frame have rested since they did it so many times.
    KeyedDue(u64),
    /// The system's dialog for choosing files, as the page's file inputs.
    Choose(Wanted),
    Chosen(Wanted, Result<Vec<PathBuf>, String>),
    /// Pictures chosen for the text, kept under these names, or why not.
    PicturesKept(Vec<Result<String, String>>),
    /// A check of the releases made by itself, when one is due.
    UpdateDue,
    /// «Проверить сейчас».
    CheckUpdate,
    /// The answer of GitHub, and whether the check was asked for.
    Checked(Result<Release, CheckError>, bool),
    /// «Проверять автоматически».
    AutoCheck(bool),
    /// The page of the newest release opened in the browser.
    OpenRelease,
    PageOpened(Result<(), String>),
    /// The licences are asked for.
    Licences,
    /// The terms, the policy and the questions about them.
    Legal(legal::Msg),
    /// «Что отправляется».
    WhatIsSent,
    /// «Сообщить о проблеме».
    OpenReport,
    /// The system has named itself for the report.
    ReportReady(String),
    Report(report::Msg),
    /// The error of an earlier start is not worth a report.
    ForgetCrash,
    /// The notice of a new version put aside until the next start.
    HideNews,
    /// What is written on the opened photo takes the place of the text.
    ReadText,
    /// What was read on the photo of this name.
    TextRead(String, Result<String, work::Refusal>),
    /// What was read on the picture of the line.
    PictureRead(usize, Result<String, work::Refusal>),
    StartTour,
    Tour(tour::Msg),
    /// The tour offered at the first start is put aside.
    NoTour,
    FileMode(Choice),
    EditFile,
    FileText(Box<Result<(String, Format), Refusal>>),
    Undo,
    Redo,
    /// A button of the formatting bar, or its keys.
    Mark(Tool),
    /// A key the formatting bar takes over in Markdown.
    MarkKey(MarkKey),
    /// A button of the formula palette: its group and place.
    Template(usize, usize),
    /// The group of formulas shown; none closes the palette.
    Palette(Option<usize>),
    /// The editor of a table: a new one, or the n-th of the text.
    OpenTable(Option<usize>),
    Table(tabler::Msg),
    /// The settings of the picture on this line of the text.
    OpenFigure(usize),
    Figure(figures::Msg),
    /// A dropped picture, kept for the text by this name.
    PictureKept(Result<String, String>),
    Modifiers(keyboard::Modifiers),
    Format(Choice),
    Font(Choice),
    Paper(Choice),
    FromZero(bool),
    LayoutDue(u64),
    Laid(u64, Box<Result<Laid, Refusal>>),
    KeepDraft(u64),
    Page(usize),
    Hovered,
    HoverLeft,
    Dropped(PathBuf),
    /// A font dropped on the window is traced, or why not.
    FontAdded(Result<FontInfo, String>),
    /// The user's chosen font goes.
    RemoveFont,
    BackToText,
    OpenSettings,
    CloseSettings,
    SetLang(Lang),
    /// Light, dark, or as the system (none).
    SetLook(Option<Look>),
    /// What the system has now.
    SystemLook(iced::theme::Mode),
    SetUnits(Units),
    /// The minutes till the plotter's sleep are typed.
    SleepMinutes(String),
    /// A key or a button of the mouse in the window: somebody is here.
    Here,
    Resized(iced::Size),
    StartWriting,
    TryDemo,
    CloseAsked(window::Id),
    /// The program was started again, perhaps with a file: this window is the one.
    Asked(crate::single::Request),
    /// «Выключить программу»: asked about first while a plotter is connected.
    Quit,
    QuitNow,
    /// The sheet one step nearer (1) or farther (-1), or the whole of it (0).
    Zoom(i8),
    /// «Расписать ручку»: asked about, then drawn.
    Scribble,
    ScribbleNow,
    Tick,
    Pictured(window::Screenshot),
    /// The plotter's state is another one.
    PlotterTick,
    Ports(Vec<PortInfo>),
    Port(Choice),
    /// A port or a bridge typed in.
    Address(String),
    Connect,
    Disconnect,
    Plot(Command),
    Step(Choice),
    WriteSheet,
    /// The box of a sheet that was not finished.
    Rest(rest::Msg),
    /// While a sheet is written: the sheet being written, or the newer version of the text.
    LookOther,
    /// After a sheet the carriage goes back to the zero, or stays where it ended.
    GoHome(bool),
    /// A chime and a notice when a sheet is done.
    Notify(bool),
    /// The window was looked at: «Готово» leaves its title.
    Seen,
    /// The window went behind another.
    Unseen,
    /// Choose a part of the sheet, or go back to the whole.
    Part,
    /// The box of the part on the sheet.
    Chose(Chose),
    Outline,
    Pause,
    Resume,
    Cancel,
    Stop,
    /// A plotter action that ran away from the window has ended.
    Done(Result<(), PlotterError>),
    Stay,
    CloseAnyway,
    Closed,
    OpenCalibration,
    Calibrate(calibration::Msg),
    CalDone(Result<calibration::Done, PlotterError>),
    OpenWizard(Stage),
    Wizard(wizard::Msg),
    /// How a step of the wizard goes, for the wizard opened as that number.
    WizardProgress(u64, Box<Progress>),
    /// The answer to the question of the window.
    Answer(bool),
    ToastGone(u64),
    /// What the sheet on screen (or its part) takes, for the layout, page and part it was asked for.
    Facts(FactsKey, Option<work::Facts>),
    /// What all the sheets of a layout take, s.
    Totals(u64, Option<Arc<work::Timed>>),
    /// The program of the sheet on screen to a file.
    SaveGcode,
    Saved(Result<PathBuf, String>),
    Notes(notebook::Msg),
    /// A field of the sheet or of the hand.
    Tune(tuning::Msg),
}

/// Of what the facts are: the layout, its page, and the part of it.
type FactsKey = (u64, usize, Option<[f32; 4]>);

/// A sheet to write: strokes from its top left corner, its size in mm, and what the job is called.
struct Writing {
    sheets: Arc<work::Sheets>,
    page: usize,
    part: Option<[f32; 4]>,
    width: f64,
    height: f64,
    label: String,
}

impl Writing {
    /// Borrow the whole sheet. Only a selection needs its own list, made on the worker thread.
    fn strokes(&self) -> Cow<'_, [vecscribe_geometry::Stroke]> {
        let strokes = &self.sheets[self.page];
        match self.part {
            Some(b) => Cow::Owned(strokes.iter().filter(|s| sheet::selected(s, b)).cloned().collect()),
            None => Cow::Borrowed(strokes),
        }
    }
}

/// A question of the window: its words, the words of its two answers, and what a yes does.
struct Asking {
    question: String,
    yes: String,
    no: String,
    then: Box<Message>,
}

/// How the program was started.
#[derive(Debug, Default)]
pub struct Start {
    /// A file to open.
    pub open: Option<PathBuf>,
    /// Where to put a picture of the window, and end.
    pub picture: Option<PathBuf>,
    /// A port to connect to, zero, and write the first sheet on, once it is laid out.
    pub plot: Option<String>,
    /// A port to connect to, and what of the calibration to open then.
    pub calibrate: Option<(String, String)>,
    /// «Мои конспекты» open from the start.
    pub notes: bool,
    /// The language of the system, while none was chosen.
    pub lang: Option<Lang>,
    /// Where the statistics go, if the program was built to have any.
    pub stats: Option<Address>,
}

impl Start {
    /// By a person, not to try something out.
    pub fn ordinary(&self) -> bool {
        self.picture.is_none() && self.plot.is_none() && self.calibrate.is_none()
    }
}

pub struct App {
    layout: desk::Layout,
    home: PathBuf,
    lang: Lang,
    look: Look,
    system_look: Look,
    editor: text_editor::Content,
    history: History<text_editor::Cursor>,
    format: Format,
    /// «Мои конспекты» and the note that is open.
    notebook: Notebook,
    tuning: Tuning,
    /// The group of the formula palette shown, if it is open.
    palette: Option<usize>,
    /// The table being edited.
    table: Option<tabler::Dialog>,
    /// The picture of the text being set.
    figure: Option<figures::Dialog>,
    /// Shift is held: a click on a cell of a table chooses more.
    shift: bool,
    /// How an opened photo or drawing is drawn.
    opened: opened::Settings,
    /// Every font written out, to choose one by its look.
    samples: Option<samples::Dialog>,
    /// So many times a frame was stretched by the keys, and the last size they gave it.
    keyed: (u64, Option<(usize, frames::Size)>),
    /// The text of the opened photo is being read.
    reading: bool,
    /// What GitHub said of the releases.
    updates: update::Checker,
    /// The system's dialog for choosing files is open.
    choosing: bool,
    /// The first-run tour, while it goes on.
    tour: Option<Tour>,
    /// The tour is offered: the first time the program is opened.
    welcome: bool,
    /// The question of the first start that is to be answered before anything else.
    question: Option<Question>,
    /// The minutes till the plotter's sleep as they are being typed.
    sleep_typed: Option<String>,
    /// The terms, the policy or another text being read.
    paper: Option<Paper>,
    /// Where the statistics go, and whether the person has allowed them.
    stats: Option<Address>,
    stats_allowed: Option<bool>,
    /// What the sheet being written is made from.
    written_from: Option<stats::From>,
    /// An error of an earlier start, until it is told of or put aside.
    crash: Option<Crash>,
    /// «Сообщить о проблеме».
    report: Option<report::Dialog>,
    /// What the notebook asked of the window while the window did something else.
    effects: Vec<notebook::Effect>,
    choices: Choices,
    fonts: Vec<FontInfo>,
    /// A dropped font is being traced.
    adding_font: bool,
    /// A document, a photo or a drawing shown instead of the text.
    file: Option<OpenFile>,
    run: u64,
    /// The layout that is shown, to tell whether a newer one is being made.
    shown_run: u64,
    edits: u64,
    laid: Option<Laid>,
    refused: Option<Refusal>,
    page: usize,
    sheet: Sheet,
    hovering: bool,
    told: Option<String>,
    picture: Option<PathBuf>,
    taking_picture: bool,
    plotter: Arc<Plotter>,
    ports: Vec<PortInfo>,
    /// The port chosen in the list, or [`OTHER`].
    port: Option<String>,
    /// The port typed in.
    address: String,
    /// The person picked a port: a plotter plugged in later does not take its place.
    port_chosen: bool,
    plotter_status: PlotterStatus,
    /// An action is under way: buttons that move wait for it.
    acting: bool,
    plotter_said: Option<String>,
    step: f64,
    /// Closing was asked while a sheet is written: the window asks first.
    closing: Option<window::Id>,
    /// The program started again is answered by this window; not any more while it closes.
    answers: bool,
    auto_plot: Option<String>,
    /// The profile as it was last read.
    profile: MachineProfile,
    calibration: Option<Calibration>,
    wizard: Option<Wizard>,
    /// The screen of the wizard, and when it was first shown.
    wizard_seen: Option<((u64, wizard::Screen, bool, usize), Instant)>,
    /// A question of the window, and what a yes does.
    asking: Option<Asking>,
    /// The settings of the window are open.
    settings: bool,
    /// A word of the window: what, whether it is bad news, its number.
    toast: Option<(String, bool, u64)>,
    toasts: u64,
    /// The toast of that number has a button that puts this note back.
    toast_undo: Option<(u64, String)>,
    /// What of the calibration to open once connected.
    auto_open: Option<String>,
    /// A sheet that was not finished, opened to go on with: the sheet view shows it instead of the page.
    rest: Option<Rest>,
    /// The strokes of the running job in drawing order, and its number.
    ink: Option<(u64, Vec<work::Stroke>)>,
    /// The layout that was on screen when the job began, and its sheets.
    job_note: Option<(u64, Arc<work::Sheets>)>,
    /// While a sheet is written, the sheet view follows the pen; who changes the text sees the new version instead.
    look_job: bool,
    /// What the sheet view shows of a job: so many strokes in ink, the rest in pencil.
    following: Option<usize>,
    /// A layout made because the profile changed: the strokes stay the same, so it is no new version.
    settings_run: Option<u64>,
    /// A part of a sheet to write instead of the whole: its page and box, mm.
    part: Option<(usize, [f32; 4])>,
    /// A sheet was done while the window was not looked at: its title says so until it is.
    done_unseen: bool,
    /// The window is in front.
    focused: bool,
    /// What the facts under the sheet are of, and what they are once known.
    facts_key: Option<FactsKey>,
    facts: Option<work::Facts>,
    /// What all sheets of the layout take, once known: of which layout, and the seconds.
    totals: Option<(u64, Option<f64>)>,
    /// What every sheet took when they were timed last: most of them are the same after a change of the text.
    timed: Option<Arc<work::Timed>>,
    /// The layout on screen, for the timing of all sheets to see that it is of an earlier one.
    timed_run: Arc<AtomicU64>,
}

/// The language chosen, else that of the system.
pub fn spoken(home: &Path) -> Lang {
    if kept::has_lang(home) { kept::choices(home).lang } else { Lang::of_system(system::place().language.as_deref()) }
}

impl App {
    pub fn new(mut start: Start) -> (Self, Task<Message>) {
        let home = vecscribe_machine::profile::home_dir().unwrap_or_else(|| std::env::temp_dir().join("vecscribe"));
        start.lang = Some(spoken(&home));
        start.stats = stats::BUILT_IN;
        let (app, first) = Self::with_home(home, start);
        if let Ok(me) = std::env::current_exe() {
            app.plotter.leave_guard_to(me);
        }
        (app, first)
    }

    /// The window over the files of a folder of its own.
    pub fn with_home(home: PathBuf, start: Start) -> (Self, Task<Message>) {
        let answers = start.ordinary();
        // before anything asks for the calibration
        let spoiled = kept::spoiled_profile(&home);
        let Draft { text, format, note } = kept::draft(&home);
        let mut choices = kept::choices(&home);
        choices.lang = start.lang.unwrap_or(choices.lang);
        let (terms, stats_allowed) = kept::consent(&home, legal::STATS);
        let crash = crash::last(&home);
        let fonts = FontLibrary::new(home.join("fonts")).list();
        let look = choices.look.unwrap_or(Look::Light);
        let home_for_profile = home.clone();
        let home_for_notes = home.clone();
        let step = choices.units.jog_steps()[1];
        let mut app = Self {
            layout: desk::Layout::new(iced::Size::new(1280., 840.)),
            home,
            lang: choices.lang,
            look,
            system_look: Look::Light,
            editor: text_editor::Content::with_text(&text),
            history: History::default(),
            format,
            notebook: Notebook::new(&home_for_notes, &note),
            tuning: Tuning::default(),
            palette: None,
            table: None,
            figure: None,
            shift: false,
            opened: opened::Settings::default(),
            samples: None,
            keyed: (0, None),
            reading: false,
            updates: update::Checker::default(),
            choosing: false,
            tour: None,
            welcome: false,
            question: None,
            sleep_typed: None,
            paper: None,
            stats: start.stats,
            stats_allowed,
            written_from: None,
            crash,
            report: None,
            effects: Vec::new(),
            choices,
            fonts,
            adding_font: false,
            file: None,
            run: 0,
            shown_run: 0,
            edits: 0,
            laid: None,
            refused: None,
            page: 0,
            sheet: Sheet::new(look),
            hovering: false,
            told: None,
            picture: start.picture,
            taking_picture: false,
            plotter: Arc::new(Plotter::new(Arc::new(ProfileStore::new(home_for_profile.join("profile.json"))))),
            ports: Vec::new(),
            port: None,
            address: String::new(),
            port_chosen: false,
            plotter_status: PlotterStatus::default(),
            acting: false,
            plotter_said: None,
            step,
            closing: None,
            answers,
            auto_plot: start.plot,
            profile: MachineProfile::default(),
            calibration: None,
            wizard: None,
            wizard_seen: None,
            asking: None,
            settings: false,
            toast: None,
            toasts: 0,
            auto_open: None,
            rest: None,
            ink: None,
            job_note: None,
            look_job: true,
            following: None,
            settings_run: None,
            part: None,
            done_unseen: false,
            focused: true,
            facts_key: None,
            toast_undo: None,
            facts: None,
            totals: None,
            timed: None,
            timed_run: Arc::default(),
        };
        app.profile = app.plotter.profile();
        app.plotter.sleep_after(Duration::from_secs(u64::from(app.choices.sleep_minutes) * 60));
        app.plotter.watch_idle();
        let saved =
            vecscribe_machine::profile::ProfileStore::new(app.home.join("profile.json")).get().ok().map(|p| p.link.port.clone());
        app.port = saved.filter(|p| !p.is_empty());
        // what is run by itself has nobody to greet
        let by_itself = app.auto_plot.is_some() || start.calibrate.is_some();
        app.welcome = !by_itself && !kept::toured(&app.home);
        app.question = if by_itself { None } else { legal::next(terms, stats_allowed, app.stats) };
        let told = if by_itself || app.picture.is_some() { Task::none() } else { app.send_stats() };
        let first = match start.open {
            Some(path) => app.open(path, false),
            None => app.lay_out_now(),
        };
        // one picture a while later, when nothing moves: the editor loses its text in a picture taken just after the
        // window was built again
        let picture = if app.picture.is_some() {
            Task::perform(smol::Timer::after(Duration::from_millis(3000)), |_| Message::Tick)
        } else {
            Task::none()
        };
        let plotter = Arc::clone(&app.plotter);
        let ports = Task::perform(smol::unblock(move || plotter.ports()), Message::Ports);
        let calibrate = match start.calibrate {
            Some((port, what)) => {
                app.auto_open = Some(what);
                app.act(move |p| p.connect(&port, 115_200, true))
            }
            None => Task::none(),
        };
        let notes = if start.notes { app.update(Message::Notes(notebook::Msg::Open)) } else { Task::none() };
        // a while after the start, as the page asks: the window is up first; what is run by itself asks nobody
        let releases = if app.checks_updates() && app.auto_open.is_none() {
            Task::perform(smol::Timer::after(Duration::from_secs(4)), |_| Message::UpdateDue)
        } else {
            Task::none()
        };
        let system = iced::system::theme().map(Message::SystemLook);
        let spoiled = match spoiled {
            Some(what) => {
                let words = calibration_lost(app.lang, &what);
                app.plotter_said = Some(words.clone());
                app.tell_for(words, true, Duration::from_secs(30))
            }
            None => Task::none(),
        };
        (app, Task::batch([first, picture, ports, calibrate, notes, releases, told, system, spoiled]))
    }

    /// As the page's tab: progress while a job runs, «Готово» after a sheet until the window is looked at.
    pub fn title(&self) -> String {
        let job = &self.plotter_status.job;
        if job.running() {
            let (part, whole) = if job.strokes > 0 { (job.drawn, job.strokes) } else { (job.sent, job.total) };
            let share = if whole > 0 { (part as f64 / whole as f64).clamp(0.0, 1.0) } else { 0.0 };
            let waiting = matches!(job.state, "paused" | "held");
            let said = if waiting { self.lang.t("titlePaused") } else { format!("{}%", (share * 100.0).round()) };
            return format!("{said} · VecScribe");
        }
        if self.done_unseen { format!("{} · VecScribe", self.lang.t("titleDone")) } else { "VecScribe".to_owned() }
    }

    /// The window and its sheet in this look.
    fn put_on(&mut self, look: Look) {
        self.look = look;
        self.sheet.look = look;
        self.sheet.redraw();
    }

    pub fn theme(&self) -> Theme {
        self.look.theme()
    }

    fn text(&self) -> String {
        // the editor ends every text with a line break of its own
        let mut text = self.editor.text();
        if text.ends_with('\n') {
            text.pop();
        }
        text
    }

    /// Whether the formatting bar is there: for Markdown typed here.
    fn tools_on(&self) -> bool {
        self.format == Format::Markdown && self.file.is_none()
    }

    /// The text as the formatting bar sees it, and the selection in its bytes.
    fn marked(&self) -> (String, usize, usize) {
        let (mut text, mut starts) = (String::new(), Vec::new());
        // the lines joined by \n whatever their endings, so that a position is the same in the text and the editor
        for (i, line) in self.editor.lines().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            starts.push(text.len());
            text.push_str(&line.text);
        }
        let at = |p: text_editor::Position| {
            let first = starts.get(p.line).copied().unwrap_or(text.len());
            let last = starts.get(p.line + 1).map_or(text.len(), |next| next - 1);
            let mut pos = (first + p.column).min(last);
            while !text.is_char_boundary(pos) {
                pos -= 1;
            }
            pos
        };
        let cursor = self.editor.cursor();
        let (a, b) = (at(cursor.position), cursor.selection.map_or_else(|| at(cursor.position), at));
        (text, a.min(b), a.max(b))
    }

    /// Puts what a button did into the editor the way typing does, so that it is undone at once and the editor keeps
    /// its place; then selects what it selected.
    fn apply_edit(&mut self, old: &str, edit: marks::Edit) -> Task<Message> {
        let changed = self.edit_text(old, edit);
        Task::batch([changed, iced::widget::operation::focus(EDITOR)])
    }

    /// [`Self::apply_edit`] without taking the keys to the editor: for what is done on the sheet.
    fn edit_text(&mut self, old: &str, edit: marks::Edit) -> Task<Message> {
        fn position(text: &str, pos: usize) -> text_editor::Position {
            let before = &text[..pos];
            let line = before.matches('\n').count();
            let column = before.rfind('\n').map_or(pos, |i| pos - i - 1);
            text_editor::Position { line, column }
        }
        fn cursor(text: &str, start: usize, end: usize) -> text_editor::Cursor {
            text_editor::Cursor { position: position(text, end), selection: (start != end).then(|| position(text, start)) }
        }
        let changed = edit.text != old;
        if changed {
            let moment = self.moment();
            self.history.apart(moment);
            let (a, b) = (old.as_bytes(), edit.text.as_bytes());
            let most = a.len().min(b.len());
            let mut p = 0;
            while p < most && a[p] == b[p] {
                p += 1;
            }
            while !old.is_char_boundary(p) || !edit.text.is_char_boundary(p) {
                p -= 1;
            }
            let mut q = 0;
            while q < most - p && a[a.len() - 1 - q] == b[b.len() - 1 - q] {
                q += 1;
            }
            while !old.is_char_boundary(a.len() - q) || !edit.text.is_char_boundary(b.len() - q) {
                q -= 1;
            }
            let put = &edit.text[p..b.len() - q];
            self.place(cursor(old, p, a.len() - q));
            if put.is_empty() {
                self.editor.perform(text_editor::Action::Edit(text_editor::Edit::Delete));
            } else {
                self.editor.perform(text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(put.to_owned()))));
            }
        }
        self.place(cursor(&edit.text, edit.start, edit.end));
        if changed { self.changed() } else { Task::none() }
    }

    /// What the tour sees of the window.
    fn seen(&self) -> tour::Seen {
        let s = &self.plotter_status;
        tour::Seen {
            connected: s.connected,
            ready: s.readiness.map(|(_, ok)| ok),
            running: s.job.running(),
            label: s.job.label.clone(),
            state: s.job.state.to_owned(),
            laid: self.laid.as_ref().is_some_and(|l| l.text.as_deref().is_some_and(|t| !t.trim().is_empty())),
        }
    }

    fn end_tour(&mut self) {
        self.tour = None;
        self.welcome = false;
        if let Err(why) = kept::remember_tour(&self.home) {
            self.told = Some(why);
        }
    }

    /// The extra button of a lesson.
    fn tour_extra(&mut self, extra: tour::Extra) -> Task<Message> {
        match extra {
            tour::Extra::Demo if self.plotter_status.connected => Task::none(),
            tour::Extra::Demo => {
                self.port = Some("demo".to_owned());
                self.port_chosen = true;
                self.handle(Message::Connect)
            }
            tour::Extra::Wizard(stage) => self.handle(Message::OpenWizard(stage)),
            tour::Extra::WrongWay => self.handle(Message::OpenWizard(Stage::Axes)),
            tour::Extra::Sample => {
                let sample = self.lang.t("tSampleText");
                let put = self.put_text((sample, Format::Markdown));
                Task::batch([put, self.lay_out_now()])
            }
        }
    }

    /// The frames of the sheet on screen, as far as they can be changed now.
    fn refresh_frames(&mut self) {
        let frames = match &self.laid {
            Some(laid)
                if self.part_box().is_none() && !self.sheet.choosing && self.rest.is_none() && self.following.is_none() =>
            {
                laid.frames.iter().filter(|f| f.sheet == self.page).cloned().collect()
            }
            _ => Vec::new(),
        };
        self.sheet.lang = self.lang;
        // a photo or a drawing that is the whole note has no column of text to stand in
        let column = self.laid.as_ref().filter(|_| self.file.is_none()).and_then(|laid| laid.columns.get(self.page).copied());
        self.sheet.set_frames(frames, column);
    }

    /// The text as the editor has it and where its cursor is, if the sheet on screen was laid out from it: what is done
    /// on the sheet goes into it then, and not once somebody has typed meanwhile.
    fn text_on_sheet(&self) -> Option<(String, usize)> {
        let laid = self.laid.as_ref()?.text.as_deref()?;
        let (text, start, _) = self.marked();
        // the layout is given the text without the line break the editor may end it with
        (self.file.is_none() && laid == self.text()).then_some((text, start))
    }

    /// A change of the text by what was done on the sheet: `work` gives the new text and where the cursor goes.
    fn edit_frame(&mut self, work: impl FnOnce(&str, usize) -> Option<(String, usize)>) -> Task<Message> {
        let on_sheet = self.text_on_sheet();
        let done = on_sheet.as_ref().and_then(|(old, start)| work(old, *start));
        let old = on_sheet.map(|(old, _)| old).unwrap_or_default();
        match done {
            Some((new, at)) if new != old => {
                let mut at = at.min(new.len());
                while !new.is_char_boundary(at) {
                    at -= 1;
                }
                let kept = self.edit_text(&old, marks::Edit { text: new, start: at, end: at });
                // what was done on the sheet is seen on it at once
                Task::batch([kept, self.lay_out_now()])
            }
            _ => {
                self.show_page(self.page); // the frame goes back to where it was
                Task::none()
            }
        }
    }

    /// A frame was given a size or a place: a photo that is the whole note is made larger or smaller, the rest in the text.
    fn stretch(&mut self, n: usize, size: frames::Size) -> Task<Message> {
        let Some(f) = self.sheet.frame(n).cloned() else { return Task::none() };
        if f.lines.is_none() {
            // the whole note: there is no text to say it in
            let Some(file) = &mut self.file else { return Task::none() };
            file.place = size.place.or(file.place);
            if size.width != f.width {
                self.opened.grow(size.width / f.width);
            }
            return self.lay_out_now();
        }
        self.edit_frame(|text, at| frames::stretch_text(text, &f, &size).map(|t| (t, at)))
    }

    /// A double click or Enter on a frame: a picture and a table in their dialogs, the others chosen in the text.
    fn open_frame(&mut self, n: usize) -> Task<Message> {
        let Some(f) = self.sheet.frame(n).cloned() else { return Task::none() };
        let (Some(lines), Some((written, _))) = (f.lines.clone(), self.text_on_sheet()) else { return Task::none() };
        match f.kind {
            vecscribe_layout::ElementKind::Picture
                if figures::picture_line(written.split('\n').nth(lines.start).unwrap_or_default()).is_some() =>
            {
                return self.handle(Message::OpenFigure(lines.start));
            }
            vecscribe_layout::ElementKind::Table => {
                if let Some(n) = tabler::tables_of(&written).iter().position(|t| t.start == lines.start) {
                    return self.handle(Message::OpenTable(Some(n)));
                }
            }
            _ => {}
        }
        let Some(chosen) = frames::select_text(&written, &f) else { return Task::none() };
        self.apply_edit(&written, marks::Edit { text: written.clone(), start: chosen.start, end: chosen.end })
    }

    /// Puts the cursor and the selection: `move_to` of iced keeps an old selection when it is given none.
    fn place(&mut self, cursor: text_editor::Cursor) {
        if cursor.selection.is_none() {
            self.editor.perform(text_editor::Action::Move(text_editor::Motion::Left));
        }
        self.editor.move_to(cursor);
    }

    /// A button of the formatting bar: the formula button inside a formula opens or closes the palette.
    fn use_tool(&mut self, tool: Tool) -> Task<Message> {
        if !self.tools_on() {
            return Task::none();
        }
        let (text, start, end) = self.marked();
        if tool == Tool::Formula && marks::inside_formula(&text, start).is_some() {
            self.palette = if self.palette.is_some() { None } else { Some(0) };
            return iced::widget::operation::focus(EDITOR);
        }
        if tool == Tool::Formula && self.palette.is_none() {
            self.palette = Some(0);
        }
        let edit = tool.run(&text, start, end);
        self.apply_edit(&text, edit)
    }

    /// Enter goes on in a list, Tab goes to the next place of a formula or moves list items, Alt+1 and Alt+2 make
    /// headings.
    fn mark_key(&mut self, key: MarkKey) -> Task<Message> {
        let (text, start, end) = self.marked();
        let edit = match key {
            MarkKey::Enter => (start == end).then(|| marks::continue_list(&text, start)).flatten(),
            MarkKey::Tab(back) => (!back).then(|| marks::next_place(&text, start, end)).flatten().or_else(|| {
                (marks::is_item_line(&text, start) || start != end).then(|| marks::indent_list(&text, start, end, back)).flatten()
            }),
            MarkKey::Heading(n) => {
                Some(marks::toggle_lines(&text, start, end, if n == 1 { marks::Lines::H1 } else { marks::Lines::H2 }))
            }
        };
        match edit {
            Some(edit) => self.apply_edit(&text, edit),
            None if key == MarkKey::Enter => self.handle(Message::Edited(text_editor::Action::Edit(text_editor::Edit::Enter))),
            None => Task::none(),
        }
    }

    /// A table put where it was (none takes it away) or, new, after the line of the cursor.
    fn put_table(&mut self, lines: Option<(usize, usize)>, written: Option<Vec<String>>) -> Task<Message> {
        let (old, start, _) = self.marked();
        let (new, at) = match (lines, written) {
            (Some((a, b)), None) => (figures::remove_lines(&old, a, b), a.saturating_sub(1)),
            (Some((a, b)), Some(written)) => {
                let mut all: Vec<&str> = old.split('\n').collect();
                let (a, b) = (a.min(all.len()), b.min(all.len()));
                all.splice(a..b, written.iter().map(String::as_str));
                (all.join("\n"), a)
            }
            (None, Some(written)) => {
                let new = tabler::put_lines(&old, start, &written);
                let at = put_at(&old, start, &new, &written[0]);
                (new, at)
            }
            (None, None) => return iced::widget::operation::focus(EDITOR),
        };
        let pos = line_offset(&new, at);
        self.apply_edit(&old, marks::Edit { text: new, start: pos, end: pos })
    }

    /// Cells of a spreadsheet pasted into the text: a table of their own.
    fn paste_table(&mut self, table: &str) -> Task<Message> {
        let (old, start, end) = self.marked();
        let (before, after) = (&old[..start], &old[end..]);
        let lead = match before {
            "" => "",
            _ if before.ends_with("\n\n") => "",
            _ if before.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        let tail = if after.is_empty() || after.starts_with('\n') { "\n" } else { "\n\n" };
        let put = format!("{lead}{table}{tail}");
        let caret = start + put.len();
        let edit = marks::Edit { text: format!("{before}{put}{after}"), start: caret, end: caret };
        let done = self.apply_edit(&old, edit);
        Task::batch([done, self.tell(self.lang.t("tablePasted"), false)])
    }

    /// The line of a picture put again, or taken away.
    fn change_line(&mut self, at: usize, line: Option<&str>) -> Task<Message> {
        let (old, _, _) = self.marked();
        let new = figures::changed_line(&old, at, line);
        let pos = line_offset(&new, at);
        self.apply_edit(&old, marks::Edit { text: new, start: pos, end: pos })
    }

    /// A kept picture put after the line of the cursor, and its settings opened.
    fn put_picture(&mut self, name: &str) -> Task<Message> {
        let (old, start, _) = self.marked();
        let mut figure = figures::Figure::new(name);
        if !figure.is_drawing() {
            figure.set("detail", "finest"); // a photo begins as clear as it gets; without the word it is drawn as before
        }
        let line = figure.write();
        let new = tabler::put_lines(&old, start, std::slice::from_ref(&line));
        let at = put_at(&old, start, &new, &line);
        let pos = line_offset(&new, at);
        let done = self.apply_edit(&old, marks::Edit { text: new, start: pos, end: pos });
        if let Some(figure) = figures::picture_line(&line) {
            self.figure = Some(figures::Dialog::new(at, figure, None));
        }
        done
    }

    fn moment(&self) -> Moment<text_editor::Cursor> {
        Moment { text: self.text(), cursor: self.editor.cursor() }
    }

    fn take_back(&mut self, moment: Moment<text_editor::Cursor>) -> Task<Message> {
        self.editor = text_editor::Content::with_text(&moment.text);
        self.editor.move_to(moment.cursor);
        self.changed()
    }

    /// A text of a file in place of the one in the editor: the one there is kept among the notes first.
    fn put_text(&mut self, read: (String, Format)) -> Task<Message> {
        match self.notebook.keep_text(self.lang, &self.text(), self.format, true) {
            Ok(said) => self.effects.extend(said),
            Err(why) => return self.tell(self.lang.tf("noteFailed", &[("reason", why)]), true),
        }
        self.replace_text(read)
    }

    /// A text in place of the one in the editor, which can be taken back.
    fn replace_text(&mut self, (text, format): (String, Format)) -> Task<Message> {
        let moment = self.moment();
        self.history.changes(Instant::now(), || moment);
        self.editor = text_editor::Content::with_text(&text);
        self.format = format;
        self.keep_draft();
        self.changed()
    }

    /// The text has changed: it is laid out and kept once the hand rests.
    fn changed(&mut self) -> Task<Message> {
        self.file = None;
        self.run += 1;
        self.edits += 1;
        let (run, edits) = (self.run, self.edits);
        Task::batch([
            Task::perform(smol::Timer::after(LAYOUT_AFTER), move |_| Message::LayoutDue(run)),
            Task::perform(smol::Timer::after(KEEP_AFTER), move |_| Message::KeepDraft(edits)),
        ])
    }

    /// A setting has changed: laid out at once, and remembered.
    fn chosen(&mut self) -> Task<Message> {
        if let Err(why) = kept::keep_choices(&self.home, &self.choices) {
            self.told = Some(why);
        }
        self.lay_out_now()
    }

    /// A field of the sheet or of the hand has changed: kept now, laid out once the hand rests.
    fn tuned(&mut self) -> Task<Message> {
        if let Err(why) = kept::keep_choices(&self.home, &self.choices) {
            self.told = Some(why);
        }
        self.lay_out_soon()
    }

    /// The samples of every font, written away from the window.
    fn write_samples(&self) -> Task<Message> {
        let Some(dialog) = &self.samples else { return Task::none() };
        let (home, asked) = (self.home.clone(), dialog.asked);
        let ids: Vec<String> = self.fonts.iter().map(|f| f.id.clone()).collect();
        let text = if dialog.text.trim().is_empty() { self.lang.t("fontSample") } else { dialog.text.clone() };
        Task::perform(smol::unblock(move || work::font_samples(&home, &ids, &text)), move |written| {
            Message::SamplesDrawn(asked, written)
        })
    }

    /// Laid out once nothing has changed for a while.
    fn lay_out_soon(&mut self) -> Task<Message> {
        self.run += 1;
        let run = self.run;
        Task::perform(smol::Timer::after(LAYOUT_AFTER), move |_| Message::LayoutDue(run))
    }

    fn lay_out_now(&mut self) -> Task<Message> {
        self.run += 1;
        let run = self.run;
        let source = match &self.file {
            Some(f) => {
                let (name, data, pages) = (f.name.clone(), Arc::clone(&f.data), f.pages.clone());
                let (photo, drawing) = (self.opened.photo(), self.opened.drawing());
                Source::File { name, data, pages, pictures: f.pictures, mode: f.mode, photo, drawing, place: f.place }
            }
            None => Source::Text { text: self.text(), format: self.format },
        };
        let c = &self.choices;
        let asked = Asked {
            home: self.home.clone(),
            source,
            sheet: c.sheet.clone(),
            overrides: self.tuning.overrides(&c.overrides),
            style: c.style.clone(),
            font: c.font.clone(),
            from_zero: c.from_zero,
        };
        Task::perform(smol::unblock(move || work::lay(&asked)), move |laid| Message::Laid(run, Box::new(laid)))
    }

    /// The plotter's state now: the sheet that was left, the pen on the sheet, and a word when a job has ended.
    fn take_status(&mut self) -> Task<Message> {
        let was = self.plotter_status.job.running();
        let before = self.seen();
        self.plotter_status = self.plotter.status();
        let now = self.seen();
        if let Some(tour) = &mut self.tour {
            tour.status(&now, &before);
        }
        self.settle_rest();
        let ended = if was && !self.plotter_status.job.running() { self.job_ended() } else { Task::none() };
        self.follow_job();
        ended
    }

    /// As the page tells the end of a job; after a whole sheet of several, the next one is shown and asked for.
    fn job_ended(&mut self) -> Task<Message> {
        let job = self.plotter_status.job.clone();
        let lang = self.lang;
        let worth = matches!(job.state, "done" | "failed" | "stopped") && !matches!(job.label.as_str(), "outline" | "scribble");
        if worth && job.state == "done" && !self.focused {
            self.done_unseen = true;
        }
        if worth && self.choices.notify {
            crate::notice::chime();
            if !self.focused {
                let words = match job.state {
                    "done" => lang.tf("jobDone", &job_values(&job)),
                    "failed" => lang.tf("jobFailed", &job_values(&job)),
                    _ => lang.t("jobStopped"),
                };
                crate::notice::notice(&words);
            }
        }
        let mut said = Task::none();
        if let Some(why) = &job.warning {
            said = self.tell(lang.tf("penMayBeDown", &[("why", why.clone())]), true);
        }
        if job.state == "failed" {
            return self.tell(lang.tf("jobFailed", &job_values(&job)), true);
        }
        if job.state != "done" {
            return said;
        }
        if matches!(job.label.as_str(), "outline" | "scribble") {
            return if job.warning.is_some() { said } else { self.tell(lang.t(&format!("{}Done", job.label)), false) };
        }
        if job.warning.is_none() {
            said = self.tell(lang.tf("jobDone", &job_values(&job)), false);
        }
        self.count_sheet(&job.label);
        let n = self.laid.as_ref().map_or(0, |l| l.sheets.len());
        if job.label == self.sheet_label() && self.part_box().is_none() && self.page + 1 < n {
            let (done, next) = (self.page + 1, self.page + 2);
            let question = format!(
                "{}\n\n{}",
                lang.tf("nextTitle", &[("i", done.to_string())]),
                lang.tf("nextSheetReady", &[("i", next.to_string()), ("n", n.to_string())])
            );
            let (yes, no) = (lang.t("nextWrite"), lang.t("nextLater"));
            self.asking = Some(Asking { question, yes, no, then: Box::new(Message::WriteSheet) });
            self.show_page(self.page + 1);
        }
        said
    }

    /// What is on the sheets now, as the statistics name it.
    fn made_from(&self) -> stats::From {
        match &self.file {
            None => stats::From::Text,
            Some(f) if work::is_photo(&f.name) => stats::From::Photo,
            Some(f) if work::is_drawn(&f.name, f.mode) => stats::From::Drawing,
            Some(_) => stats::From::Document,
        }
    }

    /// A whole sheet was written on a real plotter: counted for the statistics, if they are allowed.
    fn count_sheet(&mut self, label: &str) {
        let whole = label.starts_with("sheet ") && !label.ends_with(" part");
        let counted = self.stats.is_some() && self.stats_allowed == Some(true) && !self.plotter_status.simulated;
        if whole
            && let Some(from) = self.written_from.take()
            && counted
        {
            Usage::new(&self.home).count(from);
        }
    }

    /// Sends the statistics of the days before, if there is where to and the person has allowed them.
    fn send_stats(&self) -> Task<Message> {
        let Some(to) = self.stats.filter(|_| self.question.is_none() && self.stats_allowed == Some(true)) else {
            return Task::none();
        };
        let home = self.home.clone();
        let send = move || {
            let allowed = || kept::consent(&home, legal::STATS).1 == Some(true);
            Usage::new(&home).send(to.url, stats::today(), allowed)
        };
        Task::perform(smol::unblock(send), drop).discard()
    }

    /// The terms, the policy and the questions about them.
    fn legal(&mut self, msg: legal::Msg) -> Task<Message> {
        match msg {
            legal::Msg::SetLang(lang) => return self.handle(Message::SetLang(lang)),
            legal::Msg::Open(paper) => self.paper = Some(paper),
            legal::Msg::Close => self.paper = None,
            legal::Msg::Leave => return iced::exit(),
            legal::Msg::Accept => {
                self.keep_consent(None);
                self.question = legal::next(legal::TERMS, self.stats_allowed, self.stats);
                return self.send_stats();
            }
            legal::Msg::Stats(allowed) => {
                self.keep_consent(Some((allowed, legal::STATS)));
                self.stats_allowed = Some(allowed);
                if !allowed {
                    Usage::new(&self.home).forget();
                }
                if self.question.take().is_some() {
                    return self.send_stats();
                }
            }
        }
        Task::none()
    }

    fn keep_consent(&mut self, stats: Option<(bool, u64)>) {
        if let Err(why) = kept::keep_consent(&self.home, legal::TERMS, stats) {
            self.told = Some(why);
        }
    }

    /// The report of a problem: the person takes it where they like.
    fn report(&mut self, msg: report::Msg) -> Task<Message> {
        let Some(dialog) = &mut self.report else { return Task::none() };
        match dialog.update(msg) {
            report::Step::Nothing => Task::none(),
            report::Step::Close => {
                self.report = None;
                Task::none()
            }
            report::Step::Copy(words) => {
                self.forget_crash();
                let said = self.tell(self.lang.own("Отчёт скопирован", "The report is copied").to_owned(), false);
                Task::batch([iced::clipboard::write(words), said])
            }
            // the dialog stays: the report is not lost when nothing opens
            report::Step::Open(words, way) => {
                self.forget_crash();
                let copied = self.lang.own("Отчёт скопирован: вставьте его", "The report is copied: paste it there");
                let said = self.tell_for(copied.to_owned(), false, UNDO_FOR);
                let opened = Task::perform(smol::unblock(move || update::open_way(way)), Message::PageOpened);
                Task::batch([iced::clipboard::write(words).chain(opened), said])
            }
        }
    }

    fn forget_crash(&mut self) {
        if self.crash.take().is_some() {
            crash::forget(&self.home);
        }
    }

    /// What «Написать» writes: the sheet on screen, or the part of it chosen.
    fn writing(&self) -> Option<Writing> {
        let laid = self.laid.as_ref()?;
        laid.sheets.get(self.page)?;
        Some(Writing {
            sheets: Arc::clone(&laid.sheets),
            page: self.page,
            part: self.part_box(),
            width: f64::from(laid.width),
            height: f64::from(laid.height),
            label: self.sheet_label(),
        })
    }

    /// The box of a part, if one was chosen on the sheet on screen.
    fn part_box(&self) -> Option<[f32; 4]> {
        self.part.filter(|(page, _)| *page == self.page).map(|(_, b)| b)
    }

    fn drop_part(&mut self) {
        self.part = None;
        self.sheet.choosing = false;
    }

    /// As the page names the job: "sheet 3", or "sheet 3 part".
    fn sheet_label(&self) -> String {
        let part = if self.part_box().is_some() { " part" } else { "" };
        format!("sheet {}{part}", self.page + 1)
    }

    /// Reach, speeds and pen are part of every program.
    fn lay_out_for_settings(&mut self) -> Task<Message> {
        let task = self.lay_out_now();
        self.settings_run = Some(self.run);
        task
    }

    /// The job is followed on the sheet: it is running, it writes the sheet on screen, and the view is not of a newer
    /// version of the text. So many of its strokes are on the paper.
    fn follows(&self) -> Option<usize> {
        let job = &self.plotter_status.job;
        let ours = self.ink.as_ref().is_some_and(|(id, _)| *id == job.id);
        (job.running() && self.look_job && ours && job.label == self.sheet_label()).then_some(job.drawn)
    }

    /// Where the pen is on the sheet in view, from the plotter's own position. Not known before the zero is set; and
    /// while a sheet is written the view may be of another one, or of a newer version of the text: the pen is not there.
    fn pen_on_sheet(&self) -> Option<Mm> {
        let s = &self.plotter_status;
        let zero = s.readiness.iter().any(|(what, ok)| *what == "origin" && *ok);
        let shown = self.laid.is_some() || self.rest.is_some();
        let written = s.job.label.strip_prefix("sheet ").and_then(|l| l.split(' ').next()).and_then(|n| n.parse().ok());
        let elsewhere = s.job.running() && (!self.look_job || written.is_some_and(|n: usize| n != self.page + 1));
        if !s.connected || !zero || !shown || elsewhere {
            return None;
        }
        let &[x, y, ..] = s.machine.wpos.as_deref()? else { return None };
        let (width, height) = self.sheet.size();
        let sheet = Orientation::new(&self.profile, f64::from(width), f64::from(height)).ok()?;
        let at = sheet.to_sheet((x, y).into());
        (at.x.is_finite() && at.y.is_finite()).then_some(Mm { x: at.x as f32, y: at.y as f32 })
    }

    /// A new job brings its strokes; the sheet view keeps up with the pen.
    fn follow_job(&mut self) {
        let job = &self.plotter_status.job;
        if job.running() && self.ink.as_ref().is_none_or(|(id, _)| *id != job.id) {
            let (id, strokes) = self.plotter.job_ink();
            let strokes = strokes.iter().map(work::to_mm).collect();
            self.ink = Some((id, strokes));
            self.job_note = self.laid.as_ref().map(|l| (self.shown_run, Arc::clone(&l.sheets)));
            self.look_job = true;
        }
        let now = self.follows();
        if now == self.following || self.rest.is_some() {
            return;
        }
        match (self.following, now) {
            (Some(_), Some(drawn)) => {
                self.following = now;
                self.sheet.pencil_from(Some(drawn), false);
            }
            _ => self.show_page(self.page),
        }
    }

    /// While a sheet is written the text may already be another: which of them the sheet view shows.
    /// That a part of the sheet is grey because the plotter does not get there, as the page says it.
    fn beyond(&self, laid: &Laid) -> Option<String> {
        let [left, top, right, bottom] = laid.reach;
        let (w, h) = (right - left, bottom - top);
        (self.profile.axes.calibrated && (laid.width - w > 5.0 || laid.height - h > 5.0)).then(|| {
            let mm = |v: f32| v.round().to_string();
            self.lang.tf("beyond", &[("w", mm(w)), ("h", mm(h)), ("sw", mm(laid.width)), ("sh", mm(laid.height))])
        })
    }

    fn look_note(&self) -> Option<(String, String)> {
        let job = &self.plotter_status.job;
        let (note, _) = self.job_note.as_ref()?;
        let changed = job.running() && *note != self.shown_run && job.label == self.sheet_label();
        let lang = self.lang;
        changed.then(|| {
            if self.look_job {
                (lang.t("lookJob"), lang.t("lookJobButton"))
            } else {
                (lang.t("lookNew"), lang.t("lookNewButton"))
            }
        })
    }

    fn keep_draft(&mut self) {
        let draft = Draft { text: self.text(), format: self.format, note: Value::from(self.notebook.open_id()) };
        if let Err(why) = kept::keep_draft(&self.home, &draft) {
            self.told = Some(self.lang.tf("draftFailed", &[("reason", why)]));
        }
        let said = self.notebook.keep(self.lang, &draft.text, draft.format);
        self.effects.extend(said);
    }

    fn show_page(&mut self, page: usize) {
        let Some(laid) = &self.laid else { return };
        self.page = page.min(laid.sheets.len().saturating_sub(1));
        if self.rest.is_some() {
            return; // the sheet that was left stays in view until it is closed
        }
        self.following = self.follows();
        if let (Some(drawn), Some((_, ink))) = (self.following, &self.ink) {
            // while writing: the plan in pencil, what is already on paper in ink
            self.sheet.show((laid.width, laid.height), laid.reach, laid.grid, ink.clone());
            self.sheet.pencil_from(Some(drawn), false);
            return;
        }
        let strokes = laid.sheets.get(self.page).map(|sheet| sheet.iter().map(work::to_mm).collect()).unwrap_or_default();
        self.sheet.show((laid.width, laid.height), laid.reach, laid.grid, strokes);
        let part = self.part_box();
        self.sheet.set_part(part);
        self.refresh_frames();
    }

    pub fn update(&mut self, message: Message) -> Task<Message> {
        let task = self.handle(message);
        let effects: Vec<_> = std::mem::take(&mut self.effects).into_iter().map(|e| self.apply(e)).collect();
        let facts = self.facts_due();
        self.sheet.set_pen(self.pen_on_sheet(), Instant::now());
        Task::batch([task, Task::batch(effects), facts])
    }

    /// Does what the notebook asked.
    fn apply(&mut self, effect: notebook::Effect) -> Task<Message> {
        match effect {
            notebook::Effect::Text(text, format) => {
                let task = self.replace_text((text, format));
                self.editor
                    .move_to(text_editor::Cursor { position: text_editor::Position { line: 0, column: 0 }, selection: None });
                task
            }
            notebook::Effect::Tell(words, bad) => self.tell(words, bad),
            notebook::Effect::Deleted(words, id) => {
                let task = self.tell_for(words, false, UNDO_FOR);
                self.toast_undo = Some((self.toasts, id));
                task
            }
        }
    }

    /// Asks for the facts of the sheet on screen when it is another one than they are of.
    fn facts_due(&mut self) -> Task<Message> {
        let (Some(laid), None) = (&self.laid, &self.rest) else { return Task::none() };
        let key = (self.shown_run, self.page, self.part_box());
        if self.facts_key == Some(key) {
            return Task::none();
        }
        self.facts_key = Some(key);
        self.facts = None;
        let (w, h) = (f64::from(laid.width), f64::from(laid.height));
        let mut tasks = Vec::new();
        if let Some(job) = self.writing() {
            let home = self.home.clone();
            tasks.push(Task::perform(smol::unblock(move || work::facts(&home, &job.strokes(), w, h)), move |f| {
                Message::Facts(key, f)
            }));
        }
        let run = self.shown_run;
        self.timed_run.store(run, Ordering::Relaxed);
        let sheets = laid.sheets.len();
        if !(2..=MOST_SHEETS_TIMED).contains(&sheets) {
            self.timed = None;
            self.totals = None;
        } else if self.totals.is_none_or(|(of, _)| of != run) {
            self.totals = Some((run, None));
            let (home, exact, latest) = (self.home.clone(), Arc::clone(&laid.sheets), Arc::clone(&self.timed_run));
            let before = self.timed.clone();
            let wanted = move || latest.load(Ordering::Relaxed) == run;
            let time = move || work::total(&home, &exact, (w, h), before.as_deref(), wanted).map(Arc::new);
            tasks.push(Task::perform(smol::unblock(time), move |t| Message::Totals(run, t)));
        }
        Task::batch(tasks)
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Resized(size) => self.layout = desk::Layout::new(size),
            Message::StartWriting => {
                use iced::widget::operation::{RelativeOffset, focus, snap_to};
                return Task::batch([snap_to(TUNING, RelativeOffset::START), focus(EDITOR)]);
            }
            Message::TryDemo => {
                if !self.acting && !self.plotter_status.connected {
                    return self.tour_extra(tour::Extra::Demo);
                }
            }
            Message::Edited(action) => {
                if let text_editor::Action::Edit(text_editor::Edit::Paste(pasted)) = &action
                    && let Some((table, _)) = self.tools_on().then(|| tabler::pasted_text(pasted)).flatten()
                {
                    return self.paste_table(&table);
                }
                let edits = action.is_edit();
                if edits {
                    let moment = self.moment();
                    self.history.changes(Instant::now(), || moment);
                }
                self.editor.perform(action);
                if edits {
                    return self.changed();
                }
            }
            Message::Mark(tool) => return self.use_tool(tool),
            Message::MarkKey(key) => return self.mark_key(key),
            Message::Template(group, at) => {
                let groups = marks::formula_groups();
                let Some(t) = groups.get(group).and_then(|g| g.1.get(at)) else { return Task::none() };
                let (text, start, end) = self.marked();
                let edit = marks::insert_template(&text, start, end, &t.tex, t.display);
                return self.apply_edit(&text, edit);
            }
            Message::OpenTable(which) => {
                let (written, _, _) = self.marked();
                let dialog = match which {
                    None => tabler::Dialog::new(tabler::Model::new(3, 3), None),
                    Some(n) => {
                        let Some(found) = tabler::tables_of(&written).into_iter().nth(n) else { return Task::none() };
                        tabler::Dialog::new(found.model, Some((found.start, found.end)))
                    }
                };
                let start = dialog.start().map(Message::Table);
                self.table = Some(dialog);
                return start;
            }
            Message::Table(msg) => {
                let Some(dialog) = self.table.as_mut() else { return Task::none() };
                let lines = dialog.lines;
                match dialog.update(msg, self.shift) {
                    tabler::Outcome::Stay(task) => return task.map(Message::Table),
                    tabler::Outcome::Refused(key) => return self.tell(self.lang.t(key), true),
                    tabler::Outcome::Save(written) => {
                        self.table = None;
                        return self.put_table(lines, Some(written));
                    }
                    tabler::Outcome::Remove if lines.is_some() => {
                        self.table = None;
                        return self.put_table(lines, None);
                    }
                    tabler::Outcome::Remove | tabler::Outcome::Cancel => {
                        self.table = None;
                        return iced::widget::operation::focus(EDITOR);
                    }
                }
            }
            Message::OpenFigure(at) => {
                let (written, _, _) = self.marked();
                if let Some(figure) = written.split('\n').nth(at).and_then(figures::picture_line) {
                    let stands = |f: &&frames::Frame| f.lines.as_ref().is_some_and(|lines| lines.start == at);
                    let frame = self.text_on_sheet().and(self.laid.as_ref()).and_then(|laid| laid.frames.iter().find(stands));
                    let spot = frame.map(|f| figures::Spot { sheet: f.sheet + 1, x: f.x, y: f.y });
                    self.figure = Some(figures::Dialog::new(at, figure, spot));
                }
            }
            Message::Figure(msg) => {
                let Some(dialog) = self.figure.as_mut() else { return Task::none() };
                let at = dialog.at;
                match dialog.update(msg) {
                    figures::Outcome::Stay => {}
                    figures::Outcome::Save(line) => {
                        self.figure = None;
                        return self.change_line(at, Some(&line));
                    }
                    figures::Outcome::Remove => {
                        self.figure = None;
                        return self.change_line(at, None);
                    }
                    figures::Outcome::Read(name, rotate) => {
                        let home = self.home.clone();
                        let read = smol::unblock(move || work::picture_text(&home, &name, rotate));
                        return Task::perform(read, move |read| Message::PictureRead(at, read));
                    }
                    figures::Outcome::Alone(name) => {
                        self.figure = None;
                        let Some(data) = work::picture(&self.home, &name) else {
                            return self.tell(format!("{name}: {}", self.lang.own("нет файла", "no such file")), true);
                        };
                        let gone = self.change_line(at, None);
                        self.file = Some(OpenFile::new(name, Arc::new(data)));
                        self.page = 0;
                        return Task::batch([gone, self.lay_out_now()]);
                    }
                    figures::Outcome::Cancel => self.figure = None,
                }
            }
            Message::PictureKept(kept) => match kept {
                Ok(name) => return self.put_picture(&name),
                Err(why) => return self.tell(why, true),
            },
            Message::Modifiers(m) => self.shift = m.shift(),
            Message::Palette(group) => {
                self.palette = group;
                return iced::widget::operation::focus(EDITOR);
            }
            Message::Undo => {
                if let Some(before) = self.history.undo(self.moment()) {
                    return self.take_back(before);
                }
            }
            Message::Redo => {
                if let Some(after) = self.history.redo(self.moment()) {
                    return self.take_back(after);
                }
            }
            Message::Format(choice) => {
                self.format = if choice.key == "plain" { Format::Plain } else { Format::Markdown };
                self.keep_draft();
                return self.lay_out_now();
            }
            Message::FontAdded(added) => {
                self.adding_font = false;
                self.fonts = FontLibrary::new(self.home.join("fonts")).list();
                return match added {
                    Ok(info) => {
                        let said = self.lang.tf("fontReady", &[("name", info.name.clone()), ("n", info.glyphs.to_string())]);
                        self.choices.font = Some(info.id);
                        Task::batch([self.tell(said, false), self.chosen()])
                    }
                    Err(why) => self.tell(why, true),
                };
            }
            Message::RemoveFont => {
                let Some(id) = self.choices.font.clone() else { return Task::none() };
                if let Err(e) = FontLibrary::new(self.home.join("fonts")).remove(&id) {
                    return self.tell(e.to_string(), true);
                }
                self.fonts = FontLibrary::new(self.home.join("fonts")).list();
                self.choices.font = None;
                return self.chosen();
            }
            Message::Font(choice) => {
                self.choices.font = Some(choice.key);
                return self.chosen();
            }
            Message::Paper(choice) => {
                self.choices.sheet = choice.key;
                self.tuning.new_sheet(&mut self.choices);
                return self.chosen();
            }
            Message::Tune(msg) => {
                if self.tuning.update(msg, &mut self.choices) {
                    return self.tuned();
                }
            }
            Message::FromZero(on) => {
                self.choices.from_zero = on;
                return self.chosen();
            }
            Message::LayoutDue(run) if run == self.run => return self.lay_out_now(),
            Message::LayoutDue(_) => {}
            Message::Laid(run, laid) if run == self.run => match *laid {
                Ok(laid) => {
                    self.shown_run = run;
                    if self.plotter_status.job.running()
                        && let Some((note, sheets)) = &mut self.job_note
                    {
                        if self.settings_run != Some(run) {
                            self.look_job = false; // who changes the text wants to see it
                        } else if work::look_alike(sheets, &laid.sheets) {
                            *note = run; // the same strokes with another pen or speed: no other version
                        }
                    }
                    self.laid = Some(laid);
                    self.refused = None;
                    self.drop_part();
                    self.show_page(self.page);
                    if let (Some(port), Some(laid)) = (self.auto_plot.take(), &self.laid) {
                        let strokes = laid.sheets.first().cloned().unwrap_or_default();
                        let (w, h) = (f64::from(laid.width), f64::from(laid.height));
                        return self.act(move |p| {
                            p.connect(&port, 115_200, true)?;
                            p.command(Command::Zero)?;
                            p.draw_sheet(&strokes, w, h, "sheet 1")
                        });
                    }
                }
                Err(refusal) => {
                    // a file that can never be shown is not left open over an empty sheet
                    if let Some(f) = self.file.take_if(|_| work::hopeless(&refusal)) {
                        self.told = Some(format!("{}: {}", f.name, explain(self.lang, &refusal)));
                        return self.lay_out_now();
                    }
                    self.shown_run = run;
                    self.refused = Some(refusal);
                }
            },
            Message::Laid(..) => {} // something newer is on its way
            Message::Facts(key, facts) if self.facts_key == Some(key) => self.facts = facts,
            Message::Facts(..) => {}
            Message::Totals(run, timed) if self.totals.is_some_and(|(of, _)| of == run) => {
                self.totals = Some((run, timed.as_ref().and_then(|t| t.total())));
                self.timed = timed;
            }
            Message::Totals(..) => {}
            Message::SaveGcode => {
                let Some(job) = self.writing() else { return Task::none() };
                let home = self.home.clone();
                let save = move || work::save_gcode(&home, &work::downloads(), &job.strokes(), (job.width, job.height), job.page);
                return Task::perform(smol::unblock(save), Message::Saved);
            }
            Message::Notes(msg) => {
                let said = self.notebook.update(msg, self.lang, &self.text(), self.format);
                // a text that comes in is kept with the draft once it is there; anything else now, for the note's name
                if said.iter().any(|e| matches!(e, notebook::Effect::Text(..))) {
                    self.file = None;
                } else {
                    self.keep_draft();
                }
                self.effects.extend(said);
            }
            Message::Saved(Ok(path)) => {
                let words = self.lang.own("G-code сохранён: ", "G-code saved: ").to_owned() + &path.display().to_string();
                return self.tell(words, false);
            }
            Message::Saved(Err(why)) => {
                let words = self.lang.own("G-code не сохранён: ", "G-code not saved: ").to_owned() + &why;
                return self.tell(words, true);
            }
            Message::KeepDraft(edits) if edits == self.edits => self.keep_draft(),
            Message::KeepDraft(_) => {}
            Message::Page(page) => self.show_page(page),
            Message::Hovered => self.hovering = true,
            Message::HoverLeft => self.hovering = false,
            Message::Asked(crate::single::Request { open, notes }) => {
                let show = window::latest().and_then(|id| Task::batch([window::minimize(id, false), window::gain_focus(id)]));
                let file = open.map_or_else(Task::none, |path| self.open(path, false));
                let book = if notes { self.update(Message::Notes(notebook::Msg::Open)) } else { Task::none() };
                return Task::batch([show, file, book]);
            }
            Message::Dropped(path) => {
                self.hovering = false;
                return self.open(path, true);
            }
            Message::BackToText => {
                self.file = None;
                return self.lay_out_now();
            }
            Message::FilePages(pages) => {
                if let Some(file) = &mut self.file {
                    file.pages = pages;
                    return self.lay_out_now();
                }
            }
            Message::FileMode(choice) => {
                if let Some(file) = &mut self.file {
                    file.mode = PdfMode::ALL.into_iter().find(|m| m.key() == choice.key).unwrap_or_default();
                    return self.lay_out_now();
                }
            }
            Message::FilePictures(on) => {
                if let Some(file) = &mut self.file {
                    file.pictures = on;
                    return self.lay_out_now();
                }
            }
            Message::OpenSamples => {
                self.samples = Some(samples::Dialog::new(self.lang.t("fontSample")));
                return self.write_samples();
            }
            Message::Samples(msg) => match self.samples.as_mut().map(|s| s.update(msg)) {
                Some(samples::Outcome::Changed) => {
                    let asked = self.samples.as_ref().map_or(0, |s| s.asked);
                    return Task::perform(smol::Timer::after(SAMPLES_AFTER), move |_| Message::SamplesDue(asked));
                }
                Some(samples::Outcome::Take(id)) => {
                    self.samples = None;
                    self.choices.font = Some(id);
                    return self.chosen();
                }
                Some(samples::Outcome::Close) => self.samples = None,
                None => {}
            },
            Message::SamplesDue(asked) => {
                if self.samples.as_ref().is_some_and(|s| s.asked == asked) {
                    return self.write_samples();
                }
            }
            Message::SamplesDrawn(asked, written) => {
                if let Some(dialog) = self.samples.as_mut().filter(|s| s.asked == asked) {
                    dialog.show(written, &self.fonts, self.lang);
                }
            }
            Message::Opened(set) => {
                let then = self.opened.set(set);
                if self.file.is_some() {
                    return if then == opened::Then::Now { self.lay_out_now() } else { self.lay_out_soon() };
                }
            }
            Message::EditFile => {
                if let Some(f) = &self.file {
                    let (home, name, data, pages, pictures) =
                        (self.home.clone(), f.name.clone(), Arc::clone(&f.data), f.pages.clone(), f.pictures);
                    let read = move || work::file_text(&home, &name, &data, &pages, pictures);
                    return Task::perform(smol::unblock(read), |read| Message::FileText(Box::new(read)));
                }
            }
            Message::FileText(read) => match *read {
                Ok(read) => return self.put_text(read),
                Err(why) => self.told = Some(explain(self.lang, &why)),
            },
            Message::OpenSettings => self.settings = true,
            Message::CloseSettings => {
                self.settings = false;
                self.sleep_typed = None; // what was not a number of minutes is not kept
            }
            Message::SleepMinutes(typed) => {
                if let Some(n) = kept::sleep_minutes(&typed) {
                    self.choices.sleep_minutes = n;
                    self.plotter.sleep_after(Duration::from_secs(u64::from(n) * 60));
                    self.keep_settings();
                }
                self.sleep_typed = Some(typed);
            }
            Message::Here => self.plotter.touch(),
            Message::SetLang(lang) => {
                self.lang = lang;
                self.sheet.lang = lang;
                self.choices.lang = lang;
                self.keep_settings();
            }
            Message::SetLook(look) => {
                self.choices.look = look;
                self.put_on(look.unwrap_or(self.system_look));
                self.keep_settings();
            }
            Message::SystemLook(mode) => {
                self.system_look = if mode == iced::theme::Mode::Dark { Look::Dark } else { Look::Light };
                if self.choices.look.is_none() {
                    self.put_on(self.system_look);
                }
            }
            Message::SetUnits(chosen) => {
                let was = self.choices.units;
                self.choices.units = chosen;
                self.tuning.forget_typed();
                self.step = units::same_step(self.step, was.jog_steps(), chosen.jog_steps());
                if self.calibration.is_some() {
                    self.calibration = Some(Calibration::new(&self.profile, chosen));
                }
                self.keep_settings();
            }
            Message::CloseAsked(id) => {
                self.keep_draft();
                if self.plotter.drawing() {
                    self.closing = Some(id); // the sheet is being written: ask first
                    return Task::none();
                }
                return self.close_plotter(id);
            }
            Message::Stay => self.closing = None,
            Message::CloseAnyway => {
                if let Some(id) = self.closing.take() {
                    return self.close_plotter(id);
                }
            }
            Message::Closed => return iced::exit(),
            Message::PlotterTick => {
                // the first of them comes right after the start, with a window in front or without
                #[cfg(target_os = "macos")]
                crate::menu::give_up_quit_key();
                let mut tasks = vec![self.take_status()];
                if let Some(w) = &mut self.wizard {
                    if w.status(&self.plotter_status) {
                        tasks.push(self.close_wizard());
                    }
                    self.settle();
                }
                return Task::batch(tasks);
            }
            Message::Ports(ports) => {
                // a plotter plugged in just now is chosen, unless the person chose already; earphones that have just come
                // near are not, nor the simulator, which is always there
                let likely = |p: &&PortInfo| !p.bluetooth && p.port != "demo";
                let new = |p: &&PortInfo| !self.ports.iter().any(|q| q.port == p.port);
                let added = ports.iter().filter(likely).find(new).map(|p| p.port.clone());
                if self.port.is_none() {
                    self.port = ports.iter().find(likely).map(|p| p.port.clone());
                } else if let Some(added) = added.filter(|_| !self.ports.is_empty() && !self.port_chosen) {
                    self.port = Some(added);
                }
                self.ports = ports;
            }
            Message::Port(choice) => {
                self.port = Some(choice.key);
                self.port_chosen = true;
            }
            Message::Address(address) => self.address = address,
            Message::Step(choice) => self.step = choice.key.parse().unwrap_or(1.0),
            Message::Connect => {
                let Some(port) = self.port_to_open() else { return Task::none() };
                return self.act(move |p| p.connect(&port, 115_200, true));
            }
            Message::Disconnect => return self.act(Plotter::disconnect),
            Message::Plot(command) => return self.act(move |p| p.command(command)),
            Message::WriteSheet => {
                let Some(job) = self.writing() else { return Task::none() };
                self.written_from = Some(self.made_from());
                return self.act(move |p| p.draw_sheet(&job.strokes(), job.width, job.height, &job.label));
            }
            Message::Rest(said) => return self.rest_said(said),
            Message::Zoom(step) => self.sheet.zoom_by(step),
            Message::Chose(Chose::Zoomed) => {}
            Message::Quit if self.plotter_status.connected => {
                let (question, yes, no) =
                    (self.lang.t("quitConfirm"), self.lang.t("quit"), self.lang.own("Отмена", "Cancel").to_owned());
                self.asking = Some(Asking { question, yes, no, then: Box::new(Message::QuitNow) });
            }
            Message::Quit | Message::QuitNow => {
                return window::latest().and_then(|id| Task::done(Message::CloseAsked(id)));
            }
            Message::Scribble => {
                let (question, yes, no) =
                    (self.lang.t("scribbleConfirm"), self.lang.t("scribble"), self.lang.own("Отмена", "Cancel").to_owned());
                self.asking = Some(Asking { question, yes, no, then: Box::new(Message::ScribbleNow) });
            }
            Message::ScribbleNow => {
                let Some(laid) = &self.laid else { return Task::none() };
                let (reach, w, h) = (laid.reach.map(f64::from), f64::from(laid.width), f64::from(laid.height));
                return self.act(move |p| p.scribble(reach, w, h));
            }
            Message::Outline => {
                let Some(laid) = &self.laid else { return Task::none() };
                let (w, h) = (f64::from(laid.width), f64::from(laid.height));
                return self.act(move |p| p.outline(w, h));
            }
            Message::Pause => self.plotter.pause(),
            Message::Cancel => self.plotter.cancel(),
            Message::Resume => {
                self.look_job = true; // who goes on wants to follow the pen
                self.show_page(self.page);
                return self.act(Plotter::resume);
            }
            Message::Part => {
                let was = self.sheet.choosing || self.part_box().is_some();
                self.drop_part();
                self.sheet.choosing = !was;
                self.show_page(self.page);
            }
            Message::Chose(Chose::Moved(b)) => {
                self.part = Some((self.page, b));
                self.sheet.set_part(Some(b));
            }
            Message::Chose(Chose::Stretched(n, size)) => return self.stretch(n, size),
            Message::Chose(Chose::Keyed(n, size)) => {
                self.keyed = (self.keyed.0 + 1, Some((n, size)));
                let due = self.keyed.0;
                return Task::perform(smol::Timer::after(KEYS_AFTER), move |_| Message::KeyedDue(due));
            }
            Message::KeyedDue(due) => {
                if due == self.keyed.0
                    && let Some((n, size)) = self.keyed.1.take()
                {
                    return self.stretch(n, size);
                }
            }
            Message::Chose(Chose::Sided(n, side)) => {
                let Some(f) = self.sheet.frame(n).cloned() else { return Task::none() };
                return self.edit_frame(|text, at| frames::align_text(text, &f, side).map(|t| (t, at)));
            }
            Message::Chose(Chose::Remove(n)) => {
                let Some(f) = self.sheet.frame(n).cloned() else { return Task::none() };
                return self.edit_frame(|text, _| frames::remove_text(text, &f));
            }
            Message::Chose(Chose::Open(n)) => return self.open_frame(n),
            Message::Chose(Chose::Unpicked) => self.keyed.1 = None,
            Message::Choose(wanted) => {
                if std::mem::replace(&mut self.choosing, true) {
                    return Task::none();
                }
                let title = self.lang.t(match wanted {
                    Wanted::File => "openFile",
                    Wanted::Pictures => "pictureAdd",
                    Wanted::Font => "chooseTtf",
                });
                return Task::perform(smol::unblock(move || chooser::choose(wanted, &title)), move |chosen| {
                    Message::Chosen(wanted, chosen)
                });
            }
            Message::Chosen(wanted, chosen) => {
                self.choosing = false;
                let paths = match chosen {
                    Ok(paths) => paths,
                    Err(why) => return self.tell(why, true),
                };
                if wanted != Wanted::Pictures {
                    // as the page's input: what is chosen to open is opened, even a picture beside a text
                    return paths.into_iter().next().map_or_else(Task::none, |path| self.open(path, false));
                }
                if paths.is_empty() {
                    return Task::none();
                }
                let home = self.home.clone();
                let kept = move || {
                    let store = PictureStore::new(&home);
                    let keep = |path: PathBuf| {
                        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                        let data = std::fs::read(&path).map_err(|e| format!("{name}: {e}"))?;
                        store.add(&name, &data).map_err(|e| format!("{name}: {e}"))
                    };
                    paths.into_iter().map(keep).collect()
                };
                return Task::perform(smol::unblock(kept), Message::PicturesKept);
            }
            Message::PicturesKept(kept) => {
                let (names, failed): (Vec<_>, Vec<_>) = kept.into_iter().partition(Result::is_ok);
                let names: Vec<String> = names.into_iter().flatten().collect();
                let mut done = Vec::new();
                // each goes in after the line of the cursor, which is then on it: the next one follows it
                for name in &names {
                    done.push(self.put_picture(name));
                }
                if names.len() > 1 {
                    // one picture opens its settings, as the page does; several are only told
                    self.figure = None;
                    done.push(self.tell(self.lang.t("pictureAdded"), false));
                }
                if let Some(Err(why)) = failed.into_iter().next() {
                    done.push(self.tell(why, true));
                }
                return Task::batch(done);
            }
            Message::UpdateDue => {
                if self.checks_updates() && self.updates.due(Instant::now()) {
                    return self.check_releases(false);
                }
            }
            Message::CheckUpdate => return self.check_releases(true),
            Message::Checked(answer, asked) => {
                self.updates.end(&answer, Instant::now());
                // being offline is not worth a word unless the check was asked for
                if let Err(why) = answer
                    && asked
                {
                    eprintln!("update check: {}", why.message);
                    return self.tell(self.lang.t(&format!("e.{}", why.code)), true);
                }
            }
            Message::AutoCheck(on) => {
                self.choices.check_updates = on;
                self.keep_settings();
                if on && self.updates.due(Instant::now()) {
                    return self.check_releases(false);
                }
            }
            Message::OpenRelease => {
                let page = self.updates.page().to_owned();
                return Task::perform(smol::unblock(move || update::open_page(&page)), Message::PageOpened);
            }
            Message::Licences => {
                let folder = self.home.join("lib");
                return Task::perform(smol::unblock(move || update::open_licences(&folder)), Message::PageOpened);
            }
            Message::Legal(msg) => return self.legal(msg),
            Message::WhatIsSent => {
                let usage = Usage::new(&self.home);
                let report = move || {
                    let report = usage.next(stats::today(), &system::place());
                    serde_json::to_string_pretty(&report).unwrap_or_default()
                };
                let read = |report| Message::Legal(legal::Msg::Open(Paper::Report(report)));
                return Task::perform(smol::unblock(report), read);
            }
            Message::OpenReport => return Task::perform(smol::unblock(system::name), Message::ReportReady),
            Message::ReportReady(system) => {
                let s = &self.plotter_status;
                let firmware = (s.connected && !s.simulated && !s.version.is_empty()).then_some(s.version.as_str());
                self.report = Some(report::Dialog::new(self.lang, &system, firmware, self.crash.as_ref()));
            }
            Message::Report(msg) => return self.report(msg),
            Message::ForgetCrash => self.forget_crash(),
            Message::PageOpened(Err(why)) => return self.tell(why, true),
            Message::PageOpened(Ok(())) => {}
            Message::HideNews => self.updates.hide(),
            Message::ReadText => {
                let Some(f) = self.file.as_ref().filter(|f| work::is_photo(&f.name) && !self.reading) else {
                    return Task::none();
                };
                self.reading = true;
                let (data, rotate, name) = (Arc::clone(&f.data), self.opened.rotate(), f.name.clone());
                let read = smol::unblock(move || work::photo_text(&data, rotate));
                return Task::perform(read, move |read| Message::TextRead(name.clone(), read));
            }
            Message::TextRead(name, read) => {
                self.reading = false;
                // another file opened meanwhile is not closed by what was read on this one
                if self.file.as_ref().is_some_and(|f| f.name != name) {
                    return Task::none();
                }
                return match read {
                    Ok(text) => {
                        // what was read is not Markdown; the photo is kept among the notes as the text was
                        let put = self.put_text((text, Format::Plain));
                        let told = self.tell(self.lang.t("readTextDone"), false);
                        Task::batch([put, self.lay_out_now(), told, iced::widget::operation::focus(EDITOR)])
                    }
                    Err(why) => self.tell(explain(self.lang, &why), true),
                };
            }
            Message::PictureRead(at, read) => {
                let Some(dialog) = self.figure.as_mut().filter(|d| d.at == at) else { return Task::none() };
                dialog.reading = false;
                return match read {
                    Ok(text) => {
                        // the text stands apart from its neighbours as the picture did
                        let (written, _, _) = self.marked();
                        let lines: Vec<&str> = written.split('\n').collect();
                        let filled = |line: Option<&&str>| line.is_some_and(|l| !l.trim().is_empty());
                        let mut put = Vec::new();
                        if at > 0 && filled(lines.get(at - 1)) {
                            put.push("");
                        }
                        put.push(text.trim());
                        if filled(lines.get(at + 1)) {
                            put.push("");
                        }
                        let joined = put.join("\n");
                        self.figure = None;
                        let changed = self.change_line(at, Some(&joined));
                        Task::batch([changed, self.tell(self.lang.t("readTextDone"), false)])
                    }
                    Err(why) => self.tell(explain(self.lang, &why), true),
                };
            }
            Message::StartTour => {
                self.welcome = false;
                self.tour = Some(Tour::start(&self.seen()));
            }
            Message::NoTour => self.end_tour(),
            Message::Tour(msg) => {
                let now = self.seen();
                let Some(tour) = &mut self.tour else { return Task::none() };
                match tour.update(msg, &now) {
                    tour::Outcome::Stay => {}
                    tour::Outcome::End => self.end_tour(),
                    tour::Outcome::Extra(extra) => return self.tour_extra(extra),
                }
            }
            Message::Chose(Chose::Undo { again }) => return self.handle(if again { Message::Redo } else { Message::Undo }),
            Message::Chose(Chose::Word(x, y)) => {
                let (Some((written, _)), Some(laid)) = (self.text_on_sheet(), &self.laid) else { return Task::none() };
                let found = frames::word_in_text(&written, &laid.words, &laid.places, self.page, f64::from(x), f64::from(y));
                if let Some(found) = found {
                    return self.apply_edit(&written, marks::Edit { text: written.clone(), start: found.start, end: found.end });
                }
            }
            Message::Chose(Chose::Done) => {
                let chosen = self.part_box().is_some_and(|b| {
                    self.laid
                        .as_ref()
                        .and_then(|l| l.sheets.get(self.page))
                        .is_some_and(|s| s.iter().any(|s| sheet::selected(s, b)))
                });
                if chosen {
                    self.sheet.choosing = false;
                } else {
                    self.drop_part();
                    self.sheet.set_part(None);
                }
                self.refresh_frames();
            }
            Message::GoHome(on) => return self.act(move |p| p.update_profile(&serde_json::json!({ "go_home": on })).map(drop)),
            Message::Notify(on) => {
                self.choices.notify = on;
                if let Err(why) = kept::keep_choices(&self.home, &self.choices) {
                    self.told = Some(why);
                }
            }
            Message::Seen => (self.focused, self.done_unseen) = (true, false),
            Message::Unseen => self.focused = false,
            Message::LookOther => {
                self.look_job = !self.look_job;
                self.show_page(self.page);
            }
            Message::Stop => {
                // at once, in this thread: the stop waits for nobody
                let said = self.plotter.emergency_stop().err().map(|e| self.plotter_refused(&e));
                return Task::batch([said.unwrap_or_else(Task::none), self.take_status()]);
            }
            Message::Done(result) => {
                self.acting = false;
                let said = result.err().map(|e| self.plotter_refused(&e));
                let ended = Task::batch([self.take_status(), said.unwrap_or_else(Task::none)]);
                self.profile = self.plotter.profile(); // a new plotter may have taught it something
                if let Some(what) = self.auto_open.take() {
                    let opened = self.update(match what.as_str() {
                        "pen" => Message::OpenWizard(Stage::Pen),
                        "axes" => Message::OpenWizard(Stage::Axes),
                        "field" => Message::OpenWizard(Stage::Field),
                        "settings" => Message::OpenSettings,
                        "privacy" => Message::Legal(legal::Msg::Open(Paper::Privacy)),
                        "sent" => Message::WhatIsSent,
                        "report" => Message::OpenReport,
                        "rest" => Message::Rest(rest::Msg::Open),
                        "panel" => return ended,
                        _ => Message::OpenCalibration,
                    });
                    return Task::batch([ended, opened]);
                }
                let plotter = Arc::clone(&self.plotter);
                return Task::batch([ended, Task::perform(smol::unblock(move || plotter.ports()), Message::Ports)]);
            }
            Message::OpenCalibration => {
                self.profile = self.plotter.profile();
                self.calibration = Some(Calibration::new(&self.profile, self.choices.units));
            }
            Message::Calibrate(msg) => return self.calibrate(msg),
            Message::CalDone(result) => return self.calibrated(result),
            Message::OpenWizard(stage) => {
                if !self.plotter_status.connected {
                    return self.tell(self.lang.t("e.no_device"), true);
                }
                self.calibration = None;
                self.profile = self.plotter.profile();
                self.wizard = Some(Wizard::open(stage, &self.profile, self.choices.units));
                self.settle();
            }
            Message::Wizard(wizard::Msg::Press(act)) => return self.press(act),
            Message::Wizard(wizard::Msg::Edit(edit)) => {
                if let Some(w) = &mut self.wizard
                    && (!w.busy || matches!(edit, wizard::Edit::AskMotors(false)))
                {
                    w.edit(edit);
                }
            }
            Message::Wizard(wizard::Msg::Close) => return self.close_wizard(),
            Message::Wizard(wizard::Msg::Stop) => return self.update(Message::Stop),
            Message::WizardProgress(opened, progress) => return self.progressed(opened, *progress),
            Message::Answer(yes) => {
                if let Some(asking) = self.asking.take()
                    && yes
                {
                    return self.update(*asking.then);
                }
            }
            Message::ToastGone(n) => {
                if self.toast.as_ref().is_some_and(|t| t.2 == n) {
                    self.toast = None;
                }
            }
            // Each new layout gives a text editor a new body and the frame drawn before it no longer shows its text,
            // so the picture is of a frame drawn after this message, not of the one before it.
            Message::Tick => {
                // During a demo the next status arrives in 250 ms, before the screenshot.
                // Keep the rendered editor alive until the frame is copied.
                self.taking_picture = true;
                return window::latest()
                    .and_then(|id| {
                        Task::future(smol::Timer::after(Duration::from_millis(300))).then(move |_| window::screenshot(id))
                    })
                    .map(Message::Pictured);
            }
            Message::Pictured(shot) => {
                if let Some(file) = &self.picture
                    && let Err(why) = save_picture(file, &shot)
                {
                    eprintln!("{}: {why}", file.display());
                }
                return iced::exit();
            }
        }
        Task::none()
    }

    /// Runs a plotter action away from the window, which goes on drawing meanwhile.
    fn act(&mut self, action: impl FnOnce(&Plotter) -> Result<(), PlotterError> + Send + 'static) -> Task<Message> {
        self.acting = true;
        self.plotter_said = None;
        let plotter = Arc::clone(&self.plotter);
        Task::perform(smol::unblock(move || action(&plotter)), Message::Done)
    }

    fn rest_said(&mut self, said: rest::Msg) -> Task<Message> {
        match said {
            rest::Msg::Open => match self.plotter.unfinished_ink() {
                Ok((plan, drawn)) => {
                    self.drop_part();
                    self.rest = Some(Rest::new(plan, drawn));
                    self.show_rest();
                }
                Err(e) => return self.plotter_refused(&e),
            },
            rest::Msg::Close => self.close_rest(),
            rest::Msg::Forget => return self.act(Plotter::forget_unfinished),
            rest::Msg::Go => {
                let Some(first) = self.rest.as_ref().map(Rest::first) else { return Task::none() };
                self.close_rest();
                return self.act(move |p| p.continue_sheet(first));
            }
            rest::Msg::At(at) => {
                if let Some(rest) = &mut self.rest {
                    rest.set(at.round().max(0.0) as usize);
                    self.sheet.pencil_from(Some(rest.first()), true);
                }
            }
            rest::Msg::By(strokes) => {
                if let Some(rest) = &mut self.rest {
                    rest.by(strokes);
                    self.sheet.pencil_from(Some(rest.first()), true);
                }
            }
        }
        Task::none()
    }

    /// The sheet that was left, on the grid of the page when it is of the same size.
    fn show_rest(&mut self) {
        let Some(rest) = &self.rest else { return };
        let (w, h) = rest.size();
        let grid = self.laid.as_ref().filter(|l| l.width == w && l.height == h).map_or((0.0, 0.0, 0.0), |l| l.grid);
        self.sheet.show((w, h), [0.0, 0.0, w, h], grid, rest.strokes());
        self.sheet.pencil_from(Some(rest.first()), true);
    }

    fn close_rest(&mut self) {
        if self.rest.take().is_some() {
            if self.laid.is_some() {
                self.show_page(self.page);
            } else {
                self.sheet = Sheet::new(self.look);
            }
        }
    }

    /// Closed once there is nothing left to go on with, or no plotter to go on with.
    fn settle_rest(&mut self) {
        if self.rest.is_some() && (self.plotter_status.unfinished.is_none() || !self.plotter_status.connected) {
            self.close_rest();
        }
    }

    fn ready_to_write(&self) -> bool {
        let s = &self.plotter_status;
        s.connected
            && !s.stopped
            && !matches!(s.machine.state.as_str(), "Alarm" | "Door" | "Hold")
            && s.readiness.iter().all(|(_, ready)| *ready)
    }

    /// The port chosen, or the address typed.
    fn port_to_open(&self) -> Option<String> {
        match self.port.as_deref() {
            Some(OTHER) => Some(self.address.trim().to_owned()).filter(|a| !a.is_empty()),
            other => other.map(str::to_owned),
        }
    }

    /// Whether GitHub is asked by itself: not by a window run without a person, which takes pictures of itself or
    /// plots on its own.
    fn checks_updates(&self) -> bool {
        self.choices.check_updates && self.picture.is_none() && self.auto_plot.is_none()
    }

    /// GitHub asked for the latest release, away from the window.
    fn check_releases(&mut self, asked: bool) -> Task<Message> {
        if !self.updates.begin() {
            return Task::none();
        }
        Task::perform(smol::unblock(update::fetch), move |answer| Message::Checked(answer, asked))
    }

    fn keep_settings(&mut self) {
        if let Err(why) = kept::keep_choices(&self.home, &self.choices) {
            self.told = Some(why);
        }
    }

    /// A word for a while, as the page's `toast`.
    fn tell(&mut self, words: String, bad: bool) -> Task<Message> {
        self.tell_for(words, bad, TOAST_FOR)
    }

    fn tell_for(&mut self, words: String, bad: bool, time: Duration) -> Task<Message> {
        self.toasts += 1;
        let n = self.toasts;
        self.toast = Some((words, bad, n));
        self.toast_undo = None;
        Task::perform(smol::Timer::after(time), move |_| Message::ToastGone(n))
    }

    fn calibrate(&mut self, msg: calibration::Msg) -> Task<Message> {
        let Some(c) = &mut self.calibration else { return Task::none() };
        match c.update(msg, self.lang, &self.profile, &self.plotter_status) {
            calibration::Step::Nothing => Task::none(),
            calibration::Step::Refused(words) => self.tell(words, true),
            calibration::Step::Run(work) => {
                self.acting = true;
                let plotter = Arc::clone(&self.plotter);
                Task::perform(smol::unblock(move || work(&plotter)), Message::CalDone)
            }
            calibration::Step::Ask(question, then) => {
                let (yes, no) = (self.lang.own("Да", "Yes").to_owned(), self.lang.own("Нет", "No").to_owned());
                self.asking = Some(Asking { question, yes, no, then: Box::new(Message::Calibrate(then)) });
                Task::none()
            }
            calibration::Step::Close => {
                self.calibration = None;
                Task::none()
            }
            calibration::Step::Stop => self.update(Message::Stop),
            calibration::Step::Wizard(stage) => self.update(Message::OpenWizard(stage)),
        }
    }

    /// A plotter action of the calibration dialog has ended; a saved profile is part of every program, so the note
    /// is laid out again.
    fn calibrated(&mut self, result: Result<calibration::Done, PlotterError>) -> Task<Message> {
        self.acting = false;
        self.plotter_status = self.plotter.status();
        self.profile = self.plotter.profile();
        match result {
            Ok(done) => {
                if let Some(c) = &mut self.calibration {
                    c.done(&done, &self.profile);
                }
                let said = match done {
                    calibration::Done::Saved => "saved",
                    calibration::Done::Reset => "resetDone",
                    _ => return Task::none(),
                };
                let told = self.tell(self.lang.t(said), false);
                Task::batch([told, self.lay_out_for_settings()])
            }
            Err(e) => {
                let words = self.plotter_error(&e);
                self.tell(words, true)
            }
        }
    }

    /// A new screen of the wizard ignores clicks for a moment.
    fn settle(&mut self) {
        let Some(w) = &self.wizard else {
            self.wizard_seen = None;
            return;
        };
        let key = w.key();
        if self.wizard_seen.is_none_or(|(seen, _)| seen != key) {
            self.wizard_seen = Some((key, Instant::now()));
        }
    }

    /// A button of the wizard: one step at a time, away from the window; buttons wait until it is over.
    fn press(&mut self, act: Act) -> Task<Message> {
        let settled = self.wizard_seen.is_some_and(|(_, since)| since.elapsed() >= wizard::SETTLE);
        let Some(w) = self.wizard.as_mut().filter(|w| !w.busy && settled) else { return Task::none() };
        w.busy = true;
        let mut copy = w.clone();
        let opened = w.opened;
        let plotter = Arc::clone(&self.plotter);
        let (tx, rx) = mpsc::unbounded();
        std::thread::spawn(move || {
            let show = |w: &Wizard| {
                let _ = tx.unbounded_send(Progress::Shown(w.clone()));
            };
            let result = copy.press(act, &plotter, &show);
            let _ = tx.unbounded_send(Progress::Done(copy, result.err()));
        });
        Task::run(rx, move |p| Message::WizardProgress(opened, Box::new(p)))
    }

    /// How a step goes; what was begun under another opening, or before a stop, is over and not shown.
    fn progressed(&mut self, opened: u64, progress: Progress) -> Task<Message> {
        let Some(w) = self.wizard.as_mut().filter(|w| w.opened == opened) else { return Task::none() };
        let trouble = match progress {
            Progress::Shown(copy) => {
                *w = copy;
                None
            }
            Progress::Done(copy, trouble) => {
                *w = copy;
                w.busy = false;
                trouble
            }
        };
        let (saved, close) = (std::mem::take(&mut w.saved), w.close);
        let mut tasks = Vec::new();
        self.profile = self.plotter.profile();
        if saved {
            tasks.push(self.tell(self.lang.t("saved"), false));
            tasks.push(self.lay_out_for_settings());
        }
        if let Some(trouble) = trouble {
            let words = match &trouble {
                Trouble::Plotter(e) => self.plotter_error(e),
                Trouble::Said(said) => said.text(self.lang),
            };
            tasks.push(self.tell(words, true));
        }
        if close {
            tasks.push(self.close_wizard());
        }
        self.settle();
        Task::batch(tasks)
    }

    /// The wizard is closed: a pen it left lowered is raised.
    fn close_wizard(&mut self) -> Task<Message> {
        let Some(mut w) = self.wizard.take() else { return Task::none() };
        self.wizard_seen = None;
        match w.closing(&self.plotter_status, &self.profile) {
            Some(command) => {
                let plotter = Arc::clone(&self.plotter);
                Task::perform(
                    smol::unblock(move || {
                        let _ = plotter.command(command);
                    }),
                    |()| Message::PlotterTick,
                )
            }
            None => Task::none(),
        }
    }

    /// The sheet of the note, mm.
    fn sheet_size(&self) -> (f64, f64) {
        if let Some(laid) = &self.laid {
            return (f64::from(laid.width), f64::from(laid.height));
        }
        SheetSpec::named(&self.choices.sheet, &self.choices.overrides).map_or((165.0, 205.0), |s| (s.width, s.height))
    }

    /// Lets the plotter go (a job is cancelled, then stopped if it takes too long; the motors are released), then
    /// closes the window.
    fn close_plotter(&mut self, id: window::Id) -> Task<Message> {
        self.answers = false;
        let plotter = Arc::clone(&self.plotter);
        Task::perform(smol::unblock(move || plotter.close(Duration::from_secs(10))), move |()| Message::Closed)
            .chain(window::close(id))
    }

    /// Over the sheet, where it is seen at once, and at the end of the panel, where it stays.
    fn plotter_refused(&mut self, e: &PlotterError) -> Task<Message> {
        let said = self.plotter_error(e);
        self.plotter_said = Some(said.clone());
        self.tell(said, true)
    }

    fn plotter_error(&self, e: &PlotterError) -> String {
        let refusal =
            Refusal { code: e.code.clone().unwrap_or_default(), values: serde_json::Map::new(), message: e.message.clone() };
        explain(self.lang, &refusal)
    }

    /// A file dropped on the window: a photo or a drawing is shown, a text is put in the editor.
    /// A file dropped on the window or chosen; a picture dropped beside a text goes `into_text`.
    fn open(&mut self, path: PathBuf, into_text: bool) -> Task<Message> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.told = None;
        let data = match std::fs::read(&path) {
            Ok(data) => data,
            Err(e) => {
                self.told = Some(format!("{name}: {e}"));
                return Task::none();
            }
        };
        match work::kind_of(&name) {
            // into the text it is writing: a picture of it
            Dropped::Drawn
                if into_text && self.tools_on() && figures::is_picture_file(&name) && !self.text().trim().is_empty() =>
            {
                let home = self.home.clone();
                Task::perform(
                    smol::unblock(move || PictureStore::new(&home).add(&name, &data).map_err(|e| format!("{name}: {e}"))),
                    Message::PictureKept,
                )
            }
            Dropped::Drawn => {
                let data = Arc::new(data);
                self.file = Some(OpenFile::new(name, data));
                self.page = 0;
                self.lay_out_now()
            }
            // decoded as Python decodes it: UTF-8, UTF-16 with its mark, else Windows-1251
            Dropped::Font => {
                let folder = self.home.join("fonts");
                self.adding_font = true;
                let traced = Task::perform(
                    smol::unblock(move || {
                        FontLibrary::new(folder).add_ttf(&data, &name, "", "").map_err(|e| format!("{name}: {e}"))
                    }),
                    Message::FontAdded,
                );
                Task::batch([self.tell(self.lang.t("converting"), false), traced])
            }
            Dropped::Text(_) => match work::file_text(&self.home, &name, &data, "", false) {
                Ok(read) => self.put_text(read),
                Err(why) => {
                    self.told = Some(format!("{name}: {}", explain(self.lang, &why)));
                    Task::none()
                }
            },
        }
    }

    pub fn subscription(&self) -> Subscription<Message> {
        if self.taking_picture {
            return window::close_requests().map(Message::CloseAsked);
        }
        let files = event::listen_with(|event, _status, id| match event {
            // the menu gave it up (`menu`)
            Event::Keyboard(keyboard::Event::KeyPressed { key, physical_key, modifiers: m, .. })
                if cfg!(target_os = "macos")
                    && m.logo()
                    && !(m.shift() || m.alt() || m.control())
                    && key.to_latin(physical_key) == Some('q') =>
            {
                Some(Message::CloseAsked(id))
            }
            Event::Window(window::Event::Opened { size, .. } | window::Event::Resized(size)) => Some(Message::Resized(size)),
            Event::Window(window::Event::FileHovered(_)) => Some(Message::Hovered),
            Event::Window(window::Event::FilesHoveredLeft) => Some(Message::HoverLeft),
            Event::Window(window::Event::FileDropped(path)) => Some(Message::Dropped(path)),
            Event::Window(window::Event::Focused) => Some(Message::Seen),
            Event::Window(window::Event::Unfocused) => Some(Message::Unseen),
            Event::Keyboard(keyboard::Event::ModifiersChanged(m)) => Some(Message::Modifiers(m)),
            _ => None,
        });
        let s = &self.plotter_status;
        let watching = s.connected || s.job.running() || self.acting;
        let every = if watching { Duration::from_millis(250) } else { Duration::from_secs(2) };
        // the wizard and the tour go on by what they themselves did too, so they are told each time
        let always = self.wizard.is_some() || self.tour.is_some();
        let plotter = watch::plotter(&self.plotter, every, always).map(|()| Message::PlotterTick);
        // the list updates by itself, as on the page
        let ports =
            if s.connected || self.acting { Subscription::none() } else { watch::ports(&self.plotter).map(Message::Ports) };
        // as the page asks the server every ten minutes; a check is made only when one is due
        let releases = if self.checks_updates() {
            iced::time::every(Duration::from_secs(600)).map(|_| Message::UpdateDue)
        } else {
            Subscription::none()
        };
        let look = iced::system::theme_changes().map(Message::SystemLook);
        let here = if matches!(s.motors, "held" | "always") {
            event::listen_with(|event, _status, _id| match event {
                Event::Keyboard(keyboard::Event::KeyPressed { .. }) | Event::Mouse(iced::mouse::Event::ButtonPressed(_)) => {
                    Some(Message::Here)
                }
                _ => None,
            })
        } else {
            Subscription::none()
        };
        let asked = if self.answers { crate::single::asked(&self.home).map(Message::Asked) } else { Subscription::none() };
        Subscription::batch([
            files,
            here,
            look,
            asked,
            window::close_requests().map(Message::CloseAsked),
            plotter,
            ports,
            releases,
        ])
    }
}

/// A port as the page lists it: its name without the folder of devices, and what the system calls the adapter.
fn port_label(lang: Lang, p: &PortInfo) -> String {
    if p.port == "demo" {
        return lang.t("demoPort");
    }
    let short = p.port.strip_prefix("/dev/").unwrap_or(&p.port);
    if p.name.is_empty() { short.to_owned() } else { format!("{short} · {}", p.name) }
}

/// A dialog over the window, which waits meanwhile.
/// Where line `n` of a text begins.
fn line_offset(text: &str, n: usize) -> usize {
    if n == 0 {
        return 0;
    }
    text.match_indices('\n').nth(n - 1).map_or(text.len(), |(i, _)| i + 1)
}

/// The line where `first` was put after the line of the cursor.
fn put_at(old: &str, cursor: usize, new: &str, first: &str) -> usize {
    let line = old[..cursor].matches('\n').count();
    new.split('\n').enumerate().skip(line).find(|(_, l)| *l == first).map_or(0, |(i, _)| i)
}

fn veil(inner: Element<'_, Message>) -> Element<'_, Message> {
    opaque(center(inner).padding(16).style(|_| container::background(iced::color!(0x0a1e18, 0.55))))
}

/// A picture of the window as a PNG file.
fn save_picture(file: &std::path::Path, shot: &window::Screenshot) -> Result<(), String> {
    let out = std::io::BufWriter::new(std::fs::File::create(file).map_err(|e| e.to_string())?);
    let mut png = png::Encoder::new(out, shot.size.width, shot.size.height);
    png.set_color(png::ColorType::Rgba);
    png.set_depth(png::BitDepth::Eight);
    let mut writer = png.write_header().map_err(|e| e.to_string())?;
    writer.write_image_data(&shot.rgba).map_err(|e| e.to_string())
}

/// The text of a refusal or a problem, as the page's `problemText` makes it.
fn explain(lang: Lang, r: &Refusal) -> String {
    let key = format!("e.{}", r.code);
    let shown = |v: &Value| match v {
        Value::String(s) => s.clone(),
        other => other.to_string(),
    };
    let mut values: Vec<(&str, String)> = r.values.iter().map(|(k, v)| (k.as_str(), shown(v))).collect();
    if let Some(reason) = r.values.get("reason").and_then(Value::as_str) {
        let why = format!("why.{reason}");
        if lang.t(&why) != why {
            let filled = lang.tf(&why, &values);
            values.push(("why", filled));
        }
    }
    values.push(("said", r.message.clone()));
    // what the page tells in English only
    let own = match r.code.as_str() {
        "file_unknown" => lang.own(
            "Файлы {ext} программа не читает. Подойдут TXT, MD, DOCX, PDF, XLSX, ODS, CSV, фото JPEG и PNG, чертежи DXF и SVG",
            "The program does not read {ext} files. TXT, MD, DOCX, PDF, XLSX, ODS, CSV, JPEG and PNG photos, DXF and SVG drawings will do",
        ),
        "file_broken" => lang.own(
            "Файл не читается: он повреждён или на самом деле не {ext}",
            "The file cannot be read: it is damaged or not really a {ext} file",
        ),
        "bad_pages" => lang.own("Страницы записаны неверно. Пример: 1-3, 5", "The pages are not written right. An example: 1-3, 5"),
        "unsafe" => lang.own("Проверка не пропустила движение, плоттер стоит: {said}", "The check refused the move, the plotter stands still: {said}"),
        _ if r.code.is_empty() || lang.t(&key) == key => return r.message.clone(),
        _ => return lang.tf(&key, &values),
    };
    i18n::fill(own.to_owned(), &values)
}

/// Seconds as the page writes them: 4:05, or 1:02:03.
fn clock(seconds: f64) -> String {
    let s = seconds.round().max(0.0) as u64;
    if s >= 3600 { format!("{}:{:02}:{:02}", s / 3600, s / 60 % 60, s % 60) } else { format!("{}:{:02}", s / 60, s % 60) }
}

/// What the words of a job are filled with.
fn job_values(job: &JobStatus) -> [(&'static str, String); 6] {
    [
        ("percent", (100 * job.sent / job.total.max(1)).to_string()),
        ("sent", job.sent.to_string()),
        ("total", job.total.to_string()),
        ("time", clock(job.elapsed)),
        ("estimate", clock(job.estimate.unwrap_or(0) as f64)),
        ("error", job.error.clone().unwrap_or_default()),
    ]
}

/// What is said when the calibration could not be used at the start.
fn calibration_lost(lang: Lang, what: &kept::Spoiled) -> String {
    match what {
        kept::Spoiled::Aside(name) => i18n::fill(
            lang.own(
                "Файл калибровки повреждён. Он отложен в папку программы как {name}. Пройдите калибровку заново, прежде чем писать.",
                "The calibration file is damaged. It was put aside in the program's folder as {name}. Calibrate again before \
                 you write.",
            )
            .to_owned(),
            &[("name", name.clone())],
        ),
        kept::Spoiled::Unread(why) => i18n::fill(
            lang.own(
                "Калибровка не прочиталась: {why}. Не пишите на плоттере, закройте программу и откройте её снова.",
                "The calibration could not be read: {why}. Do not write with the plotter: close the program and open it again.",
            )
            .to_owned(),
            &[("why", why.clone())],
        ),
    }
}

/// A scale as the page writes it: 2.5:1 or 1:4.
fn ratio(scale: f64) -> String {
    let n = |v: f64| {
        let t = format!("{v:.2}");
        t.trim_end_matches('0').trim_end_matches('.').to_owned()
    };
    if scale >= 1.0 { format!("{}:1", n(scale)) } else { format!("1:{}", n(1.0 / scale)) }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn home(name: &str) -> PathBuf {
        let home = std::env::temp_dir().join(format!("vecscribe-app-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a folder");
        home
    }

    fn typed(app: &mut App, text: &str) {
        for c in text.chars() {
            let _ = app.update(Message::Edited(text_editor::Action::Edit(text_editor::Edit::Insert(c))));
        }
    }

    /// The text with | at the cursor or « » around the selection, as the formatting bar sees it.
    fn shown(app: &App) -> String {
        let (text, start, end) = app.marked();
        if start == end {
            format!("{}|{}", &text[..start], &text[start..])
        } else {
            format!("{}«{}»{}", &text[..start], &text[start..end], &text[end..])
        }
    }

    #[test]
    fn earphones_are_not_taken_for_a_plotter() {
        let mut app = App::with_home(home("ports"), Start::default()).0;
        app.port = None;
        app.port_chosen = false;
        app.ports = Vec::new();
        let port = |name: &str, usb: bool| PortInfo { port: name.to_owned(), usb, bluetooth: !usb, ..PortInfo::default() };
        let demo = || PortInfo { port: "demo".to_owned(), ..PortInfo::default() };
        let list = |app: &mut App, ports: Vec<PortInfo>| {
            let _ = app.update(Message::Ports(ports));
            app.port.clone()
        };
        assert_eq!(list(&mut app, vec![port("/dev/cu.Buds", false), demo()]), None, "the person is asked");
        assert!(app.port_to_open().is_none());
        let plugged = vec![port("/dev/cu.usbserial-1", true), port("/dev/cu.Buds", false), demo()];
        assert_eq!(list(&mut app, plugged.clone()).as_deref(), Some("/dev/cu.usbserial-1"));
        let mut near = plugged.clone();
        near.push(port("/dev/cu.AirPods", false));
        assert_eq!(list(&mut app, near.clone()).as_deref(), Some("/dev/cu.usbserial-1"), "others that come near change nothing");
        near.push(port("/dev/cu.usbmodem2", true));
        assert_eq!(list(&mut app, near.clone()).as_deref(), Some("/dev/cu.usbmodem2"), "the one plugged in just now");
        let _ = app.update(Message::Port(Choice::new("/dev/cu.Buds".to_owned(), String::new())));
        near.push(port("/dev/cu.usbmodem3", true));
        assert_eq!(list(&mut app, near).as_deref(), Some("/dev/cu.Buds"), "what the person chose stays");
    }

    #[test]
    fn a_damaged_calibration_is_told_of_at_the_start() {
        let home = home("spoiled");
        std::fs::write(home.join("profile.json"), "{\"pen\": {").expect("written");
        let (app, _) = App::with_home(home.clone(), Start::default());
        let said = app.plotter_said.clone().unwrap_or_default();
        assert!(said.contains("profile.damaged.json") && said.contains("заново"), "{said}");
        assert_eq!(app.toast.as_ref().map(|t| &t.0), Some(&said));
        assert!(app.plotter.update_profile(&serde_json::json!({"travel_x": 150.0})).is_ok(), "a new one can be made");
        assert!(App::with_home(home, Start::default()).0.plotter_said.is_none(), "it is told of once");
    }

    #[test]
    fn the_formatting_bar_edits_the_selection_and_is_undone_at_once() {
        let home = home("marks");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        typed(&mut app, "Закон\nОма");
        app.editor.perform(text_editor::Action::SelectAll);
        let _ = app.update(Message::Mark(Tool::Bold));
        assert_eq!(shown(&app), "**«Закон**\n**Ома»**");
        let _ = app.update(Message::Mark(Tool::Bold));
        assert_eq!(shown(&app), "«Закон\nОма»");
        let _ = app.update(Message::Mark(Tool::Bullets));
        assert_eq!(shown(&app), "«- Закон\n- Ома»");
        let _ = app.update(Message::Undo);
        assert_eq!(app.text(), "Закон\nОма", "one button, one step back");
        let _ = app.update(Message::Undo);
        let _ = app.update(Message::Undo);
        assert_eq!(app.text(), "Закон\nОма", "the bold on and off were steps of their own");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn lists_go_on_and_formulas_are_filled_in_place_by_place() {
        let home = home("lists");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        typed(&mut app, "- один");
        let _ = app.update(Message::MarkKey(MarkKey::Enter));
        assert_eq!(shown(&app), "- один\n- |");
        let _ = app.update(Message::MarkKey(MarkKey::Enter));
        assert_eq!(shown(&app), "- один\n|", "an empty item ends the list");
        typed(&mut app, "x ");
        let _ = app.update(Message::Template(0, 0));
        assert_eq!(shown(&app), "- один\nx $\\frac{«□»}{□}$");
        typed(&mut app, "1");
        let _ = app.update(Message::MarkKey(MarkKey::Tab(false)));
        assert_eq!(shown(&app), "- один\nx $\\frac{1}{«□»}$");
        let _ = app.update(Message::Palette(Some(1)));
        let _ = app.update(Message::Mark(Tool::Formula));
        assert_eq!(app.palette, None, "the formula button inside a formula closes the palette");
        let _ = app.update(Message::Mark(Tool::Formula));
        assert_eq!(app.palette, Some(0), "and opens it again");
        let _ = app.update(Message::MarkKey(MarkKey::Heading(1)));
        assert_eq!(shown(&app), "- один\n# x $\\frac{1}{«□»}$");
        app.format = Format::Plain;
        let _ = app.update(Message::MarkKey(MarkKey::Enter));
        let _ = app.update(Message::Mark(Tool::Bold));
        assert!(!app.text().contains("**"), "plain text has no bar");
        let _ = std::fs::remove_dir_all(&home);
    }

    fn cell_typed(app: &mut App, r: usize, c: usize, words: &str) {
        for ch in words.chars() {
            let edit = text_editor::Action::Edit(text_editor::Edit::Insert(ch));
            let _ = app.update(Message::Table(tabler::Msg::Cell(r, c, edit)));
        }
    }

    #[test]
    fn the_minutes_till_the_sleep_are_kept_when_they_are_allowed() {
        let home = home("sleep");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        let _ = app.update(Message::OpenSettings);
        for (typed, kept) in [("4", 4), ("45", 45), ("450", 45), ("", 45)] {
            let _ = app.update(Message::SleepMinutes(typed.to_owned()));
            assert_eq!((app.choices.sleep_minutes, app.sleep_typed.as_deref()), (kept, Some(typed)));
            let _ = app.view();
        }
        let _ = app.update(Message::CloseSettings);
        assert!(app.sleep_typed.is_none(), "the field shows what is kept");
        assert_eq!(kept::choices(&home).sleep_minutes, 45);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_table_is_made_changed_and_taken_away_in_its_dialog() {
        let home = home("table");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        app.format = Format::Markdown;
        typed(&mut app, "До\nПосле");
        app.editor.move_to(text_editor::Cursor { position: text_editor::Position { line: 0, column: 2 }, selection: None });
        let _ = app.update(Message::OpenTable(None));
        cell_typed(&mut app, 0, 0, "Имя");
        cell_typed(&mut app, 1, 0, "Болт");
        // a row under the first, and two of its cells merged: clicked, the second with Shift
        let _ = app.update(Message::Table(tabler::Msg::Row(0)));
        let _ = app.update(Message::Table(tabler::Msg::Tool(tabler::Tool::RowBelow)));
        let click = |r, c| Message::Table(tabler::Msg::Cell(r, c, text_editor::Action::Click(iced::Point::ORIGIN)));
        let _ = app.update(click(1, 1));
        let _ = app.update(Message::Modifiers(keyboard::Modifiers::SHIFT));
        let _ = app.update(click(1, 2));
        let _ = app.update(Message::Modifiers(keyboard::Modifiers::empty()));
        let _ = app.update(Message::Table(tabler::Msg::Tool(tabler::Tool::Merge)));
        let _ = app.update(Message::Table(tabler::Msg::Width(0, "30".into())));
        let _ = app.update(Message::Table(tabler::Msg::Save));
        assert!(app.table.is_none());
        let table =
            "<!-- table: 30 * * -->\n| Имя |   |   |\n| --- | --- | --- |\n|   |   | << |\n| Болт |   |   |\n|   |   |   |";
        assert_eq!(app.text(), format!("До\n\n{table}\n\nПосле"));
        assert_eq!(shown(&app), format!("До\n\n|{table}\n\nПосле"), "the cursor at the table");
        let _ = app.update(Message::OpenTable(Some(0)));
        let _ = app.update(Message::Table(tabler::Msg::Remove));
        assert_eq!(app.text(), "До\n\nПосле");
        let _ = app.update(Message::Undo);
        assert_eq!(app.text(), format!("До\n\n{table}\n\nПосле"), "one step back brings it again");
        // a change that cannot be: told, and the table stays as it was
        let _ = app.update(Message::OpenTable(Some(0)));
        let _ = app.update(Message::Table(tabler::Msg::Column(0)));
        let _ = app.update(Message::Table(tabler::Msg::Tool(tabler::Tool::ColumnRight)));
        assert_eq!(app.toast.as_ref().map(|t| t.0.as_str()), Some("Сначала разделите объединённые ячейки"));
        let _ = app.update(Message::Table(tabler::Msg::Cancel));
        assert_eq!(app.text(), format!("До\n\n{table}\n\nПосле"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn cells_pasted_from_a_spreadsheet_become_a_table() {
        let home = home("pasted");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        app.format = Format::Markdown;
        typed(&mut app, "Цены:");
        let paste = |text: &str| Message::Edited(text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(text.to_owned()))));
        let _ = app.update(paste("Болт\t1,5\nГайка\t2"));
        assert_eq!(app.text(), "Цены:\n\n<!-- table: noheader -->\n| Болт | 1,5 |\n| --- | --: |\n| Гайка | 2 |");
        let _ = app.update(Message::Undo);
        assert_eq!(app.text(), "Цены:");
        app.format = Format::Plain;
        let _ = app.update(paste("a\tb\n1\t2"));
        assert_eq!(app.text(), "Цены:a\tb\n1\t2", "plain text takes the tabs as they are");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_dropped_photo_goes_into_the_text_as_a_picture_with_its_settings() {
        let home = home("figure");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        app.format = Format::Markdown;
        typed(&mut app, "Схема:");
        let photo = home.join("Схема 1.png");
        {
            let file = std::fs::File::create(&photo).expect("a file");
            let mut png = png::Encoder::new(std::io::BufWriter::new(file), 4, 4);
            png.set_color(png::ColorType::Grayscale);
            png.write_header().expect("a header").write_image_data(&[0; 16]).expect("pixels");
        }
        let _ = app.update(Message::Dropped(photo.clone()));
        assert!(app.file.is_none(), "not opened as a file of its own");
        let kept = PictureStore::new(&home).add("Схема 1.png", &std::fs::read(&photo).expect("read"));
        let _ = app.update(Message::PictureKept(kept.map_err(|e| e.to_string())));
        assert_eq!(app.text(), "Схема:\n\n![](Схема-1.png){detail=finest}");
        assert_eq!(app.figure.as_ref().map(|f| f.at), Some(2), "its settings are open");
        // chosen with «Открыть файл», the same picture is opened on its own
        let mut chosen = App::with_home(home.clone(), Start::default()).0;
        chosen.format = Format::Markdown;
        typed(&mut chosen, "Схема:");
        let _ = chosen.update(Message::Chosen(Wanted::File, Ok(vec![photo.clone()])));
        assert_eq!(chosen.file.as_ref().map(|f| f.name.as_str()), Some("Схема 1.png"));
        let _ = app.update(Message::Figure(figures::Msg::Width("50".into())));
        let _ = app.update(Message::Figure(figures::Msg::Caption("Опыт".into())));
        let _ = app.update(Message::Figure(figures::Msg::Save));
        assert_eq!(app.text(), "Схема:\n\n![Опыт](Схема-1.png){width=50 detail=finest}");
        let _ = app.update(Message::OpenFigure(2));
        let _ = app.update(Message::Figure(figures::Msg::Alone));
        assert_eq!(app.text(), "Схема:");
        assert_eq!(app.file.as_ref().map(|f| f.name.as_str()), Some("Схема-1.png"), "drawn on its own");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_font_is_chosen_by_its_look() {
        let home = home("samples");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        let ids: Vec<String> = app.fonts.iter().map(|f| f.id.clone()).collect();
        let _ = app.update(Message::OpenSamples);
        let asked = app.samples.as_ref().map(|s| (s.text.clone(), s.asked));
        assert_eq!(asked, Some((app.lang.t("fontSample"), 0)));
        let written = |text: &str| work::font_samples(&home, &ids, text);
        let _ = app.update(Message::Samples(samples::Msg::Text("Ом".repeat(40))));
        assert_eq!(app.samples.as_ref().map(|s| s.text.chars().count()), Some(60), "as long as the field of the page");
        let _ = app.update(Message::SamplesDrawn(0, written("старое")));
        assert!(app.samples.as_ref().is_some_and(|s| s.shown().is_empty()), "an answer to an older question is dropped");
        let _ = app.update(Message::SamplesDrawn(1, written("Ом")));
        let shown: Vec<String> =
            app.samples.as_ref().map(|s| s.shown().into_iter().map(str::to_owned).collect()).unwrap_or_default();
        assert_eq!(shown, ids, "every font of the list");
        let other = ids.iter().find(|&id| Some(id.as_str()) != app.choices.font.as_deref()).cloned().expect("another font");
        let _ = app.update(Message::Samples(samples::Msg::Take(other.clone())));
        assert!(app.samples.is_none());
        assert_eq!(app.choices.font, Some(other));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn typing_is_undone_and_kept() {
        let home = home("typing");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        typed(&mut app, "Ом");
        assert_eq!(app.text(), "Ом");
        let _ = app.update(Message::Undo);
        assert_eq!(app.text(), "");
        let _ = app.update(Message::Redo);
        assert_eq!(app.text(), "Ом");
        let edits = app.edits;
        let _ = app.update(Message::KeepDraft(edits));
        assert_eq!(kept::draft(&home).text, "Ом");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_newer_layout_wins_and_pages_are_turned() {
        let home = home("pages");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        let text =
            (0..40).map(|i| format!("Абзац {i}: сила тока прямо пропорциональна напряжению.")).collect::<Vec<_>>().join("\n\n");
        typed(&mut app, &text);
        let asked = |app: &App| Asked {
            home: home.clone(),
            source: Source::Text { text: app.text(), format: app.format },
            sheet: app.choices.sheet.clone(),
            overrides: app.choices.overrides.clone(),
            style: app.choices.style.clone(),
            font: app.choices.font.clone(),
            from_zero: true,
        };
        let laid = work::lay(&asked(&app));
        let _ = app.update(Message::Laid(app.run - 1, Box::new(laid.clone())));
        assert!(app.laid.is_none(), "an old layout is not shown");
        let _ = app.update(Message::Laid(app.run, Box::new(laid)));
        let sheets = app.laid.as_ref().map_or(0, |l| l.sheets.len());
        assert!(sheets > 1, "{sheets} sheets");
        let _ = app.update(Message::Page(1));
        assert_eq!(app.page, 1);
        let _ = app.update(Message::Page(99));
        assert_eq!(app.page, sheets - 1);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_text_file_goes_into_the_editor() {
        let home = home("file");
        let file = home.join("notes.txt");
        std::fs::write(&file, "строка").expect("written");
        let (mut app, _) = App::with_home(home.clone(), Start { open: Some(file), ..Start::default() });
        assert_eq!((app.text().as_str(), app.format), ("строка", Format::Plain));
        let _ = app.update(Message::Dropped(home.join("book.docx")));
        assert!(app.told.is_some());
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Opens a file of these bytes and lays it out as the window does.
    fn opened(app: &mut App, name: &str, data: &[u8]) {
        let file = app.home.join(name);
        std::fs::write(&file, data).expect("written");
        let _ = app.update(Message::Dropped(file));
        let Some(f) = &app.file else { return };
        let source = Source::File {
            name: f.name.clone(),
            data: Arc::clone(&f.data),
            pages: f.pages.clone(),
            pictures: f.pictures,
            mode: f.mode,
            photo: app.opened.photo(),
            drawing: app.opened.drawing(),
            place: f.place,
        };
        let asked = Asked {
            home: app.home.clone(),
            source,
            sheet: app.choices.sheet.clone(),
            overrides: Default::default(),
            style: Default::default(),
            font: None,
            from_zero: true,
        };
        let laid = work::lay(&asked);
        let _ = app.update(Message::Laid(app.run, Box::new(laid)));
    }

    #[test]
    fn a_file_that_cannot_be_read_is_told_of_in_words_and_does_not_stay_open() {
        let home = home("unreadable");
        let (mut app, _) = App::with_home(home.clone(), Start { lang: Some(Lang::Ru), ..Start::default() });
        for (name, data, said) in [
            ("снимок.HEIC", &b"ftypheic"[..], "HEIC не поддерживается"),
            ("архив.rar", b"Rar!", "Файлы RAR программа не читает"),
            ("доклад.docx", b"no zip", "он повреждён или на самом деле не DOCX"),
            ("доклад.pdf", b"no pdf", "PDF"),
            ("доклад.doc", b"old", "Старый формат .doc"),
        ] {
            opened(&mut app, name, data);
            let told = app.told.clone().unwrap_or_default();
            assert!(told.starts_with(&format!("{name}: ")) && told.contains(said), "{name}: {told}");
            assert!(app.file.is_none() && app.refused.is_none(), "{name}");
        }
        opened(&mut app, "таблица.csv", "a;b\n1;2".as_bytes());
        assert!(app.file.is_some());
        // pages written wrong are put right in the window
        assert!(!work::hopeless(&work::file_text(&home, "a.pdf", b"", "первая", false).expect_err("no such pages")));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_sheet_larger_than_the_plotter_reaches_is_explained() {
        let home = home("beyond");
        let (mut app, _) = App::with_home(home.clone(), Start { lang: Some(Lang::Ru), ..Start::default() });
        typed(&mut app, "Закон Ома");
        lay_again(&mut app);
        let mut laid = app.laid.clone().expect("laid out");
        assert_eq!(app.beyond(&laid), None);
        app.plotter.update_profile(&serde_json::json!({ "axes": { "calibrated": true } })).expect("kept");
        app.profile = app.plotter.profile();
        laid.reach = [0.0, 0.0, laid.width, laid.height];
        assert_eq!(app.beyond(&laid), None);
        laid.reach = [0.0, 0.0, 150.0, 190.0];
        let said = app.beyond(&laid).expect("told");
        assert!(said.contains("150 × 190 мм, а лист 165 × 205"), "{said}");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_font_dropped_is_chosen_and_one_of_the_user_can_go() {
        let Ok(data) = std::fs::read("/System/Library/Fonts/Supplemental/Arial.ttf") else { return };
        let home = home("ttf");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        let info = FontLibrary::new(home.join("fonts")).add_ttf(&data, "Arial.ttf", "", "абвгдеё").expect("traced");
        let _ = app.update(Message::FontAdded(Ok(info)));
        assert_eq!(app.choices.font.as_deref(), Some("arial"));
        assert!(app.fonts.iter().any(|f| f.id == "arial" && f.origin == FontOrigin::User));
        assert_eq!(kept::choices(&home).font.as_deref(), Some("arial"), "the choice is kept");
        let _ = app.update(Message::RemoveFont);
        assert_eq!(app.choices.font, None);
        assert!(!app.fonts.iter().any(|f| f.id == "arial"));
        let _ = app.update(Message::FontAdded(Err("x.ttf: not a TTF/OTF font".to_owned())));
        assert!(app.toast.as_ref().is_some_and(|t| t.1), "a refusal is told as one");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// A window with a short text laid out.
    fn laid_out(name: &str, text: &str) -> (App, PathBuf) {
        let home = home(name);
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        typed(&mut app, text);
        let asked = Asked {
            home: home.clone(),
            source: Source::Text { text: app.text(), format: app.format },
            sheet: app.choices.sheet.clone(),
            overrides: app.choices.overrides.clone(),
            style: app.choices.style.clone(),
            font: app.choices.font.clone(),
            from_zero: true,
        };
        let laid = work::lay(&asked);
        let _ = app.update(Message::Laid(app.run, Box::new(laid)));
        (app, home)
    }

    /// Lays out what the window has now, as its layout would.
    fn lay_again(app: &mut App) {
        let asked = Asked {
            home: app.home.clone(),
            source: Source::Text { text: app.text(), format: app.format },
            sheet: app.choices.sheet.clone(),
            overrides: app.choices.overrides.clone(),
            style: app.choices.style.clone(),
            font: app.choices.font.clone(),
            from_zero: true,
        };
        let laid = work::lay(&asked);
        let _ = app.update(Message::Laid(app.run, Box::new(laid)));
    }

    #[test]
    fn several_chosen_pictures_go_into_the_text_in_their_order() {
        let home = home("chosen-pictures");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        app.format = Format::Markdown;
        typed(&mut app, "Опыт");
        let _ = app.update(Message::Choose(Wanted::Pictures));
        assert!(app.choosing);
        let _ = app.update(Message::Choose(Wanted::File));
        let _ = app.update(Message::Chosen(Wanted::Pictures, Ok(Vec::new())));
        assert!(!app.choosing && app.text() == "Опыт", "a closed dialog changes nothing");
        let kept = vec![Ok("a.png".to_owned()), Err("b.gif: broken".to_owned()), Ok("c.svg".to_owned())];
        let _ = app.update(Message::PicturesKept(kept));
        assert_eq!(app.text(), "Опыт\n\n![](a.png){detail=finest}\n\n![](c.svg)");
        assert!(app.figure.is_none(), "several are only told");
        assert!(app.toast.as_ref().is_some_and(|t| t.0 == "b.gif: broken" && t.1), "{:?}", app.toast);
        let _ = app.update(Message::PicturesKept(vec![Ok("d.png".to_owned())]));
        assert!(app.figure.is_some(), "one opens its settings");
        let _ = app.update(Message::Chosen(Wanted::Font, Err("no dialog".to_owned())));
        assert!(app.toast.as_ref().is_some_and(|t| t.0 == "no dialog"));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_newer_release_is_told_and_a_failed_check_only_when_it_was_asked_for() {
        let (home, alone) = (home("releases"), home("releases-picture"));
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        assert!(app.checks_updates(), "on unless it was turned off");
        let offline = || Err(CheckError { code: "update_offline", message: "no network".to_owned() });
        let _ = app.update(Message::Checked(offline(), false));
        assert!(app.toast.is_none(), "being offline is not worth a word by itself");
        let _ = app.update(Message::CheckUpdate);
        assert!(app.updates.checking());
        let _ = app.update(Message::Checked(offline(), true));
        assert!(app.toast.as_ref().is_some_and(|t| t.0.starts_with("Нет связи с GitHub") && t.1), "{:?}", app.toast);
        assert!(app.updates.news().is_none());
        let page = "https://github.com/xinitkey/VecScribe/releases/tag/v99.0.0".to_owned();
        let _ = app.update(Message::Checked(Ok(Release { version: "99.0.0".to_owned(), page: page.clone() }), false));
        assert_eq!((app.updates.news().map(|r| r.version.as_str()), app.updates.page()), (Some("99.0.0"), page.as_str()));
        let _ = app.update(Message::HideNews);
        assert!(app.updates.news().is_none() && app.updates.newer().is_some());
        let _ = app.update(Message::AutoCheck(false));
        assert!(!app.checks_updates() && !kept::choices(&home).check_updates, "kept as the page keeps it");
        // a window that takes a picture of itself asks nobody
        let start = Start { picture: Some(alone.join("p.png")), ..Start::default() };
        assert!(!App::with_home(alone.clone(), start).0.checks_updates());
        let _ = std::fs::remove_dir_all(&home);
        let _ = std::fs::remove_dir_all(&alone);
    }

    #[test]
    fn what_is_read_on_a_picture_or_a_photo_goes_into_the_text() {
        let home = home("read");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        typed(&mut app, "Кот\n![](a.png)\nПёс");
        let _ = app.update(Message::OpenFigure(1));
        let _ = app.update(Message::Figure(figures::Msg::Read));
        assert!(app.figure.as_ref().is_some_and(|f| f.reading), "it says it reads");
        let _ = app.update(Message::PictureRead(1, Ok("Прочитано\n".to_owned())));
        assert!(app.figure.is_none());
        assert_eq!(app.text(), "Кот\n\nПрочитано\n\nПёс");
        // a photo opened on its own: its text takes the place of the one typed, which is kept among the notes
        let _ = app.update(Message::TextRead("a.jpg".to_owned(), Ok("Строка с фото".to_owned())));
        assert_eq!((app.text().as_str(), app.format), ("Строка с фото", Format::Plain));
        let refused = work::Refusal { code: "text_none".to_owned(), values: serde_json::Map::new(), message: String::new() };
        let _ = app.update(Message::TextRead("a.jpg".to_owned(), Err(refused)));
        assert!(app.toast.as_ref().is_some_and(|t| t.0 == "На фото не найдено текста" && t.1), "{:?}", app.toast);
        // what is read on a photo arrives after another file was opened: that file stays
        let data = Arc::new(b"x".to_vec());
        app.file = Some(OpenFile::new("b.pdf".to_owned(), data));
        let _ = app.update(Message::TextRead("a.jpg".to_owned(), Ok("Поздно".to_owned())));
        assert!(app.file.is_some() && app.text() == "Строка с фото");
        let _ = std::fs::remove_dir_all(&home);
    }

    const TO: Address = Address { url: "https://example.org/v1", operator: ("Пример", "Example") };

    #[test]
    fn the_terms_are_accepted_once_before_the_tour() {
        let home = home("terms");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        assert_eq!((app.question, app.welcome), (Some(Question::Terms), true));
        let _ = app.update(Message::Legal(legal::Msg::SetLang(Lang::En)));
        assert_eq!(app.lang, Lang::En);
        let _ = app.update(Message::Legal(legal::Msg::Open(Paper::Terms)));
        assert_eq!(app.paper, Some(Paper::Terms));
        let _ = app.update(Message::Legal(legal::Msg::Close));
        assert!(app.paper.is_none() && app.question.is_some(), "read is not yet accepted");
        let _ = app.update(Message::Legal(legal::Msg::Accept));
        // without an address for them nothing is asked about statistics
        assert_eq!((app.question, app.stats_allowed, app.welcome), (None, None, true));
        assert_eq!(App::with_home(home.clone(), Start::default()).0.question, None);
        // a program that has an address asks about them alone
        let with = || Start { stats: Some(TO), ..Start::default() };
        let (mut app, _) = App::with_home(home.clone(), with());
        assert_eq!(app.question, Some(Question::Stats));
        let _ = app.update(Message::Legal(legal::Msg::Stats(false)));
        assert_eq!((app.question, app.stats_allowed), (None, Some(false)));
        let (again, _) = App::with_home(home.clone(), with());
        assert_eq!((again.question, again.stats_allowed), (None, Some(false)), "a no is not asked about again");
        // what is run by itself has nobody to ask
        let alone = home.join("alone");
        let start = Start { calibrate: Some(("demo".to_owned(), "panel".to_owned())), ..with() };
        assert_eq!(App::with_home(alone, start).0.question, None);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn sheets_are_counted_only_after_a_yes_and_on_a_real_plotter() {
        let (mut app, home) = laid_out("counted", "Кот и пёс.");
        let counts = home.join("usage.json");
        let write = |app: &mut App, label: &str| {
            app.written_from = Some(app.made_from());
            app.count_sheet(label);
        };
        write(&mut app, "sheet 1");
        assert!(!counts.exists(), "there is no address");
        app.stats = Some(TO);
        write(&mut app, "sheet 1");
        assert!(!counts.exists(), "nobody was asked");
        let _ = app.update(Message::Legal(legal::Msg::Stats(true)));
        app.plotter_status.simulated = true;
        write(&mut app, "sheet 1");
        assert!(!counts.exists(), "the simulated plotter writes nothing");
        app.plotter_status.simulated = false;
        write(&mut app, "sheet 1 part");
        write(&mut app, "outline");
        assert!(!counts.exists(), "only whole sheets are sheets");
        write(&mut app, "sheet 1");
        let data = Arc::new(Vec::new());
        app.file = Some(OpenFile::new("a.jpg".to_owned(), data));
        write(&mut app, "sheet 2");
        let told = Usage::new(&home).next(stats::today(), &system::Place::default());
        assert_eq!(told["sheets"], serde_json::json!({"photo": 1, "text": 1}));
        // a change of mind takes back what was counted
        let _ = app.update(Message::Legal(legal::Msg::Stats(false)));
        assert!(!counts.exists());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn an_error_of_the_last_start_is_told_of_until_it_is_answered() {
        let home = home("crashed");
        let said = r#"{"version": "0.1.0", "place": "crates/app/src/work.rs:7:9", "words": "gone"}"#;
        std::fs::write(home.join("crash.json"), said).expect("written");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        assert!(app.crash.is_some());
        let _ = app.update(Message::ReportReady("macOS 15.1 (aarch64)".to_owned()));
        let report = app.report.as_ref().expect("the report").text();
        assert!(report.contains("crates/app/src/work.rs:7:9") && report.contains("macOS 15.1"), "{report}");
        let _ = app.update(Message::Report(report::Msg::Close));
        assert!(app.report.is_none() && app.crash.is_some(), "closed without being sent");
        let _ = app.update(Message::ForgetCrash);
        assert!(app.crash.is_none() && App::with_home(home.clone(), Start::default()).0.crash.is_none());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_tour_is_offered_once_and_its_sample_takes_the_place_of_the_text() {
        let home = home("tour");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        assert!(app.welcome, "the first start offers the tour");
        let _ = app.update(Message::StartTour);
        assert!(!app.welcome);
        assert_eq!(app.tour.as_ref().map(Tour::target), Some(Target::Connect));
        typed(&mut app, "Мой текст");
        // without a plotter the lessons are skipped as far as the text
        while app.tour.as_ref().is_some_and(|t| t.target() != Target::Text) {
            let _ = app.update(Message::Tour(tour::Msg::Next));
        }
        let _ = app.update(Message::Tour(tour::Msg::Extra));
        assert_eq!(app.text(), Lang::Ru.t("tSampleText"));
        assert_eq!(app.format, Format::Markdown);
        let _ = app.update(Message::Tour(tour::Msg::Close));
        assert!(app.tour.is_none());
        let (again, _) = App::with_home(home.clone(), Start::default());
        assert!(!again.welcome, "a tour taken is not offered again");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn what_is_done_to_a_frame_on_the_sheet_goes_into_the_text() {
        const TABLE: &str = "| а | б |\n|---|---|\n| 1 | 2 |";
        let (mut app, home) = laid_out("frames", &format!("Кот и пёс.\n\n{TABLE}"));
        let table = app.sheet.frame(0).cloned().expect("the table has a frame");
        assert_eq!((table.kind, table.lines.clone()), (vecscribe_layout::ElementKind::Table, Some(2..5)));
        // made narrower by its grip: the text says how wide it is
        let narrower = frames::Size { width: table.width - 20.0, ..frames::Size::of(&table) };
        let _ = app.update(Message::Chose(Chose::Stretched(0, narrower)));
        assert!(app.text().contains("<!-- table:"), "{}", app.text());
        assert!(app.text().starts_with("Кот и пёс."));
        // while the text is not the one on the sheet nothing is done to it
        let stretched = app.text();
        let _ = app.update(Message::Chose(Chose::Remove(0)));
        assert_eq!(app.text(), stretched, "the sheet is of another text");
        let _ = app.update(Message::Undo);
        assert_eq!(app.text(), format!("Кот и пёс.\n\n{TABLE}"), "one undo takes it back");
        let _ = app.update(Message::Chose(Chose::Remove(0)));
        assert_eq!(app.text().trim_end(), "Кот и пёс.");
        // a double click on a written word chooses it in the text
        lay_again(&mut app);
        let word = app.laid.as_ref().and_then(|l| l.words.iter().find(|w| w.text.contains("пёс")).cloned()).expect("a word");
        let (x, y) = ((word.x + word.width / 2.0) as f32, (word.y - 2.0) as f32);
        let _ = app.update(Message::Chose(Chose::Word(x, y)));
        assert_eq!(shown(&app), "Кот и «пёс».\n");
        let _ = std::fs::remove_dir_all(&home);
    }

    const DRAWING: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
        <path d="M1 1H39V19H1Z" fill="none" stroke="black"/></svg>"#;

    #[test]
    fn a_picture_dragged_on_the_sheet_says_its_place_in_the_text() {
        let home = home("free");
        std::fs::create_dir_all(home.join("pictures")).expect("a folder");
        std::fs::write(home.join("pictures/plan.svg"), DRAWING).expect("written");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        app.format = Format::Markdown;
        typed(&mut app, "Опыт первый.\n\n![Схема](plan.svg){width=40 align=right}\n\nВывод из опыта.");
        lay_again(&mut app);
        let before = app.text();
        let f = app.sheet.frame(0).cloned().expect("the picture has a frame");
        assert!(!f.free);
        let put = frames::Size { place: Some((70.0, 120.0)), ..frames::Size::of(&f) };
        let _ = app.update(Message::Chose(Chose::Stretched(0, put)));
        assert!(app.text().contains("![Схема](plan.svg){width=40 x=70 y=120 sheet=1}"), "{}", app.text());
        lay_again(&mut app);
        let f = app.sheet.frame(0).cloned().expect("it still has");
        assert!(f.free && (f.x, f.y) == (70.0, 120.0), "{f:?}");
        // its dialog knows the place, and gives the picture back to the text
        let _ = app.update(Message::Chose(Chose::Open(0)));
        assert!(app.figure.is_some());
        let _ = app.update(Message::Figure(figures::Msg::Align(Choice::new("left".to_owned(), String::new()))));
        let _ = app.update(Message::Figure(figures::Msg::Save));
        assert!(app.text().contains("![Схема](plan.svg){width=40 align=left}"), "{}", app.text());
        let _ = app.update(Message::Undo);
        let _ = app.update(Message::Undo);
        assert_eq!(app.text(), before, "each of them is one step back");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_drawing_opened_alone_is_dragged_and_the_next_one_stands_in_the_middle() {
        let home = home("free-alone");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        let turned = Choice::new("1".to_owned(), String::new());
        let _ = app.update(Message::Opened(opened::Set::Scale(turned)));
        opened(&mut app, "a.svg", DRAWING);
        let f = app.sheet.frame(0).cloned().expect("a frame to hold it by");
        assert_eq!((f.kind, f.free, f.lines.clone()), (vecscribe_layout::ElementKind::Drawing, false, None));
        let put = frames::Size { place: Some((12.0, 34.0)), ..frames::Size::of(&f) };
        let _ = app.update(Message::Chose(Chose::Stretched(0, put)));
        assert_eq!(app.file.as_ref().and_then(|f| f.place), Some((12.0, 34.0)));
        opened(&mut app, "b.svg", DRAWING);
        assert_eq!(app.file.as_ref().and_then(|f| f.place), None);
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn a_part_of_the_sheet_is_chosen_with_a_box_and_written_alone() {
        let (mut app, home) = laid_out("part", "Первая строка листа.\n\nВторая строка, совсем другая.");
        let sheet: Vec<work::Stroke> = app.laid.as_ref().expect("laid").sheets[0].iter().map(work::to_mm).collect();
        let whole = app.writing().expect("a sheet");
        assert!(matches!(whole.strokes(), Cow::Borrowed(_)));
        assert_eq!((whole.label.as_str(), whole.strokes().len()), ("sheet 1", sheet.len()));
        let _ = app.update(Message::Part);
        assert!(app.sheet.choosing);
        // a box around the upper half of what is written
        let (top, bottom) = sheet.iter().flatten().fold((f32::MAX, f32::MIN), |(t, b), p| (t.min(p.y), b.max(p.y)));
        let b = [0.0, top - 1.0, 500.0, (top + bottom) / 2.0];
        let _ = app.update(Message::Chose(Chose::Moved(b)));
        let _ = app.update(Message::Chose(Chose::Done));
        assert!(!app.sheet.choosing);
        assert_eq!(app.part_box(), Some(b));
        let part = app.writing().expect("a part");
        let inside = sheet.iter().filter(|s| sheet::is_inside(s, b)).count();
        assert_eq!((part.label.as_str(), part.strokes().len()), ("sheet 1 part", inside));
        assert!(0 < inside && inside < sheet.len(), "{inside} of {}", sheet.len());
        // «Весь лист» goes back to the whole
        let _ = app.update(Message::Part);
        assert_eq!((app.part_box(), app.sheet.choosing), (None, false));
        // a box with nothing in it chooses nothing
        let _ = app.update(Message::Part);
        let _ = app.update(Message::Chose(Chose::Moved([0.0, 250.0, 1.0, 251.0])));
        let _ = app.update(Message::Chose(Chose::Done));
        assert_eq!((app.part_box(), app.sheet.choosing), (None, false));
        assert_eq!(app.writing().expect("a sheet").label, "sheet 1");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_editor_offers_writing_only_after_setup_and_never_after_a_stop() {
        let (mut app, home) = laid_out("readiness", "На листе");
        let plotter = Arc::clone(&app.plotter);
        assert!(!app.ready_to_write());
        plotter.connect("mock", 115_200, false).expect("connected");
        let _ = app.update(Message::PlotterTick);
        assert!(!app.ready_to_write(), "the zero is missing");
        plotter.command(Command::Zero).expect("zero");
        let _ = app.update(Message::PlotterTick);
        assert!(app.ready_to_write());
        plotter.emergency_stop().expect("stopped");
        let _ = app.update(Message::PlotterTick);
        assert!(!app.ready_to_write());
        plotter.disconnect().expect("disconnected");
        let _ = std::fs::remove_dir_all(&home);
    }

    /// Where the ring is once it has got there, mm of the sheet.
    fn ring(app: &App) -> Option<(f32, f32)> {
        app.sheet.pen_at(Instant::now() + Duration::from_secs(5)).map(|p| (p.x, p.y))
    }

    #[test]
    fn a_ring_shows_where_the_pen_is_on_the_sheet() {
        let (mut app, home) = laid_out("ring", "Где перо?");
        let p = Arc::clone(&app.plotter);
        assert_eq!(ring(&app), None);
        p.connect("demo", 115_200, false).expect("connected");
        let _ = app.update(Message::PlotterTick);
        assert_eq!(ring(&app), None, "not before the zero is set");
        p.command(Command::Zero).expect("zero");
        let (width, height) = app.sheet.size();
        let mut wait_for = |what: &str, x: f32, y: f32| {
            let deadline = Instant::now() + Duration::from_secs(20);
            loop {
                let _ = app.update(Message::PlotterTick);
                let at = ring(&app);
                if at.is_some_and(|(a, b)| (a - x).abs() < 0.02 && (b - y).abs() < 0.02) {
                    return;
                }
                assert!(Instant::now() < deadline, "{what}: {at:?}, not {x}, {y}");
                std::thread::sleep(Duration::from_millis(20));
            }
        };
        let corner = p.profile().axes.corner;
        let (x, y) = (if corner.is_right() { width } else { 0.0 }, if corner.is_bottom() { height } else { 0.0 });
        wait_for("the corner of the zero", x, y);
        // into the sheet from whichever corner, as it is seen
        let (across, dx) = if corner.is_right() { (Direction::Left, -10.0) } else { (Direction::Right, 10.0) };
        let (along, dy) = if corner.is_bottom() { (Direction::Up, -20.0) } else { (Direction::Down, 20.0) };
        p.command(Command::JogPage { direction: across, distance: 10.0 }).expect("a jog");
        wait_for("across", x + dx, y);
        p.command(Command::JogPage { direction: along, distance: 20.0 }).expect("a jog");
        wait_for("along", x + dx, y + dy);
        p.disconnect().expect("let go");
        let _ = app.update(Message::PlotterTick);
        assert_eq!(ring(&app), None, "not without a plotter");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_sheet_follows_the_pen_and_who_changes_the_text_sees_the_new_version() {
        let (mut app, home) = laid_out("follow", "Пишет плоттер, а окно смотрит.");
        let p = Arc::clone(&app.plotter);
        p.connect("demo", 115_200, false).expect("connected");
        p.command(Command::Zero).expect("zero");
        let writing = app.writing().expect("a sheet");
        let strokes = writing.strokes();
        p.draw_sheet(&strokes, writing.width, writing.height, &writing.label).expect("writing");
        let _ = app.update(Message::PlotterTick);
        let job = app.plotter_status.job.clone();
        assert!(job.running());
        assert_eq!(app.following, Some(job.drawn));
        assert_eq!(app.ink.as_ref().map(|(id, s)| (*id, s.len())), Some((job.id, strokes.len())));
        assert!(app.look_note().is_none());
        assert!(ring(&app).is_some(), "the ring is on the sheet that is written");
        p.pause(); // a paused job still has the sheet, and it waits for the test
        // a new version of the text: the window shows it and says so
        typed(&mut app, " Ещё.");
        let (mut again, _) = laid_out("follow-new", &app.text());
        let laid = again.laid.take().expect("laid");
        let _ = app.update(Message::Laid(app.run, Box::new(Ok(laid))));
        assert!(!app.look_job);
        assert_eq!(app.following, None);
        assert_eq!(ring(&app), None, "the pen is not on the new version");
        assert_eq!(app.look_note().map(|(said, _)| said), Some(app.lang.t("lookNew")));
        let _ = app.update(Message::LookOther);
        assert!(app.look_job && app.following.is_some());
        assert!(ring(&app).is_some());
        app.page = 1; // another sheet than the one that is written
        assert_eq!(app.pen_on_sheet(), None);
        app.page = 0;
        p.cancel();
        let deadline = Instant::now() + Duration::from_secs(20);
        while p.drawing() && Instant::now() < deadline {
            std::thread::sleep(Duration::from_millis(20));
        }
        let _ = app.update(Message::PlotterTick);
        assert_eq!(app.following, None);
        assert!(app.look_note().is_none());
        let _ = p.disconnect();
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn times_are_written_as_on_the_page() {
        assert_eq!(
            (clock(0.0), clock(65.4), clock(3599.6), clock(3723.0), clock(-3.0)),
            ("0:00".to_owned(), "1:05".to_owned(), "1:00:00".to_owned(), "1:02:03".to_owned(), "0:00".to_owned())
        );
    }

    #[test]
    fn a_whole_sheet_done_turns_to_the_next_and_asks_for_it() {
        let text = (0..40).map(|i| format!("Абзац {i}: сила тока прямо пропорциональна напряжению.")).collect::<Vec<_>>();
        let (mut app, home) = laid_out("next", &text.join("\n\n"));
        let n = app.laid.as_ref().map_or(0, |l| l.sheets.len());
        assert!(n > 1);
        let done = |label: &str| JobStatus { state: "done", label: label.to_owned(), elapsed: 65.0, ..JobStatus::default() };
        app.plotter_status.job = done("sheet 1");
        let _ = app.job_ended();
        assert_eq!(app.page, 1);
        let asking = app.asking.take().expect("asked");
        assert_eq!(asking.question, format!("Лист 1 готов\n\nСмените лист: следующий 2 из {n}"));
        assert_eq!((asking.yes.as_str(), asking.no.as_str()), ("Лист на месте, писать", "Позже"));
        assert!(matches!(*asking.then, Message::WriteSheet));
        assert_eq!(app.toast.as_ref().map(|t| t.0.as_str()), Some("Готово за 1:05"));
        // the outline, a part, another sheet or the last one: no question
        for label in ["outline", "sheet 1", "sheet 2 part"] {
            app.plotter_status.job = done(label);
            let _ = app.job_ended();
            assert!(app.asking.is_none() && app.page == 1, "{label}");
        }
        app.plotter_status.job = JobStatus { state: "failed", error: Some("error:33".to_owned()), ..done("sheet 2") };
        let _ = app.job_ended();
        assert_eq!((app.page, app.toast.as_ref().map(|t| (t.0.as_str(), t.1))), (1, Some(("Ошибка: error:33", true))));
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_title_tells_the_progress_and_a_sheet_done_while_away() {
        let home = home("title");
        let (mut app, _) = App::with_home(home.clone(), Start::default());
        assert_eq!(app.title(), "VecScribe");
        let job = |state: &'static str| JobStatus {
            state,
            label: "sheet 1".to_owned(),
            drawn: 37,
            strokes: 100,
            sent: 5,
            total: 10,
            ..JobStatus::default()
        };
        app.plotter_status.job = job("running");
        assert_eq!(app.title(), "37% · VecScribe");
        app.plotter_status.job = job("held");
        assert_eq!(app.title(), "Пауза · VecScribe");
        let _ = app.update(Message::Unseen);
        app.plotter_status.job = job("done");
        let _ = app.job_ended();
        assert_eq!(app.title(), "Готово · VecScribe");
        let _ = app.update(Message::Seen);
        assert_eq!(app.title(), "VecScribe");
        app.plotter_status.job = job("done"); // looked at while it ended: nothing to tell later
        let _ = app.job_ended();
        assert_eq!(app.title(), "VecScribe");
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn scales_are_written_as_on_the_page() {
        assert_eq!(ratio(2.5), "2.5:1");
        assert_eq!(ratio(0.25), "1:4");
        assert_eq!(ratio(1.0), "1:1");
    }

    #[test]
    fn a_problem_is_told_in_its_words() {
        let r = Refusal { code: "no such code".to_owned(), values: serde_json::Map::new(), message: "in English".to_owned() };
        assert_eq!(explain(Lang::Ru, &r), "in English");
        let r = Refusal { code: "unsafe".to_owned(), ..r };
        assert_eq!(explain(Lang::Ru, &r), "Проверка не пропустила движение, плоттер стоит: in English");
        assert_eq!(
            Lang::Ru.tf("jobRunning", &job_values(&JobStatus { sent: 65, total: 200, ..JobStatus::default() })),
            "32 % · 0:00 из ≈0:00"
        );
    }
}
