//! The text of the note: the editor, the formatting bar, its tables and pictures.

use super::*;

impl App {
    pub(super) fn text(&self) -> String {
        // the editor ends every text with a line break of its own
        let mut text = self.editor.text();
        if text.ends_with('\n') {
            text.pop();
        }
        text
    }

    /// Whether the formatting bar is there: for Markdown typed here.
    pub(super) fn tools_on(&self) -> bool {
        self.format == Format::Markdown && self.file.is_none()
    }

    /// The text as the formatting bar sees it, and the selection in its bytes.
    pub(super) fn marked(&self) -> (String, usize, usize) {
        let (mut text, mut starts) = (String::new(), Vec::new());
        // the lines joined by \n whatever their endings, so that a position is the same in the text and the editor
        for (i, line) in self.editor.lines().enumerate() {
            if i > 0 {
                text.push('\n');
            }
            starts.push(text.len());
            text.push_str(&line.text);
        }
        let at = |p: text_editor::Position| {
            let first = starts.get(p.line).copied().unwrap_or(text.len());
            let last = starts.get(p.line + 1).map_or(text.len(), |next| next - 1);
            let mut pos = (first + p.column).min(last);
            while !text.is_char_boundary(pos) {
                pos -= 1;
            }
            pos
        };
        let cursor = self.editor.cursor();
        let (a, b) = (at(cursor.position), cursor.selection.map_or_else(|| at(cursor.position), at));
        (text, a.min(b), a.max(b))
    }

    /// Puts what a button did into the editor the way typing does, so that it is undone at once and the editor keeps
    /// its place; then selects what it selected.
    pub(super) fn apply_edit(&mut self, old: &str, edit: marks::Edit) -> Task<Message> {
        let changed = self.edit_text(old, edit);
        Task::batch([changed, iced::widget::operation::focus(EDITOR)])
    }

    /// [`Self::apply_edit`] without taking the keys to the editor: for what is done on the sheet.
    pub(super) fn edit_text(&mut self, old: &str, edit: marks::Edit) -> Task<Message> {
        fn position(text: &str, pos: usize) -> text_editor::Position {
            let before = &text[..pos];
            let line = before.matches('\n').count();
            let column = before.rfind('\n').map_or(pos, |i| pos - i - 1);
            text_editor::Position { line, column }
        }
        fn cursor(text: &str, start: usize, end: usize) -> text_editor::Cursor {
            text_editor::Cursor { position: position(text, end), selection: (start != end).then(|| position(text, start)) }
        }
        let changed = edit.text != old;
        if changed {
            let moment = self.moment();
            self.history.apart(moment);
            let (a, b) = (old.as_bytes(), edit.text.as_bytes());
            let most = a.len().min(b.len());
            let mut p = 0;
            while p < most && a[p] == b[p] {
                p += 1;
            }
            while !old.is_char_boundary(p) || !edit.text.is_char_boundary(p) {
                p -= 1;
            }
            let mut q = 0;
            while q < most - p && a[a.len() - 1 - q] == b[b.len() - 1 - q] {
                q += 1;
            }
            while !old.is_char_boundary(a.len() - q) || !edit.text.is_char_boundary(b.len() - q) {
                q -= 1;
            }
            let put = &edit.text[p..b.len() - q];
            self.place(cursor(old, p, a.len() - q));
            if put.is_empty() {
                self.editor.perform(text_editor::Action::Edit(text_editor::Edit::Delete));
            } else {
                self.editor.perform(text_editor::Action::Edit(text_editor::Edit::Paste(Arc::new(put.to_owned()))));
            }
        }
        self.place(cursor(&edit.text, edit.start, edit.end));
        if changed { self.changed() } else { Task::none() }
    }

