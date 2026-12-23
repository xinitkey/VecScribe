//! «Мой почерк»: a person writes the letters on a squared sheet of a notebook or on the printed form as the picture beside
//! the steps shows, takes photos, and the letters found in them become a font.

use std::path::{Path, PathBuf};

use iced::widget::canvas::{self, Cache, Geometry, Path as Way, Program, Stroke as Pencil};
use iced::widget::{Canvas, Column, Row, Space, column, container, row, text, text_input, tooltip};
use iced::{Border, Center, Color, Element, Fill, FillPortion, Point, Rectangle, Renderer, Size, Theme, mouse};
use vecscribe_fonts::{FontInfo, FontLibrary, FontOrigin, StrokeFont};
use vecscribe_handwriting::{Characters, FormPage, Handwriting, Paper, Sheet, SheetRead, Shown, State, Way as Drawn};

use crate::i18n::{Lang, fill};
use crate::look::{self, Look};
use crate::reach::button;
use crate::work::{self, put_new};

/// What the job that writes the form is called.
pub const FORM: &str = "form";
/// The line of the pen that writes it, mm.
pub const PEN: f64 = 0.4;
/// Of a letter on the window, in points: the room for its strokes.
const TILE: (f32, f32) = (42.0, 52.0);
/// Of the picture of a sheet, in points: no wider and no higher.
const PICTURE: (f32, f32) = (300.0, 380.0);
/// mm.
const NIB: f32 = 0.5;
/// Letters of the name of a font.
const LONGEST: usize = 40;

/// A letter as the plotter would write it.
#[derive(Debug)]
struct Tile {
    ch: char,
    /// Which of the ways the person has written it.
    way: usize,
    state: State,
    taken: bool,
    /// There is something to take.
    written: bool,
    /// The room it had, mm: across, over the line and under it.
    room: (f32, f32, f32),
    strokes: Vec<Vec<(f32, f32)>>,
    cache: Cache,
}

/// What a sheet should look like.
#[derive(Debug)]
struct Picture {
    page: FormPage,
    cache: Cache,
}

/// A line of text in the letters read so far.
#[derive(Debug)]
struct Strip {
    strokes: Vec<Vec<(f32, f32)>>,
    cache: Cache,
}

/// The dialog. What was read stays while it is closed: the next sheet may be photographed later.
#[derive(Debug)]
pub struct Dialog {
    pub open: bool,
    paper: Paper,
    which: Characters,
    /// The sheet the picture shows.
    shown: Picture,
    /// The sample of a filled sheet, or the form, as a file.
    form: Option<Result<PathBuf, String>>,
    hand: Handwriting,
    /// The letters of every sheet read so far.
    sheets: Vec<(Sheet, Vec<Tile>)>,
    strip: Option<Strip>,
    /// The steps are shown, though letters have been read.
    guide: bool,
    /// Photos are being read, or the font is made.
    busy: bool,
    /// Photos that came while others were being read.
    waiting: Vec<PathBuf>,
    /// What was wrong with the photos, or with the font.
    failed: Vec<String>,
    /// What would make the letters of these photos better.
    advice: Vec<String>,
    name: String,
}

#[derive(Debug, Clone)]
pub enum Msg {
    Open,
    Close,
    Paper(Paper),
    Which(Characters),
    /// The picture shows this sheet.
    Show(Sheet),
    /// The steps are looked at again, or the letters.
    Guide(bool),
    /// The sample or the form goes among the downloads.
    SaveForm,
    FormSaved(Result<PathBuf, String>),
    OpenForm,
    /// The plotter is to write a sheet of the form: asked first, then done.
    Draw(Sheet),
    DrawNow(Sheet),
    Choose,
    Photos(Vec<PathBuf>),
    Read(Vec<Result<SheetRead, String>>),
    /// A way to write a letter goes into the font, or stays out of it.
    Take(char, usize),
    Name(String),
    Add,
    /// Everything that was read is forgotten.
    Again,
}

/// What the window does after a message of the dialog.
#[derive(Debug)]
pub enum Step {
    Nothing,
    SaveForm(Paper, Characters),
    OpenForm(PathBuf),
    AskToDraw(Sheet),
    Draw(Sheet),
    Choose,
    Read(Vec<PathBuf>, Paper),
    Add(Box<StrokeFont>),
}

pub fn told_in(lang: Lang) -> vecscribe_handwriting::Lang {
    if lang == Lang::Ru { vecscribe_handwriting::Lang::Ru } else { vecscribe_handwriting::Lang::En }
}

