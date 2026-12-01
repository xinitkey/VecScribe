"""A sheet that was begun and not ended: offered after a cancel, a stop or a failure, and gone on with."""

import json
import math
import time
from contextlib import nullcontext

import pytest

from test_app import http                      # noqa: F401  (the fixture)

from vecscribe import unfinished
from vecscribe.device.guard import NotReadyError
from vecscribe.studio import Studio, StudioError
from vecscribe.profile import ProfileStore
from vecscribe.unfinished import SheetPlan, Unfinished

W, H = 140, 180
STROKES = [[(x, y), (x + 4, y), (x + 4, y + 4)] for y in (20, 30, 40) for x in range(20, 100, 8)]
PLAN = SheetPlan([[(1.0, 2.0), (3.0, 4.0)], [(5.0, 6.0), (7.0, 8.0), (9.0, 10.0)], [(11.0, 12.0)]], 100.0, 120.0, "sheet 1")


@pytest.fixture
def studio(tmp_path, monkeypatch):
    monkeypatch.setattr("vecscribe.studio.keep_awake", nullcontext)
    s = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    yield s
    s.job_control("cancel")
    if s._job:
        s._job.join(20)
    s.disconnect()


def wait_until(cond, timeout=20):
    deadline = time.monotonic() + timeout
    while not cond():
        assert time.monotonic() < deadline
        time.sleep(0.02)


def finish(studio, timeout=30):
    studio._job.join(timeout)
    return studio.job_status()


def pen_path(studio, since=0):
    down = studio.profiles.get().pen.z_down
    points = [(x, y) for x, y, z, _ in studio.controller.link.transport.trace[since:] if z == down]
    return [p for n, p in enumerate(points) if not n or points[n - 1] != p]


def flat(strokes):
    return [tuple(map(float, p)) for s in strokes for p in s]


def same(got, want):
    """The same points; the plan went through the sheet and back, so to a hundredth of a millimetre."""
    assert len(got) == len(want) and all(math.dist(a, b) < 0.01 for a, b in zip(got, want)), (got[:4], want[:4])
    return True


def plug(studio, port="demo"):
    """Connected to the simulator; the slow one runs fast enough for a test and slow enough to be stopped."""
    studio.connect(port)
    if port == "demo":
        studio.controller.link.transport.speed = 30.0


def start(studio, port="demo", strokes=STROKES, label="sheet 1", wait=None):
    plug(studio, port)
    studio.command("zero")
    program = studio.program(strokes, W, H, optimize=False)
    studio.draw(program.gcode, label, W, H)
    if wait:
        wait_until(lambda: studio.job_status().drawn >= wait)


def end_by(studio, how, wait=4):
    """Begin a sheet and end it in one of the ways it can end; returns the state."""
    start(studio, wait=wait)
    if how == "cancel":
        studio.job_control("cancel")
    elif how == "stop":
        studio.command("stop")
    else:
        studio.controller.link.transport.fail_on[how] = "error:33"
    return finish(studio)


def as_real(studio):
    """The simulator stands in for a plotter on a port that is not one."""
    studio._port = "COM-for-real"


# ---- the record itself ------------------------------------------------------------------------- #
def test_a_sheet_is_kept_with_its_progress_and_offered_to_the_next_run(tmp_path):
    left = Unfinished(tmp_path)
    assert left.plan is None
    left.begin(PLAN, 0)
    left.progress(2)
    left.end(False)
    again = Unfinished(tmp_path)
    assert again.plan == PLAN and again.drawn == 2
    assert not [p for p in tmp_path.iterdir() if p.name.endswith(".part")]


def test_coordinates_are_kept_to_a_thousandth_of_a_millimetre(tmp_path):
    Unfinished(tmp_path).begin(SheetPlan([[(1.23456789, 2.0), (3.0, 4.00049)]], 100.0, 50.5, "ы"), 0)
    plan = Unfinished(tmp_path).plan
    assert plan.strokes == [[(1.235, 2.0), (3.0, 4.0)]] and (plan.width, plan.height, plan.label) == (100.0, 50.5, "ы")


