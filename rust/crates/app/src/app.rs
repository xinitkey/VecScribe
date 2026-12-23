//! The window: the note on the left, its sheet in the middle, the plotter on the right, as on the page.

use std::borrow::Cow;
use std::fmt;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicU64, Ordering};
use std::time::{Duration, Instant};

use iced::futures::channel::mpsc;
use iced::keyboard::Key;
use iced::keyboard::key::Named;
use iced::widget::{
    Space, canvas, center, container, opaque, pick_list, scrollable, stack, text, text_editor, text_input, tooltip,
};
use iced::{Center, Element, Event, Fill, Subscription, Task, Theme, event, keyboard, window};
use serde_json::Value;
use vecscribe_device::job::JobStatus;
use vecscribe_device::plotter::{Command, Plotter, PlotterError, PlotterStatus};
use vecscribe_device::ports::PortInfo;
use vecscribe_fonts::{DEFAULT_FONT, FontInfo, FontLibrary, FontOrigin};
use vecscribe_layout::SheetSpec;
use vecscribe_machine::geometry::Orientation;
use vecscribe_machine::pens::SheetPens;
use vecscribe_machine::profile::{Direction, MachineProfile, ProfileStore};
use vecscribe_text::Format;

use crate::backup;
use crate::calibration::{self, Calibration};
use crate::chooser::{self, Wanted};
use crate::crash::{self, Crash};
use crate::figures;
use crate::frames;
use crate::history::{History, Moment};
use crate::i18n::{self, Lang};
use crate::kept::{self, Choices, Draft};
use crate::keys::{self, Deed, Heard, Keys};
use crate::legal::{self, Paper, Question};
use crate::look::{self, Look};
use crate::marks::{self, Tool};
use crate::notebook::{self, Notebook};
use crate::opened;
use crate::own_hand;
use crate::pens;
use crate::pictures::PictureStore;
use crate::reach::{self, Taken, Way, button, checkbox};
use crate::report;
use crate::rest::{self, Rest};
use crate::samples;
use crate::seek::{self, Seek};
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

mod around;
mod desk;
mod edges;
mod editing;
mod laying;
mod plotting;
#[cfg(test)]
mod tests;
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

/// The size the window opens with.
pub const WINDOW: iced::Size = iced::Size::new(1280.0, 840.0);
/// What the system's own bars take of the height of the screen, about.
const BAR: f32 = 40.0;

pub(crate) use desk::SCALES;
use edges::Edge;
pub(crate) use edges::Panels;

/// Up or down a list of sizes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Turn {
    Up,
    Down,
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
    /// How big everything in the window is to be, in percent.
    SetScale(u32),
    /// The next bigger scale, or the next smaller one; none is the usual.
    ScaleBy(Option<Turn>),
    /// The window has opened, so big.
    Shown(window::Id, iced::Size),
    /// The size of the window as it is, and the scale it was measured at.
    Measured(iced::Size, f32),
    /// The keyboard goes on to the next thing to use, or back.
    Reach(Way),
    /// Escape: what can be closed without losing anything is closed.
    Leave,
    /// Escape that a field has taken for itself.
    LeaveField,
    /// Finding and replacing in the text.
    Seek(seek::Msg),
    /// A hot key was pressed.
    Key(Heard),
    OpenKeys,
    Backup(backup::Msg),
    /// The font from the person's handwriting.
    Hand(own_hand::Msg),
    /// That font is among the others now, or why not.
    HandAdded(Result<FontInfo, String>),
    Keys(keys::Msg),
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
    /// An edge is pulled till the thing has that size; none: as big as usual again.
    Pull(Edge, Option<f32>),
    /// The edge is let go.
    Pulled,
    /// Every panel as big as usual again.
    UsualSizes,
    /// The card on the blank sheet is closed till the program is started again.
    CloseBlank,
    /// The card on the blank sheet: shown or never.
    BlankCard(bool),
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
    Pens(pens::Msg),
    SavePdf,
    /// What was saved, and where.
    Saved(&'static str, Result<PathBuf, String>),
    Notes(notebook::Msg),
    /// A field of the sheet or of the hand.
    Tune(tuning::Msg),
}

/// Of what the facts are: the layout, its page, and the part of it.
type FactsKey = (u64, usize, Option<[f32; 4]>);

/// A sheet to write: strokes from its top left corner, its size in mm, and what the job is called.
struct Writing {
    sheets: Arc<work::Sheets>,
    parts: Arc<Vec<Vec<vecscribe_layout::Part>>>,
    pens: vecscribe_layout::Pens,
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

