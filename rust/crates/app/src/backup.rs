//! «Резервная копия»: everything the person made saved in one file, and put back from it. The files themselves are written
//! and read by `vecscribe_backup`; here is what is told about them and asked.

use std::path::{Path, PathBuf};

use iced::Alignment::Center;
use iced::Element;
use iced::Length::Fill;
use iced::widget::{Space, column, container, row, text};
use vecscribe_backup::{self as backup, BackupError, Calibration, Machine, Report, Tally, Written};

use crate::i18n::{Lang, fill};
use crate::look::{self, Look};
use crate::notebook::{seconds_now, today, when};
use crate::reach::{button, checkbox};

/// How many lines of a list are told; of the others only their number.
const LINES: usize = 6;

/// What the window is doing with a backup.
#[derive(Debug)]
enum Stage {
    /// The disk is at work.
    Busy,
    Saved(PathBuf, Written),
    /// What is in a backup, before anything is changed.
    Looked(Report),
    Restored(Report),
    Failed(String),
}

/// The window of the backup.
#[derive(Debug)]
pub struct Dialog {
    /// The one to put back; none while one is saved.
    file: Option<PathBuf>,
    stage: Stage,
    /// The calibration of the backup is wanted instead of the one that is here.
    replace: bool,
}

#[derive(Debug, Clone)]
pub enum Msg {
    /// Everything goes into a new file among the downloads.
    Save,
    Saved(Result<(PathBuf, Written), BackupError>),
    /// This file is looked into.
    Look(PathBuf),
    Looked(Box<Result<Report, BackupError>>),
    Replace(bool),
    Restore,
    Restored(Box<Result<Report, BackupError>>),
    Close,
}

/// What goes on aside from the window.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Work {
    Save,
    Look(PathBuf),
    Restore(PathBuf, Calibration),
}

fn told_in(lang: Lang) -> backup::Lang {
    if lang == Lang::Ru { backup::Lang::Ru } else { backup::Lang::En }
}

impl Work {
    /// Does it, over the files in `home`; a new backup goes into `folder`.
    pub fn done(self, home: &Path, folder: &Path, lang: Lang) -> Msg {
        let lang = told_in(lang);
        match self {
            Self::Save => {
                let target = free_name(folder);
                Msg::Saved(backup::write(home, &target).map(|written| (target, written)))
            }
            Self::Look(file) => Msg::Looked(Box::new(backup::look(&file, home, lang, Calibration::IfMissing))),
            Self::Restore(file, calibration) => Msg::Restored(Box::new(backup::restore(&file, home, lang, calibration))),
        }
    }
}

/// A name that no file of the folder has: `VecScribe 2026-12-22.zip`.
fn free_name(folder: &Path) -> PathBuf {
    let (year, month, day) = today();
    let stem = format!("VecScribe {year}-{month:02}-{day:02}");
    let mut path = folder.join(format!("{stem}.zip"));
    let mut n = 2;
    while path.symlink_metadata().is_ok() {
        path = folder.join(format!("{stem} ({n}).zip"));
        n += 1;
    }
    path
}

/// Whether there is something to put back, the calibration left out.
fn brings(report: &Report) -> bool {
    let news = |t: &Tally| !t.new.is_empty() || !t.different.is_empty();
    [&report.notes, &report.trash, &report.pictures, &report.fonts].into_iter().any(news)
        || !report.preferences.is_empty()
        || matches!(report.draft, backup::Draft::New | backup::Draft::Note(_))
        || report.machine == Machine::New
}

impl Dialog {
    /// The dialog for the first thing asked of it: [`Msg::Save`] or [`Msg::Look`].
    pub fn new() -> Self {
        Self { file: None, stage: Stage::Busy, replace: false }
    }

    /// Whether files are being read or written: the dialog stays, and the window writes none of them meanwhile.
    pub fn busy(&self) -> bool {
        matches!(self.stage, Stage::Busy)
    }