def test_a_sheet_of_the_simulator_is_not_written(tmp_path):
    left = Unfinished(tmp_path)
    left.begin(PLAN, 1, keep=False)
    left.progress(2)
    left.end(False)
    assert left.plan == PLAN and left.drawn == 2 and list(tmp_path.iterdir()) == []
    assert Unfinished(tmp_path).plan is None


def test_the_progress_is_noted_every_second_and_not_more_often(tmp_path, monkeypatch):
    now = [100.0]
    monkeypatch.setattr(unfinished, "time", type("T", (), {"monotonic": staticmethod(lambda: now[0])}))
    left = Unfinished(tmp_path)
    left.begin(PLAN, 0)
    left.progress(1)
    assert (tmp_path / "unfinished.count").read_text() == "0"
    now[0] += unfinished.EVERY + 0.1
    left.progress(2)
    assert (tmp_path / "unfinished.count").read_text() == "2"
    left.progress(2)
    left.end(False)
    assert (tmp_path / "unfinished.count").read_text() == "2"


def test_the_last_progress_is_written_when_the_job_ends(tmp_path):
    left = Unfinished(tmp_path)
    left.begin(PLAN, 0)
    left.progress(1)
    left.end(False)
    assert Unfinished(tmp_path).drawn == 1


@pytest.mark.parametrize("done, drawn", [(True, 1), (False, 3), (True, 3)])
def test_a_finished_sheet_is_forgotten(tmp_path, done, drawn):
    left = Unfinished(tmp_path)
    left.begin(PLAN, 0)
    left.progress(drawn)
    left.end(done)
    assert left.plan is None and left.drawn == 0 and list(tmp_path.iterdir()) == []
    assert Unfinished(tmp_path).plan is None


def test_forgetting_removes_the_files_and_is_harmless_twice(tmp_path):
    left = Unfinished(tmp_path)
    left.begin(PLAN, 1)
    left.forget()
    left.forget()
    assert left.plan is None and list(tmp_path.iterdir()) == []
    Unfinished(tmp_path / "nowhere").forget()


def test_a_sheet_that_was_found_is_forgotten_with_its_files(tmp_path):
    first = Unfinished(tmp_path)
    first.begin(PLAN, 1)
    found = Unfinished(tmp_path)
    assert found.plan
    found.forget()
    assert list(tmp_path.iterdir()) == [] and Unfinished(tmp_path).plan is None


def test_a_new_sheet_replaces_the_old_one(tmp_path):
    left = Unfinished(tmp_path)
    left.begin(PLAN, 2)
    other = SheetPlan([[(0.0, 0.0), (1.0, 1.0)], [(2.0, 2.0), (3.0, 3.0)]], 50.0, 60.0, "sheet 2")
    left.begin(other, 0)
    again = Unfinished(tmp_path)
    assert again.plan == other and again.drawn == 0
    assert left.plan == other and left.drawn == 0