    /// The frames of the sheet on screen, as far as they can be changed now.
    pub(super) fn refresh_frames(&mut self) {
        let frames = match &self.laid {
            Some(laid)
                if self.part_box().is_none() && !self.sheet.choosing && self.rest.is_none() && self.following.is_none() =>
            {
                laid.frames.iter().filter(|f| f.sheet == self.page).cloned().collect()
            }
            _ => Vec::new(),
        };
        self.sheet.lang = self.lang;
        // a photo or a drawing that is the whole note has no column of text to stand in
        let column = self.laid.as_ref().filter(|_| self.file.is_none()).and_then(|laid| laid.columns.get(self.page).copied());
        self.sheet.set_frames(frames, column);
    }

    /// The text as the editor has it and where its cursor is, if the sheet on screen was laid out from it: what is done
    /// on the sheet goes into it then, and not once somebody has typed meanwhile.
    pub(super) fn text_on_sheet(&self) -> Option<(String, usize)> {
        let laid = self.laid.as_ref()?.text.as_deref()?;
        let (text, start, _) = self.marked();
        // the layout is given the text without the line break the editor may end it with
        (self.file.is_none() && laid == self.text()).then_some((text, start))
    }

    /// A change of the text by what was done on the sheet: `work` gives the new text and where the cursor goes.
    pub(super) fn edit_frame(&mut self, work: impl FnOnce(&str, usize) -> Option<(String, usize)>) -> Task<Message> {
        let on_sheet = self.text_on_sheet();
        let done = on_sheet.as_ref().and_then(|(old, start)| work(old, *start));
        let old = on_sheet.map(|(old, _)| old).unwrap_or_default();
        match done {
            Some((new, at)) if new != old => {
                let mut at = at.min(new.len());
                while !new.is_char_boundary(at) {
                    at -= 1;
                }
                let kept = self.edit_text(&old, marks::Edit { text: new, start: at, end: at });
                // what was done on the sheet is seen on it at once
                Task::batch([kept, self.lay_out_now()])
            }
            _ => {
                self.show_page(self.page); // the frame goes back to where it was
                Task::none()
            }
        }
    }

    /// A frame was given a size or a place: a photo that is the whole note is made larger or smaller, the rest in the text.
    pub(super) fn stretch(&mut self, n: usize, size: frames::Size) -> Task<Message> {
        let Some(f) = self.sheet.frame(n).cloned() else { return Task::none() };
        if f.lines.is_none() {
            // the whole note: there is no text to say it in
            let Some(file) = &mut self.file else { return Task::none() };
            file.place = size.place.or(file.place);
            if size.width != f.width {
                self.opened.grow(size.width / f.width);
            }
            return self.lay_out_now();
        }
        self.edit_frame(|text, at| frames::stretch_text(text, &f, &size).map(|t| (t, at)))
    }

    /// A double click or Enter on a frame: a picture and a table in their dialogs, the others chosen in the text.
    pub(super) fn open_frame(&mut self, n: usize) -> Task<Message> {
        let Some(f) = self.sheet.frame(n).cloned() else { return Task::none() };
        let (Some(lines), Some((written, _))) = (f.lines.clone(), self.text_on_sheet()) else { return Task::none() };
        match f.kind {
            vecscribe_layout::ElementKind::Picture
                if figures::picture_line(written.split('\n').nth(lines.start).unwrap_or_default()).is_some() =>
            {
                return self.handle(Message::OpenFigure(lines.start));
            }
            vecscribe_layout::ElementKind::Table => {
                if let Some(n) = tabler::tables_of(&written).iter().position(|t| t.start == lines.start) {
                    return self.handle(Message::OpenTable(Some(n)));
                }
            }
            _ => {}
        }
        let Some(chosen) = frames::select_text(&written, &f) else { return Task::none() };
        self.apply_edit(&written, marks::Edit { text: written.clone(), start: chosen.start, end: chosen.end })
    }

