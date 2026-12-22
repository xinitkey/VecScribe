//! From the text to the sheets: layouts, what is shown of them, opened files and fonts.

use super::*;

impl App {
    /// A setting has changed: laid out at once, and remembered.
    pub(super) fn chosen(&mut self) -> Task<Message> {
        if let Err(why) = kept::keep_choices(&self.home, &self.choices) {
            self.told = Some(why);
        }
        self.lay_out_now()
    }

    /// A field of the sheet or of the hand has changed: kept now, laid out once the hand rests.
    pub(super) fn tuned(&mut self) -> Task<Message> {
        if let Err(why) = kept::keep_choices(&self.home, &self.choices) {
            self.told = Some(why);
        }
        self.lay_out_soon()
    }

    /// The samples of every font, written away from the window.
    pub(super) fn write_samples(&self) -> Task<Message> {
        let Some(dialog) = &self.samples else { return Task::none() };
        let (home, asked) = (self.home.clone(), dialog.asked);
        let ids: Vec<String> = self.fonts.iter().map(|f| f.id.clone()).collect();
        let text = if dialog.text.trim().is_empty() { self.lang.t("fontSample") } else { dialog.text.clone() };
        Task::perform(smol::unblock(move || work::font_samples(&home, &ids, &text)), move |written| {
            Message::SamplesDrawn(asked, written)
        })
    }

    /// Laid out once nothing has changed for a while.
    pub(super) fn lay_out_soon(&mut self) -> Task<Message> {
        self.run += 1;
        let run = self.run;
        Task::perform(smol::Timer::after(LAYOUT_AFTER), move |_| Message::LayoutDue(run))
    }

    pub(super) fn lay_out_now(&mut self) -> Task<Message> {
        self.run += 1;
        let run = self.run;
        let source = match &self.file {
            Some(f) => {
                let (name, data, pages) = (f.name.clone(), Arc::clone(&f.data), f.pages.clone());
                let (photo, drawing) = (self.opened.photo(), self.opened.drawing());
                Source::File { name, data, pages, pictures: f.pictures, mode: f.mode, photo, drawing, place: f.place }
            }
            None => Source::Text { text: self.text(), format: self.format },
        };
        let c = &self.choices;
        let asked = Asked {
            home: self.home.clone(),
            source,
            sheet: c.sheet.clone(),
            overrides: self.tuning.overrides(&c.overrides),
            style: c.style.clone(),
            font: c.font.clone(),
            from_zero: c.from_zero,
        };
        Task::perform(smol::unblock(move || work::lay(&asked)), move |laid| Message::Laid(run, Box::new(laid)))
    }

    /// Reach, speeds and pen are part of every program.
    pub(super) fn lay_out_for_settings(&mut self) -> Task<Message> {
        let task = self.lay_out_now();
        self.settings_run = Some(self.run);
        task
    }

    /// Asks for the facts of the sheet on screen when it is another one than they are of.
    pub(super) fn facts_due(&mut self) -> Task<Message> {
        let (Some(laid), None) = (&self.laid, &self.rest) else { return Task::none() };
        let key = (self.shown_run, self.page, self.part_box());
        if self.facts_key == Some(key) {
            return Task::none();
        }
        self.facts_key = Some(key);
        self.facts = None;
        let (w, h) = (f64::from(laid.width), f64::from(laid.height));
        let mut tasks = Vec::new();
        if let Some(job) = self.writing() {
            let home = self.home.clone();
            tasks.push(Task::perform(smol::unblock(move || work::facts(&home, &job.strokes(), &job.pens(), (w, h))), move |f| {
                Message::Facts(key, f)
            }));
        }
        let run = self.shown_run;
        self.timed_run.store(run, Ordering::Relaxed);
        let sheets = laid.sheets.len();
        if !(2..=MOST_SHEETS_TIMED).contains(&sheets) {
            self.timed = None;
            self.totals = None;
        } else if self.totals.is_none_or(|(of, _)| of != run) {
            self.totals = Some((run, None));
            let (home, exact, latest) = (self.home.clone(), Arc::clone(&laid.sheets), Arc::clone(&self.timed_run));
            let before = self.timed.clone();
            let (parts, pens) = (Arc::clone(&laid.parts), self.choices.pens.clone());
            let wanted = move || latest.load(Ordering::Relaxed) == run;
            let time = move || work::total(&home, (&exact, &parts), &pens, (w, h), before.as_deref(), wanted).map(Arc::new);
            tasks.push(Task::perform(smol::unblock(time), move |t| Message::Totals(run, t)));
        }
        Task::batch(tasks)
    }

