//! What is around the notes: the tour, the statistics, the report of a problem, new versions, settings.

use super::*;

impl App {
    /// What the tour sees of the window.
    pub(super) fn seen(&self) -> tour::Seen {
        let s = &self.plotter_status;
        tour::Seen {
            connected: s.connected,
            ready: s.readiness.map(|(_, ok)| ok),
            running: s.job.running(),
            label: s.job.label.clone(),
            state: s.job.state.to_owned(),
            laid: self.laid.as_ref().is_some_and(|l| l.text.as_deref().is_some_and(|t| !t.trim().is_empty())),
        }
    }

    pub(super) fn end_tour(&mut self) {
        self.tour = None;
        self.welcome = false;
        if let Err(why) = kept::remember_tour(&self.home) {
            self.told = Some(why);
        }
    }

    /// The extra button of a lesson.
    pub(super) fn tour_extra(&mut self, extra: tour::Extra) -> Task<Message> {
        match extra {
            tour::Extra::Demo if self.plotter_status.connected => Task::none(),
            tour::Extra::Demo => {
                self.port = Some("demo".to_owned());
                self.port_chosen = true;
                self.handle(Message::Connect)
            }
            tour::Extra::Wizard(stage) => self.handle(Message::OpenWizard(stage)),
            tour::Extra::WrongWay => self.handle(Message::OpenWizard(Stage::Axes)),
            tour::Extra::Sample => {
                let sample = self.lang.t("tSampleText");
                let put = self.put_text((sample, Format::Markdown));
                Task::batch([put, self.lay_out_now()])
            }
        }
    }

    /// What is on the sheets now, as the statistics name it.
    pub(super) fn made_from(&self) -> stats::From {
        match &self.file {
            None => stats::From::Text,
            Some(f) if work::is_photo(&f.name) => stats::From::Photo,
            Some(f) if work::is_drawn(&f.name, f.mode) => stats::From::Drawing,
            Some(_) => stats::From::Document,
        }
    }

    /// A whole sheet was written on a real plotter: counted for the statistics, if they are allowed.
    pub(super) fn count_sheet(&mut self, label: &str) {
        let whole = label.starts_with("sheet ") && !label.ends_with(" part");
        let counted = self.stats.is_some() && self.stats_allowed == Some(true) && !self.plotter_status.simulated;
        if whole
            && let Some(from) = self.written_from.take()
            && counted
        {
            Usage::new(&self.home).count(from);
        }
    }

    /// Sends the statistics of the days before, if there is where to and the person has allowed them.
    pub(super) fn send_stats(&self) -> Task<Message> {
        let Some(to) = self.stats.filter(|_| self.question.is_none() && self.stats_allowed == Some(true)) else {
            return Task::none();
        };
        let home = self.home.clone();
        let send = move || {
            let allowed = || kept::consent(&home, legal::STATS).1 == Some(true);
            Usage::new(&home).send(to.url, stats::today(), allowed)
        };
        Task::perform(smol::unblock(send), drop).discard()
    }

    /// The terms, the policy and the questions about them.
    pub(super) fn legal(&mut self, msg: legal::Msg) -> Task<Message> {
        match msg {
            legal::Msg::SetLang(lang) => return self.handle(Message::SetLang(lang)),
            legal::Msg::Open(paper) => self.paper = Some(paper),
            legal::Msg::Close => self.paper = None,
            legal::Msg::Leave => return iced::exit(),
            legal::Msg::Accept => {
                self.keep_consent(None);
                self.question = legal::next(legal::TERMS, self.stats_allowed, self.stats);
                return self.send_stats();
            }
            legal::Msg::Stats(allowed) => {
                self.keep_consent(Some((allowed, legal::STATS)));
                self.stats_allowed = Some(allowed);
                if !allowed {
                    Usage::new(&self.home).forget();
                }
                if self.question.take().is_some() {
                    return self.send_stats();
                }
            }
        }
        Task::none()
    }

    pub(super) fn keep_consent(&mut self, stats: Option<(bool, u64)>) {
        if let Err(why) = kept::keep_consent(&self.home, legal::TERMS, stats) {
            self.told = Some(why);
        }
    }