    /// Which pen writes each of [`Writing::strokes`].
    fn pens(&self) -> SheetPens {
        let parts = self.parts.get(self.page).map_or(&[][..], Vec::as_slice);
        match self.part {
            Some(b) => {
                let of = self.sheets[self.page].iter().zip(parts).filter(|(s, _)| sheet::selected(s, b)).map(|(_, part)| *part);
                vecscribe_notes::pens_of(&of.collect::<Vec<_>>(), &self.pens)
            }
            None => vecscribe_notes::pens_of(parts, &self.pens),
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
    /// The size of the window in points of the system.
    window: iced::Size,
    /// How many times bigger everything in it is now.
    scale: f32,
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
    /// What is looked for in the text, while its bar is open.
    seek: Option<Seek>,
    /// What was looked for when the bar was closed.
    sought_last: Seek,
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
    /// The card on the blank sheet was closed with its cross.
    blank_closed: bool,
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
    /// The hot keys, to see and to change.
    keys_dialog: Option<keys::Dialog>,
    /// The backup being saved or put back.
    backup: Option<backup::Dialog>,
    /// The letters of the person's handwriting; they stay while the dialog is closed.
    own_hand: Option<own_hand::Dialog>,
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
    ink: Option<(u64, Vec<work::Stroke>, SheetPens)>,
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
            layout: desk::Layout::new(WINDOW, &choices.panels),
            window: WINDOW,
            scale: 1.0,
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
            seek: None,
            sought_last: Seek::default(),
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
            blank_closed: false,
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
            keys_dialog: None,
            backup: None,
            own_hand: None,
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
        let _ = app.fit(); // the window is not there yet to be measured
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
            if let Some(change) = &job.change {
                return format!("{} · VecScribe", pens::asked(self.lang, change));
            }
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
            notebook::Effect::Search(query) => {
                let folder = self.home.join("notes");
                Task::perform(smol::unblock(move || notebook::look_for(folder, query)), Message::Notes)
            }
            notebook::Effect::Find(words) => {
                self.file = None;
                Task::batch([self.sought(seek::Msg::Open), self.sought(seek::Msg::What(words))])
            }
            notebook::Effect::Deleted(words, id) => {
                let task = self.tell_for(words, false, UNDO_FOR);
                self.toast_undo = Some((self.toasts, id));
                task
            }
        }
    }

