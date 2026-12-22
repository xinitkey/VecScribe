//! One sheet written with several pens: where it stops, what is sent there, and every way a stop may end.

use serde_json::json;
use vecscribe_machine::gcode::clean_lines;

use super::unfinished_tests::{H, Studio, W, sheet, wait_until};
use super::*;

/// The three rows of the sheet are written with three pens.
fn rows() -> SheetPens {
    let of = sheet().iter().map(|s| (s[0].y / 10.0) as u8 - 1).collect();
    SheetPens::new(of, ["black", "blue", ""].map(str::to_owned).to_vec())
}

const IN_A_ROW: usize = 10;

impl Studio {
    /// Connected, with the motors held and the zero set.
    fn ready(name: &str, port: &str) -> Self {
        let s = Self::new(name);
        s.plug(port);
        s.p.command(Command::KeepMotorsOn).expect("held");
        s.p.command(Command::Zero).expect("zero");
        s
    }

    fn write(&self, pens: &SheetPens) -> Result<(), PlotterError> {
        self.p.draw_sheet_with_pens(&sheet(), pens, W, H, "sheet 1")
    }

    /// Waits till the job pauses for a pen, and looks whether everything is as it has to be there.
    fn asked(&self) -> PenChange {
        wait_until(|| self.job().state == "paused" || !self.p.drawing());
        let change = self.job().change.unwrap_or_else(|| panic!("no pen is asked for: {:?}", self.job()));
        let profile = self.p.profile();
        self.board(|b| {
            let at = b.trace.last().copied().expect("moves");
            assert_eq!((at.0, at.1), (0.0, 0.0), "at the zero");
            assert!((at.2 - profile.pen.z_up).abs() < 1e-9, "the pen is up");
            assert!(b.motors_on, "a hand must not push the carriage");
        });
        let status = self.p.status();
        assert_eq!(status.machine.state, "Idle", "a held controller takes no jog");
        assert!(self.p.drawing() && !self.p.moving());
        assert!(self.p.post.lock().orders.lift.is_none(), "nobody lifts a pen that is not there");
        self.never_stopped_by_the_board();
        change
    }

    /// `M0` would hold the controller, and a job would wait for it for ever.
    fn never_stopped_by_the_board(&self) {
        self.board(|b| assert!(!b.received_lines.iter().any(|l| l.contains("M0")), "a stop was sent"));
    }

    /// The rows written since then, in their order.
    fn rows_since(&self, since: usize) -> Vec<u8> {
        let mut rows: Vec<u8> = self.pen_path(since).iter().map(|p| ((p.1 + 0.5) / 10.0) as u8 - 1).collect();
        rows.dedup();
        rows
    }
}

fn change(pen: u8, name: &str, more: usize) -> PenChange {
    PenChange { pen, name: name.to_owned(), more }
}

#[test]
fn a_sheet_stops_for_every_pen_and_goes_on_when_it_is_in() {
    let s = Studio::ready("pens", "demo");
    let since = s.trace_len();
    s.write(&rows()).expect("drawing");
    let begun = s.job();
    assert_eq!((begun.strokes, begun.change), (sheet().len(), None));
    for (n, want) in [change(2, "blue", 1), change(3, "", 0)].into_iter().enumerate() {
        assert_eq!(s.asked(), want);
        let there = s.job();
        assert_eq!((there.drawn, there.strokes), ((n + 1) * IN_A_ROW, sheet().len()));
        assert!(there.sent < there.total, "the bar is not full before the end");
        // nothing moves, and the clock of the job stands
        let before = (s.trace_len(), s.board(|b| b.received_lines.len()));
        std::thread::sleep(Duration::from_millis(300));
        assert_eq!((s.trace_len(), s.board(|b| b.received_lines.len())), before);
        assert_eq!(s.job().elapsed, there.elapsed);
        assert_eq!(s.rows_since(since), (1..=n as u8 + 1).collect::<Vec<_>>());
        s.p.resume().expect("resumed");
        assert_eq!(s.job().change, None);
    }
    let done = s.finish();
    assert_eq!((done.state, done.drawn, done.sent, done.change), ("done", sheet().len(), done.total, None));
    assert_eq!(s.rows_since(since), [1, 2, 3]);
    assert!(s.p.unfinished_sheet().is_none());
    s.never_stopped_by_the_board();
}

