//! The hot keys: what each of them does, the keys a person chose for it, and the dialog where they are changed.
//!
//! What the window does by keys is a [`Deed`]. Its usual keys stand here; those changed are kept with the other choices,
//! and win over the usual ones of another deed. Enter, Tab, Escape, the arrows and the clipboard stay as they are.

use std::collections::BTreeMap;

use iced::keyboard::key::{Code, Named, Physical};
use iced::keyboard::{self, Key, Modifiers};
use iced::widget::{column, container, row, text};
use iced::{Center, Element, Fill};
use serde_json::{Map, Value};

use crate::i18n::{self, Lang};
use crate::look::{self, Look};
use crate::marks::Tool;
use crate::reach::{Taken, button};

const MAC: bool = cfg!(target_os = "macos");

/// What a hot key does.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Deed {
    NewNote,
    Notes,
    Open,
    Picture,
    Table,
    Gcode,
    Pdf,
    Undo,
    Redo,
    Find,
    FindNext,
    FindBack,
    Bold,
    Italic,
    Strike,
    Heading1,
    Heading2,
    Bullets,
    Numbers,
    Tasks,
    Quote,
    Centre,
    Break,
    Graph,
    Qr,
    Formula,
    SheetOn,
    SheetBack,
    Nearer,
    Farther,
    WholeSheet,
    Write,
    Pause,
    Stop,
    Settings,
    Keys,
    Bigger,
    Smaller,
    UsualSize,
}

/// The deeds as the dialog shows them, group by group.
const GROUPS: [(&str, &str, &[Deed]); 5] = [
    ("Плоттер", "Plotter", &[Deed::Write, Deed::Pause, Deed::Stop]),
    ("Конспект", "Note", &[Deed::NewNote, Deed::Notes, Deed::Open, Deed::Table, Deed::Picture, Deed::Pdf, Deed::Gcode]),
    (
        "Текст",
        "Text",
        &[
            Deed::Undo,
            Deed::Redo,
            Deed::Find,
            Deed::FindNext,
            Deed::FindBack,
            Deed::Bold,
            Deed::Italic,
            Deed::Strike,
            Deed::Heading1,
            Deed::Heading2,
            Deed::Bullets,
            Deed::Numbers,
            Deed::Tasks,
            Deed::Quote,
            Deed::Centre,
            Deed::Formula,
            Deed::Graph,
            Deed::Qr,
            Deed::Break,
        ],
    ),
    ("Лист", "Sheet", &[Deed::SheetOn, Deed::SheetBack, Deed::Nearer, Deed::Farther, Deed::WholeSheet]),
    ("Окно", "Window", &[Deed::Settings, Deed::Keys, Deed::Bigger, Deed::Smaller, Deed::UsualSize]),
];

impl Deed {
    pub fn all() -> impl Iterator<Item = Self> {
        GROUPS.iter().flat_map(|(_, _, deeds)| deeds.iter().copied())
    }

