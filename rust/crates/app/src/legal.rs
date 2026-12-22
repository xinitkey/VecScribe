//! The terms of use and the privacy policy, and the questions about them at the first start.
//!
//! Accepting the terms and allowing statistics are two questions: a no to the second costs nothing. The second is asked
//! only by a program that was built with an address for the statistics.

use iced::widget::{Space, column, container, row, text};
use iced::{Center, Element, Fill};

use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::reach::button;
use crate::stats::Address;

/// The edition of the terms: raised when their meaning changes, and then they are accepted anew.
pub const TERMS: u64 = 1;
/// The edition of what the statistics are: raised when more is sent, and then a consent to the earlier one is void.
pub const STATS: u64 = 1;

/// A text for the person to read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Paper {
    Terms,
    Privacy,
    /// What the statistics would send now, word for word.
    Report(String),
}

/// A question of the first start.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Question {
    Terms,
    Stats,
}

#[derive(Debug, Clone)]
pub enum Msg {
    SetLang(Lang),
    Open(Paper),
    /// The text was read.
    Close,
    Accept,
    /// The terms are not accepted: the program ends.
    Leave,
    /// Whether statistics may be sent.
    Stats(bool),
}

/// What is still to be asked, after what was answered before.
pub fn next(terms: u64, stats: Option<bool>, address: Option<Address>) -> Option<Question> {
    if terms < TERMS {
        Some(Question::Terms)
    } else if address.is_some() && stats.is_none() {
        Some(Question::Stats)
    } else {
        None
    }
}

impl Paper {
    /// Its text, in the few marks [`lines`] knows; the policy of a program without an address says that it counts nothing.
    fn written(&self, lang: Lang, address: Option<Address>) -> String {
        match self {
            Self::Terms => lang
                .own(include_str!("../../../packaging/legal/terms.ru.md"), include_str!("../../../packaging/legal/terms.en.md"))
                .to_owned(),
            Self::Privacy => {
                let policy = lang.own(
                    include_str!("../../../packaging/legal/privacy.ru.md"),
                    include_str!("../../../packaging/legal/privacy.en.md"),
                );
                let stats = match address {
                    Some(to) => lang
                        .own(
                            include_str!("../../../packaging/legal/stats.ru.md"),
                            include_str!("../../../packaging/legal/stats.en.md"),
                        )
                        .replace("{operator}", lang.own(to.operator.0, to.operator.1)),
                    None => lang
                        .own(
                            include_str!("../../../packaging/legal/no-stats.ru.md"),
                            include_str!("../../../packaging/legal/no-stats.en.md"),
                        )
                        .to_owned(),
                };
                policy.replace("{stats}", stats.trim_end())
            }
            Self::Report(report) => {
                let title = lang.own(
                    "# Что отправляется\n\nВот все данные, слово в слово, какими они были бы сейчас:\n\n",
                    "# What is sent\n\nThese are all the data, word for word, as they would be now:\n\n",
                );
                format!("{title}{report}")
            }
        }
    }

    /// The text to read, with a button to close it.
    pub fn view(&self, lang: Lang, look: Look, address: Option<Address>) -> Element<'static, Msg> {
        let mut said = column![].spacing(10).width(Fill);
        let written = self.written(lang, address);
        for line in lines(&written) {
            said = said.push(match line {
                Line::Title(words) => text(words.to_owned()).size(20),
                Line::Heading(words) => text(words.to_owned()).size(16),
                Line::Item(words) => text(format!("•  {words}")).size(14),
                Line::Words(words) => text(words.to_owned()).size(14),
            });
        }
        container(
            column![
                look::scrolled(container(said).padding(iced::Padding::ZERO.right(18)), look).height(Fill),
                row![Space::new().width(Fill), quiet(look, lang.t("close"), Msg::Close)],
            ]
            .spacing(16),
        )
        .padding(24)
        .width(620)
        .height(Fill)
        .max_height(if matches!(self, Self::Report(_)) { 480 } else { 680 })
        .style(look::dialog(look))
        .into()
    }
}

#[derive(Debug, PartialEq, Eq)]
enum Line<'a> {
    Title(&'a str),
    Heading(&'a str),
    Item(&'a str),
    Words(&'a str),
}

/// The lines of a text that has headings, lists and paragraphs of one line each.
fn lines(written: &str) -> impl Iterator<Item = Line<'_>> {
    written.lines().filter(|line| !line.trim().is_empty()).map(|line| {
        if let Some(words) = line.strip_prefix("## ") {
            Line::Heading(words)
        } else if let Some(words) = line.strip_prefix("# ") {
            Line::Title(words)
        } else if let Some(words) = line.strip_prefix("- ") {
            Line::Item(words)
        } else {
            Line::Words(line)
        }
    })
}

fn quiet<'a>(look: Look, label: String, message: Msg) -> Element<'a, Msg> {
    button(text(label).size(14)).padding([8, 16]).style(look::quiet(look)).on_press(message).into()
}

fn small<'a>(look: Look, label: &'static str, message: Msg) -> Element<'a, Msg> {
    button(text(label).size(13)).padding([6, 14]).style(look::quiet(look)).on_press(message).into()
}

