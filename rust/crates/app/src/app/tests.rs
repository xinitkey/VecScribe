//! The window as a person uses it, without drawing it.

use super::*;
use iced::{Point, mouse};

fn home(name: &str) -> PathBuf {
    let home = std::env::temp_dir().join(format!("vecscribe-app-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&home);
    std::fs::create_dir_all(&home).expect("a folder");
    home
}

fn typed(app: &mut App, text: &str) {
    for c in text.chars() {
        let _ = app.update(Message::Edited(text_editor::Action::Edit(text_editor::Edit::Insert(c))));
    }
}

/// The text with | at the cursor or « » around the selection, as the formatting bar sees it.
fn shown(app: &App) -> String {
    let (text, start, end) = app.marked();
    if start == end {
        format!("{}|{}", &text[..start], &text[start..])
    } else {
        format!("{}«{}»{}", &text[..start], &text[start..end], &text[end..])
    }
}

#[test]
fn earphones_are_not_taken_for_a_plotter() {
    let mut app = App::with_home(home("ports"), Start::default()).0;
    app.port = None;
    app.port_chosen = false;
    app.ports = Vec::new();
    let port = |name: &str, usb: bool| PortInfo { port: name.to_owned(), usb, bluetooth: !usb, ..PortInfo::default() };
    let demo = || PortInfo { port: "demo".to_owned(), ..PortInfo::default() };
    let list = |app: &mut App, ports: Vec<PortInfo>| {
        let _ = app.update(Message::Ports(ports));
        app.port.clone()
    };
    assert_eq!(list(&mut app, vec![port("/dev/cu.Buds", false), demo()]), None, "the person is asked");
    assert!(app.port_to_open().is_none());
    let plugged = vec![port("/dev/cu.usbserial-1", true), port("/dev/cu.Buds", false), demo()];
    assert_eq!(list(&mut app, plugged.clone()).as_deref(), Some("/dev/cu.usbserial-1"));
    let mut near = plugged.clone();
    near.push(port("/dev/cu.AirPods", false));
    assert_eq!(list(&mut app, near.clone()).as_deref(), Some("/dev/cu.usbserial-1"), "others that come near change nothing");
    near.push(port("/dev/cu.usbmodem2", true));
    assert_eq!(list(&mut app, near.clone()).as_deref(), Some("/dev/cu.usbmodem2"), "the one plugged in just now");
    let _ = app.update(Message::Port(Choice::new("/dev/cu.Buds".to_owned(), String::new())));
    near.push(port("/dev/cu.usbmodem3", true));
    assert_eq!(list(&mut app, near).as_deref(), Some("/dev/cu.Buds"), "what the person chose stays");
}

#[test]
fn a_damaged_calibration_is_told_of_at_the_start() {
    let home = home("spoiled");
    std::fs::write(home.join("profile.json"), "{\"pen\": {").expect("written");
    let (app, _) = App::with_home(home.clone(), Start::default());
    let said = app.plotter_said.clone().unwrap_or_default();
    assert!(said.contains("profile.damaged.json") && said.contains("заново"), "{said}");
    assert_eq!(app.toast.as_ref().map(|t| &t.0), Some(&said));
    assert!(app.plotter.update_profile(&serde_json::json!({"travel_x": 150.0})).is_ok(), "a new one can be made");
    assert!(App::with_home(home, Start::default()).0.plotter_said.is_none(), "it is told of once");
}

#[test]
fn the_formatting_bar_edits_the_selection_and_is_undone_at_once() {
    let home = home("marks");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    typed(&mut app, "Закон\nОма");
    app.editor.perform(text_editor::Action::SelectAll);
    let _ = app.update(Message::Mark(Tool::Bold));
    assert_eq!(shown(&app), "**«Закон**\n**Ома»**");
    let _ = app.update(Message::Mark(Tool::Bold));
    assert_eq!(shown(&app), "«Закон\nОма»");
    let _ = app.update(Message::Mark(Tool::Bullets));
    assert_eq!(shown(&app), "«- Закон\n- Ома»");
    let _ = app.update(Message::Undo);
    assert_eq!(app.text(), "Закон\nОма", "one button, one step back");
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert_eq!(app.text(), "Закон\nОма", "the bold on and off were steps of their own");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn lists_go_on_and_formulas_are_filled_in_place_by_place() {
    let home = home("lists");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    typed(&mut app, "- один");
    let _ = app.update(Message::MarkKey(MarkKey::Enter));
    assert_eq!(shown(&app), "- один\n- |");
    let _ = app.update(Message::MarkKey(MarkKey::Enter));
    assert_eq!(shown(&app), "- один\n|", "an empty item ends the list");
    typed(&mut app, "x ");
    let _ = app.update(Message::Template(0, 0));
    assert_eq!(shown(&app), "- один\nx $\\frac{«□»}{□}$");
    typed(&mut app, "1");
    let _ = app.update(Message::MarkKey(MarkKey::Tab(false)));
    assert_eq!(shown(&app), "- один\nx $\\frac{1}{«□»}$");
    let _ = app.update(Message::Palette(Some(1)));
    let _ = app.update(Message::Mark(Tool::Formula));
    assert_eq!(app.palette, None, "the formula button inside a formula closes the palette");
    let _ = app.update(Message::Mark(Tool::Formula));
    assert_eq!(app.palette, Some(0), "and opens it again");
    let _ = app.update(Message::MarkKey(MarkKey::Heading(1)));
    assert_eq!(shown(&app), "- один\n# x $\\frac{1}{«□»}$");
    app.format = Format::Plain;
    let _ = app.update(Message::MarkKey(MarkKey::Enter));
    let _ = app.update(Message::Mark(Tool::Bold));
    assert!(!app.text().contains("**"), "plain text has no bar");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_card_of_a_blank_sheet_is_closed_for_now_or_for_good() {
    let (mut app, home) = laid_out("blank", "");
    app.tour = None;
    assert!(app.shows_blank_page());
    let _ = app.view();
    let _ = app.update(Message::CloseBlank);
    assert!(!app.shows_blank_page() && kept::choices(&home).blank_card, "closed, but not for good");
    // chosen in the settings it is back at once
    let _ = app.update(Message::BlankCard(true));
    assert!(app.shows_blank_page());
    let _ = app.update(Message::BlankCard(false));
    assert!(!app.shows_blank_page() && !kept::choices(&home).blank_card, "never again");
    let _ = app.update(Message::OpenSettings);
    let _ = app.view();
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn pulled_panels_are_kept_and_put_back() {
    let home = home("panels");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    let usual = app.layout;
    let _ = app.update(Message::Pull(Edge::Left, Some(usual.left + 40.0)));
    let _ = app.update(Message::Pull(Edge::Text, Some(usual.editor - 60.0)));
    assert_eq!(app.layout.right, usual.right, "the other panel stays");
    assert_eq!(kept::choices(&home).panels, Panels::default(), "nothing is written while the hand moves");
    let _ = app.update(Message::Pulled);
    let _ = app.view();
    let (left, text) = (app.layout.left, app.layout.editor);
    assert!((left - usual.left - 40.0).abs() < 1.0 && (text - usual.editor + 60.0).abs() < 1.0);
    drop(app);
    // the next start has them, and there is a way back
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    assert_eq!((app.layout.left, app.layout.editor), (left, text));
    let _ = app.update(Message::Pull(Edge::Left, None));
    assert_eq!((app.layout.left, app.layout.editor), (usual.left, text));
    let _ = app.update(Message::UsualSizes);
    assert_eq!((app.layout.editor, kept::choices(&home).panels), (usual.editor, Panels::default()));
    let _ = std::fs::remove_dir_all(&home);
}

/// The whole window without a screen: the mouse goes through every layer of it, as it does on a screen.
struct Screen {
    tree: iced::advanced::widget::Tree,
    renderer: iced::Renderer,
}

impl Screen {
    fn new() -> Self {
        use iced::advanced::renderer::Headless;
        let renderer = smol::block_on(iced::Renderer::new(iced::Font::DEFAULT, iced::Pixels(16.0), Some("tiny-skia")));
        Self { tree: iced::advanced::widget::Tree::empty(), renderer: renderer.expect("tiny-skia") }
    }

    /// Lets the window hear of the mouse, tells the program what it answers, and gives the shape of the pointer.
    fn mouse(&mut self, app: &mut App, event: Option<mouse::Event>, at: Point) -> (mouse::Interaction, usize) {
        use iced::advanced::{Layout, Shell, clipboard, layout::Limits};
        let mut said = Vec::new();
        let mut view = app.view();
        self.tree.diff(&view);
        let node = view.as_widget_mut().layout(&mut self.tree, &self.renderer, &Limits::new(iced::Size::ZERO, WINDOW));
        let (all, cursor) = (iced::Rectangle::with_size(WINDOW), mouse::Cursor::Available(at));
        if let Some(event) = event {
            let mut shell = Shell::new(&mut said);
            let (event, layout) = (Event::Mouse(event), Layout::new(&node));
            let hears = view.as_widget_mut();
            hears.update(&mut self.tree, &event, layout, cursor, &self.renderer, &mut clipboard::Null, &mut shell, &all);
        }
        let shape = view.as_widget().mouse_interaction(&self.tree, Layout::new(&node), cursor, &all, &self.renderer);
        drop(view);
        let n = said.len();
        for message in said {
            let _ = app.update(message);
        }
        (shape, n)
    }

    fn drag(&mut self, app: &mut App, from: Point, to: Point) {
        self.mouse(app, Some(mouse::Event::CursorMoved { position: from }), from);
        self.mouse(app, Some(mouse::Event::ButtonPressed(mouse::Button::Left)), from);
        self.mouse(app, Some(mouse::Event::CursorMoved { position: to }), to);
        self.mouse(app, Some(mouse::Event::ButtonReleased(mouse::Button::Left)), to);
    }

    /// The first of the places where the pointer has that shape.
    #[track_caller]
    fn find(&mut self, app: &mut App, shape: mouse::Interaction, places: impl Iterator<Item = Point>) -> Point {
        let mut places = places;
        places.find(|&at| self.mouse(app, None, at).0 == shape).expect("such a place")
    }
}

#[test]
fn the_mouse_reaches_the_edges_and_the_cross_through_the_whole_window() {
    let (mut app, home) = laid_out("screen", "");
    // nothing of the first start lies over the window
    (app.tour, app.question, app.welcome) = (None, None, false);
    let mut screen = Screen::new();
    let was = app.layout;
    let beside = |x: f32| (0..WINDOW.width as i32).map(move |n| Point::new(x + n as f32, 190.0));
    let edge = screen.find(&mut app, mouse::Interaction::ResizingHorizontally, beside(0.0));
    screen.drag(&mut app, edge, Point::new(edge.x + 60.0, 300.0));
    assert_eq!(app.layout.left, (was.left + 60.0).round());
    let edge = screen.find(&mut app, mouse::Interaction::ResizingHorizontally, beside(edge.x + 120.0));
    screen.drag(&mut app, edge, Point::new(edge.x + 30.0, 190.0));
    assert_eq!(app.layout.right, (was.right - 30.0).round());
    // the text field is pulled out of what scrolls, and the mouse leaves the panel on the way
    let down = (150..WINDOW.height as i32).map(|y| Point::new(was.left / 2.0, y as f32));
    let edge = screen.find(&mut app, mouse::Interaction::ResizingVertically, down);
    screen.drag(&mut app, edge, Point::new(900.0, edge.y + 80.0));
    assert_eq!(app.layout.editor, (was.editor + 80.0).round());
    assert_eq!(kept::choices(&home).panels, app.choices.panels, "kept when it is let go");
    // the cross is the highest thing to press on the sheet
    let _ = app.update(Message::UsualSizes);
    let (left, right) = (was.left as i32 + 60, (WINDOW.width - was.right) as i32 - 60);
    let sheet = (60..700).step_by(3).flat_map(|y| (left..right).step_by(6).map(move |x| Point::new(x as f32, y as f32)));
    let cross = screen.find(&mut app, mouse::Interaction::Pointer, sheet);
    assert!(app.shows_blank_page());
    screen.drag(&mut app, cross, cross);
    assert!(!app.shows_blank_page());
    let _ = std::fs::remove_dir_all(&home);
}

fn cell_typed(app: &mut App, r: usize, c: usize, words: &str) {
    for ch in words.chars() {
        let edit = text_editor::Action::Edit(text_editor::Edit::Insert(ch));
        let _ = app.update(Message::Table(tabler::Msg::Cell(r, c, edit)));
    }
}

#[test]
fn the_minutes_till_the_sleep_are_kept_when_they_are_allowed() {
    let home = home("sleep");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    let _ = app.update(Message::OpenSettings);
    for (typed, kept) in [("4", 4), ("45", 45), ("450", 45), ("", 45)] {
        let _ = app.update(Message::SleepMinutes(typed.to_owned()));
        assert_eq!((app.choices.sleep_minutes, app.sleep_typed.as_deref()), (kept, Some(typed)));
        let _ = app.view();
    }
    let _ = app.update(Message::CloseSettings);
    assert!(app.sleep_typed.is_none(), "the field shows what is kept");
    assert_eq!(kept::choices(&home).sleep_minutes, 45);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_table_is_made_changed_and_taken_away_in_its_dialog() {
    let home = home("table");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    app.format = Format::Markdown;
    typed(&mut app, "До\nПосле");
    app.editor.move_to(text_editor::Cursor { position: text_editor::Position { line: 0, column: 2 }, selection: None });
    let _ = app.update(Message::OpenTable(None));
    cell_typed(&mut app, 0, 0, "Имя");
    cell_typed(&mut app, 1, 0, "Болт");
    // a row under the first, and two of its cells merged: clicked, the second with Shift
    let _ = app.update(Message::Table(tabler::Msg::Row(0)));
    let _ = app.update(Message::Table(tabler::Msg::Tool(tabler::Tool::RowBelow)));
    let click = |r, c| Message::Table(tabler::Msg::Cell(r, c, text_editor::Action::Click(iced::Point::ORIGIN)));
    let _ = app.update(click(1, 1));
    let _ = app.update(Message::Modifiers(keyboard::Modifiers::SHIFT));
    let _ = app.update(click(1, 2));
    let _ = app.update(Message::Modifiers(keyboard::Modifiers::empty()));
    let _ = app.update(Message::Table(tabler::Msg::Tool(tabler::Tool::Merge)));
    let _ = app.update(Message::Table(tabler::Msg::Width(0, "30".into())));
    let _ = app.update(Message::Table(tabler::Msg::Save));
    assert!(app.table.is_none());
    let table = "<!-- table: 30 * * -->\n| Имя |   |   |\n| --- | --- | --- |\n|   |   | << |\n| Болт |   |   |\n|   |   |   |";
    assert_eq!(app.text(), format!("До\n\n{table}\n\nПосле"));
    assert_eq!(shown(&app), format!("До\n\n|{table}\n\nПосле"), "the cursor at the table");
    let _ = app.update(Message::OpenTable(Some(0)));
    let _ = app.update(Message::Table(tabler::Msg::Remove));
    assert_eq!(app.text(), "До\n\nПосле");
    let _ = app.update(Message::Undo);
    assert_eq!(app.text(), format!("До\n\n{table}\n\nПосле"), "one step back brings it again");
    // a change that cannot be: told, and the table stays as it was
    let _ = app.update(Message::OpenTable(Some(0)));
    let _ = app.update(Message::Table(tabler::Msg::Column(0)));
    let _ = app.update(Message::Table(tabler::Msg::Tool(tabler::Tool::ColumnRight)));
    assert_eq!(app.toast.as_ref().map(|t| t.0.as_str()), Some("Сначала разделите объединённые ячейки"));
    let _ = app.update(Message::Table(tabler::Msg::Cancel));
    assert_eq!(app.text(), format!("До\n\n{table}\n\nПосле"));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn cells_pasted_from_a_spreadsheet_become_a_table() {
    let home = home("pasted");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    app.format = Format::Markdown;
    typed(&mut app, "Цены:");
    let paste = |text: &str| Message::Edited(text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(text.to_owned()))));
    let _ = app.update(paste("Болт\t1,5\nГайка\t2"));
    assert_eq!(app.text(), "Цены:\n\n<!-- table: noheader -->\n| Болт | 1,5 |\n| --- | --: |\n| Гайка | 2 |");
    let _ = app.update(Message::Undo);
    assert_eq!(app.text(), "Цены:");
    app.format = Format::Plain;
    let _ = app.update(paste("a\tb\n1\t2"));
    assert_eq!(app.text(), "Цены:a\tb\n1\t2", "plain text takes the tabs as they are");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_dropped_photo_goes_into_the_text_as_a_picture_with_its_settings() {
    let home = home("figure");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    app.format = Format::Markdown;
    typed(&mut app, "Схема:");
    let photo = home.join("Схема 1.png");
    {
        let file = std::fs::File::create(&photo).expect("a file");
        let mut png = png::Encoder::new(std::io::BufWriter::new(file), 4, 4);
        png.set_color(png::ColorType::Grayscale);
        png.write_header().expect("a header").write_image_data(&[0; 16]).expect("pixels");
    }
    let _ = app.update(Message::Dropped(photo.clone()));
    assert!(app.file.is_none(), "not opened as a file of its own");
    let kept = PictureStore::new(&home).add("Схема 1.png", &std::fs::read(&photo).expect("read"));
    let _ = app.update(Message::PictureKept(kept.map_err(|e| e.to_string())));
    assert_eq!(app.text(), "Схема:\n\n![](Схема-1.png){detail=finest}");
    assert_eq!(app.figure.as_ref().map(|f| f.at), Some(2), "its settings are open");
    // chosen with «Открыть файл», the same picture is opened on its own
    let mut chosen = App::with_home(home.clone(), Start::default()).0;
    chosen.format = Format::Markdown;
    typed(&mut chosen, "Схема:");
    let _ = chosen.update(Message::Chosen(Wanted::File, Ok(vec![photo.clone()])));
    assert_eq!(chosen.file.as_ref().map(|f| f.name.as_str()), Some("Схема 1.png"));
    let _ = app.update(Message::Figure(figures::Msg::Width("50".into())));
    let _ = app.update(Message::Figure(figures::Msg::Caption("Опыт".into())));
    let _ = app.update(Message::Figure(figures::Msg::Save));
    assert_eq!(app.text(), "Схема:\n\n![Опыт](Схема-1.png){width=50 detail=finest}");
    let _ = app.update(Message::OpenFigure(2));
    let _ = app.update(Message::Figure(figures::Msg::Alone));
    assert_eq!(app.text(), "Схема:");
    assert_eq!(app.file.as_ref().map(|f| f.name.as_str()), Some("Схема-1.png"), "drawn on its own");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_font_is_chosen_by_its_look() {
    let home = home("samples");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    let ids: Vec<String> = app.fonts.iter().map(|f| f.id.clone()).collect();
    let _ = app.update(Message::OpenSamples);
    let asked = app.samples.as_ref().map(|s| (s.text.clone(), s.asked));
    assert_eq!(asked, Some((app.lang.t("fontSample"), 0)));
    let written = |text: &str| work::font_samples(&home, &ids, text);
    let _ = app.update(Message::Samples(samples::Msg::Text("Ом".repeat(40))));
    assert_eq!(app.samples.as_ref().map(|s| s.text.chars().count()), Some(60), "as long as the field of the page");
    let _ = app.update(Message::SamplesDrawn(0, written("старое")));
    assert!(app.samples.as_ref().is_some_and(|s| s.shown().is_empty()), "an answer to an older question is dropped");
    let _ = app.update(Message::SamplesDrawn(1, written("Ом")));
    let shown: Vec<String> = app.samples.as_ref().map(|s| s.shown().into_iter().map(str::to_owned).collect()).unwrap_or_default();
    assert_eq!(shown, ids, "every font of the list");
    let other = ids.iter().find(|&id| Some(id.as_str()) != app.choices.font.as_deref()).cloned().expect("another font");
    let _ = app.update(Message::Samples(samples::Msg::Take(other.clone())));
    assert!(app.samples.is_none());
    assert_eq!(app.choices.font, Some(other));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn typing_is_undone_and_kept() {
    let home = home("typing");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    typed(&mut app, "Ом");
    assert_eq!(app.text(), "Ом");
    let _ = app.update(Message::Undo);
    assert_eq!(app.text(), "");
    let _ = app.update(Message::Redo);
    assert_eq!(app.text(), "Ом");
    let edits = app.edits;
    let _ = app.update(Message::KeepDraft(edits));
    assert_eq!(kept::draft(&home).text, "Ом");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_newer_layout_wins_and_pages_are_turned() {
    let home = home("pages");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    let text =
        (0..40).map(|i| format!("Абзац {i}: сила тока прямо пропорциональна напряжению.")).collect::<Vec<_>>().join("\n\n");
    typed(&mut app, &text);
    let asked = |app: &App| Asked {
        home: home.clone(),
        source: Source::Text { text: app.text(), format: app.format },
        sheet: app.choices.sheet.clone(),
        overrides: app.choices.overrides.clone(),
        style: app.choices.style.clone(),
        font: app.choices.font.clone(),
        from_zero: true,
    };
    let laid = work::lay(&asked(&app));
    let _ = app.update(Message::Laid(app.run - 1, Box::new(laid.clone())));
    assert!(app.laid.is_none(), "an old layout is not shown");
    let _ = app.update(Message::Laid(app.run, Box::new(laid)));
    let sheets = app.laid.as_ref().map_or(0, |l| l.sheets.len());
    assert!(sheets > 1, "{sheets} sheets");
    let _ = app.update(Message::Page(1));
    assert_eq!(app.page, 1);
    let _ = app.update(Message::Page(99));
    assert_eq!(app.page, sheets - 1);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_text_file_goes_into_the_editor() {
    let home = home("file");
    let file = home.join("notes.txt");
    std::fs::write(&file, "строка").expect("written");
    let (mut app, _) = App::with_home(home.clone(), Start { open: Some(file), ..Start::default() });
    assert_eq!((app.text().as_str(), app.format), ("строка", Format::Plain));
    let _ = app.update(Message::Dropped(home.join("book.docx")));
    assert!(app.told.is_some());
    let _ = std::fs::remove_dir_all(&home);
}

/// Opens a file of these bytes and lays it out as the window does.
fn opened(app: &mut App, name: &str, data: &[u8]) {
    let file = app.home.join(name);
    std::fs::write(&file, data).expect("written");
    let _ = app.update(Message::Dropped(file));
    let Some(f) = &app.file else { return };
    let source = Source::File {
        name: f.name.clone(),
        data: Arc::clone(&f.data),
        pages: f.pages.clone(),
        pictures: f.pictures,
        mode: f.mode,
        photo: app.opened.photo(),
        drawing: app.opened.drawing(),
        place: f.place,
    };
    let asked = Asked {
        home: app.home.clone(),
        source,
        sheet: app.choices.sheet.clone(),
        overrides: Default::default(),
        style: Default::default(),
        font: None,
        from_zero: true,
    };
    let laid = work::lay(&asked);
    let _ = app.update(Message::Laid(app.run, Box::new(laid)));
}

#[test]
fn a_file_that_cannot_be_read_is_told_of_in_words_and_does_not_stay_open() {
    let home = home("unreadable");
    let (mut app, _) = App::with_home(home.clone(), Start { lang: Some(Lang::Ru), ..Start::default() });
    for (name, data, said) in [
        ("снимок.HEIC", &b"ftypheic"[..], "HEIC не поддерживается"),
        ("архив.rar", b"Rar!", "Файлы RAR программа не читает"),
        ("доклад.docx", b"no zip", "он повреждён или на самом деле не DOCX"),
        ("доклад.pdf", b"no pdf", "PDF"),
        ("доклад.doc", b"old", "Старый формат .doc"),
    ] {
        opened(&mut app, name, data);
        let told = app.told.clone().unwrap_or_default();
        assert!(told.starts_with(&format!("{name}: ")) && told.contains(said), "{name}: {told}");
        assert!(app.file.is_none() && app.refused.is_none(), "{name}");
    }
    opened(&mut app, "таблица.csv", "a;b\n1;2".as_bytes());
    assert!(app.file.is_some());
    // pages written wrong are put right in the window
    assert!(!work::hopeless(&work::file_text(&home, "a.pdf", b"", "первая", false).expect_err("no such pages")));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_sheet_larger_than_the_plotter_reaches_is_explained() {
    let home = home("beyond");
    let (mut app, _) = App::with_home(home.clone(), Start { lang: Some(Lang::Ru), ..Start::default() });
    typed(&mut app, "Закон Ома");
    lay_again(&mut app);
    let mut laid = app.laid.clone().expect("laid out");
    assert_eq!(app.beyond(&laid), None);
    app.plotter.update_profile(&serde_json::json!({ "axes": { "calibrated": true } })).expect("kept");
    app.profile = app.plotter.profile();
    laid.reach = [0.0, 0.0, laid.width, laid.height];
    assert_eq!(app.beyond(&laid), None);
    laid.reach = [0.0, 0.0, 150.0, 190.0];
    let said = app.beyond(&laid).expect("told");
    assert!(said.contains("150 × 190 мм, а лист 165 × 205"), "{said}");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_font_dropped_is_chosen_and_one_of_the_user_can_go() {
    let Ok(data) = std::fs::read("/System/Library/Fonts/Supplemental/Arial.ttf") else { return };
    let home = home("ttf");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    let info = FontLibrary::new(home.join("fonts")).add_ttf(&data, "Arial.ttf", "", "абвгдеё").expect("traced");
    let _ = app.update(Message::FontAdded(Ok(info)));
    assert_eq!(app.choices.font.as_deref(), Some("arial"));
    assert!(app.fonts.iter().any(|f| f.id == "arial" && f.origin == FontOrigin::User));
    assert_eq!(kept::choices(&home).font.as_deref(), Some("arial"), "the choice is kept");
    let _ = app.update(Message::RemoveFont);
    assert_eq!(app.choices.font, None);
    assert!(!app.fonts.iter().any(|f| f.id == "arial"));
    let _ = app.update(Message::FontAdded(Err("x.ttf: not a TTF/OTF font".to_owned())));
    assert!(app.toast.as_ref().is_some_and(|t| t.1), "a refusal is told as one");
    let _ = std::fs::remove_dir_all(&home);
}

/// A window with a short text laid out.
fn laid_out(name: &str, text: &str) -> (App, PathBuf) {
    let home = home(name);
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    typed(&mut app, text);
    let asked = Asked {
        home: home.clone(),
        source: Source::Text { text: app.text(), format: app.format },
        sheet: app.choices.sheet.clone(),
        overrides: app.choices.overrides.clone(),
        style: app.choices.style.clone(),
        font: app.choices.font.clone(),
        from_zero: true,
    };
    let laid = work::lay(&asked);
    let _ = app.update(Message::Laid(app.run, Box::new(laid)));
    (app, home)
}

/// Lays out what the window has now, as its layout would.
fn lay_again(app: &mut App) {
    let asked = Asked {
        home: app.home.clone(),
        source: Source::Text { text: app.text(), format: app.format },
        sheet: app.choices.sheet.clone(),
        overrides: app.choices.overrides.clone(),
        style: app.choices.style.clone(),
        font: app.choices.font.clone(),
        from_zero: true,
    };
    let laid = work::lay(&asked);
    let _ = app.update(Message::Laid(app.run, Box::new(laid)));
}

#[test]
fn several_chosen_pictures_go_into_the_text_in_their_order() {
    let home = home("chosen-pictures");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    app.format = Format::Markdown;
    typed(&mut app, "Опыт");
    let _ = app.update(Message::Choose(Wanted::Pictures));
    assert!(app.choosing);
    let _ = app.update(Message::Choose(Wanted::File));
    let _ = app.update(Message::Chosen(Wanted::Pictures, Ok(Vec::new())));
    assert!(!app.choosing && app.text() == "Опыт", "a closed dialog changes nothing");
    let kept = vec![Ok("a.png".to_owned()), Err("b.gif: broken".to_owned()), Ok("c.svg".to_owned())];
    let _ = app.update(Message::PicturesKept(kept));
    assert_eq!(app.text(), "Опыт\n\n![](a.png){detail=finest}\n\n![](c.svg)");
    assert!(app.figure.is_none(), "several are only told");
    assert!(app.toast.as_ref().is_some_and(|t| t.0 == "b.gif: broken" && t.1), "{:?}", app.toast);
    let _ = app.update(Message::PicturesKept(vec![Ok("d.png".to_owned())]));
    assert!(app.figure.is_some(), "one opens its settings");
    let _ = app.update(Message::Chosen(Wanted::Font, Err("no dialog".to_owned())));
    assert!(app.toast.as_ref().is_some_and(|t| t.0 == "no dialog"));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_newer_release_is_told_and_a_failed_check_only_when_it_was_asked_for() {
    let (home, alone) = (home("releases"), home("releases-picture"));
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    assert!(app.checks_updates(), "on unless it was turned off");
    let offline = || Err(CheckError { code: "update_offline", message: "no network".to_owned() });
    let _ = app.update(Message::Checked(offline(), false));
    assert!(app.toast.is_none(), "being offline is not worth a word by itself");
    let _ = app.update(Message::CheckUpdate);
    assert!(app.updates.checking());
    let _ = app.update(Message::Checked(offline(), true));
    assert!(app.toast.as_ref().is_some_and(|t| t.0.starts_with("Нет связи с GitHub") && t.1), "{:?}", app.toast);
    assert!(app.updates.news().is_none());
    let page = "https://github.com/xinitkey/VecScribe/releases/tag/v99.0.0".to_owned();
    let _ = app.update(Message::Checked(Ok(Release { version: "99.0.0".to_owned(), page: page.clone() }), false));
    assert_eq!((app.updates.news().map(|r| r.version.as_str()), app.updates.page()), (Some("99.0.0"), page.as_str()));
    let _ = app.update(Message::HideNews);
    assert!(app.updates.news().is_none() && app.updates.newer().is_some());
    let _ = app.update(Message::AutoCheck(false));
    assert!(!app.checks_updates() && !kept::choices(&home).check_updates, "kept as the page keeps it");
    // a window that takes a picture of itself asks nobody
    let start = Start { picture: Some(alone.join("p.png")), ..Start::default() };
    assert!(!App::with_home(alone.clone(), start).0.checks_updates());
    let _ = std::fs::remove_dir_all(&home);
    let _ = std::fs::remove_dir_all(&alone);
}

#[test]
fn what_is_read_on_a_picture_or_a_photo_goes_into_the_text() {
    let home = home("read");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    typed(&mut app, "Кот\n![](a.png)\nПёс");
    let _ = app.update(Message::OpenFigure(1));
    let _ = app.update(Message::Figure(figures::Msg::Read));
    assert!(app.figure.as_ref().is_some_and(|f| f.reading), "it says it reads");
    let _ = app.update(Message::PictureRead(1, Ok("Прочитано\n".to_owned())));
    assert!(app.figure.is_none());
    assert_eq!(app.text(), "Кот\n\nПрочитано\n\nПёс");
    // a photo opened on its own: its text takes the place of the one typed, which is kept among the notes
    let _ = app.update(Message::TextRead("a.jpg".to_owned(), Ok("Строка с фото".to_owned())));
    assert_eq!((app.text().as_str(), app.format), ("Строка с фото", Format::Plain));
    let refused = work::Refusal { code: "text_none".to_owned(), values: serde_json::Map::new(), message: String::new() };
    let _ = app.update(Message::TextRead("a.jpg".to_owned(), Err(refused)));
    assert!(app.toast.as_ref().is_some_and(|t| t.0 == "На фото не найдено текста" && t.1), "{:?}", app.toast);
    // what is read on a photo arrives after another file was opened: that file stays
    let data = Arc::new(b"x".to_vec());
    app.file = Some(OpenFile::new("b.pdf".to_owned(), data));
    let _ = app.update(Message::TextRead("a.jpg".to_owned(), Ok("Поздно".to_owned())));
    assert!(app.file.is_some() && app.text() == "Строка с фото");
    let _ = std::fs::remove_dir_all(&home);
}

const TO: Address = Address { url: "https://example.org/v1", operator: ("Пример", "Example") };

#[test]
fn the_terms_are_accepted_once_before_the_tour() {
    let home = home("terms");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    assert_eq!((app.question, app.welcome), (Some(Question::Terms), true));
    let _ = app.update(Message::Legal(legal::Msg::SetLang(Lang::En)));
    assert_eq!(app.lang, Lang::En);
    let _ = app.update(Message::Legal(legal::Msg::Open(Paper::Terms)));
    assert_eq!(app.paper, Some(Paper::Terms));
    let _ = app.update(Message::Legal(legal::Msg::Close));
    assert!(app.paper.is_none() && app.question.is_some(), "read is not yet accepted");
    let _ = app.update(Message::Legal(legal::Msg::Accept));
    // without an address for them nothing is asked about statistics
    assert_eq!((app.question, app.stats_allowed, app.welcome), (None, None, true));
    assert_eq!(App::with_home(home.clone(), Start::default()).0.question, None);
    // a program that has an address asks about them alone
    let with = || Start { stats: Some(TO), ..Start::default() };
    let (mut app, _) = App::with_home(home.clone(), with());
    assert_eq!(app.question, Some(Question::Stats));
    let _ = app.update(Message::Legal(legal::Msg::Stats(false)));
    assert_eq!((app.question, app.stats_allowed), (None, Some(false)));
    let (again, _) = App::with_home(home.clone(), with());
    assert_eq!((again.question, again.stats_allowed), (None, Some(false)), "a no is not asked about again");
    // what is run by itself has nobody to ask
    let alone = home.join("alone");
    let start = Start { calibrate: Some(("demo".to_owned(), "panel".to_owned())), ..with() };
    assert_eq!(App::with_home(alone, start).0.question, None);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn sheets_are_counted_only_after_a_yes_and_on_a_real_plotter() {
    let (mut app, home) = laid_out("counted", "Кот и пёс.");
    let counts = home.join("usage.json");
    let write = |app: &mut App, label: &str| {
        app.written_from = Some(app.made_from());
        app.count_sheet(label);
    };
    write(&mut app, "sheet 1");
    assert!(!counts.exists(), "there is no address");
    app.stats = Some(TO);
    write(&mut app, "sheet 1");
    assert!(!counts.exists(), "nobody was asked");
    let _ = app.update(Message::Legal(legal::Msg::Stats(true)));
    app.plotter_status.simulated = true;
    write(&mut app, "sheet 1");
    assert!(!counts.exists(), "the simulated plotter writes nothing");
    app.plotter_status.simulated = false;
    write(&mut app, "sheet 1 part");
    write(&mut app, "outline");
    assert!(!counts.exists(), "only whole sheets are sheets");
    write(&mut app, "sheet 1");
    let data = Arc::new(Vec::new());
    app.file = Some(OpenFile::new("a.jpg".to_owned(), data));
    write(&mut app, "sheet 2");
    let told = Usage::new(&home).next(stats::today(), &system::Place::default());
    assert_eq!(told["sheets"], serde_json::json!({"photo": 1, "text": 1}));
    // a change of mind takes back what was counted
    let _ = app.update(Message::Legal(legal::Msg::Stats(false)));
    assert!(!counts.exists());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn an_error_of_the_last_start_is_told_of_until_it_is_answered() {
    let home = home("crashed");
    let said = r#"{"version": "0.1.0", "place": "crates/app/src/work.rs:7:9", "words": "gone"}"#;
    std::fs::write(home.join("crash.json"), said).expect("written");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    assert!(app.crash.is_some());
    let _ = app.update(Message::ReportReady("macOS 15.1 (aarch64)".to_owned()));
    let report = app.report.as_ref().expect("the report").text();
    assert!(report.contains("crates/app/src/work.rs:7:9") && report.contains("macOS 15.1"), "{report}");
    let _ = app.update(Message::Report(report::Msg::Close));
    assert!(app.report.is_none() && app.crash.is_some(), "closed without being sent");
    let _ = app.update(Message::ForgetCrash);
    assert!(app.crash.is_none() && App::with_home(home.clone(), Start::default()).0.crash.is_none());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_tour_is_offered_once_and_its_sample_takes_the_place_of_the_text() {
    let home = home("tour");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    assert!(app.welcome, "the first start offers the tour");
    let _ = app.update(Message::StartTour);
    assert!(!app.welcome);
    assert_eq!(app.tour.as_ref().map(Tour::target), Some(Target::Connect));
    typed(&mut app, "Мой текст");
    // without a plotter the lessons are skipped as far as the text
    while app.tour.as_ref().is_some_and(|t| t.target() != Target::Text) {
        let _ = app.update(Message::Tour(tour::Msg::Next));
    }
    let _ = app.update(Message::Tour(tour::Msg::Extra));
    assert_eq!(app.text(), Lang::Ru.t("tSampleText"));
    assert_eq!(app.format, Format::Markdown);
    let _ = app.update(Message::Tour(tour::Msg::Close));
    assert!(app.tour.is_none());
    let (again, _) = App::with_home(home.clone(), Start::default());
    assert!(!again.welcome, "a tour taken is not offered again");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn what_is_done_to_a_frame_on_the_sheet_goes_into_the_text() {
    const TABLE: &str = "| а | б |\n|---|---|\n| 1 | 2 |";
    let (mut app, home) = laid_out("frames", &format!("Кот и пёс.\n\n{TABLE}"));
    let table = app.sheet.frame(0).cloned().expect("the table has a frame");
    assert_eq!((table.kind, table.lines.clone()), (vecscribe_layout::ElementKind::Table, Some(2..5)));
    // made narrower by its grip: the text says how wide it is
    let narrower = frames::Size { width: table.width - 20.0, ..frames::Size::of(&table) };
    let _ = app.update(Message::Chose(Chose::Stretched(0, narrower)));
    assert!(app.text().contains("<!-- table:"), "{}", app.text());
    assert!(app.text().starts_with("Кот и пёс."));
    // while the text is not the one on the sheet nothing is done to it
    let stretched = app.text();
    let _ = app.update(Message::Chose(Chose::Remove(0)));
    assert_eq!(app.text(), stretched, "the sheet is of another text");
    let _ = app.update(Message::Undo);
    assert_eq!(app.text(), format!("Кот и пёс.\n\n{TABLE}"), "one undo takes it back");
    let _ = app.update(Message::Chose(Chose::Remove(0)));
    assert_eq!(app.text().trim_end(), "Кот и пёс.");
    // a double click on a written word chooses it in the text
    lay_again(&mut app);
    let word = app.laid.as_ref().and_then(|l| l.words.iter().find(|w| w.text.contains("пёс")).cloned()).expect("a word");
    let (x, y) = ((word.x + word.width / 2.0) as f32, (word.y - 2.0) as f32);
    let _ = app.update(Message::Chose(Chose::Word(x, y)));
    assert_eq!(shown(&app), "Кот и «пёс».\n");
    let _ = std::fs::remove_dir_all(&home);
}

const DRAWING: &[u8] = br#"<svg xmlns="http://www.w3.org/2000/svg" width="40mm" height="20mm" viewBox="0 0 40 20">
    <path d="M1 1H39V19H1Z" fill="none" stroke="black"/></svg>"#;

#[test]
fn a_picture_dragged_on_the_sheet_says_its_place_in_the_text() {
    let home = home("free");
    std::fs::create_dir_all(home.join("pictures")).expect("a folder");
    std::fs::write(home.join("pictures/plan.svg"), DRAWING).expect("written");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    app.format = Format::Markdown;
    typed(&mut app, "Опыт первый.\n\n![Схема](plan.svg){width=40 align=right}\n\nВывод из опыта.");
    lay_again(&mut app);
    let before = app.text();
    let f = app.sheet.frame(0).cloned().expect("the picture has a frame");
    assert!(!f.free);
    let put = frames::Size { place: Some((70.0, 120.0)), ..frames::Size::of(&f) };
    let _ = app.update(Message::Chose(Chose::Stretched(0, put)));
    assert!(app.text().contains("![Схема](plan.svg){width=40 x=70 y=120 sheet=1}"), "{}", app.text());
    lay_again(&mut app);
    let f = app.sheet.frame(0).cloned().expect("it still has");
    assert!(f.free && (f.x, f.y) == (70.0, 120.0), "{f:?}");
    // its dialog knows the place, and gives the picture back to the text
    let _ = app.update(Message::Chose(Chose::Open(0)));
    assert!(app.figure.is_some());
    let _ = app.update(Message::Figure(figures::Msg::Align(Choice::new("left".to_owned(), String::new()))));
    let _ = app.update(Message::Figure(figures::Msg::Save));
    assert!(app.text().contains("![Схема](plan.svg){width=40 align=left}"), "{}", app.text());
    let _ = app.update(Message::Undo);
    let _ = app.update(Message::Undo);
    assert_eq!(app.text(), before, "each of them is one step back");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_drawing_opened_alone_is_dragged_and_the_next_one_stands_in_the_middle() {
    let home = home("free-alone");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    let turned = Choice::new("1".to_owned(), String::new());
    let _ = app.update(Message::Opened(opened::Set::Scale(turned)));
    opened(&mut app, "a.svg", DRAWING);
    let f = app.sheet.frame(0).cloned().expect("a frame to hold it by");
    assert_eq!((f.kind, f.free, f.lines.clone()), (vecscribe_layout::ElementKind::Drawing, false, None));
    let put = frames::Size { place: Some((12.0, 34.0)), ..frames::Size::of(&f) };
    let _ = app.update(Message::Chose(Chose::Stretched(0, put)));
    assert_eq!(app.file.as_ref().and_then(|f| f.place), Some((12.0, 34.0)));
    opened(&mut app, "b.svg", DRAWING);
    assert_eq!(app.file.as_ref().and_then(|f| f.place), None);
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_part_of_the_sheet_is_chosen_with_a_box_and_written_alone() {
    let (mut app, home) = laid_out("part", "Первая строка листа.\n\nВторая строка, совсем другая.");
    let sheet: Vec<work::Stroke> = app.laid.as_ref().expect("laid").sheets[0].iter().map(work::to_mm).collect();
    let whole = app.writing().expect("a sheet");
    assert!(matches!(whole.strokes(), Cow::Borrowed(_)));
    assert_eq!((whole.label.as_str(), whole.strokes().len()), ("sheet 1", sheet.len()));
    let _ = app.update(Message::Part);
    assert!(app.sheet.choosing);
    // a box around the upper half of what is written
    let (top, bottom) = sheet.iter().flatten().fold((f32::MAX, f32::MIN), |(t, b), p| (t.min(p.y), b.max(p.y)));
    let b = [0.0, top - 1.0, 500.0, (top + bottom) / 2.0];
    let _ = app.update(Message::Chose(Chose::Moved(b)));
    let _ = app.update(Message::Chose(Chose::Done));
    assert!(!app.sheet.choosing);
    assert_eq!(app.part_box(), Some(b));
    let part = app.writing().expect("a part");
    let inside = sheet.iter().filter(|s| sheet::is_inside(s, b)).count();
    assert_eq!((part.label.as_str(), part.strokes().len()), ("sheet 1 part", inside));
    assert!(0 < inside && inside < sheet.len(), "{inside} of {}", sheet.len());
    // «Весь лист» goes back to the whole
    let _ = app.update(Message::Part);
    assert_eq!((app.part_box(), app.sheet.choosing), (None, false));
    // a box with nothing in it chooses nothing
    let _ = app.update(Message::Part);
    let _ = app.update(Message::Chose(Chose::Moved([0.0, 250.0, 1.0, 251.0])));
    let _ = app.update(Message::Chose(Chose::Done));
    assert_eq!((app.part_box(), app.sheet.choosing), (None, false));
    assert_eq!(app.writing().expect("a sheet").label, "sheet 1");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_editor_offers_writing_only_after_setup_and_never_after_a_stop() {
    let (mut app, home) = laid_out("readiness", "На листе");
    let plotter = Arc::clone(&app.plotter);
    assert!(!app.ready_to_write());
    plotter.connect("mock", 115_200, false).expect("connected");
    let _ = app.update(Message::PlotterTick);
    assert!(!app.ready_to_write(), "the zero is missing");
    plotter.command(Command::Zero).expect("zero");
    let _ = app.update(Message::PlotterTick);
    assert!(app.ready_to_write());
    plotter.emergency_stop().expect("stopped");
    let _ = app.update(Message::PlotterTick);
    assert!(!app.ready_to_write());
    plotter.disconnect().expect("disconnected");
    let _ = std::fs::remove_dir_all(&home);
}

/// Where the ring is once it has got there, mm of the sheet.
fn ring(app: &App) -> Option<(f32, f32)> {
    app.sheet.pen_at(Instant::now() + Duration::from_secs(5)).map(|p| (p.x, p.y))
}

#[test]
fn a_ring_shows_where_the_pen_is_on_the_sheet() {
    let (mut app, home) = laid_out("ring", "Где перо?");
    let p = Arc::clone(&app.plotter);
    assert_eq!(ring(&app), None);
    p.connect("demo", 115_200, false).expect("connected");
    let _ = app.update(Message::PlotterTick);
    assert_eq!(ring(&app), None, "not before the zero is set");
    p.command(Command::Zero).expect("zero");
    let (width, height) = app.sheet.size();
    let mut wait_for = |what: &str, x: f32, y: f32| {
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            let _ = app.update(Message::PlotterTick);
            let at = ring(&app);
            if at.is_some_and(|(a, b)| (a - x).abs() < 0.02 && (b - y).abs() < 0.02) {
                return;
            }
            assert!(Instant::now() < deadline, "{what}: {at:?}, not {x}, {y}");
            std::thread::sleep(Duration::from_millis(20));
        }
    };
    let corner = p.profile().axes.corner;
    let (x, y) = (if corner.is_right() { width } else { 0.0 }, if corner.is_bottom() { height } else { 0.0 });
    wait_for("the corner of the zero", x, y);
    // into the sheet from whichever corner, as it is seen
    let (across, dx) = if corner.is_right() { (Direction::Left, -10.0) } else { (Direction::Right, 10.0) };
    let (along, dy) = if corner.is_bottom() { (Direction::Up, -20.0) } else { (Direction::Down, 20.0) };
    p.command(Command::JogPage { direction: across, distance: 10.0 }).expect("a jog");
    wait_for("across", x + dx, y);
    p.command(Command::JogPage { direction: along, distance: 20.0 }).expect("a jog");
    wait_for("along", x + dx, y + dy);
    p.disconnect().expect("let go");
    let _ = app.update(Message::PlotterTick);
    assert_eq!(ring(&app), None, "not without a plotter");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_sheet_follows_the_pen_and_who_changes_the_text_sees_the_new_version() {
    let (mut app, home) = laid_out("follow", "Пишет плоттер, а окно смотрит.");
    let p = Arc::clone(&app.plotter);
    p.connect("demo", 115_200, false).expect("connected");
    p.command(Command::Zero).expect("zero");
    let writing = app.writing().expect("a sheet");
    let strokes = writing.strokes();
    p.draw_sheet(&strokes, writing.width, writing.height, &writing.label).expect("writing");
    let _ = app.update(Message::PlotterTick);
    let job = app.plotter_status.job.clone();
    assert!(job.running());
    assert_eq!(app.following, Some(job.drawn));
    assert_eq!(app.ink.as_ref().map(|(id, s, _)| (*id, s.len())), Some((job.id, strokes.len())));
    assert!(app.look_note().is_none());
    assert!(ring(&app).is_some(), "the ring is on the sheet that is written");
    p.pause(); // a paused job still has the sheet, and it waits for the test
    // a new version of the text: the window shows it and says so
    typed(&mut app, " Ещё.");
    let (mut again, _) = laid_out("follow-new", &app.text());
    let laid = again.laid.take().expect("laid");
    let _ = app.update(Message::Laid(app.run, Box::new(Ok(laid))));
    assert!(!app.look_job);
    assert_eq!(app.following, None);
    assert_eq!(ring(&app), None, "the pen is not on the new version");
    assert_eq!(app.look_note().map(|(said, _)| said), Some(app.lang.t("lookNew")));
    let _ = app.update(Message::LookOther);
    assert!(app.look_job && app.following.is_some());
    assert!(ring(&app).is_some());
    app.page = 1; // another sheet than the one that is written
    assert_eq!(app.pen_on_sheet(), None);
    app.page = 0;
    p.cancel();
    let deadline = Instant::now() + Duration::from_secs(20);
    while p.drawing() && Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(20));
    }
    let _ = app.update(Message::PlotterTick);
    assert_eq!(app.following, None);
    assert!(app.look_note().is_none());
    let _ = p.disconnect();
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn a_sheet_of_two_pens_waits_for_the_other_one_and_says_so() {
    use crate::pens::Msg;
    use vecscribe_layout::Part;
    let (mut app, home) = laid_out("pens", "# Закон\n\nСила тока.");
    let one = app.writing().expect("a sheet");
    assert!(one.pens().list().is_empty(), "one pen writes everything until it is chosen otherwise");
    let _ = app.update(Message::Pens(Msg::Give(Part::Heading, 2)));
    let _ = app.update(Message::Pens(Msg::Name(2, "красная".to_owned())));
    let writing = app.writing().expect("a sheet");
    assert!([1, 2].iter().all(|pen| writing.pens().list().contains(pen)), "{:?}", writing.pens());
    // kept for the next start
    let (again, _) = App::with_home(home.clone(), Start::default());
    assert_eq!(again.choices.pens, app.choices.pens);

    let p = Arc::clone(&app.plotter);
    p.connect("mock", 115_200, false).expect("connected");
    p.command(Command::KeepMotorsOn).expect("held for pen changes");
    p.command(Command::Zero).expect("zero");
    p.draw_sheet_with_pens(&writing.strokes(), &writing.pens(), writing.width, writing.height, &writing.label).expect("writing");
    let mut asked = Vec::new();
    let deadline = Instant::now() + Duration::from_secs(20);
    while Instant::now() < deadline {
        std::thread::sleep(Duration::from_millis(10));
        let _ = app.update(Message::PlotterTick);
        if let Some(change) = app.plotter_status.job.change.clone() {
            assert!(app.title().starts_with("Поставьте ручку"), "{}", app.title());
            asked.push(change.pen);
            p.resume().expect("the pen is in");
        } else if app.plotter_status.job.state == "done" {
            break;
        }
    }
    asked.dedup();
    assert_eq!((app.plotter_status.job.state, asked.len()), ("done", 1), "{asked:?}");
    let _ = p.disconnect();

    let _ = app.update(Message::Pens(Msg::One));
    assert!(app.writing().expect("a sheet").pens().list().is_empty());
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn times_are_written_as_on_the_page() {
    assert_eq!(
        (clock(0.0), clock(65.4), clock(3599.6), clock(3723.0), clock(-3.0)),
        ("0:00".to_owned(), "1:05".to_owned(), "1:00:00".to_owned(), "1:02:03".to_owned(), "0:00".to_owned())
    );
}

#[test]
fn a_whole_sheet_done_turns_to_the_next_and_asks_for_it() {
    let text = (0..40).map(|i| format!("Абзац {i}: сила тока прямо пропорциональна напряжению.")).collect::<Vec<_>>();
    let (mut app, home) = laid_out("next", &text.join("\n\n"));
    let n = app.laid.as_ref().map_or(0, |l| l.sheets.len());
    assert!(n > 1);
    let done = |label: &str| JobStatus { state: "done", label: label.to_owned(), elapsed: 65.0, ..JobStatus::default() };
    app.plotter_status.job = done("sheet 1");
    let _ = app.job_ended();
    assert_eq!(app.page, 1);
    let asking = app.asking.take().expect("asked");
    assert_eq!(asking.question, format!("Лист 1 готов\n\nСмените лист: следующий 2 из {n}"));
    assert_eq!((asking.yes.as_str(), asking.no.as_str()), ("Лист на месте, писать", "Позже"));
    assert!(matches!(*asking.then, Message::WriteSheet));
    assert_eq!(app.toast.as_ref().map(|t| t.0.as_str()), Some("Готово за 1:05"));
    // the outline, a part, another sheet or the last one: no question
    for label in ["outline", "sheet 1", "sheet 2 part"] {
        app.plotter_status.job = done(label);
        let _ = app.job_ended();
        assert!(app.asking.is_none() && app.page == 1, "{label}");
    }
    app.plotter_status.job = JobStatus { state: "failed", error: Some("error:33".to_owned()), ..done("sheet 2") };
    let _ = app.job_ended();
    assert_eq!((app.page, app.toast.as_ref().map(|t| (t.0.as_str(), t.1))), (1, Some(("Ошибка: error:33", true))));
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn the_title_tells_the_progress_and_a_sheet_done_while_away() {
    let home = home("title");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    assert_eq!(app.title(), "VecScribe");
    let job = |state: &'static str| JobStatus {
        state,
        label: "sheet 1".to_owned(),
        drawn: 37,
        strokes: 100,
        sent: 5,
        total: 10,
        ..JobStatus::default()
    };
    app.plotter_status.job = job("running");
    assert_eq!(app.title(), "37% · VecScribe");
    app.plotter_status.job = job("held");
    assert_eq!(app.title(), "Пауза · VecScribe");
    let _ = app.update(Message::Unseen);
    app.plotter_status.job = job("done");
    let _ = app.job_ended();
    assert_eq!(app.title(), "Готово · VecScribe");
    let _ = app.update(Message::Seen);
    assert_eq!(app.title(), "VecScribe");
    app.plotter_status.job = job("done"); // looked at while it ended: nothing to tell later
    let _ = app.job_ended();
    assert_eq!(app.title(), "VecScribe");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn scales_are_written_as_on_the_page() {
    assert_eq!(ratio(2.5), "2.5:1");
    assert_eq!(ratio(0.25), "1:4");
    assert_eq!(ratio(1.0), "1:1");
}

#[test]
fn a_problem_is_told_in_its_words() {
    let r = Refusal { code: "no such code".to_owned(), values: serde_json::Map::new(), message: "in English".to_owned() };
    assert_eq!(explain(Lang::Ru, &r), "in English");
    let r = Refusal { code: "unsafe".to_owned(), ..r };
    assert_eq!(explain(Lang::Ru, &r), "Проверка не пропустила движение, плоттер стоит: in English");
    assert_eq!(
        Lang::Ru.tf("jobRunning", &job_values(&JobStatus { sent: 65, total: 200, ..JobStatus::default() })),
        "32 % · 0:00 из ≈0:00"
    );
}

#[test]
fn the_keys_of_the_editor_are_its_own_only_while_it_has_the_keyboard() {
    let press = |key: Key, modifiers, status| text_editor::KeyPress {
        modified_key: key.clone(),
        key,
        physical_key: keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
        modifiers,
        text: None,
        status,
    };
    let there = text_editor::Status::Focused { is_hovered: false };
    let none = keyboard::Modifiers::empty();
    let command = keyboard::Modifiers::COMMAND;
    let keys = Keys::default();
    for (key, modifiers) in
        [(Key::Named(Named::Enter), none), (Key::Named(Named::Tab), none), (Key::Character("b".into()), command)]
    {
        assert!(editor_key(press(key.clone(), modifiers, there), true, &keys).is_some(), "{key:?}");
        for elsewhere in [text_editor::Status::Active, text_editor::Status::Hovered] {
            let pressed = editor_key(press(key.clone(), modifiers, elsewhere), true, &keys);
            assert!(pressed.is_none(), "{key:?} is for another field");
        }
    }
    let heading = editor_key(press(Key::Character("2".into()), command | keyboard::Modifiers::ALT, there), true, &keys);
    assert!(matches!(heading, Some(text_editor::Binding::Custom(Message::MarkKey(MarkKey::Heading(2))))));
}

#[test]
fn hot_keys_do_what_their_buttons_do_and_nothing_without_them() {
    let home = home("hot-keys");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    app.editor = text_editor::Content::with_text("Закон Ома");
    let press = |app: &mut App, deed| {
        let _ = app.update(Message::Key(Heard::Do(deed)));
    };
    assert!(app.asks(), "the terms are asked about first");
    press(&mut app, Deed::Settings);
    press(&mut app, Deed::Table);
    assert!(!app.settings && app.table.is_none());
    press(&mut app, Deed::Bigger);
    assert_eq!(app.choices.scale, 110, "the size is changed under a dialog too");
    press(&mut app, Deed::UsualSize);
    (app.welcome, app.question) = (false, None);
    press(&mut app, Deed::Table);
    assert!(app.table.take().is_some());
    press(&mut app, Deed::Notes);
    assert!(app.notebook.dialog.take().is_some());
    // no plotter: there is nothing to write on, to stop or to hold
    for deed in [Deed::Write, Deed::Pause, Deed::Stop] {
        press(&mut app, deed);
        assert!(!app.acting && !app.plotter_status.job.running(), "{deed:?}");
    }
    // changed by hand, and kept for the next start
    press(&mut app, Deed::Keys);
    let say = |app: &mut App, msg| {
        let _ = app.update(Message::Keys(msg));
        let _ = app.view();
    };
    let f8 = |key| {
        keys::Msg::Pressed(
            key,
            keyboard::key::Physical::Unidentified(keyboard::key::NativeCode::Unidentified),
            keyboard::Modifiers::empty(),
        )
    };
    say(&mut app, keys::Msg::Listen(Deed::Table));
    say(&mut app, f8(Key::Named(Named::F8)));
    assert_eq!(kept::choices(&home).keys.shown(Deed::Table, Lang::Ru).as_deref(), Some("F8"));
    let _ = app.update(Message::Leave);
    assert!(app.keys_dialog.is_none(), "Escape closes the dialog");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn words_are_found_and_replaced_in_the_editor() {
    let home = home("seek");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    app.editor = text_editor::Content::with_text("Ток I\nток и заряд\nТОК");
    let _ = app.update(Message::Seek(seek::Msg::Open));
    let _ = app.update(Message::Seek(seek::Msg::What("ток".to_owned())));
    let _ = app.view();
    assert_eq!(app.editor.selection().as_deref(), Some("Ток"));
    let _ = app.update(Message::Seek(seek::Msg::Next));
    assert_eq!(app.editor.cursor().position.line, 1);
    let _ = app.update(Message::Seek(seek::Msg::With("поток".to_owned())));
    let _ = app.update(Message::Seek(seek::Msg::Replace));
    assert_eq!(app.text(), "Ток I\nпоток и заряд\nТОК");
    assert_eq!(app.editor.selection().as_deref(), Some("ТОК"), "on to the next one, not into what was put there");
    let _ = app.update(Message::Seek(seek::Msg::ReplaceAll));
    assert_eq!(app.text(), "поток I\nпопоток и заряд\nпоток");
    let _ = app.update(Message::Undo);
    assert_eq!(app.text(), "Ток I\nпоток и заряд\nТОК", "all of them are one step back");
    let _ = app.update(Message::LeaveField);
    assert!(app.seek.is_some(), "a dialog lies over the window: Escape is for it");
    (app.welcome, app.question) = (false, None);
    let _ = app.update(Message::LeaveField);
    assert!(app.seek.is_none());
    let _ = app.update(Message::Seek(seek::Msg::Next));
    assert_eq!(app.seek.as_ref().map(|s| s.what.as_str()), Some("ток"), "F3 looks for the same again");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn everything_is_as_big_as_was_chosen_when_the_window_has_room() {
    let home = home("scale");
    let (mut app, _) = App::with_home(home.clone(), Start::default());
    assert_eq!(app.scale(), 1.0);
    let _ = app.update(Message::SetScale(150));
    assert_eq!(app.scale(), 1.33, "a window of 1280 points holds the panels no bigger");
    // the size is told in the bigger points
    let _ = app.update(Message::Resized(iced::Size::new(2000.0 / 1.33, 1200.0 / 1.33)));
    assert_eq!(app.scale(), 1.5);
    let _ = app.update(Message::Measured(iced::Size::new(2000.0 / 1.5, 1200.0 / 1.5), 1.5));
    assert_eq!((app.scale(), app.window.width.round()), (1.5, 2000.0));
    let _ = app.update(Message::ScaleBy(Some(Turn::Down)));
    assert_eq!((app.scale(), kept::choices(&home).scale), (1.25, 125));
    let _ = app.update(Message::ScaleBy(None));
    assert_eq!(app.scale(), 1.0);
    let _ = app.update(Message::ScaleBy(Some(Turn::Down)));
    assert_eq!(app.scale(), 1.0, "never smaller than usual");
    let _ = std::fs::remove_dir_all(&home);
}

#[test]
fn what_comes_back_from_a_backup_is_in_the_window_at_once() {
    use crate::backup::{Msg, Work};
    use vecscribe_backup::Calibration;
    let (old, new, out) = (home("backup-old"), home("backup-new"), home("backup-out"));
    let (mut app, _) = App::with_home(old.clone(), Start::default());
    typed(&mut app, "Закон Ома");
    let _ = app.update(Message::SetUnits(Units::Inches));
    let _ = app.update(Message::SetLang(Lang::En));
    // what is typed last is in it, though it was not kept yet
    let _ = app.update(Message::Backup(Msg::Save));
    assert!(app.asks(), "the dialog is open");
    let Msg::Saved(Ok((file, _))) = Work::Save.done(&old, &out, Lang::Ru) else { panic!("not saved") };
    // while files are read and written the dialog stays, and the draft is not written
    let _ = app.update(Message::Backup(Msg::Close));
    assert!(app.backup.is_some());
    app.keep_draft();

    let (mut app, _) = App::with_home(new.clone(), Start::default());
    let _ = app.update(Message::Dropped(file.clone()));
    assert!(app.backup.is_some() && app.file.is_none(), "looked into, not laid out");
    let _ = app.update(Message::Backup(Work::Look(file.clone()).done(&new, &out, Lang::Ru)));
    assert_eq!(app.text(), "", "nothing yet");
    let _ = app.update(Message::Backup(Msg::Restore));
    let _ = app.update(Message::Backup(Work::Restore(file, Calibration::IfMissing).done(&new, &out, Lang::Ru)));
    assert_eq!((app.text().trim_end(), app.lang, app.choices.units), ("Закон Ома", Lang::En, Units::Inches));
    app.question = None; // a new program asks for its terms first
    let _ = app.update(Message::Leave);
    assert!(app.backup.is_none(), "Escape closes it when it is done");
    for folder in [old, new, out] {
        let _ = std::fs::remove_dir_all(folder);
    }
}

#[test]
fn a_line_of_a_graph_that_is_wrong_is_explained_in_the_language_of_the_window() {
    let values = serde_json::json!({"line": 3, "reason": "unknown", "what": "", "why": "neither a function nor points"});
    let refusal = Refusal {
        code: "graph_formula".to_owned(),
        values: values.as_object().expect("an object").clone(),
        message: "graph, line 3: neither a function nor points".to_owned(),
    };
    let said = explain(Lang::Ru, &refusal);
    assert!(said.starts_with("График, строка 3: это не функция"), "{said}");
    assert!(explain(Lang::En, &refusal).starts_with("Graph, line 3: neither a function"));
}
