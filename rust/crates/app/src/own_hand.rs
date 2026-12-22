//! «Шрифт из моего почерка»: a form is printed or written by the plotter, filled in by hand and photographed; the letters
//! found in the photos are shown, and those that are good enough become a font.

use std::path::{Path, PathBuf};

use iced::widget::canvas::{self, Cache, Geometry, Path as Way, Program, Stroke as Pencil};
use iced::widget::{Canvas, Row, Space, column, container, row, text, text_input, tooltip};
use iced::{Border, Center, Color, Element, Fill, Point, Rectangle, Renderer, Theme, mouse};
use vecscribe_fonts::{FontInfo, FontLibrary, FontOrigin, StrokeFont};
use vecscribe_handwriting::{Characters, Handwriting, Sheet, SheetRead, State, form_pdf, read_sheet};

use crate::i18n::{Lang, fill};
use crate::look::{self, Look};
use crate::reach::button;
use crate::work::put_new;

/// What the job that writes the form is called.
pub const FORM: &str = "form";
/// The line of the pen that writes it, mm.
pub const PEN: f64 = 0.4;
/// Of a letter on the window, in points: the room for its strokes.
const TILE: (f32, f32) = (42.0, 52.0);
/// Of the cell that is written in, mm: across, over the line and under it.
const CELL: (f32, f32, f32) = (20.5, 16.0, 9.5);
/// mm.
const NIB: f32 = 0.5;
/// Letters of the name of a font.
const LONGEST: usize = 40;

/// A letter as the plotter would write it.
#[derive(Debug)]
struct Tile {
    ch: char,
    state: State,
    taken: bool,
    /// There is something to take.
    written: bool,
    strokes: Vec<Vec<(f32, f32)>>,
    cache: Cache,
}

/// The dialog. What was read stays while it is closed: the next sheet may be photographed later.
#[derive(Debug)]
pub struct Dialog {
    pub open: bool,
    which: Characters,
    form: Option<Result<PathBuf, String>>,
    hand: Handwriting,
    /// The letters of every sheet read so far.
    sheets: Vec<(Sheet, Vec<Tile>)>,
    /// Photos are being read, or the font is made.
    busy: bool,
    /// Photos that came while others were being read.
    waiting: Vec<PathBuf>,
    /// What was wrong with the photos, or with the font.
    failed: Vec<String>,
    name: String,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Open,
    Close,
    Which(Characters),
    /// The form goes among the downloads.
    SaveForm,
    FormSaved(Result<PathBuf, String>),
    OpenForm,
    /// The plotter is to write a sheet of the form: asked first, then done.
    Draw(Sheet),
    DrawNow(Sheet),
    Choose,
    Photos(Vec<PathBuf>),
    Read(Vec<Result<SheetRead, String>>),
    /// A letter goes into the font, or stays out of it.
    Take(char),
    Name(String),
    Add,
    /// Everything that was read is forgotten.
    Again,
}

/// What the window does after a message of the dialog.
#[derive(Debug)]
pub enum Step {
    Nothing,
    SaveForm(Characters),
    OpenForm(PathBuf),
    AskToDraw(Sheet),
    Draw(Sheet),
    Choose,
    Read(Vec<PathBuf>),
    Add(Box<StrokeFont>),
}

pub fn told_in(lang: Lang) -> vecscribe_handwriting::Lang {
    if lang == Lang::Ru { vecscribe_handwriting::Lang::Ru } else { vecscribe_handwriting::Lang::En }
}

/// The form as a file among the downloads.
pub fn save_form(folder: &Path, which: Characters, lang: Lang) -> Result<PathBuf, String> {
    let stem = lang.own("VecScribe бланк почерка", "VecScribe handwriting form");
    put_new(folder, stem, "pdf", &form_pdf(which, told_in(lang)))
}