    /// The report of a problem: the person takes it where they like.
    pub(super) fn report(&mut self, msg: report::Msg) -> Task<Message> {
        let Some(dialog) = &mut self.report else { return Task::none() };
        match dialog.update(msg) {
            report::Step::Nothing => Task::none(),
            report::Step::Close => {
                self.report = None;
                Task::none()
            }
            report::Step::Copy(words) => {
                self.forget_crash();
                let said = self.tell(self.lang.own("Отчёт скопирован", "The report is copied").to_owned(), false);
                Task::batch([iced::clipboard::write(words), said])
            }
            // the dialog stays: the report is not lost when nothing opens
            report::Step::Open(words, way) => {
                self.forget_crash();
                let copied = self.lang.own("Отчёт скопирован: вставьте его", "The report is copied: paste it there");
                let said = self.tell_for(copied.to_owned(), false, UNDO_FOR);
                let opened = Task::perform(smol::unblock(move || update::open_way(way)), Message::PageOpened);
                Task::batch([iced::clipboard::write(words).chain(opened), said])
            }
        }
    }

    pub(super) fn forget_crash(&mut self) {
        if self.crash.take().is_some() {
            crash::forget(&self.home);
        }
    }

    /// Whether GitHub is asked by itself: not by a window run without a person, which takes pictures of itself or
    /// plots on its own.
    pub(super) fn checks_updates(&self) -> bool {
        self.choices.check_updates && self.picture.is_none() && self.auto_plot.is_none()
    }

    /// GitHub asked for the latest release, away from the window.
    pub(super) fn check_releases(&mut self, asked: bool) -> Task<Message> {
        if !self.updates.begin() {
            return Task::none();
        }
        Task::perform(smol::unblock(update::fetch), move |answer| Message::Checked(answer, asked))
    }

    /// Millimetres or inches.
    pub(super) fn set_units(&mut self, chosen: Units) -> Task<Message> {
        let was = self.choices.units;
        self.choices.units = chosen;
        self.tuning.forget_typed();
        self.step = units::same_step(self.step, was.jog_steps(), chosen.jog_steps());
        if self.calibration.is_some() {
            self.calibration = Some(Calibration::new(&self.profile, chosen));
        }
        self.keep_settings();
        Task::none()
    }

    /// How many times bigger everything in the window is.
    pub fn scale(&self) -> f32 {
        self.scale
    }

    /// The window has another size, told in points that the scale had made bigger.
    pub(super) fn resized(&mut self, size: iced::Size) -> Task<Message> {
        let fitted = self.measured(size, self.scale);
        // the scale may have changed since the size was taken
        if self.choices.scale == 100 { fitted } else { Task::batch([fitted, self.measure()]) }
    }

    pub(super) fn measured(&mut self, size: iced::Size, scale: f32) -> Task<Message> {
        self.window = size * scale;
        self.fit()
    }

    fn measure(&self) -> Task<Message> {
        let scale = self.scale;
        window::latest().and_then(window::size).map(move |size| Message::Measured(size, scale))
    }

    /// Everything as big as was chosen, or as the window has room for.
    pub(super) fn fit(&mut self) -> Task<Message> {
        let scale = desk::fitting(self.choices.scale, self.window);
        let changed = scale != self.scale;
        self.scale = scale;
        self.arrange();
        if changed { self.measure() } else { Task::none() }
    }

    /// Shares the window among the panels, the sheet and the text.
    fn arrange(&mut self) {
        self.layout = desk::Layout::new(self.window * (1.0 / self.scale), &self.choices.panels);
    }

    /// An edge is pulled; none: the thing is as big as usual again.
    pub(super) fn pull(&mut self, edge: Edge, to: Option<f32>) {
        let window = self.window * (1.0 / self.scale);
        self.choices.panels.set(edge, to.map(|to| self.layout.within(edge, to, window)));
        self.arrange();
        // while it is pulled nothing is written
        if to.is_none() {
            self.keep_settings();
        }
    }

    pub(super) fn usual_sizes(&mut self) {
        self.choices.panels = Panels::default();
        self.arrange();
        self.keep_settings();
    }

    pub(super) fn set_scale(&mut self, percent: u32) -> Task<Message> {
        self.choices.scale = percent;
        self.keep_settings();
        self.fit()
    }