    /// Its name in the file of the choices, its name for a person, and its usual keys: `Mod` is Cmd on a Mac, Ctrl elsewhere.
    fn facts(self) -> (&'static str, &'static str, &'static str, &'static [&'static str]) {
        match self {
            Self::Write => ("write", "Писать лист", "Write the sheet", &["Mod+P"]),
            Self::Pause => ("pause", "Пауза и продолжение", "Pause and go on", &["Mod+Shift+P"]),
            Self::Stop => ("stop", "СТОП", "STOP", &["Mod+."]),
            Self::NewNote => ("newNote", "Новый конспект", "New note", &["Mod+N"]),
            Self::Notes => ("notes", "Мои конспекты", "My notes", &["Mod+Shift+O"]),
            Self::Open => ("open", "Открыть файл, фото или чертёж", "Open a file, photo or drawing", &["Mod+O"]),
            Self::Table => ("table", "Вставить таблицу", "Insert a table", &["Mod+T"]),
            Self::Picture => ("picture", "Вставить рисунок", "Insert a picture", &["Mod+Shift+I"]),
            Self::Gcode => ("gcode", "Скачать G-code", "Download the G-code", &["Mod+Shift+S"]),
            Self::Pdf => ("pdf", "Скачать листы в PDF", "Download the sheets as PDF", &["Mod+Shift+E"]),
            Self::Undo => ("undo", "Отменить", "Undo", &["Mod+Z"]),
            Self::Redo => ("redo", "Повторить", "Redo", &["Mod+Shift+Z", "Mod+Y"]),
            Self::Find => ("find", "Найти и заменить", "Find and replace", &["Mod+F"]),
            Self::FindNext => ("findNext", "Следующее найденное", "Next found", &["F3", "Mod+G"]),
            Self::FindBack => ("findBack", "Предыдущее найденное", "Previous found", &["Shift+F3", "Mod+Shift+G"]),
            Self::Bold => ("bold", "Жирный", "Bold", &["Mod+B"]),
            Self::Italic => ("italic", "Курсив", "Italic", &["Mod+I"]),
            Self::Strike => ("strike", "Зачёркнутый", "Strikethrough", &["Mod+Shift+X"]),
            Self::Heading1 => ("heading1", "Заголовок", "Heading", &["Mod+Alt+1"]),
            Self::Heading2 => ("heading2", "Подзаголовок", "Subheading", &["Mod+Alt+2"]),
            Self::Bullets => ("bullets", "Список", "List", &["Mod+Shift+8"]),
            Self::Numbers => ("numbers", "Нумерованный список", "Numbered list", &["Mod+Shift+7"]),
            Self::Tasks => ("tasks", "Список дел", "Task list", &[]),
            Self::Quote => ("quote", "Цитата", "Quote", &[]),
            Self::Centre => ("centre", "По центру", "Centred", &["Mod+E"]),
            // with Ctrl on every system: Cmd+M hides a window of macOS
            Self::Formula => ("formula", "Формула", "Formula", &["Ctrl+M"]),
            Self::Graph => ("graph", "График", "Graph", &[]),
            Self::Qr => ("qr", "QR-код", "QR code", &[]),
            Self::Break => ("break", "Новый лист с этого места", "New sheet from here", &[]),
            Self::SheetOn => ("sheetOn", "Следующий лист", "Next sheet", &["Mod+]", "Mod+PageDown"]),
            Self::SheetBack => ("sheetBack", "Предыдущий лист", "Previous sheet", &["Mod+[", "Mod+PageUp"]),
            Self::Nearer => ("nearer", "Приблизить лист", "Zoom the sheet in", &["Mod+Alt+="]),
            Self::Farther => ("farther", "Отдалить лист", "Zoom the sheet out", &["Mod+Alt+-"]),
            Self::WholeSheet => ("wholeSheet", "Лист целиком", "The whole sheet", &["Mod+Alt+0"]),
            Self::Settings => ("settings", "Настройки", "Settings", &["Mod+,"]),
            Self::Keys => ("keys", "Горячие клавиши", "Hot keys", &["Mod+/"]),
            Self::Bigger => ("bigger", "Всё крупнее", "Everything bigger", &["Mod+="]),
            Self::Smaller => ("smaller", "Всё мельче", "Everything smaller", &["Mod+-"]),
            Self::UsualSize => ("usualSize", "Обычный размер", "Usual size", &["Mod+0"]),
        }
    }

    fn id(self) -> &'static str {
        self.facts().0
    }

    pub fn name(self, lang: Lang) -> &'static str {
        let (_, ru, en, _) = self.facts();
        lang.own(ru, en)
    }

    fn usual(self) -> Vec<Combo> {
        self.facts().3.iter().filter_map(|words| Combo::parse(words)).collect()
    }

    /// What it does to the text at the cursor, for the editor alone, and only while it has the keyboard.
    pub fn tool(self) -> Option<Tool> {
        Some(match self {
            Self::Bold => Tool::Bold,
            Self::Italic => Tool::Italic,
            Self::Strike => Tool::Strike,
            Self::Heading1 | Self::Heading2 => Tool::Heading,
            Self::Bullets => Tool::Bullets,
            Self::Numbers => Tool::Numbers,
            Self::Tasks => Tool::Tasks,
            Self::Quote => Tool::Quote,
            Self::Centre => Tool::Centre,
            Self::Break => Tool::Break,
            Self::Graph => Tool::Graph,
            Self::Qr => Tool::Qr,
            Self::Formula => Tool::Formula,
            _ => return None,
        })
    }

    /// Works over a dialog too: the pen is stopped from anywhere.
    pub fn anywhere(self) -> bool {
        matches!(self, Self::Stop | Self::Pause | Self::Bigger | Self::Smaller | Self::UsualSize)
    }

    /// Goes on while the keys are held down.
    fn repeats(self) -> bool {
        matches!(
            self,
            Self::Undo
                | Self::Redo
                | Self::FindNext
                | Self::FindBack
                | Self::SheetOn
                | Self::SheetBack
                | Self::Nearer
                | Self::Farther
                | Self::Bigger
                | Self::Smaller
        )
    }
}