/// What the sheets should look like, or the form to print, as a file among the downloads.
pub fn save_form(folder: &Path, paper: Paper, which: Characters, lang: Lang) -> Result<PathBuf, String> {
    let (stem, pdf) = match paper {
        Paper::Squared => (
            lang.own("VecScribe образец почерка", "VecScribe handwriting sample"),
            vecscribe_handwriting::sample_pdf(which, told_in(lang)),
        ),
        Paper::Form => (
            lang.own("VecScribe бланк почерка", "VecScribe handwriting form"),
            vecscribe_handwriting::form_pdf(which, told_in(lang)),
        ),
    };
    put_new(folder, stem, "pdf", &pdf)
}

/// The letters in these photos, or what is wrong with a photo.
pub fn read_photos(paths: &[PathBuf], paper: Paper, lang: Lang) -> Vec<Result<SheetRead, String>> {
    let unread = lang.own(
        "Это фото не открывается. Нужен JPEG или PNG; снимок iPhone в формате HEIC сохраните как JPEG.",
        "This photo cannot be opened. A JPEG or a PNG will do; save a HEIC picture of an iPhone as a JPEG.",
    );
    let read = |path: &PathBuf| {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        let data = std::fs::read(path).map_err(|e| format!("{name}: {e}"))?;
        let photo = vecscribe_photos::open_photo(&data).map_err(|_| format!("{name}: {unread}"))?;
        vecscribe_handwriting::read_sheet(&photo, paper, None).map_err(|e| format!("{name}: {}", e.message(told_in(lang))))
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
    fn new(shown: &Shown<'_>) -> Self {
        let letter = shown.letter;
        let strokes = letter.strokes.iter().map(|s| s.iter().map(|p| (p.x as f32, p.y as f32)).collect()).collect();
        let room = (letter.room.across as f32, letter.room.above as f32, letter.room.below as f32);
        let written = !letter.strokes.is_empty();
        let (ch, state) = (letter.ch, letter.state);
        Self { ch, way: shown.way, state, taken: shown.taken, written, room, strokes, cache: Cache::new() }
    }
}

impl Picture {
    fn of(sheet: Sheet, paper: Paper, lang: Lang) -> Self {
        let page = match paper {
            Paper::Squared => vecscribe_handwriting::sample_page(sheet, told_in(lang)),
            Paper::Form => vecscribe_handwriting::form_page(sheet, Drawn::Printed, told_in(lang)),
        };
        Self { page, cache: Cache::new() }
    }

    /// Its size on the window.
    fn size(&self) -> Size {
        let (width, height) = (self.page.width as f32, self.page.height as f32);
        let k = (PICTURE.0 / width).min(PICTURE.1 / height);
        Size::new(width * k, height * k)
    }
}

impl Dialog {
    pub fn new(lang: Lang, fonts: &[FontInfo]) -> Self {
        let which = if lang == Lang::Ru { Characters::Russian } else { Characters::Latin };
        Self::of(Paper::default(), which, lang, fonts)
    }

    fn of(paper: Paper, which: Characters, lang: Lang, fonts: &[FontInfo]) -> Self {
        Self {
            open: true,
            paper,
            which,
            shown: Picture::of(which.sheets()[0], paper, lang),
            form: None,
            hand: Handwriting::new(),
            sheets: Vec::new(),
            strip: None,
            guide: false,
            busy: false,
            waiting: Vec::new(),
            failed: Vec::new(),
            advice: Vec::new(),
            name: free_name(lang, fonts),
        }
    }

    pub fn update(&mut self, msg: Msg, lang: Lang, fonts: &[FontInfo]) -> Step {
        match msg {
            Msg::Open => self.open = true,
            Msg::Close => self.open = false,
            Msg::Paper(paper) => {
                (self.paper, self.form) = (paper, None);
                self.shown = Picture::of(self.shown.page.sheet, paper, lang);
            }
            Msg::Which(which) => {
                (self.which, self.form) = (which, None);
                if !which.sheets().contains(&self.shown.page.sheet) {
                    self.shown = Picture::of(which.sheets()[0], self.paper, lang);
                }
            }
            Msg::Show(sheet) => self.shown = Picture::of(sheet, self.paper, lang),
            Msg::Guide(shown) => self.guide = shown,
            Msg::SaveForm => return Step::SaveForm(self.paper, self.which),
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
                self.advice.clear();
                return Step::Read(paths, self.paper);
            }
            Msg::Read(photos) => {
                self.busy = false;
                for photo in photos {
                    match photo {
                        Ok(read) => {
                            if let Some(words) = read.advice(told_in(lang)) {
                                let sheet = read.sheet.title(told_in(lang));
                                self.advice.push(
                                    fill(
                                        lang.own("Лист «{name}». ", "The sheet “{name}”. ").to_owned(),
                                        &[("name", sheet.to_owned())],
                                    ) + words,
                                );
                            }
                            self.hand.add(read);
                            self.guide = false;
                        }
                        Err(why) => self.failed.push(why),
                    }
                }
                self.show_letters();
                if !self.waiting.is_empty() {
                    self.busy = true;
                    return Step::Read(std::mem::take(&mut self.waiting), self.paper);
                }
            }
            Msg::Take(ch, way) => {
                let mut tiles = self.sheets.iter_mut().flat_map(|(_, tiles)| tiles);
                if let Some(tile) = tiles.find(|t| t.ch == ch && t.way == way && t.written) {
                    tile.taken = !tile.taken;
                    tile.cache.clear();
                    self.hand.set_taken(ch, way, tile.taken);
                    self.write_strip();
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
            Msg::Again => *self = Self::of(self.paper, self.which, lang, fonts),
        }
        Step::Nothing
    }

    /// The font could not be written to the disk.
    pub fn refused(&mut self, why: String) {
        self.busy = false;
        self.failed = vec![why];
    }

    fn show_letters(&mut self) {
        let tiles = |sheet| (sheet, self.hand.letters(sheet).iter().map(Tile::new).collect());
        self.sheets = self.hand.sheets().into_iter().map(tiles).collect();
        self.write_strip();
    }

    /// Writes the sample line with the letters taken now.
    fn write_strip(&mut self) {
        // letters of both alphabets, those the person has not written come from another font
        let line = match self.which {
            Characters::Latin => "The quick brown fox jumps over the lazy dog, 27 times",
            _ => "Съешь ещё этих мягких французских булок да выпей чаю",
        };
        let font = self.hand.font("sample").ok();
        let pairs = |stroke: work::Stroke| stroke.into_iter().map(|p| (p.x, p.y)).collect();
        let strokes = font.and_then(|font| work::sample_of(font, line)).map(|strokes| strokes.into_iter().map(pairs).collect());
        self.strip = strokes.map(|strokes| Strip { strokes, cache: Cache::new() });
    }

    /// `free`: a plotter waits for something to write.
    pub fn view(&self, lang: Lang, look: Look, free: bool, fonts: &[FontInfo]) -> Element<'_, Msg> {
        let read = !self.sheets.is_empty();
        let steps = !read || self.guide;
        let title = text(lang.own("Мой почерк", "My handwriting")).size(19);
        let about = lang.own(
            "Напишите буквы на листе, сфотографируйте его, и программа будет писать конспекты вашим почерком.",
            "Write the letters on a sheet of paper, take a photo of it, and the program writes notes in your own hand.",
        );
        let mut body = column![column![title, text(about).size(13.5).color(look.soft())].spacing(5)].spacing(14);
        body = body.push(if steps { self.steps_view(lang, look, free) } else { self.letters_view(lang, look) });
        let mut foot = row![].spacing(8).align_y(Center);
        if steps {
            if read {
                foot = foot.push(quiet(lang.own("К моим буквам", "To my letters"), look, Some(Msg::Guide(false))));
            }
            foot = foot.push(Space::new().width(Fill)).push(quiet(lang.t("close"), look, Some(Msg::Close)));
        } else {
            let label = if replaces(&self.name, fonts) {
                lang.own("Заменить шрифт", "Replace the font")
            } else {
                lang.own("Писать этим почерком", "Write in this hand")
            };
            let name = text_input(lang.own("Название шрифта", "Name of the font"), &self.name).on_input(Msg::Name).size(14);
            let may = !self.busy && !self.name.trim().is_empty();
            foot = foot.push(name.padding([8, 10]).style(look::input(look)).width(Fill));
            foot = foot.push(quiet(lang.t("close"), look, Some(Msg::Close)));
            foot = foot
                .push(button(text(label).size(14)).padding([8, 18]).style(look::main).on_press_maybe(may.then_some(Msg::Add)));
        }
        // the buttons stay in sight under many letters; the steps scroll together with theirs
        let bar = iced::Padding::ZERO.right(14);
        let all: Element<'_, Msg> = if steps {
            look::scrolled(body.push(foot).width(Fill).padding(bar), look).height(iced::Length::Shrink).into()
        } else {
            column![look::scrolled(body.width(Fill).padding(bar), look).height(Fill), foot].spacing(18).into()
        };
        container(all).padding(22).max_width(if steps { 860 } else { 790 }).max_height(740).style(look::dialog(look)).into()
    }

    /// What to take, what to write and how to photograph it, with a picture of the sheet beside it.
    fn steps_view(&self, lang: Lang, look: Look, free: bool) -> Element<'_, Msg> {
        let one_of = |name: &'static str, chosen: bool, say: Msg| -> Element<'_, Msg> {
            let b = button(text(name).size(13.5)).padding([7, 12]).on_press(say);
            if chosen { b.style(look::main).into() } else { b.style(look::quiet(look)).into() }
        };
        let papers = [
            (Paper::Squared, lang.own("Тетрадный лист в клетку", "Squared notebook sheet")),
            (Paper::Form, lang.own("Печатный бланк", "Printed form")),
        ];
        let papers = papers.map(|(paper, name)| one_of(name, paper == self.paper, Msg::Paper(paper)));
        let kinds = [
            (Characters::Russian, lang.own("Русские", "Russian")),
            (Characters::RussianAndLatin, lang.own("Русские и латинские", "Russian and Latin")),
            (Characters::Latin, lang.own("Латинские", "Latin")),
        ];
        let kinds = kinds.map(|(which, name)| one_of(name, which == self.which, Msg::Which(which)));
        let ask = |name: &'static str| text(name).size(12).color(look.soft());
        let choices = row![
            column![ask(lang.own("На чём писать", "What to write on")), Row::with_children(papers).spacing(6).wrap()].spacing(5),
            column![ask(lang.own("Какие буквы", "Which letters")), Row::with_children(kinds).spacing(6).wrap()].spacing(5),
        ]
        .spacing(22);

        let (sheet, letters, photo) = self.words(lang);
        let choose = if self.busy {
            lang.own("Подождите немного…", "One moment…")
        } else {
            lang.own("Выбрать фото", "Choose photos")
        };
        let choose = button(text(choose).size(14)).padding([9, 18]).style(look::main);
        let mut last = column![
            step(3, lang.own("Сфотографируйте", "Take a photo"), &photo, look),
            choose.on_press_maybe((!self.busy).then_some(Msg::Choose)),
        ]
        .spacing(9);
        for why in &self.failed {
            last = last.push(text(why.clone()).size(14).color(look.bad()));
        }
        let mut steps = column![
            step(1, lang.own("Подготовьте лист", "Prepare the sheet"), &sheet, look),
            step(2, lang.own("Впишите буквы", "Write the letters"), &letters, look),
            last,
        ]
        .spacing(16);
        if free && self.paper == Paper::Form {
            let sheets = self.which.sheets().iter().map(|&sheet| {
                let name = button(text(sheet.title(told_in(lang))).size(13.5)).padding([2, 6]);
                name.style(look::link).on_press(Msg::Draw(sheet)).into()
            });
            let or =
                lang.own("Бланк может написать и плоттер, на листе А4:", "The plotter can write the form too, on an A4 sheet:");
            steps = steps
                .push(column![text(or).size(13).color(look.soft()), Row::with_children(sheets).spacing(6).wrap()].spacing(3));
        }
        column![choices, row![steps.width(FillPortion(5)), self.picture_view(lang, look)].spacing(24)].spacing(18).into()
    }

    /// The sheets as they should look, one at a time, and how to take the picture along.
    fn picture_view(&self, lang: Lang, look: Look) -> Column<'_, Msg> {
        let now = self.shown.page.sheet;
        let tabs = self.which.sheets().iter().map(|&sheet| {
            let name = text(sheet.title(told_in(lang))).size(13);
            let name = if sheet == now { name.font(look::BOLD) } else { name };
            let tab = button(name).padding([4, 7]).on_press(Msg::Show(sheet));
            tab.style(if sheet == now { look::plain } else { look::link }).into()
        });
        let size = self.shown.size();
        let sheet = container(Canvas::new(&self.shown).width(size.width).height(size.height)).padding(1).style(move |_| {
            container::Style { border: Border { color: look.line(), width: 1.0, radius: 2.0.into() }, ..Default::default() }
        });
        let save = match self.paper {
            Paper::Squared => lang.own("Сохранить образец в PDF", "Save the sample as a PDF"),
            Paper::Form => lang.own("Скачать бланк в PDF", "Download the form as a PDF"),
        };
        let mut out = column![
            Row::with_children(tabs).spacing(2),
            sheet,
            button(text(save).size(13.5)).padding([4, 7]).style(look::link).on_press(Msg::SaveForm),
        ]
        .spacing(6)
        .width(PICTURE.0 + 2.0);
        match &self.form {
            Some(Ok(path)) => {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let saved = fill(lang.own("В загрузках: {name}", "In the downloads: {name}").to_owned(), &[("name", name)]);
                let open = button(text(lang.own("Открыть", "Open")).size(13.5)).padding([2, 6]).style(look::link);
                out = out.push(row![text(saved).size(12.5).width(Fill), open.on_press(Msg::OpenForm)].spacing(6).align_y(Center));
            }
            Some(Err(why)) => out = out.push(text(why.clone()).size(13).color(look.bad())),
            None => {}
        }
        out
    }

    /// The words of the three steps.
    fn words(&self, lang: Lang) -> (String, String, String) {
        let filled = match self.which {
            Characters::Russian => lang.own(
                "Закрасьте клетку в левом верхнем углу рамки: на листе с буквами одну, на листе с цифрами и знаками две.",
                "Fill in the square in the top left corner of the frame: one on the sheet of letters, two on that of digits.",
            ),
            Characters::Latin => lang.own(
                "Закрасьте клетки в левом верхнем углу рамки: на листе с буквами три, на листе с цифрами и знаками две.",
                "Fill in squares in the top left corner of the frame: three on the sheet of letters, two on that of digits.",
            ),
            Characters::RussianAndLatin => lang.own(
                "Закрасьте клетки в левом верхнем углу рамки: на листе с русскими буквами одну, с цифрами и знаками две, с латинскими три.",
                "Fill in squares in the top left corner of the frame: one on the sheet of Russian letters, two on that of digits, three on that of Latin letters.",
            ),
        };
        match self.paper {
            Paper::Squared => (
                format!(
                    "{} {filled}",
                    lang.own(
                        "Возьмите обычный тетрадный лист в клетку и тёмную ручку. По линейке, прямо по клеткам, обведите рамку: 27 клеток в ширину и 34 в высоту.",
                        "Take an ordinary sheet of a squared notebook, 5 mm squares, and a dark pen. Draw a frame along a ruler, on the lines of the paper: 27 squares wide and 34 high.",
                    )
                ),
                lang.own(
                    "Пишите как на картинке: те же буквы, в том же порядке и в тех же строках. Точно отсчитывать клетки не нужно, только оставляйте место между буквами и между строками. Маленькие буквы примерно в клетку высотой, большие и цифры в две. Пишите своим обычным почерком. Лишнее пропустите, место оставьте пустым.",
                    "Write as the picture shows: the same letters, in the same order and the same rows. There is no need to count squares exactly, only leave some space between letters and between rows. Small letters are about one square high, capitals and digits two. Write as you always do. Skip what you never write and leave its place empty.",
                )
                .to_owned(),
                lang.own(
                    "Вся рамка должна попасть в кадр. Лучше снимать сверху при ровном свете, но и под углом буквы прочтутся. Каждый лист отдельным фото. Фото можно перетащить прямо в это окно.",
                    "The whole frame has to be in the picture. From above and in even light is best, but a picture taken at an angle is read too. Every sheet in a photo of its own. The photos can be dropped right on this window.",
                )
                .to_owned(),
            ),
            Paper::Form => (
                lang.own(
                    "Скачайте бланк и напечатайте его в натуральную величину (100 %).",
                    "Download the form and print it at its true size (100%).",
                )
                .to_owned(),
                lang.own(
                    "Впишите по букве в каждую клетку чёрной или тёмно-синей ручкой: маленькие достают до средней линии, большие до верхней. Лишние клетки оставьте пустыми.",
                    "Write a letter into every cell with a black or dark blue pen: small ones reach the middle line, capitals the upper one. Leave cells you do not need empty.",
                )
                .to_owned(),
                lang.own(
                    "Снимайте сверху при ровном свете, чтобы были видны все четыре угловых квадрата. Каждый лист отдельным фото. Фото можно перетащить прямо в это окно.",
                    "From above, in even light, with all four corner squares in the picture, every sheet in a photo of its own. The photos can be dropped right on this window.",
                )
                .to_owned(),
            ),
        }
    }

    /// The letters found in the photos, and a line written with them.
    fn letters_view(&self, lang: Lang, look: Look) -> Element<'_, Msg> {
        let soft = look.soft();
        let hint = |words: String| text(words).size(13).color(soft);
        let choose = if self.busy {
            lang.own("Подождите немного…", "One moment…")
        } else {
            lang.own("Добавить фото", "Add photos")
        };
        let link = |name: &'static str, say: Msg| {
            button(text(name).size(13.5)).padding([8, 6]).style(look::link).on_press_maybe((!self.busy).then_some(say))
        };
        let mut body = column![
            row![
                quiet(choose, look, (!self.busy).then_some(Msg::Choose)),
                link(lang.own("Как заполнять лист", "How to fill in a sheet"), Msg::Guide(true)),
                link(lang.own("Начать заново", "Start over"), Msg::Again),
            ]
            .spacing(10)
            .align_y(Center)
        ]
        .spacing(14);
        for why in &self.failed {
            body = body.push(text(why.clone()).size(14).color(look.bad()));
        }
        for words in &self.advice {
            body = body.push(text(words.clone()).size(14).color(look.warn()));
        }
        if let Some(strip) = &self.strip {
            let paper = move |_: &Theme| container::Style {
                background: Some(look::PAPER.into()),
                border: Border { color: look.line(), width: 1.0, radius: 6.0.into() },
                ..Default::default()
            };
            let ink = Canvas::new(strip).width(Fill).height(100);
            let name =
                text(lang.own("Так будет писать программа", "This is how the program will write")).size(14).font(look::BOLD);
            body = body.push(column![name, container(ink).padding(4).style(paper)].spacing(6));
        }
        let missing: Vec<&str> = self
            .which
            .sheets()
            .iter()
            .copied()
            .filter(|&s| !self.sheets.iter().any(|(read, _)| *read == s))
            .map(|s| s.title(told_in(lang)))
            .collect();
        if !missing.is_empty() {
            let words = lang.own(
                "Ещё нет листа «{names}». Можно добавить его сейчас или потом: пока эти знаки пишет обычный шрифт программы.",
                "The sheet “{names}” is not here yet. Add it now or later: until then the program's own font writes these.",
            );
            body = body.push(text(fill(words.to_owned(), &[("names", missing.join(lang.own("» и «", "” and “")))])).size(14));
        }
        body = body.push(hint(
            lang.own(
                "Нажмите на букву, чтобы не брать её. Неудачные напишите на новом листе и добавьте его фото. Если заполнить лист два-три раза, буквы будут чередоваться, как в живом письме.",
                "Press a letter to leave it out. Write those that failed on a new sheet and add its photo. When a sheet is filled in two or three times, its letters take turns, as in real writing.",
            )
            .to_owned(),
        ));
        for (sheet, tiles) in &self.sheets {
            let all = sheet.characters().chars().count();
            let taken = tiles.iter().filter(|t| t.taken).map(|t| t.ch).collect::<std::collections::BTreeSet<_>>().len();
            let head = fill(
                lang.own("{name}: {n} из {all}", "{name}: {n} of {all}").to_owned(),
                &[("name", sheet.title(told_in(lang)).to_owned()), ("n", taken.to_string()), ("all", all.to_string())],
            );
            let letters = Row::with_children(tiles.iter().map(|tile| tile.view(lang, look))).spacing(5).wrap();
            body = body.push(column![text(head).size(14).font(look::BOLD), letters].spacing(8));
        }
        body.into()
    }
}