#[test]
fn what_is_sent_at_a_change_is_only_the_way_to_the_zero() {
    let s = Studio::ready("sent", "mock");
    s.write(&rows()).expect("drawing");
    s.asked();
    let sent = s.board(|b| b.received_lines.len());
    s.board(|b| assert_eq!(b.received_lines[sent - 4..], ["G1Z0F500", "G4P0.2", "G0X0Y0", "G4P0.01"]));
    s.p.resume().expect("resumed");
    s.asked();
    // the new pen is raised before it travels, however long it is
    s.board(|b| assert_eq!(b.received_lines[sent..sent + 6], ["G21", "G90", "G94", "G17", "G54", "G1Z0F500"]));
}

#[test]
fn one_pen_is_written_as_ever() {
    let lines = |name: &str, draw: &dyn Fn(&Plotter)| {
        let s = Studio::new(name);
        s.plug("mock"); // the motors are not held: nobody has to reach for the pen
        s.p.command(Command::Zero).expect("zero");
        draw(&s.p);
        assert_eq!(s.finish().state, "done");
        s.board(|b| b.received_lines.clone())
    };
    let plain = lines("plain", &|p| p.draw_sheet(&sheet(), W, H, "1").expect("drawing"));
    let ones = SheetPens::new(vec![1; sheet().len()], vec!["black".to_owned()]);
    assert_eq!(lines("ones", &|p| p.draw_sheet_with_pens(&sheet(), &ones, W, H, "1").expect("drawing")), plain);
    let program = make_program(&sheet(), W, H, &MachineProfile::default(), Order::Best).expect("a program");
    assert!(plain.ends_with(&clean_lines(program.gcode())));
}

#[test]
fn the_height_of_the_new_pen_can_be_corrected_while_it_waits() {
    let s = Studio::ready("height", "mock");
    s.write(&rows()).expect("drawing");
    s.asked();
    let down = s.p.profile().pen.z_down;
    s.p.command(Command::Jog { dx: 0.0, dy: 0.0, dz: 0.5 }).expect("a small step");
    s.p.command(Command::PenProbe { mechanism: PenMechanism::Z, value: down + 0.5 }).expect("lower");
    s.p.update_profile(&json!({ "pen": { "z_down": down + 0.5 } })).expect("changed");
    s.p.command(Command::PenUp).expect("up");
    let since = s.trace_len();
    s.p.resume().expect("resumed");
    s.asked();
    s.board(|b| {
        let deepest = b.trace[since..].iter().map(|t| t.2).fold(f64::MIN, f64::max);
        assert!((deepest - down - 0.5).abs() < 1e-9, "the new height is used");
    });
    assert_eq!(s.rows_since(since), [2]);
}

#[test]
fn a_change_needs_motors_that_hold_the_carriage() {
    let s = Studio::new("motors");
    s.plug("mock");
    s.p.command(Command::Zero).expect("zero");
    assert_eq!(s.refused(s.write(&rows())), "motors");
    assert!(!s.p.drawing() && s.p.unfinished_sheet().is_none());
    s.p.command(Command::KeepMotorsOn).expect("held");
    s.write(&rows()).expect("drawing");
    s.asked();
    s.p.command(Command::FreeMotors).expect("by hand");
    assert_eq!(s.refused(s.p.resume()), "motors"); // one more change is to come
    assert_eq!(s.job().change, Some(change(2, "blue", 1)));
    s.p.command(Command::KeepMotorsOn).expect("held");
    s.p.resume().expect("resumed");
    assert_eq!(s.asked().pen, 3);
}

// ---- every way a stop may end ----------------------------------------------------------------------------------- //

/// The sheet that was left asks for this pen before it writes another stroke, and then only the rest is written.
fn goes_on(s: &Studio, pen: u8, first: usize) {
    let left = s.p.unfinished_sheet().expect("offered");
    assert_eq!((left.drawn, left.strokes), (first, sheet().len()));
    let since = s.trace_len();
    s.p.continue_sheet(first).expect("going on");
    let asked = s.asked();
    assert_eq!((asked.pen, asked.more), (pen, usize::from(3 - pen)));
    assert!(s.pen_path(since).is_empty(), "nothing is written before the pen is in");
    assert_eq!((s.job().drawn, s.job().strokes), (first, sheet().len()));
    while s.p.drawing() {
        s.p.resume().expect("resumed");
        wait_until(|| s.job().state != "running");
    }
    assert_eq!(s.finish().state, "done");
    assert_eq!(s.rows_since(since), (pen..=3).collect::<Vec<_>>());
    s.never_stopped_by_the_board();
}