@pytest.mark.parametrize("files", [
    {},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]})},        # no count
    {"unfinished.count": "0"},                                                                                       # no sheet
    {"unfinished.json": "", "unfinished.count": "0"},
    {"unfinished.json": "not json", "unfinished.count": "0"},
    {"unfinished.json": "[1, 2]", "unfinished.count": "0"},
    {"unfinished.json": "null", "unfinished.count": "0"},
    {"unfinished.json": json.dumps({"width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}), "unfinished.count": "0"},    # no label
    {"unfinished.json": json.dumps({"label": "a", "height": 1, "strokes": [[0, 0, 1, 1]]}), "unfinished.count": "0"},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1}), "unfinished.count": "0"},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": "ab"}), "unfinished.count": "0"},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": [5]}), "unfinished.count": "0"},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": [["x", "y"]]}), "unfinished.count": "0"},
    {"unfinished.json": json.dumps({"label": "a", "width": "wide", "height": 1, "strokes": [[0, 0, 1, 1]]}), "unfinished.count": "0"},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": []}), "unfinished.count": "0"},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": [[]]}), "unfinished.count": "0"},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}), "unfinished.count": ""},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}), "unfinished.count": "abc"},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}), "unfinished.count": "-1"},
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}), "unfinished.count": "1"},     # all drawn
    {"unfinished.json": json.dumps({"label": "a", "width": 1, "height": 1, "strokes": [[0, 0, 1, 1]]}), "unfinished.count": "9"},
    {"unfinished.json": '{"label": "a", "width": 1, "height": 1, "strokes": [[0, 0, 1, 1]', "unfinished.count": "0"},                   # cut off
])
def test_damaged_files_offer_nothing(tmp_path, files):
    for name, text in files.items():
        (tmp_path / name).write_text(text, "utf-8")
    assert Unfinished(tmp_path).plan is None and Unfinished(tmp_path).drawn == 0


def test_binary_junk_in_the_files_offers_nothing(tmp_path):
    (tmp_path / "unfinished.json").write_bytes(b"\xff\xfe\x00\x01 junk")
    (tmp_path / "unfinished.count").write_bytes(b"\xff\xff")
    assert Unfinished(tmp_path).plan is None


def test_a_folder_in_the_place_of_a_file_offers_nothing(tmp_path):
    (tmp_path / "unfinished.json").mkdir()
    (tmp_path / "unfinished.count").mkdir()
    assert Unfinished(tmp_path).plan is None


def test_a_good_file_with_a_good_count_is_offered(tmp_path):
    (tmp_path / "unfinished.json").write_text(json.dumps({"label": "a", "width": 9, "height": 8, "strokes": [[0, 0, 1, 1], [2, 2, 3, 3]]}))
    (tmp_path / "unfinished.count").write_text("1\n")
    found = Unfinished(tmp_path)
    assert found.plan == SheetPlan([[(0.0, 0.0), (1.0, 1.0)], [(2.0, 2.0), (3.0, 3.0)]], 9.0, 8.0, "a") and found.drawn == 1


@pytest.mark.parametrize("what", ["write_text", "replace"])
def test_a_full_disk_does_not_stop_the_record(tmp_path, monkeypatch, what):
    import os
    from pathlib import Path

    def full(*a, **k):
        raise OSError(28, "No space left on device")
    monkeypatch.setattr(Path, "write_text", full) if what == "write_text" else monkeypatch.setattr(os, "replace", full)
    left = Unfinished(tmp_path)
    left.begin(PLAN, 0)
    left.progress(1)
    left.end(False)
    assert left.plan == PLAN and left.drawn == 1
    left.begin(PLAN, 0)
    left.end(True)
    assert left.plan is None


def test_a_folder_that_cannot_be_made_does_not_stop_the_record(tmp_path):
    blocked = tmp_path / "file"
    blocked.write_text("x")
    left = Unfinished(blocked / "inside")
    left.begin(PLAN, 0)
    left.progress(1)
    left.end(False)
    assert left.plan == PLAN


# ---- a sheet that ends early ------------------------------------------------------------------- #
def failing_line():
    """A line of the program inside the 8th stroke: the plotter refuses it."""
    return f"X{STROKES[7][2][0]}Y{STROKES[7][2][1]}"


