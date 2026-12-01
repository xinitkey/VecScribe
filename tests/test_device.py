"""Streaming, guard, jobs and the buffering bridge, all against the simulator."""

import json
import os
import signal
import socket
import subprocess
import sys
import threading
import time
import urllib.request

import pytest

from vecscribe.bridge import BridgeServer, CONTROLLER_BYTES, LineRelay
from vecscribe.device.guard import NotReadyError, PlotterGuard
from vecscribe.device.grbl import ControllerError, GrblController
from vecscribe.device.job import Job, JobSpec
from vecscribe.device.simulator import GrblSimulator
from vecscribe.device.transport import TransportError, open_transport, parse_tcp_url
from vecscribe.gcode.check import ProgramReport, UnsafeProgramError, clean_lines
from vecscribe.gcode.program import PROLOGUE, build_program
from vecscribe.plotting import job_part
from vecscribe.profile import ProfileStore

STROKES = [[(10 + i, 10), (10 + i, 20), (12 + i, 22)] for i in range(0, 60, 3)]


def wait_for(cond, timeout=5.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if cond():
            return True
        time.sleep(0.01)
    return False


@pytest.fixture
def machine():
    c = GrblController()
    c.connect("mock")
    yield c
    c.close()


@pytest.fixture
def slow():
    c = GrblController()
    c.connect("demo")
    yield c
    c.close()


@pytest.fixture
def store(tmp_path):
    s = ProfileStore(tmp_path / "p.json")
    s.update({"pen": {"calibrated": True}, "axes": {"calibrated": True}})
    return s


def sim(m) -> GrblSimulator:
    return m.link.transport


def ready_guard(m, store):
    g = PlotterGuard(m, store, simulated=False)
    g.zero()
    return g


def job_of(m, gcode, guard, **kw):
    return Job(m, JobSpec(job_part(gcode, ProgramReport(), guard.profile), guard.give_up_lines, **kw))


def rest(job, profile):
    """The lines a paused job has not run, as a program."""
    at = job.position
    gcode = "\n".join([*PROLOGUE, "G1Z0F500", *clean_lines(at.part.gcode)[at.lines:]])
    return job_part(gcode, ProgramReport(), profile)


def run_job(m, gcode, guard, **kw):
    job = job_of(m, gcode, guard, **kw).start()
    job.join(30)
    assert not job.running
    return job.status()


# ---- transport ----------------------------------------------------------------- #
def test_tcp_urls():
    assert parse_tcp_url("socket://100.64.0.1:7000") == ("100.64.0.1", 7000)
    assert parse_tcp_url("tcp://pc:99") == ("pc", 99)
    for bad in ("socket://host", "socket://:7000", "socket://h:notaport"):
        with pytest.raises(TransportError):
            parse_tcp_url(bad)


def test_open_failures_have_a_reason():
    with pytest.raises(TransportError, match="cannot open"):
        open_transport("socket://127.0.0.1:1")
    with pytest.raises(TransportError, match="cannot open"):
        open_transport("/dev/does-not-exist")
    with pytest.raises(ControllerError, match="cannot open"):
        GrblController().connect("/dev/does-not-exist")


# ---- protocol ------------------------------------------------------------------- #
def test_simulator_matches_the_real_board_on_crlf():
    """Measured on the plotter: LF earns one ok, CRLF earns two."""
    s = GrblSimulator()
    s.write(b"$G\r\n")
    assert s.read().count(b"ok") == 2
    s.write(b"$G\n")
    assert s.read().count(b"ok") == 1


def test_every_line_is_sent_with_lf_only(machine):
    sent = []
    original = sim(machine).write
    sim(machine).write = lambda data: (sent.append(data), original(data))[1]
    machine.run("G90")
    assert b"G90\n" in sent and not any(b"\r" in d for d in sent)


def test_connect_reads_the_controller_and_moves_nothing(machine):
    assert machine.version.startswith("1.3a")
    assert machine.settings[130] == 300 and machine.offsets["G54"][1] == -397.3
    assert machine.state["wpos"][1] == 397.3
    assert sim(machine).received_lines == [")$", "$I", "$$", "$#"] and not sim(machine).trace
    assert machine.last_message == ""


def test_connect_fails_with_a_reason_when_nobody_answers(monkeypatch):
    monkeypatch.setattr(GrblController, "CONNECT_TIMEOUT", 0.6)
    monkeypatch.setattr(GrblSimulator, "read", lambda self, size=4096: time.sleep(0.01) or b"")
    c = GrblController()
    with pytest.raises(ControllerError, match="does not answer"):
        c.connect("mock")
    assert not c.connected


def test_streaming_never_overflows_the_receive_buffer(machine):
    gcode = "G21\nG90\nG1F1000\n" + "\n".join(f"X{i % 100}.25Y{i % 90}.5" for i in range(3000))
    res = machine.stream(gcode)
    assert res.error is None and res.sent == res.total == 3003
    assert sim(machine).lost_bytes == 0
    assert 60 < sim(machine).max_rx_used <= machine.rx_budget


def test_abandoned_commands_do_not_shift_the_acks(machine):
    for _ in range(10):
        machine._post("G90")               # nobody waits for these oks
    sim(machine).fail_on["G4P9"] = "error:3"
    res = machine.stream("G21\nG90\nG4P9\nG1X1F100")
    assert "line 3: G4P9" in res.error     # the right line is blamed
    assert res.sent == 2


def test_an_error_stops_the_stream(machine):
    sim(machine).fail_on["X50Y50"] = "error:33"
    body = "\n".join(["G21", "G90", "G1F900"] + [f"X{i}Y{i}" for i in range(100)])
    res = machine.stream(body)
    assert res.error.startswith("error:33 (invalid motion target) (line 54")
    # nothing beyond what was already in the 127-byte buffer may run
    assert len(sim(machine).received_lines) < 54 + 20


def test_alarm_stops_the_stream(machine):
    sim(machine).fail_on["X5Y5"] = "ALARM:1"
    assert "hard limit" in machine.stream("G21\nG90\nG1F900\nX5Y5\nX6Y6").error


def test_lost_link_is_reported(machine, monkeypatch):
    monkeypatch.setattr(machine, "LINK_TIMEOUT", 0.5)
    sim(machine).silent = True
    assert "no data from the plotter" in machine.stream("G21\nG90").error


def test_lost_ack_is_reported_not_guessed(machine, monkeypatch):
    monkeypatch.setattr(machine, "STALL_TIMEOUT", 0.5)
    monkeypatch.setattr(machine, "POLL_INTERVAL", 0.1)
    sim(machine).fail_on["G90"] = "[MSG:swallowed]"
    assert "did not acknowledge" in machine.stream("G21\nG90").error


def test_over_long_line_is_refused(machine):
    assert "too long" in machine.stream("G1X" + "1" * 200).error


def test_disconnect_mid_stream_fails_the_stream(slow):
    out = {}
    t = threading.Thread(target=lambda: out.update(res=slow.stream(
        "G21\nG90\nG1F60\n" + "\n".join(f"X{i}" for i in range(50)))))
    t.start()
    time.sleep(0.5)
    slow.link._lost("unplugged")
    t.join(5)
    assert "unplugged" in out["res"].error and not slow.connected


# ---- guard ------------------------------------------------------------------------ #
def test_guard_wants_calibration_then_zero(machine, tmp_path):
    store = ProfileStore(tmp_path / "fresh.json")
    g = PlotterGuard(machine, store, simulated=False)
    gcode = build_program(STROKES, store.get())
    for code, fix in [("pen", lambda: store.update({"pen": {"calibrated": True}})),
                      ("axes", lambda: store.update({"axes": {"calibrated": True}})),
                      ("origin", g.zero)]:
        with pytest.raises(NotReadyError) as e:
            g.authorize(gcode)
        assert e.value.code == code
        fix()
    assert g.authorize(gcode).strokes == len(STROKES)


def test_guard_remembers_the_original_g54(machine, store):
    g = ready_guard(machine, store)
    assert store.get().original_g54 == [0.0, -397.3, 0.0]
    assert sim(machine).g54[:2] == [0.0, 0.0]
    g.restore_g54()
    assert sim(machine).g54 == [0.0, -397.3, 0.0]
    assert not g.origin_set
    # a second session must not overwrite it with our own zero
    g.zero()
    PlotterGuard(machine, store, simulated=False)
    assert store.get().original_g54 == [0.0, -397.3, 0.0]


def test_pen_height_is_relative_to_the_parked_pen_and_forgotten_on_restart(machine, store):
    """The spring lifts the pen without power, so the height is never kept in flash."""
    g = PlotterGuard(machine, store, simulated=False)
    with pytest.raises(NotReadyError) as e:
        g.pen(True)             # where would that press it?
    assert e.value.code == "height"
    g.jog(0, 0, 2)              # the controller now thinks Z=2 ...
    store.update({"pen": {"z_up": 0.5, "z_down": 3.0}})
    g.zero()                    # ... but this height is "up"
    assert sim(machine).g54[2] == 0.0 and machine.state["wpos"][2] == 0.5
    g.pen(True)
    assert sim(machine).mpos[2] == pytest.approx(2 + 2.5)
    g.pen(False)
    assert sim(machine).mpos[2] == pytest.approx(2.0)
    sim(machine).power_cycle()
    assert wait_for(lambda: not g.height_known)
    assert sim(machine).g92 == [0.0, 0.0, 0.0]


def test_calibration_height_zero(machine, store):
    g = PlotterGuard(machine, store, simulated=False)
    g.jog(0, 0, 2)
    g.zero_z()
    assert g.height_known and not g.origin_set
    assert machine.state["wpos"][2] == 0.0 and sim(machine).g54[2] == 0.0


def test_the_raised_pen_keeps_the_profile_true(machine, store):
    store.update({"pen": {"z_up": 3.0, "z_down": 6.0}})
    g = PlotterGuard(machine, store, simulated=False)
    g.jog(0, 0, 1.5)
    g.pen_is_up()
    assert g.height_known and not g.origin_set and machine.state["wpos"][2] == 3.0
    g.pen_probe("z", 4.0)                       # looking for the paper, then giving up
    g.axis_test(10, 0)
    assert sim(machine).mpos[2] == pytest.approx(1.5)       # raised before it moved


@pytest.fixture
def lines(machine, monkeypatch):
    """What is sent to the controller from here on."""
    sent, run = [], machine.run
    monkeypatch.setattr(machine, "run", lambda line, **kw: sent.append(line) or run(line, **kw))
    return sent


def test_axis_test_moves_one_axis_slowly(machine, store, lines):
    g = PlotterGuard(machine, store, simulated=False)
    began = g.position()
    g.axis_test(60, 0)
    assert g.position()["x"] - began["x"] == 60 and g.position()["y"] == began["y"]
    g.axis_test(-60, 0)
    g.axis_test(0, -60)
    assert g.position() == {**began, "y": began["y"] - 60}
    assert lines == ["$J=G21G91X60F1000", "$J=G21G91X-60F1000", "$J=G21G91Y-60F1000"]


@pytest.mark.parametrize("move", [(61, 0), (0, -60.5), (10, 10), (0, 0), (float("nan"), 0), (float("inf"), 0)])
def test_axis_test_is_limited(machine, store, lines, move):
    g = PlotterGuard(machine, store, simulated=False)
    with pytest.raises(NotReadyError):
        g.axis_test(*move)
    assert lines == []


def test_axis_test_never_trusts_an_unknown_height(machine, store, lines):
    PlotterGuard(machine, store, simulated=False).axis_test(10, 0)
    assert lines == ["$J=G21G91X10F1000"]


def test_axis_test_and_position_wait_for_the_move(slow, store):
    g = PlotterGuard(slow, store, simulated=False)
    before = g.position()["x"]
    g.axis_test(20, 0)
    g.axis_test(-5, 0)
    assert g.position()["x"] - before == pytest.approx(15)


def test_a_stop_during_the_axis_test(slow, store):
    g = PlotterGuard(slow, store, simulated=False)
    resets = g.position()["resets"]
    g.axis_test(60, 0)
    slow.emergency_stop()
    for refused in (lambda: g.axis_test(-60, 0), g.position):
        with pytest.raises(NotReadyError) as e:
            refused()
        assert e.value.code == "stopped"
    g.unlock()
    assert g.position()["resets"] > resets      # positions before and after cannot be compared


def test_reset_invalidates_the_zero(machine, store):
    g = ready_guard(machine, store)
    assert g.origin_set
    sim(machine).power_cycle()
    assert wait_for(lambda: not g.origin_set)
    with pytest.raises(NotReadyError, match="zero"):
        g.go_to_origin()       # with a stale G54 this would crash the carriage


def test_guard_refuses_unsafe_programs(machine, store):
    g = ready_guard(machine, store)
    with pytest.raises(UnsafeProgramError):
        g.authorize("G21\nG90\nG1Z0F500\nG0X400Y0")


def test_guard_refuses_a_carriage_outside_the_area(machine, store):
    g = ready_guard(machine, store)
    g.jog(-30, 10, 0)
    with pytest.raises(NotReadyError) as e:
        g.require_ready()
    assert e.value.code == "position"


@pytest.mark.parametrize("jog", [(51, 0, 0), (0, -51, 0), (0, 0, 2.5)])
def test_jog_steps_are_limited(machine, store, jog):
    with pytest.raises(NotReadyError):
        PlotterGuard(machine, store, False).jog(*jog)


def test_z_jog_stays_within_the_limit(machine, store):
    g = ready_guard(machine, store)
    for _ in range(5):
        g.jog(0, 0, 2)
        assert wait_for(lambda: machine.state["mpos"] == sim(machine).mpos)
    with pytest.raises(NotReadyError):
        g.jog(0, 0, 1)
    g.jog(0, 0, -1)     # the way back is always open


def test_pen_probe_limits(machine, store):
    g = PlotterGuard(machine, store, False)
    g.pen_probe("z", 3.5)
    assert sim(machine).mpos[2] == 3.5
    g.pen_probe("spindle", 20)
    assert sim(machine).s == 20
    for mechanism, value in (("z", 10.5), ("z", -11), ("spindle", 26), ("spindle", -1)):
        with pytest.raises(NotReadyError):
            g.pen_probe(mechanism, value)


def test_zero_waits_for_the_jog_to_finish(slow, store):
    """G-code is locked while jogging; the zero must not be set mid-move either."""
    g = PlotterGuard(slow, store, simulated=False)
    g.jog(50, 0, 0)
    g.zero()
    assert sim(slow).mpos[0] == 50 and sim(slow).g54[0] == 50 and g.origin_set


def test_alarm_blocks_movement_until_unlocked(machine, store):
    g = ready_guard(machine, store)
    sim(machine)._alarm = True
    assert not machine.wait_idle(0.2)
    for action in (lambda: g.jog(1, 0, 0), lambda: g.pen(True), g.zero, g.go_to_origin):
        with pytest.raises(NotReadyError) as e:
            action()
        assert e.value.code == "alarm"
    g.unlock()
    assert machine.wait_idle(2)
    g.zero()
    g.pen(True)


def test_frame_traces_the_sheet_with_the_pen_up(machine, store):
    g = ready_guard(machine, store)
    report = g.authorize(g.frame_program(165, 205))
    assert report.strokes == 0 and report.travel_mm == pytest.approx(2 * (165 + 205))


# ---- jobs --------------------------------------------------------------------------- #
def test_job_runs_to_the_end_and_returns_home(machine, store):
    g = ready_guard(machine, store)
    st = run_job(machine, build_program(STROKES, store.get()), g)
    assert st.state == "done" and st.sent == st.total > 0
    assert sim(machine).mpos == [0.0, 0.0, 0.0]


def test_a_pause_ends_the_stroke_lifts_the_pen_and_frees_the_plotter(slow, store):
    g = ready_guard(slow, store)
    gcode = build_program(STROKES, store.get())
    job = job_of(slow, gcode, g).start()
    assert wait_for(lambda: job.status().sent > 20)
    job.pause()
    assert job.status().state in ("pausing", "paused")
    assert wait_for(lambda: job.paused)
    st, where = job.status(), list(sim(slow).mpos)
    assert slow.state["state"] == "Idle" and where[2] == 0.0 and 0 < st.drawn < st.strokes == len(STROKES)
    assert tuple(where[:2]) == STROKES[st.drawn - 1][-1]        # at the end of a stroke
    time.sleep(0.5)
    assert sim(slow).mpos == where and job.status().elapsed == st.elapsed
    g.pen(True)                                                 # an idle controller takes commands
    g.pen(False)
    g.jog(5, 5, 0)
    g.require_still()
    job.resume(rest(job, store.get()))
    job.join(30)
    st = job.status()
    assert st.state == "done" and st.drawn == st.strokes == len(STROKES) and st.sent == st.total
    assert sim(slow).mpos == [0.0, 0.0, 0.0]


def test_a_pause_at_any_moment_loses_and_repeats_nothing(slow, store):
    """The pen passes every point of every stroke exactly once, in order."""
    g = ready_guard(slow, store)
    gcode = build_program(STROKES, store.get())
    job = job_of(slow, gcode, g).start()
    pauses = 0
    while job.running and pauses < 12:
        time.sleep(0.07 * (pauses % 4))
        job.pause()
        if not wait_for(lambda: job.paused or not job.running):
            break
        if job.paused:
            pauses += 1
            job.resume(rest(job, store.get()))
    job.join(30)
    assert pauses >= 6 and job.status().state == "done" and job.status().drawn == len(STROKES)
    pen = [(x, y) for x, y, z, _ in sim(slow).trace if z > 0]
    path = [p for n, p in enumerate(pen) if not n or pen[n - 1] != p]
    assert path == [tuple(float(v) for v in p) for s in STROKES for p in s]


def test_a_paused_job_ends_when_the_connection_is_lost(slow, store):
    g = ready_guard(slow, store)
    job = job_of(slow, build_program(STROKES, store.get()), g).start()
    assert wait_for(lambda: job.status().sent > 10)
    job.pause()
    assert wait_for(lambda: job.paused)
    slow.close()
    job.join(10)
    assert job.status().state == "failed" and "connection" in job.status().error


def test_giving_up_without_a_zero_only_lifts_the_pen(machine, store):
    g = ready_guard(machine, store)
    assert "G0X0Y0" in g.give_up_lines()
    g.forget_origin()
    assert g.give_up_lines() == ["G90", "G1Z0F500", "G4P0.2"]
    g.unlock()
    assert g.give_up_lines() == []      # not even the height is known


def test_a_job_can_be_held_on_the_spot(slow, store):
    g = ready_guard(slow, store)
    job = job_of(slow, build_program(STROKES, store.get()), g, hold=True).start()
    assert wait_for(lambda: job.status().sent > 20)
    job.pause()
    assert wait_for(lambda: slow.state.get("state") == "Hold")
    time.sleep(0.3)
    frozen = list(sim(slow).mpos)
    time.sleep(0.5)
    assert sim(slow).mpos == frozen and job.status().state == "held" and not job.paused
    job.let_go()
    job.join(30)
    assert job.status().state == "done"


def test_a_cancel_right_after_a_hold_does_not_wait_for_a_report_of_it(slow, store):
    """The plotter is asked for its state now and then; the last answer may be older than the hold."""
    g = ready_guard(slow, store)
    job = job_of(slow, build_program(STROKES * 3, store.get()), g, hold=True).start()
    assert wait_for(lambda: job.status().sent > 20)
    slow._stop_polling.set()
    time.sleep(0.2)
    slow.state["state"] = "Run"
    job.pause()
    job.cancel()
    began = time.monotonic()
    job.join(20)
    assert job.status().state == "cancelled" and not job.status().warning and time.monotonic() - began < 8
    assert sim(slow).received_lines[-2:] == ["M5", "G4P0.01"]


@pytest.mark.parametrize("paused", ["", "paused", "held"])
def test_cancel_lifts_the_pen_and_goes_home(slow, store, paused):
    g = ready_guard(slow, store)
    job = job_of(slow, build_program(STROKES * 3, store.get()), g, hold=paused == "held").start()
    assert wait_for(lambda: job.status().sent > 20)
    if paused:
        job.pause()
        assert wait_for(lambda: job.status().state == paused)
        time.sleep(0.3)
    job.cancel()
    job.join(30)
    st = job.status()
    assert st.state == "cancelled" and st.sent < st.total and not st.warning
    assert sim(slow).mpos == [0.0, 0.0, 0.0]
    assert sim(slow).received_lines[-6:] == ["G90", "G1Z0F500", "G4P0.2", "G0X0Y0", "M5", "G4P0.01"]


def test_failed_job_lifts_the_pen_too(machine, store):
    g = ready_guard(machine, store)
    sim(machine).fail_on["X22Y20"] = "error:33"
    sim(machine).fail_on["X12Y22"] = "error:33"
    st = run_job(machine, build_program(STROKES, store.get()), g)
    assert st.state == "failed" and "error:33" in st.error and not st.warning
    assert sim(machine).mpos == [0.0, 0.0, 0.0]


def test_job_in_alarm_warns_that_the_pen_may_be_down(machine, store):
    g = ready_guard(machine, store)
    sim(machine).fail_on["X12Y22"] = "ALARM:1"
    st = run_job(machine, build_program(STROKES, store.get()), g)
    assert st.state == "failed" and "pen may still be down" in st.warning


# ---- emergency stop ------------------------------------------------------------------- #
@pytest.mark.parametrize("when", ["running", "pausing", "paused", "held", "cancelling", "dwelling"])
def test_nothing_is_sent_after_an_emergency_stop(slow, store, when):
    g = ready_guard(slow, store)
    if when == "dwelling":      # standing still: the controller does not raise an alarm
        gcode = "G21\nG90\nG1Z0F500\n" + "G4P9\n" * 5 + "G0X9Y9\nG1Z0F500\n"
    else:
        gcode = build_program(STROKES * 3, store.get())
    job = job_of(slow, gcode, g, hold=when == "held").start()
    assert wait_for(lambda: job.status().sent > (3 if when == "dwelling" else 20))
    if when in ("pausing", "paused", "held"):
        job.pause()
    if when == "paused":
        assert wait_for(lambda: job.paused)
    if when == "cancelling":
        job.cancel()
    s = sim(slow)
    job.stop()
    time.sleep(0.1)
    lines, where = list(s.received_lines), list(s.mpos)
    job.join(15)
    time.sleep(0.5)
    assert job.status().state == "stopped"
    assert s.received_lines == lines and s.mpos == where
    with pytest.raises(NotReadyError) as e:
        g.jog(1, 0, 0)
    assert e.value.code == "stopped"
    assert not g.readiness()["origin"]
    g.unlock()
    assert wait_for(lambda: slow.wait_idle(1))
    g.jog(1, 0, 0)


def test_the_zero_is_gone_the_moment_of_the_stop(machine, store, monkeypatch):
    g = ready_guard(machine, store)
    monkeypatch.setattr(machine, "_on_line", lambda line: None)         # the board has not answered yet
    machine.link._on_line = lambda line: None
    machine.emergency_stop()
    assert not g.origin_set and not g.readiness()["origin"]


def test_a_line_racing_with_the_stop_is_refused(machine):
    machine.emergency_stop()
    with pytest.raises(ControllerError, match="unlock"):
        machine.run("G0X0Y0")
    assert "G0X0Y0" not in sim(machine).received_lines


# ---- motors: on while connected, off afterwards ---------------------------------------------- #
def test_motors_are_held_until_let_go(machine, store):
    g = PlotterGuard(machine, store, simulated=False)
    assert g.status()["motors"] == "released"
    machine.run("G1X1F1000")
    assert not sim(machine).motors_on
    g.keep_motors_on()
    assert sim(machine).settings[1] == "255" and g.status()["motors"] == "held"
    assert store.get().hold_motors and store.get().original_idle_delay == 25
    machine.run("G1X2F1000")
    assert sim(machine).motors_on
    where = list(sim(machine).mpos)
    assert g.let_go() and not g.holding
    assert sim(machine).settings[1] == "25" and not sim(machine).motors_on and sim(machine).mpos == where


def test_the_setting_alone_does_not_switch_the_motors_off(machine):
    machine.run("$1=255")
    machine.run("G1X1F1000")
    machine.run("$1=25")
    time.sleep(0.7)
    assert sim(machine).motors_on         # why let_go restarts the controller


@pytest.mark.parametrize("prepare", [
    lambda m: m.emergency_stop(), lambda m: m.hold(),
    lambda m: m.run("$J=G91X50F500"), lambda m: (m.run("$J=G91X50F500"), m.hold()),
    lambda m: (m.run("G1X50F500"), m.emergency_stop())])
def test_motors_are_let_go_in_any_state(slow, store, prepare):
    g = PlotterGuard(slow, store, simulated=False)
    g.keep_motors_on()
    prepare(slow)
    began = time.monotonic()
    assert g.let_go() and time.monotonic() - began < 4.5         # Windows gives five seconds
    assert sim(slow).settings[1] == "25" and not sim(slow).motors_on


def test_nothing_is_let_go_that_was_not_held(machine, store, lines):
    g = PlotterGuard(machine, store, simulated=False)
    resets = machine.reset_count
    assert g.let_go() and not lines and machine.reset_count == resets


def test_letting_go_of_a_silent_plotter_fails_soon(machine, store):
    g = PlotterGuard(machine, store, simulated=False)
    g.keep_motors_on()
    sim(machine).silent = True
    began = time.monotonic()
    assert not g.let_go() and g.holding and time.monotonic() - began < 5


def board(store, machine, delay, hold, original):
    machine.run(f"$1={delay}")
    machine.run("$$")
    store.update({"hold_motors": hold, "original_idle_delay": original})
    g = PlotterGuard(machine, store, simulated=False)
    g.hold_motors()
    return g.motors, sim(machine).settings[1], store.get().hold_motors


def test_connecting_holds_the_motors_if_that_was_chosen(machine, store):
    assert board(store, machine, 25, True, 25) == ("held", "255", True)
    assert board(store, machine, 25, False, 25) == ("released", "25", False)
    # written for good by an earlier version, which had noted what was there before
    assert board(store, machine, 255, False, 25) == ("held", "255", True)
    # somebody else wanted it so
    assert board(store, machine, 255, False, 255) == ("always", "255", False)


def test_connecting_does_not_wait_for_a_held_controller(slow, store):
    store.update({"hold_motors": True})
    slow.run("$J=G91X50F500")
    slow.hold()
    assert wait_for(lambda: slow.state.get("state") == "Hold")
    g = PlotterGuard(slow, store, simulated=False)
    began = time.monotonic()
    g.hold_motors()
    assert time.monotonic() - began < 0.5 and g.motors == "released"


def test_always_on_motors_can_be_let_go_from_now_on(machine, store):
    machine.run("$1=255")
    machine.run("$$")
    g = PlotterGuard(machine, store, simulated=False)
    assert g.motors == "always" and g.let_go() and sim(machine).settings[1] == "255"
    g.keep_motors_on()
    assert g.motors == "held" and g.let_go() and sim(machine).settings[1] == "25"


def test_motors_need_not_be_held(machine, store):
    g = PlotterGuard(machine, store, simulated=False)
    g.keep_motors_on()
    g.free_motors()
    assert sim(machine).settings[1] == "25" and g.motors == "released" and not store.get().hold_motors


def test_the_simulator_does_not_change_the_choice(machine, store):
    g = PlotterGuard(machine, store, simulated=True)
    g.hold_motors()
    g.keep_motors_on()
    assert g.motors == "held" and not store.get().hold_motors


def test_limits_of_a_new_machine_are_taken_from_it(tmp_path):
    c = GrblController()
    c.connect("mock")
    c.settings.update({30: 12.0, 110: 8000.0, 111: 9000.0})
    s = ProfileStore(tmp_path / "new.json")
    PlotterGuard(c, s, simulated=False)
    assert s.get().motion.max_feed == 8000 and s.get().pen.s_max == 12 and s.get().pen.s_down == 12
    s.update({"pen": {"calibrated": True}})
    c.settings[110] = 100.0
    PlotterGuard(c, s, simulated=False)
    assert s.get().motion.max_feed == 8000      # calibrated values are not touched
    c.close()


# ---- bridge --------------------------------------------------------------------------- #
class Relay:
    """LineRelay wired to a simulator, stepped by hand."""

    def __init__(self):
        self.sim = GrblSimulator()
        self.out = bytearray()
        self.relay = LineRelay(self.sim.write, self.out.extend)
        self.relay.client_connected()

    def send(self, data):
        self.relay.on_client_data(data)

    def step(self, n=200):
        for _ in range(n):
            data = self.sim.read()
            if not data:
                return
            self.relay.on_serial_data(data)


def test_bridge_is_transparent_for_plain_clients():
    r = Relay()
    r.send(b"$G\r\nG21\n?")
    r.step()
    assert r.out.count(b"ok\r\n") == 3 and b"[GC:" in r.out and b"<Idle" in r.out


def test_bridge_feeds_the_controller_within_its_buffer():
    r = Relay()
    r.send(b";vecscribe:hello\n")
    assert b"[VECSCRIBE:bridge v=1 rx=8192]" in r.out
    r.out.clear()
    r.send(b"G21\nG90\nG1F900\n" + b"".join(b"X%dY%d\n" % (i, i) for i in range(400)))
    r.step(2000)
    assert r.out.count(b"ok") == 403
    assert r.sim.lost_bytes == 0 and r.sim.max_rx_used <= CONTROLLER_BYTES


def test_bridge_realtime_bytes_jump_the_queue():
    r = Relay()
    r.sim._held = True      # nothing is consumed
    r.send(b"".join(b"G1X%dF900\n" % i for i in range(100)) + b"?")
    assert b"<Hold" in r.sim.read()


def test_bridge_drops_the_queue_after_an_error_until_flushed():
    r = Relay()
    r.send(b";vecscribe:hello\n")
    r.sim.fail_on["X50Y50"] = "error:33"
    r.send(b"G21\nG90\nG1F900\n" + b"".join(b"X%dY%d\n" % (i, i) for i in range(400)))
    r.step(2000)
    assert "X80Y80" not in r.sim.received_lines
    r.out.clear()
    r.send(b"G1Z0F500\n")               # still closed
    r.step()
    assert b"ok" not in r.out
    r.send(b";vecscribe:flush\nG1Z0F500\n")
    r.step()
    assert r.out.index(b"[VECSCRIBE:flushed]") < r.out.index(b"ok")


def test_bridge_lifts_the_pen_when_the_client_vanishes():
    r = Relay()
    r.send(b";vecscribe:hello\n;vecscribe:safe=G90|G1Z0F500\n")
    r.send(b"G21\nG90\nG1Z2F500\n" + b"".join(b"G1X%dF900\n" % i for i in range(300)))
    assert r.relay.client_lost() is True
    r.step(2000)
    assert r.sim.received_lines[-2:] == ["G90", "G1Z0F500"]
    assert r.sim.mpos[2] == 0 and len(r.sim.received_lines) < 40
    r.relay.client_connected()          # ready for the next one
    r.out.clear()
    r.send(b"$G\n")
    r.step()
    assert r.out.count(b"ok") == 1


def test_bridge_leaves_plain_clients_alone_on_disconnect():
    r = Relay()
    r.send(b"G1Z2F500\n")
    r.step()
    assert r.relay.client_lost() is False
    assert r.sim.received_lines == ["G1Z2F500"]


class SimSerial:
    """pyserial look-alike around the simulator."""
    in_waiting = 0

    def __init__(self, speed=None):
        self.sim = GrblSimulator(speed=speed)

    def read(self, size):
        return self.sim.read(4096)

    def write(self, data):
        return self.sim.write(data)


@pytest.fixture
def bridge():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    ser = SimSerial()
    server = BridgeServer(ser, "127.0.0.1", port)
    threading.Thread(target=server.serve_forever, daemon=True).start()
    assert wait_for(lambda: _can_connect(port))
    time.sleep(0.2)
    return f"socket://127.0.0.1:{port}", ser.sim


def _can_connect(port):
    try:
        socket.create_connection(("127.0.0.1", port), 0.5).close()
        return True
    except OSError:
        return False


def test_controller_through_the_bridge(bridge, store):
    url, s = bridge
    c = GrblController()
    c.connect(url)
    assert c.bridge_rx == 8192 and c.rx_budget == 8192
    g = ready_guard(c, store)
    st = run_job(c, build_program(STROKES * 5, store.get()), g,
                 before=lambda: g.arm_bridge(True), after=lambda: g.arm_bridge(False))
    assert st.state == "done" and s.lost_bytes == 0
    # an error closes the bridge's queue; the next commands must still work
    s.fail_on["G1X77F100"] = "error:33"
    with pytest.raises(ControllerError):
        c.run("G1X77F100")
    c.run("G90")
    s.fail_on["X22Y20"] = s.fail_on["X12Y22"] = "error:33"
    st = run_job(c, build_program(STROKES * 5, store.get()), g)
    assert st.state == "failed" and not st.warning and s.mpos == [0.0, 0.0, 0.0]
    c.close()


def test_pauses_through_the_bridge(bridge, store):
    """Lines waiting in the bridge are taken back, so a pause does not draw them first."""
    url, s = bridge
    s.speed = 10.0
    c = GrblController()
    c.connect(url)
    g = ready_guard(c, store)
    gcode = build_program(STROKES * 4, store.get())
    job = job_of(c, gcode, g, before=lambda: g.arm_bridge(True), after=lambda: g.arm_bridge(False)).start()
    pauses = 0
    while job.running and pauses < 5:
        time.sleep(0.5)
        job.pause()
        began = time.monotonic()
        if not wait_for(lambda: job.paused or not job.running, 10) or not job.running:
            break
        assert time.monotonic() - began < 3
        pauses += 1
        at = job.position
        assert s.mpos[2] == 0.0 and at.lines < len(at.part.pen_up)
        job.resume(rest(job, store.get()))
    job.join(60)
    assert pauses >= 3 and job.status().state == "done" and s.lost_bytes == 0
    pen = [(x, y) for x, y, z, _ in s.trace if z > 0]
    path = [p for n, p in enumerate(pen) if not n or pen[n - 1] != p]
    assert path == [tuple(float(v) for v in p) for stroke in STROKES * 4 for p in stroke]
    c.close()


def test_emergency_stop_through_the_bridge(bridge, store):
    url, s = bridge
    c = GrblController()
    c.connect(url)
    g = ready_guard(c, store)
    g.arm_bridge(True)
    c.emergency_stop()
    time.sleep(0.5)
    n = len(s.received_lines)
    c.close()                       # must not run the armed pen-up lines either
    time.sleep(0.5)
    assert len(s.received_lines) == n


def test_second_client_is_told_the_bridge_is_busy(bridge):
    url, _ = bridge
    first, second = GrblController(), GrblController()
    first.connect(url)
    with pytest.raises(ControllerError, match="another client"):
        second.connect(url)
    first.close()
    time.sleep(1.5)
    second.connect(url)
    second.close()


# ---- motors, the whole way --------------------------------------------------------------------- #
@pytest.fixture
def plotter(bridge, tmp_path):
    """A studio and a board that was set up to be held."""
    from vecscribe.studio import Studio
    url, board_ = bridge
    studio = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    studio.profiles.update({"pen": {"calibrated": True}, "axes": {"calibrated": True}, "hold_motors": True})
    yield studio, url, board_
    studio.close(patience=0)


def off(board_):
    return board_.settings[1] == "25" and not board_.motors_on


def test_motors_follow_the_connection(plotter):
    studio, url, board_ = plotter
    assert studio.connect(url)["motors"] == "held" and board_.settings[1] == "255"
    studio.command("zero")
    studio.command("jog", dx=5)
    assert wait_for(lambda: board_.motors_on)
    assert not studio.disconnect()["motors_left_on"] and off(board_)
    time.sleep(0.5)
    assert studio.connect(url)["motors"] == "held" and board_.settings[1] == "255"
    studio.release()
    assert off(board_) and studio.closed


def test_looking_changes_nothing(plotter):
    studio, url, board_ = plotter
    lines_ = len(board_.received_lines)
    studio.connect(url, hold=False)
    studio.disconnect()
    assert board_.settings[1] == "25" and not [ln for ln in board_.received_lines[lines_:] if "=" in ln]


def test_a_lost_plotter_may_have_its_motors_on(plotter):
    studio, url, board_ = plotter
    studio.connect(url)
    studio.controller.link.transport.close()
    assert wait_for(lambda: not studio.status()["connected"])
    assert studio.status()["motors_left_on"]
    time.sleep(0.5)
    studio.connect(url)
    assert not studio.disconnect()["motors_left_on"] and off(board_)


def test_quitting_while_drawing_lifts_the_pen_and_lets_go(plotter):
    studio, url, board_ = plotter
    studio.connect(url)
    studio.command("zero")
    p = studio.program([[(10, 10), (90, 10)], [(10, 20), (90, 20)]], 140, 180)
    studio.draw(p.gcode, "x", 140, 180)
    studio.close()
    assert off(board_) and not studio.drawing
    assert board_.trace[-1][2] == pytest.approx(studio.profiles.get().pen.z_up)


def test_a_closing_window_stops_at_once(plotter):
    studio, url, board_ = plotter
    board_.speed = 1.0
    studio.connect(url)
    studio.command("zero")
    p = studio.program([[(10, 10 + i), (130, 10 + i)] for i in range(30)], 140, 180)
    studio.draw(p.gcode, "x", 140, 180)
    assert wait_for(lambda: board_.motors_on)
    began = time.monotonic()
    studio.close(patience=0)
    assert time.monotonic() - began < 4.5 and off(board_)
    where = list(board_.mpos)
    time.sleep(0.4)
    assert board_.mpos == where


def test_a_plotter_nobody_looks_at_is_let_go(plotter):
    studio, url, board_ = plotter
    studio.connect(url)
    studio.abandon()
    assert off(board_) and not studio.status()["connected"]
    time.sleep(0.5)
    studio.connect("demo")
    studio.abandon()                    # no motors, no reason
    assert studio.status()["connected"]


def serve_process(tmp_path, url):
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    ProfileStore(tmp_path / "profile.json").update({"hold_motors": True})
    process = subprocess.Popen([sys.executable, "-m", "vecscribe", "serve", "--no-browser", "--port", str(port)],
                               env={**os.environ, "VECSCRIBE_HOME": str(tmp_path)})

    def call(path, body):
        request = urllib.request.Request(f"http://127.0.0.1:{port}/api/{path}", json.dumps(body).encode(),
                                         {"Content-Type": "application/json"})
        with urllib.request.urlopen(request, timeout=30) as r:
            return json.load(r)
    assert wait_for(lambda: _can_connect(port), 60)
    assert call("connect", {"port": url})["motors"] == "held"
    return process, call


@pytest.mark.parametrize("ending", ["quit", "SIGINT", "SIGTERM", "SIGHUP"])
def test_the_motors_go_off_with_the_program(bridge, tmp_path, ending):
    if ending != "quit" and os.name == "nt":
        pytest.skip("Windows has other ways")
    url, board_ = bridge
    process, call = serve_process(tmp_path, url)
    try:
        assert board_.settings[1] == "255"
        if ending == "quit":
            assert call("quit", {}) == {"connected": False, "port": url, "message": "", "motors_left_on": False}
        else:
            process.send_signal(getattr(signal, ending))
        process.wait(30)
        assert off(board_)
    finally:
        process.kill()


@pytest.mark.skipif(os.name != "nt", reason="a console window of Windows")
def test_closing_the_console_window():
    import ctypes
    from vecscribe.server import _when_the_window_closes
    done = []
    handler = _when_the_window_closes(lambda: done.append(1))
    try:
        assert handler(0) == 0 and not done         # Ctrl+C is not ours
        assert handler(2) == 1 and done
    finally:
        ctypes.windll.kernel32.SetConsoleCtrlHandler(handler, 0)