    /// Puts the cursor and the selection: `move_to` of iced keeps an old selection when it is given none.
    pub(super) fn place(&mut self, cursor: text_editor::Cursor) {
        if cursor.selection.is_none() {
            self.editor.perform(text_editor::Action::Move(text_editor::Motion::Left));
        }
        self.editor.move_to(cursor);
    }

    /// A button of the formatting bar: the formula button inside a formula opens or closes the palette.
    pub(super) fn use_tool(&mut self, tool: Tool) -> Task<Message> {
        if !self.tools_on() {
            return Task::none();
        }
        let (text, start, end) = self.marked();
        if tool == Tool::Formula && marks::inside_formula(&text, start).is_some() {
            self.palette = if self.palette.is_some() { None } else { Some(0) };
            return iced::widget::operation::focus(EDITOR);
        }
        if tool == Tool::Formula && self.palette.is_none() {
            self.palette = Some(0);
        }
        let edit = tool.run(&text, start, end);
        self.apply_edit(&text, edit)
    }

    /// Enter goes on in a list, Tab goes to the next place of a formula or moves list items, Alt+1 and Alt+2 make
    /// headings.
    pub(super) fn mark_key(&mut self, key: MarkKey) -> Task<Message> {
        let (text, start, end) = self.marked();
        let edit = match key {
            MarkKey::Enter => (start == end).then(|| marks::continue_list(&text, start)).flatten(),
            MarkKey::Tab(back) => (!back).then(|| marks::next_place(&text, start, end)).flatten().or_else(|| {
                (marks::is_item_line(&text, start) || start != end).then(|| marks::indent_list(&text, start, end, back)).flatten()
            }),
            MarkKey::Heading(n) => {
                Some(marks::toggle_lines(&text, start, end, if n == 1 { marks::Lines::H1 } else { marks::Lines::H2 }))
            }
        };
        match edit {
            Some(edit) => self.apply_edit(&text, edit),
            None if key == MarkKey::Enter => self.handle(Message::Edited(text_editor::Action::Edit(text_editor::Edit::Enter))),
            // Tab has nothing to do in the text: it goes on from there
            None => match key {
                MarkKey::Tab(back) => reach::go(if back { Way::Back } else { Way::On }),
                _ => Task::none(),
            },
        }
    }

    /// A table put where it was (none takes it away) or, new, after the line of the cursor.
    pub(super) fn put_table(&mut self, lines: Option<(usize, usize)>, written: Option<Vec<String>>) -> Task<Message> {
        let (old, start, _) = self.marked();
        let (new, at) = match (lines, written) {
            (Some((a, b)), None) => (figures::remove_lines(&old, a, b), a.saturating_sub(1)),
            (Some((a, b)), Some(written)) => {
                let mut all: Vec<&str> = old.split('\n').collect();
                let (a, b) = (a.min(all.len()), b.min(all.len()));
                all.splice(a..b, written.iter().map(String::as_str));
                (all.join("\n"), a)
            }
            (None, Some(written)) => {
                let new = tabler::put_lines(&old, start, &written);
                let at = put_at(&old, start, &new, &written[0]);
                (new, at)
            }
            (None, None) => return iced::widget::operation::focus(EDITOR),
        };
        let pos = line_offset(&new, at);
        self.apply_edit(&old, marks::Edit { text: new, start: pos, end: pos })
    }

    /// Cells of a spreadsheet pasted into the text: a table of their own.
    pub(super) fn paste_table(&mut self, table: &str) -> Task<Message> {
        let (old, start, end) = self.marked();
        let (before, after) = (&old[..start], &old[end..]);
        let lead = match before {
            "" => "",
            _ if before.ends_with("\n\n") => "",
            _ if before.ends_with('\n') => "\n",
            _ => "\n\n",
        };
        let tail = if after.is_empty() || after.starts_with('\n') { "\n" } else { "\n\n" };
        let put = format!("{lead}{table}{tail}");
        let caret = start + put.len();
        let edit = marks::Edit { text: format!("{before}{put}{after}"), start: caret, end: caret };
        let done = self.apply_edit(&old, edit);
        Task::batch([done, self.tell(self.lang.t("tablePasted"), false)])
    }