    fn handle(&mut self, message: Message) -> Task<Message> {
        match message {
            Message::Resized(size) => return self.resized(size),
            Message::Shown(id, size) => return Task::batch([self.resized(size), onto_monitor(id, size)]),
            Message::Measured(size, scale) => return self.measured(size, scale),
            Message::SetScale(percent) => return self.set_scale(percent),
            Message::ScaleBy(turn) => return self.scale_by(turn),
            Message::Reach(way) => return reach::go(way),
            Message::Leave => return self.leave(),
            Message::LeaveField if self.seek.is_some() && !self.asks() => return self.sought(seek::Msg::Close),
            Message::LeaveField => {}
            Message::Seek(m) => return self.sought(m),
            Message::Key(Heard::Do(deed)) => return self.by_key(deed),
            Message::Key(Heard::Choose(msg)) | Message::Keys(msg) => self.keys_said(msg),
            Message::Backup(msg) => return self.backup_said(msg),
            Message::Hand(msg) => return self.hand_said(msg),
            Message::HandAdded(added) => return self.hand_added(added),
            Message::OpenKeys => self.keys_dialog = Some(keys::Dialog::default()),
            Message::Pull(edge, to) => self.pull(edge, to),
            Message::Pulled => self.keep_settings(),
            Message::UsualSizes => self.usual_sizes(),
            Message::CloseBlank => self.blank_closed = true,
            Message::BlankCard(on) => {
                self.choices.blank_card = on;
                self.blank_closed = false;
                self.keep_settings();
            }
            Message::StartWriting => {
                use iced::widget::operation::{RelativeOffset, focus, snap_to};
                return Task::batch([snap_to(TUNING, RelativeOffset::START), focus(EDITOR)]);
            }
            Message::TryDemo => {
                if !self.acting && !self.plotter_status.connected {
                    return self.tour_extra(tour::Extra::Demo);
                }
            }
            Message::Edited(action) => return self.edited(action),
            Message::Mark(tool) => return self.use_tool(tool),
            Message::MarkKey(key) => return self.mark_key(key),
            Message::Template(group, at) => return self.put_template(group, at),
            Message::OpenTable(which) => return self.open_table(which),
            Message::Table(msg) => return self.table_said(msg),
            Message::OpenFigure(at) => return self.open_figure(at),
            Message::Figure(msg) => return self.figure_said(msg),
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
            Message::FontAdded(added) => return self.font_added(added),
            Message::RemoveFont => return self.remove_font(),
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
            Message::Laid(run, laid) if run == self.run => return self.laid(run, *laid),
            Message::Laid(..) => {} // something newer is on its way
            Message::Facts(key, facts) if self.facts_key == Some(key) => self.facts = facts,
            Message::Facts(..) => {}
            Message::Totals(run, timed) if self.totals.is_some_and(|(of, _)| of == run) => {
                self.totals = Some((run, timed.as_ref().and_then(|t| t.total())));
                self.timed = timed;
            }
            Message::Totals(..) => {}
            Message::Pens(msg) => self.pens_said(msg),
            Message::SaveGcode => return self.save_gcode(),
            Message::SavePdf => return self.save_pdf(),
            Message::Notes(msg) => {
                let opens = matches!(msg, notebook::Msg::Open);
                let said = self.notebook.update(msg, self.lang, &self.text(), self.format);
                // a text that comes in is kept with the draft once it is there; anything else now, for the note's name
                if said.iter().any(|e| matches!(e, notebook::Effect::Text(..))) {
                    self.file = None;
                } else {
                    self.keep_draft();
                }
                self.effects.extend(said);
                if opens {
                    return iced::widget::operation::focus(notebook::SEARCH);
                }
            }
            Message::Saved(what, saved) => {
                let bad = saved.is_err();
                let said = if bad {
                    self.lang.own("{what} не сохранён: {why}", "{what} not saved: {why}")
                } else {
                    self.lang.own("{what} сохранён: {why}", "{what} saved: {why}")
                };
                let why = saved.map_or_else(|why| why, |path| path.display().to_string());
                return self.tell(i18n::fill(said.to_owned(), &[("what", what.to_owned()), ("why", why)]), bad);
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
                let photo = path.file_name().is_some_and(|name| figures::is_picture_file(&name.to_string_lossy()));
                if photo && self.own_hand.as_ref().is_some_and(|d| d.open) {
                    return self.hand_said(own_hand::Msg::Photos(vec![path]));
                }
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
            Message::Samples(msg) => return self.samples_said(msg),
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
            Message::EditFile => return self.edit_file(),
            Message::FileText(read) => match *read {
                Ok(read) => return self.put_text(read),
                Err(why) => self.told = Some(explain(self.lang, &why)),
            },
            Message::OpenSettings => self.settings = true,
            Message::CloseSettings => {
                self.settings = false;
                self.sleep_typed = None; // what was not a number of minutes is not kept
            }
            Message::SleepMinutes(typed) => return self.sleep_minutes(typed),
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
            Message::SetUnits(chosen) => return self.set_units(chosen),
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
            Message::PlotterTick => return self.plotter_tick(),
            Message::Ports(ports) => return self.ports_seen(ports),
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
                return self.act(move |p| p.draw_sheet_with_pens(&job.strokes(), &job.pens(), job.width, job.height, &job.label));
            }
            Message::Rest(said) => return self.rest_said(said),
            Message::Zoom(step) => self.sheet.zoom_by(step),
            Message::Chose(chose) => return self.chose(chose),
            Message::Quit if self.plotter_status.connected => return self.ask_to_quit(),
            Message::Quit | Message::QuitNow => {
                return window::latest().and_then(|id| Task::done(Message::CloseAsked(id)));
            }
            Message::Scribble => return self.ask_to_scribble(),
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
            Message::KeyedDue(due) => {
                if due == self.keyed.0
                    && let Some((n, size)) = self.keyed.1.take()
                {
                    return self.stretch(n, size);
                }
            }
            Message::Choose(wanted) => return self.choose(wanted),
            Message::Chosen(wanted, chosen) => return self.files_chosen(wanted, chosen),
            Message::PicturesKept(kept) => return self.pictures_kept(kept),
            Message::UpdateDue => {
                if self.checks_updates() && self.updates.due(Instant::now()) {
                    return self.check_releases(false);
                }
            }
            Message::CheckUpdate => return self.check_releases(true),
            Message::Checked(answer, asked) => return self.checked(answer, asked),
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
            Message::WhatIsSent => return self.what_is_sent(),
            Message::OpenReport => return Task::perform(smol::unblock(system::name), Message::ReportReady),
            Message::ReportReady(system) => return self.report_ready(&system),
            Message::Report(msg) => return self.report(msg),
            Message::ForgetCrash => self.forget_crash(),
            Message::PageOpened(Err(why)) => return self.tell(why, true),
            Message::PageOpened(Ok(())) => {}
            Message::HideNews => self.updates.hide(),
            Message::ReadText => return self.read_text(),
            Message::TextRead(name, read) => return self.text_read(&name, read),
            Message::PictureRead(at, read) => return self.picture_read(at, read),
            Message::StartTour => {
                self.welcome = false;
                self.tour = Some(Tour::start(&self.seen()));
            }
            Message::NoTour => self.end_tour(),
            Message::Tour(msg) => return self.tour_said(msg),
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
            Message::Done(result) => return self.acted(result),
            Message::OpenCalibration => {
                self.profile = self.plotter.profile();
                self.calibration = Some(Calibration::new(&self.profile, self.choices.units));
            }
            Message::Calibrate(msg) => return self.calibrate(msg),
            Message::CalDone(result) => return self.calibrated(result),
            Message::OpenWizard(stage) => return self.open_wizard(stage),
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
            Message::Tick => return self.picture_due(),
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

    pub fn subscription(&self) -> Subscription<Message> {
        if self.taking_picture {
            return window::close_requests().map(Message::CloseAsked);
        }
        let keys = event::listen_with(|event, status, _id| match event {
            Event::Keyboard(keyboard::Event::KeyPressed { key, modifiers, .. }) if status == event::Status::Ignored => {
                key_of_the_window(&key, modifiers)
            }
            Event::Keyboard(keyboard::Event::KeyPressed { key: Key::Named(Named::Escape), .. }) => Some(Message::LeaveField),
            _ => None,
        });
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
            Event::Window(window::Event::Opened { size, .. }) => Some(Message::Shown(id, size)),
            Event::Window(window::Event::Resized(size)) => Some(Message::Resized(size)),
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
            keys,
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

/// What a key does in the editor; `tools`: the text is Markdown, with the formatting bar above it.
fn editor_key(press: text_editor::KeyPress, tools: bool, keys: &Keys) -> Option<text_editor::Binding<Message>> {
    // the editor is asked about every key, whoever has the keyboard
    if !matches!(press.status, text_editor::Status::Focused { .. }) {
        return None;
    }
    let m = press.modifiers;
    let custom = |message| Some(text_editor::Binding::Custom(message));
    if let Some(tool) = keys.pressed(&press.key, press.physical_key, m).and_then(|deed| Some((deed, deed.tool()?))) {
        return match tool {
            _ if !tools => None,
            (Deed::Heading1, _) => custom(Message::MarkKey(MarkKey::Heading(1))),
            (Deed::Heading2, _) => custom(Message::MarkKey(MarkKey::Heading(2))),
            (_, tool) => custom(Message::Mark(tool)),
        };
    }
    let plain = !m.command() && !m.alt();
    match press.key {
        Key::Named(Named::Tab) => {
            (tools && plain).then(|| text_editor::Binding::Custom(Message::MarkKey(MarkKey::Tab(m.shift()))))
        }
        Key::Named(Named::Enter) if tools && plain && !m.shift() => custom(Message::MarkKey(MarkKey::Enter)),
        _ => text_editor::Binding::from_key_press(press),
    }
}

/// What a key means to the whole window when nothing in it has taken it.
fn key_of_the_window(key: &Key, modifiers: keyboard::Modifiers) -> Option<Message> {
    match key {
        Key::Named(Named::Tab) if (modifiers - keyboard::Modifiers::SHIFT).is_empty() => {
            Some(Message::Reach(if modifiers.shift() { Way::Back } else { Way::On }))
        }
        Key::Named(Named::Escape) if modifiers.is_empty() => Some(Message::Leave),
        _ => None,
    }
}

/// A window bigger than the screen has its buttons beyond the edge: such a one takes the whole screen instead.
fn onto_monitor(id: window::Id, size: iced::Size) -> Task<Message> {
    window::monitor_size(id).then(move |monitor| match monitor {
        Some(m) if size.width > m.width || size.height > m.height - BAR => window::maximize(id, true),
        _ => Task::none(),
    })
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
            // the reason comes in English, too, and the first of two values would be taken
            values.retain(|(key, _)| *key != "why");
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
        "motors" => lang.own(
            "Чтобы менять ручки посреди листа, моторы должны держать каретку. Нажмите «Держать моторы» в настройке плоттера",
            "To change pens in the middle of a sheet the motors must hold the carriage. Press “Keep the motors on” in the settings of the plotter",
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