/// A step: its number, its name and what to do.
fn step<'a>(n: u8, name: &str, words: &str, look: Look) -> Element<'a, Msg> {
    column![
        text(format!("{n}. {name}")).size(15).font(look::BOLD),
        text(words.to_owned()).size(13.5).color(look.soft()).line_height(1.35)
    ]
    .spacing(4)
    .into()
}

fn quiet<'a>(label: impl Into<String>, look: Look, say: Option<Msg>) -> Element<'a, Msg> {
    button(text(label.into()).size(14)).padding([8, 16]).style(look::quiet(look)).on_press_maybe(say).into()
}

impl Tile {
    fn view(&self, lang: Lang, look: Look) -> Element<'_, Msg> {
        let odd = self.state != State::Good;
        let name = if self.way == 0 { self.ch.to_string() } else { format!("{} {}", self.ch, self.way + 1) };
        let name = text(name).size(12).color(if odd { look.warn() } else { look.soft() });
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
        let face = button(ink).padding(2).style(style).on_press_maybe(self.written.then_some(Msg::Take(self.ch, self.way)));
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
            let (across, above, below) = self.room;
            let k = (bounds.width / across).min(bounds.height / (above + below));
            let at = |(x, y): (f32, f32)| Point::new((bounds.width - across * k) / 2.0 + x * k, (above + y) * k);
            let line = Way::line(at((1.5, 0.0)), at((across - 1.5, 0.0)));
            let faint = if self.taken { 1.0 } else { 0.35 };
            let guide = Color::from_rgb8(0xb4, 0xcd, 0xe6).scale_alpha(faint);
            frame.stroke(&line, Pencil::default().with_color(guide).with_width(1.0));
            let path = path(&self.strokes, at);
            // out of the font it lies on the dialog, not on paper
            let ink = if self.taken { look::INK } else { Color::from_rgb8(0x88, 0x8c, 0x94) };
            frame.stroke(&path, pencil(ink, (NIB * k).max(1.1)));
        })]
    }
}