/// The key of a combination, whatever the layout of the keyboard.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Main {
    /// A letter, small, a digit or a sign; the plus is on the key of the equals sign.
    Sign(char),
    F(u8),
    PageUp,
    PageDown,
    Insert,
}

const F_KEYS: [Named; 12] = [
    Named::F1,
    Named::F2,
    Named::F3,
    Named::F4,
    Named::F5,
    Named::F6,
    Named::F7,
    Named::F8,
    Named::F9,
    Named::F10,
    Named::F11,
    Named::F12,
];

/// Keys pressed together.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Combo {
    /// Cmd on a Mac, Ctrl elsewhere.
    command: bool,
    /// The Ctrl of a Mac.
    control: bool,
    alt: bool,
    shift: bool,
    key: Main,
}

/// Why keys cannot be chosen.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Refused {
    /// Nothing but Shift, Ctrl and the like is pressed yet.
    Waiting,
    /// It would type a letter.
    Bare,
    /// The clipboard, or a key of the system.
    Kept,
    /// Enter, Tab, an arrow…
    Other,
}

impl Combo {
    /// What is pressed; the reason when it is no combination for a hot key.
    fn read(key: &Key, physical: Physical, m: Modifiers) -> Result<Self, Refused> {
        let main = match key {
            Key::Named(Named::PageUp) => Main::PageUp,
            Key::Named(Named::PageDown) => Main::PageDown,
            Key::Named(Named::Insert) => Main::Insert,
            Key::Named(
                Named::Shift
                | Named::Control
                | Named::Alt
                | Named::AltGraph
                | Named::Super
                | Named::Meta
                | Named::Fn
                | Named::FnLock
                | Named::CapsLock
                | Named::NumLock
                | Named::Hyper,
            )
            | Key::Unidentified => return Err(Refused::Waiting),
            Key::Named(named) => {
                let n = F_KEYS.iter().position(|f| f == named).ok_or(Refused::Other)?;
                Main::F(n as u8 + 1)
            }
            Key::Character(_) => Main::Sign(sign(key, physical).ok_or(Refused::Other)?),
        };
        let (command, control) = (m.command(), MAC && m.control());
        // the Windows key belongs to the system
        if !MAC && m.logo() {
            return Err(Refused::Kept);
        }
        if !(command || control || matches!(main, Main::F(_))) {
            return Err(Refused::Bare);
        }
        let it = Self { command, control, alt: m.alt(), shift: m.shift(), key: main };
        let kept = if MAC { "cvxaqhm" } else { "cvxa" };
        let plain = command && !(control || it.alt || it.shift);
        let closes = !MAC && it.alt && main == Main::F(4);
        if closes || (plain && matches!(main, Main::Sign(c) if kept.contains(c))) {
            return Err(Refused::Kept);
        }
        Ok(it)
    }

    /// As it stands in the file: `Mod+Shift+B`.
    fn parse(words: &str) -> Option<Self> {
        let mut it = Self { command: false, control: false, alt: false, shift: false, key: Main::Insert };
        let (before, last) = words.rsplit_once('+').map_or(("", words), |(before, last)| (before, last));
        for word in before.split('+').filter(|w| !w.is_empty()) {
            match word {
                "Mod" => it.command = true,
                "Ctrl" if MAC => it.control = true,
                "Ctrl" => it.command = true,
                "Alt" => it.alt = true,
                "Shift" => it.shift = true,
                _ => return None,
            }
        }
        let mut letters = last.chars();
        it.key = match (letters.next()?, letters.as_str()) {
            (c, "") if c.is_ascii_graphic() => Main::Sign(c.to_ascii_lowercase()),
            ('F', n) => Main::F(n.parse().ok().filter(|n| (1..=F_KEYS.len() as u8).contains(n))?),
            _ => match last {
                "PageUp" => Main::PageUp,
                "PageDown" => Main::PageDown,
                "Insert" => Main::Insert,
                _ => return None,
            },
        };
        (it.command || it.control || matches!(it.key, Main::F(_))).then_some(it)
    }

