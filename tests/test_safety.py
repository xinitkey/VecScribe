"""What must never happen to a plotter without limit switches, and what must always be possible."""

import threading
import time
from contextlib import nullcontext

import pytest

from test_app import http     # noqa: F401  (the fixture)
from test_device import STROKES, job_of, ready_guard, run_job, sim, slow, machine, store, wait_for     # noqa: F401

import vecscribe.device.job as jobs
import vecscribe.studio as studios
from vecscribe.device.grbl import ControllerError, GrblController
from vecscribe.device.guard import FRAME_FEED, FRAME_STEP, NotReadyError, PlotterGuard
from vecscribe.device.job import Job, JobSpec
from vecscribe.device.simulator import GrblSimulator
from vecscribe.device.transport import SerialTransport
from vecscribe.gcode.check import check_program
from vecscribe.gcode.program import build_program
from vecscribe.geometry import Envelope
from vecscribe.profile import MachineProfile, ProfileStore
from vecscribe.studio import Studio, StudioError

SHEET = [[(x, y), (x + 4, y), (x + 4, y + 4)] for y in (20, 30, 40) for x in range(20, 100, 8)]


@pytest.fixture
def studio(tmp_path, monkeypatch):
    monkeypatch.setattr(studios, "keep_awake", nullcontext)
    st = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    st.connect("demo")
    st.command("zero")
    yield st
    st.close(patience=0)


def board(st):
    return st.controller.link.transport


def record(transport):
    """The bytes written from now on."""
    written, write = [], transport.write
    transport.write = lambda data: (written.append(bytes(data)), write(data))[1]
    return written


def drawing(st, optimize=False):
    """A sheet is being written, some strokes are on the paper."""
    program = st.program(SHEET, 140, 180, optimize=optimize)
    st.draw(program.gcode, "sheet 1", 140, 180)
    assert wait_for(lambda: st.job_status().drawn >= 2)


# ---- connecting -------------------------------------------------------------------------------- #
@pytest.mark.parametrize("left", [b"G1X10F100", b"G0X5Y5", b"$J=G91X10F100", b"G1X10F100(a note", b"$H", b"M3S20", b""])
def test_a_line_another_program_left_half_sent_never_runs(monkeypatch, left):
    board_ = GrblSimulator()
    board_.write(left)
    monkeypatch.setattr("vecscribe.device.link.open_transport", lambda *a, **k: board_)
    c = GrblController()
    c.connect("COM1")
    assert board_.mpos == [0.0, 0.0, 0.0] and not board_.trace and not board_.spindle
    assert c.settings[130] == 300 and c.last_message == ""
    c.run("G90")            # and the answers still belong to their lines
    c.close()


def test_a_new_connection_forgets_the_zero(studio):
    assert studio.status()["readiness"]["origin"]
    studio.connect("demo")
    assert not studio.status()["readiness"]["origin"]


def test_the_port_does_not_restart_the_board(monkeypatch):
    import serial
    seen = []

    class Port:
        is_open = True

        def __setattr__(self, name, value):
            seen.append((name, value))

        def open(self):
            seen.append(("open", None))

        def cancel_write(self):
            seen.append(("cancel_write", None))

        def reset_output_buffer(self):
            raise OSError("not this driver")
    monkeypatch.setattr(serial, "Serial", Port)
    port = SerialTransport("COM9", 115200, hold_reset_lines=True)
    names = [n for n, _ in seen]
    assert ("dtr", False) in seen and ("rts", False) in seen and max(names.index("dtr"), names.index("rts")) < names.index("open")
    port.unblock()
    assert seen[-1][0] == "cancel_write"