@pytest.mark.parametrize("how", ["cancel", "stop", "failure"])
def test_a_sheet_that_ends_early_is_offered_with_the_strokes_drawn(studio, how):
    plug(studio)
    studio.command("zero")
    if how == "failure":
        studio.controller.link.transport.fail_on[failing_line()] = "error:33"
    program = studio.program(STROKES, W, H, optimize=False)
    studio.draw(program.gcode, "Страница 1", W, H)
    wait_until(lambda: studio.job_status().drawn >= 4 or not studio.drawing)
    if how == "cancel":
        studio.job_control("cancel")
    elif how == "stop":
        studio.command("stop")
    status = finish(studio)
    assert status.state == {"cancel": "cancelled", "stop": "stopped", "failure": "failed"}[how]
    offered = studio.unfinished_sheet()
    assert offered == {"label": "Страница 1", "drawn": status.drawn, "strokes": len(STROKES)}
    assert 4 <= status.drawn < len(STROKES) if how != "failure" else 4 <= status.drawn <= 8
    ink = studio.unfinished_ink()
    assert ink["drawn"] == status.drawn and (ink["width"], ink["height"], ink["label"]) == (W, H, "Страница 1")
    assert ink["strokes"] == [[v for p in s for v in p] for s in STROKES]


def test_a_sheet_that_fails_in_the_middle_is_offered_from_where_it_failed(studio):
    plug(studio, "mock")
    studio.command("zero")
    sim = studio.controller.link.transport
    sim.fail_on[failing_line()] = "error:33"
    studio.draw(studio.program(STROKES, W, H, optimize=False).gcode, "x", W, H)
    status = finish(studio)
    assert status.state == "failed"
    offered = studio.unfinished_sheet()
    assert 0 < offered["drawn"] < 8 and offered["drawn"] == status.drawn and offered["strokes"] == len(STROKES)
    del sim.fail_on[failing_line()]
    before = len(sim.trace)
    studio.continue_sheet(offered["drawn"])
    assert finish(studio).state == "done"
    assert same(pen_path(studio, before), flat(STROKES[offered["drawn"]:]))


def test_a_finished_sheet_is_not_offered(studio):
    start(studio, "mock")
    assert finish(studio).state == "done" and studio.unfinished_sheet() is None
    with pytest.raises(StudioError) as e:
        studio.unfinished_ink()
    assert e.value.code == "nothing_left"


def test_nothing_is_offered_while_drawing(studio):
    start(studio, wait=2)
    assert studio.drawing and studio.unfinished_sheet() is None
    with pytest.raises(StudioError) as e:
        studio.unfinished_ink()
    assert e.value.code == "nothing_left"
    studio.job_control("cancel")
    finish(studio)
    assert studio.unfinished_sheet()


# ---- going on ----------------------------------------------------------------------------------- #
@pytest.mark.parametrize("how, back", [("cancel", 0), ("cancel", 2), ("stop", 0)])
def test_going_on_draws_exactly_the_strokes_from_the_one_asked_for_in_order(studio, how, back):
    end_by(studio, how)
    if how == "stop":
        studio.command("unlock")
        studio.command("zero")
    first = max(studio.unfinished_sheet()["drawn"] - back, 0)
    sim = studio.controller.link.transport
    before = len(sim.trace)
    status = studio.continue_sheet(first)
    assert status.state == "running" and status.drawn == first and status.strokes == len(STROKES) and status.label == "sheet 1"
    done = finish(studio, 60)
    assert done.state == "done" and done.drawn == done.strokes == len(STROKES) and done.sent == done.total
    assert same(pen_path(studio, before), flat(STROKES[first:]))
    assert studio.unfinished_sheet() is None


def test_going_on_from_the_middle_counts_from_there(studio):
    end_by(studio, "cancel")
    studio.continue_sheet(5)
    seen = studio.job_status()
    assert seen.drawn >= 5 and seen.strokes == len(STROKES)
    wait_until(lambda: studio.job_status().drawn >= 6)
    assert finish(studio, 60).drawn == len(STROKES)
    assert studio.unfinished_sheet() is None


def test_going_on_and_ending_again_keeps_the_whole_sheet_and_the_new_count(studio):
    end_by(studio, "cancel", wait=3)
    studio.continue_sheet(2)
    wait_until(lambda: studio.job_status().drawn >= 6)
    studio.job_control("cancel")
    finish(studio)
    offered = studio.unfinished_sheet()
    assert offered["strokes"] == len(STROKES) and 6 <= offered["drawn"] < len(STROKES)
    assert len(studio.unfinished_ink()["strokes"]) == len(STROKES)
    sim = studio.controller.link.transport
    before = len(sim.trace)
    studio.continue_sheet(offered["drawn"])
    assert finish(studio, 60).state == "done"
    assert same(pen_path(studio, before), flat(STROKES[offered["drawn"]:]))