/// The letters in these photos, or what is wrong with a photo.
pub fn read_photos(paths: &[PathBuf], lang: Lang) -> Vec<Result<SheetRead, String>> {
    let unread = lang.own(
        "Это фото не открывается. Нужен JPEG или PNG; снимок iPhone в формате HEIC сохраните как JPEG.",
        "This photo cannot be opened. A JPEG or a PNG will do; save a HEIC picture of an iPhone as a JPEG.",
    );
    let read = |path: &PathBuf| {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let data = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
        let photo = vecscribe_photos::open_photo(&data).map_err(|_| format!("{name}: {unread}"))?;
        read_sheet(&photo, None).map_err(|e| format!("{name}: {}", e.message(told_in(lang))))
    };
    paths.iter().map(read).collect()
}

/// A name that none of the person's fonts has.
fn free_name(lang: Lang, fonts: &[FontInfo]) -> String {
    let name = lang.own("Мой почерк", "My handwriting");
    let mut free = name.to_owned();
    let mut n = 2;
    while replaces(&free, fonts) {
        free = format!("{name} {n}");
        n += 1;
    }
    free
}

/// Whether a font of this name would take the place of one of the person's.
fn replaces(name: &str, fonts: &[FontInfo]) -> bool {
    let id = FontLibrary::id_of(name);
    fonts.iter().any(|font| font.origin == FontOrigin::User && font.id == id)
}

impl Tile {
    fn new(letter: &vecscribe_handwriting::Letter, taken: bool) -> Self {
        let strokes = letter.strokes.iter().map(|s| s.iter().map(|p| (p.x as f32, p.y as f32)).collect()).collect();
        Self { ch: letter.ch, state: letter.state, taken, written: !letter.strokes.is_empty(), strokes, cache: Cache::new() }
    }
}

impl Dialog {
    pub fn new(lang: Lang, fonts: &[FontInfo]) -> Self {
        Self {
            open: true,
            which: if lang == Lang::Ru { Characters::Russian } else { Characters::Latin },
            form: None,
            hand: Handwriting::new(),
            sheets: Vec::new(),
            busy: false,
            waiting: Vec::new(),
            failed: Vec::new(),
            name: free_name(lang, fonts),
        }
    }

    pub fn update(&mut self, msg: Msg, lang: Lang, fonts: &[FontInfo]) -> Step {
        match msg {
            Msg::Open => self.open = true,
            Msg::Close => self.open = false,
            Msg::Which(which) => (self.which, self.form) = (which, None),
            Msg::SaveForm => return Step::SaveForm(self.which),
            Msg::FormSaved(saved) => self.form = Some(saved),
            Msg::OpenForm => {
                if let Some(Ok(path)) = &self.form {
                    return Step::OpenForm(path.clone());
                }
            }
            Msg::Draw(sheet) => return Step::AskToDraw(sheet),
            Msg::DrawNow(sheet) => {
                self.open = false; // the sheet, the pause and the stop are behind the dialog
                return Step::Draw(sheet);
            }
            Msg::Choose => return Step::Choose,
            Msg::Photos(paths) if paths.is_empty() => {}
            // photos dropped together come one by one
            Msg::Photos(paths) if self.busy => self.waiting.extend(paths),
            Msg::Photos(paths) => {
                (self.open, self.busy) = (true, true);
                self.failed.clear();
                return Step::Read(paths);
            }
            Msg::Read(photos) => {
                self.busy = false;
                for photo in photos {
                    match photo {
                        // the better of two photos of a letter stays
                        Ok(read) => self.hand.replace(read),
                        Err(why) => self.failed.push(why),
                    }
                }
                self.show_letters();
                if !self.waiting.is_empty() {
                    self.busy = true;
                    return Step::Read(std::mem::take(&mut self.waiting));
                }
            }
            Msg::Take(ch) => {
                let tile = self.sheets.iter_mut().flat_map(|(_, tiles)| tiles).find(|t| t.ch == ch && t.written);
                if let Some(tile) = tile {
                    tile.taken = !tile.taken;
                    tile.cache.clear();
                    self.hand.set_taken(ch, tile.taken);
                }
            }
            Msg::Name(name) => self.name = name.chars().filter(|c| !c.is_control()).take(LONGEST).collect(),
            Msg::Add if self.busy || self.name.trim().is_empty() => {}
            Msg::Add => match self.hand.font(self.name.trim()) {
                Ok(font) => {
                    self.busy = true;
                    return Step::Add(Box::new(font));
                }
                Err(why) => self.failed = vec![why.message(told_in(lang))],
            },
            Msg::Again => *self = Self { which: self.which, ..Self::new(lang, fonts) },
        }
        Step::Nothing
    }

