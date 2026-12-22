//! The plotter: its port, its jobs, a sheet that was not finished, the calibration.

use super::*;

impl App {
    /// The plotter's state now: the sheet that was left, the pen on the sheet, and a word when a job has ended.
    pub(super) fn take_status(&mut self) -> Task<Message> {
        let was = self.plotter_status.job.running();
        let waited = self.plotter_status.job.change.is_some();
        let before = self.seen();
        self.plotter_status = self.plotter.status();
        let now = self.seen();
        if let Some(tour) = &mut self.tour {
            tour.status(&now, &before);
        }
        self.settle_rest();
        let ended = if was && !self.plotter_status.job.running() { self.job_ended() } else { Task::none() };
        if let Some(change) = self.plotter_status.job.change.as_ref().filter(|_| !waited) {
            // nothing goes on without a hand, so it is told also when the end of a sheet is not
            crate::notice::chime();
            if !self.focused {
                crate::notice::notice(&pens::asked(self.lang, change));
            }
        }
        self.follow_job();
        ended
    }

    /// As the page tells the end of a job; after a whole sheet of several, the next one is shown and asked for.
    pub(super) fn job_ended(&mut self) -> Task<Message> {
        let job = self.plotter_status.job.clone();
        let lang = self.lang;
        let worth = matches!(job.state, "done" | "failed" | "stopped") && !matches!(job.label.as_str(), "outline" | "scribble");
        if worth && job.state == "done" && !self.focused {
            self.done_unseen = true;
        }
        if worth && self.choices.notify {
            crate::notice::chime();
            if !self.focused {
                let words = match job.state {
                    "done" => lang.tf("jobDone", &job_values(&job)),
                    "failed" => lang.tf("jobFailed", &job_values(&job)),
                    _ => lang.t("jobStopped"),
                };
                crate::notice::notice(&words);
            }
        }
        let mut said = Task::none();
        if let Some(why) = &job.warning {
            said = self.tell(lang.tf("penMayBeDown", &[("why", why.clone())]), true);
        }
        if job.state == "failed" {
            return self.tell(lang.tf("jobFailed", &job_values(&job)), true);
        }
        if job.state != "done" {
            return said;
        }
        if matches!(job.label.as_str(), "outline" | "scribble") {
            return if job.warning.is_some() { said } else { self.tell(lang.t(&format!("{}Done", job.label)), false) };
        }
        if job.warning.is_none() {
            said = self.tell(lang.tf("jobDone", &job_values(&job)), false);
        }
        self.count_sheet(&job.label);
        let n = self.laid.as_ref().map_or(0, |l| l.sheets.len());
        if job.label == self.sheet_label() && self.part_box().is_none() && self.page + 1 < n {
            let (done, next) = (self.page + 1, self.page + 2);
            let question = format!(
                "{}\n\n{}",
                lang.tf("nextTitle", &[("i", done.to_string())]),
                lang.tf("nextSheetReady", &[("i", next.to_string()), ("n", n.to_string())])
            );
            let (yes, no) = (lang.t("nextWrite"), lang.t("nextLater"));
            self.asking = Some(Asking { question, yes, no, then: Box::new(Message::WriteSheet) });
            self.show_page(self.page + 1);
        }
        said
    }

    /// The job is followed on the sheet: it is running, it writes the sheet on screen, and the view is not of a newer
    /// version of the text. So many of its strokes are on the paper.
    pub(super) fn follows(&self) -> Option<usize> {
        let job = &self.plotter_status.job;
        let ours = self.ink.as_ref().is_some_and(|(id, ..)| *id == job.id);
        (job.running() && self.look_job && ours && job.label == self.sheet_label()).then_some(job.drawn)
    }