def test_a_paused_and_resumed_sheet_that_was_gone_on_with_stays_right(studio):
    end_by(studio, "cancel", wait=3)
    sim = studio.controller.link.transport
    before = len(sim.trace)
    studio.continue_sheet(3)
    wait_until(lambda: studio.job_status().drawn >= 5)
    studio.job_control("pause")
    wait_until(lambda: studio.job_status().state == "paused")
    paused = studio.job_status()
    assert 5 <= paused.drawn < len(STROKES) and paused.strokes == len(STROKES)
    studio.update_profile({"motion": {"draw_feed": 1500}})
    studio.job_control("resume")
    done = finish(studio, 60)
    assert done.state == "done" and done.drawn == done.strokes == len(STROKES)
    assert same(pen_path(studio, before), flat(STROKES[3:]))
    assert studio.unfinished_sheet() is None


def test_a_sheet_gone_on_with_can_be_cancelled_and_gone_on_with_again(studio):
    end_by(studio, "cancel", wait=3)
    studio.continue_sheet(2)
    wait_until(lambda: studio.job_status().drawn >= 6)
    studio.job_control("cancel")
    finish(studio)
    again = studio.unfinished_sheet()
    assert again["drawn"] >= 6
    studio.continue_sheet(again["drawn"])
    assert finish(studio, 60).state == "done"


def test_going_on_from_a_stroke_that_does_not_exist_or_when_nothing_is_left_is_refused(studio):
    plug(studio, "mock")
    studio.command("zero")
    with pytest.raises(StudioError) as e:
        studio.continue_sheet(0)                        # no sheet at all
    assert e.value.code == "nothing_left"
    studio.disconnect()
    end_by(studio, "cancel")
    count = len(STROKES)
    for first in (-1, count, count + 1, 10 ** 9, -10 ** 9):
        with pytest.raises(StudioError) as e:
            studio.continue_sheet(first)
        assert e.value.code == "nothing_left", first
    assert studio.unfinished_sheet()                    # a refusal changes nothing
    studio.continue_sheet(count - 1)
    status = finish(studio, 60)
    assert status.state == "done" and status.drawn == count and status.strokes == count


def test_going_on_needs_a_plotter_and_does_not_lose_the_sheet(studio):
    end_by(studio, "cancel")
    studio.disconnect()
    with pytest.raises(StudioError) as e:
        studio.continue_sheet(0)
    assert e.value.code == "no_device"
    assert studio.unfinished_sheet()
    assert studio.status()["connected"] is False


def test_going_on_is_refused_while_drawing(studio):
    start(studio, wait=2)
    for refused in (lambda: studio.continue_sheet(0), studio.forget_unfinished):
        with pytest.raises(StudioError) as e:
            refused()
        assert e.value.code == "busy"
    studio.job_control("cancel")
    finish(studio)
    assert studio.unfinished_sheet()


def test_going_on_after_an_emergency_stop_needs_the_zero_again(studio):
    end_by(studio, "stop")
    offered = studio.unfinished_sheet()
    assert offered and not studio.status()["readiness"]["origin"]
    for step, code in ((lambda: None, "stopped"), (lambda: studio.command("unlock"), "origin")):
        step()
        with pytest.raises(NotReadyError) as e:
            studio.continue_sheet(offered["drawn"])
        assert e.value.code == code
        assert studio.unfinished_sheet() == offered
    studio.command("zero")
    sim = studio.controller.link.transport
    before = len(sim.trace)
    studio.continue_sheet(offered["drawn"])
    assert finish(studio, 60).state == "done"
    assert same(pen_path(studio, before), flat(STROKES[offered["drawn"]:]))