    /// The font could not be written to the disk.
    pub fn refused(&mut self, why: String) {
        self.busy = false;
        self.failed = vec![why];
    }

    fn show_letters(&mut self) {
        let letters = self.hand.letters();
        let mut rest = letters.iter();
        self.sheets = self
            .hand
            .sheets()
            .into_iter()
            .map(|sheet| {
                let count = sheet.characters().chars().count();
                (sheet, rest.by_ref().take(count).map(|(letter, taken)| Tile::new(letter, *taken)).collect())
            })
            .collect();
    }

    /// `free`: a plotter waits for something to write.
    pub fn view(&self, lang: Lang, look: Look, free: bool, fonts: &[FontInfo]) -> Element<'_, Msg> {
        let soft = look.soft();
        let read = !self.sheets.is_empty();
        let title = text(lang.own("Шрифт из моего почерка", "A font from my handwriting")).size(19);
        let mut body = column![title].spacing(14);
        if !read {
            body = body.push(self.form_view(lang, look, free));
        }
        let photos = lang.own(
            "Сфотографируйте каждый лист целиком: сверху, при ровном свете, чтобы были видны все четыре угловых квадрата. Фото можно перетащить прямо сюда.",
            "Photograph every sheet whole: from above, in even light, with all four corner squares in the picture. The photos can be dropped right here.",
        );
        let choose = match (self.busy, read) {
            (true, _) => lang.own("Подождите немного…", "One moment…"),
            (_, true) => lang.own("Добавить фото", "Add photos"),
            _ => lang.own("Выбрать фото", "Choose photos"),
        };
        let choose = quiet(choose, look, (!self.busy).then_some(Msg::Choose));
        if read {
            let again = button(text(lang.own("Начать заново", "Start over")).size(13.5)).padding([8, 6]).style(look::link);
            body = body.push(row![choose, again.on_press_maybe((!self.busy).then_some(Msg::Again))].spacing(10).align_y(Center));
        } else {
            body = body.push(column![step(2, lang.own("Фото", "Photos")), text(photos).size(13).color(soft), choose].spacing(8));
        }
        for why in &self.failed {
            body = body.push(text(why.clone()).size(14).color(look.bad()));
        }
        if read {
            body = body.push(
                text(lang.own(
                    "Нажмите на букву, чтобы не брать её. Чего здесь нет, программа напишет своим шрифтом. Неудачные буквы впишите в новый бланк и добавьте его фото: лучшая останется.",
                    "Press a letter to leave it out. What is not here is written with the program's own font. Write the letters that failed into a new form and add its photo: the better one stays.",
                ))
                .size(13)
                .color(soft),
            );
        }
        for (sheet, tiles) in &self.sheets {
            let taken = tiles.iter().filter(|t| t.taken).count();
            let head = fill(
                lang.own("{name}: {n} из {all}", "{name}: {n} of {all}").to_owned(),
                &[("name", sheet.title(told_in(lang)).to_owned()), ("n", taken.to_string()), ("all", tiles.len().to_string())],
            );
            let letters = Row::with_children(tiles.iter().map(|tile| tile.view(lang, look))).spacing(5).wrap();
            body = body.push(column![text(head).size(14).font(look::BOLD), letters].spacing(8));
        }
        let mut foot = row![].spacing(8).align_y(Center);
        if read {
            let label = if replaces(&self.name, fonts) {
                lang.own("Заменить шрифт", "Replace the font")
            } else {
                lang.own("Добавить шрифт", "Add the font")
            };
            let name = text_input(lang.own("Название шрифта", "Name of the font"), &self.name).on_input(Msg::Name).size(14);
            let may = !self.busy && !self.name.trim().is_empty();
            foot = foot.push(name.padding([8, 10]).style(look::input(look)).width(Fill));
            foot = foot.push(quiet(lang.t("close"), look, Some(Msg::Close)));
            foot = foot
                .push(button(text(label).size(14)).padding([8, 18]).style(look::main).on_press_maybe(may.then_some(Msg::Add)));
        } else {
            foot = foot.push(Space::new().width(Fill)).push(quiet(lang.t("close"), look, Some(Msg::Close)));
        }
        let inner = look::scrolled(body.width(Fill).padding(iced::Padding::ZERO.right(14)), look).height(iced::Length::Shrink);
        container(column![inner, foot].spacing(18))
            .padding(22)
            .max_width(if read { 790 } else { 600 })
            .max_height(700)
            .style(look::dialog(look))
            .into()
    }

    /// Where the form comes from.
    fn form_view(&self, lang: Lang, look: Look, free: bool) -> Element<'_, Msg> {
        let soft = look.soft();
        let hint = lang.own(
            "Напечатайте листы в натуральную величину (100 %) и впишите по букве в клетку чёрной или тёмно-синей ручкой.",
            "Print the sheets at their true size (100%) and write a letter into every cell with a black or dark blue pen.",
        );
        let kinds = [
            (Characters::Russian, lang.own("Русские буквы", "Russian letters")),
            (Characters::RussianAndLatin, lang.own("Русские и латинские", "Russian and Latin")),
            (Characters::Latin, lang.own("Латинские буквы", "Latin letters")),
        ];
        let kinds = kinds.into_iter().map(|(which, name)| {
            let b = button(text(name).size(13.5)).padding([7, 12]).on_press(Msg::Which(which));
            if which == self.which { b.style(look::main).into() } else { b.style(look::quiet(look)).into() }
        });
        let save = quiet(lang.own("Скачать бланк в PDF", "Download the form as a PDF"), look, Some(Msg::SaveForm));
        let mut parts = column![
            step(1, lang.own("Бланк", "The form")),
            text(hint).size(13).color(soft),
            Row::with_children(kinds).spacing(6).wrap(),
            save,
        ]
        .spacing(9);
        match &self.form {
            Some(Ok(path)) => {
                let open = button(text(lang.own("Открыть", "Open")).size(13.5)).padding([2, 6]).style(look::link);
                let path = text(path.display().to_string()).size(13).width(Fill);
                parts = parts.push(row![path, open.on_press(Msg::OpenForm)].spacing(8).align_y(Center));
            }
            Some(Err(why)) => parts = parts.push(text(why.clone()).size(13).color(look.bad())),
            None => {}
        }
        if free {
            let sheets = self.which.sheets().iter().map(|&sheet| {
                let name = button(text(sheet.title(told_in(lang))).size(13.5)).padding([2, 6]);
                name.style(look::link).on_press(Msg::Draw(sheet)).into()
            });
            let or = lang.own(
                "Нет принтера? Бланк напишет плоттер на листе А4:",
                "No printer? The plotter writes the form on an A4 sheet:",
            );
            parts = parts.push(column![text(or).size(13).color(soft), Row::with_children(sheets).spacing(6).wrap()].spacing(3));
        }
        parts.into()
    }
}