    pub(super) fn scale_by(&mut self, turn: Option<Turn>) -> Task<Message> {
        let now = self.choices.scale;
        let next = match turn {
            None => Some(100),
            Some(Turn::Up) => desk::SCALES.into_iter().find(|&n| n > now),
            Some(Turn::Down) => desk::SCALES.into_iter().rev().find(|&n| n < now),
        };
        next.map_or_else(Task::none, |percent| self.set_scale(percent))
    }

    /// Escape closes the dialog on top, unless something typed there would be lost or an answer is needed.
    pub(super) fn leave(&mut self) -> Task<Message> {
        let close = if self.closing.is_some() {
            Message::Stay
        } else if self.paper.is_some() {
            Message::Legal(legal::Msg::Close)
        } else if self.question.is_some() || self.report.is_some() {
            return Task::none();
        } else if self.asking.is_some() {
            Message::Answer(false)
        } else if self.wizard.is_some() || self.calibration.is_some() {
            return Task::none();
        } else if self.notebook.dialog.is_some() {
            Message::Notes(notebook::Msg::Close)
        } else if self.samples.is_some() {
            Message::Samples(samples::Msg::Close)
        } else if self.figure.is_some() || self.table.is_some() {
            return Task::none();
        } else if self.backup.is_some() {
            Message::Backup(backup::Msg::Close)
        } else if self.own_hand.as_ref().is_some_and(|d| d.open) {
            Message::Hand(own_hand::Msg::Close)
        } else if self.keys_dialog.is_some() {
            Message::Keys(keys::Msg::Close)
        } else if !self.settings {
            return Task::none();
        } else {
            Message::CloseSettings
        };
        self.handle(close)
    }

    /// The backup is saved or put back; the first word of it opens its dialog.
    pub(super) fn backup_said(&mut self, msg: backup::Msg) -> Task<Message> {
        let restored = match &msg {
            backup::Msg::Close => {
                if !self.backup.as_ref().is_some_and(backup::Dialog::busy) {
                    self.backup = None;
                }
                return Task::none();
            }
            // what is written now belongs into it, and stays as it is while files are added beside it
            backup::Msg::Save | backup::Msg::Restore => {
                self.keep_draft();
                None
            }
            backup::Msg::Restored(done) => Some(matches!(&**done, Ok(report) if report.draft == vecscribe_backup::Draft::New)),
            _ => None,
        };
        let work = self.backup.get_or_insert_with(backup::Dialog::new).update(msg, self.lang);
        if let Some(work) = work {
            let (home, lang) = (self.home.clone(), self.lang);
            return Task::perform(smol::unblock(move || work.done(&home, &work::downloads(), lang)), Message::Backup);
        }
        restored.map_or_else(Task::none, |draft| self.read_again(draft))
    }

    /// Something was said in the dialog of the person's handwriting; the first word opens it.
    pub(super) fn hand_said(&mut self, msg: own_hand::Msg) -> Task<Message> {
        use own_hand::{Msg, Step};
        let lang = self.lang;
        let dialog = self.own_hand.get_or_insert_with(|| own_hand::Dialog::new(lang, &self.fonts));
        match dialog.update(msg, lang, &self.fonts) {
            Step::Nothing => Task::none(),
            Step::SaveForm(paper, which) => {
                Task::perform(smol::unblock(move || own_hand::save_form(&work::downloads(), paper, which, lang)), |saved| {
                    Message::Hand(Msg::FormSaved(saved))
                })
            }
            Step::OpenForm(path) => {
                Task::perform(smol::unblock(move || update::open_with_system(path.as_os_str())), Message::PageOpened)
            }
            Step::AskToDraw(sheet) => {
                let question = lang.own(
                    "Положите чистый лист А4, верхним левым углом в ноль плоттера, и поставьте ручку. Он напишет бланк: рамки, подписи и квадраты по углам.",
                    "Put a clean A4 sheet with its top left corner at the zero of the plotter, and a pen in it. It writes the form: frames, letters to follow and the corner squares.",
                );
                self.asking = Some(Asking {
                    question: question.to_owned(),
                    yes: lang.own("Лист на месте, писать", "The sheet is there, write").to_owned(),
                    no: lang.own("Отмена", "Cancel").to_owned(),
                    then: Box::new(Message::Hand(Msg::DrawNow(sheet))),
                });
                Task::none()
            }
            Step::Draw(sheet) => {
                let page = vecscribe_handwriting::form_page(sheet, vecscribe_handwriting::Way::Drawn, own_hand::told_in(lang));
                self.act(move |p| p.draw_sheet(&page.pen_strokes(own_hand::PEN), page.width, page.height, own_hand::FORM))
            }
            Step::Choose => self.choose(Wanted::Photos),
            Step::Read(paths, paper) => {
                let read = move || own_hand::read_photos(&paths, paper, lang);
                Task::perform(smol::unblock(read), |read| Message::Hand(Msg::Read(read)))
            }
            Step::Add(font) => {
                let folder = self.home.join("fonts");
                let add = move || FontLibrary::new(folder).add_font(&font, &font.name).map_err(|e| e.to_string());
                Task::perform(smol::unblock(add), Message::HandAdded)
            }
        }
    }

