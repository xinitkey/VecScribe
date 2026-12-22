//! «Мои конспекты» (`web/notes.js`): texts kept by name, each with its earlier versions, in the files of the Python
//! version. The open note is written together with the draft; a text about to be replaced is kept first.

use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

use iced::Alignment::Center;
use iced::Element;
use iced::Length::Fill;
use iced::widget::{Space, column, container, rich_text, row, span, text, text_input};
use vecscribe_store::notes::{self, Found, NoteError, NoteStore, Place, Save, Snippet, Summary, Version, VersionSummary};
use vecscribe_text::Format;

use crate::i18n::Lang;
use crate::kept;
use crate::look::{self, Look};
use crate::reach::button;

/// A text shorter than this, in characters, is not worth a note of its own.
const MIN_KEPT: usize = 20;
/// The field with the words looked for.
pub const SEARCH: &str = "notes search";

/// What the window shows of the notes, while it is open.
#[derive(Debug, Default)]
pub struct Dialog {
    search: String,
    notes: Vec<Summary>,
    /// The notes with the words looked for; none when there are no words, or until they are found the first time.
    found: Option<Vec<Found>>,
    trash: Vec<Summary>,
    trash_open: bool,
    versions: Vec<VersionSummary>,
    /// The version shown beside the list.
    chosen: Option<Version>,
    /// The note whose name is a field, and the field.
    renaming: Option<(String, String)>,
}

impl Dialog {
    /// What was found in the text of a note, as it is written there.
    fn place_in(&self, id: &str) -> Option<String> {
        let place = self.found.as_ref()?.iter().find(|f| f.summary.id == id)?.snippet.as_ref()?;
        place.matches.first().map(|r| place.text[r.clone()].to_owned())
    }
}

/// The note that is open, if any, and the dialog of all of them.
pub struct Notebook {
    store: NoteStore,
    /// The open note.
    id: Option<String>,
    /// Its title as the store has it.
    title: String,
    /// What the name field says.
    pub field: String,
    /// The revision last read or written, so that the store can tell a write that missed another window's.
    rev: Option<i64>,
    /// The text and format last written to it.
    saved: Option<(String, Format)>,
    /// A failure to write it was told already.
    failed: bool,
    pub dialog: Option<Dialog>,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// The name field is typed in; `NameNow` names the note after it.
    Name(String),
    NameNow,
    New,
    Open,
    Close,
    Search(String),
    /// What was found, and the words it was looked for with.
    Found(String, Vec<Found>),
    OpenNote(String),
    Rename(String),
    RenameField(String),
    RenameDone,
    Copy(String),
    Delete(String),
    Restore(String),
    /// Put back from the trash by the button of the toast.
    Undo(String),
    ToggleTrash,
    ShowVersion(i64),
    TakeVersion,
}

/// What the window does after a step of the notebook.
#[derive(Debug, Clone)]
pub enum Effect {
    /// Puts a text in the editor.
    Text(String, Format),
    /// A word for a while: its words, whether it is bad news.
    Tell(String, bool),
    /// A word with a button that puts the note back.
    Deleted(String, String),
    /// Looks for the notes with these words, aside from the window: [`look_for`].
    Search(String),
    /// Shows where this stands in the text that was put in the editor.
    Find(String),
}

fn store_format(format: Format) -> notes::Format {
    notes::Format::named(Some(kept::format_name(format)))
}

fn text_format(format: notes::Format) -> Format {
    if format == notes::Format::Plain { Format::Plain } else { Format::Markdown }
}

/// The title of a note, or the word for one without.
fn title_of(lang: Lang, title: &str) -> String {
    if title.is_empty() { lang.t("noteUnnamed") } else { title.to_owned() }
}

/// Why the notes refused, in the words of the page where it has them.
fn reason(lang: Lang, e: &NoteError) -> String {
    let key = format!("e.{}", e.code());
    let said = lang.t(&key);
    if said == key { e.to_string() } else { said }
}

/// The notes with all these words, which are looked for in every file.
pub fn look_for(folder: PathBuf, query: String) -> Msg {
    let found = NoteStore::new(folder).search(&query, Place::Notes);
    Msg::Found(query, found)
}

/// The text a found note is shown with: the words looked for stand out.
fn shown_place<'a>(place: &'a Snippet, look: Look) -> Element<'a, Msg> {
    let mut spans = Vec::new();
    let accent = look.theme().palette().primary;
    let mut at = 0;
    for r in &place.matches {
        spans.push(span(&place.text[at..r.start]));
        spans.push(span(&place.text[r.clone()]).font(look::BOLD).color(accent));
        at = r.end;
    }
    spans.push(span(&place.text[at..]));
    rich_text::<(), _, _, _>(spans).size(12).into()
}