fn step<'a>(n: u8, name: &str) -> Element<'a, Msg> {
    text(format!("{n}. {name}")).size(15).font(look::BOLD).into()
}

fn quiet<'a>(label: impl Into<String>, look: Look, say: Option<Msg>) -> Element<'a, Msg> {
    button(text(label.into()).size(14)).padding([8, 16]).style(look::quiet(look)).on_press_maybe(say).into()
}

impl Tile {
    fn view(&self, lang: Lang, look: Look) -> Element<'_, Msg> {
        let odd = self.state != State::Good;
        let name = text(self.ch.to_string()).size(12).color(if odd { look.warn() } else { look.soft() });
        let ink = Canvas::new(self).width(TILE.0).height(TILE.1);
        let taken = self.taken;
        let style = move |_: &Theme, status| {
            let over = matches!(status, iced::widget::button::Status::Hovered | iced::widget::button::Status::Pressed);
            iced::widget::button::Style {
                background: taken.then(|| look::PAPER.into()),
                border: Border { color: if over { look.soft() } else { look.line() }, width: 1.0, radius: 6.0.into() },
                ..Default::default()
            }
        };
        let face = button(ink).padding(2).style(style).on_press_maybe(self.written.then_some(Msg::Take(self.ch)));
        let tile = column![face, name].spacing(2).align_x(Center);
        if !odd {
            return tile.into();
        }
        let why = container(text(self.state.message(told_in(lang))).size(12)).padding([4, 8]).style(look::dialog(look));
        tooltip(tile, why, tooltip::Position::Bottom).gap(2).into()
    }
}