impl Program<Msg> for &Strip {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        vec![self.cache.draw(renderer, bounds.size(), |frame| {
            let k = bounds.width / work::SAMPLE.0;
            let path = path(&self.strokes, |(x, y)| Point::new(x * k, y * k));
            frame.stroke(&path, pencil(look::INK, (NIB * k).max(1.0)));
        })]
    }
}

impl Program<Msg> for &Picture {
    type State = ();

    fn draw(&self, _: &(), renderer: &Renderer, _: &Theme, bounds: Rectangle, _: mouse::Cursor) -> Vec<Geometry> {
        vec![self.cache.draw(renderer, bounds.size(), |frame| {
            let k = bounds.width / self.page.width as f32;
            frame.fill_rectangle(Point::ORIGIN, bounds.size(), Color::WHITE);
            for line in &self.page.lines {
                let [r, g, b] = line.tone.rgb();
                let stroke: Vec<(f32, f32)> = line.stroke.iter().map(|p| (p.x as f32, p.y as f32)).collect();
                let path = path(std::slice::from_ref(&stroke), |(x, y)| Point::new(x * k, y * k));
                frame.stroke(&path, pencil(Color::from_rgb8(r, g, b), (line.width as f32 * k).max(0.6)));
            }
            for f in &self.page.fills {
                let size = Size::new(f.width as f32 * k, f.height as f32 * k);
                frame.fill_rectangle(Point::new(f.x as f32 * k, f.y as f32 * k), size, Color::BLACK);
            }
        })]
    }
}