    /// Where the pen is on the sheet in view, from the plotter's own position. Not known before the zero is set; and
    /// while a sheet is written the view may be of another one, or of a newer version of the text: the pen is not there.
    pub(super) fn pen_on_sheet(&self) -> Option<Mm> {
        let s = &self.plotter_status;
        let zero = s.readiness.iter().any(|(what, ok)| *what == "origin" && *ok);
        let shown = self.laid.is_some() || self.rest.is_some();
        let written = s.job.label.strip_prefix("sheet ").and_then(|l| l.split(' ').next()).and_then(|n| n.parse().ok());
        let elsewhere = s.job.running()
            && (!self.look_job || s.job.label == own_hand::FORM || written.is_some_and(|n: usize| n != self.page + 1));
        if !s.connected || !zero || !shown || elsewhere {
            return None;
        }
        let &[x, y, ..] = s.machine.wpos.as_deref()? else { return None };
        let (width, height) = self.sheet.size();
        let sheet = Orientation::new(&self.profile, f64::from(width), f64::from(height)).ok()?;
        let at = sheet.to_sheet((x, y).into());
        (at.x.is_finite() && at.y.is_finite()).then_some(Mm { x: at.x as f32, y: at.y as f32 })
    }

    /// A new job brings its strokes; the sheet view keeps up with the pen.
    pub(super) fn follow_job(&mut self) {
        let job = &self.plotter_status.job;
        if job.running() && self.ink.as_ref().is_none_or(|(id, ..)| *id != job.id) {
            let (id, strokes, pens) = self.plotter.job_ink();
            let strokes = strokes.iter().map(work::to_mm).collect();
            self.ink = Some((id, strokes, pens));
            self.job_note = self.laid.as_ref().map(|l| (self.shown_run, Arc::clone(&l.sheets)));
            self.look_job = true;
        }
        let now = self.follows();
        if now == self.following || self.rest.is_some() {
            return;
        }
        match (self.following, now) {
            (Some(_), Some(drawn)) => {
                self.following = now;
                self.sheet.pencil_from(Some(drawn), false);
            }
            _ => self.show_page(self.page),
        }
    }

    /// Runs a plotter action away from the window, which goes on drawing meanwhile.
    pub(super) fn act(&mut self, action: impl FnOnce(&Plotter) -> Result<(), PlotterError> + Send + 'static) -> Task<Message> {
        self.acting = true;
        self.plotter_said = None;
        let plotter = Arc::clone(&self.plotter);
        Task::perform(smol::unblock(move || action(&plotter)), Message::Done)
    }

    pub(super) fn rest_said(&mut self, said: rest::Msg) -> Task<Message> {
        match said {
            rest::Msg::Open => match self.plotter.unfinished_ink() {
                Ok((plan, drawn)) => {
                    self.drop_part();
                    self.rest = Some(Rest::new(plan, drawn));
                    self.show_rest();
                }
                Err(e) => return self.plotter_refused(&e),
            },
            rest::Msg::Close => self.close_rest(),
            rest::Msg::Forget => return self.act(Plotter::forget_unfinished),
            rest::Msg::Go => {
                let Some(first) = self.rest.as_ref().map(Rest::first) else { return Task::none() };
                self.close_rest();
                return self.act(move |p| p.continue_sheet(first));
            }
            rest::Msg::At(at) => {
                if let Some(rest) = &mut self.rest {
                    rest.set(at.round().max(0.0) as usize);
                    self.sheet.pencil_from(Some(rest.first()), true);
                }
            }
            rest::Msg::By(strokes) => {
                if let Some(rest) = &mut self.rest {
                    rest.by(strokes);
                    self.sheet.pencil_from(Some(rest.first()), true);
                }
            }
        }
        Task::none()
    }

    /// The sheet that was left, on the grid of the page when it is of the same size.
    pub(super) fn show_rest(&mut self) {
        let Some(rest) = &self.rest else { return };
        let (w, h) = rest.size();
        let grid = self.laid.as_ref().filter(|l| l.width == w && l.height == h).map_or((0.0, 0.0, 0.0), |l| l.grid);
        self.sheet.show((w, h), [0.0, 0.0, w, h], grid, rest.strokes());
        self.sheet.set_inks(rest.pens().list().to_vec(), pens::inks(&self.choices.pens));
        self.sheet.pencil_from(Some(rest.first()), true);
    }