    fn written(self) -> String {
        let marks = [(self.command, "Mod+"), (self.control, "Ctrl+"), (self.alt, "Alt+"), (self.shift, "Shift+")];
        let marks: String = marks.iter().filter(|(on, _)| *on).map(|(_, word)| *word).collect();
        let key = match self.key {
            Main::Sign(c) => c.to_ascii_uppercase().to_string(),
            Main::F(n) => format!("F{n}"),
            Main::PageUp => "PageUp".to_owned(),
            Main::PageDown => "PageDown".to_owned(),
            Main::Insert => "Insert".to_owned(),
        };
        marks + &key
    }

    /// As a person reads it: `Ctrl+Shift+B`.
    pub fn shown(self) -> String {
        let names = if MAC { ["Ctrl+", "Alt+", "Shift+", "Cmd+"] } else { ["Ctrl+", "Alt+", "Shift+", "Ctrl+"] };
        let marks = [(self.control, names[0]), (self.command, names[3]), (self.alt, names[1]), (self.shift, names[2])];
        let marks: String = marks.iter().filter(|(on, _)| *on).map(|(_, word)| *word).collect();
        let key = match self.key {
            Main::Sign('=') => "+".to_owned(),
            Main::PageUp => "PgUp".to_owned(),
            Main::PageDown => "PgDn".to_owned(),
            Main::Insert => "Ins".to_owned(),
            Main::Sign(_) | Main::F(_) => Self { command: false, control: false, alt: false, shift: false, ..self }.written(),
        };
        marks + &key
    }
}

/// The sign of a key as the Latin layout has it: `Key::to_latin` leaves out the punctuation of the other layouts.
fn sign(key: &Key, physical: Physical) -> Option<char> {
    let c = key.to_latin(physical).or(match physical {
        Physical::Code(Code::Comma) => Some(','),
        Physical::Code(Code::Period) => Some('.'),
        Physical::Code(Code::Slash) => Some('/'),
        Physical::Code(Code::Minus) => Some('-'),
        Physical::Code(Code::Equal) => Some('='),
        Physical::Code(Code::BracketLeft) => Some('['),
        Physical::Code(Code::BracketRight) => Some(']'),
        Physical::Code(Code::Semicolon) => Some(';'),
        Physical::Code(Code::Quote) => Some('\''),
        Physical::Code(Code::Backslash) => Some('\\'),
        Physical::Code(Code::Backquote) => Some('`'),
        _ => None,
    })?;
    let c = if c == '+' { '=' } else { c.to_ascii_lowercase() };
    c.is_ascii_graphic().then_some(c)
}

/// The keys of all deeds: only those a person changed; an empty list is a deed without keys.
#[derive(Debug, Clone, PartialEq, Default)]
pub struct Keys(BTreeMap<Deed, Vec<Combo>>);

impl Keys {
    /// Out of the choices; what cannot be read is as usual.
    pub fn kept(value: Option<&Value>) -> Self {
        let Some(Value::Object(kept)) = value else { return Self::default() };
        let mut keys = Self::default();
        for deed in Deed::all() {
            let Some(Value::Array(combos)) = kept.get(deed.id()) else { continue };
            let read: Vec<Combo> = combos.iter().filter_map(|c| Combo::parse(c.as_str()?)).collect();
            // keys of a newer version: better the usual ones than none
            if read.is_empty() == combos.is_empty() {
                keys.0.insert(deed, read);
            }
        }
        keys
    }

    pub fn to_keep(&self) -> Value {
        let one = |(deed, combos): (&Deed, &Vec<Combo>)| {
            (deed.id().to_owned(), combos.iter().map(|c| Value::from(c.written())).collect::<Vec<_>>().into())
        };
        Value::Object(self.0.iter().map(one).collect::<Map<_, _>>())
    }