/// The way of a pen; a stroke of one point is a dot.
fn path(strokes: &[Vec<(f32, f32)>], at: impl Fn((f32, f32)) -> Point) -> Way {
    Way::new(|b| {
        for stroke in strokes {
            let Some(&first) = stroke.first() else { continue };
            b.move_to(at(first));
            if stroke.len() == 1 {
                b.line_to(at((first.0 + 0.01, first.1)));
            }
            stroke[1..].iter().for_each(|&p| b.line_to(at(p)));
        }
    })
}

fn pencil<'a>(ink: Color, wide: f32) -> Pencil<'a> {
    let pen = Pencil::default().with_color(ink).with_width(wide);
    pen.with_line_cap(canvas::LineCap::Round).with_line_join(canvas::LineJoin::Round)
}

#[cfg(test)]
mod tests {
    use super::*;
    use vecscribe_geometry::Point;
    use vecscribe_handwriting::{Letter, Room};
    use vecscribe_imaging::Grey;

    /// The Russian sheet with these letters written, each as an upright line.
    fn sheet_with(written: &str) -> SheetRead {
        let letter = |ch: char| {
            let there = written.contains(ch);
            // no two letters are alike
            let across = 3.0 + f64::from(u32::from(ch) % 7);
            let line = vec![Point::new(5.0, -5.0), Point::new(across, 0.0)];
            Letter {
                ch,
                state: if there { State::Good } else { State::Empty },
                strokes: if there { vec![line] } else { Vec::new() },
                room: Room { across: 15.0, above: 15.0, below: 5.0 },
                picture: Grey::filled(4, 4, 255),
            }
        };
        let paper = Paper::Squared;
        let letters = Sheet::Russian.characters().chars().map(letter).collect();
        SheetRead { sheet: Sheet::Russian, paper, letters, unclear: None }
    }