def test_going_on_uses_the_pen_and_speeds_the_profile_has_now(studio):
    end_by(studio, "cancel")
    studio.update_profile({"pen": {"z_down": 3.5}, "motion": {"draw_feed": 1234}})
    sim = studio.controller.link.transport
    n = len(sim.received_lines)
    before = len(sim.trace)
    studio.continue_sheet(studio.unfinished_sheet()["drawn"])
    assert finish(studio, 60).state == "done"
    assert any("F1234" in line for line in sim.received_lines[n:])
    assert {z for _, _, z, _ in sim.trace[before:]} >= {3.5}            # drawn at the new height


def test_a_sheet_gone_on_with_can_be_followed_and_paused_like_any_other(studio):
    end_by(studio, "cancel", wait=3)
    studio.continue_sheet(2)
    ink = studio.job_ink()
    assert ink["id"] == studio.job_status().id and len(ink["strokes"]) == len(STROKES)
    studio.job_control("cancel")
    finish(studio)


def test_forgetting_a_sheet(studio):
    end_by(studio, "cancel")
    studio.forget_unfinished()
    assert studio.unfinished_sheet() is None
    studio.forget_unfinished()
    with pytest.raises(StudioError) as e:
        studio.continue_sheet(0)
    assert e.value.code == "nothing_left"


# ---- starting something else --------------------------------------------------------------------- #
def test_a_new_sheet_replaces_the_one_that_was_left(studio):
    end_by(studio, "cancel")
    first = studio.unfinished_sheet()
    other = [[(x, 50), (x + 3, 55)] for x in range(10, 60, 5)]
    studio.draw(studio.program(other, W, H, optimize=False).gcode, "sheet 2", W, H)
    assert studio.unfinished_sheet() is None
    wait_until(lambda: studio.job_status().drawn >= 2)
    studio.job_control("cancel")
    finish(studio)
    second = studio.unfinished_sheet()
    assert second["label"] == "sheet 2" and second["strokes"] == len(other) != first["strokes"]
    assert studio.unfinished_ink()["strokes"] == [[v for p in s for v in p] for s in other]


def test_a_finished_new_sheet_clears_the_old_one_too(studio):
    end_by(studio, "cancel")
    studio.draw(studio.program([[(10, 10), (20, 20)]], W, H, optimize=False).gcode, "other", W, H)
    assert finish(studio).state == "done"
    assert studio.unfinished_sheet() is None


def test_an_outline_does_not_touch_the_sheet_that_was_left(studio):
    end_by(studio, "cancel")
    offered = studio.unfinished_sheet()
    studio.trace_outline(W, H)
    assert studio.unfinished_sheet() is None            # while it is drawn, nothing is offered
    assert finish(studio, 60).state == "done"
    assert studio.unfinished_sheet() == offered
    studio.trace_outline(W, H)
    studio.job_control("cancel")
    finish(studio)
    assert studio.unfinished_sheet() == offered


def test_a_program_without_a_sheet_size_does_not_touch_it_either(studio):
    end_by(studio, "cancel")
    offered = studio.unfinished_sheet()
    studio.draw(studio.program([[(10, 10), (20, 20)]], W, H).gcode)
    assert finish(studio).state == "done"
    assert studio.unfinished_sheet() == offered


def test_nothing_is_offered_for_a_job_that_cannot_be_changed(studio):
    start(studio, "mock", label="x")
    finish(studio)
    studio.draw(studio.program(STROKES, W, H, optimize=False).gcode, "no size")
    studio.job_control("cancel")
    finish(studio)
    assert studio.unfinished_sheet() is None


# ---- on disk -------------------------------------------------------------------------------------- #
def test_the_simulator_leaves_no_file_behind(studio):
    end_by(studio, "cancel")
    folder = studio.unfinished._sheet.parent
    assert studio.unfinished_sheet() and not (folder / "unfinished.json").exists() and not (folder / "unfinished.count").exists()
    assert Unfinished(folder).plan is None


