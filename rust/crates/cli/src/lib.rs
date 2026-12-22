//! `cli.py`: VecScribe from a terminal or a script.
//!
//! - `write FILE|--text TEXT`: lay the note out and write it on the plotter, or with `--dry-run` save its G-code and
//!   a picture of what it draws, and with `--pdf` all its sheets as one PDF;
//! - `query`: what the plotter says of itself, without moving it;
//! - `profile`: the machine profile, `--set` to change it;
//! - `fonts`: the fonts, `--add` to trace a TTF or OTF one.
//!
//! The words and the numbers it prints are those of the Python program, so that scripts written for it go on working.

mod export;
mod preview;

use std::collections::HashSet;
use std::fmt::Display;
use std::io::{IsTerminal, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::mpsc::{RecvTimeoutError, channel};
use std::time::Duration;

use serde_json::{Map, Value};
use smol::stream::StreamExt as _;
use vecscribe_device::guardian;
use vecscribe_device::plotter::{Command, Plotter};
use vecscribe_drawings::{DrawingOptions, Lettering, is_drawing};
use vecscribe_fonts::{FontLibrary, FontOrigin, TECHNICAL_FONT};
use vecscribe_geometry::{Stroke, in_parallel};
use vecscribe_layout::{Part, Pens, SheetSpec};
use vecscribe_machine::geometry::Order;
use vecscribe_machine::pens::SheetPens;
use vecscribe_machine::plotting::{Program, make_program_with_pens, program_to_sheet};
use vecscribe_machine::profile::{MachineProfile, ProfileStore, home_dir};
use vecscribe_notes::{FileOptions, Note, NoteOptions, note_from_file, note_from_text, parse_page_list, pens_of};
use vecscribe_paper::{How, Ink, Ruling};
use vecscribe_photos::{PhotoOptions, Setting};
use vecscribe_text::Format;

pub use preview::render_sheet;

/// `println!` that goes on when nobody reads any more (`| head`): the files and the plotter matter more than the words.
macro_rules! say {
    ($($words:tt)*) => {{
        let _ = writeln!(std::io::stdout(), $($words)*);
    }};
}

/// `print!` of a line that is not ended yet, shown at once.
macro_rules! say_on {
    ($($words:tt)*) => {{
        let mut out = std::io::stdout();
        let _ = write!(out, $($words)*);
        let _ = out.flush();
    }};
}

/// The version, as the window and the Python program tell it.
const VERSION: &str = env!("CARGO_PKG_VERSION");

/// The settings of the hand; every other `--set` is one of the sheet.
const STYLE: [&str; 11] =
    ["x_height", "letter_gap", "word_gap", "slant", "indent", "jitter", "seed", "hyphenate", "variety", "joined", "natural"];

/// The licences of the program and of everything in it, as `tools/licences.py` gathers them.
pub const LICENCES: &str = include_str!("../../../packaging/THIRD-PARTY-LICENSES.txt");

/// How long a job gets to lift the pen and go home when the program ends.
const PATIENCE: Duration = Duration::from_secs(10);

const HELP: &str = "\
usage: vecscribe-cli COMMAND ...

Hand-written notes on a pen plotter.

commands:
  write     write a note (or --dry-run)
  query     read the plotter's status and settings; moves nothing
  profile   show or change the machine profile
  fonts     list fonts, or convert a TTF/OTF
  licenses  show the licences of VecScribe and of all it is made with

  --version show the version
  COMMAND --help tells more of a command";

const WRITE_HELP: &str = "\
usage: vecscribe-cli write (FILE | --text TEXT) [options]

  FILE                  .txt, .md, .docx, .pdf, .xlsx, .ods, .csv, a photo, .dxf or .svg
  --text TEXT           text to write (Markdown); \\n starts a new line
  --font ID             font id, see 'vecscribe-cli fonts'
  --sheet NAME          notebook (the default), notebook-dense, spiral-a5, spiral-a4, ruled, a4, a5, letter
  --set NAME=VALUE      sheet or style value, e.g. --set line_step=5 --set x_height=2.2
  --pages PAGES         PDF pages or sheets of a book to read, e.g. 1,3-5
  --trace               copy the look of a PDF page
  --photo NAME=VALUE    for a photo: mode=auto|pen|contours|lines|waves|hatch|shade, detail=coarse|normal|fine|finest,
                        dark=-50..50, size=10..100, rotate=0|90|180|270, fit=whole|fill|stretch
  --drawing NAME=VALUE  for a drawing (DXF, SVG; with this option also PDF): scale=0.5 (0: fit the sheet),
                        rotate=0|90|180|270, thick=true|false, lettering=technical|chosen
  --only N              write only this sheet (1-based)
  --pens PART=PEN,...   with --dry-run: other pens than pen 1, e.g. heading=2,formula=3; the g-code stops (M0) for each.
                        parts: text, heading, formula, table, picture; pens: 1 to 4
  --dry-run             no device: save the g-code and a picture of what it draws
  --pdf                 with --dry-run: also save all the sheets as one PDF, to print or to send
  --out DIR             directory for --dry-run files (vecscribe-out)
  --port PORT           COM3, /dev/cu.*, socket://host:7000, demo (default: the last used)

Ctrl+C while a sheet is written lifts the pen and returns home; a second one stops at once.";

const QUERY_HELP: &str = "\
usage: vecscribe-cli query [--port PORT]

Reads the plotter's status and settings; moves nothing.";

const PROFILE_HELP: &str = "\
usage: vecscribe-cli profile [--set PATH=VALUE ...]

Shows the machine profile; --set changes it first, e.g. --set pen.z_down=3.5";

const FONTS_HELP: &str = "\
usage: vecscribe-cli fonts [--add FILE [--name NAME]]

Lists the fonts; --add traces a TTF or OTF font first, --name names it.";

/// Why a command did not do what it was asked.
#[derive(Debug)]
enum Failure {
    /// The command line is wrong: exit code 2, as argparse.
    Usage(String),
    /// What was asked cannot be done: exit code 1.
    Plain(String),
    /// Ctrl+C a second time.
    Interrupted,
}

fn plain(e: impl Display) -> Failure {
    Failure::Plain(e.to_string())
}

/// Runs a command; the arguments are those after the program's name. Tells the exit code.
#[must_use]
pub fn run(args: &[String]) -> i32 {
    if args.first().is_some_and(|a| a == guardian::ROLE) {
        return guardian::stand_by(&args[1..]);
    }
    let home = home();
    vecscribe_pdfium::keep_in(home.join("lib"));
    run_at(&home, args)
}

/// [`run`] with the profile, the fonts and the pictures kept at `home`.
#[must_use]
pub fn run_at(home: &Path, args: &[String]) -> i32 {
    let Some(command) = args.first() else {
        eprintln!("{HELP}");
        return 2;
    };
    let rest = &args[1..];
    let done = match command.as_str() {
        "write" => write(home, rest),
        "query" => query(home, rest),
        "profile" => profile(home, rest),
        "fonts" => fonts(home, rest),
        "licenses" => {
            say!("{LICENCES}");
            Ok(0)
        }
        "--version" => {
            say!("vecscribe {VERSION}");
            Ok(0)
        }
        "-h" | "--help" | "help" => {
            say!("{HELP}");
            Ok(0)
        }
        other => Err(Failure::Usage(format!("unknown command {other:?}: write, query, profile, fonts or licenses"))),
    };
    let _ = std::io::stdout().flush();
    match done {
        Ok(code) => code,
        Err(Failure::Usage(message)) => {
            eprintln!("error: {message}");
            2
        }
        Err(Failure::Plain(message)) => {
            eprintln!("error: {message}");
            1
        }
        Err(Failure::Interrupted) => 130,
    }
}

/// The arguments of a command.
#[derive(Debug, Default)]
struct Given {
    /// Options with values, in the order given; an option given twice is there twice.
    values: Vec<(&'static str, String)>,
    flags: HashSet<&'static str>,
    positional: Vec<String>,
}

impl Given {
    /// The last value of an option.
    fn one(&self, name: &str) -> Option<&str> {
        self.values.iter().rev().find(|(n, _)| *n == name).map(|(_, v)| v.as_str())
    }

    /// Every value of an option.
    fn many(&self, name: &str) -> Vec<&str> {
        self.values.iter().filter(|(n, _)| *n == name).map(|(_, v)| v.as_str()).collect()
    }

    fn has(&self, name: &str) -> bool {
        self.flags.contains(name) || self.values.iter().any(|(n, _)| *n == name)
    }
}

/// The arguments by the options a command knows; none after `--help`, which has been answered.
fn parse(
    args: &[String],
    flags: &[&'static str],
    valued: &[&'static str],
    positional: usize,
    help: &str,
) -> Result<Option<Given>, Failure> {
    let mut given = Given::default();
    let mut rest = args.iter();
    while let Some(arg) = rest.next() {
        if arg == "-h" || arg == "--help" {
            say!("{help}");
            return Ok(None);
        }
        let Some(option) = arg.strip_prefix("--") else {
            if given.positional.len() == positional {
                return Err(Failure::Usage(format!("unrecognized argument: {arg}")));
            }
            given.positional.push(arg.clone());
            continue;
        };
        let (name, value) = match option.split_once('=') {
            Some((name, value)) => (name, Some(value.to_owned())),
            None => (option, None),
        };
        if let Some(&flag) = flags.iter().find(|&&f| f == name) {
            if value.is_some() {
                return Err(Failure::Usage(format!("--{flag} takes no value")));
            }
            given.flags.insert(flag);
        } else if let Some(&known) = valued.iter().find(|&&v| v == name) {
            let value = match value {
                Some(value) => value,
                None => rest.next().cloned().ok_or_else(|| Failure::Usage(format!("--{known} needs a value")))?,
            };
            given.values.push((known, value));
        } else {
            return Err(Failure::Usage(format!("unrecognized argument: {arg}")));
        }
    }
    Ok(Some(given))
}

/// `_parse`: JSON if it is JSON, else the text itself.
fn parsed(text: &str) -> Value {
    serde_json::from_str(text).unwrap_or_else(|_| Value::String(text.to_owned()))
}

/// `_pairs`: `NAME=VALUE` items by name.
fn pairs(items: &[&str]) -> Result<Map<String, Value>, Failure> {
    let mut out = Map::new();
    for item in items {
        let Some((name, value)) = item.split_once('=') else {
            return Err(Failure::Plain(format!("expected NAME=VALUE, got {item:?}")));
        };
        out.insert(name.trim().to_owned(), parsed(value.trim()));
    }
    Ok(out)
}

/// `PART=PEN` items, several in one option with commas between.
fn pens(items: &[&str]) -> Result<Pens, Failure> {
    let mut pens = Pens::default();
    for item in items.iter().flat_map(|all| all.split(',')) {
        let (part, pen) = item.split_once('=').unwrap_or((item, ""));
        let known = Part::named(part.trim()).zip(pen.trim().parse().ok());
        if !known.is_some_and(|(part, pen)| pens.give(part, pen)) {
            let parts = Part::ALL.map(Part::as_str).join(", ");
            return Err(Failure::Usage(format!("--pens {item:?}: expected PART=PEN, a part of {parts} and a pen from 1 to 4")));
        }
    }
    Ok(pens)
}

/// `_clock`: m:ss, or h:mm:ss.
fn clock(seconds: f64) -> String {
    let all = if seconds.is_finite() && seconds > 0.0 { seconds as u64 } else { 0 };
    let (h, m, s) = (all / 3600, all / 60 % 60, all % 60);
    if h > 0 { format!("{h}:{m:02}:{s:02}") } else { format!("{m}:{s:02}") }
}

/// Where the profile, the fonts and the pictures are, as the window finds them.
fn home() -> PathBuf {
    home_dir().unwrap_or_else(|| std::env::temp_dir().join("vecscribe"))
}

fn read(path: &str) -> Result<Vec<u8>, Failure> {
    std::fs::read(path).map_err(|e| Failure::Plain(format!("{path}: {e}")))
}

// -- write --------------------------------------------------------------------------------------------------- //

fn write(home: &Path, args: &[String]) -> Result<i32, Failure> {
    let valued = ["text", "font", "sheet", "set", "pages", "photo", "drawing", "only", "pens", "out", "port"];
    let Some(given) = parse(args, &["trace", "dry-run", "pdf"], &valued, 1, WRITE_HELP)? else { return Ok(0) };
    let (file, text) = (given.positional.first().map(String::as_str), given.one("text"));
    if file.is_some() == text.is_some() {
        return Err(Failure::Usage(
            if file.is_some() { "FILE and --text cannot go together" } else { "FILE or --text is needed" }.to_owned(),
        ));
    }
    if given.has("pdf") && !given.has("dry-run") {
        return Err(Failure::Usage("--pdf goes with --dry-run: without it the plotter writes".to_owned()));
    }
    let sheet = given.one("sheet").unwrap_or("notebook");
    if !SheetSpec::NAMES.contains(&sheet) {
        return Err(Failure::Usage(format!("--sheet {sheet:?}: choose from {}", SheetSpec::NAMES.join(", "))));
    }
    let only = match given.one("only") {
        None => None,
        Some(n) => Some(n.trim().parse::<i64>().map_err(|_| Failure::Usage(format!("--only {n:?} is not a number")))?),
    };
    let only = only.filter(|&n| n != 0); // as Python, which takes 0 for nothing
    let pens = pens(&given.many("pens"))?;
    if given.has("pens") && !given.has("dry-run") {
        return Err(Failure::Usage("--pens needs --dry-run".to_owned()));
    }
    let (mut style, mut overrides) = (Map::new(), Map::new());
    for (name, value) in pairs(&given.many("set"))? {
        if STYLE.contains(&name.as_str()) {
            style.insert(name, value)
        } else {
            overrides.insert(name, value)
        };
    }
    let note = match (file, text) {
        (Some(file), _) => note_of_file(home, file, sheet, &overrides, &style, &given)?,
        (None, Some(text)) => {
            let options = options(home, sheet, &overrides, &style, given.one("font"))?;
            note_from_text(&text.replace("\\n", "\n"), Format::Markdown, &options, &|name| kept_picture(home, name))
                .map_err(plain)?
        }
        (None, None) => unreachable!("one of them was given"),
    };
    if !note.missing.is_empty() {
        eprintln!("no letters for: {}", note.missing.join(" "));
    }
    for (what, n) in &note.left_out {
        eprintln!("not drawn: {n} {what}{}", if *n > 1 { "s" } else { "" });
    }
    for problem in &note.problems {
        eprintln!("not drawn: {}", problem.message);
    }
    let count = note.sheets.len();
    if let Some(n) = only
        && !(1..=count as i64).contains(&n)
    {
        return Err(Failure::Plain(format!("the note has {count} sheets")));
    }
    let chosen: Vec<usize> = match only {
        Some(n) => vec![n as usize],
        None => (1..=count).collect(),
    };
    let profile = ProfileStore::new(home.join("profile.json")).get().map_err(plain)?;
    let (width, height) = (note.spec.width, note.spec.height);
    // the sheets are made on all processors, and told of in their order up to the first that cannot be written
    let mut in_holder = None;
    let written: Vec<(&Vec<Stroke>, SheetPens, Option<u8>)> = chosen
        .iter()
        .map(|&n| {
            let (strokes, pens, before) = (&note.sheets[n - 1], pens_of(&note.parts[n - 1], &pens), in_holder);
            in_holder = pens.order(strokes, before).last().copied().or(before); // the next sheet finds this pen there
            (strokes, pens, before)
        })
        .collect();
    let made = in_parallel(chosen.len(), |i| {
        let (strokes, pens, in_holder) = &written[i];
        make_program_with_pens(strokes, pens, *in_holder, width, height, &profile, Order::Best)
    });
    let mut programs = Vec::with_capacity(chosen.len());
    for (&n, program) in chosen.iter().zip(made) {
        let program = program.map_err(plain)?;
        let report = program.report();
        let changes = match report.stops {
            0 => String::new(),
            1 => ", 1 pen change".to_owned(),
            stops => format!(", {stops} pen changes"),
        };
        say!("sheet {n}/{count}: {} strokes, {} lines, about {}{changes}", report.strokes, report.lines, clock(report.seconds));
        programs.push((n, &note.sheets[n - 1], program));
    }
    if given.has("dry-run") {
        let out = PathBuf::from(given.one("out").unwrap_or("vecscribe-out"));
        std::fs::create_dir_all(&out).map_err(|e| Failure::Plain(format!("{}: {e}", out.display())))?;
        let stem =
            file.and_then(|f| Path::new(f).file_stem()).map_or_else(|| "note".to_owned(), |s| s.to_string_lossy().into_owned());
        // not named as the file it is made from: that may be a PDF in the same folder
        let pdf = if given.has("pdf") {
            let written: Vec<&Program> = programs.iter().map(|(_, _, program)| program).collect();
            let path = out.join(format!("{stem}-sheets.pdf"));
            Some(export::Staged::new(path, &sheets_pdf(&written, &note.spec, &pens, &profile, &stem)?).map_err(plain)?)
        } else {
            None
        };
        let saved = in_parallel(programs.len(), |i| {
            let (n, _, program) = &programs[i];
            let (code, picture) = (out.join(format!("{stem}-{n}.gcode")), out.join(format!("{stem}-{n}.png")));
            // drawn from the program itself, so it shows what would be sent
            let ink = program_to_sheet(program.gcode(), width, height, &profile).map_err(plain)?;
            let strokes: Vec<Stroke> = ink.into_iter().map(|s| s.points).collect();
            let png = render_sheet(&strokes, &note.spec).map_err(Failure::Plain)?;
            export::save(&code, program.gcode().as_bytes(), &picture, &png).map_err(plain)?;
            Ok((code, picture))
        });
        for done in saved {
            let (code, picture) = done?;
            say!("  {}\n  {}", code.display(), picture.display());
        }
        if let Some(pdf) = pdf {
            say!("  {}", pdf.install().map_err(plain)?.display());
        }
        return Ok(0);
    }
    let sheets: Vec<(usize, &Vec<Stroke>)> = programs.iter().map(|(n, strokes, _)| (*n, *strokes)).collect();
    draw(home, given.one("port"), &sheets, (width, height))
}

/// The sheets of these programs as one PDF: what would be sent, on the paper of the sheet, in the colours of the pens.
fn sheets_pdf(
    programs: &[&Program],
    spec: &SheetSpec,
    pens: &Pens,
    profile: &MachineProfile,
    title: &str,
) -> Result<Vec<u8>, Failure> {
    // of every sheet, what each pen writes, in the order they are put in
    let traced = in_parallel(programs.len(), |i| {
        let mut written: Vec<(u8, Vec<Stroke>)> = Vec::new();
        for stroke in program_to_sheet(programs[i].gcode(), spec.width, spec.height, profile).map_err(plain)? {
            let pen = programs[i].pen_at(stroke.first);
            match written.last_mut().filter(|(of, _)| *of == pen) {
                Some((_, strokes)) => strokes.push(stroke.points),
                None => written.push((pen, vec![stroke.points])),
            }
        }
        Ok(written)
    });
    let written: Vec<Vec<(u8, Vec<Stroke>)>> = traced.into_iter().collect::<Result<_, Failure>>()?;
    let ruling = match spec.cell {
        0.0 => None,
        step if spec.name == "ruled" => Some(Ruling::Lines { step, y: spec.grid_y }),
        cell => Some(Ruling::Squares { cell, x: spec.grid_x, y: spec.grid_y }),
    };
    let sheets: Vec<_> = written
        .iter()
        .map(|written| vecscribe_paper::Sheet {
            width: spec.width,
            height: spec.height,
            ink: written.iter().map(|(pen, strokes)| Ink { strokes, colour: Some(pens.look(*pen).colour) }).collect(),
            ruling,
            margin: None,
        })
        .collect();
    Ok(vecscribe_paper::pdf(&sheets, &How { title, ..How::default() }))
}

/// The options of a note in this font, with the fonts and the profile kept at `home`.
fn options(
    home: &Path,
    sheet: &str,
    overrides: &Map<String, Value>,
    style: &Map<String, Value>,
    font: Option<&str>,
) -> Result<NoteOptions, Failure> {
    let library = FontLibrary::new(home.join("fonts"));
    let profile = ProfileStore::new(home.join("profile.json")).get().map_err(plain)?;
    let fonts = library.chain(font).map_err(plain)?;
    let technical = library.chain(Some(TECHNICAL_FONT)).map_err(plain)?;
    NoteOptions::build(sheet, overrides, style, fonts, &profile, technical).map_err(plain)
}

/// `Studio.note_file`: a document, a photo or a drawing; the pictures a text file mentions are looked for beside it.
fn note_of_file(
    home: &Path,
    file: &str,
    sheet: &str,
    overrides: &Map<String, Value>,
    style: &Map<String, Value>,
    given: &Given,
) -> Result<Note, Failure> {
    let data = read(file)?;
    let mut font = given.one("font");
    let drawing = if given.has("drawing") { Some(pairs(&given.many("drawing"))?) } else { None };
    let drawing = match drawing {
        Some(values) if is_drawing(file, true) => Some(DrawingOptions::build(&values).map_err(plain)?),
        None if is_drawing(file, false) => Some(DrawingOptions::build(&Map::new()).map_err(plain)?),
        _ => None,
    };
    if drawing.as_ref().is_some_and(|d| d.lettering == Lettering::Technical) {
        font = Some(TECHNICAL_FONT);
    }
    let photo: Vec<(String, Setting)> = pairs(&given.many("photo"))?
        .into_iter()
        .map(|(name, v)| {
            (name, v.as_f64().map_or_else(|| Setting::Text(v.as_str().unwrap_or_default().to_owned()), Setting::Number))
        })
        .collect();
    let asked = FileOptions {
        pages: parse_page_list(given.one("pages").unwrap_or_default()).map_err(plain)?,
        photo: PhotoOptions::build(&photo).map_err(plain)?,
        drawing,
        pictures: true,
        trace: given.has("trace"),
    };
    let options = options(home, sheet, overrides, style, font)?;
    let folder = std::fs::canonicalize(file).ok().and_then(|p| p.parent().map(Path::to_path_buf));
    note_from_file(&data, file, &options, &asked, &|name| folder.as_deref().and_then(|folder| beside(folder, name)))
        .map_err(plain)
}

/// `_beside`: a picture a text file mentions, in its folder or below.
fn beside(folder: &Path, name: &str) -> Option<Vec<u8>> {
    let path = std::fs::canonicalize(folder.join(name)).ok()?;
    (path.starts_with(folder) && path.is_file()).then(|| std::fs::read(&path).ok()).flatten()
}

/// A picture the program keeps, by the name a text mentions it by.
fn kept_picture(home: &Path, name: &str) -> Option<Vec<u8>> {
    let base = Path::new(name).file_name()?.to_str()?;
    (base == name).then(|| std::fs::read(home.join("pictures").join(base)).ok()).flatten()
}

// -- the plotter ----------------------------------------------------------------------------------------------- //

/// How often Ctrl+C was pressed since the watch began; without a watch, Ctrl+C ends the program as usual.
struct Interrupts(Arc<AtomicUsize>);

impl Interrupts {
    fn watch() -> Self {
        let count = Arc::new(AtomicUsize::new(0));
        if let Ok(mut signals) = async_signal::Signals::new([async_signal::Signal::Int]) {
            let seen = Arc::clone(&count);
            std::thread::spawn(move || {
                smol::block_on(async {
                    while signals.next().await.is_some() {
                        seen.fetch_add(1, Ordering::SeqCst);
                    }
                });
            });
        }
        Self(count)
    }

    fn count(&self) -> usize {
        self.0.load(Ordering::SeqCst)
    }
}

/// `_connect`: to the port asked for, else the last one used.
fn connect(plotter: &Plotter, port: Option<&str>, hold: bool) -> Result<(), Failure> {
    let link = plotter.profile().link.clone();
    let port = port.filter(|p| !p.is_empty()).unwrap_or(&link.port);
    if port.is_empty() {
        return Err(Failure::Plain("no port: use --port".to_owned()));
    }
    let baudrate = u32::try_from(link.baudrate).unwrap_or(115_200);
    plotter.connect(port, baudrate, hold).map_err(plain)
}

/// `_confirm`: yes in a terminal, or the command stops; Ctrl+C is a no.
fn confirm(question: &str, interrupts: &Interrupts) -> Result<(), Failure> {
    if !std::io::stdin().is_terminal() {
        return Err(Failure::Plain("confirmation needed: run this in a terminal".to_owned()));
    }
    say_on!("{question} [y/N] ");
    let before = interrupts.count();
    let (tell, answer) = channel();
    std::thread::spawn(move || {
        let mut line = String::new();
        let _ = std::io::stdin().read_line(&mut line);
        let _ = tell.send(line);
    });
    let stopped = || Failure::Plain("stopped".to_owned());
    loop {
        match answer.recv_timeout(Duration::from_millis(100)) {
            Ok(line) => {
                let yes = matches!(line.trim().to_lowercase().as_str(), "y" | "yes" | "д" | "да");
                return if yes { Ok(()) } else { Err(stopped()) };
            }
            Err(RecvTimeoutError::Timeout) if interrupts.count() > before => {
                say!();
                return Err(stopped());
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => return Err(stopped()),
        }
    }
}

/// `_draw`: the zero where the carriage is, then sheet after sheet, a new one put in between.
fn draw(home: &Path, port: Option<&str>, sheets: &[(usize, &Vec<Stroke>)], size: (f64, f64)) -> Result<i32, Failure> {
    let interrupts = Interrupts::watch();
    let plotter = Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json"))));
    if !cfg!(test)
        && let Ok(me) = std::env::current_exe()
    {
        plotter.leave_guard_to(me);
    }
    connect(&plotter, port, true)?;
    let drawn = (|| {
        confirm("Is the carriage parked at the sheet corner with the pen UP?", &interrupts)?;
        plotter.command(Command::Zero).map_err(plain)?;
        for (i, &(n, strokes)) in sheets.iter().enumerate() {
            if i > 0 {
                confirm(&format!("Put in the next sheet. Write sheet {n}?"), &interrupts)?;
            }
            if !draw_one(&plotter, strokes, size, &format!("sheet {n}"), &interrupts)? {
                return Ok(1);
            }
        }
        Ok(0)
    })();
    plotter.close(if matches!(drawn, Err(Failure::Interrupted)) { Duration::ZERO } else { PATIENCE });
    drawn
}

/// `_draw_one`: one sheet, its progress on one line; whether it was written to its end.
fn draw_one(
    plotter: &Plotter,
    strokes: &[Stroke],
    (w, h): (f64, f64),
    label: &str,
    interrupts: &Interrupts,
) -> Result<bool, Failure> {
    let before = interrupts.count();
    plotter.draw_sheet(strokes, w, h, label).map_err(plain)?;
    let mut cancelled = false;
    while plotter.drawing() {
        let pressed = interrupts.count() - before;
        if pressed >= 2 {
            say!("\nstopped");
            return Err(Failure::Interrupted);
        }
        if pressed == 1 && !cancelled {
            say!("\nstopping: lifting the pen and returning home...");
            plotter.cancel();
            cancelled = true;
        }
        if !cancelled {
            let job = plotter.status().job;
            say_on!("\r{label}: {}/{}  {}", job.sent, job.total, clock(job.elapsed));
        }
        std::thread::sleep(Duration::from_millis(if cancelled { 200 } else { 300 }));
    }
    let job = plotter.status().job;
    say!("\r{label}: {}, {}/{} in {}", job.state, job.sent, job.total, clock(job.elapsed));
    for problem in [&job.error, &job.warning].into_iter().flatten() {
        eprintln!("problem: {problem}");
    }
    Ok(job.state == "done")
}

// -- query, profile, fonts ----------------------------------------------------------------------------------------- //

fn query(home: &Path, args: &[String]) -> Result<i32, Failure> {
    let Some(given) = parse(args, &[], &["port"], 0, QUERY_HELP)? else { return Ok(0) };
    let plotter = Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json"))));
    connect(&plotter, given.one("port"), false)?;
    let (status, info) = (plotter.status(), plotter.info().unwrap_or_default());
    let _ = plotter.disconnect();
    let list = |v: Option<&Vec<f64>>| v.map_or_else(|| "None".to_owned(), |v| python_list(v));
    say!("firmware  {}", status.version);
    say!("bridge    {}", if info.bridge_rx.is_some() { "buffering" } else { "plain or none" });
    say!("state     {}", status.machine.state);
    say!("position  {}", list(status.machine.mpos.as_ref()));
    say!("G54       {}", list(info.offsets.get("G54")));
    let mut settings: Vec<(&u32, &f64)> = info.settings.iter().collect();
    settings.sort_by_key(|(k, _)| **k);
    say!("settings  {}", settings.iter().map(|(k, v)| format!("${k}={}", python_g(**v))).collect::<Vec<_>>().join(" "));
    let ready: Vec<String> = status.readiness.iter().map(|(k, v)| format!("{k}: {}", if *v { "yes" } else { "no" })).collect();
    say!("ready     {}", ready.join(", "));
    Ok(0)
}

fn profile(home: &Path, args: &[String]) -> Result<i32, Failure> {
    let Some(given) = parse(args, &[], &["set"], 0, PROFILE_HELP)? else { return Ok(0) };
    let store = ProfileStore::new(home.join("profile.json"));
    let mut patch = Map::new();
    for (path, value) in pairs(&given.many("set"))? {
        let names: Vec<&str> = path.split('.').collect();
        let (leaf, parents) = names.split_last().expect("split gives one part at least");
        let mut node = &mut patch;
        for name in parents {
            let next = node.entry((*name).to_owned()).or_insert_with(|| Value::Object(Map::new()));
            if !next.is_object() {
                *next = Value::Object(Map::new());
            }
            node = next.as_object_mut().expect("made an object above");
        }
        node.insert((*leaf).to_owned(), value);
    }
    if !patch.is_empty() {
        store.update(&Value::Object(patch)).map_err(plain)?;
    }
    let shown = store.get().map_err(plain)?.to_json();
    say!("{}", store.path().display());
    say!("{}", serde_json::to_string_pretty(&shown).map_err(plain)?);
    Ok(0)
}

fn fonts(home: &Path, args: &[String]) -> Result<i32, Failure> {
    let Some(given) = parse(args, &[], &["add", "name"], 0, FONTS_HELP)? else { return Ok(0) };
    let library = FontLibrary::new(home.join("fonts"));
    if let Some(file) = given.one("add") {
        let info = library.add_ttf(&read(file)?, file, given.one("name").unwrap_or_default(), "").map_err(plain)?;
        say!("added {}: {} letters", info.id, info.glyphs);
    }
    for f in library.list() {
        let yours = if f.origin == FontOrigin::Bundled { "" } else { "  (yours)" };
        say!("{:<20} {:>4} letters  {}{yours}", f.id, f.glyphs, f.name);
    }
    Ok(0)
}

/// A list of numbers as Python prints it: `[0.0, 1.5, -3.0]`.
fn python_list(v: &[f64]) -> String {
    format!("[{}]", v.iter().map(|x| format!("{x:?}")).collect::<Vec<_>>().join(", "))
}

/// `format(v, "g")`: six significant digits, without the zeros at the end.
fn python_g(v: f64) -> String {
    if !v.is_finite() {
        return if v.is_nan() {
            "nan".to_owned()
        } else if v > 0.0 {
            "inf".to_owned()
        } else {
            "-inf".to_owned()
        };
    }
    if v == 0.0 {
        return if v.is_sign_negative() { "-0".to_owned() } else { "0".to_owned() };
    }
    let trim = |s: String| if s.contains('.') { s.trim_end_matches('0').trim_end_matches('.').to_owned() } else { s };
    let scientific = format!("{v:.5e}");
    let (mantissa, exponent) = scientific.split_once('e').expect("{:e} has an exponent");
    let exponent: i32 = exponent.parse().expect("{:e} has a number for its exponent");
    if (-4..6).contains(&exponent) {
        trim(format!("{v:.*}", usize::try_from(5 - exponent).unwrap_or(0)))
    } else {
        format!("{}e{}{:02}", trim(mantissa.to_owned()), if exponent < 0 { '-' } else { '+' }, exponent.abs())
    }
}

#[cfg(test)]
mod tests;