impl Notebook {
    /// The notes in `home`, with the note the draft belongs to open.
    pub fn new(home: &Path, draft_note: &serde_json::Value) -> Self {
        let mut notebook = Self {
            store: NoteStore::new(home.join("notes")),
            id: None,
            title: String::new(),
            field: String::new(),
            rev: None,
            saved: None,
            failed: false,
            dialog: None,
        };
        // the draft's text is newer than the note's: it is written into it with the next draft
        if let Some(id) = draft_note.as_str().filter(|id| !id.is_empty())
            && let Ok(note) = notebook.store.get(id)
        {
            notebook.attach(&note.summary, &note.text);
        }
        notebook
    }

    fn attach(&mut self, summary: &Summary, text: &str) {
        self.id = Some(summary.id.clone());
        self.rev = Some(summary.rev);
        self.title.clone_from(&summary.title);
        self.field = if summary.custom { summary.title.clone() } else { String::new() };
        self.saved = Some((text.to_owned(), text_format(summary.format)));
        self.failed = false;
    }

    fn detach(&mut self) {
        self.id = None;
        self.rev = None;
        self.saved = None;
        self.title.clear();
        self.field.clear();
    }

    /// The open note, as the draft names it: empty for none.
    pub fn open_id(&self) -> &str {
        self.id.as_deref().unwrap_or_default()
    }

    /// What the open note is called, by hand or by its first words; empty when none is open or it has none.
    pub fn name(&self) -> String {
        if self.field.trim().is_empty() { self.title.clone() } else { self.field.trim().to_owned() }
    }

    /// The title of the open note for the name field when it is not typed in: the first words of an unnamed one.
    pub fn placeholder(&self, lang: Lang) -> String {
        if self.id.is_some() && !self.title.is_empty() && self.field.is_empty() {
            self.title.clone()
        } else {
            lang.t("noteUnnamed")
        }
    }

    /// The text goes into the open note, as a version too when asked.
    fn write(&mut self, text: &str, format: Format, snapshot: bool) -> Result<(), NoteError> {
        let Some(id) = self.id.clone() else { return Ok(()) };
        if !snapshot && self.saved.as_ref().is_some_and(|(t, f)| t == text && *f == format) {
            return Ok(());
        }
        let asked = Save { title: None, snapshot, seen: self.rev };
        let saved = self.store.save(Some(&id), text, store_format(format), asked)?;
        self.rev = Some(saved.rev);
        self.title = saved.title;
        self.saved = Some((text.to_owned(), format));
        self.failed = false;
        Ok(())
    }

    /// With the draft: a failure is told once, and the draft goes on.
    pub fn keep(&mut self, lang: Lang, text: &str, format: Format) -> Vec<Effect> {
        match self.write(text, format, false) {
            Ok(()) => Vec::new(),
            Err(NoteError::NoNote) => {
                self.detach();
                vec![Effect::Tell(lang.t("noteGone"), true)]
            }
            Err(e) if !self.failed => {
                self.failed = true;
                vec![Effect::Tell(lang.tf("noteFailed", &[("reason", reason(lang, &e))]), true)]
            }
            Err(_) => Vec::new(),
        }
    }

    /// Before the whole text is replaced: a version of the open note, or a note of its own when the text belongs to
    /// none and is long enough.
    ///
    /// # Errors
    ///
    /// In words, when the text could not be kept: then it must not be replaced.
    pub fn keep_text(&mut self, lang: Lang, text: &str, format: Format, snapshot: bool) -> Result<Vec<Effect>, String> {
        let kept = vec![Effect::Tell(lang.t("noteKept"), false)];
        if self.id.is_some() {
            self.write(text, format, snapshot).map_err(|e| reason(lang, &e))?;
            return Ok(if snapshot && !text.trim().is_empty() { kept } else { Vec::new() });
        }
        if text.trim().chars().count() < MIN_KEPT {
            return Ok(Vec::new());
        }
        self.store.save(None, text, store_format(format), Save::default()).map_err(|e| reason(lang, &e))?;
        Ok(kept)
    }