@pytest.mark.parametrize("last", ["$J=G21G91X20F2000", "$J=G91G21Y-5F100", "G0X1Y1", "$$", "G4P0.01", "$1=25", "$J=G90X5F100", ""])
def test_connecting_does_not_repeat_what_the_board_did_last(monkeypatch, last):
    """Grbl_ESP32 skips a bracket that closes nothing.  A line of which "$" is left is taken for a jog,
    and its words are what an earlier, longer line has left in the buffer."""
    b = GrblSimulator()
    b.write(last.encode() + b"\n")
    while b.read():
        pass
    at, moves, lines = list(b.mpos), len(b.trace), len(b.received_lines)
    monkeypatch.setattr("vecscribe.device.link.open_transport", lambda *a, **k: b)
    c = GrblController()
    c.connect("COM1")
    assert b.mpos == at and len(b.trace) == moves and not any(line.startswith("$J") for line in b.received_lines[lines:])
    c.close()


# ---- what may be sent ----------------------------------------------------------------------------- #
def test_only_ascii_reaches_the_wire(machine, store):
    written = record(sim(machine))
    for line in ("G1X٣F100", "G1X1−2F100", "G90 ё"):
        with pytest.raises(ControllerError, match="not a command"):
            machine.run(line)
        assert machine.stream("G90\n" + line).error
    assert not [w for w in written if w != b"?"]
    assert "not a plain" in check_program("G21\nG90\nG1Z0F500\nG0X٣Y1\n", MachineProfile(), Envelope(0, 300, 0, 300)).violations[0]


@pytest.mark.parametrize("value", [float("nan"), float("inf"), -float("inf")])
@pytest.mark.parametrize("mechanism", ["z", "spindle"])
def test_a_probe_is_a_number(machine, store, mechanism, value):
    g = ready_guard(machine, store)
    n = len(sim(machine).received_lines)
    with pytest.raises(NotReadyError):
        g.pen_probe(mechanism, value)
    with pytest.raises(NotReadyError):
        g.jog(value, 0, 0)
    assert len(sim(machine).received_lines) == n


def test_a_jog_leaves_the_pen_alone_and_home_lifts_it(machine, store):
    g = ready_guard(machine, store)
    g.pen(True)
    n = len(sim(machine).received_lines)
    g.jog(20, 0, 0)
    assert sim(machine).received_lines[n:] == ["$J=G21G91X20F2000"] and sim(machine).mpos[2] == 2.0
    g.go_to_origin()
    lines = sim(machine).received_lines[n + 1:]
    assert lines.index("G1Z0F500") < lines.index("G0X0Y0") and sim(machine).mpos[2] == 0.0


def test_the_outline_is_slow_and_its_pen_is_up(machine, store):
    g = ready_guard(machine, store)
    g.jog(37, 0, 0)
    machine.refresh()
    program = g.frame_program(165, 205)
    moves = [ln for ln in program.splitlines() if ln.startswith("G1X")]
    assert all(ln.endswith(f"F{FRAME_FEED:.0f}") for ln in moves) and g.authorize(program).draw_mm == 0
    assert program.count("G1X") == program.count("G4P0.01") - 1         # the last one ends the program
    at = [tuple(float(v) for v in ln[3:].split("F")[0].split("Y")) for ln in moves]
    assert max(abs(x - a) + abs(y - b) for (a, b), (x, y) in zip([(37, 0), *at], at)) <= FRAME_STEP + 0.01
    assert {(0, 0), (165, 0), (165, 205), (0, 205)} <= set(at)


def test_an_outline_may_begin_a_little_outside(machine, store):
    g = ready_guard(machine, store)
    g.jog(-1.5, -1.5, 0)
    machine.refresh()
    assert g.authorize(g.frame_program(165, 205)).ok


# ---- readiness --------------------------------------------------------------------------------------- #
def test_nothing_moves_in_a_hold(slow, store):
    g = ready_guard(slow, store)
    slow.hold()
    assert wait_for(lambda: slow.state["state"] == "Hold")
    for act in (g.require_still, lambda: g.jog(1, 0, 0), lambda: g.pen(True), g.go_to_origin, g.zero):
        with pytest.raises(NotReadyError) as e:
            act()
        assert e.value.code == "hold"
    slow.resume()
    g.require_still()           # at once, although the last report is an old one


def test_an_unlocked_board_is_ready_at_once(machine, store):
    g = ready_guard(machine, store)
    machine.emergency_stop()
    g.unlock()
    g.require_still()