    /// What is to be done next, if anything.
    pub fn update(&mut self, msg: Msg, lang: Lang) -> Option<Work> {
        let failed = |e: BackupError| Stage::Failed(e.words(told_in(lang)));
        match msg {
            Msg::Save => {
                self.stage = Stage::Busy;
                return Some(Work::Save);
            }
            Msg::Look(file) => {
                *self = Self { file: Some(file.clone()), ..Self::new() };
                return Some(Work::Look(file));
            }
            Msg::Restore => {
                let file = self.file.clone().filter(|_| matches!(self.stage, Stage::Looked(_)))?;
                self.stage = Stage::Busy;
                let calibration = if self.replace { Calibration::Replace } else { Calibration::IfMissing };
                return Some(Work::Restore(file, calibration));
            }
            Msg::Saved(done) => self.stage = done.map_or_else(failed, |(path, written)| Stage::Saved(path, written)),
            Msg::Looked(done) => self.stage = done.map_or_else(failed, Stage::Looked),
            Msg::Restored(done) => self.stage = done.map_or_else(failed, Stage::Restored),
            Msg::Replace(on) => self.replace = on,
            Msg::Close => {}
        }
        None
    }

    /// `connected`: a plotter is, whose calibration must not change under it.
    pub fn view(&self, lang: Lang, look: Look, connected: bool) -> Element<'_, Msg> {
        let soft = look.soft();
        let title = match (&self.stage, &self.file) {
            (Stage::Saved(..), _) => lang.own("Копия сохранена", "The backup is saved"),
            (Stage::Restored(_), _) => lang.own("Вернулось из копии", "Put back from the backup"),
            (_, None) => lang.own("Резервная копия", "Backup"),
            (_, Some(_)) => lang.own("Вернуть из копии", "Put back from a backup"),
        };
        let mut body = column![text(title).size(19)].spacing(14);
        let mut wanted = None;
        match &self.stage {
            Stage::Busy => body = body.push(text(lang.own("Подождите немного…", "One moment…")).size(14)),
            Stage::Failed(why) => body = body.push(text(why).size(14).color(look.bad())),
            Stage::Saved(path, written) => {
                body = body.push(text(path.display().to_string()).size(14).font(look::BOLD)).push(facts(
                    lang,
                    look,
                    saved(lang, written),
                ));
                body = body.push(text(lang.own(
                    "Перенесите файл на другой диск, флешку или в облако: рядом с программой он не поможет, если сломается компьютер. Пароля на нём нет, тексты в нём может прочитать любой.",
                    "Move the file to another disk, a stick or a cloud: next to the program it is of no help when the computer breaks. It has no password, anybody can read the texts in it.",
                )).size(13).color(soft));
                body = names(
                    body,
                    lang,
                    look,
                    lang.own("Не вошли, потому что повреждены", "Left out, as they are damaged"),
                    &written.left_out,
                );
            }
            Stage::Looked(report) => {
                let made = report.made as f64;
                let of = if report.made == 0 { String::new() } else { when(lang, made, seconds_now()) };
                let words =
                    lang.own("Копия сделана {when}, VecScribe {version}.", "The backup was made {when}, VecScribe {version}.");
                body = body.push(text(fill(words.to_owned(), &[("when", of), ("version", report.version.clone())])).size(14));
                body = body.push(facts(lang, look, found(lang, report, false)));
                body = body.push(
                    text(lang.own(
                        "Ничего из того, что есть сейчас, не удалится и не заменится.",
                        "Nothing you have now is deleted or replaced.",
                    ))
                    .size(13)
                    .color(soft),
                );
                if report.machine == Machine::Kept {
                    let label = lang.own(
                        "Взять и калибровку плоттера из копии. Нынешняя останется в папке программы",
                        "Also take the calibration of the plotter. The present one stays in the folder of the program",
                    );
                    body = body.push(checkbox(self.replace).label(label).text_size(13).on_toggle(Msg::Replace));
                }
                body = refused(body, lang, look, report);
                if connected {
                    body = body.push(
                        text(lang.own("Сначала отключите плоттер.", "Disconnect the plotter first.")).size(14).color(look.bad()),
                    );
                }
                let something = brings(report) || (self.replace && report.machine == Machine::Kept);
                let label = if something {
                    lang.own("Вернуть", "Put back")
                } else {
                    lang.own("Всё это уже есть", "All of it is here")
                };
                wanted = Some(
                    button(text(label).size(14))
                        .padding([8, 18])
                        .style(look::main)
                        .on_press_maybe((something && !connected).then_some(Msg::Restore)),
                );
            }
            Stage::Restored(report) => {
                body = body.push(facts(lang, look, found(lang, report, true)));
                body = refused(body, lang, look, report);
                if let Some(why) = &report.stopped {
                    let said =
                        lang.own("Не всё вернулось. ", "Not everything was put back. ").to_owned() + &why.words(told_in(lang));
                    body = body.push(text(said).size(14).color(look.bad()));
                }
            }
        }
        let closing = button(text(lang.t("close")).size(14)).padding([8, 16]).style(look::quiet(look));
        let foot =
            row![Space::new().width(Fill), closing.on_press_maybe((!self.busy()).then_some(Msg::Close)), wanted].spacing(8);
        container(
            column![
                look::scrolled(body.width(Fill).padding(iced::Padding::ZERO.right(14)), look).height(iced::Length::Shrink),
                foot
            ]
            .spacing(18),
        )
        .padding(22)
        .max_width(560)
        .max_height(640)
        .style(look::dialog(look))
        .into()
    }
}