impl Program<Msg> for &Tile {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        vec![self.cache.draw(renderer, bounds.size(), |frame| {
            let k = (bounds.width / CELL.0).min(bounds.height / (CELL.1 + CELL.2));
            let at = |(x, y): (f32, f32)| Point::new((bounds.width - CELL.0 * k) / 2.0 + x * k, (CELL.1 + y) * k);
            let line = Way::line(at((1.5, 0.0)), at((CELL.0 - 1.5, 0.0)));
            let faint = if self.taken { 1.0 } else { 0.35 };
            let guide = Color::from_rgb8(0xb4, 0xcd, 0xe6).scale_alpha(faint);
            frame.stroke(&line, Pencil::default().with_color(guide).with_width(1.0));
            let path = Way::new(|b| {
                for stroke in &self.strokes {
                    let Some(&first) = stroke.first() else { continue };
                    b.move_to(at(first));
                    if stroke.len() == 1 {
                        b.line_to(at((first.0 + 0.01, first.1))); // a dot
                    }
                    stroke[1..].iter().for_each(|&p| b.line_to(at(p)));
                }
            });
            // out of the font it lies on the dialog, not on paper
            let ink = if self.taken { look::INK } else { Color::from_rgb8(0x88, 0x8c, 0x94) };
            let pen = Pencil::default().with_color(ink).with_width((NIB * k).max(1.1));
            frame.stroke(&path, pen.with_line_cap(canvas::LineCap::Round).with_line_join(canvas::LineJoin::Round));
        })]
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use vecscribe_geometry::Point;
    use vecscribe_handwriting::Letter;
    use vecscribe_imaging::Grey;

    /// The Russian sheet with these letters written, each as an upright line.
    fn sheet_with(written: &str) -> SheetRead {
        let letter = |ch: char| {
            let there = written.contains(ch);
            let line = vec![Point::new(5.0, -5.0), Point::new(5.0, 0.0)];
            Letter {
                ch,
                state: if there { State::Good } else { State::Empty },
                strokes: if there { vec![line] } else { Vec::new() },
                picture: Grey::filled(4, 4, 255),
            }
        };
        SheetRead { sheet: Sheet::Russian, letters: Sheet::Russian.characters().chars().map(letter).collect() }
    }

    fn taken(dialog: &Dialog) -> String {
        dialog.sheets.iter().flat_map(|(_, tiles)| tiles).filter(|t| t.taken).map(|t| t.ch).collect()
    }