    pub(super) fn close_rest(&mut self) {
        if self.rest.take().is_some() {
            if self.laid.is_some() {
                self.show_page(self.page);
            } else {
                self.sheet = Sheet::new(self.look);
            }
        }
    }

    /// Closed once there is nothing left to go on with, or no plotter to go on with.
    pub(super) fn settle_rest(&mut self) {
        if self.rest.is_some() && (self.plotter_status.unfinished.is_none() || !self.plotter_status.connected) {
            self.close_rest();
        }
    }

    /// How many sheets the text takes.
    pub(super) fn sheets(&self) -> usize {
        self.laid.as_ref().map_or(0, |l| l.sheets.len())
    }

    /// Something is on the sheet shown.
    fn something_shown(&self) -> bool {
        self.laid.as_ref().is_some_and(|l| l.sheets.get(self.page).is_some_and(|s| !s.is_empty()))
    }

    /// Whether the sheet shown can be written now.
    pub(super) fn may_write(&self) -> bool {
        let busy = self.acting || self.plotter_status.job.running() || self.rest.is_some();
        !busy && self.something_shown() && self.ready_to_write()
    }

    /// Whether the sheet shown can be saved to a file now.
    pub(super) fn may_save(&self) -> bool {
        self.shown_run == self.run && self.facts.is_some() && self.something_shown() && self.rest.is_none()
    }

    /// Whether there are sheets that can be saved together.
    pub(super) fn may_save_all(&self) -> bool {
        let written = self.laid.as_ref().is_some_and(|l| l.sheets.iter().any(|s| !s.is_empty()));
        self.shown_run == self.run && written && self.rest.is_none()
    }

    pub(super) fn ready_to_write(&self) -> bool {
        let s = &self.plotter_status;
        s.connected
            && !s.stopped
            && !matches!(s.machine.state.as_str(), "Alarm" | "Door" | "Hold")
            && s.readiness.iter().all(|(_, ready)| *ready)
    }

    /// The port chosen, or the address typed.
    pub(super) fn port_to_open(&self) -> Option<String> {
        match self.port.as_deref() {
            Some(OTHER) => Some(self.address.trim().to_owned()).filter(|a| !a.is_empty()),
            other => other.map(str::to_owned),
        }
    }

    pub(super) fn calibrate(&mut self, msg: calibration::Msg) -> Task<Message> {
        let Some(c) = &mut self.calibration else { return Task::none() };
        match c.update(msg, self.lang, &self.profile, &self.plotter_status) {
            calibration::Step::Nothing => Task::none(),
            calibration::Step::Refused(words) => self.tell(words, true),
            calibration::Step::Run(work) => {
                self.acting = true;
                let plotter = Arc::clone(&self.plotter);
                Task::perform(smol::unblock(move || work(&plotter)), Message::CalDone)
            }
            calibration::Step::Ask(question, then) => {
                let (yes, no) = (self.lang.own("Да", "Yes").to_owned(), self.lang.own("Нет", "No").to_owned());
                self.asking = Some(Asking { question, yes, no, then: Box::new(Message::Calibrate(then)) });
                Task::none()
            }
            calibration::Step::Close => {
                self.calibration = None;
                Task::none()
            }
            calibration::Step::Stop => self.update(Message::Stop),
            calibration::Step::Wizard(stage) => self.update(Message::OpenWizard(stage)),
        }
    }

    /// A plotter action of the calibration dialog has ended; a saved profile is part of every program, so the note
    /// is laid out again.
    pub(super) fn calibrated(&mut self, result: Result<calibration::Done, PlotterError>) -> Task<Message> {
        self.acting = false;
        self.plotter_status = self.plotter.status();
        self.profile = self.plotter.profile();
        match result {
            Ok(done) => {
                if let Some(c) = &mut self.calibration {
                    c.done(&done, &self.profile);
                }
                let said = match done {
                    calibration::Done::Saved => "saved",
                    calibration::Done::Reset => "resetDone",
                    _ => return Task::none(),
                };
                let told = self.tell(self.lang.t(said), false);
                Task::batch([told, self.lay_out_for_settings()])
            }
            Err(e) => {
                let words = self.plotter_error(&e);
                self.tell(words, true)
            }
        }
    }

