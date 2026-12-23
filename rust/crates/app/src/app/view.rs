//! How the window is laid out: the note, its sheet and the plotter, where the page of the Python program has them.

use super::*;
use crate::reach::{Kind, arrows};
use crate::tuning::Group;
use iced::widget::{column, row};
use vecscribe_machine::profile::Corner;

use super::desk::{Icon, Motion};

/// So many letters without a shape are told; the rest are counted.
const MISSING: usize = 30;
/// The card of the tour is no narrower.
const CARD: f32 = 300.0;
/// The words on buttons and in fields, and the room around them.
const BUTTON: f32 = 13.5;
const PAD: [u16; 2] = [8, 12];
/// The tables and pictures of the text take no more: the rest of them scrolls.
const LIST: f32 = 132.0;
/// An arrow that moves the pen.
const KEY: f32 = 40.0;

/// A panel beside the sheet: as high as what is in it, and what does not fit scrolls.
fn side<'a>(inner: iced::widget::Column<'a, Message>, width: f32, look: Look) -> Side<'a> {
    let bar = scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(5).scroller_width(5).margin(4));
    Side {
        top: None,
        inner: scrollable(container(inner).padding([14, 16])).direction(bar).style(look::scroll(look)),
        width,
        look,
    }
}

struct Side<'a> {
    /// Stays above what scrolls.
    top: Option<Element<'a, Message>>,
    inner: scrollable::Scrollable<'a, Message>,
    width: f32,
    look: Look,
}

impl<'a> Side<'a> {
    fn id(self, id: &'static str) -> Self {
        Self { inner: self.inner.id(id), ..self }
    }

    fn under(self, top: Element<'a, Message>) -> Self {
        Self { top: Some(top), ..self }
    }
}

impl<'a> From<Side<'a>> for Element<'a, Message> {
    fn from(side: Side<'a>) -> Self {
        let top = side.top.map(|top| container(top).padding(iced::Padding::new(16.0).bottom(0.0)));
        let card = container(column![top, side.inner]).width(side.width).style(look::card(side.look));
        container(card).padding([14.0, 0.0]).into()
    }
}

/// The name of a font of the program: the fonts name themselves in English.
fn font_name(lang: Lang, name: &str) -> String {
    match name.strip_suffix(" (single line)") {
        Some(plain) if lang == Lang::Ru => format!("{plain} (одной линией)"),
        _ => name.to_owned(),
    }
}

/// What a job could not do at its end, in the language of the window.
fn warning(lang: Lang, said: &str) -> String {
    if said.starts_with("the pen may still be down") {
        let words = "Перо могло остаться на бумаге: плата не подтвердила подъём. Проверьте его.";
        lang.own(words, "The pen may still be on the paper: the board did not confirm that it went up. Check it.").to_owned()
    } else if said == "its height is no longer known" {
        lang.own(
            "Высота пера больше не известна. Поднимите его рукой.",
            "The height of the pen is no longer known. Lift it by hand.",
        )
        .to_owned()
    } else {
        said.to_owned()
    }
}

