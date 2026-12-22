//! A sheet that was begun and not ended, through the plotter: offered after a cancel, a stop or a failure, and gone
//! on with (`tests/test_unfinished.py`).

use std::path::PathBuf;

use serde_json::json;
use vecscribe_machine::geometry::Point;

use super::*;
use crate::job::JobStatus;
use crate::simulator::Simulator;

pub(super) const W: f64 = 140.0;
pub(super) const H: f64 = 180.0;
const PATIENCE: u64 = 60;

/// 30 strokes in three rows, each a corner.
pub(super) fn sheet() -> Vec<Stroke> {
    let mut strokes = Vec::new();
    for y in [20.0, 30.0, 40.0] {
        for x in (20..100).step_by(8) {
            let x = f64::from(x);
            strokes.push(vec![Point::new(x, y), Point::new(x + 4.0, y), Point::new(x + 4.0, y + 4.0)]);
        }
    }
    strokes
}

/// A line of the program inside the 8th stroke: the plotter refuses it.
const FAILING_LINE: &str = "X80Y24";

fn flat(strokes: &[Stroke]) -> Vec<(f64, f64)> {
    strokes.iter().flatten().map(|p| (p.x, p.y)).collect()
}

/// The same points; the plan went through the sheet and back, so to a hundredth of a millimetre.
fn same(got: &[(f64, f64)], want: &[(f64, f64)]) -> bool {
    got.len() == want.len() && got.iter().zip(want).all(|(a, b)| (a.0 - b.0).hypot(a.1 - b.1) < 0.01)
}