    /// A new screen of the wizard ignores clicks for a moment.
    pub(super) fn settle(&mut self) {
        let Some(w) = &self.wizard else {
            self.wizard_seen = None;
            return;
        };
        let key = w.key();
        if self.wizard_seen.is_none_or(|(seen, _)| seen != key) {
            self.wizard_seen = Some((key, Instant::now()));
        }
    }

    /// A button of the wizard: one step at a time, away from the window; buttons wait until it is over.
    pub(super) fn press(&mut self, act: Act) -> Task<Message> {
        let settled = self.wizard_seen.is_some_and(|(_, since)| since.elapsed() >= wizard::SETTLE);
        let Some(w) = self.wizard.as_mut().filter(|w| !w.busy && settled) else { return Task::none() };
        w.busy = true;
        let mut copy = w.clone();
        let opened = w.opened;
        let plotter = Arc::clone(&self.plotter);
        let (tx, rx) = mpsc::unbounded();
        std::thread::spawn(move || {
            let show = |w: &Wizard| {
                let _ = tx.unbounded_send(Progress::Shown(w.clone()));
            };
            let result = copy.press(act, &plotter, &show);
            let _ = tx.unbounded_send(Progress::Done(copy, result.err()));
        });
        Task::run(rx, move |p| Message::WizardProgress(opened, Box::new(p)))
    }

    /// How a step goes; what was begun under another opening, or before a stop, is over and not shown.
    pub(super) fn progressed(&mut self, opened: u64, progress: Progress) -> Task<Message> {
        let Some(w) = self.wizard.as_mut().filter(|w| w.opened == opened) else { return Task::none() };
        let trouble = match progress {
            Progress::Shown(copy) => {
                *w = copy;
                None
            }
            Progress::Done(copy, trouble) => {
                *w = copy;
                w.busy = false;
                trouble
            }
        };
        let (saved, close) = (std::mem::take(&mut w.saved), w.close);
        let mut tasks = Vec::new();
        self.profile = self.plotter.profile();
        if saved {
            tasks.push(self.tell(self.lang.t("saved"), false));
            tasks.push(self.lay_out_for_settings());
        }
        if let Some(trouble) = trouble {
            let words = match &trouble {
                Trouble::Plotter(e) => self.plotter_error(e),
                Trouble::Said(said) => said.text(self.lang),
            };
            tasks.push(self.tell(words, true));
        }
        if close {
            tasks.push(self.close_wizard());
        }
        self.settle();
        Task::batch(tasks)
    }

    /// The wizard is closed: a pen it left lowered is raised.
    pub(super) fn close_wizard(&mut self) -> Task<Message> {
        let Some(mut w) = self.wizard.take() else { return Task::none() };
        self.wizard_seen = None;
        match w.closing(&self.plotter_status, &self.profile) {
            Some(command) => {
                let plotter = Arc::clone(&self.plotter);
                Task::perform(
                    smol::unblock(move || {
                        let _ = plotter.command(command);
                    }),
                    |()| Message::PlotterTick,
                )
            }
            None => Task::none(),
        }
    }

    /// Lets the plotter go (a job is cancelled, then stopped if it takes too long; the motors are released), then
    /// closes the window.
    pub(super) fn close_plotter(&mut self, id: window::Id) -> Task<Message> {
        self.answers = false;
        let plotter = Arc::clone(&self.plotter);
        Task::perform(smol::unblock(move || plotter.close(Duration::from_secs(10))), move |()| Message::Closed)
            .chain(window::close(id))
    }

    /// Over the sheet, where it is seen at once, and at the end of the panel, where it stays.
    pub(super) fn plotter_refused(&mut self, e: &PlotterError) -> Task<Message> {
        let said = self.plotter_error(e);
        self.plotter_said = Some(said.clone());
        self.tell(said, true)
    }