    /// The line of a picture put again, or taken away.
    pub(super) fn change_line(&mut self, at: usize, line: Option<&str>) -> Task<Message> {
        let (old, _, _) = self.marked();
        let new = figures::changed_line(&old, at, line);
        let pos = line_offset(&new, at);
        self.apply_edit(&old, marks::Edit { text: new, start: pos, end: pos })
    }

    /// A kept picture put after the line of the cursor, and its settings opened.
    pub(super) fn put_picture(&mut self, name: &str) -> Task<Message> {
        let (old, start, _) = self.marked();
        let mut figure = figures::Figure::new(name);
        if !figure.is_drawing() {
            figure.set("detail", "finest"); // a photo begins as clear as it gets; without the word it is drawn as before
        }
        let line = figure.write();
        let new = tabler::put_lines(&old, start, std::slice::from_ref(&line));
        let at = put_at(&old, start, &new, &line);
        let pos = line_offset(&new, at);
        let done = self.apply_edit(&old, marks::Edit { text: new, start: pos, end: pos });
        if let Some(figure) = figures::picture_line(&line) {
            self.figure = Some(figures::Dialog::new(at, figure, None));
        }
        done
    }

    pub(super) fn moment(&self) -> Moment<text_editor::Cursor> {
        Moment { text: self.text(), cursor: self.editor.cursor() }
    }

    pub(super) fn take_back(&mut self, moment: Moment<text_editor::Cursor>) -> Task<Message> {
        self.editor = text_editor::Content::with_text(&moment.text);
        self.editor.move_to(moment.cursor);
        self.changed()
    }

    /// A text of a file in place of the one in the editor: the one there is kept among the notes first.
    pub(super) fn put_text(&mut self, read: (String, Format)) -> Task<Message> {
        match self.notebook.keep_text(self.lang, &self.text(), self.format, true) {
            Ok(said) => self.effects.extend(said),
            Err(why) => return self.tell(self.lang.tf("noteFailed", &[("reason", why)]), true),
        }
        self.replace_text(read)
    }

    /// A text in place of the one in the editor, which can be taken back.
    pub(super) fn replace_text(&mut self, (text, format): (String, Format)) -> Task<Message> {
        let moment = self.moment();
        self.history.changes(Instant::now(), || moment);
        self.editor = text_editor::Content::with_text(&text);
        self.format = format;
        self.keep_draft();
        self.changed()
    }

    /// What the editor colours: what is looked for.
    pub(super) fn coloured(&self) -> seek::Colours {
        self.seek.as_ref().filter(|s| !s.what.is_empty()).map(|s| s.colours(&self.marked().0)).unwrap_or_default()
    }