    /// The name field asks for a name: a new note when none is open, or a new name for the open one.
    fn take_name(&mut self, text: &str, format: Format) -> Result<(), NoteError> {
        let title = self.field.trim().to_owned();
        match self.id.clone() {
            None if title.is_empty() => Ok(()),
            None => {
                let asked = Save { title: Some(title), ..Save::default() };
                let made = self.store.save(None, text, store_format(format), asked)?;
                self.attach(&made, text);
                Ok(())
            }
            Some(id) if title != self.title => {
                let renamed = self.store.rename(&id, &title)?;
                self.title = renamed.title;
                Ok(())
            }
            Some(_) => Ok(()),
        }
    }

    fn refresh(&mut self) {
        let Some(dialog) = &mut self.dialog else { return };
        dialog.notes = self.store.list(Place::Notes);
        dialog.trash = self.store.list(Place::Trash);
        dialog.versions = self.id.as_deref().and_then(|id| self.store.versions(id).ok()).unwrap_or_default();
        let keep = dialog.chosen.as_ref().map(|v| v.n).filter(|n| dialog.versions.iter().any(|v| v.n == *n));
        let show = keep.or_else(|| dialog.versions.first().map(|v| v.n));
        dialog.chosen = match (show, self.id.as_deref()) {
            (Some(n), Some(id)) => self.store.version(id, n).ok(),
            _ => None,
        };
    }

    /// A step of the notebook, with the text of the editor as it is.
    pub fn update(&mut self, msg: Msg, lang: Lang, text: &str, format: Format) -> Vec<Effect> {
        // what was found is looked for again when the notes are others now
        let others =
            matches!(msg, Msg::Search(_) | Msg::RenameDone | Msg::Copy(_) | Msg::Delete(_) | Msg::Restore(_) | Msg::Undo(_));
        let mut effects = self.step(msg, lang, text, format);
        if let Some(d) = self.dialog.as_mut().filter(|_| others) {
            if d.search.trim().is_empty() {
                d.found = None;
            } else {
                effects.push(Effect::Search(d.search.clone()));
            }
        }
        effects
    }