def test_a_held_board_is_not_a_dead_link(slow):
    slow.state["state"] = "Hold"
    assert slow._stalled(time.monotonic() - 100) is None
    slow.state["state"] = "Idle"
    assert "did not acknowledge" in slow._stalled(time.monotonic() - 100)
    slow.link.last_rx -= 100
    slow.state["state"] = "Hold"
    assert "no data" in slow._stalled(time.monotonic())


# ---- cancelling ------------------------------------------------------------------------------------------ #
@pytest.mark.parametrize("held", [False, True])
def test_a_cancelled_outline_is_not_traced_to_its_end(studio, held):
    studio.trace_outline(140, 180)
    assert wait_for(lambda: board(studio).mpos[0] > 30)
    if held:
        studio.job_control("pause")
        assert wait_for(lambda: studio.job_status().state == "held")
        time.sleep(0.1)
    n, x = len(board(studio).trace), board(studio).mpos[0]
    studio.job_control("cancel")
    studio._job.join(10)
    way = [p[:2] for p in board(studio).trace[n:]]
    assert studio.job_status().state == "cancelled" and not studio.job_status().warning
    assert way[-1] == (0.0, 0.0) and max(p[0] for p in way) <= x + 2 * FRAME_STEP and not any(p[1] for p in way)


def test_a_sheet_still_fills_the_buffer(slow, store):
    """Only what is held on the spot is fed in small bites."""
    run_job(slow, build_program(STROKES, store.get()), ready_guard(slow, store))
    assert sim(slow).max_rx_used > 60


def test_any_fault_of_the_program_still_lifts_the_pen(machine, store):
    g = ready_guard(machine, store)

    def broken(drawn):
        raise ZeroDivisionError("a fault")
    status = run_job(machine, build_program(STROKES, store.get()), g, progress=broken)
    assert status.state == "failed" and "ZeroDivisionError" in status.error
    assert sim(machine).mpos[2] == 0.0 and sim(machine).received_lines[-3:] == ["G0X0Y0", "M5", "G4P0.01"]


def test_a_pause_that_does_not_come_to_rest_fails(slow, store, monkeypatch):
    monkeypatch.setattr(jobs, "IDLE_TIMEOUT", 0.3)
    g = ready_guard(slow, store)
    job = job_of(slow, build_program(STROKES, store.get()), g).start()
    assert wait_for(lambda: job.status().sent > 5)
    monkeypatch.setattr(slow, "wait_idle", lambda timeout=15.0: time.sleep(0.05) or False)
    job.pause()
    job.join(20)
    assert job.status().state == "failed" and "come to rest" in job.status().error
    assert sim(slow).received_lines[-3:] == ["G0X0Y0", "M5", "G4P0.01"]


# ---- the red button --------------------------------------------------------------------------------------- #
def test_a_stop_overtakes_a_write_that_hangs(machine):
    written, write, hung = [], sim(machine).write, threading.Event()

    def stuck(data):
        if data.startswith(b"G1X9"):
            hung.set()
            time.sleep(3.0)
        written.append(bytes(data))
        return write(data)
    sim(machine).write = stuck
    failed = []

    def run():
        try:
            machine.run("G1X9F100")
        except ControllerError as e:
            failed.append(str(e))
    thread = threading.Thread(target=run)
    thread.start()
    assert hung.wait(2)
    began = time.monotonic()
    machine.emergency_stop()
    assert time.monotonic() - began < 1.5 and [w for w in written if w != b"?"] == [b"!", b"\x18"]
    thread.join(5)
    late = [w for w in written if w != b"?"][2:]
    assert late == [b"G1X9F100\n", b"\x18"] and failed == ["stopped: unlock first"]     # what hung is discarded, too
    with pytest.raises(ControllerError, match="unlock"):
        machine.run("G90")
    machine.unlock()
    assert machine.run("G90") is None


def test_a_stop_gives_the_driver_up(machine):
    calls = []
    sim(machine).unblock = lambda: calls.append("unblock")
    with machine._cond:
        thread = threading.Thread(target=machine.emergency_stop)
        thread.start()
        thread.join(2)
    assert not thread.is_alive() and calls == ["unblock"]