pub(super) fn wait_until(what: impl Fn() -> bool) {
    let deadline = Instant::now() + Duration::from_secs(20);
    while !what() {
        assert!(Instant::now() < deadline, "waited in vain");
        std::thread::sleep(Duration::from_millis(20));
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
enum How {
    Cancel,
    Stop,
    Failure,
}

pub(super) struct Studio {
    pub(super) p: Plotter,
    pub(super) home: PathBuf,
}

impl Studio {
    pub(super) fn new(name: &str) -> Self {
        let home = std::env::temp_dir().join(format!("vecscribe-unfinished-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&home);
        std::fs::create_dir_all(&home).expect("a folder");
        Self { p: Plotter::new(Arc::new(ProfileStore::new(home.join("profile.json")))), home }
    }

    /// The program started again over the same folder.
    pub(super) fn begun_again(mut self) -> Self {
        self.p = Plotter::new(Arc::new(ProfileStore::new(self.home.join("profile.json"))));
        self
    }

    pub(super) fn board<R>(&self, f: impl FnOnce(&mut Simulator) -> R) -> R {
        let controller = self.p.device.lock().controller.clone().expect("connected");
        let transport = controller.transport().expect("open");
        let mut board = transport.board().expect("simulated").board();
        f(&mut board)
    }

    /// Connected to the simulator; the slow one runs fast enough for a test and slow enough to be stopped.
    pub(super) fn plug(&self, port: &str) {
        self.p.connect(port, 115_200, false).expect("connected");
        if port == "demo" {
            self.board(|b| b.speed = Some(30.0));
        }
    }

    /// The simulator stands in for a plotter on a port that is not one.
    pub(super) fn as_real(&self) {
        self.p.device.lock().port = "COM-for-real".to_owned();
    }

    /// As the window does it, but in the order given.
    fn draw(&self, strokes: &[Stroke], label: &str) -> Result<(), PlotterError> {
        let profile = self.p.profile();
        let program = make_program(strokes, W, H, &profile, Order::AsGiven).map_err(not_safe)?;
        let ink = program_to_sheet(program.gcode(), W, H, &profile).expect("ink");
        let strokes = ink.into_iter().map(|s| s.points).collect();
        self.p.draw(
            program.gcode(),
            label,
            Some(SheetPlan { strokes, width: W, height: H, label: label.to_owned(), pens: SheetPens::default() }),
        )
    }

    fn start(&self, port: &str, wait: Option<usize>) {
        self.plug(port);
        self.p.command(Command::Zero).expect("zero");
        self.draw(&sheet(), "sheet 1").expect("drawing");
        if let Some(n) = wait {
            wait_until(|| self.job().drawn >= n);
        }
    }

    pub(super) fn job(&self) -> JobStatus {
        self.p.status().job
    }

    pub(super) fn finish(&self) -> JobStatus {
        let job = self.p.job.lock().clone();
        if let Some(job) = job {
            assert!(job.join(Duration::from_secs(PATIENCE)), "the job did not end");
        }
        self.job()
    }

    /// Begins a sheet on the slow simulator and cancels or stops it.
    fn end_by(&self, how: How, wait: usize) -> JobStatus {
        self.start("demo", Some(wait));
        if how == How::Stop {
            self.p.emergency_stop().expect("stopped");
        } else {
            self.p.cancel();
        }
        self.finish()
    }

    pub(super) fn trace_len(&self) -> usize {
        self.board(|b| b.trace.len())
    }

    /// Where the pen was down since then, each point once.
    pub(super) fn pen_path(&self, since: usize) -> Vec<(f64, f64)> {
        let down = self.p.profile().pen.z_down;
        let mut points: Vec<(f64, f64)> =
            self.board(|b| b.trace[since..].iter().filter(|t| (t.2 - down).abs() < 1e-9).map(|t| (t.0, t.1)).collect());
        points.dedup();
        points
    }

    pub(super) fn refused(&self, result: Result<(), PlotterError>) -> String {
        result.expect_err("refused").code.unwrap_or_default()
    }
}

impl Drop for Studio {
    fn drop(&mut self) {
        self.p.cancel();
        let job = self.p.job.lock().clone();
        if let Some(job) = job {
            job.join(Duration::from_secs(20));
        }
        let _ = self.p.disconnect();
        let _ = std::fs::remove_dir_all(&self.home);
    }
}

// ---- a sheet that ends early ------------------------------------------------------------------------------------ //

#[test]
fn a_sheet_that_ends_early_is_offered_with_the_strokes_drawn() {
    for how in [How::Cancel, How::Stop, How::Failure] {
        let s = Studio::new(&format!("early-{how:?}"));
        s.plug("demo");
        s.p.command(Command::Zero).expect("zero");
        if how == How::Failure {
            s.board(|b| b.fail_on.insert(FAILING_LINE.to_owned(), "error:33".to_owned()));
        }
        s.draw(&sheet(), "Страница 1").expect("drawing");
        wait_until(|| s.job().drawn >= 4 || !s.p.drawing());
        match how {
            How::Cancel => s.p.cancel(),
            How::Stop => s.p.emergency_stop().expect("stopped"),
            How::Failure => {}
        }
        let status = s.finish();
        let want = match how {
            How::Cancel => "cancelled",
            How::Stop => "stopped",
            How::Failure => "failed",
        };
        assert_eq!(status.state, want);
        let offered = s.p.unfinished_sheet();
        assert_eq!(offered, Some(Left { label: "Страница 1".to_owned(), drawn: status.drawn, strokes: sheet().len() }));
        if how == How::Failure {
            assert!((4..=8).contains(&status.drawn), "{}", status.drawn);
        } else {
            assert!((4..sheet().len()).contains(&status.drawn), "{}", status.drawn);
        }
        let (plan, drawn) = s.p.unfinished_ink().expect("ink");
        assert_eq!((drawn, plan.width, plan.height, plan.label.as_str()), (status.drawn, W, H, "Страница 1"));
        assert!(same(&flat(&plan.strokes), &flat(&sheet())));
        assert_eq!(plan.strokes.len(), sheet().len());
    }
}

#[test]
fn a_sheet_that_fails_in_the_middle_is_offered_from_where_it_failed() {
    let s = Studio::new("fails");
    s.plug("mock");
    s.p.command(Command::Zero).expect("zero");
    s.board(|b| b.fail_on.insert(FAILING_LINE.to_owned(), "error:33".to_owned()));
    s.draw(&sheet(), "x").expect("drawing");
    let status = s.finish();
    assert_eq!(status.state, "failed");
    let offered = s.p.unfinished_sheet().expect("offered");
    assert!(0 < offered.drawn && offered.drawn < 8 && offered.drawn == status.drawn);
    assert_eq!(offered.strokes, sheet().len());
    s.board(|b| b.fail_on.clear());
    let before = s.trace_len();
    s.p.continue_sheet(offered.drawn).expect("going on");
    assert_eq!(s.finish().state, "done");
    assert!(same(&s.pen_path(before), &flat(&sheet()[offered.drawn..])));
}

#[test]
fn a_finished_sheet_is_not_offered() {
    let s = Studio::new("finished");
    s.start("mock", None);
    assert_eq!(s.finish().state, "done");
    assert_eq!(s.p.unfinished_sheet(), None);
    assert_eq!(s.p.unfinished_ink().err().and_then(|e| e.code).as_deref(), Some("nothing_left"));
}

#[test]
fn nothing_is_offered_while_drawing() {
    let s = Studio::new("drawing");
    s.start("demo", Some(2));
    assert!(s.p.drawing());
    assert_eq!(s.p.unfinished_sheet(), None);
    assert_eq!(s.p.status().unfinished, None);
    assert_eq!(s.p.unfinished_ink().err().and_then(|e| e.code).as_deref(), Some("nothing_left"));
    s.p.cancel();
    s.finish();
    assert!(s.p.unfinished_sheet().is_some());
    assert_eq!(s.p.status().unfinished, s.p.unfinished_sheet());
}

// ---- going on --------------------------------------------------------------------------------------------------- //

#[test]
fn going_on_draws_exactly_the_strokes_from_the_one_asked_for_in_order() {
    for (how, back) in [(How::Cancel, 0), (How::Cancel, 2), (How::Stop, 0)] {
        let s = Studio::new(&format!("on-{how:?}-{back}"));
        s.end_by(how, 4);
        if how == How::Stop {
            s.p.command(Command::Unlock).expect("unlocked");
            s.p.command(Command::Zero).expect("zero");
        }
        let first = s.p.unfinished_sheet().expect("offered").drawn.saturating_sub(back);
        let before = s.trace_len();
        s.p.continue_sheet(first).expect("going on");
        let status = s.job();
        assert_eq!(
            (status.state, status.drawn, status.strokes, status.label.as_str()),
            ("running", first, sheet().len(), "sheet 1")
        );
        let done = s.finish();
        assert_eq!((done.state, done.drawn, done.strokes), ("done", sheet().len(), sheet().len()));
        assert_eq!(done.sent, done.total);
        assert!(same(&s.pen_path(before), &flat(&sheet()[first..])), "{how:?} {back}");
        assert_eq!(s.p.unfinished_sheet(), None);
    }
}

#[test]
fn going_on_from_the_middle_counts_from_there() {
    let s = Studio::new("middle");
    s.end_by(How::Cancel, 4);
    s.p.continue_sheet(5).expect("going on");
    let seen = s.job();
    assert!(seen.drawn >= 5 && seen.strokes == sheet().len());
    wait_until(|| s.job().drawn >= 6);
    assert_eq!(s.finish().drawn, sheet().len());
    assert_eq!(s.p.unfinished_sheet(), None);
}

#[test]
fn going_on_and_ending_again_keeps_the_whole_sheet_and_the_new_count() {
    let s = Studio::new("again");
    s.end_by(How::Cancel, 3);
    s.p.continue_sheet(2).expect("going on");
    wait_until(|| s.job().drawn >= 6);
    s.p.cancel();
    s.finish();
    let offered = s.p.unfinished_sheet().expect("offered");
    assert!(offered.strokes == sheet().len() && (6..sheet().len()).contains(&offered.drawn));
    assert_eq!(s.p.unfinished_ink().expect("ink").0.strokes.len(), sheet().len());
    let before = s.trace_len();
    s.p.continue_sheet(offered.drawn).expect("going on");
    assert_eq!(s.finish().state, "done");
    assert!(same(&s.pen_path(before), &flat(&sheet()[offered.drawn..])));
}

#[test]
fn a_paused_and_resumed_sheet_that_was_gone_on_with_stays_right() {
    let s = Studio::new("paused");
    s.end_by(How::Cancel, 3);
    let before = s.trace_len();
    s.p.continue_sheet(3).expect("going on");
    wait_until(|| s.job().drawn >= 5);
    s.p.pause();
    wait_until(|| s.job().state == "paused");
    let paused = s.job();
    assert!((5..sheet().len()).contains(&paused.drawn) && paused.strokes == sheet().len());
    s.p.update_profile(&json!({ "motion": { "draw_feed": 1500 } })).expect("changed");
    s.p.resume().expect("resumed");
    let done = s.finish();
    assert_eq!((done.state, done.drawn, done.strokes), ("done", sheet().len(), sheet().len()));
    assert!(same(&s.pen_path(before), &flat(&sheet()[3..])));
    assert_eq!(s.p.unfinished_sheet(), None);
}

#[test]
fn a_sheet_gone_on_with_can_be_cancelled_and_gone_on_with_again() {
    let s = Studio::new("twice");
    s.end_by(How::Cancel, 3);
    s.p.continue_sheet(2).expect("going on");
    wait_until(|| s.job().drawn >= 6);
    s.p.cancel();
    s.finish();
    let again = s.p.unfinished_sheet().expect("offered");
    assert!(again.drawn >= 6);
    s.p.continue_sheet(again.drawn).expect("going on");
    assert_eq!(s.finish().state, "done");
}

#[test]
fn going_on_from_a_stroke_that_does_not_exist_or_when_nothing_is_left_is_refused() {
    let s = Studio::new("refused");
    s.plug("mock");
    s.p.command(Command::Zero).expect("zero");
    assert_eq!(s.refused(s.p.continue_sheet(0)), "nothing_left"); // no sheet at all
    s.p.disconnect().expect("disconnected");
    s.end_by(How::Cancel, 4);
    let count = sheet().len();
    for first in [count, count + 1, 1_000_000_000, usize::MAX] {
        assert_eq!(s.refused(s.p.continue_sheet(first)), "nothing_left", "{first}");
    }
    assert!(s.p.unfinished_sheet().is_some()); // a refusal changes nothing
    s.p.continue_sheet(count - 1).expect("going on");
    let status = s.finish();
    assert_eq!((status.state, status.drawn, status.strokes), ("done", count, count));
}

#[test]
fn going_on_needs_a_plotter_and_does_not_lose_the_sheet() {
    let s = Studio::new("unplugged");
    s.end_by(How::Cancel, 4);
    s.p.disconnect().expect("disconnected");
    assert_eq!(s.refused(s.p.continue_sheet(0)), "no_device");
    assert!(s.p.unfinished_sheet().is_some());
    assert!(!s.p.status().connected);
}

#[test]
fn going_on_and_forgetting_are_refused_while_drawing() {
    let s = Studio::new("busy");
    s.start("demo", Some(2));
    assert_eq!(s.refused(s.p.continue_sheet(0)), "busy");
    assert_eq!(s.refused(s.p.forget_unfinished()), "busy");
    s.p.cancel();
    s.finish();
    assert!(s.p.unfinished_sheet().is_some());
}

#[test]
fn going_on_after_an_emergency_stop_needs_the_zero_again() {
    let s = Studio::new("stop");
    s.end_by(How::Stop, 4);
    let offered = s.p.unfinished_sheet().expect("offered");
    assert_eq!(s.refused(s.p.continue_sheet(offered.drawn)), "stopped");
    assert_eq!(s.p.unfinished_sheet().as_ref(), Some(&offered));
    s.p.command(Command::Unlock).expect("unlocked");
    assert_eq!(s.refused(s.p.continue_sheet(offered.drawn)), "origin");
    assert_eq!(s.p.unfinished_sheet().as_ref(), Some(&offered));
    s.p.command(Command::Zero).expect("zero");
    let before = s.trace_len();
    s.p.continue_sheet(offered.drawn).expect("going on");
    assert_eq!(s.finish().state, "done");
    assert!(same(&s.pen_path(before), &flat(&sheet()[offered.drawn..])));
}

#[test]
fn going_on_uses_the_pen_and_speeds_the_profile_has_now() {
    let s = Studio::new("profile");
    s.end_by(How::Cancel, 4);
    s.p.update_profile(&json!({ "pen": { "z_down": 3.5 }, "motion": { "draw_feed": 1234 } })).expect("changed");
    let (lines, before) = s.board(|b| (b.received_lines.len(), b.trace.len()));
    s.p.continue_sheet(s.p.unfinished_sheet().expect("offered").drawn).expect("going on");
    assert_eq!(s.finish().state, "done");
    s.board(|b| {
        assert!(b.received_lines[lines..].iter().any(|l| l.contains("F1234")));
        assert!(b.trace[before..].iter().any(|t| (t.2 - 3.5).abs() < 1e-9)); // drawn at the new height
    });
}

#[test]
fn forgetting_a_sheet() {
    let s = Studio::new("forget");
    s.end_by(How::Cancel, 4);
    s.p.forget_unfinished().expect("forgotten");
    assert_eq!(s.p.unfinished_sheet(), None);
    s.p.forget_unfinished().expect("harmless twice");
    assert_eq!(s.refused(s.p.continue_sheet(0)), "nothing_left");
}

// ---- starting something else ------------------------------------------------------------------------------------ //

#[test]
fn a_new_sheet_replaces_the_one_that_was_left() {
    let s = Studio::new("replaced");
    s.end_by(How::Cancel, 4);
    let first = s.p.unfinished_sheet().expect("offered");
    let other: Vec<Stroke> =
        (10..60).step_by(5).map(f64::from).map(|x| vec![Point::new(x, 50.0), Point::new(x + 3.0, 55.0)]).collect();
    s.draw(&other, "sheet 2").expect("drawing");
    assert_eq!(s.p.unfinished_sheet(), None);
    wait_until(|| s.job().drawn >= 2);
    s.p.cancel();
    s.finish();
    let second = s.p.unfinished_sheet().expect("offered");
    assert_eq!(second.label, "sheet 2");
    assert!(second.strokes == other.len() && second.strokes != first.strokes);
    assert!(same(&flat(&s.p.unfinished_ink().expect("ink").0.strokes), &flat(&other)));
}

#[test]
fn a_finished_new_sheet_clears_the_old_one_too() {
    let s = Studio::new("cleared");
    s.end_by(How::Cancel, 4);
    s.draw(&[vec![Point::new(10.0, 10.0), Point::new(20.0, 20.0)]], "other").expect("drawing");
    assert_eq!(s.finish().state, "done");
    assert_eq!(s.p.unfinished_sheet(), None);
}

#[test]
fn an_outline_does_not_touch_the_sheet_that_was_left() {
    let s = Studio::new("outline");
    s.end_by(How::Cancel, 4);
    let offered = s.p.unfinished_sheet();
    s.p.outline(W, H).expect("outline");
    assert_eq!(s.p.unfinished_sheet(), None); // while it is drawn, nothing is offered
    assert_eq!(s.finish().state, "done");
    assert_eq!(s.p.unfinished_sheet(), offered);
    s.p.outline(W, H).expect("outline");
    s.p.cancel();
    s.finish();
    assert_eq!(s.p.unfinished_sheet(), offered);
}

// ---- on disk ---------------------------------------------------------------------------------------------------- //

#[test]
fn a_simulated_sheet_is_not_written() {
    let s = Studio::new("simulated");
    s.end_by(How::Cancel, 4);
    assert!(s.p.unfinished_sheet().is_some());
    assert!(!s.home.join("unfinished.json").exists() && !s.home.join("unfinished.count").exists());
}

#[test]
fn a_real_sheet_that_ends_early_is_offered_by_the_next_run() {
    let s = Studio::new("next-run");
    s.plug("demo");
    s.as_real();
    s.p.command(Command::Zero).expect("zero");
    s.draw(&sheet(), "Страница").expect("drawing");
    wait_until(|| s.job().drawn >= 3);
    s.p.cancel();
    let status = s.finish();
    assert_eq!(std::fs::read_to_string(s.home.join("unfinished.count")).expect("count"), status.drawn.to_string());
    let later = Unfinished::new(&s.home); // the next run of the program
    let (plan, drawn) = later.plan().expect("kept");
    assert_eq!((plan.label.as_str(), drawn, plan.width, plan.height), ("Страница", status.drawn, W, H));
    assert!(same(&flat(&plan.strokes), &flat(&sheet())));
    let again = Plotter::new(Arc::new(ProfileStore::new(s.home.join("profile.json"))));
    assert_eq!(
        again.unfinished_sheet(),
        Some(Left { label: "Страница".to_owned(), drawn: status.drawn, strokes: sheet().len() })
    );
}

#[test]
fn a_real_sheet_that_is_finished_leaves_nothing_behind() {
    let s = Studio::new("real-done");
    s.plug("mock");
    s.as_real();
    s.p.command(Command::Zero).expect("zero");
    s.draw(&sheet(), "x").expect("drawing");
    assert_eq!(s.finish().state, "done");
    assert!(!s.home.join("unfinished.json").exists() && !s.home.join("unfinished.count").exists());
}

#[test]
fn a_real_sheet_gone_on_with_is_kept_whole_and_the_count_goes_on() {
    let s = Studio::new("real-again");
    s.plug("demo");
    s.as_real();
    s.p.command(Command::Zero).expect("zero");
    s.draw(&sheet(), "x").expect("drawing");
    wait_until(|| s.job().drawn >= 2);
    s.p.cancel();
    s.finish();
    s.p.continue_sheet(s.p.unfinished_sheet().expect("offered").drawn).expect("going on");
    wait_until(|| s.job().drawn >= 6);
    s.p.cancel();
    let status = s.finish();
    let (plan, drawn) = Unfinished::new(&s.home).plan().expect("kept");
    assert_eq!(plan.strokes.len(), sheet().len());
    assert!(drawn == status.drawn && drawn >= 6);
}

#[test]
fn a_sheet_gone_on_with_can_be_followed_and_paused_like_any_other() {
    let s = Studio::new("followed");
    assert_eq!(s.p.job_ink(), (0, Vec::new(), SheetPens::default()));
    s.end_by(How::Cancel, 3);
    s.p.continue_sheet(2).expect("going on");
    let (id, strokes, _) = s.p.job_ink();
    assert_eq!((id, strokes.len()), (s.job().id, sheet().len()));
    assert!(same(&flat(&strokes), &flat(&sheet())));
    s.p.cancel();
    s.finish();
    s.p.outline(W, H).expect("outline");
    assert_eq!(s.p.job_ink(), (s.job().id, Vec::new(), SheetPens::default())); // an outline has no strokes
    s.p.cancel();
    s.finish();
}

#[test]
fn interruption_stop_reaches_the_controller_while_a_command_holds_the_device() {
    let s = Studio::new("busy-stop");
    s.plug("demo");
    s.p.command(Command::Zero).expect("zero");
    s.board(|b| b.speed = Some(1.0));
    s.p.command(Command::AxisTest { dx: 0.0, dy: 100.0 }).expect("moving");
    // PenUp takes this lock while it waits for the jog to finish.
    let device = s.p.device.lock();
    let stopped = s.p.emergency_stop();
    drop(device);
    stopped.expect("stopped");
    assert!(s.p.status().stopped);
    wait_until(|| s.p.info().is_some_and(|info| info.reset_count > 0));
    assert!(!s.p.status().readiness.contains(&("origin", true)));
}

#[test]
fn interruption_reset_during_a_sheet_does_not_send_finish_moves() {
    let s = Studio::new("lost-zero");
    s.start("demo", Some(2));
    let before = s.board(|b| {
        b.power_cycle();
        b.received_lines.len()
    });
    let failed = s.finish();
    assert_eq!(failed.state, "failed");
    let lines = s.board(|b| b.received_lines[before..].to_vec());
    assert!(!lines.iter().any(|line| line == "G0X0Y0" || line.starts_with("G1Z0F")), "{lines:?}");
    assert!(failed.warning.is_some());
}

#[test]
fn interruption_after_resume_uses_the_new_pen_height() {
    let s = Studio::new("new-height");
    s.start("demo", Some(2));
    s.p.pause();
    wait_until(|| s.job().state == "paused");
    let drawn = s.job().drawn;
    s.p.update_profile(&json!({"pen": {"z_up": -3.0, "z_down": -1.0}})).expect("changed");
    s.p.resume().expect("resumed");
    wait_until(|| s.job().drawn > drawn);
    s.p.cancel();
    assert_eq!(s.finish().state, "cancelled");
    let lines = s.board(|b| b.received_lines.clone());
    let lift = lines.iter().rev().find(|line| line.starts_with("G1Z"));
    assert_eq!(lift.map(String::as_str), Some("G1Z-3F500"));
}