    /// The font of the handwriting is chosen for the note, and its letters are not needed any more.
    pub(super) fn hand_added(&mut self, added: Result<FontInfo, String>) -> Task<Message> {
        match added {
            Ok(info) => {
                self.own_hand = None;
                self.font_added(Ok(info))
            }
            Err(why) => {
                if let Some(dialog) = &mut self.own_hand {
                    dialog.refused(why);
                }
                Task::none()
            }
        }
    }

    /// The files of the program were added to: what the window knows of them is read again, the text too if there was
    /// none and it has come.
    fn read_again(&mut self, draft: bool) -> Task<Message> {
        // refused while a plotter is connected, and then its calibration was not touched either
        if self.plotter.read_profile_again().is_ok() {
            self.profile = self.plotter.profile();
            self.port = self.port.take().or_else(|| Some(self.profile.link.port.clone()).filter(|p| !p.is_empty()));
        }
        self.fonts = FontLibrary::new(self.home.join("fonts")).list();
        let was = std::mem::replace(&mut self.choices, kept::choices(&self.home));
        if !kept::has_lang(&self.home) {
            self.choices.lang = was.lang;
        }
        self.lang = self.choices.lang;
        self.sheet.lang = self.lang;
        self.put_on(self.choices.look.unwrap_or(self.system_look));
        self.step = units::same_step(self.step, was.units.jog_steps(), self.choices.units.jog_steps());
        self.tuning.forget_typed();
        self.plotter.sleep_after(Duration::from_secs(u64::from(self.choices.sleep_minutes) * 60));
        let fitted = self.fit();
        if !draft {
            return Task::batch([fitted, self.lay_out_now()]);
        }
        let Draft { text, format, note } = kept::draft(&self.home);
        self.notebook = Notebook::new(&self.home, &note);
        Task::batch([fitted, self.replace_text((text, format))])
    }

    /// Something was said in the dialog of the hot keys.
    pub(super) fn keys_said(&mut self, msg: keys::Msg) {
        let Some(dialog) = &mut self.keys_dialog else { return };
        match dialog.update(msg, &mut self.choices.keys, self.lang) {
            keys::Step::Nothing => {}
            keys::Step::Keep => self.keep_settings(),
            keys::Step::Close => self.keys_dialog = None,
        }
    }