    /// The bar for finding and replacing words in the text.
    pub(super) fn sought(&mut self, message: seek::Msg) -> Task<Message> {
        use iced::widget::operation::{focus, select_all};
        if self.file.is_some() {
            return Task::none(); // there is no text to look through
        }
        let (text, start, end) = self.marked();
        let closed = self.seek.is_none();
        let mut seek = self.seek.take().unwrap_or_else(|| self.sought_last.clone());
        let mut done = Task::none();
        match message {
            seek::Msg::Close => {
                self.sought_last = seek;
                return if closed { Task::none() } else { focus(EDITOR) };
            }
            seek::Msg::Open => {
                // the words that are chosen are those to look for
                if start != end && !text[start..end].contains('\n') {
                    text[start..end].clone_into(&mut seek.what);
                }
                done = Task::batch([focus(seek::WHAT), select_all(seek::WHAT)]);
                seek.look(&text, start);
            }
            seek::Msg::What(what) => {
                // a longer word is looked for from the place that is shown
                let from = seek.place().map_or(start, |p| p.start);
                seek.what = what;
                seek.look(&text, from);
            }
            seek::Msg::With(with) => seek.with = with,
            seek::Msg::Next | seek::Msg::Back => {
                let back = matches!(message, seek::Msg::Back);
                // the cursor may have been put elsewhere meanwhile: it goes on from there
                let away = closed || seek.place() != Some(start..end);
                if away {
                    seek.look(&text, if back { start } else { end });
                }
                if back || !away {
                    seek.step(back);
                }
            }
            seek::Msg::Replace => match seek.replaced(&text) {
                Ok(None) => {}
                Ok(Some(edit)) => {
                    let after = edit.end;
                    done = self.edit_text(&text, edit);
                    seek.look(&self.marked().0, after);
                }
                Err(seek::TooLong) => done = self.too_long(),
            },
            seek::Msg::ReplaceAll => match seek.all_replaced(&text) {
                Ok(None) => {}
                Ok(Some((edit, n))) => {
                    let after = edit.end;
                    let edited = self.edit_text(&text, edit);
                    seek.look(&self.marked().0, after);
                    let said = i18n::fill(self.lang.own("Заменено: {n}", "Replaced: {n}").to_owned(), &[("n", n.to_string())]);
                    done = Task::batch([edited, self.tell(said, false)]);
                }
                Err(seek::TooLong) => done = self.too_long(),
            },
        }
        if let Some(place) = seek.place() {
            let now = self.marked().0;
            let shown = marks::Edit { text: now.clone(), start: place.start, end: place.end };
            done = Task::batch([done, self.edit_text(&now, shown)]);
        }
        self.seek = Some(seek);
        done
    }

    fn too_long(&mut self) -> Task<Message> {
        let words = self.lang.own(
            "Текст стал бы слишком длинным, поэтому ничего не заменено.",
            "The text would become too long, so nothing was replaced.",
        );
        self.tell(words.to_owned(), true)
    }

    /// The text has changed: it is laid out and kept once the hand rests.
    pub(super) fn changed(&mut self) -> Task<Message> {
        if let Some(mut seek) = self.seek.take() {
            seek.look(&self.marked().0, seek.place().map_or(0, |p| p.start));
            self.seek = Some(seek);
        }
        self.file = None;
        self.run += 1;
        self.edits += 1;
        let (run, edits) = (self.run, self.edits);
        Task::batch([
            Task::perform(smol::Timer::after(LAYOUT_AFTER), move |_| Message::LayoutDue(run)),
            Task::perform(smol::Timer::after(KEEP_AFTER), move |_| Message::KeepDraft(edits)),
        ])
    }

    pub(super) fn keep_draft(&mut self) {
        if self.backup.as_ref().is_some_and(backup::Dialog::busy) {
            return; // kept before that began
        }
        let draft = Draft { text: self.text(), format: self.format, note: Value::from(self.notebook.open_id()) };
        if let Err(why) = kept::keep_draft(&self.home, &draft) {
            self.told = Some(self.lang.tf("draftFailed", &[("reason", why)]));
        }
        let said = self.notebook.keep(self.lang, &draft.text, draft.format);
        self.effects.extend(said);
    }

    /// The editor is typed in; a pasted table becomes a table of the text.
    pub(super) fn edited(&mut self, action: text_editor::Action) -> Task<Message> {
        if let text_editor::Action::Edit(text_editor::Edit::Paste(pasted)) = &action
            && let Some((table, _)) = self.tools_on().then(|| tabler::pasted_text(pasted)).flatten()
        {
            return self.paste_table(&table);
        }
        let edits = action.is_edit();
        if edits {
            let moment = self.moment();
            self.history.changes(Instant::now(), || moment);
        }
        self.editor.perform(action);
        if edits {
            return self.changed();
        }
        Task::none()
    }