#[test]
fn a_sheet_cancelled_at_a_change_asks_for_the_same_pen_later() {
    let s = Studio::ready("cancel", "mock");
    s.write(&rows()).expect("drawing");
    s.asked();
    let since = s.trace_len();
    s.p.cancel();
    assert_eq!(s.finish().state, "cancelled");
    assert!(s.pen_path(since).is_empty());
    s.board(|b| assert!(b.trace[since..].iter().all(|t| (t.0, t.1) == (0.0, 0.0)), "it stays at the zero"));
    goes_on(&s, 2, IN_A_ROW);
}

#[test]
fn nothing_moves_after_a_stop_at_a_change() {
    let s = Studio::ready("stop", "demo");
    s.write(&rows()).expect("drawing");
    s.asked();
    let since = s.trace_len();
    s.p.emergency_stop().expect("stopped");
    assert_eq!(s.finish().state, "stopped");
    s.p.resume().expect("nothing to go on with");
    std::thread::sleep(Duration::from_millis(300));
    assert_eq!(s.trace_len(), since);
    let first = s.p.unfinished_sheet().expect("offered").drawn;
    assert_eq!(s.refused(s.p.continue_sheet(first)), "stopped");
    s.p.command(Command::Unlock).expect("unlocked");
    assert_eq!(s.refused(s.p.continue_sheet(first)), "origin");
    s.p.command(Command::Zero).expect("zero");
    goes_on(&s, 2, IN_A_ROW);
}

#[test]
fn a_link_lost_at_a_change_keeps_the_sheet_and_its_pen() {
    let s = Studio::ready("lost", "mock");
    s.write(&rows()).expect("drawing");
    s.asked();
    s.p.device.lock().controller.as_ref().expect("connected").close();
    let failed = s.finish();
    assert_eq!((failed.state, failed.change), ("failed", None));
    assert!(failed.error.is_some_and(|e| e.contains("connection was lost")));
    s.plug("mock");
    s.p.command(Command::KeepMotorsOn).expect("held");
    s.p.command(Command::Zero).expect("zero");
    goes_on(&s, 2, IN_A_ROW);
}

#[test]
fn a_program_that_vanished_at_a_change_asks_for_the_right_pen_when_it_is_back() {
    let s = Studio::ready("vanished", "mock");
    s.as_real();
    s.write(&rows()).expect("drawing");
    s.asked();
    s.p.resume().expect("resumed");
    s.asked();
    // what lies on the disk now is all that is left of it
    let kept = ["unfinished.json", "unfinished.count"].map(|name| std::fs::read(s.home.join(name)).expect("written"));
    let next = Studio::new("back");
    for (name, bytes) in ["unfinished.json", "unfinished.count"].iter().zip(kept) {
        std::fs::write(next.home.join(name), bytes).expect("a file");
    }
    let next = next.begun_again();
    next.plug("mock");
    next.p.command(Command::KeepMotorsOn).expect("held");
    next.p.command(Command::Zero).expect("zero");
    goes_on(&next, 3, 2 * IN_A_ROW);
}

#[test]
fn closing_the_program_at_a_change_ends_the_sheet_in_order() {
    let s = Studio::ready("closed", "mock");
    s.as_real();
    s.write(&rows()).expect("drawing");
    s.asked();
    s.p.close(Duration::from_secs(10));
    assert_eq!(s.job().state, "cancelled");
    assert_eq!(std::fs::read_to_string(s.home.join("unfinished.count")).expect("a count"), IN_A_ROW.to_string());
}

#[test]
fn a_sheet_left_in_the_middle_of_a_pen_asks_for_that_pen() {
    let s = Studio::ready("middle", "demo");
    s.write(&rows()).expect("drawing");
    s.asked();
    s.p.resume().expect("resumed");
    wait_until(|| s.job().drawn >= IN_A_ROW + 3);
    s.p.cancel();
    assert_eq!(s.finish().state, "cancelled");
    let first = s.p.unfinished_sheet().expect("offered").drawn;
    assert!((IN_A_ROW + 3..2 * IN_A_ROW).contains(&first), "{first}");
    goes_on(&s, 2, first);
}

#[test]
fn a_waiting_sheet_gets_ninety_minutes_like_a_paused_one() {
    let s = Studio::ready("sleep", "mock");
    s.write(&rows()).expect("drawing");
    s.asked();
    let minutes = |n: u64| Instant::now() + Duration::from_secs(n * 60);
    assert!(!s.p.sleep_if_idle(minutes(80)));
    assert_eq!(s.job().state, "paused");
    let since = s.trace_len();
    assert!(s.p.sleep_if_idle(minutes(91)));
    assert_eq!((s.job().state, s.p.status().motors, s.trace_len()), ("stopped", "asleep", since));
    assert_eq!(s.p.unfinished_sheet().map(|left| left.drawn), Some(IN_A_ROW));
}