    /// The keys of a deed now. A usual combination given to another deed by hand is that other's.
    pub fn of(&self, deed: Deed) -> Vec<Combo> {
        if let Some(own) = self.0.get(&deed) {
            return own.clone();
        }
        deed.usual().into_iter().filter(|c| !self.0.values().any(|taken| taken.contains(c))).collect()
    }

    /// The keys of a deed for a person; nothing when it has none.
    pub fn shown(&self, deed: Deed, lang: Lang) -> Option<String> {
        let all: Vec<String> = self.of(deed).into_iter().map(Combo::shown).collect();
        (!all.is_empty()).then(|| all.join(lang.own(" или ", " or ")))
    }

    fn deed(&self, combo: Combo) -> Option<Deed> {
        Deed::all().find(|&d| self.of(d).contains(&combo))
    }

    /// What the pressed keys do.
    pub fn pressed(&self, key: &Key, physical: Physical, m: Modifiers) -> Option<Deed> {
        Combo::read(key, physical, m).ok().and_then(|combo| self.deed(combo))
    }

    /// Gives the keys to a deed; the one that had them until now is left without.
    fn give(&mut self, deed: Deed, combo: Combo) -> Option<Deed> {
        let had = self.deed(combo).filter(|&other| other != deed);
        for combos in self.0.values_mut() {
            combos.retain(|&c| c != combo);
        }
        if deed.usual() == [combo] {
            self.0.remove(&deed)
        } else {
            self.0.insert(deed, vec![combo])
        };
        had
    }

    /// The usual keys of a deed, wherever they are now.
    fn give_back(&mut self, deed: Deed) {
        self.0.remove(&deed);
        let usual = deed.usual();
        for combos in self.0.values_mut() {
            combos.retain(|c| !usual.contains(c));
        }
    }

    fn changed(&self, deed: Deed) -> bool {
        self.of(deed) != deed.usual()
    }
}

/// What happens in the dialog.
#[derive(Debug, Clone, PartialEq)]
pub enum Msg {
    Close,
    /// The next keys pressed are for this deed.
    Listen(Deed),
    /// Keys pressed while it waits for them.
    Pressed(Key, Physical, Modifiers),
    GiveBack(Deed),
    GiveAllBack,
}

/// The dialog, while it is open.
#[derive(Debug, Clone, Default)]
pub struct Dialog {
    listening: Option<Deed>,
    /// What has become of the last keys, under the line of this deed.
    said: Option<(Deed, String)>,
}

/// What the window has to do after a message of the dialog.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Step {
    Nothing,
    /// The keys were changed.
    Keep,
    Close,
}

impl Dialog {
    pub fn update(&mut self, msg: Msg, keys: &mut Keys, lang: Lang) -> Step {
        match msg {
            Msg::Close => return Step::Close,
            Msg::Listen(deed) => {
                self.listening = (self.listening != Some(deed)).then_some(deed);
                self.said = None;
            }
            Msg::Pressed(key, physical, m) => return self.pressed(&key, physical, m, keys, lang),
            Msg::GiveBack(deed) => {
                keys.give_back(deed);
                *self = Self::default();
                return Step::Keep;
            }
            Msg::GiveAllBack => {
                *keys = Keys::default();
                *self = Self::default();
                return Step::Keep;
            }
        }
        Step::Nothing
    }