    /// A formula of the palette goes into the text.
    pub(super) fn put_template(&mut self, group: usize, at: usize) -> Task<Message> {
        let groups = marks::formula_groups();
        let Some(t) = groups.get(group).and_then(|g| g.1.get(at)) else { return Task::none() };
        let (text, start, end) = self.marked();
        let edit = marks::insert_template(&text, start, end, &t.tex, t.display);
        self.apply_edit(&text, edit)
    }

    /// The editor of a table: a new one, or the n-th of the text.
    pub(super) fn open_table(&mut self, which: Option<usize>) -> Task<Message> {
        let (written, _, _) = self.marked();
        let dialog = match which {
            None => tabler::Dialog::new(tabler::Model::new(3, 3), None),
            Some(n) => {
                let Some(found) = tabler::tables_of(&written).into_iter().nth(n) else { return Task::none() };
                tabler::Dialog::new(found.model, Some((found.start, found.end)))
            }
        };
        let start = dialog.start().map(Message::Table);
        self.table = Some(dialog);
        start
    }

    /// What the editor of a table asks for.
    pub(super) fn table_said(&mut self, msg: tabler::Msg) -> Task<Message> {
        let Some(dialog) = self.table.as_mut() else { return Task::none() };
        let lines = dialog.lines;
        match dialog.update(msg, self.shift) {
            tabler::Outcome::Stay(task) => task.map(Message::Table),
            tabler::Outcome::Refused(key) => self.tell(self.lang.t(key), true),
            tabler::Outcome::Save(written) => {
                self.table = None;
                self.put_table(lines, Some(written))
            }
            tabler::Outcome::Remove if lines.is_some() => {
                self.table = None;
                self.put_table(lines, None)
            }
            tabler::Outcome::Remove | tabler::Outcome::Cancel => {
                self.table = None;
                iced::widget::operation::focus(EDITOR)
            }
        }
    }

    /// The settings of the picture on this line of the text.
    pub(super) fn open_figure(&mut self, at: usize) -> Task<Message> {
        let (written, _, _) = self.marked();
        if let Some(figure) = written.split('\n').nth(at).and_then(figures::picture_line) {
            let stands = |f: &&frames::Frame| f.lines.as_ref().is_some_and(|lines| lines.start == at);
            let frame = self.text_on_sheet().and(self.laid.as_ref()).and_then(|laid| laid.frames.iter().find(stands));
            let spot = frame.map(|f| figures::Spot { sheet: f.sheet + 1, x: f.x, y: f.y });
            self.figure = Some(figures::Dialog::new(at, figure, spot));
        }
        Task::none()
    }

    /// What the settings of a picture ask for.
    pub(super) fn figure_said(&mut self, msg: figures::Msg) -> Task<Message> {
        let Some(dialog) = self.figure.as_mut() else { return Task::none() };
        let at = dialog.at;
        match dialog.update(msg) {
            figures::Outcome::Stay => {}
            figures::Outcome::Save(line) => {
                self.figure = None;
                return self.change_line(at, Some(&line));
            }
            figures::Outcome::Remove => {
                self.figure = None;
                return self.change_line(at, None);
            }
            figures::Outcome::Read(name, rotate) => {
                let home = self.home.clone();
                let read = smol::unblock(move || work::picture_text(&home, &name, rotate));
                return Task::perform(read, move |read| Message::PictureRead(at, read));
            }
            figures::Outcome::Alone(name) => {
                self.figure = None;
                let Some(data) = work::picture(&self.home, &name) else {
                    return self.tell(format!("{name}: {}", self.lang.own("нет файла", "no such file")), true);
                };
                let gone = self.change_line(at, None);
                self.file = Some(OpenFile::new(name, Arc::new(data)));
                self.page = 0;
                return Task::batch([gone, self.lay_out_now()]);
            }
            figures::Outcome::Cancel => self.figure = None,
        }
        Task::none()
    }