// ---- a pause of the person's, and the sheets after ----------------------------------------------------------------- //

#[test]
fn a_pause_inside_a_pen_asks_for_nothing() {
    let s = Studio::ready("inside", "demo");
    s.write(&rows()).expect("drawing");
    wait_until(|| s.job().drawn >= 3);
    s.p.pause();
    wait_until(|| s.job().state == "paused");
    let paused = s.job();
    assert!(paused.drawn < IN_A_ROW && paused.change.is_none() && paused.strokes == sheet().len(), "{paused:?}");
    s.p.resume().expect("resumed");
    assert_eq!(s.asked(), change(2, "blue", 1));
    assert_eq!(s.job().drawn, IN_A_ROW);
}

#[test]
fn a_pause_after_the_last_stroke_of_a_pen_does_not_swallow_the_change() {
    let s = Studio::ready("border", "demo");
    s.board(|b| b.speed = Some(10.0));
    // so long that the pause comes in the middle of it: then it is finished, and the way to the zero is not sent
    let waves = |y: f64| (10..110).map(|x| Point::new(f64::from(x), y + f64::from(x % 2) * 3.0)).collect::<Stroke>();
    let since = s.trace_len();
    let pens = SheetPens::new(vec![1, 2], Vec::new());
    s.p.draw_sheet_with_pens(&[waves(20.0), waves(30.0)], &pens, W, H, "1").expect("drawing");
    wait_until(|| s.job().sent > 20);
    s.p.pause();
    wait_until(|| s.job().state == "paused");
    assert_eq!((s.job().drawn, s.job().change), (1, None));
    s.p.resume().expect("resumed");
    assert_eq!(s.asked(), change(2, "", 0));
    assert_eq!(s.rows_since(since), [1]);
    s.p.resume().expect("resumed");
    assert_eq!(s.finish().state, "done");
    assert_eq!(s.rows_since(since), [1, 2]);
}

#[test]
fn the_next_sheet_begins_with_the_pen_in_the_holder() {
    let s = Studio::ready("sheets", "mock");
    let all = |s: &Studio| {
        let mut asked = Vec::new();
        while s.p.drawing() {
            wait_until(|| s.job().state != "running");
            if s.job().state == "paused" {
                asked.push(s.asked().pen);
                s.p.resume().expect("resumed");
            }
        }
        assert_eq!(s.finish().state, "done");
        asked
    };
    s.write(&rows()).expect("drawing");
    assert_eq!(all(&s), [2, 3]);
    let since = s.trace_len();
    s.write(&rows()).expect("drawing");
    assert_eq!(all(&s), [1, 2], "pen 3 is still there");
    assert_eq!(s.rows_since(since), [3, 1, 2]);
    // a sheet for one pen only, and not the one in the holder
    s.p.draw_sheet(&sheet(), W, H, "3").expect("drawing");
    assert_eq!(all(&s), [1]);
    s.p.draw_sheet(&sheet(), W, H, "4").expect("drawing");
    assert!(all(&s).is_empty());
}

#[test]
fn a_part_of_a_sheet_asks_only_for_the_pens_it_needs() {
    let s = Studio::ready("part", "mock");
    let (all, pens) = (sheet(), rows());
    let below: Vec<usize> = (0..all.len()).filter(|&n| all[n][0].y > 25.0).collect();
    let strokes: Vec<Stroke> = below.iter().map(|&n| all[n].clone()).collect();
    let pens = SheetPens::new(below.iter().map(|&n| pens.of(n)).collect(), Vec::new());
    let since = s.trace_len();
    s.p.draw_sheet_with_pens(&strokes, &pens, W, H, "a part").expect("drawing");
    assert_eq!(s.asked(), change(2, "", 1));
    assert!(s.pen_path(since).is_empty(), "pen 1 writes nothing here");
    s.p.resume().expect("resumed");
    assert_eq!(s.asked(), change(3, "", 0));
    s.p.resume().expect("resumed");
    assert_eq!((s.finish().state, s.rows_since(since)), ("done", vec![2, 3]));
}

#[test]
fn a_pen_that_may_have_been_taken_out_is_asked_for_again() {
    let s = Studio::ready("taken", "mock");
    s.write(&rows()).expect("drawing");
    s.asked();
    s.p.cancel();
    s.finish();
    let since = s.trace_len();
    s.p.draw_sheet(&sheet(), W, H, "2").expect("drawing");
    assert_eq!(s.asked(), change(1, "", 0));
    assert!(s.pen_path(since).is_empty());
}