    fn pressed(&mut self, key: &Key, physical: Physical, m: Modifiers, keys: &mut Keys, lang: Lang) -> Step {
        let Some(deed) = self.listening else { return Step::Nothing };
        if m.is_empty() {
            match key {
                Key::Named(Named::Escape) => {
                    self.listening = None;
                    return Step::Nothing;
                }
                Key::Named(Named::Backspace | Named::Delete) => {
                    keys.0.insert(deed, Vec::new());
                    *self = Self::default();
                    return Step::Keep;
                }
                _ => {}
            }
        }
        let refused = match Combo::read(key, physical, m) {
            Ok(combo) => {
                let had = keys.give(deed, combo);
                self.listening = None;
                self.said = had.map(|other| {
                    let words = lang.own(
                        "{keys} раньше были у действия «{name}», теперь они здесь.",
                        "{keys} used to be for “{name}”, now they are here.",
                    );
                    let values = [("keys", combo.shown()), ("name", other.name(lang).to_owned())];
                    (deed, i18n::fill(words.to_owned(), &values))
                });
                return Step::Keep;
            }
            Err(Refused::Waiting) => return Step::Nothing,
            Err(Refused::Bare) if MAC => {
                lang.own("Добавьте Cmd или Ctrl, либо возьмите F1–F12.", "Add Cmd or Ctrl, or take F1–F12.")
            }
            Err(Refused::Bare) => lang.own("Добавьте Ctrl, либо возьмите F1–F12.", "Add Ctrl, or take F1–F12."),
            Err(Refused::Kept) => {
                lang.own("Эти клавиши заняты системой или буфером обмена.", "The system or the clipboard needs these keys.")
            }
            Err(Refused::Other) => lang.own("Эту клавишу назначить нельзя.", "This key cannot be chosen."),
        };
        self.said = Some((deed, refused.to_owned()));
        Step::Nothing
    }

    pub fn view<'a>(&'a self, keys: &'a Keys, lang: Lang, look: Look) -> Element<'a, Msg> {
        let soft = look.soft();
        let line = |deed: Deed| {
            let listening = self.listening == Some(deed);
            let shown = keys.shown(deed, lang);
            let face = match &shown {
                _ if listening => text(lang.own("Нажмите клавиши…", "Press the keys…")),
                Some(all) => text(all.clone()),
                None => text(lang.own("Нет", "None")).color(soft),
            };
            let choose = button(face.size(13).center().width(Fill))
                .padding([6, 10])
                .width(190)
                .style(if listening { look::main } else { look::quiet_button(look) })
                .on_press(Msg::Listen(deed));
            let back = keys.changed(deed).then(|| {
                button(text(lang.own("Вернуть", "Reset")).size(12))
                    .padding([6, 8])
                    .style(look::link)
                    .on_press(Msg::GiveBack(deed))
            });
            let said = self.said.as_ref().filter(|(of, _)| *of == deed);
            let said = said.map(|(_, words)| text(words.as_str()).size(12).color(look.warn()));
            column![row![text(deed.name(lang)).size(14).width(Fill), back, choose].spacing(6).align_y(Center), said]
                .spacing(3)
                .into()
        };
        let groups = GROUPS.iter().map(|(ru, en, deeds)| {
            let title = text(lang.own(ru, en)).size(13).font(look::BOLD).color(soft);
            column![title, column(deeds.iter().copied().map(line)).spacing(5)].spacing(7).into()
        });
        let how = lang.own(
            "Щёлкните по клавишам и нажмите новые. Backspace убирает их, Esc оставляет как было.",
            "Click the keys and press the new ones. Backspace takes them away, Esc leaves them as they were.",
        );
        let all_back = (!keys.0.is_empty()).then(|| {
            button(text(lang.own("Вернуть все обычные", "Reset all")).size(13))
                .padding([7, 12])
                .style(look::quiet(look))
                .on_press(Msg::GiveAllBack)
        });
        let title = row![
            text(lang.own("Горячие клавиши", "Hot keys")).size(19).width(Fill),
            all_back,
            button(text(lang.t("close")).size(14)).padding([8, 16]).style(look::quiet(look)).on_press(Msg::Close),
        ];
        // room for the bar beside the buttons
        let list = container(column(groups).spacing(18)).padding(iced::Padding::new(0.0).right(16));
        container(
            column![
                title.spacing(8).align_y(Center),
                text(how).size(12).color(soft),
                container(look::scrolled(list, look)).max_height(470),
            ]
            .spacing(14),
        )
        .padding(22)
        .max_width(560)
        .style(look::dialog(look))
        .into()
    }
}

/// What the window says of a pressed key before anything in it hears of it.
#[derive(Debug, Clone, PartialEq)]
pub enum Heard {
    Do(Deed),
    Choose(Msg),
}