def test_a_real_plotter_leaves_the_sheet_behind_and_a_new_run_offers_it(studio):
    plug(studio)
    as_real(studio)
    studio.command("zero")
    studio.draw(studio.program(STROKES, W, H, optimize=False).gcode, "Страница", W, H)
    wait_until(lambda: studio.job_status().drawn >= 3)
    folder = studio.unfinished._sheet.parent
    assert (folder / "unfinished.json").is_file()
    studio.job_control("cancel")
    status = finish(studio)
    assert (folder / "unfinished.count").read_text() == str(status.drawn)
    later = Unfinished(folder)                                              # the next run of the program
    assert later.plan and later.plan.label == "Страница" and later.drawn == status.drawn
    assert later.plan.strokes == [[(float(x), float(y)) for x, y in s] for s in STROKES]
    assert (later.plan.width, later.plan.height) == (W, H)
    again = Studio(profiles=ProfileStore(studio.profiles.path))
    assert again.unfinished_sheet() == {"label": "Страница", "drawn": status.drawn, "strokes": len(STROKES)}
    studio.forget_unfinished()
    assert not (folder / "unfinished.json").exists() and not (folder / "unfinished.count").exists()
    assert Studio(profiles=ProfileStore(studio.profiles.path)).unfinished_sheet() is None


def test_a_real_sheet_that_is_finished_leaves_nothing_behind(studio):
    plug(studio, "mock")
    as_real(studio)
    studio.command("zero")
    studio.draw(studio.program(STROKES, W, H, optimize=False).gcode, "x", W, H)
    assert finish(studio).state == "done"
    folder = studio.unfinished._sheet.parent
    assert not (folder / "unfinished.json").exists() and not (folder / "unfinished.count").exists()


def test_a_real_sheet_gone_on_with_is_kept_whole_and_the_count_goes_on(studio):
    plug(studio)
    as_real(studio)
    studio.command("zero")
    studio.draw(studio.program(STROKES, W, H, optimize=False).gcode, "x", W, H)
    wait_until(lambda: studio.job_status().drawn >= 2)
    studio.job_control("cancel")
    finish(studio)
    folder = studio.unfinished._sheet.parent
    studio.continue_sheet(studio.unfinished_sheet()["drawn"])
    wait_until(lambda: studio.job_status().drawn >= 6)
    studio.job_control("cancel")
    status = finish(studio)
    left = Unfinished(folder)
    assert left.plan and len(left.plan.strokes) == len(STROKES) and left.drawn == status.drawn >= 6


@pytest.mark.parametrize("what", ["write_text", "replace"])
def test_a_full_disk_does_not_break_a_job(studio, monkeypatch, what):
    import os
    from pathlib import Path

    def full(*a, **k):
        raise OSError(28, "No space left on device")
    plug(studio, "mock")
    as_real(studio)
    studio.command("zero")
    monkeypatch.setattr(Path, "write_text", full) if what == "write_text" else monkeypatch.setattr(os, "replace", full)
    studio.draw(studio.program(STROKES, W, H, optimize=False).gcode, "x", W, H)
    status = finish(studio)
    assert status.state == "done" and status.drawn == status.strokes == len(STROKES) and not status.error
    assert studio.unfinished_sheet() is None


def test_a_full_disk_still_lets_a_cancelled_sheet_be_offered_from_memory(studio, monkeypatch):
    from pathlib import Path

    def full(*a, **k):
        raise OSError(28, "No space left on device")
    plug(studio)
    as_real(studio)
    studio.command("zero")
    monkeypatch.setattr(Path, "write_text", full)
    studio.draw(studio.program(STROKES, W, H, optimize=False).gcode, "x", W, H)
    wait_until(lambda: studio.job_status().drawn >= 3)
    studio.job_control("cancel")
    status = finish(studio)
    assert status.state == "cancelled" and studio.unfinished_sheet() == {"label": "x", "drawn": status.drawn, "strokes": len(STROKES)}