    /// A hot key was pressed: it does what its button does, and nothing when there is no such button now.
    pub(super) fn by_key(&mut self, deed: Deed) -> Task<Message> {
        if self.asks() && !deed.anywhere() {
            return Task::none();
        }
        let job = self.plotter_status.job.state;
        let text = self.file.is_none();
        let message = match deed {
            Deed::Write if self.may_write() => Message::WriteSheet,
            Deed::Pause if job == "running" => Message::Pause,
            // the pen goes on only when the whole window is seen
            Deed::Pause if matches!(job, "paused" | "held") && !self.asks() => Message::Resume,
            Deed::Stop if self.plotter_status.connected => Message::Stop,
            Deed::NewNote => Message::Notes(notebook::Msg::New),
            Deed::Notes => Message::Notes(notebook::Msg::Open),
            Deed::Open => Message::Choose(Wanted::File),
            Deed::Table if self.tools_on() => Message::OpenTable(None),
            Deed::Picture if self.tools_on() => Message::Choose(Wanted::Pictures),
            Deed::Gcode if self.may_save() => Message::SaveGcode,
            Deed::Pdf if self.may_save_all() => Message::SavePdf,
            Deed::Undo if text => Message::Undo,
            Deed::Redo if text => Message::Redo,
            Deed::Find => Message::Seek(seek::Msg::Open),
            Deed::FindNext => Message::Seek(seek::Msg::Next),
            Deed::FindBack => Message::Seek(seek::Msg::Back),
            Deed::SheetOn if !self.plotter_status.job.running() && self.page + 1 < self.sheets() => Message::Page(self.page + 1),
            Deed::SheetBack if !self.plotter_status.job.running() && self.page > 0 => Message::Page(self.page - 1),
            Deed::Nearer => Message::Zoom(1),
            Deed::Farther => Message::Zoom(-1),
            Deed::WholeSheet => Message::Zoom(0),
            Deed::Settings => Message::OpenSettings,
            Deed::Keys => Message::OpenKeys,
            Deed::Bigger => Message::ScaleBy(Some(Turn::Up)),
            Deed::Smaller => Message::ScaleBy(Some(Turn::Down)),
            Deed::UsualSize => Message::ScaleBy(None),
            // what the editor does by itself, and what cannot be done now
            _ => return Task::none(),
        };
        self.handle(message)
    }

    /// The minutes till the plotter's sleep are typed.
    pub(super) fn sleep_minutes(&mut self, typed: String) -> Task<Message> {
        if let Some(n) = kept::sleep_minutes(&typed) {
            self.choices.sleep_minutes = n;
            self.plotter.sleep_after(Duration::from_secs(u64::from(n) * 60));
            self.keep_settings();
        }
        self.sleep_typed = Some(typed);
        Task::none()
    }

    /// The answer of GitHub, and whether the check was asked for.
    pub(super) fn checked(&mut self, answer: Result<Release, CheckError>, asked: bool) -> Task<Message> {
        self.updates.end(&answer, Instant::now());
        // being offline is not worth a word unless the check was asked for
        if let Err(why) = answer
            && asked
        {
            eprintln!("update check: {}", why.message);
            return self.tell(self.lang.t(&format!("e.{}", why.code)), true);
        }
        Task::none()
    }

    /// «Что отправляется»: the next report, word for word.
    pub(super) fn what_is_sent(&self) -> Task<Message> {
        let usage = Usage::new(&self.home);
        let report = move || {
            let report = usage.next(stats::today(), &system::place());
            serde_json::to_string_pretty(&report).unwrap_or_default()
        };
        let read = |report| Message::Legal(legal::Msg::Open(Paper::Report(report)));
        Task::perform(smol::unblock(report), read)
    }

    /// The system has named itself for «Сообщить о проблеме».
    pub(super) fn report_ready(&mut self, system: &str) -> Task<Message> {
        let s = &self.plotter_status;
        let firmware = (s.connected && !s.simulated && !s.version.is_empty()).then_some(s.version.as_str());
        self.report = Some(report::Dialog::new(self.lang, system, firmware, self.crash.as_ref()));
        Task::none()
    }

    /// What the card of the tour asks for.
    pub(super) fn tour_said(&mut self, msg: tour::Msg) -> Task<Message> {
        let now = self.seen();
        let Some(tour) = &mut self.tour else { return Task::none() };
        match tour.update(msg, &now) {
            tour::Outcome::Stay => {}
            tour::Outcome::End => self.end_tour(),
            tour::Outcome::Extra(extra) => return self.tour_extra(extra),
        }
        Task::none()
    }

    /// A picture of the window was asked for at the start.
    pub(super) fn picture_due(&mut self) -> Task<Message> {
        // During a demo the next status arrives in 250 ms, before the screenshot.
        // Keep the rendered editor alive until the frame is copied.
        self.taking_picture = true;
        window::latest()
            .and_then(|id| Task::future(smol::Timer::after(Duration::from_millis(300))).then(move |_| window::screenshot(id)))
            .map(Message::Pictured)
    }
}