    fn step(&mut self, msg: Msg, lang: Lang, text: &str, format: Format) -> Vec<Effect> {
        let told = |e: &NoteError| vec![Effect::Tell(reason(lang, e), true)];
        match msg {
            Msg::Name(field) => self.field = field,
            Msg::NameNow => {
                if let Err(e) = self.take_name(text, format) {
                    return told(&e);
                }
            }
            Msg::New => match self.keep_text(lang, text, format, false) {
                Ok(mut effects) => {
                    self.detach();
                    effects.push(Effect::Text(String::new(), format));
                    return effects;
                }
                Err(why) => return vec![Effect::Tell(why, true)],
            },
            Msg::Open => {
                let mut effects = self.keep(lang, text, format);
                self.dialog = Some(Dialog::default());
                self.refresh();
                effects.retain(|e| matches!(e, Effect::Tell(..)));
                return effects;
            }
            Msg::Close => self.dialog = None,
            Msg::Search(search) => {
                if let Some(d) = &mut self.dialog {
                    d.search = search;
                }
            }
            Msg::Found(query, found) => {
                // the words may be others by now
                if let Some(d) = self.dialog.as_mut().filter(|d| d.search == query) {
                    d.found = Some(found);
                }
            }
            Msg::OpenNote(id) => {
                let place = self.dialog.take().and_then(|d| d.place_in(&id)).map(Effect::Find);
                if self.id.as_deref() == Some(id.as_str()) {
                    return place.into_iter().collect();
                }
                let mut effects = match self.keep_text(lang, text, format, false) {
                    Ok(effects) => effects,
                    Err(why) => return vec![Effect::Tell(why, true)],
                };
                match self.store.get(&id) {
                    Ok(note) => {
                        self.attach(&note.summary, &note.text);
                        effects.push(Effect::Text(note.text, text_format(note.summary.format)));
                        effects.extend(place);
                    }
                    Err(e) => effects.extend(told(&e)),
                }
                return effects;
            }
            Msg::Rename(id) => {
                if let Some(d) = &mut self.dialog {
                    let custom = d.notes.iter().find(|n| n.id == id).filter(|n| n.custom).map(|n| n.title.clone());
                    d.renaming = Some((id, custom.unwrap_or_default()));
                }
            }
            Msg::RenameField(field) => {
                if let Some((_, f)) = self.dialog.as_mut().and_then(|d| d.renaming.as_mut()) {
                    *f = field;
                }
            }
            Msg::RenameDone => {
                let Some((id, field)) = self.dialog.as_mut().and_then(|d| d.renaming.take()) else { return Vec::new() };
                match self.store.rename(&id, field.trim()) {
                    Ok(renamed) if self.id.as_deref() == Some(id.as_str()) => {
                        self.field = if renamed.custom { renamed.title.clone() } else { String::new() };
                        self.title = renamed.title;
                    }
                    Ok(_) => {}
                    Err(e) => return told(&e),
                }
                self.refresh();
            }
            Msg::Copy(id) => {
                let effects = if self.id.as_deref() == Some(id.as_str()) { self.keep(lang, text, format) } else { Vec::new() };
                let title =
                    self.dialog.as_ref().and_then(|d| d.notes.iter().find(|n| n.id == id)).map(|n| title_of(lang, &n.title));
                let copy = title.map(|t| lang.tf("noteCopyOf", &[("title", t)]));
                if let Err(e) = self.store.duplicate(&id, copy.as_deref()) {
                    return told(&e);
                }
                self.refresh();
                return effects;
            }
            Msg::Delete(id) => {
                let mut effects =
                    if self.id.as_deref() == Some(id.as_str()) { self.keep(lang, text, format) } else { Vec::new() };
                let title =
                    self.dialog.as_ref().and_then(|d| d.notes.iter().find(|n| n.id == id)).map(|n| title_of(lang, &n.title));
                if let Err(e) = self.store.remove(&id) {
                    return told(&e);
                }
                if self.id.as_deref() == Some(id.as_str()) {
                    self.detach(); // its text stays in the editor
                }
                self.refresh();
                effects.push(Effect::Deleted(lang.tf("noteDeleted", &[("title", title.unwrap_or_default())]), id));
                return effects;
            }
            Msg::Restore(id) | Msg::Undo(id) => {
                if let Err(e) = self.store.restore(&id) {
                    return told(&e);
                }
                self.refresh();
            }
            Msg::ToggleTrash => {
                if let Some(d) = &mut self.dialog {
                    d.trash_open = !d.trash_open;
                }
            }
            Msg::ShowVersion(n) => {
                let version = self.id.as_deref().and_then(|id| self.store.version(id, n).ok());
                if let Some(d) = &mut self.dialog {
                    d.chosen = version;
                }
            }
            Msg::TakeVersion => {
                // the present text is kept as a version first, so that taking one back loses nothing
                let Some(version) = self.dialog.as_ref().and_then(|d| d.chosen.clone()) else { return Vec::new() };
                if let Err(e) = self.write(text, format, true) {
                    return told(&e);
                }
                let format = text_format(version.format);
                if let Err(e) = self.write(&version.text, format, false) {
                    return told(&e);
                }
                self.dialog = None;
                return vec![Effect::Text(version.text, format), Effect::Tell(lang.t("versionTaken"), false)];
            }
        }
        Vec::new()
    }