    pub(super) fn show_page(&mut self, page: usize) {
        let Some(laid) = &self.laid else { return };
        self.page = page.min(laid.sheets.len().saturating_sub(1));
        if self.rest.is_some() {
            return; // the sheet that was left stays in view until it is closed
        }
        self.following = self.follows();
        let inks = pens::inks(&self.choices.pens);
        if let (Some(drawn), Some((_, ink, pens))) = (self.following, &self.ink) {
            // while writing: the plan in pencil, what is already on paper in ink
            self.sheet.show((laid.width, laid.height), laid.reach, laid.grid, ink.clone());
            self.sheet.set_inks(pens.list().to_vec(), inks);
            self.sheet.pencil_from(Some(drawn), false);
            return;
        }
        let strokes = laid.sheets.get(self.page).map(|sheet| sheet.iter().map(work::to_mm).collect()).unwrap_or_default();
        self.sheet.show((laid.width, laid.height), laid.reach, laid.grid, strokes);
        let parts = laid.parts.get(self.page).map_or(&[][..], Vec::as_slice);
        self.sheet.set_inks(vecscribe_notes::pens_of(parts, &self.choices.pens).list().to_vec(), inks);
        let part = self.part_box();
        self.sheet.set_part(part);
        self.refresh_frames();
    }

    /// While a sheet is written the text may already be another: which of them the sheet view shows.
    /// That a part of the sheet is grey because the plotter does not get there, as the page says it.
    pub(super) fn beyond(&self, laid: &Laid) -> Option<String> {
        let [left, top, right, bottom] = laid.reach;
        let (w, h) = (right - left, bottom - top);
        (self.profile.axes.calibrated && (laid.width - w > 5.0 || laid.height - h > 5.0)).then(|| {
            let mm = |v: f32| v.round().to_string();
            self.lang.tf("beyond", &[("w", mm(w)), ("h", mm(h)), ("sw", mm(laid.width)), ("sh", mm(laid.height))])
        })
    }

    pub(super) fn look_note(&self) -> Option<(String, String)> {
        let job = &self.plotter_status.job;
        let (note, _) = self.job_note.as_ref()?;
        let changed = job.running() && *note != self.shown_run && job.label == self.sheet_label();
        let lang = self.lang;
        changed.then(|| {
            if self.look_job {
                (lang.t("lookJob"), lang.t("lookJobButton"))
            } else {
                (lang.t("lookNew"), lang.t("lookNewButton"))
            }
        })
    }

    /// As the page names the job: "sheet 3", or "sheet 3 part".
    pub(super) fn sheet_label(&self) -> String {
        let part = if self.part_box().is_some() { " part" } else { "" };
        format!("sheet {}{part}", self.page + 1)
    }

    /// The box of a part, if one was chosen on the sheet on screen.
    pub(super) fn part_box(&self) -> Option<[f32; 4]> {
        self.part.filter(|(page, _)| *page == self.page).map(|(_, b)| b)
    }

    pub(super) fn drop_part(&mut self) {
        self.part = None;
        self.sheet.choosing = false;
    }

    /// Another pen for something, or another ink: the sheet stays as it is, but for its colours and its program.
    pub(super) fn pens_said(&mut self, msg: pens::Msg) {
        pens::update(&mut self.choices.pens, msg);
        self.keep_settings();
        self.show_page(self.page);
        self.facts_key = None;
        self.totals = None;
    }

    /// What «Написать» writes: the sheet on screen, or the part of it chosen.
    pub(super) fn writing(&self) -> Option<Writing> {
        let laid = self.laid.as_ref()?;
        laid.sheets.get(self.page)?;
        Some(Writing {
            sheets: Arc::clone(&laid.sheets),
            parts: Arc::clone(&laid.parts),
            pens: self.choices.pens.clone(),
            page: self.page,
            part: self.part_box(),
            width: f64::from(laid.width),
            height: f64::from(laid.height),
            label: self.sheet_label(),
        })
    }

    /// A file dropped on the window: a photo or a drawing is shown, a text is put in the editor.
    /// A file dropped on the window or chosen; a picture dropped beside a text goes `into_text`.
    pub(super) fn open(&mut self, path: PathBuf, into_text: bool) -> Task<Message> {
        let name = path.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
        self.told = None;
        let data = match std::fs::read(&path) {
            Ok(data) => data,
            Err(e) => {
                self.told = Some(format!("{name}: {e}"));
                return Task::none();
            }
        };
        match work::kind_of(&name) {
            Dropped::Backup => self.backup_said(backup::Msg::Look(path)),
            // into the text it is writing: a picture of it
            Dropped::Drawn
                if into_text && self.tools_on() && figures::is_picture_file(&name) && !self.text().trim().is_empty() =>
            {
                let home = self.home.clone();
                Task::perform(
                    smol::unblock(move || PictureStore::new(&home).add(&name, &data).map_err(|e| format!("{name}: {e}"))),
                    Message::PictureKept,
                )
            }
            Dropped::Drawn => {
                let data = Arc::new(data);
                self.file = Some(OpenFile::new(name, data));
                self.page = 0;
                self.lay_out_now()
            }
            // decoded as Python decodes it: UTF-8, UTF-16 with its mark, else Windows-1251
            Dropped::Font => {
                let folder = self.home.join("fonts");
                self.adding_font = true;
                let traced = Task::perform(
                    smol::unblock(move || {
                        FontLibrary::new(folder).add_ttf(&data, &name, "", "").map_err(|e| format!("{name}: {e}"))
                    }),
                    Message::FontAdded,
                );
                Task::batch([self.tell(self.lang.t("converting"), false), traced])
            }
            Dropped::Text(_) => match work::file_text(&self.home, &name, &data, "", false) {
                Ok(read) => self.put_text(read),
                Err(why) => {
                    self.told = Some(format!("{name}: {}", explain(self.lang, &why)));
                    Task::none()
                }
            },
        }
    }