/// Hears a key before the rest of the window. What a key does to the text at the cursor is left to the editor. While the
/// plotter `moves`, the keys of the stop are those of the stop, also when they are pressed to be chosen for something.
pub fn heard(event: &keyboard::Event, keys: &Keys, dialog: Option<&Dialog>, moves: bool) -> Taken<Heard> {
    let keyboard::Event::KeyPressed { key, physical_key, modifiers, repeat, .. } = event else { return Taken::No };
    let deed = keys.pressed(key, *physical_key, *modifiers);
    if dialog.is_some_and(|d| d.listening.is_some()) && !(moves && deed == Some(Deed::Stop)) {
        let pressed = Msg::Pressed(key.clone(), *physical_key, *modifiers);
        return Taken::Yes((!repeat).then_some(Heard::Choose(pressed)));
    }
    match deed {
        Some(deed) if deed.tool().is_none() => Taken::Yes((deed.repeats() || !repeat).then_some(Heard::Do(deed))),
        _ => Taken::No,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const NOWHERE: Physical = Physical::Unidentified(iced::keyboard::key::NativeCode::Unidentified);

    fn key(c: &str) -> Key {
        Key::Character(c.into())
    }

    fn combo(words: &str) -> Combo {
        Combo::parse(words).unwrap_or_else(|| panic!("{words}"))
    }

    #[test]
    fn every_deed_has_a_name_of_its_own_and_no_two_have_the_same_keys() {
        let all: Vec<Deed> = Deed::all().collect();
        let mut seen: Vec<Combo> = Vec::new();
        for (n, &deed) in all.iter().enumerate() {
            assert!(all[n + 1..].iter().all(|&d| d != deed && d.id() != deed.id()), "{deed:?}");
            assert_eq!(deed.usual().len(), deed.facts().3.len(), "{deed:?}: its keys can be read");
            for c in deed.usual() {
                assert!(!seen.contains(&c), "{deed:?}: {}", c.shown());
                assert_eq!(Combo::parse(&c.written()), Some(c));
                seen.push(c);
            }
        }
        assert_eq!(all.len(), 39, "a new deed stands in a group of the dialog too");
    }

    #[test]
    fn keys_are_the_same_ones_in_the_russian_layout() {
        let keys = Keys::default();
        let main = Modifiers::COMMAND;
        let code = Physical::Code;
        assert_eq!(keys.pressed(&key("b"), NOWHERE, main), Some(Deed::Bold));
        assert_eq!(keys.pressed(&key("и"), code(Code::KeyB), main), Some(Deed::Bold));
        assert_eq!(keys.pressed(&key("ю"), code(Code::Period), main), Some(Deed::Stop));
        assert_eq!(keys.pressed(&key("."), code(Code::Slash), main), Some(Deed::Stop));
        assert_eq!(keys.pressed(&key("+"), NOWHERE, main), Some(Deed::Bigger), "of the digits at the side");
        assert_eq!(keys.pressed(&key("я"), code(Code::KeyZ), main | Modifiers::SHIFT), Some(Deed::Redo));
        assert_eq!(keys.pressed(&key("b"), NOWHERE, Modifiers::empty()), None, "a letter is typed");
        assert_eq!(keys.pressed(&key("b"), NOWHERE, main | Modifiers::ALT), None);
        assert_eq!(keys.pressed(&Key::Named(Named::F3), NOWHERE, Modifiers::empty()), Some(Deed::FindNext));
        assert_eq!(keys.pressed(&Key::Named(Named::Enter), NOWHERE, main), None);
    }

    #[test]
    fn keys_are_chosen_by_pressing_them_and_taken_from_the_one_that_had_them() {
        let (mut keys, mut dialog) = (Keys::default(), Dialog::default());
        let say = |msg, dialog: &mut Dialog, keys: &mut Keys| dialog.update(msg, keys, Lang::Ru);
        let press = |k: Key, m| Msg::Pressed(k, NOWHERE, m);
        let main = Modifiers::COMMAND;
        assert_eq!(say(press(key("b"), main), &mut dialog, &mut keys), Step::Nothing, "it waits for nothing yet");
        say(Msg::Listen(Deed::Quote), &mut dialog, &mut keys);
        assert_eq!(say(press(Key::Named(Named::Control), main), &mut dialog, &mut keys), Step::Nothing);
        assert!(dialog.said.is_none() && dialog.listening.is_some());
        for (k, m) in [(key("q"), Modifiers::empty()), (key("c"), main), (Key::Named(Named::Enter), main)] {
            assert_eq!(say(press(k, m), &mut dialog, &mut keys), Step::Nothing);
            assert!(dialog.said.take().is_some() && dialog.listening.is_some(), "it says why and waits on");
        }
        assert_eq!(say(press(key("b"), main), &mut dialog, &mut keys), Step::Keep);
        assert!(dialog.said.as_ref().is_some_and(|(_, words)| words.contains("«Жирный»")), "{:?}", dialog.said);
        assert_eq!((keys.of(Deed::Quote), keys.of(Deed::Bold)), (vec![combo("Mod+B")], vec![]));
        assert_eq!(keys.pressed(&key("b"), NOWHERE, main), Some(Deed::Quote));
        let kept = keys.to_keep();
        assert_eq!(kept, serde_json::json!({"quote": ["Mod+B"]}));
        assert_eq!(Keys::kept(Some(&kept)), keys);
        // its usual keys come back to the one that had lost them
        say(Msg::GiveBack(Deed::Bold), &mut dialog, &mut keys);
        assert_eq!((keys.of(Deed::Quote), keys.of(Deed::Bold)), (vec![], vec![combo("Mod+B")]));
        say(Msg::Listen(Deed::Stop), &mut dialog, &mut keys);
        assert_eq!(say(press(Key::Named(Named::Escape), Modifiers::empty()), &mut dialog, &mut keys), Step::Nothing);
        assert_eq!(keys.of(Deed::Stop), [combo("Mod+.")]);
        say(Msg::Listen(Deed::Write), &mut dialog, &mut keys);
        assert_eq!(say(press(Key::Named(Named::Backspace), Modifiers::empty()), &mut dialog, &mut keys), Step::Keep);
        assert_eq!((keys.of(Deed::Write), keys.shown(Deed::Write, Lang::Ru)), (vec![], None));
        assert_eq!(Keys::kept(Some(&keys.to_keep())), keys, "none is kept as none");
        say(Msg::GiveAllBack, &mut dialog, &mut keys);
        assert_eq!(keys, Keys::default());
    }

    #[test]
    fn spoiled_keys_are_as_usual() {
        for wrong in [
            serde_json::json!(5),
            serde_json::json!({"bold": "Mod+B", "write": 7}),
            serde_json::json!({"bold": ["Hyper+B"], "stop": ["B"], "nothing": ["Mod+K"]}),
        ] {
            assert_eq!(Keys::kept(Some(&wrong)), Keys::default(), "{wrong}");
        }
        assert_eq!(Combo::parse("F13"), None);
        assert_eq!(Combo::parse(""), None);
        assert_eq!(Combo::parse("Mod+"), None);
    }

    #[test]
    fn the_window_hears_a_key_before_its_fields_and_leaves_the_text_to_the_editor() {
        let press = |k: Key, modifiers, repeat| keyboard::Event::KeyPressed {
            modified_key: k.clone(),
            key: k,
            physical_key: NOWHERE,
            location: keyboard::Location::Standard,
            modifiers,
            text: None,
            repeat,
        };
        let (keys, main) = (Keys::default(), Modifiers::COMMAND);
        assert_eq!(heard(&press(key("."), main, false), &keys, None, true), Taken::Yes(Some(Heard::Do(Deed::Stop))));
        assert_eq!(heard(&press(key("p"), main, true), &keys, None, true), Taken::Yes(None), "a key held down writes one sheet");
        assert_eq!(heard(&press(key("z"), main, true), &keys, None, true), Taken::Yes(Some(Heard::Do(Deed::Undo))));
        assert_eq!(heard(&press(key("b"), main, false), &keys, None, true), Taken::No);
        assert_eq!(heard(&press(key("c"), main, false), &keys, None, true), Taken::No);
        let waits = Dialog { listening: Some(Deed::Bold), said: None };
        let Taken::Yes(Some(Heard::Choose(Msg::Pressed(..)))) = heard(&press(key("."), main, false), &keys, Some(&waits), false)
        else {
            panic!("the keys are chosen, nothing is done")
        };
        let stop = heard(&press(key("."), main, false), &keys, Some(&waits), true);
        assert_eq!(stop, Taken::Yes(Some(Heard::Do(Deed::Stop))), "a plotter that moves is stopped whatever is open");
    }
}