    /// The name field and its buttons, at the head of the text.
    /// The icon is left out where the panel is too narrow for it.
    pub fn head(&self, lang: Lang, look: Look, icon: Option<Element<'static, Msg>>) -> Element<'_, Msg> {
        let field = text_input(&self.placeholder(lang), &self.field)
            .on_input(Msg::Name)
            .on_submit(Msg::NameNow)
            .size(14)
            .padding([8, 10])
            .width(Fill)
            .style(look::input(look));
        let title = row![icon, text(lang.t("note")).size(17).font(look::BOLD)].spacing(7).align_y(Center);
        let new = button(text(format!("+ {}", lang.t("noteNew"))).size(13)).padding([6, 7]).style(look::link).on_press(Msg::New);
        let list = button(text(lang.t("notesTitle")).size(13)).padding([6, 7]).style(look::quiet(look)).on_press(Msg::Open);
        column![row![container(title).width(Fill), new, list].spacing(3).align_y(Center), field].spacing(10).into()
    }

    /// The dialog of all notes, when it is open.
    pub fn view(&self, lang: Lang, look: Look) -> Option<Element<'_, Msg>> {
        let d = self.dialog.as_ref()?;
        let soft = look.soft();
        let small = |label: String, msg: Msg| button(text(label).size(12)).padding([4, 9]).style(look::quiet(look)).on_press(msg);
        let now = seconds_now();
        let facts =
            |n: &Summary| format!("{} · {}", when(lang, n.changed, now), lang.tf("noteSize", &[("n", n.size.to_string())]));
        let shown: Vec<(&Summary, Option<&Snippet>)> = match &d.found {
            Some(found) => found.iter().map(|f| (&f.summary, f.snippet.as_ref())).collect(),
            None => d.notes.iter().map(|note| (note, None)).collect(),
        };
        let mut list = column![].spacing(4);
        for &(note, place) in &shown {
            let open = self.id.as_deref() == Some(note.id.as_str());
            let mut hint = facts(note);
            if open {
                hint = format!("{hint} · {}", lang.t("noteIsOpen"));
            }
            let name: Element<'_, Msg> = match &d.renaming {
                Some((id, field)) if *id == note.id => text_input(&title_of(lang, &note.title), field)
                    .on_input(Msg::RenameField)
                    .on_submit(Msg::RenameDone)
                    .size(14)
                    .padding([4, 6])
                    .style(look::input(look))
                    .into(),
                _ => button(
                    column![
                        text(title_of(lang, &note.title)).size(15),
                        place.map(|place| shown_place(place, look)),
                        text(hint).size(12).color(soft)
                    ]
                    .spacing(2),
                )
                .padding([4, 6])
                .width(Fill)
                .style(look::line(look, open))
                .on_press(Msg::OpenNote(note.id.clone()))
                .into(),
            };
            let rename = match &d.renaming {
                Some((id, _)) if *id == note.id => small(lang.own("Готово", "Done").to_owned(), Msg::RenameDone),
                _ => small(lang.t("noteRename"), Msg::Rename(note.id.clone())),
            };
            list = list.push(
                row![
                    container(name).width(Fill),
                    rename,
                    small(lang.t("noteCopy"), Msg::Copy(note.id.clone())),
                    small(lang.t("noteDelete"), Msg::Delete(note.id.clone())),
                ]
                .spacing(6)
                .align_y(Center),
            );
        }
        if shown.is_empty() {
            let key = if d.notes.is_empty() { "notesEmpty" } else { "notesNone" };
            list = list.push(text(lang.t(key)).size(13).color(soft));
        }
        let mut body = column![
            row![
                text(lang.t("notesTitle")).size(19).width(Fill),
                button(text(lang.t("close")).size(14)).padding([8, 16]).style(look::quiet(look)).on_press(Msg::Close),
            ]
            .align_y(Center),
            text_input(lang.own("Найти в названиях и текстах", "Find in titles and texts"), &d.search)
                .id(SEARCH)
                .on_input(Msg::Search)
                .style(look::input(look))
                .size(14)
                .padding(7),
            look::scrolled(container(list).padding(iced::Padding::ZERO.right(14)), look).height(iced::Length::Shrink),
        ]
        .spacing(14);
        if !d.trash.is_empty() {
            let arrow = if d.trash_open { "▾" } else { "▸" };
            let head = button(text(format!("{arrow} {} ({})", lang.t("notesDeleted"), d.trash.len())).size(13))
                .padding([4, 0])
                .style(look::plain)
                .on_press(Msg::ToggleTrash);
            let mut trash = column![head].spacing(4);
            if d.trash_open {
                trash = trash.push(text(lang.t("notesDeletedHint")).size(12).color(soft));
                let mut gone = column![].spacing(4).padding(iced::Padding::ZERO.right(14));
                for note in &d.trash {
                    gone = gone.push(
                        row![
                            column![text(title_of(lang, &note.title)).size(13), text(facts(note)).size(12).color(soft)]
                                .spacing(2)
                                .width(Fill),
                            small(lang.t("noteRestore"), Msg::Restore(note.id.clone())),
                        ]
                        .spacing(6)
                        .align_y(Center),
                    );
                }
                trash = trash.push(container(look::scrolled(gone, look)).max_height(150));
            }
            body = body.push(trash);
        }
        if self.id.is_some() {
            let mut versions = column![text(lang.t("versionsTitle")).size(15)].spacing(8);
            if d.versions.is_empty() {
                versions = versions.push(text(lang.t("versionsNone")).size(13).color(soft));
            } else {
                let mut times = column![].spacing(2);
                for v in &d.versions {
                    let chosen = d.chosen.as_ref().is_some_and(|c| c.n == v.n);
                    let label = format!("{} · {}", when(lang, v.at, now), lang.tf("noteSize", &[("n", v.size.to_string())]));
                    times = times.push(
                        button(text(label).size(12))
                            .padding([4, 8])
                            .width(Fill)
                            .style(look::line(look, chosen))
                            .on_press(Msg::ShowVersion(v.n)),
                    );
                }
                let shown_text = d.chosen.as_ref().map(|v| v.text.as_str()).unwrap_or_default();
                versions = versions.push(
                    row![
                        look::scrolled(times, look).width(220).height(180),
                        container(look::scrolled(text(shown_text).size(12), look).height(180))
                            .padding(8)
                            .width(Fill)
                            .style(look::panel(look)),
                    ]
                    .spacing(10),
                );
                versions = versions.push(row![
                    Space::new().width(Fill),
                    button(text(lang.t("versionTake")).size(13)).padding([7, 14]).style(look::main).on_press(Msg::TakeVersion)
                ]);
            }
            body = body.push(versions);
        }
        Some(container(body).padding(22).max_width(680).max_height(720).style(look::dialog(look)).into())
    }
}