    /// The sheet of the note, mm.
    pub(super) fn sheet_size(&self) -> (f64, f64) {
        if let Some(laid) = &self.laid {
            return (f64::from(laid.width), f64::from(laid.height));
        }
        SheetSpec::named(&self.choices.sheet, &self.choices.overrides).map_or((165.0, 205.0), |s| (s.width, s.height))
    }

    /// A font of the person was traced, or why not.
    pub(super) fn font_added(&mut self, added: Result<FontInfo, String>) -> Task<Message> {
        self.adding_font = false;
        self.fonts = FontLibrary::new(self.home.join("fonts")).list();
        match added {
            Ok(info) => {
                let said = self.lang.tf("fontReady", &[("name", info.name.clone()), ("n", info.glyphs.to_string())]);
                self.choices.font = Some(info.id);
                Task::batch([self.tell(said, false), self.chosen()])
            }
            Err(why) => self.tell(why, true),
        }
    }

    /// The person's chosen font goes.
    pub(super) fn remove_font(&mut self) -> Task<Message> {
        let Some(id) = self.choices.font.clone() else { return Task::none() };
        if let Err(e) = FontLibrary::new(self.home.join("fonts")).remove(&id) {
            return self.tell(e.to_string(), true);
        }
        self.fonts = FontLibrary::new(self.home.join("fonts")).list();
        self.choices.font = None;
        self.chosen()
    }

    /// A layout is done and nothing newer is on its way.
    pub(super) fn laid(&mut self, run: u64, laid: Result<Laid, Refusal>) -> Task<Message> {
        match laid {
            Ok(laid) => {
                self.shown_run = run;
                if self.plotter_status.job.running()
                    && let Some((note, sheets)) = &mut self.job_note
                {
                    if self.settings_run != Some(run) {
                        self.look_job = false; // who changes the text wants to see it
                    } else if work::look_alike(sheets, &laid.sheets) {
                        *note = run; // the same strokes with another pen or speed: no other version
                    }
                }
                self.laid = Some(laid);
                self.refused = None;
                self.drop_part();
                self.show_page(self.page);
                if let (Some(port), Some(laid)) = (self.auto_plot.take(), &self.laid) {
                    let strokes = laid.sheets.first().cloned().unwrap_or_default();
                    let (w, h) = (f64::from(laid.width), f64::from(laid.height));
                    return self.act(move |p| {
                        p.connect(&port, 115_200, true)?;
                        p.command(Command::Zero)?;
                        p.draw_sheet(&strokes, w, h, "sheet 1")
                    });
                }
            }
            Err(refusal) => {
                // a file that can never be shown is not left open over an empty sheet
                if let Some(f) = self.file.take_if(|_| work::hopeless(&refusal)) {
                    self.told = Some(format!("{}: {}", f.name, explain(self.lang, &refusal)));
                    return self.lay_out_now();
                }
                self.shown_run = run;
                self.refused = Some(refusal);
            }
        }
        Task::none()
    }

    /// The program of the sheet on screen to a file.
    pub(super) fn save_gcode(&mut self) -> Task<Message> {
        let Some(job) = self.writing() else { return Task::none() };
        let home = self.home.clone();
        let size = (job.width, job.height);
        let save = move || work::save_gcode(&home, &work::downloads(), &job.strokes(), &job.pens(), size, job.page);
        Task::perform(smol::unblock(save), |saved| Message::Saved("G-code", saved))
    }

    /// All the sheets go into one PDF among the downloads.
    pub(super) fn save_pdf(&mut self) -> Task<Message> {
        let Some(laid) = self.laid.clone().filter(|_| self.may_save_all()) else { return Task::none() };
        let stem = |f: &OpenFile| Path::new(&f.name).file_stem().map_or_else(String::new, |s| s.to_string_lossy().into_owned());
        let title = self.file.as_ref().map_or_else(|| self.notebook.name(), stem);
        let pens = self.choices.pens.clone();
        let save = move || work::save_pdf(&work::downloads(), &title, &laid, &pens);
        Task::perform(smol::unblock(save), |saved| Message::Saved("PDF", saved))
    }