    /// The system's dialog for choosing files, one at a time.
    pub(super) fn choose(&mut self, wanted: Wanted) -> Task<Message> {
        if std::mem::replace(&mut self.choosing, true) {
            return Task::none();
        }
        let title = match wanted {
            Wanted::File => self.lang.t("openFile"),
            Wanted::Pictures => self.lang.t("pictureAdd"),
            Wanted::Font => self.lang.t("chooseTtf"),
            Wanted::Photos => self.lang.own("Фото заполненных листов", "Photos of the filled sheets").to_owned(),
            Wanted::Backup => self.lang.own("Выберите резервную копию", "Choose a backup").to_owned(),
        };
        Task::perform(smol::unblock(move || chooser::choose(wanted, &title)), move |chosen| Message::Chosen(wanted, chosen))
    }

    /// What was chosen in it is opened; pictures are kept for the text.
    pub(super) fn files_chosen(&mut self, wanted: Wanted, chosen: Result<Vec<PathBuf>, String>) -> Task<Message> {
        self.choosing = false;
        let paths = match chosen {
            Ok(paths) => paths,
            Err(why) => return self.tell(why, true),
        };
        if wanted == Wanted::Photos {
            return self.hand_said(own_hand::Msg::Photos(paths));
        }
        if wanted != Wanted::Pictures {
            // as the page's input: what is chosen to open is opened, even a picture beside a text
            return paths.into_iter().next().map_or_else(Task::none, |path| self.open(path, false));
        }
        if paths.is_empty() {
            return Task::none();
        }
        let home = self.home.clone();
        let kept = move || {
            let store = PictureStore::new(&home);
            let keep = |path: PathBuf| {
                let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
                let data = std::fs::read(&path).map_err(|e| format!("{name}: {e}"))?;
                store.add(&name, &data).map_err(|e| format!("{name}: {e}"))
            };
            paths.into_iter().map(keep).collect()
        };
        Task::perform(smol::unblock(kept), Message::PicturesKept)
    }

    /// Pictures chosen for the text go into it.
    pub(super) fn pictures_kept(&mut self, kept: Vec<Result<String, String>>) -> Task<Message> {
        let (names, failed): (Vec<_>, Vec<_>) = kept.into_iter().partition(Result::is_ok);
        let names: Vec<String> = names.into_iter().flatten().collect();
        let mut done = Vec::new();
        // each goes in after the line of the cursor, which is then on it: the next one follows it
        for name in &names {
            done.push(self.put_picture(name));
        }
        if names.len() > 1 {
            // one picture opens its settings, as the page does; several are only told
            self.figure = None;
            done.push(self.tell(self.lang.t("pictureAdded"), false));
        }
        if let Some(Err(why)) = failed.into_iter().next() {
            done.push(self.tell(why, true));
        }
        Task::batch(done)
    }

    /// What was read on a picture takes its place in the text.
    pub(super) fn picture_read(&mut self, at: usize, read: Result<String, Refusal>) -> Task<Message> {
        let Some(dialog) = self.figure.as_mut().filter(|d| d.at == at) else { return Task::none() };
        dialog.reading = false;
        match read {
            Ok(text) => {
                // the text stands apart from its neighbours as the picture did
                let (written, _, _) = self.marked();
                let lines: Vec<&str> = written.split('\n').collect();
                let filled = |line: Option<&&str>| line.is_some_and(|l| !l.trim().is_empty());
                let mut put = Vec::new();
                if at > 0 && filled(lines.get(at - 1)) {
                    put.push("");
                }
                put.push(text.trim());
                if filled(lines.get(at + 1)) {
                    put.push("");
                }
                let joined = put.join("\n");
                self.figure = None;
                let changed = self.change_line(at, Some(&joined));
                Task::batch([changed, self.tell(self.lang.t("readTextDone"), false)])
            }
            Err(why) => self.tell(explain(self.lang, &why), true),
        }
    }
}