    #[test]
    fn letters_of_the_photos_become_a_font_without_those_left_out() {
        let mut dialog = Dialog::new(Lang::Ru, &[]);
        assert!(matches!(dialog.update(Msg::Photos(vec!["1.jpg".into()]), Lang::Ru, &[]), Step::Read(paths) if paths.len() == 1));
        // the second photo dropped with the first waits for its turn
        assert!(matches!(dialog.update(Msg::Photos(vec!["2.jpg".into()]), Lang::Ru, &[]), Step::Nothing));
        let first = vec![Ok(sheet_with("аен")), Err("3.jpg: темно".to_owned())];
        assert!(matches!(dialog.update(Msg::Read(first), Lang::Ru, &[]), Step::Read(paths) if paths.len() == 1));
        assert_eq!((taken(&dialog).as_str(), dialog.failed.len()), ("аен", 1));
        // another photo of the same sheet adds what the first had not
        assert!(matches!(dialog.update(Msg::Read(vec![Ok(sheet_with("ост"))]), Lang::Ru, &[]), Step::Nothing));
        assert_eq!(taken(&dialog), "аеност");
        dialog.update(Msg::Take('о'), Lang::Ru, &[]);
        dialog.update(Msg::Take('ж'), Lang::Ru, &[]); // not written: nothing to take
        assert_eq!(taken(&dialog), "аенст");
        dialog.update(Msg::Close, Lang::Ru, &[]);
        dialog.update(Msg::Open, Lang::Ru, &[]);
        let Step::Add(font) = dialog.update(Msg::Add, Lang::Ru, &[]) else { panic!("no font: {:?}", dialog.failed) };
        assert_eq!((font.name.as_str(), font.glyphs.len()), ("Мой почерк", 5));
        assert!(!font.glyphs.contains_key("о"));
    }

    #[test]
    fn a_few_letters_are_no_font_and_a_nameless_one_is_not_asked_for() {
        let mut dialog = Dialog::new(Lang::En, &[]);
        dialog.update(Msg::Read(vec![Ok(sheet_with("а"))]), Lang::En, &[]);
        assert!(matches!(dialog.update(Msg::Add, Lang::En, &[]), Step::Nothing));
        assert_eq!(dialog.failed.len(), 1, "it says why");
        dialog.update(Msg::Name("  \n".to_owned()), Lang::En, &[]);
        dialog.failed.clear();
        assert!(matches!(dialog.update(Msg::Add, Lang::En, &[]), Step::Nothing));
        assert!(dialog.failed.is_empty());
    }

    #[test]
    fn the_name_offered_takes_no_font_away() {
        let folder = std::env::temp_dir().join(format!("vecscribe-own-hand-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let library = FontLibrary::new(folder.clone());
        let mut dialog = Dialog::new(Lang::Ru, &library.list());
        dialog.update(Msg::Read(vec![Ok(sheet_with("аеност"))]), Lang::Ru, &[]);
        let Step::Add(font) = dialog.update(Msg::Add, Lang::Ru, &[]) else { panic!("no font") };
        library.add_font(&font, &font.name).expect("added");
        let fonts = library.list();
        assert!(replaces("Мой почерк", &fonts));
        assert_eq!(Dialog::new(Lang::Ru, &fonts).name, "Мой почерк 2");
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_form_is_a_pdf_and_a_wrong_photo_says_what_is_wrong() {
        let folder = std::env::temp_dir().join(format!("vecscribe-form-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        let form = save_form(&folder, Characters::Russian, Lang::Ru).expect("saved");
        assert!(std::fs::read(&form).expect("read").starts_with(b"%PDF"));
        let read = read_photos(&[form, folder.join("none.jpg")], Lang::Ru);
        assert!(matches!(&read[0], Err(why) if why.contains("JPEG")), "{read:?}");
        assert!(matches!(&read[1], Err(why) if why.starts_with("none.jpg: ")));
        let _ = std::fs::remove_dir_all(&folder);
    }
}