    /// What the window of the fonts asks for.
    pub(super) fn samples_said(&mut self, msg: samples::Msg) -> Task<Message> {
        match self.samples.as_mut().map(|s| s.update(msg)) {
            Some(samples::Outcome::Changed) => {
                let asked = self.samples.as_ref().map_or(0, |s| s.asked);
                return Task::perform(smol::Timer::after(SAMPLES_AFTER), move |_| Message::SamplesDue(asked));
            }
            Some(samples::Outcome::Take(id)) => {
                self.samples = None;
                self.choices.font = Some(id);
                return self.chosen();
            }
            Some(samples::Outcome::Close) => self.samples = None,
            None => {}
        }
        Task::none()
    }

    /// The text of the opened file is read for the editor.
    pub(super) fn edit_file(&mut self) -> Task<Message> {
        if let Some(f) = &self.file {
            let (home, name, data, pages, pictures) =
                (self.home.clone(), f.name.clone(), Arc::clone(&f.data), f.pages.clone(), f.pictures);
            let read = move || work::file_text(&home, &name, &data, &pages, pictures);
            return Task::perform(smol::unblock(read), |read| Message::FileText(Box::new(read)));
        }
        Task::none()
    }

    /// What is written on the opened photo is read.
    pub(super) fn read_text(&mut self) -> Task<Message> {
        let Some(f) = self.file.as_ref().filter(|f| work::is_photo(&f.name) && !self.reading) else {
            return Task::none();
        };
        self.reading = true;
        let (data, rotate, name) = (Arc::clone(&f.data), self.opened.rotate(), f.name.clone());
        let read = smol::unblock(move || work::photo_text(&data, rotate));
        Task::perform(read, move |read| Message::TextRead(name.clone(), read))
    }

    /// What was read on the photo of this name.
    pub(super) fn text_read(&mut self, name: &str, read: Result<String, Refusal>) -> Task<Message> {
        self.reading = false;
        // another file opened meanwhile is not closed by what was read on this one
        if self.file.as_ref().is_some_and(|f| f.name != name) {
            return Task::none();
        }
        match read {
            Ok(text) => {
                // what was read is not Markdown; the photo is kept among the notes as the text was
                let put = self.put_text((text, Format::Plain));
                let told = self.tell(self.lang.t("readTextDone"), false);
                Task::batch([put, self.lay_out_now(), told, iced::widget::operation::focus(EDITOR)])
            }
            Err(why) => self.tell(explain(self.lang, &why), true),
        }
    }

    /// What is done on the sheet view: a part of the sheet, a frame, a word.
    pub(super) fn chose(&mut self, chose: Chose) -> Task<Message> {
        match chose {
            Chose::Zoomed => {}
            Chose::Moved(b) => {
                self.part = Some((self.page, b));
                self.sheet.set_part(Some(b));
            }
            Chose::Stretched(n, size) => return self.stretch(n, size),
            Chose::Keyed(n, size) => {
                self.keyed = (self.keyed.0 + 1, Some((n, size)));
                let due = self.keyed.0;
                return Task::perform(smol::Timer::after(KEYS_AFTER), move |_| Message::KeyedDue(due));
            }
            Chose::Sided(n, side) => {
                let Some(f) = self.sheet.frame(n).cloned() else { return Task::none() };
                return self.edit_frame(|text, at| frames::align_text(text, &f, side).map(|t| (t, at)));
            }
            Chose::Remove(n) => {
                let Some(f) = self.sheet.frame(n).cloned() else { return Task::none() };
                return self.edit_frame(|text, _| frames::remove_text(text, &f));
            }
            Chose::Open(n) => return self.open_frame(n),
            Chose::Unpicked => self.keyed.1 = None,
            Chose::Word(x, y) => {
                let (Some((written, _)), Some(laid)) = (self.text_on_sheet(), &self.laid) else { return Task::none() };
                let found = frames::word_in_text(&written, &laid.words, &laid.places, self.page, f64::from(x), f64::from(y));
                if let Some(found) = found {
                    return self.apply_edit(&written, marks::Edit { text: written.clone(), start: found.start, end: found.end });
                }
            }
            Chose::Done => {
                let chosen = self.part_box().is_some_and(|b| {
                    self.laid
                        .as_ref()
                        .and_then(|l| l.sheets.get(self.page))
                        .is_some_and(|s| s.iter().any(|s| sheet::selected(s, b)))
                });
                if chosen {
                    self.sheet.choosing = false;
                } else {
                    self.drop_part();
                    self.sheet.set_part(None);
                }
                self.refresh_frames();
            }
        }
        Task::none()
    }
}