    pub(super) fn plotter_error(&self, e: &PlotterError) -> String {
        let refusal =
            Refusal { code: e.code.clone().unwrap_or_default(), values: serde_json::Map::new(), message: e.message.clone() };
        explain(self.lang, &refusal)
    }

    /// The plotter's state is another one.
    pub(super) fn plotter_tick(&mut self) -> Task<Message> {
        // the first of them comes right after the start, with a window in front or without
        #[cfg(target_os = "macos")]
        {
            crate::menu::stand_in_the_dock();
            crate::menu::give_up_quit_key();
        }
        let mut tasks = vec![self.take_status()];
        if let Some(w) = &mut self.wizard {
            if w.status(&self.plotter_status) {
                tasks.push(self.close_wizard());
            }
            self.settle();
        }
        Task::batch(tasks)
    }

    /// The ports there are now.
    pub(super) fn ports_seen(&mut self, ports: Vec<PortInfo>) -> Task<Message> {
        // a plotter plugged in just now is chosen, unless the person chose already; earphones that have just come
        // near are not, nor the simulator, which is always there
        let likely = |p: &&PortInfo| !p.bluetooth && p.port != "demo";
        let new = |p: &&PortInfo| !self.ports.iter().any(|q| q.port == p.port);
        let added = ports.iter().filter(likely).find(new).map(|p| p.port.clone());
        if self.port.is_none() {
            self.port = ports.iter().find(likely).map(|p| p.port.clone());
        } else if let Some(added) = added.filter(|_| !self.ports.is_empty() && !self.port_chosen) {
            self.port = Some(added);
        }
        self.ports = ports;
        Task::none()
    }

    /// «Выключить программу» while a plotter is connected.
    pub(super) fn ask_to_quit(&mut self) -> Task<Message> {
        let (question, yes, no) = (self.lang.t("quitConfirm"), self.lang.t("quit"), self.lang.own("Отмена", "Cancel").to_owned());
        self.asking = Some(Asking { question, yes, no, then: Box::new(Message::QuitNow) });
        Task::none()
    }

    /// «Расписать ручку» moves the pen, so it is asked about.
    pub(super) fn ask_to_scribble(&mut self) -> Task<Message> {
        let (question, yes, no) =
            (self.lang.t("scribbleConfirm"), self.lang.t("scribble"), self.lang.own("Отмена", "Cancel").to_owned());
        self.asking = Some(Asking { question, yes, no, then: Box::new(Message::ScribbleNow) });
        Task::none()
    }

    /// A plotter action that ran away from the window has ended.
    pub(super) fn acted(&mut self, result: Result<(), PlotterError>) -> Task<Message> {
        self.acting = false;
        let said = result.err().map(|e| self.plotter_refused(&e));
        let ended = Task::batch([self.take_status(), said.unwrap_or_else(Task::none)]);
        self.profile = self.plotter.profile(); // a new plotter may have taught it something
        if let Some(what) = self.auto_open.take() {
            let opened = self.update(match what.as_str() {
                "pen" => Message::OpenWizard(Stage::Pen),
                "axes" => Message::OpenWizard(Stage::Axes),
                "field" => Message::OpenWizard(Stage::Field),
                "settings" => Message::OpenSettings,
                "privacy" => Message::Legal(legal::Msg::Open(Paper::Privacy)),
                "sent" => Message::WhatIsSent,
                "report" => Message::OpenReport,
                "rest" => Message::Rest(rest::Msg::Open),
                "panel" => return ended,
                _ => Message::OpenCalibration,
            });
            return Task::batch([ended, opened]);
        }
        let plotter = Arc::clone(&self.plotter);
        Task::batch([ended, Task::perform(smol::unblock(move || plotter.ports()), Message::Ports)])
    }

    /// The wizard of the calibration from this stage on.
    pub(super) fn open_wizard(&mut self, stage: Stage) -> Task<Message> {
        if !self.plotter_status.connected {
            return self.tell(self.lang.t("e.no_device"), true);
        }
        self.calibration = None;
        self.profile = self.plotter.profile();
        self.wizard = Some(Wizard::open(stage, &self.profile, self.choices.units));
        self.settle();
        Task::none()
    }
}