/// A question of the first start, in the language chosen there.
pub fn ask(question: Question, lang: Lang, look: Look) -> Element<'static, Msg> {
    let side = |label: &'static str, to: Lang| {
        button(text(label).size(13))
            .padding([6, 14])
            .style(if lang == to { look::main } else { look::quiet_button(look) })
            .on_press(Msg::SetLang(to))
    };
    let language = row![
        text("Язык · Language").size(13).color(look.soft()).width(Fill),
        side("Русский", Lang::Ru),
        side("English", Lang::En)
    ]
    .spacing(8)
    .align_y(Center);
    let asked = match question {
        Question::Terms => column![
            text(lang.own("Прежде чем начать", "Before you begin")).size(20),
            text(lang.own(
                "Программа двигает станок. Не оставляйте его без присмотра, держите руки подальше от движущихся частей и знайте, как его обесточить.",
                "The program moves a machine. Do not leave it alone, keep your hands away from the moving parts and know how to cut the power."
            ))
            .size(14),
            text(lang.own(
                "Программа бесплатна и даётся как есть, без гарантий. Ваши тексты, фото и чертежи она никуда не отправляет.",
                "The program is free and comes as is, without warranty. It sends your texts, photos and drawings nowhere."
            ))
            .size(14),
            row![
                small(look, lang.own("Соглашение", "Terms of use"), Msg::Open(Paper::Terms)),
                small(look, lang.own("Конфиденциальность", "Privacy"), Msg::Open(Paper::Privacy)),
            ]
            .spacing(8),
            language,
            row![
                Space::new().width(Fill),
                quiet(look, lang.own("Выйти", "Quit").to_owned(), Msg::Leave),
                button(text(lang.own("Принимаю соглашение", "I accept the terms")).size(14)).padding([8, 16]).style(look::main).on_press(Msg::Accept),
            ]
            .spacing(8),
        ],
        Question::Stats => {
            // two answers of the same size and weight: neither is the one to press
            let answer = |label: &'static str, allowed: bool| {
                button(text(label).size(14).width(Fill).center())
                    .padding([10, 16])
                    .width(Fill)
                    .style(look::quiet(look))
                    .on_press(Msg::Stats(allowed))
            };
            column![
                text(lang.own("Отправлять статистику?", "Send statistics?")).size(20),
                text(lang.own(
                    "Раз в день программа может сообщать свою версию, систему, язык и страну из настроек системы и сколько листов написано. Текстов, имён файлов и номера устройства там нет.",
                    "Once a day the program can tell its version, the system, the language and the country from the settings of the system, and how many sheets were written. There are no texts, names of files or device numbers in it."
                ))
                .size(14),
                text(lang.own(
                    "Это необязательно: без статистики всё работает так же. Решение можно изменить в настройках.",
                    "This is optional: without it everything works the same. You can change your mind in the settings."
                ))
                .size(14),
                row![small(look, lang.own("Подробнее", "More about it"), Msg::Open(Paper::Privacy))],
                language,
                // the yes is not where «Принимаю» was: a second click there must not become a consent
                row![answer(lang.own("Отправлять", "Send"), true), answer(lang.own("Не отправлять", "Do not send"), false)].spacing(8),
            ]
        }
    };
    container(asked.spacing(16)).padding(24).width(480).style(look::dialog(look)).into()
}

#[cfg(test)]
mod tests {
    use super::*;

    const TO: Address =
        Address { url: "https://example.org/v1", operator: ("Пример Примеров", "Example Examples") };

    #[test]
    fn the_terms_come_first_and_statistics_are_asked_about_only_with_an_address() {
        assert_eq!(next(0, None, None), Some(Question::Terms));
        assert_eq!(next(0, Some(true), Some(TO)), Some(Question::Terms));
        assert_eq!(next(TERMS, None, None), None);
        assert_eq!(next(TERMS, None, Some(TO)), Some(Question::Stats));
        assert_eq!(next(TERMS, Some(false), Some(TO)), None, "a no is not asked about again");
    }

    #[test]
    fn the_policy_tells_of_the_statistics_there_are() {
        for lang in [Lang::Ru, Lang::En] {
            let without = Paper::Privacy.written(lang, None);
            let with = Paper::Privacy.written(lang, Some(TO));
            let (named, other) = if lang == Lang::Ru { TO.operator } else { (TO.operator.1, TO.operator.0) };
            assert!(with.contains(named) && !with.contains(other) && !without.contains(named));
            assert!(with.contains(crate::update::MAIL) && without.contains(crate::update::MAIL));
            assert!(with.len() > without.len() + 500);
            for text in [without, with, Paper::Terms.written(lang, Some(TO))] {
                assert!(!text.contains(['{', '}']), "nothing is left to fill in: {text}");
            }
            // both languages have the same parts
            let parts = |paper: &Paper, lang| {
                let written = paper.written(lang, Some(TO));
                let mark = |line| match line {
                    Line::Title(_) => '#',
                    Line::Heading(_) => '=',
                    Line::Item(_) => '-',
                    Line::Words(_) => '.',
                };
                lines(&written).map(mark).collect::<String>()
            };
            for paper in [Paper::Terms, Paper::Privacy] {
                assert_eq!(parts(&paper, lang), parts(&paper, Lang::Ru), "{paper:?}");
            }
        }
    }

    #[test]
    fn the_marks_of_a_text_are_not_shown() {
        let read: Vec<Line<'_>> = lines("# Имя\n\n## Часть\n\nСлова.\n- одно\n").collect();
        assert_eq!(read, [Line::Title("Имя"), Line::Heading("Часть"), Line::Words("Слова."), Line::Item("одно")]);
    }
}