/// Lines of two columns: what it is, and how much of it.
fn facts<'a>(lang: Lang, look: Look, lines: Vec<(&'static str, String)>) -> Element<'a, Msg> {
    if lines.is_empty() {
        return text(lang.own("В ней ничего нет.", "There is nothing in it.")).size(14).into();
    }
    let line = |(what, said): (&'static str, String)| {
        row![text(what).size(14).color(look.soft()).width(150), text(said).size(14).width(Fill)]
            .spacing(10)
            .align_y(Center)
            .into()
    };
    column(lines.into_iter().map(line)).spacing(6).into()
}

/// Names below a word about them, not all when there are many.
fn names<'a>(
    body: iced::widget::Column<'a, Msg>,
    lang: Lang,
    look: Look,
    about: &'static str,
    list: &[String],
) -> iced::widget::Column<'a, Msg> {
    if list.is_empty() {
        return body;
    }
    let mut lines = column![text(format!("{about}:")).size(13).color(look.bad())].spacing(3);
    for name in list.iter().take(LINES) {
        lines = lines.push(text(name.clone()).size(13));
    }
    if list.len() > LINES {
        let more = lang.own("и ещё {n}", "and {n} more").to_owned();
        lines = lines.push(text(fill(more, &[("n", (list.len() - LINES).to_string())])).size(13));
    }
    body.push(lines)
}

fn refused<'a>(body: iced::widget::Column<'a, Msg>, lang: Lang, look: Look, report: &Report) -> iced::widget::Column<'a, Msg> {
    let list: Vec<String> = report.refused.iter().map(|r| format!("{}: {}", r.name, r.why.words(told_in(lang)))).collect();
    names(body, lang, look, lang.own("Вернуть нельзя", "Cannot be put back"), &list)
}

/// What went into a new backup.
fn saved(lang: Lang, written: &Written) -> Vec<(&'static str, String)> {
    let mut lines = Vec::new();
    for (what, n) in [
        (lang.own("Конспекты", "Notes"), written.notes),
        (lang.own("В корзине", "In the trash"), written.trash),
        (lang.own("Рисунки", "Pictures"), written.pictures),
        (lang.own("Свои шрифты", "Own fonts"), written.fonts),
    ] {
        if n > 0 {
            lines.push((what, n.to_string()));
        }
    }
    let yes = lang.own("есть", "yes").to_owned();
    lines.push((lang.own("Настройки", "Settings"), yes.clone()));
    if written.machine {
        lines.push((lang.own("Калибровка", "Calibration"), yes));
    }
    lines
}

