//! «Сообщить о проблеме»: a report put together for the person, who reads it, changes it and sends it themselves.
//! The program sends nothing.

use iced::widget::{Space, column, container, row, text, text_editor};
use iced::{Element, Fill};

use crate::crash::Crash;
use crate::i18n::Lang;
use crate::look::{self, Look};
use crate::reach::button;
use crate::update::{MAIL, VERSION, Way};

#[derive(Debug, Clone)]
pub enum Msg {
    Edited(text_editor::Action),
    Copy,
    /// Copied, and the place where it goes opened.
    Open(Way),
    Close,
}

/// What the window does with the report.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Step {
    Nothing,
    Copy(String),
    Open(String, Way),
    Close,
}

/// The report as it is being written.
#[derive(Debug)]
pub struct Dialog {
    editor: text_editor::Content,
}

impl Dialog {
    /// With the questions to answer, and below them what helps to find the cause: `system` as it names itself, the
    /// plotter's `firmware` if one is connected, and an error of the program if there was one.
    pub fn new(lang: Lang, system: &str, firmware: Option<&str>, crash: Option<&Crash>) -> Self {
        let mut report = lang
            .own(
                "Что случилось:\n\n\nЧто вы делали перед этим:\n\n\nЧто должно было получиться:\n\n\n---\n",
                "What happened:\n\n\nWhat you did just before:\n\n\nWhat should have come out:\n\n\n---\n",
            )
            .to_owned();
        report += &format!("VecScribe {VERSION}, {system}\n");
        if let Some(firmware) = firmware {
            report += &format!("{}: {firmware}\n", lang.own("Плоттер", "Plotter"));
        }
        if let Some(Crash { version, place, words }) = crash {
            report += &format!("{} {version}: {place}", lang.own("Ошибка в версии", "Error in version"));
            report += &if words.is_empty() { "\n".to_owned() } else { format!(", {words}\n") };
        }
        Self { editor: text_editor::Content::with_text(&report) }
    }

    pub fn update(&mut self, msg: Msg) -> Step {
        match msg {
            Msg::Edited(action) => {
                self.editor.perform(action);
                Step::Nothing
            }
            Msg::Copy => Step::Copy(self.editor.text()),
            Msg::Open(way) => Step::Open(self.editor.text(), way),
            Msg::Close => Step::Close,
        }
    }

    #[cfg(test)]
    pub fn text(&self) -> String {
        self.editor.text()
    }

    pub fn view(&self, lang: Lang, look: Look) -> Element<'_, Msg> {
        let quiet = |label: &'static str, message: Msg| {
            button(text(label).size(14)).padding([8, 16]).style(look::quiet(look)).on_press(message)
        };
        container(
            column![
                text(lang.own("Сообщить о проблеме", "Report a problem")).size(20),
                text(lang.own(
                    "Программа сама ничего не отправит. Допишите отчёт и выберите, куда его вставить: он скопируется, и откроется новое письмо или страница GitHub. На GitHub нужен аккаунт, и написанное там увидят все.",
                    "The program sends nothing by itself. Complete the report and choose where to paste it: it is copied, and a new letter or a page of GitHub opens. GitHub needs an account, and everyone sees what is written there."
                ))
                .size(14),
                text(format!("{}: {MAIL}", lang.own("Почта проекта", "Mail of the project"))).size(13).color(look.soft()),
                text_editor(&self.editor).on_action(Msg::Edited).style(look::editor(look)).padding(12).size(14).height(300),
                row![
                    quiet(lang.own("Закрыть", "Close"), Msg::Close),
                    Space::new().width(Fill),
                    quiet(lang.own("Скопировать", "Copy"), Msg::Copy),
                    quiet(lang.own("На GitHub", "On GitHub"), Msg::Open(Way::GitHub)),
                    button(text(lang.own("Письмом", "By mail")).size(14)).padding([8, 16]).style(look::main).on_press(Msg::Open(Way::Letter)),
                ]
                .spacing(8),
            ]
            .spacing(16),
        )
        .padding(24)
        .width(600)
        .style(look::dialog(look))
        .into()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_report_says_what_helps_and_can_be_changed() {
        let crash =
            Crash { version: "0.1.0".to_owned(), place: "crates/app/src/app.rs:1:2".to_owned(), words: "gone".to_owned() };
        let mut dialog = Dialog::new(Lang::Ru, "macOS 15.1 (aarch64)", Some("1.1h"), Some(&crash));
        let report = dialog.text();
        for part in
            ["Что случилось:", "macOS 15.1 (aarch64)", VERSION, "Плоттер: 1.1h", "версии 0.1.0: crates/app/src/app.rs:1:2, gone"]
        {
            assert!(report.contains(part), "{part} in {report}");
        }
        let _ = dialog.update(Msg::Edited(text_editor::Action::SelectAll));
        let _ = dialog.update(Msg::Edited(text_editor::Action::Edit(text_editor::Edit::Insert('Ы'))));
        assert_eq!(dialog.update(Msg::Open(Way::Letter)), Step::Open("Ы".to_owned(), Way::Letter));
        let plain = Dialog::new(Lang::En, "Linux (x86_64)", None, None).text();
        assert!(!plain.contains("Plotter") && !plain.contains("Error"), "{plain}");
    }
}