impl App {
    fn blank_page(&self) -> Element<'_, Message> {
        let lang = self.lang;
        let intro =
            text(lang.own("Чистый лист", "A blank page")).size(22).font(look::BOLD).color(iced::color!(0x1d335b)).center();
        let help = text(lang.own(
            "Пишите слева или откройте файл. Здесь вы увидите текст на бумаге.",
            "Type on the left or open a file. This page shows how it will look on paper.",
        ))
        .size(14)
        .color(iced::color!(0x435776))
        .center();
        let write = button(text(lang.own("Начать писать", "Start writing")).size(14).font(look::BOLD))
            .padding([10, 18])
            .style(look::main)
            .on_press(Message::StartWriting);
        let open = button(text(lang.own("Открыть файл", "Open a file")).size(14))
            .padding([9, 12])
            .style(look::paper_button)
            .on_press_maybe((!self.choosing).then_some(Message::Choose(Wanted::File)));
        let actions = row![write, open].spacing(8).align_y(Center).wrap().vertical_spacing(6);
        let menu = column![canvas(Motion::Ink).width(128).height(60), intro, help, actions].spacing(13).align_x(Center);
        let menu = container(menu).max_width(336).padding([20, 22]).style(|_| container::Style {
            background: Some(iced::color!(0xffffff, 0.96).into()),
            border: iced::Border::default().rounded(16.0),
            ..Default::default()
        });
        let cross =
            button(text("×").size(20).line_height(1.0)).padding([4, 9]).style(look::paper_cross).on_press(Message::CloseBlank);
        let tip = container(text(lang.own("Закрыть до следующего запуска", "Close until the next start")).size(12))
            .padding([4, 8])
            .style(look::dialog(self.look));
        let cross = tooltip(cross, tip, tooltip::Position::Bottom).gap(4);
        let menu = stack![menu, container(cross).align_right(Fill).align_top(Fill).padding(8)];
        container(menu).center(Fill).padding(iced::Padding::new(26.0).left(48.0)).into()
    }

    /// Whether the card «Чистый лист» lies on the sheet: there is nothing to see on it, and nobody sent the card away.
    pub(super) fn shows_blank_page(&self) -> bool {
        self.choices.blank_card
            && !self.blank_closed
            && self.sheet.is_empty()
            && self.file.is_none()
            && self.laid.is_some()
            && self.editor.is_empty()
            && self.tour.is_none()
            && !self.sheet.choosing
    }

    pub fn view(&self) -> Element<'_, Message> {
        let sheet: Element<'_, Message> = Element::from(canvas(&self.sheet).width(Fill).height(Fill)).map(Message::Chose);
        let words = self.shows_blank_page().then(|| self.blank_page());
        // a message lies on the sheet, where it hides no button; over a dialog it lies on the window
        let on_sheet = (!self.asks()).then(|| self.message()).flatten().map(|m| {
            let m = container(m).center_x(Fill).padding(16);
            // the card of the tour is at the bottom
            if self.tour.is_some() { m.align_top(Fill).padding(iced::Padding::new(16.0).top(40.0)) } else { m.align_bottom(Fill) }
        });
        let sheet = tour::ring(self.tour.as_ref(), Target::Sheet, stack![sheet, words, on_sheet]);
        let middle = column![sheet, self.foot()];
        let gap = self.layout.gap;
        let panels = (self.layout.left + 2.0 * gap, self.layout.right + 2.0 * gap);
        let edge = |edge, size| edges::strip(edge, size, gap, self.look);
        let desk = row![
            self.compose(),
            edge(Edge::Left, self.layout.left),
            middle,
            edge(Edge::Right, self.layout.right),
            self.plotter()
        ]
        .padding([0.0, gap])
        .height(Fill);
        let desk = stack![canvas(sheet::Mat(self.look)).width(Fill).height(Fill), desk];
        let window = column![self.news(), self.crashed(), desk];
        let lang = self.lang;
        let mut layers: Vec<Element<'_, Message>> = vec![window.into()];
        // the last of the dialogs: what lies under it is out of reach
        let mut top = 0;
        if let Some(tour) = &self.tour {
            let now = self.seen();
            // over the sheet, above its foot, so that it hides no button of the panels; a sheet too narrow for it does not
            // hold it
            layers.push(
                iced::widget::responsive(move |window| {
                    let card = tour.view(lang, self.look, &now).map(Message::Tour);
                    let room = window.width - panels.0 - panels.1 >= CARD;
                    let (left, right) = if room { panels } else { (16.0, 16.0) };
                    let around = iced::Padding { top: 16.0, right, bottom: 84.0, left };
                    container(card).center_x(Fill).align_bottom(Fill).padding(around).into()
                })
                .into(),
            );
        }
        if self.welcome && self.question.is_none() {
            top = layers.len();
            layers.push(veil(self.welcome_view()));
        }
        if self.settings {
            top = layers.len();
            layers.push(veil(self.settings_view()));
        }
        if let Some(dialog) = &self.backup {
            top = layers.len();
            layers.push(veil(dialog.view(lang, self.look, self.plotter_status.connected).map(Message::Backup)));
        }
        if let Some(dialog) = self.own_hand.as_ref().filter(|d| d.open) {
            top = layers.len();
            let busy = self.acting || self.plotter_status.job.running() || self.rest.is_some();
            let free = !busy && self.ready_to_write();
            layers.push(veil(dialog.view(lang, self.look, free, &self.fonts).map(Message::Hand)));
        }
        if let Some(dialog) = &self.keys_dialog {
            top = layers.len();
            layers.push(veil(dialog.view(&self.choices.keys, lang, self.look).map(Message::Keys)));
        }
        if let Some(table) = &self.table {
            top = layers.len();
            layers.push(veil(table.view(lang, self.look).map(Message::Table)));
        }
        if let Some(figure) = &self.figure {
            top = layers.len();
            layers.push(veil(figure.view(lang, self.look).map(Message::Figure)));
        }
        if let Some(samples) = &self.samples {
            let current = self.choices.font.as_deref().unwrap_or(DEFAULT_FONT);
            top = layers.len();
            layers.push(veil(samples.view(lang, self.look, current).map(Message::Samples)));
        }
        if let Some(notes) = self.notebook.view(lang, self.look) {
            top = layers.len();
            layers.push(veil(notes.map(Message::Notes)));
        }
        if let Some(c) = &self.calibration {
            let seen = calibration::Seen {
                lang,
                look: self.look,
                status: &self.plotter_status,
                profile: &self.profile,
                acting: self.acting,
            };
            top = layers.len();
            layers.push(veil(c.view(&seen).map(Message::Calibrate)));
        }
        if let Some(w) = &self.wizard {
            let seen = wizard::Seen {
                lang,
                look: self.look,
                status: &self.plotter_status,
                profile: &self.profile,
                sheet: self.sheet_size(),
            };
            top = layers.len();
            layers.push(veil(w.view(&seen).map(Message::Wizard)));
        }
        let quiet = |label: &'static str, message: Message| {
            button(text(label).size(14)).padding([9, 18]).style(look::quiet(self.look)).on_press(message)
        };
        if let Some(asking) = &self.asking {
            let ask = container(
                column![
                    text(asking.question.as_str()).size(15),
                    row![
                        Space::new().width(Fill),
                        button(text(asking.no.as_str()).size(14))
                            .padding([9, 18])
                            .style(look::quiet(self.look))
                            .on_press(Message::Answer(false)),
                        button(text(asking.yes.as_str()).size(14))
                            .padding([9, 18])
                            .style(look::main)
                            .on_press(Message::Answer(true)),
                    ]
                    .spacing(10),
                ]
                .spacing(18),
            )
            .padding(24)
            .max_width(460)
            .style(look::dialog(self.look));
            top = layers.len();
            layers.push(veil(ask.into()));
        }
        if let Some(dialog) = &self.report {
            top = layers.len();
            layers.push(veil(dialog.view(lang, self.look).map(Message::Report)));
        }
        if let Some(question) = self.question {
            top = layers.len();
            layers.push(veil(legal::ask(question, lang, self.look).map(Message::Legal)));
        }
        if let Some(paper) = &self.paper {
            top = layers.len();
            layers.push(veil(paper.view(lang, self.look, self.stats).map(Message::Legal)));
        }
        if self.closing.is_some() {
            let question = container(
                column![
                    text(lang.own("Лист ещё пишется", "The sheet is still being written")).size(18),
                    text(lang.own(
                        "Если закрыть программу, лист будет отменён: перо поднимется, моторы отпустятся.",
                        "Closing the program cancels the sheet: the pen is lifted and the motors are let go."
                    ))
                    .size(14),
                    row![
                        quiet(lang.own("Пусть дописывает", "Let it finish"), Message::Stay),
                        quiet(lang.own("Отменить и закрыть", "Cancel and close"), Message::CloseAnyway),
                    ]
                    .spacing(10),
                ]
                .spacing(14),
            )
            .padding(24)
            .max_width(460)
            .style(look::dialog(self.look));
            top = layers.len();
            layers.push(veil(question.into()));
        }
        if self.hovering {
            let note = container(text(self.lang.t("dropHere")).size(22)).padding(28).style(look::dialog(self.look));
            layers.push(veil(note.into()));
        }
        if let Some(message) = self.asks().then(|| self.message()).flatten() {
            layers.push(container(message).center_x(Fill).align_bottom(Fill).padding(28).into());
        }
        let all = stack(layers.into_iter().enumerate().map(|(n, layer)| reach::under(n < top, layer)));
        let moves = self.acting || self.plotter_status.job.running();
        reach::heard(
            move |event| match keys::heard(event, &self.choices.keys, self.keys_dialog.as_ref(), moves) {
                Taken::Yes(says) => Taken::Yes(says.map(Message::Key)),
                Taken::No => Taken::No,
            },
            all,
        )
    }

    /// Whether a dialog lies over the window.
    pub(super) fn asks(&self) -> bool {
        self.welcome
            || self.settings
            || self.keys_dialog.is_some()
            || self.backup.is_some()
            || self.own_hand.as_ref().is_some_and(|d| d.open)
            || self.table.is_some()
            || self.figure.is_some()
            || self.samples.is_some()
            || self.notebook.dialog.is_some()
            || self.calibration.is_some()
            || self.wizard.is_some()
            || self.asking.is_some()
            || self.report.is_some()
            || self.question.is_some()
            || self.paper.is_some()
            || self.closing.is_some()
    }

    /// The words that come and go.
    fn message(&self) -> Option<Element<'_, Message>> {
        let (words, bad, n) = self.toast.as_ref()?;
        let colour = if *bad { iced::color!(0xc0271f) } else { iced::color!(0x1d7044) };
        let mut said = row![text(words.as_str()).size(14).color(iced::Color::WHITE)].spacing(12).align_y(Center);
        if let Some((_, id)) = self.toast_undo.as_ref().filter(|(of, _)| of == n) {
            said = said.push(
                button(text(self.lang.t("noteUndo")).size(13))
                    .padding([4, 10])
                    .style(look::on_colour)
                    .on_press(Message::Notes(notebook::Msg::Undo(id.clone()))),
            );
        }
        let message = container(said).padding([10, 16]).max_width(520).style(move |_| container::Style {
            background: Some(colour.into()),
            border: iced::Border::default().rounded(8.0),
            ..container::Style::default()
        });
        Some(message.into())
    }

    /// The settings of the window: how it looks and speaks.
    fn settings_view(&self) -> Element<'_, Message> {
        let lang = self.lang;
        // the chosen one stands out
        let one = |label: &'static str, message: Message, on: bool| {
            button(text(label).size(13).center())
                .padding([8, 12])
                .style(if on { look::main } else { look::quiet_button(self.look) })
                .on_press(message)
        };
        let pair = |a: (&'static str, Message, bool), b: (&'static str, Message, bool)| {
            row![one(a.0, a.1, a.2), one(b.0, b.1, b.2)].spacing(8)
        };
        let line = |label: &'static str, choice: iced::widget::Row<'static, Message>| {
            row![text(label).size(14).width(Fill), choice].spacing(16).align_y(Center)
        };
        let ru = lang == Lang::Ru;
        let mm = self.choices.units == Units::Mm;
        let head = row![
            text(lang.own("Настройки", "Settings")).size(19).width(Fill),
            button(text(lang.t("close")).size(14))
                .padding([8, 16])
                .style(look::quiet(self.look))
                .on_press(Message::CloseSettings),
        ]
        .padding(iced::Padding::new(0.0).right(14.0))
        .align_y(Center);
        let rows = container(
            column![
                line(
                    lang.own("Оформление", "Look"),
                    row![
                        one(lang.own("Как в системе", "As the system"), Message::SetLook(None), self.choices.look.is_none()),
                        one(
                            lang.own("Светлое", "Light"),
                            Message::SetLook(Some(Look::Light)),
                            self.choices.look == Some(Look::Light)
                        ),
                        one(
                            lang.own("Тёмное", "Dark"),
                            Message::SetLook(Some(Look::Dark)),
                            self.choices.look == Some(Look::Dark)
                        ),
                    ]
                    .spacing(8),
                ),
                line(
                    lang.own("Язык", "Language"),
                    pair(("Русский", Message::SetLang(Lang::Ru), ru), ("English", Message::SetLang(Lang::En), !ru)),
                ),
                line(
                    lang.own("Единицы", "Units"),
                    pair(
                        (lang.own("Миллиметры", "Millimetres"), Message::SetUnits(Units::Mm), mm),
                        (lang.own("Дюймы", "Inches"), Message::SetUnits(Units::Inches), !mm),
                    ),
                ),
                self.scale_view(),
                self.sizes_view(),
                line(
                    lang.own("Подсказка на чистом листе", "Hint on a blank page"),
                    pair(
                        (lang.own("Показывать", "Show"), Message::BlankCard(true), self.choices.blank_card),
                        (lang.own("Не показывать", "Hide"), Message::BlankCard(false), !self.choices.blank_card),
                    ),
                ),
                line(
                    Deed::Keys.name(lang),
                    row![
                        button(text(lang.own("Посмотреть и изменить", "See and change")).size(13).center())
                            .padding([8, 12])
                            .style(look::quiet(self.look))
                            .on_press(Message::OpenKeys)
                    ],
                ),
                line(
                    lang.own("Резервная копия", "Backup"),
                    row![
                        one(lang.own("Сохранить", "Save"), Message::Backup(crate::backup::Msg::Save), false),
                        one(lang.own("Вернуть из копии", "Put back"), Message::Choose(Wanted::Backup), false),
                    ]
                    .spacing(8),
                ),
                self.sleep_view(),
                self.about_view(),
            ]
            .spacing(20),
        )
        .padding(iced::Padding::new(0.0).right(14.0));
        // in a low window the rows scroll under the name of the dialog
        let bar = scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(5).scroller_width(5));
        let rows = scrollable(rows).direction(bar).style(look::scroll(self.look));
        container(column![head, rows].spacing(20))
            .padding(iced::Padding::new(22.0).right(8.0))
            .max_width(520)
            .style(look::dialog(self.look))
            .into()
    }

    /// How the panels are pulled, and the way back to their usual sizes.
    fn sizes_view(&self) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let how = lang.own(
            "Потяните за чёрточку у края панели или под окном текста.",
            "Pull the short line at the edge of a panel or under the text field.",
        );
        let pulled = self.choices.panels != crate::app::Panels::default();
        column![
            row![
                text(lang.own("Размеры панелей", "Sizes of the panels")).size(14).width(Fill),
                button(text(lang.own("Вернуть обычные", "Usual sizes")).size(13).center())
                    .padding([8, 12])
                    .style(look::quiet(look))
                    .on_press_maybe(pulled.then_some(Message::UsualSizes)),
            ]
            .spacing(16)
            .align_y(Center),
            text(how).size(12).color(look.soft()),
        ]
        .spacing(8)
        .into()
    }

    /// How big everything in the window is.
    fn scale_view(&self) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let chosen = self.choices.scale;
        let one = |&percent: &u32| {
            button(text(format!("{percent} %")).size(13).center())
                .padding([8, 12])
                .style(if percent == chosen { look::main } else { look::quiet_button(look) })
                .on_press(Message::SetScale(percent))
                .into()
        };
        let choice = row(desk::SCALES.iter().map(one)).spacing(8);
        let line = row![text(lang.own("Масштаб", "Scale")).size(14).width(Fill), choice].spacing(16).align_y(Center);
        let now = (self.scale * 100.0).round() as u32;
        let less = (now < chosen).then(|| {
            let (n, all) = (now.to_string(), chosen.to_string());
            let words = lang.own(
                "Сейчас помещается только {n} %. Увеличьте окно, и станет {all} %.",
                "Only {n} % fits now. Make the window bigger to get {all} %.",
            );
            text(i18n::fill(words.to_owned(), &[("n", n), ("all", all)])).size(12).color(look.soft())
        });
        column![line, less].spacing(8).into()
    }

    /// When the plotter lets its motors go by itself.
    fn sleep_view(&self) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let kept = self.choices.sleep_minutes.to_string();
        let typed = self.sleep_typed.as_deref().unwrap_or(&kept);
        let wrong = kept::sleep_minutes(typed).is_none();
        let field = text_input("", typed)
            .on_input(Message::SleepMinutes)
            .size(14)
            .padding([7, 10])
            .width(58)
            .align_x(Center)
            .style(look::number(look, wrong));
        let rule = lang.own("от 1 до 90 минут", "1 to 90 minutes");
        let how = lang.own(
            "Если ничего не печатать и не трогать программу, плоттер отпустит моторы. Перед следующей печатью ноль ставится \
             заново. Лист на паузе ждёт 90 минут, потом его можно дописать.",
            "With nothing drawn and the program not touched, the plotter lets its motors go. Set the zero again before the \
             next sheet. A paused sheet waits for 90 minutes and can be finished later.",
        );
        column![
            row![
                text(lang.own("Сон плоттера через", "The plotter sleeps after")).size(14).width(Fill),
                field,
                text(rule).size(13).color(if wrong { look.bad() } else { look.soft() }),
            ]
            .spacing(10)
            .align_y(Center),
            text(how).size(12).color(look.soft()),
        ]
        .spacing(8)
        .into()
    }

    /// «Вышла версия …» across the top of the window, with the way to its page.
    fn news(&self) -> Element<'_, Message> {
        let Some(release) = self.updates.news() else { return Space::new().into() };
        let lang = self.lang;
        container(
            row![
                text(lang.tf("newVersion", &[("v", release.version.clone())])).size(14),
                button(text(lang.t("getIt")).size(13)).padding([5, 14]).style(look::main).on_press(Message::OpenRelease),
                Space::new().width(Fill),
                button(text(lang.own("Не сейчас", "Not now")).size(13))
                    .padding([5, 12])
                    .style(look::quiet(self.look))
                    .on_press(Message::HideNews),
            ]
            .spacing(14)
            .align_y(Center),
        )
        .padding([7, 18])
        .width(Fill)
        .style(look::news(self.look))
        .into()
    }

    /// What is known of newer versions and how they are looked for: the page's «Обновления».
    fn updates_view(&self) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let (key, version) = self.updates.said();
        let said = match version {
            Some(v) => lang.tf(key, &[("v", v.to_owned())]),
            None => lang.t(key),
        };
        let checking = self.updates.checking();
        let check = if checking { lang.own("Проверяю…", "Checking…").to_owned() } else { lang.t("checkUpdate") };
        let mut buttons = row![
            button(text(check).size(BUTTON))
                .padding(PAD)
                .style(look::quiet(look))
                .on_press_maybe((!checking).then_some(Message::CheckUpdate))
        ]
        .spacing(8);
        if self.updates.newer().is_some() {
            buttons = buttons
                .push(button(text(lang.t("getIt")).size(BUTTON)).padding(PAD).style(look::main).on_press(Message::OpenRelease));
        }
        column![
            text(said).size(12).color(look.soft()),
            buttons,
            checkbox(self.choices.check_updates).label(lang.t("autoCheck")).text_size(BUTTON).on_toggle(Message::AutoCheck),
        ]
        .spacing(10)
        .into()
    }

    /// The terms, the policy and the licences; the statistics, if there are any; a way to tell of a problem.
    fn about_view(&self) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let small = |label: &'static str, message: Message| {
            button(text(label).size(13)).padding([6, 14]).style(look::quiet(look)).on_press(message)
        };
        let read = |paper| Message::Legal(legal::Msg::Open(paper));
        let mut about = column![
            text(lang.own("О программе", "About")).size(14),
            row![
                small(lang.own("Соглашение", "Terms of use"), read(Paper::Terms)),
                small(lang.own("Конфиденциальность", "Privacy"), read(Paper::Privacy)),
                small(lang.own("Лицензии", "Licences"), Message::Licences),
            ]
            .spacing(8),
        ]
        .spacing(8);
        if self.stats.is_some() {
            let allowed = self.stats_allowed == Some(true);
            about = about.push(
                row![
                    checkbox(allowed)
                        .label(lang.own("Отправлять статистику", "Send statistics"))
                        .text_size(13)
                        .on_toggle(|on| Message::Legal(legal::Msg::Stats(on))),
                    Space::new().width(Fill),
                    small(lang.own("Что отправляется", "What is sent"), Message::WhatIsSent),
                ]
                .align_y(Center),
            );
        }
        about.push(small(lang.own("Сообщить о проблеме", "Report a problem"), Message::OpenReport)).into()
    }

    /// The program ended with an error the last time: told across the top of the window until it is answered.
    fn crashed(&self) -> Element<'_, Message> {
        if self.crash.is_none() {
            return Space::new().into();
        }
        let lang = self.lang;
        container(
            row![
                text(lang.own("В прошлый раз в программе случилась ошибка", "The program ran into an error last time")).size(14),
                button(text(lang.own("Сообщить", "Report it")).size(13))
                    .padding([5, 14])
                    .style(look::main)
                    .on_press(Message::OpenReport),
                Space::new().width(Fill),
                button(text(lang.own("Не нужно", "No need")).size(13))
                    .padding([5, 12])
                    .style(look::quiet(self.look))
                    .on_press(Message::ForgetCrash),
            ]
            .spacing(14)
            .align_y(Center),
        )
        .padding([7, 18])
        .width(Fill)
        .style(look::news(self.look))
        .into()
    }

    /// A label, with its unit if it has one.
    fn label(&self, key: &str) -> Element<'_, Message> {
        text(self.choices.units.t(self.lang, key)).size(12).color(self.look.soft()).into()
    }

    /// The tour offered at the first start, once the terms are accepted.
    fn welcome_view(&self) -> Element<'_, Message> {
        let lang = self.lang;
        container(
            column![
                text(lang.t("tWelcome")).size(20),
                text(lang.t("tWelcomeText")).size(14),
                row![
                    Space::new().width(Fill),
                    button(text(lang.t("tWelcomeSkip")).size(14))
                        .padding([8, 16])
                        .style(look::quiet(self.look))
                        .on_press(Message::NoTour),
                    button(text(lang.t("tWelcomeStart")).size(14))
                        .padding([8, 16])
                        .style(look::main)
                        .on_press(Message::StartTour),
                ]
                .spacing(8),
            ]
            .spacing(16),
        )
        .padding(24)
        .width(460)
        .style(look::dialog(self.look))
        .into()
    }

    /// The left panel, in the order of the page: the note, its text, what goes into it, the font, the sheet, the hand.
    fn compose(&self) -> Element<'_, Message> {
        let (lang, look, c) = (self.lang, self.look, &self.choices);
        let lit = self.tour.as_ref();
        let wide = |label: String, message: Option<Message>| {
            button(text(label).size(BUTTON).width(Fill).center())
                .padding(PAD)
                .width(Fill)
                .style(look::quiet(look))
                .on_press_maybe(message)
        };
        let link = |label: String, message: Option<Message>| {
            button(text(label).size(BUTTON)).padding(PAD).style(look::link).on_press_maybe(message)
        };
        let hint = |words: String| text(words).size(12).color(look.soft());
        let free = !self.choosing;
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        let icon = (self.layout.left >= 300.0).then(|| Icon::Note.view(20.));
        let head = self.notebook.head(lang, look, icon).map(Message::Notes);
        // the text field, the edge it is pulled by, and the ways to put something in it
        let mut field = column![];
        if let Some(f) = &self.file {
            // the file stands where the text stood; the text comes back when the file is taken away
            let name = container(text(f.name.as_str()).size(14)).padding(12).width(Fill).style(look::note(look.line()));
            parts.push(tour::ring(lit, Target::Text, name));
        } else {
            if self.tools_on() {
                parts.push(self.tool_bar());
            }
            if let Some(seek) = &self.seek {
                parts.push(seek.view(lang, look).map(Message::Seek));
            }
            field = field.push(tour::ring(lit, Target::Text, self.text_field()));
            field = field.push(edges::strip(Edge::Text, self.layout.editor, self.layout.gap, look));
        }
        let insert = |icon: Icon, name: String, action: Option<Message>| {
            let item = row![icon.view(18.0), text(name).size(BUTTON)].spacing(7).align_y(Center);
            button(container(item).center_x(Fill)).padding([8, 6]).style(look::quiet(look)).width(Fill).on_press_maybe(action)
        };
        let mut open = column![
            tooltip(
                insert(Icon::Folder, lang.t("openFile"), free.then_some(Message::Choose(Wanted::File))),
                container(text(self.drop_hint()).size(12)).padding([4, 8]).max_width(300).style(look::dialog(look)),
                tooltip::Position::Top,
            )
            .gap(4)
        ]
        .spacing(7);
        if self.tools_on() {
            open = open.push(
                row![
                    insert(Icon::Table, lang.own("Таблица", "Table").to_owned(), Some(Message::OpenTable(None))),
                    insert(
                        Icon::Photo,
                        lang.own("Рисунок", "Picture").to_owned(),
                        free.then_some(Message::Choose(Wanted::Pictures))
                    ),
                ]
                .spacing(8),
            );
        }
        if self.file.is_some() {
            open = open.push(link(lang.t("clearFile"), Some(Message::BackToText)));
        }
        parts.push(field.push(open).into());
        parts.extend(self.inserted());
        if let Some(f) = &self.file {
            parts.push(self.file_settings(f));
        }
        parts.push(
            row![Icon::Page.view(19.), text(lang.own("Оформление", "Page style")).size(15).font(look::BOLD)]
                .spacing(8)
                .align_y(Center)
                .padding(iced::Padding::new(0.).top(7.))
                .into(),
        );
        let font_key = c.font.clone().unwrap_or_else(|| DEFAULT_FONT.to_owned());
        let fonts: Vec<Choice> = self
            .fonts
            .iter()
            .map(|f| {
                let label = if f.origin == FontOrigin::User {
                    format!("{} ({})", f.name, lang.t("mine"))
                } else {
                    font_name(lang, &f.name)
                };
                Choice::new(f.id.clone(), label)
            })
            .collect();
        let font = fonts.iter().find(|f| f.key == font_key).cloned();
        let mine = self.fonts.iter().any(|f| f.id == font_key && f.origin == FontOrigin::User);
        parts.push(
            row![
                column![self.label("font"), self.pick(fonts, font, Message::Font)].spacing(4).width(iced::FillPortion(8)),
                wide(lang.t("fontSamples"), Some(Message::OpenSamples)).width(iced::FillPortion(5)),
            ]
            .spacing(10)
            .align_y(iced::Bottom)
            .into(),
        );
        let hand = Some(Message::Hand(crate::own_hand::Msg::Open));
        parts.push(insert(Icon::Pen, lang.own("Писать моим почерком", "Write in my handwriting").to_owned(), hand).into());
        parts.push(self.tuning.manners(c, lang, look).map(Message::Tune));
        let papers: Vec<Choice> =
            SheetSpec::NAMES.iter().map(|n| Choice { key: (*n).to_owned(), label: lang.t(&format!("s.{n}")) }).collect();
        let paper = papers.iter().find(|p| p.key == c.sheet).cloned();
        let paper = column![
            column![self.label("sheet"), self.pick(papers, paper, Message::Paper)].spacing(4),
            self.tuning.sheet(c, lang, look).map(Message::Tune),
        ]
        .spacing(10);
        parts.push(tour::ring(lit, Target::Paper, paper));
        parts.push(
            row![
                checkbox(c.from_zero).label(lang.t("fromZero")).text_size(BUTTON).width(Fill).on_toggle(Message::FromZero),
                self.tuning.skip(c, lang, look).map(Message::Tune),
            ]
            .spacing(10)
            .align_y(Center)
            .into(),
        );
        let formats = vec![
            Choice { key: "markdown".to_owned(), label: "Markdown".to_owned() },
            Choice { key: "plain".to_owned(), label: lang.t("plainText") },
        ];
        let format = formats.iter().find(|f| f.key == kept::format_name(self.format)).cloned();
        parts.push(column![self.label("format"), self.pick(formats, format, Message::Format)].spacing(4).into());
        // the groups that open, with a line above each
        let group = |group: Group, name: String| self.tuning.summary(group, name, look).map(Message::Tune);
        let mut groups = column![
            group(Group::Grid, lang.t("gridAndMargins")),
            self.tuning.fields_of(Group::Grid, c, lang, look).map(|e| e.map(Message::Tune)),
            group(Group::Hand, lang.t("hand")),
            self.tuning.fields_of(Group::Hand, c, lang, look).map(|e| e.map(Message::Tune)),
            group(Group::Pens, lang.own("Ручки", "Pens").to_owned()),
            self.tuning.is_open(Group::Pens).then(|| pens::view(&c.pens, lang, look).map(Message::Pens)),
            group(Group::Font, lang.own("Свой шрифт", "Your own font").to_owned()),
        ]
        .spacing(10);
        if self.tuning.is_open(Group::Font) {
            let add = (free && !self.adding_font).then_some(Message::Choose(Wanted::Font));
            let remove = mine.then(|| link(lang.t("removeFont"), Some(Message::RemoveFont)));
            groups = groups.push(column![hint(lang.t("ownFontHint")), wide(lang.t("chooseTtf"), add), remove].spacing(10));
        }
        groups = groups.push(group(Group::Updates, format!("{} {}", lang.t("updates"), update::VERSION)));
        if self.tuning.is_open(Group::Updates) {
            groups = groups.push(self.updates_view());
        }
        parts.push(groups.into());
        side(column(parts).spacing(10), self.layout.left, look).id(TUNING).under(head).into()
    }

    /// A list to choose from, as wide as its place.
    fn pick(&self, of: Vec<Choice>, chosen: Option<Choice>, say: impl Fn(Choice) -> Message + 'static) -> Element<'_, Message> {
        arrows(Kind::List, pick_list(of, chosen, say).width(Fill).text_size(BUTTON).padding(PAD).style(look::pick(self.look)))
    }

    /// What can be dropped on the window now.
    fn drop_hint(&self) -> &'static str {
        if self.tools_on() && !self.editor.is_empty() {
            self.lang.own(
                "Можно и перетащить в окно: фото и чертежи встанут в текст, файлы и шрифты TTF откроются",
                "Or drop it on the window: photos and drawings go into the text, files and TTF fonts open",
            )
        } else {
            self.lang.own(
                "Файл, фото, чертёж или шрифт TTF можно и перетащить в окно",
                "A file, photo, drawing or TTF font can be dropped on the window too",
            )
        }
    }

    /// What can be set for the file that is open.
    fn file_settings(&self, f: &OpenFile) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let wide = |label: String, message: Option<Message>| {
            button(text(label).size(BUTTON).width(Fill).center())
                .padding(PAD)
                .width(Fill)
                .style(look::quiet(look))
                .on_press_maybe(message)
        };
        let mut rows = column![].spacing(10);
        if work::has_text(&f.name, f.mode) {
            rows = rows.push(wide(lang.t("editFile"), Some(Message::EditFile)));
        }
        if work::has_pictures(&f.name, f.mode) {
            rows =
                rows.push(checkbox(f.pictures).label(lang.t("filePictures")).text_size(BUTTON).on_toggle(Message::FilePictures));
        }
        if let Some(pages) = work::has_pages(&f.name) {
            let name = if pages == work::Pages::Book { "bookSheets" } else { "pdfPages" };
            let field = text_input(&lang.t("pdfPagesHint"), &f.pages).on_input(Message::FilePages).size(BUTTON).padding(PAD);
            rows = rows.push(column![self.label(name), field.style(look::input(look))].spacing(4));
            if pages == work::Pages::Pdf {
                let modes: Vec<Choice> = PdfMode::ALL.iter().map(|m| Choice::new(m.key().to_owned(), lang.t(m.key()))).collect();
                let chosen = modes.iter().find(|c| c.key == f.mode.key()).cloned();
                rows = rows.push(column![self.label("pdfMode"), self.pick(modes, chosen, Message::FileMode)].spacing(4));
            }
        }
        if work::is_photo(&f.name) {
            let chosen = self.laid.as_ref().and_then(|laid| laid.mode);
            let read = lang.t(if self.reading { "readingText" } else { "readText" });
            rows = rows
                .push(self.opened.photo_view(lang, look, chosen).map(Message::Opened))
                .push(wide(read, (!self.reading).then_some(Message::ReadText)))
                .push(text(lang.t("readTextHint")).size(12).color(look.soft()));
        } else if work::is_drawn(&f.name, f.mode) {
            rows = rows.push(self.opened.drawing_view(lang, look).map(Message::Opened));
        }
        rows.into()
    }

    /// The text of the note, with the keys of the formatting bar.
    fn text_field(&self) -> Element<'_, Message> {
        let lang = self.lang;
        let tools = self.tools_on();
        let keys = &self.choices.keys;
        text_editor(&self.editor)
            .id(EDITOR)
            .placeholder(lang.own("Введите или вставьте текст…", "Type or paste your text…"))
            // a word longer than the line would run out of the field, over the sheet
            .wrapping(text::Wrapping::WordOrGlyph)
            .on_action(Message::Edited)
            .key_binding(move |press| editor_key(press, tools, keys))
            .highlight_with::<seek::Painter>(self.coloured(), seek::paint)
            .padding(12)
            .size(15)
            .height(self.layout.editor)
            .style(look::editor(self.look))
            .into()
    }

    /// The formatting bar above the editor and the formula palette under it, for Markdown typed here.
    fn tool_bar(&self) -> Element<'_, Message> {
        if !self.tools_on() {
            return Space::new().into();
        }
        let (lang, look) = (self.lang, self.look);
        let tip = |words: String| container(text(words).size(12)).padding([4, 8]).style(look::dialog(look));
        let bar = |&tool: &Tool| {
            let (face, key) = tool.face();
            let keys: Vec<String> =
                Deed::all().filter(|d| d.tool() == Some(tool)).filter_map(|d| self.choices.keys.shown(d, lang)).collect();
            let name = if keys.is_empty() { lang.t(key) } else { format!("{} ({})", lang.t(key), keys.join(", ")) };
            let pressed = tool == Tool::Formula && self.palette.is_some();
            // the letters show what they do, as on the page
            let face: Element<'static, Message> = match tool {
                Tool::Bold => text(face).size(13).font(look::BOLD).width(Fill).center().into(),
                Tool::Italic => text(face).size(13).font(look::ITALIC).width(Fill).center().into(),
                Tool::Strike => {
                    let struck: iced::widget::text::Rich<'static, (), Message> =
                        iced::widget::rich_text![iced::widget::span(face).strikethrough(true)];
                    container(struck.size(13)).center_x(Fill).into()
                }
                Tool::Graph => text(lang.own("График", "Graph")).size(12.5).width(Fill).center().into(),
                Tool::Formula => text(lang.t("fmPalette")).size(12.5).width(Fill).center().into(),
                Tool::Tasks => text("☑").size(14).width(Fill).center().into(),
                _ => text(face).size(14).width(Fill).center().into(),
            };
            let b = button(face)
                .padding([6, 0])
                .width(Fill)
                .style(if pressed { look::main } else { look::plain })
                .on_press(Message::Mark(tool));
            let width = match tool {
                Tool::Graph => 8,
                Tool::Formula => 10,
                _ => 5,
            };
            Element::from(container(tooltip(b, tip(name), tooltip::Position::Bottom).gap(4)).width(iced::FillPortion(width)))
        };
        let find = button(container(Icon::Find.view(16.0)).center_x(Fill))
            .padding([6, 0])
            .width(Fill)
            .style(if self.seek.is_some() { look::quiet_button(look) } else { look::plain })
            .on_press(Message::Seek(if self.seek.is_some() { seek::Msg::Close } else { seek::Msg::Open }));
        let keys = self.choices.keys.shown(Deed::Find, lang).map_or_else(String::new, |keys| format!(" ({keys})"));
        let name = tip(format!("{}{keys}", Deed::Find.name(lang)));
        let find = container(tooltip(find, name, tooltip::Position::Bottom).gap(4)).width(iced::FillPortion(5));
        let tools =
            column![row(Tool::ALL[..7].iter().map(bar)).push(find).spacing(2), row(Tool::ALL[7..].iter().map(bar)).spacing(2)]
                .spacing(2);
        let mut all = column![container(tools).padding(4).style(look::well(look))].spacing(8);
        if let Some(shown) = self.palette {
            let groups = marks::formula_groups();
            let tabs = groups.iter().enumerate().map(|(i, (key, _))| {
                Element::from(
                    button(text(lang.t(key)).size(11))
                        .padding([3, 6])
                        .style(if i == shown { look::main } else { look::quiet_button(look) })
                        .on_press(Message::Palette(Some(i))),
                )
            });
            let close = button(text("×").size(13)).padding([1, 7]).style(look::quiet(look)).on_press(Message::Palette(None));
            let close = tooltip(close, tip(lang.t("fmClose")), tooltip::Position::Bottom).gap(4);
            let items = groups.get(shown).map(|g| g.1.clone()).unwrap_or_default();
            let buttons = items.into_iter().enumerate().map(|(i, t)| {
                let b =
                    button(text(t.face).size(13)).padding([3, 7]).style(look::quiet(look)).on_press(Message::Template(shown, i));
                let name = t.name.map_or_else(|| t.tex.trim().to_owned(), |key| lang.t(key));
                Element::from(tooltip(b, tip(name), tooltip::Position::Bottom).gap(4))
            });
            all = all.push(
                container(
                    column![
                        row![row(tabs).spacing(3).width(Fill).wrap().vertical_spacing(3), close].spacing(4),
                        row(buttons).spacing(3).wrap().vertical_spacing(3),
                    ]
                    .spacing(6),
                )
                .padding(6)
                .style(look::panel(look)),
            );
        }
        all.into()
    }

    /// The tables and the pictures of the text, to change them; many of them scroll by themselves.
    fn inserted(&self) -> Option<Element<'_, Message>> {
        if !self.tools_on() {
            return None;
        }
        let (lang, look) = (self.lang, self.look);
        let (written, _, _) = self.marked();
        let tip = |words: String| container(text(words).size(12)).padding([4, 8]).style(look::dialog(look));
        let chip = |label: String, hint: &str, message: Message| {
            let b = button(text(label).size(12.5)).padding([5, 10]).style(look::quiet(look)).on_press(message);
            Element::from(tooltip(b, tip(lang.t(hint)), tooltip::Position::Bottom).gap(4))
        };
        let mut items: Vec<Element<'_, Message>> = Vec::new();
        for (n, found) in tabler::tables_of(&written).iter().enumerate() {
            let m = &found.model;
            let size = format!("{}×{}", m.rows.len(), m.columns());
            let mut label = lang.tf("tableName", &[("n", (n + 1).to_string()), ("size", size)]);
            let name: String = m.first_text().chars().take(18).collect();
            if !name.is_empty() {
                label = format!("{label} · {name}");
            }
            items.push(chip(label, "tableEdit", Message::OpenTable(Some(n))));
        }
        for (n, (at, figure)) in figures::pictures_of(&written).iter().enumerate() {
            let name = if figure.caption.is_empty() { &figure.name } else { &figure.caption };
            let label: String =
                lang.tf("pictureName", &[("n", (n + 1).to_string()), ("name", name.clone())]).chars().take(40).collect();
            items.push(chip(label, "pictureEdit", Message::OpenFigure(*at)));
        }
        if items.is_empty() {
            return None;
        }
        let bar = scrollable::Direction::Vertical(scrollable::Scrollbar::new().width(5).scroller_width(5).spacing(6));
        let all =
            scrollable(row(items).spacing(6).wrap().vertical_spacing(6)).direction(bar).width(Fill).style(look::scroll(look));
        Some(container(all).max_height(LIST).into())
    }

    /// Under the sheet: its number, how near it is seen, what it takes, and what it cannot show.
    fn foot(&self) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let soft = look.soft();
        let small = |label: String, message: Option<Message>| {
            button(text(label).size(13)).padding([5, 9]).style(look::quiet(look)).on_press_maybe(message)
        };
        let hinted = |b, hint: &str| {
            let tip = container(text(lang.t(hint)).size(12)).padding([4, 8]).style(look::dialog(look));
            Element::from(tooltip(b, tip, tooltip::Position::Top).gap(4))
        };
        let link = |label: String, message: Message| {
            let words = iced::widget::rich_text![iced::widget::span::<(), _>(label).underline(true)].size(13);
            button(words).padding([5, 4]).style(look::plain).on_press(message)
        };
        let mut line: Vec<Element<'_, Message>> = Vec::new();
        let sheets = self.sheets();
        if sheets > 1 {
            // the first, the last and those around the one shown
            let running = self.plotter_status.job.running();
            let mut numbers = row![].spacing(4).align_y(Center);
            let mut last = None;
            for i in (0..sheets).filter(|&i| i == 0 || i + 1 == sheets || i.abs_diff(self.page) <= 2) {
                if last.is_some_and(|l| l + 1 < i) {
                    numbers = numbers.push(text("…").size(13).color(soft));
                }
                last = Some(i);
                let on = i == self.page;
                let b = button(text((i + 1).to_string()).size(13).center())
                    .padding([5, 10])
                    .style(if on { look::main } else { look::quiet_button(look) })
                    .on_press_maybe((on || !running).then_some(Message::Page(i)));
                numbers = numbers.push(b);
            }
            line.push(numbers.into());
        }
        let zoom = self.sheet.zoom();
        line.push(
            row![
                hinted(small("−".to_owned(), (zoom > 1.0).then_some(Message::Zoom(-1))), "zoomOut"),
                hinted(
                    button(text(format!("{} %", (zoom * 100.0).round())).size(13).center())
                        .width(64)
                        .padding([5, 4])
                        .style(look::quiet(look))
                        .on_press(Message::Zoom(0)),
                    "zoomReset"
                ),
                hinted(
                    small("+".to_owned(), (zoom < sheet::STEPS_NEAR[sheet::STEPS_NEAR.len() - 1]).then_some(Message::Zoom(1))),
                    "zoomIn"
                ),
            ]
            .spacing(3)
            .into(),
        );
        let mut notes: Vec<Element<'_, Message>> = Vec::new();
        let warn = look.warn();
        let note = |words: String, colour: iced::Color| {
            Element::from(container(text(words).size(13).color(colour)).padding([8, 12]).style(look::note(colour)))
        };
        if self.shown_run != self.run {
            line.push(text(lang.own("Раскладываю…", "Laying out…")).size(13).color(soft).into());
        } else if let Some(laid) = &self.laid {
            let strokes = laid.sheets.get(self.page).is_some_and(|s| !s.is_empty());
            if !strokes && self.page + 1 < sheets {
                let full = lang.tf("sheetFull", &[("i", (self.page + 2).to_string())]);
                line.push(text(full).size(13).color(soft).into());
            }
            if let (Some(facts), true, None) = (self.facts, strokes, &self.rest) {
                let mut words = lang.tf("facts", &[("strokes", facts.strokes.to_string()), ("time", clock(facts.seconds))]);
                if facts.changes > 0 {
                    words += &i18n::fill(
                        lang.own(" · смен ручки: {n}", " · pen changes: {n}").to_owned(),
                        &[("n", facts.changes.to_string())],
                    );
                }
                if let Some(scale) = laid.scale {
                    words += " · ";
                    words += &lang.tf("factsScale", &[("scale", ratio(scale))]);
                }
                if let Some((run, Some(total))) = self.totals
                    && run == self.shown_run
                {
                    words += " · ";
                    words += &lang.tf("factsTotal", &[("n", sheets.to_string()), ("time", clock(total))]);
                }
                line.push(text(words).size(13).color(soft).into());
            }
            if strokes && self.rest.is_none() && !self.plotter_status.job.running() {
                let active = self.sheet.choosing || self.part_box().is_some();
                line.push(link(lang.t(if active { "partWhole" } else { "partChoose" }), Message::Part).into());
            }
            if self.may_save() {
                line.push(link(lang.t("download"), Message::SaveGcode).into());
            }
            if self.may_save_all() {
                let link = link(lang.own("Скачать PDF", "Download PDF").to_owned(), Message::SavePdf);
                let all = lang
                    .own("Все листы одним файлом, чтобы напечатать или отправить", "All sheets in one file, to print or to send");
                let tip = container(text(all).size(12)).padding([4, 8]).style(look::dialog(look));
                line.push(tooltip(link, tip, tooltip::Position::Top).gap(4).into());
            }
            if self.sheet.choosing {
                notes.push(note(lang.t("partHint"), look.text()));
            }
            if let Some((said, other)) = self.look_note() {
                let words = row![text(said).size(13), small(other, Some(Message::LookOther))].spacing(10).align_y(Center);
                notes.push(container(words).padding([6, 12]).style(look::note(look.line())).into());
            }
            if let Some(said) = self.beyond(laid) {
                // without a plotter it says that one is wanted
                let free = !self.plotter_status.job.running() && !self.acting;
                let again = small(lang.t("measureField"), free.then_some(Message::OpenWizard(Stage::Field)));
                let words = column![text(said).size(13), again].spacing(8);
                notes.push(container(words).padding([8, 12]).style(look::note(look.line())).into());
            }
            if !laid.missing.is_empty() {
                let mut list = laid.missing.iter().take(MISSING).cloned().collect::<Vec<_>>().join(" ");
                if let Some(more) = laid.missing.len().checked_sub(MISSING).filter(|&n| n > 0) {
                    list += &format!(" {} {more}", lang.own("… и ещё", "… and more:"));
                }
                notes.push(note(lang.tf("missing", &[("list", list)]), warn));
            }
            for (what, n) in &laid.left_out {
                notes.push(note(lang.tf(&format!("leftOut.{what}"), &[("n", n.to_string())]), warn));
            }
            for problem in &laid.problems {
                notes.push(note(explain(lang, problem), warn));
            }
        }
        if let Some(refused) = &self.refused {
            notes.push(note(explain(lang, refused), look.bad()));
        }
        if let Some(told) = &self.told {
            notes.push(note(told.clone(), look.bad()));
        }
        let controls = row(line).spacing(10).align_y(Center).wrap().vertical_spacing(6);
        let dock = container(controls).padding([7, 10]).style(look::card(look));
        let mut all = column![container(dock).center_x(Fill)]
            .spacing(8)
            .align_x(Center)
            .padding(iced::Padding::new(0.0).top(10).bottom(14));
        if !notes.is_empty() {
            let notes = column(notes).spacing(6).align_x(Center).width(Fill);
            all = all.push(container(look::scrolled(notes, self.look)).max_height(150));
        }
        all.into()
    }

    /// The right panel, in the order of the page: the port, the three steps, the writing, the moves.
    fn plotter(&self) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let s = &self.plotter_status;
        let soft = look.soft();
        let quiet = |label: String, message: Option<Message>| {
            button(text(label).size(BUTTON).width(Fill).center())
                .padding(PAD)
                .width(Fill)
                .style(look::quiet(look))
                .on_press_maybe(message)
        };
        let hint = |words: String| Element::from(text(words).size(12).color(soft));
        let free = !self.acting && !s.job.running();
        let lit = self.tour.as_ref();
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        let mut ports: Vec<Choice> = self.ports.iter().map(|p| Choice::new(p.port.clone(), port_label(lang, p))).collect();
        ports.push(Choice::new(OTHER.to_owned(), lang.t("otherPort")));
        let shown = if s.connected && !s.port.is_empty() { Some(&s.port) } else { self.port.as_ref() };
        // a typed port is shown by itself
        let chosen =
            shown.map(|k| {
                ports.iter().find(|c| &c.key == k).cloned().unwrap_or_else(|| {
                    Choice::new(k.clone(), port_label(lang, &PortInfo { port: k.clone(), ..PortInfo::default() }))
                })
            });
        let link = if s.connected {
            button(text(lang.t("disconnect")).size(BUTTON))
                .style(look::quiet_button(look))
                .on_press_maybe(free.then_some(Message::Disconnect))
        } else {
            let ready = free && self.port_to_open().is_some();
            button(text(lang.t("connect")).size(BUTTON).font(look::BOLD))
                .style(look::main)
                .on_press_maybe(ready.then_some(Message::Connect))
        };
        let list = arrows(
            Kind::List,
            pick_list(ports, chosen, Message::Port)
                .placeholder(lang.own("Выберите порт", "Choose a port"))
                .width(Fill)
                .text_size(BUTTON)
                .padding(PAD)
                .style(look::pick(look)),
        );
        let port =
            row![column![self.label("port"), list].spacing(4).width(Fill), link.padding(PAD)].spacing(10).align_y(iced::Bottom);
        if !s.job.running() {
            parts.push(tour::ring(lit, Target::Connect, port));
        }
        if !s.connected && self.port.as_deref() == Some(OTHER) {
            let field = text_input("COM3 · /dev/ttyUSB0 · socket://host:7000", &self.address)
                .on_input(Message::Address)
                .on_submit(Message::Connect)
                .size(BUTTON)
                .padding(PAD)
                .style(look::input(look));
            parts.push(column![self.label("address"), field].spacing(4).into());
        }
        if s.connected {
            if s.stopped || s.machine.state == "Alarm" {
                let said = text(lang.t(if s.stopped { "alarmStopped" } else { "alarmState" })).size(13).color(look.bad());
                let unlock = quiet(lang.t("unlock"), free.then_some(Message::Plot(Command::Unlock)));
                parts.push(
                    container(column![said, unlock].spacing(8)).padding([9, 12]).width(Fill).style(look::note(look.bad())).into(),
                );
            }
            if s.motors == "asleep" {
                let said = lang.own(
                    "Плоттером давно не пользовались, моторы отпущены. Он проснётся от любой команды. Ноль поставьте заново.",
                    "Nobody has used the plotter for a while, so its motors are off. Any command wakes it. Set the zero again.",
                );
                parts.push(container(text(said).size(13)).padding([9, 12]).width(Fill).style(look::note(look.line())).into());
            }
            if !s.job.running() {
                parts.push(self.steps(free));
            }
            parts.extend(self.job(free));
            if !s.job.running() {
                parts.push(text(lang.t("move")).size(13).font(look::BOLD).color(soft).into());
                parts.push(self.mover(free));
                let there = free && self.laid.is_some() && self.ready_to_write();
                parts.push(
                    row![
                        tour::ring(lit, Target::Outline, quiet(lang.t("outline"), there.then_some(Message::Outline))),
                        quiet(lang.t("scribble"), there.then_some(Message::Scribble)),
                    ]
                    .spacing(8)
                    .into(),
                );
                parts.push(quiet(lang.t("calibrate"), Some(Message::OpenCalibration)).into());
            } else {
                let tip = lang.own(
                    "«Пауза» позволяет продолжить работу с того же места. «Стоп» прерывает задание.",
                    "Pause lets you resume where you left off. Stop ends the job.",
                );
                parts.push(container(text(tip).size(13).color(soft)).padding(12).style(look::well(look)).into());
            }
        } else {
            let help = if self.port.as_deref() == Some("demo") {
                lang.own(
                    "Виртуальный плоттер покажет движение пера на экране.",
                    "The simulated plotter shows the pen moving on screen.",
                )
            } else if self.port_to_open().is_some() {
                lang.own(
                    "Проверьте порт и нажмите «Подключить». Список обновляется автоматически.",
                    "Check the port and select Connect. The list updates automatically.",
                )
            } else {
                lang.own(
                    "Подключите плоттер по USB и выберите его порт. Список обновится автоматически.",
                    "Connect your plotter via USB and choose its port. The list updates automatically.",
                )
            };
            parts.push(text(help).size(13).color(soft).into());
            if self.port.as_deref() != Some("demo") {
                let title = row![Icon::Play.view(20.), text(lang.own("Нет плоттера?", "No plotter?")).size(15).font(look::BOLD)]
                    .spacing(8)
                    .align_y(Center);
                let words = text(lang.own(
                    "Попробуйте написать конспект виртуальным пером прямо на экране.",
                    "See how the pen writes your text in a simulation on screen.",
                ))
                .size(13)
                .color(soft);
                let demo = button(
                    text(lang.own("Запустить симулятор", "Start simulator")).size(14).font(look::BOLD).center().width(Fill),
                )
                .width(Fill)
                .padding([9, 8])
                .style(look::quiet(look))
                .on_press_maybe(free.then_some(Message::TryDemo));
                parts.push(
                    container(column![title, words, demo].spacing(9)).padding(13).width(Fill).style(look::well(look)).into(),
                );
            }
        }
        if s.motors_left_on {
            let said = text(lang.t("motorsLeft")).size(13).color(look.warn());
            parts.push(container(said).padding([9, 12]).width(Fill).style(look::note(look.warn())).into());
        }
        if let Some(said) = &self.plotter_said {
            parts.push(text(said.as_str()).size(12).color(look.bad()).into());
        } else if !s.message.is_empty() && s.connected {
            parts.push(hint(s.message.clone()));
        }
        let quit = button(text(lang.t("quit")).size(BUTTON).width(Fill).center()).padding(PAD).width(Fill).style(look::link);
        if !s.job.running() {
            parts.push(quit.on_press(Message::Quit).into());
        }
        side(column(parts).spacing(10), self.layout.right, look).under(self.top()).into()
    }

    /// Above what scrolls in the right panel: the tour and the settings, the plotter's state and the stop.
    fn top(&self) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let s = &self.plotter_status;
        let alarm = s.stopped || s.machine.state == "Alarm";
        let said = if s.connected {
            let state = s.machine.state.as_str();
            let name = if s.motors == "asleep" && !alarm {
                lang.own("спит", "asleep").to_owned()
            } else if s.job.running() && matches!(state, "Idle" | "Run") {
                // between two strokes the board says it is idle
                let waits = matches!(s.job.state, "paused" | "held");
                if waits { lang.t("m.Hold") } else { lang.own("пишет", "writing").to_owned() }
            } else if state == "Idle" && !alarm && !self.ready_to_write() {
                lang.own("нужна настройка", "setup needed").to_owned()
            } else if ["Alarm", "Hold", "Idle", "Jog", "Run"].contains(&state) {
                lang.t(&format!("m.{state}"))
            } else {
                state.to_owned()
            };
            let at = s
                .machine
                .wpos
                .as_ref()
                // a carriage without motors may be anywhere, and without the zero the numbers are of no sheet
                .filter(|w| w.len() >= 2 && s.motors != "asleep" && s.readiness.iter().any(|(what, ok)| *what == "origin" && *ok))
                .map(|w| format!(" · X{} Y{}", self.choices.units.readout(w[0]), self.choices.units.readout(w[1])))
                .unwrap_or_default();
            let device = if s.simulated { lang.own("Симулятор", "Simulator") } else { &s.port };
            format!("{device} · {name}{at}")
        } else {
            lang.t("notConnected")
        };
        let dot = container(Space::new().width(10).height(10)).style(move |theme: &Theme| {
            let colour = match (s.connected, alarm) {
                (true, true) => Some(look.bad()),
                (true, false) if !s.job.running() && !self.ready_to_write() => Some(look.warn()),
                (true, false) => Some(theme.palette().success),
                _ => None,
            };
            container::Style {
                background: colour.map(Into::into),
                border: iced::Border::default().color(colour.unwrap_or(look.soft())).width(2.0).rounded(5.0),
                ..container::Style::default()
            }
        });
        let state = row![dot, text(said).size(13).color(look.soft()).width(Fill)].spacing(8).align_y(Center);
        let link =
            |words: String, message: Message| button(text(words).size(13)).padding([4, 6]).style(look::link).on_press(message);
        let title = row![
            container(Icon::Plotter.view(21.)).padding(iced::Padding::new(0.).right(4.)),
            text(lang.t("plotter")).size(17).font(look::BOLD).width(Fill),
            tour::ring(self.tour.as_ref(), Target::Tour, link(lang.t("tour"), Message::StartTour)),
            link(lang.own("Настройки", "Settings").to_owned(), Message::OpenSettings),
        ]
        .spacing(2)
        .align_y(Center);
        let stop = s.connected.then(|| {
            let words = text(lang.t("stop")).size(16).font(look::BOLD).width(Fill).center();
            button(words).padding(11).width(Fill).style(look::stop).on_press(Message::Stop)
        });
        column![title, state, stop].spacing(10).into()
    }

    /// The three steps before writing, each with what sets it up; the next one stands out.
    fn steps(&self, free: bool) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let s = &self.plotter_status;
        let next = s.readiness.iter().find(|(_, ok)| !ok).map(|(what, _)| *what);
        let header = text(lang.own("Подготовка к печати", "Before writing")).size(14).font(look::BOLD);
        let mut steps = column![header].spacing(6);
        for (number, (what, ok)) in s.readiness.into_iter().enumerate() {
            let (key, button_key, action, target) = match what {
                "pen" => ("readyPen", "setUp", Message::OpenWizard(Stage::Pen), Target::Pen),
                "axes" => ("readyAxes", "setUp", Message::OpenWizard(Stage::Axes), Target::Axes),
                _ => ("readyOrigin", "setZero", Message::Plot(Command::Zero), Target::Origin),
            };
            let on = next == Some(what);
            let number = if ok { "✓".to_owned() } else { (number + 1).to_string() };
            let ink = if ok { iced::Color::WHITE } else { look.text() };
            let mark = container(text(number).size(12).font(look::BOLD).color(ink)).center(20).style(look::mark(look, ok, on));
            let mut line = row![mark, text(lang.t(key)).size(BUTTON).width(Fill)].spacing(10).align_y(Center);
            // the zero is set anew whenever the sheet lies elsewhere
            if !ok || what == "origin" {
                let b = button(text(lang.t(button_key)).size(12.5)).padding([5, 11]);
                line = line
                    .push(b.style(if on { look::main } else { look::quiet_button(look) }).on_press_maybe(free.then_some(action)));
            }
            let line = container(line).padding([5, 10]).center_y(40).width(Fill).style(look::step(look, on));
            steps = steps.push(tour::ring(self.tour.as_ref(), target, line));
        }
        if next == Some("origin") {
            let corner = match self.profile.axes.corner {
                Corner::TopRight => "topRight",
                Corner::BottomLeft => "bottomLeft",
                Corner::BottomRight => "bottomRight",
                Corner::TopLeft => "topLeft",
            };
            let words = if s.simulated {
                lang.own(
                    "Нажмите «Поставить», чтобы отметить начало листа в симуляторе.",
                    "Select Set here to mark the starting point in the simulator.",
                )
                .to_owned()
            } else {
                lang.tf("parkHint", &[("corner", lang.t(corner).to_lowercase())])
            };
            steps = steps.push(text(words).size(12).color(look.soft()));
        }
        steps.into()
    }

    /// Writing: the button, the sheet that was left, the job that goes on and how it ended, and what comes after.
    fn job(&self, free: bool) -> Vec<Element<'_, Message>> {
        let (lang, look) = (self.lang, self.look);
        let s = &self.plotter_status;
        let soft = look.soft();
        let lit = self.tour.as_ref();
        let quiet = |label: String, message: Option<Message>| {
            button(text(label).size(BUTTON).width(Fill).center())
                .padding(PAD)
                .width(Fill)
                .style(look::quiet(look))
                .on_press_maybe(message)
        };
        let mut parts: Vec<Element<'_, Message>> = Vec::new();
        if self.rest.is_none() && !s.job.running() {
            let key = if self.part_box().is_some() { "writePart" } else { "writeSheet" };
            let words = text(lang.tf(key, &[("i", (self.page + 1).to_string())])).size(15).font(look::BOLD);
            let write = button(words.width(Fill).center()).padding(12).width(Fill).style(look::main);
            parts.push(tour::ring(lit, Target::Write, write.on_press_maybe(self.may_write().then_some(Message::WriteSheet))));
        }
        if let Some(left) = &s.unfinished {
            parts.push(rest::view(lang, look, left, self.rest.as_ref(), free).map(Message::Rest));
        }
        let job = &s.job;
        if job.running() || matches!(job.state, "done" | "cancelled" | "stopped" | "failed") {
            if job.running() {
                if let Some(change) = &job.change {
                    let go = button(
                        text(lang.own("Ручка стоит, писать дальше", "The pen is in, go on")).size(15).width(Fill).center(),
                    );
                    let card = column![
                        text(pens::asked(lang, change)).size(16).font(look::BOLD),
                        text(pens::how(lang)).size(13).color(soft),
                        go.padding(11).width(Fill).style(look::main).on_press_maybe((!self.acting).then_some(Message::Resume)),
                    ];
                    parts.push(card.spacing(8).into());
                }
                let resume = (job.state == "paused" || job.state == "held").then_some(Message::Resume);
                let pause = (job.state == "running").then_some(Message::Pause);
                let buttons = row![
                    match resume {
                        Some(_) if job.change.is_some() => None,
                        Some(resume) => Some(quiet(lang.t("resume"), Some(resume))),
                        None => Some(quiet(lang.t("pause"), pause)),
                    },
                    quiet(lang.t("cancel"), Some(Message::Cancel)),
                ]
                .spacing(8);
                parts.push(tour::ring(lit, Target::Job, buttons));
                let share = if job.total > 0 { job.sent as f32 / job.total as f32 } else { 0.0 };
                parts.push(canvas(Motion::Progress(job.id, share)).width(Fill).height(8).into());
                if matches!(job.state, "paused" | "held") {
                    // speeds, pen and axes may be changed while a sheet waits
                    parts.push(quiet(lang.t("pausedSettings"), Some(Message::OpenCalibration)).into());
                }
            }
            // the words of the page: lines, time and the estimate while it runs, how it ended after
            let stays = job.state == "finishing" && job.label != "outline" && !self.profile.go_home;
            let mut key: String =
                job.state.chars().take(1).flat_map(char::to_uppercase).chain(job.state.chars().skip(1)).collect();
            key = format!("job{key}{}", if stays { "Here" } else { "" });
            // a sheet that waits for a pen has said so above, and there the carriage must stay where it is
            if !(job.running() && job.change.is_some()) {
                parts.push(text(lang.tf(&key, &job_values(job))).size(12.5).color(soft).into());
            }
            if let Some(said) = &job.warning {
                parts.push(text(warning(lang, said)).size(12.5).color(look.bad()).into());
            }
        }
        let changeable = !s.job.running() || s.job.state == "paused";
        let home = checkbox(self.profile.go_home).label(lang.t("goHome")).text_size(BUTTON);
        let mut after = column![if changeable && !self.acting { home.on_toggle(Message::GoHome) } else { home }].spacing(8);
        if !self.profile.go_home {
            after = after.push(text(lang.t("stayHint")).size(12).color(soft));
        }
        after = after.push(checkbox(self.choices.notify).label(lang.t("notify")).text_size(BUTTON).on_toggle(Message::Notify));
        parts.push(after.into());
        parts
    }

    /// The arrows with the way to the zero between them, the step and the pen.
    fn mover(&self, free: bool) -> Element<'_, Message> {
        let (lang, look) = (self.lang, self.look);
        let key = |face: &'static str, message: Message| {
            let b = button(text(face).size(16).center().width(Fill).height(Fill)).padding(0).width(KEY).height(KEY);
            Element::from(b.style(look::quiet(look)).on_press_maybe(free.then_some(message)))
        };
        let jog = |face: &'static str, direction: Direction| {
            key(face, Message::Plot(Command::JogPage { direction, distance: self.step }))
        };
        let gap = || Element::from(Space::new().width(KEY));
        let tip = container(text(lang.t("goZero")).size(12)).padding([4, 8]).style(look::dialog(look));
        let home = tooltip(key("⌂", Message::Plot(Command::GoHome)), tip, tooltip::Position::Bottom).gap(4);
        let pad = column![
            row![gap(), jog("↑", Direction::Up), gap()].spacing(5),
            row![jog("←", Direction::Left), home, jog("→", Direction::Right)].spacing(5),
            row![gap(), jog("↓", Direction::Down), gap()].spacing(5),
        ]
        .spacing(5);
        let shown = self.choices.units;
        let steps: Vec<Choice> =
            shown.jog_steps().iter().map(|v| Choice { key: js_number(*v), label: shown.number(*v) }).collect();
        let step = steps.iter().find(|c| c.key == js_number(self.step)).cloned();
        let pen = |label: &str, command: Command| {
            let b = button(text(lang.t(label)).size(BUTTON).width(Fill).center()).padding([8, 4]).width(Fill);
            b.style(look::quiet(look)).on_press_maybe(free.then_some(Message::Plot(command)))
        };
        let side = column![
            column![self.label("step"), self.pick(steps, step, Message::Step)].spacing(4),
            pen("penUp", Command::PenUp),
            pen("penDown", Command::PenDown),
        ]
        .spacing(6)
        .width(Fill);
        row![pad, side].spacing(14).align_y(Center).into()
    }
}