/// What is in a backup against what is here; `done`: what became of it.
fn found(lang: Lang, report: &Report, done: bool) -> Vec<(&'static str, String)> {
    let mut lines = Vec::new();
    let said = |tally: &Tally| {
        let mut parts = Vec::new();
        let mut part = |n: usize, words: &'static str| {
            if n > 0 {
                parts.push(fill(words.to_owned(), &[("n", n.to_string())]));
            }
        };
        let new =
            if done { lang.own("добавлено {n}", "{n} added") } else { lang.own("добавится {n}", "{n} to add") };
        part(tally.new.len(), new);
        let beside = if done {
            lang.own("рядом с другими {n}", "{n} beside others")
        } else {
            lang.own("{n} отличаются, встанут рядом", "{n} differ and go beside")
        };
        part(tally.different.len(), beside);
        part(tally.same, lang.own("уже есть {n}", "{n} here already"));
        parts.join(", ")
    };
    for (what, tally) in [
        (lang.own("Конспекты", "Notes"), &report.notes),
        (lang.own("В корзине", "In the trash"), &report.trash),
        (lang.own("Рисунки", "Pictures"), &report.pictures),
        (lang.own("Свои шрифты", "Own fonts"), &report.fonts),
    ] {
        let said = said(tally);
        if !said.is_empty() {
            lines.push((what, said));
        }
    }
    if !report.thrown_away.is_empty() {
        let words = lang.own("{n} лежат здесь в корзине, там и останутся", "{n} are in the trash here and stay there").to_owned();
        lines.push((lang.own("Удалённые", "Deleted"), fill(words, &[("n", report.thrown_away.len().to_string())])));
    }
    let draft = match &report.draft {
        backup::Draft::None => None,
        backup::Draft::New => Some(lang.own("откроется в редакторе", "opens in the editor").to_owned()),
        backup::Draft::Same => Some(lang.own("уже есть", "here already").to_owned()),
        backup::Draft::Note(title) => {
            let words = lang.own("станет конспектом «{title}»", "becomes the note “{title}”").to_owned();
            Some(fill(words, &[("title", title.clone())]))
        }
    };
    lines.extend(draft.map(|said| (lang.own("Текст в работе", "Text at work"), said)));
    if !report.preferences.is_empty() {
        let said = lang.own("добавятся те, что здесь не заданы", "those not set here are added");
        lines.push((lang.own("Настройки", "Settings"), said.to_owned()));
    }
    let machine = match &report.machine {
        Machine::None => None,
        Machine::New if done => Some(lang.own("взята из копии", "taken from the backup").to_owned()),
        Machine::New => Some(lang.own("возьмётся из копии", "is taken from the backup").to_owned()),
        Machine::Same => Some(lang.own("такая же", "the same").to_owned()),
        Machine::Kept => Some(lang.own("другая; останется нынешняя", "another one; the present one stays").to_owned()),
        Machine::Replaced(name) => {
            let words = lang.own("взята из копии, прежняя в файле {name}", "taken from the backup, the earlier one is in {name}");
            Some(fill(words.to_owned(), &[("name", name.clone())]))
        }
    };
    lines.extend(machine.map(|said| (lang.own("Калибровка", "Calibration"), said)));
    lines
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_backup_is_saved_looked_into_and_put_back() {
        let root = std::env::temp_dir().join(format!("vecscribe-app-backup-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        let (old, new, out) = (root.join("old"), root.join("new"), root.join("out"));
        std::fs::create_dir_all(&out).expect("a folder");
        let store = vecscribe_store::notes::NoteStore::new(old.join("notes"));
        store.save(None, "Закон Ома: U = IR", vecscribe_store::notes::Format::Markdown, Default::default()).expect("a note");

        let mut dialog = Dialog::new();
        let work = dialog.update(Msg::Save, Lang::Ru).expect("to do");
        assert!(dialog.busy());
        let saved = work.done(&old, &out, Lang::Ru);
        assert_eq!(dialog.update(saved, Lang::Ru), None);
        let Stage::Saved(path, written) = &dialog.stage else { panic!("{:?}", dialog.stage) };
        assert_eq!(written.notes, 1);
        assert_ne!(*path, free_name(&out), "the next one gets another name");

        let path = path.clone();
        let mut dialog = Dialog::new();
        let work = dialog.update(Msg::Look(path), Lang::En).expect("to do");
        let looked = work.done(&new, &out, Lang::En);
        assert_eq!(dialog.update(looked, Lang::En), None);
        let Stage::Looked(report) = &dialog.stage else { panic!("{:?}", dialog.stage) };
        assert!(brings(report));
        assert_eq!(found(Lang::En, report, false)[0], ("Notes", "1 to add".to_owned()));
        assert!(!new.join("notes").exists(), "nothing is changed by looking");
        let work = dialog.update(Msg::Restore, Lang::En).expect("to do");
        assert_eq!(dialog.update(Msg::Restore, Lang::En), None, "once");
        let _ = dialog.update(work.done(&new, &out, Lang::En), Lang::En);
        let Stage::Restored(report) = &dialog.stage else { panic!("{:?}", dialog.stage) };
        assert_eq!(found(Lang::En, report, true)[0], ("Notes", "1 added".to_owned()));
        assert_eq!(vecscribe_store::notes::NoteStore::new(new.join("notes")).list(vecscribe_store::notes::Place::Notes).len(), 1);

        std::fs::write(out.join("other.zip"), b"no archive").expect("a file");
        let work = dialog.update(Msg::Look(out.join("other.zip")), Lang::Ru).expect("to do");
        let _ = dialog.update(work.done(&new, &out, Lang::Ru), Lang::Ru);
        assert!(matches!(dialog.stage, Stage::Failed(_)));
        let _ = std::fs::remove_dir_all(&root);
    }
}