# ---- over http --------------------------------------------------------------------------------------- #
def poll(http, until, path="/api/status", timeout=30):
    deadline = time.monotonic() + timeout
    while True:
        got = http("GET", path)[1]
        if until(got):
            return got
        assert time.monotonic() < deadline
        time.sleep(0.03)


SHORT = [[v for p in s for v in p] for s in STROKES[:8]]


def test_the_unfinished_sheet_over_http(http):
    assert http("GET", "/api/status")[1]["unfinished"] is None
    assert http("GET", "/api/unfinished")[1]["code"] == "nothing_left"
    assert http("DELETE", "/api/unfinished") == (200, {"ok": True})
    assert http("POST", "/api/unfinished", {"first": 0})[1]["code"] == "no_device"
    assert http("POST", "/api/connect", {"port": "demo"})[0] == 200 and http("POST", "/api/command", {"action": "zero"})[0] == 200
    assert http("POST", "/api/unfinished", {"first": 0})[1]["code"] == "nothing_left"
    program = http("POST", "/api/program", {"strokes": SHORT, "width": W, "height": H, "optimize": False})[1]
    status, job = http("POST", "/api/draw", {"gcode": program["gcode"], "label": "лист", "width": W, "height": H})
    assert status == 200 and job["state"] == "running"
    poll(http, lambda s: s["job"]["drawn"] >= 2)
    assert http("GET", "/api/status")[1]["unfinished"] is None                  # it is being drawn
    assert http("POST", "/api/unfinished", {"first": 0})[1]["code"] == "busy"
    assert http("DELETE", "/api/unfinished")[1]["code"] == "busy"
    assert http("POST", "/api/job/cancel")[0] == 200
    left = poll(http, lambda s: s["job"]["state"] == "cancelled")["unfinished"]
    assert left == {"label": "лист", "drawn": left["drawn"], "strokes": len(SHORT)} and left["drawn"] >= 2
    status, ink = http("GET", "/api/unfinished")
    assert status == 200 and ink == {"width": W, "height": H, "drawn": left["drawn"], "label": "лист", "strokes": SHORT}
    for bad in ({"first": len(SHORT)}, {"first": 10 ** 9}):
        status, err = http("POST", "/api/unfinished", bad)
        assert (status, err["code"]) == (400, "nothing_left"), bad
    for bad in ({"first": -1}, {"first": "x"}, {}):
        assert http("POST", "/api/unfinished", bad)[0] == 422, bad
    assert http("GET", "/api/status")[1]["unfinished"] == left
    status, job = http("POST", "/api/unfinished", {"first": left["drawn"]})
    assert status == 200 and job["drawn"] == left["drawn"] and job["strokes"] == len(SHORT) and job["label"] == "лист"
    done = poll(http, lambda s: s["job"]["state"] == "done", timeout=60)
    assert done["unfinished"] is None and done["job"]["drawn"] == len(SHORT)
    assert http("GET", "/api/unfinished")[1]["code"] == "nothing_left"


def test_a_sheet_is_forgotten_over_http(http):
    http("POST", "/api/connect", {"port": "demo"})
    http("POST", "/api/command", {"action": "zero"})
    gcode = http("POST", "/api/program", {"strokes": SHORT, "width": W, "height": H, "optimize": False})[1]["gcode"]
    http("POST", "/api/draw", {"gcode": gcode, "label": "x", "width": W, "height": H})
    poll(http, lambda s: s["job"]["drawn"] >= 2)
    http("POST", "/api/command", {"action": "stop"})
    assert poll(http, lambda s: s["job"]["state"] == "stopped")["unfinished"]
    assert http("DELETE", "/api/unfinished") == (200, {"ok": True})
    assert http("GET", "/api/status")[1]["unfinished"] is None
    assert http("POST", "/api/unfinished", {"first": 0})[1]["code"] == "nothing_left"