def test_a_stop_does_not_wait_for_another_command(studio):
    studio.controller.run("$J=G91X50F100")
    ended = []

    def command():
        try:
            studio.command("pen_down")
        except NotReadyError as e:
            ended.append(e.code)
    thread = threading.Thread(target=command)
    thread.start()
    time.sleep(0.2)
    began = time.monotonic()
    studio.command("stop")
    assert time.monotonic() - began < 0.3
    thread.join(5)
    assert ended == ["stopped"]


def test_a_stop_leaves_the_pen_where_it_is_and_lets_nothing_go_on(studio):
    drawing(studio)
    b = board(studio)

    def in_a_stroke():
        with b._lock:
            b._tick()
            down = b.mpos[2] > 1.9
            if down:
                b.speed = 0.001         # or a busy computer lets the stroke end before the stop
            return down
    assert wait_for(in_a_stroke)
    written = record(b)
    studio.command("stop")
    studio._job.join(10)
    sent = [w for w in written if w != b"?"]
    assert b"\x18" in sent and not sent[sent.index(b"\x18") + 1:] and b"~" not in sent
    stopped = list(b.mpos)
    b.speed = 1000.0
    time.sleep(0.1)
    assert studio.job_status().state == "stopped" and stopped[2] > 1.9 and b.mpos == stopped


def test_waiting_commands_are_released_by_a_stop(slow):
    slow.run("G1X200F100")
    ended = []

    def run():
        try:
            slow.run("G4P5", timeout=30)
        except ControllerError as e:
            ended.append(str(e))
    thread = threading.Thread(target=run)
    thread.start()
    time.sleep(0.2)
    slow.emergency_stop()
    thread.join(1)
    assert ended and "stopped" in ended[0]


def test_after_a_stop_nobody_asks_the_bridge_for_its_queue(machine):
    machine.bridge_rx = 4096
    machine.emergency_stop()
    written, began = record(sim(machine)), time.monotonic()
    assert machine.drop_queue() and time.monotonic() - began < 0.5
    assert not [w for w in written if w != b"?"]


# ---- when things break ------------------------------------------------------------------------------------- #
def test_a_board_that_restarts_by_itself_gets_nothing_and_the_person_a_warning(studio):
    drawing(studio)
    b, n = board(studio), len(board(studio).received_lines)
    with b._lock:
        b._soft_reset()
        b._wake.notify_all()
    studio._job.join(10)
    status = studio.job_status()
    assert status.state == "failed" and "reset" in status.error and "height" in status.warning
    assert not studio.status()["readiness"]["origin"]
    assert len(b.received_lines) - n <= 8            # what had been sent; nothing to lift or to go home


def test_a_lost_connection_ends_the_sheet_and_nobody_connects_again(studio):
    drawing(studio)
    studio.controller.link._lost("unplugged")
    studio._job.join(10)
    assert studio.job_status().state == "failed" and "unplugged" in studio.job_status().error
    assert studio.unfinished_sheet()["drawn"] >= 2 and not studio.status()["connected"]
    time.sleep(0.7)
    assert not studio.status()["connected"]
    with pytest.raises(StudioError) as e:
        studio.command("stop")
    assert e.value.code == "no_device"


def test_closing_does_not_wait_long_for_a_silent_board(studio):
    drawing(studio)
    studio.guard.holding = True
    board(studio).silent = True
    time.sleep(0.2)
    began = time.monotonic()
    studio.close(patience=0)
    assert time.monotonic() - began < 3.5            # Windows gives five seconds