pub fn seconds_now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0.0, |d| d.as_secs_f64())
}

/// The form of a Russian word for `n`: one, a few, many.
fn ru_plural(n: u64, forms: [&'static str; 3]) -> &'static str {
    match (n % 10, n % 100) {
        (1, r) if r != 11 => forms[0],
        (2..=4, r) if !(12..=14).contains(&r) => forms[1],
        _ => forms[2],
    }
}

/// "5 минут назад" for a moment, as `Intl.RelativeTimeFormat` with `numeric: "auto"`; a date from a week on.
pub fn when(lang: Lang, seconds: f64, now: f64) -> String {
    let diff = seconds - now;
    let past = diff.abs();
    let ago = diff < 0.0;
    if past < 45.0 {
        return lang.own("сейчас", "now").to_owned();
    }
    let units: [(f64, f64, [&str; 3], &str); 3] = [
        (3600.0, 60.0, ["минуту", "минуты", "минут"], "minute"),
        (86_400.0, 3600.0, ["час", "часа", "часов"], "hour"),
        (604_800.0, 86_400.0, ["день", "дня", "дней"], "day"),
    ];
    for (limit, size, ru, en) in units {
        if past < limit {
            let n = ((past / size).floor() as u64).max(1);
            if en == "day" && n <= 2 {
                return match (lang, ago, n) {
                    (Lang::Ru, true, 1) => "вчера",
                    (Lang::Ru, true, _) => "позавчера",
                    (Lang::Ru, false, 1) => "завтра",
                    (Lang::Ru, false, _) => "послезавтра",
                    (_, true, 1) => "yesterday",
                    (_, false, 1) => "tomorrow",
                    (_, true, _) => "2 days ago",
                    (_, false, _) => "in 2 days",
                }
                .to_owned();
            }
            return match (lang, ago) {
                (Lang::Ru, true) => format!("{n} {} назад", ru_plural(n, ru)),
                (Lang::Ru, false) => format!("через {n} {}", ru_plural(n, ru)),
                (_, true) => format!("{n} {en}{} ago", if n == 1 { "" } else { "s" }),
                (_, false) => format!("in {n} {en}{}", if n == 1 { "" } else { "s" }),
            };
        }
    }
    date(lang, seconds, now)
}

/// "5 декабря", "December 5", with the year when it is another one.
fn date(lang: Lang, seconds: f64, now: f64) -> String {
    let (year, month, day) = civil(seconds);
    let this_year = civil(now).0 == year;
    const RU: [&str; 12] =
        ["января", "февраля", "марта", "апреля", "мая", "июня", "июля", "августа", "сентября", "октября", "ноября", "декабря"];
    const EN: [&str; 12] = [
        "January",
        "February",
        "March",
        "April",
        "May",
        "June",
        "July",
        "August",
        "September",
        "October",
        "November",
        "December",
    ];
    let m = usize::try_from(month - 1).unwrap_or(0).min(11);
    match (lang, this_year) {
        (Lang::Ru, true) => format!("{day} {}", RU[m]),
        (Lang::Ru, false) => format!("{day} {} {year} г.", RU[m]),
        (_, true) => format!("{} {day}", EN[m]),
        (_, false) => format!("{} {day}, {year}", EN[m]),
    }
}

/// Year, month and day of a moment, in the local time of the computer as far as the system tells it; UTC otherwise.
fn civil(seconds: f64) -> (i64, i64, i64) {
    date_of((seconds + local_offset()).div_euclid(86_400.0) as i64)
}

/// Year, month and day by the clock of the person.
pub fn today() -> (i64, i64, i64) {
    civil(seconds_now())
}

/// Year, month and day of a day counted from 1970-01-01 (Howard Hinnant's `civil_from_days`).
pub fn date_of(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(month <= 2), month, day)
}

/// Seconds east of UTC, as `date +%z` tells them once; nought where there is no such command.
fn local_offset() -> f64 {
    static OFFSET: std::sync::OnceLock<f64> = std::sync::OnceLock::new();
    *OFFSET.get_or_init(|| {
        let said = std::process::Command::new("date").arg("+%z").output().ok().filter(|o| o.status.success());
        let zone = said.map(|o| String::from_utf8_lossy(&o.stdout).trim().to_owned()).unwrap_or_default();
        let (sign, digits) = match zone.as_bytes().first() {
            Some(b'-') => (-1.0, &zone[1..]),
            Some(b'+') => (1.0, &zone[1..]),
            _ => return 0.0,
        };
        let (hours, minutes) =
            (digits.get(..2).and_then(|h| h.parse::<f64>().ok()), digits.get(2..4).and_then(|m| m.parse::<f64>().ok()));
        match (hours, minutes) {
            (Some(h), Some(m)) => sign * (h * 3600.0 + m * 60.0),
            _ => 0.0,
        }
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn moments_are_told_as_a_person_would() {
        let now = 1_765_000_000.0;
        assert_eq!(when(Lang::Ru, now - 10.0, now), "сейчас");
        assert_eq!(when(Lang::Ru, now - 60.0, now), "1 минуту назад");
        assert_eq!(when(Lang::Ru, now - 5.0 * 60.0, now), "5 минут назад");
        assert_eq!(when(Lang::Ru, now - 22.0 * 60.0, now), "22 минуты назад");
        assert_eq!(when(Lang::Ru, now - 11.0 * 3600.0, now), "11 часов назад");
        assert_eq!(when(Lang::Ru, now - 86_400.0, now), "вчера");
        assert_eq!(when(Lang::Ru, now - 3.0 * 86_400.0, now), "3 дня назад");
        assert_eq!(when(Lang::En, now - 3600.0, now), "1 hour ago");
        assert_eq!(when(Lang::En, now - 86_400.0 * 2.0, now), "2 days ago");
        // 2025-12-06 05:46:40 UTC: the same day anywhere from UTC−5 to UTC+18
        if (-18_000.0..=64_800.0).contains(&local_offset()) {
            assert_eq!(when(Lang::Ru, now, now + 10.0 * 86_400.0), "6 декабря");
            assert_eq!(when(Lang::En, now, now + 400.0 * 86_400.0), "December 6, 2025");
        }
    }

    fn home() -> std::path::PathBuf {
        static N: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let n = N.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let home = std::env::temp_dir().join(format!("vecscribe-notebook-{}-{n}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        home
    }

    #[test]
    fn a_named_text_becomes_a_note_and_comes_back_with_its_versions() {
        let home = home();
        let mut book = Notebook::new(&home, &serde_json::Value::Null);
        let lang = Lang::Ru;
        book.update(Msg::Name("Физика".into()), lang, "Закон Ома", Format::Markdown);
        book.update(Msg::NameNow, lang, "Закон Ома", Format::Markdown);
        let id = book.open_id().to_owned();
        assert!(!id.is_empty());
        // the draft brings the text into it
        assert!(book.keep(lang, "Закон Ома: U = IR", Format::Markdown).is_empty());
        // a new note: the open one keeps its text, the editor is emptied
        let effects = book.update(Msg::New, lang, "Закон Ома: U = IR", Format::Markdown);
        assert!(matches!(effects.last(), Some(Effect::Text(t, _)) if t.is_empty()));
        assert_eq!(book.open_id(), "");
        // a long text that belongs to no note is kept as one before another is opened
        let long = "Второй закон Ньютона: F = ma, сила равна массе на ускорение.";
        let effects = book.update(Msg::OpenNote(id.clone()), lang, long, Format::Plain);
        assert!(matches!(&effects[..], [Effect::Tell(..), Effect::Text(t, Format::Markdown)] if t == "Закон Ома: U = IR"));
        assert_eq!(book.open_id(), id);
        assert_eq!(book.store.list(Place::Notes).len(), 2);
        // taking a version back keeps the present text among the versions
        book.update(Msg::Open, lang, "Закон Ома: U = IR", Format::Markdown);
        book.update(Msg::Close, lang, "Закон Ома: U = IR", Format::Markdown);
        book.write("Закон Ома: I = U/R", Format::Markdown, true).expect("written");
        book.update(Msg::Open, lang, "Закон Ома: I = U/R", Format::Markdown);
        let first = book.dialog.as_ref().and_then(|d| d.versions.last()).map(|v| v.n).expect("a version");
        book.update(Msg::ShowVersion(first), lang, "Закон Ома: I = U/R", Format::Markdown);
        let effects = book.update(Msg::TakeVersion, lang, "Закон Ома: I = U/R", Format::Markdown);
        assert!(matches!(&effects[0], Effect::Text(..)), "{effects:?}");
        // deleting the open note leaves its text, and the toast's button brings it back
        book.update(Msg::Open, lang, "x", Format::Markdown);
        let effects = book.update(Msg::Delete(id.clone()), lang, "x", Format::Markdown);
        assert!(matches!(effects.last(), Some(Effect::Deleted(_, back)) if *back == id));
        assert_eq!(book.open_id(), "");
        book.update(Msg::Undo(id.clone()), lang, "x", Format::Markdown);
        assert!(book.store.get(&id).is_ok());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn notes_are_found_by_their_text_and_opened_at_the_place() {
        let home = home();
        let store = NoteStore::new(home.join("notes"));
        let kept = |text: &str| store.save(None, text, notes::Format::Markdown, Save::default()).expect("made").id;
        let ohm = kept("Закон Ома\n\nСила тока равна напряжению, делённому на сопротивление.");
        let newton = kept("Законы Ньютона\n\nСила равна массе на ускорение.");
        let mut book = Notebook::new(&home, &serde_json::Value::Null);
        let lang = Lang::Ru;
        book.update(Msg::Open, lang, "", Format::Markdown);
        // every change of the words asks for a search, and an answer to other words is not taken
        let asked = book.update(Msg::Search("сопротив".into()), lang, "", Format::Markdown);
        let [Effect::Search(query)] = &asked[..] else { panic!("{asked:?}") };
        let found = look_for(home.join("notes"), query.clone());
        book.update(Msg::Search("сопротивление".into()), lang, "", Format::Markdown);
        book.update(found, lang, "", Format::Markdown);
        assert!(book.dialog.as_ref().is_some_and(|d| d.found.is_none()));
        book.update(look_for(home.join("notes"), "сопротивление".into()), lang, "", Format::Markdown);
        let shown: Vec<_> = book.dialog.iter().flat_map(|d| d.found.iter().flatten()).map(|f| f.summary.id.as_str()).collect();
        assert_eq!(shown, [ohm.as_str()]);
        let effects = book.update(Msg::OpenNote(ohm.clone()), lang, "", Format::Markdown);
        assert!(matches!(&effects[..], [Effect::Text(..), Effect::Find(words)] if words == "сопротивление"), "{effects:?}");
        // the open note is shown at the place as well
        book.update(Msg::Open, lang, "Закон Ома", Format::Markdown);
        book.update(Msg::Search("ток".into()), lang, "Закон Ома", Format::Markdown);
        store.save(Some(&ohm), "Закон Ома: ток", notes::Format::Markdown, Save::default()).expect("kept");
        book.update(look_for(home.join("notes"), "ток".into()), lang, "Закон Ома: ток", Format::Markdown);
        let effects = book.update(Msg::OpenNote(ohm), lang, "Закон Ома: ток", Format::Markdown);
        assert!(matches!(&effects[..], [Effect::Find(words)] if words == "ток"), "{effects:?}");
        // a note that is deleted among the found ones is looked for again; without words the whole list is back
        book.update(Msg::Open, lang, "", Format::Markdown);
        book.update(Msg::Search("сила".into()), lang, "", Format::Markdown);
        let effects = book.update(Msg::Delete(newton), lang, "", Format::Markdown);
        assert!(matches!(effects.last(), Some(Effect::Search(words)) if words == "сила"), "{effects:?}");
        assert!(book.update(Msg::Search(" ".into()), lang, "", Format::Markdown).is_empty());
        let _ = std::fs::remove_dir_all(&home);
    }

    #[test]
    fn the_draft_opens_its_note_and_a_gone_note_is_told_once() {
        let home = home();
        let store = NoteStore::new(home.join("notes"));
        let made = store.save(None, "текст", notes::Format::Markdown, Save::default()).expect("made");
        let mut book = Notebook::new(&home, &serde_json::Value::from(made.id.clone()));
        assert_eq!(book.open_id(), made.id);
        store.remove(&made.id).expect("removed");
        let effects = book.keep(Lang::En, "другой текст", Format::Markdown);
        assert!(matches!(&effects[..], [Effect::Tell(_, true)]));
        assert_eq!(book.open_id(), "");
        let _ = std::fs::remove_dir_all(&home);
    }
}