    fn taken(dialog: &Dialog) -> String {
        dialog.sheets.iter().flat_map(|(_, tiles)| tiles).filter(|t| t.taken).map(|t| t.ch).collect()
    }

    #[test]
    fn letters_of_the_photos_become_a_font_without_those_left_out() {
        let mut dialog = Dialog::new(Lang::Ru, &[]);
        assert!(
            matches!(dialog.update(Msg::Photos(vec!["1.jpg".into()]), Lang::Ru, &[]), Step::Read(paths, Paper::Squared) if paths.len() == 1)
        );
        // the second photo dropped with the first waits for its turn
        assert!(matches!(dialog.update(Msg::Photos(vec!["2.jpg".into()]), Lang::Ru, &[]), Step::Nothing));
        let first = vec![Ok(sheet_with("аен")), Err("3.jpg: темно".to_owned())];
        assert!(matches!(dialog.update(Msg::Read(first), Lang::Ru, &[]), Step::Read(paths, Paper::Squared) if paths.len() == 1));
        assert_eq!((taken(&dialog).as_str(), dialog.failed.len()), ("аен", 1));
        // another photo of the same sheet adds what the first had not
        assert!(matches!(dialog.update(Msg::Read(vec![Ok(sheet_with("ост"))]), Lang::Ru, &[]), Step::Nothing));
        assert_eq!(taken(&dialog), "аеност");
        dialog.update(Msg::Take('о', 0), Lang::Ru, &[]);
        dialog.update(Msg::Take('ж', 0), Lang::Ru, &[]); // not written: nothing to take
        assert_eq!(taken(&dialog), "аенст");
        dialog.update(Msg::Close, Lang::Ru, &[]);
        dialog.update(Msg::Open, Lang::Ru, &[]);
        let Step::Add(font) = dialog.update(Msg::Add, Lang::Ru, &[]) else { panic!("no font: {:?}", dialog.failed) };
        assert_eq!((font.name.as_str(), font.glyphs.len()), ("Мой почерк", 5));
        assert!(!font.glyphs.contains_key("о"));
    }