def test_the_program_does_not_end_in_the_middle_of_a_sheet(http):
    assert http("POST", "/api/connect", {"port": "demo"})[0] == 200 and http("POST", "/api/command", {"action": "zero"})[0] == 200
    flat = [[v for p in s for v in p] for s in SHEET]
    program = http("POST", "/api/program", {"strokes": flat, "width": 140, "height": 180})[1]
    assert http("POST", "/api/draw", {"gcode": program["gcode"], "label": "sheet 1", "width": 140, "height": 180})[0] == 200
    assert wait_for(lambda: http("GET", "/api/status")[1]["job"]["drawn"] >= 1)
    for state in ("running", "paused"):
        status, answer = http("POST", "/api/quit")
        assert (status, answer["code"]) == (400, "busy") and http("GET", "/api/status")[1]["job"]["running"]
        assert http("PATCH", "/api/profile", {"go_home": False})[0] == (400 if state == "running" else 200)
        http("POST", "/api/job/pause")
        assert wait_for(lambda: http("GET", "/api/status")[1]["job"]["state"] == "paused")
    assert http("GET", "/api/profile")[1]["go_home"] is False
    http("POST", "/api/job/cancel")
    assert wait_for(lambda: not http("GET", "/api/status")[1]["job"]["running"])
    assert http("POST", "/api/disconnect")[0] == 200


# ---- where the pen is left ------------------------------------------------------------------------------------ #
def ends(profile, strokes=STROKES):
    return build_program(strokes, profile).splitlines()


def test_the_pen_goes_home_unless_it_is_told_to_stay(machine, store):
    assert ends(store.get())[-5:] == ["G1Z0F500", "G4P0.2", "G0X0Y0", "M5", "G4P0.01"]
    stays = store.update({"go_home": False})
    assert ends(stays)[-4:] == ["G1Z0F500", "G4P0.2", "M5", "G4P0.01"] and "G0X0Y0" not in ends(stays)
    status = run_job(machine, build_program(STROKES, stays), ready_guard(machine, store))
    assert status.state == "done" and sim(machine).mpos[2] == 0.0
    assert [round(v, 2) for v in sim(machine).trace[-1][:2]] == list(STROKES[-1][-1])
    g = PlotterGuard(machine, store, simulated=False)
    g.zero()
    assert run_job(machine, build_program(STROKES, stays), g).state == "done"        # and goes on from there


@pytest.mark.parametrize("up, down, falls", [(5, 20, False), (0, 25, False), (25, 0, True), (20, 5, True)])
def test_a_servo_pen_that_stays_is_not_let_down(store, up, down, falls):
    p = store.update({"go_home": False, "pen": {"mechanism": "spindle", "s_up": up, "s_down": down}})
    lines = ends(p)
    assert ("M5" in lines) is not falls and lines[-1] == "G4P0.01"       # M5 is S0
    assert check_program("\n".join(lines), p, Envelope(0, 300, 0, 300)).ok
    assert ends(store.update({"go_home": True}))[-3:] == ["G0X0Y0", "M5", "G4P0.01"]


@pytest.mark.parametrize("home", [True, False])
def test_a_cancelled_sheet_ends_as_a_finished_one(studio, home):
    studio.update_profile({"go_home": home})
    drawing(studio)
    studio.job_control("cancel")
    studio._job.join(10)
    assert studio.job_status().state == "cancelled" and wait_for(lambda: studio.controller.wait_idle(1))
    x, y, z = board(studio).mpos
    assert z == 0.0 and (abs(x) + abs(y + 0) < 0.01 or not home)
    assert ("G0X0Y0" in board(studio).received_lines[-4:]) is home


def test_the_outline_always_goes_home(machine, store):
    store.update({"go_home": False})
    assert "G0X0Y0" in ready_guard(machine, store).frame_program(165, 205)


def test_the_rest_of_a_paused_sheet_ends_as_it_is_chosen_then(studio):
    drawing(studio)
    studio.job_control("pause")
    assert wait_for(lambda: studio.job_status().state == "paused")
    studio.update_profile({"go_home": False})
    n = len(board(studio).received_lines)
    studio.job_control("resume")
    studio._job.join(30)
    assert studio.job_status().state == "done" and "G0X0Y0" not in board(studio).received_lines[n:]


def test_settings_of_an_older_version_go_home():
    old = MachineProfile().to_dict()
    del old["go_home"]
    assert MachineProfile.from_dict(old).go_home