    #[test]
    fn a_photo_that_shows_the_letters_badly_is_told_of_until_there_is_a_better_one() {
        let mut dialog = Dialog::new(Lang::Ru, &[]);
        dialog.update(
            Msg::Read(vec![Ok(SheetRead { unclear: Some(vecscribe_handwriting::Unclear::Small), ..sheet_with("аен") })]),
            Lang::Ru,
            &[],
        );
        assert_eq!((taken(&dialog).as_str(), dialog.failed.len(), dialog.advice.len()), ("аен", 0, 1));
        assert!(dialog.advice[0].contains("ближе"), "{}", dialog.advice[0]);
        dialog.update(Msg::Photos(vec!["2.jpg".into()]), Lang::Ru, &[]);
        dialog.update(Msg::Read(vec![Ok(sheet_with("аен"))]), Lang::Ru, &[]);
        assert!(dialog.advice.is_empty());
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
        let [form, sample] = [Paper::Form, Paper::Squared].map(|paper| {
            let file = save_form(&folder, paper, Characters::Russian, Lang::Ru).expect("saved");
            assert!(std::fs::read(&file).expect("read").starts_with(b"%PDF"));
            file
        });
        assert_ne!(form, sample);
        let read = read_photos(&[form, folder.join("none.jpg")], Paper::Squared, Lang::Ru);
        assert!(matches!(&read[0], Err(why) if why.contains("JPEG")), "{read:?}");
        assert!(matches!(&read[1], Err(why) if why.starts_with("none.jpg: ")));
        let _ = std::fs::remove_dir_all(&folder);
    }

    #[test]
    fn the_picture_shows_a_sheet_that_is_asked_for() {
        let mut dialog = Dialog::new(Lang::Ru, &[]);
        assert_eq!((dialog.paper, dialog.shown.page.sheet), (Paper::Squared, Sheet::Russian));
        dialog.update(Msg::Show(Sheet::Signs), Lang::Ru, &[]);
        let squared = dialog.shown.page.width;
        dialog.update(Msg::Paper(Paper::Form), Lang::Ru, &[]);
        assert_eq!(dialog.shown.page.sheet, Sheet::Signs, "the same sheet on the other paper");
        assert!(dialog.shown.page.width > squared);
        dialog.update(Msg::Which(Characters::Latin), Lang::Ru, &[]);
        assert_eq!(dialog.shown.page.sheet, Sheet::Signs);
        dialog.update(Msg::Show(Sheet::Latin), Lang::Ru, &[]);
        dialog.update(Msg::Which(Characters::Russian), Lang::Ru, &[]);
        assert_eq!(dialog.shown.page.sheet, Sheet::Russian, "there is no Latin sheet among these");
    }

    #[test]
    fn a_line_in_the_letters_read_is_shown_and_changes_with_them() {
        let mut dialog = Dialog::new(Lang::Ru, &[]);
        dialog.update(Msg::Read(vec![Err("1.jpg: темно".to_owned())]), Lang::Ru, &[]);
        assert!(dialog.strip.is_none() && dialog.sheets.is_empty());
        dialog.update(Msg::Guide(true), Lang::Ru, &[]);
        dialog.update(Msg::Read(vec![Ok(sheet_with("аеностшьим"))]), Lang::Ru, &[]);
        assert!(!dialog.guide && !dialog.sheets.is_empty(), "the letters are shown at once");
        let before = dialog.strip.as_ref().expect("letters enough").strokes.clone();
        dialog.update(Msg::Take('ш', 0), Lang::Ru, &[]);
        assert_ne!(dialog.strip.as_ref().expect("letters enough").strokes, before);
    }
}
