"""Profile, orientation, stroke clean-up, program generator and safety check."""

import dataclasses
import math
import random

import pytest

from plotscribe.gcode.check import UnsafeProgramError, check_program, clean_lines, require_safe
from plotscribe.gcode.program import build_program
from plotscribe.geometry import (Envelope, Orientation, OutOfBoundsError, order_strokes,
                                 prepare_strokes, simplify)
from plotscribe.geometry.orientation import jog_vector, travel_envelope
from plotscribe.geometry.strokes import join_strokes, travel_length
from plotscribe.profile import (AxesConfig, Corner, Direction, MachineProfile, MotionConfig,
                                PenConfig, PenMechanism, ProfileError, ProfileStore)

AREA = Envelope(0, 300, 0, 300)
SPINDLE = MachineProfile(pen=PenConfig(mechanism=PenMechanism.SPINDLE, s_up=5, s_down=20))


def program(strokes, profile=MachineProfile()):
    return build_program(strokes, profile)


def violations(gcode, profile=MachineProfile(), envelope=AREA):
    return check_program(gcode, profile, envelope).violations


# ---- profile --------------------------------------------------------------- #
def test_profile_round_trip(tmp_path):
    store = ProfileStore(tmp_path / "p.json")
    store.update({"pen": {"z_down": 3.5, "calibrated": True},
                  "axes": {"corner": "bottom-left", "y_dir": "up"},
                  "link": {"port": "socket://10.0.0.1:7000"}})
    again = ProfileStore(tmp_path / "p.json").get()
    assert again == store.get()
    assert again.pen.z_down == 3.5 and again.axes.corner is Corner.BOTTOM_LEFT
    assert again.motion == MotionConfig()      # untouched parts keep their defaults


@pytest.mark.parametrize("patch", [
    {"pen": {"z_down": 11}},                          # beyond the Z limit
    {"pen": {"s_down": 26}},                          # beyond $30
    {"pen": {"z_up": 2.0, "z_down": 2.0}},            # up == down
    {"pen": {"z_down": float("nan")}},
    {"pen": {"z_down": "deep"}},
    {"axes": {"x_dir": "up", "y_dir": "down"}},       # parallel axes
    {"axes": {"corner": "middle"}},
    {"motion": {"draw_feed": 6000}},                  # beyond max_feed
    {"nonsense": 1},
])
def test_profile_rejects_bad_values_and_keeps_the_old_ones(tmp_path, patch):
    store = ProfileStore(tmp_path / "p.json")
    before = store.get()
    with pytest.raises(ProfileError):
        store.update(patch)
    assert store.get() == before and not store.path.exists()


# ---- orientation ------------------------------------------------------------ #
ALL_AXES = [AxesConfig(c, x, y) for c in Corner for x in Direction for y in Direction
            if x.horizontal != y.horizontal]


@pytest.mark.parametrize("axes", ALL_AXES, ids=lambda a: f"{a.corner.value}/{a.x_dir.value}/{a.y_dir.value}")
def test_every_wiring_maps_the_sheet_inside_the_travel(axes):
    o = Orientation(MachineProfile(axes=axes), 165, 205)
    for x, y in [(0, 0), (165, 0), (165, 205), (0, 205), (40.5, 12.25)]:
        mx, my = o.to_machine(x, y)
        assert o.travel.contains(mx, my)
        assert o.to_page(mx, my) == pytest.approx((x, y))


@pytest.mark.parametrize("axes", ALL_AXES, ids=lambda a: f"{a.corner.value}/{a.x_dir.value}/{a.y_dir.value}")
def test_jog_moves_the_pen_where_the_user_asked(axes):
    o = Orientation(MachineProfile(axes=axes), 100, 100)
    for d in Direction:
        dx, dy = jog_vector(axes, d, 10)
        start = o.to_machine(50, 50)
        got = o.to_page(start[0] + dx, start[1] + dy)
        assert got == pytest.approx((50 + 10 * d.vector[0], 50 + 10 * d.vector[1]))


def test_parked_corner_is_machine_zero():
    for corner, point in [(Corner.TOP_LEFT, (0, 0)), (Corner.TOP_RIGHT, (165, 0)),
                          (Corner.BOTTOM_LEFT, (0, 205)), (Corner.BOTTOM_RIGHT, (165, 205))]:
        o = Orientation(MachineProfile(axes=AxesConfig(corner=corner)), 165, 205)
        assert o.to_machine(*point) == pytest.approx((0, 0))


def test_travel_is_negative_when_the_axis_points_off_the_sheet():
    env = travel_envelope(AxesConfig(Corner.BOTTOM_LEFT, Direction.RIGHT, Direction.DOWN), 300, 280)
    assert (env.x_min, env.x_max, env.y_min, env.y_max) == (0, 300, -280, 0)


SMALL = MachineProfile(travel_x=145, travel_y=190)


def test_sheet_larger_than_the_travel_is_usable_where_the_pen_reaches():
    o = Orientation(SMALL, 165, 205)
    assert o.reach_page == (0, 0, 145, 190)
    assert (o.reach.x_max, o.reach.y_max) == (145, 190)
    o.strokes_to_machine([[(0, 0), (145, 190)]])
    with pytest.raises(OutOfBoundsError, match="5.0 mm out of reach"):
        o.strokes_to_machine([[(10, 10), (150, 10)]])
    with pytest.raises(OutOfBoundsError):
        o.strokes_to_machine([[(10, 10), (10, 195)]])
    assert Orientation(MachineProfile(), 165, 205).reach_page == (0, 0, 165, 205)


@pytest.mark.parametrize("axes, reach", [
    (AxesConfig(Corner.TOP_RIGHT, Direction.RIGHT, Direction.DOWN), (20, 0, 165, 190)),
    (AxesConfig(Corner.BOTTOM_LEFT, Direction.RIGHT, Direction.UP), (0, 15, 145, 205)),
    (AxesConfig(Corner.BOTTOM_RIGHT, Direction.LEFT, Direction.UP), (20, 15, 165, 205)),
    # swapped motors: X runs along the long edge
    (AxesConfig(Corner.TOP_LEFT, Direction.DOWN, Direction.RIGHT), (0, 0, 165, 145)),
])
def test_reach_starts_at_the_parked_corner(axes, reach):
    o = Orientation(dataclasses.replace(SMALL, axes=axes), 165, 205)
    assert o.reach_page == pytest.approx(reach)
    o.strokes_to_machine([[(reach[0], reach[1]), (reach[2], reach[3])]])


@pytest.mark.parametrize("bad", [(-1, 10), (10, 206), (float("nan"), 5), (float("inf"), 5)])
def test_off_sheet_strokes_are_refused_not_clamped(bad):
    with pytest.raises(OutOfBoundsError):
        Orientation(MachineProfile(), 165, 205).strokes_to_machine([[(5, 5), bad]])


# ---- strokes ------------------------------------------------------------------ #
def test_simplify_stays_within_tolerance():
    circle = [(10 * math.cos(a / 50), 10 * math.sin(a / 50)) for a in range(315)]
    out = simplify(circle, 0.03)
    assert out[0] == circle[0] and out[-1] == circle[-1]
    assert len(out) < len(circle) / 4
    for p in circle:
        assert min(_dist_to_segment(p, a, b) for a, b in zip(out, out[1:])) <= 0.03 + 1e-9


def _dist_to_segment(p, a, b):
    dx, dy = b[0] - a[0], b[1] - a[1]
    t = max(0, min(1, ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / (dx * dx + dy * dy)))
    return math.dist(p, (a[0] + t * dx, a[1] + t * dy))


def test_simplify_drops_repeats_and_keeps_dots():
    assert simplify([(1, 1), (1, 1), (1, 1)], 0.03) == [(1, 1)]
    assert simplify([], 0.03) == []


def test_ordering_keeps_all_ink_and_never_gets_longer():
    rnd = random.Random(7)
    strokes = [[(x, y), (x + 3, y + 1)] for x, y in
               ((rnd.uniform(0, 150), rnd.uniform(0, 200)) for _ in range(400))]
    out = order_strokes(strokes)
    canon = lambda ss: sorted(tuple(sorted(s)) for s in ss)
    assert canon(out) == canon(strokes)
    assert travel_length(out) < 0.4 * travel_length(strokes)


def test_text_is_written_in_reading_order():
    lines = [[(10 + 4 * i, 10 * row), (12 + 4 * i, 10 * row)] for row in range(1, 6) for i in range(30)]
    tops = [s[0][1] for s in order_strokes(lines)]
    assert tops == sorted(tops)


def test_ordering_from_a_start_far_outside_the_drawing():
    strokes = [[(500.0, 500.0), (501.0, 500.0)], [(900.0, 900.0), (901.0, 900.0)]]
    assert len(order_strokes(strokes, start=(-400.0, -400.0))) == 2


def test_join_only_touching_ends():
    a, b, c = [(0, 0), (1, 0)], [(1.05, 0), (2, 0)], [(3, 0), (4, 0)]
    assert join_strokes([a, b, c], 0.1) == [[(0, 0), (1, 0), (1.05, 0), (2, 0)], [(3, 0), (4, 0)]]


# ---- program generator -------------------------------------------------------- #
@pytest.mark.parametrize("profile", [MachineProfile(), SPINDLE], ids=["z", "spindle"])
def test_generated_programs_pass_the_check(profile):
    g = program([[(10, 10), (20, 10), (20, 20)], [(50, 50)]], profile)
    report = require_safe(g, profile, AREA)
    assert report.strokes == 2
    assert report.draw_mm == pytest.approx(20)
    assert report.bounds == (10, 10, 50, 50)
    lines = g.splitlines()
    assert lines[:5] == ["G21", "G90", "G94", "G17", "G54"]
    assert lines[-3:] == ["G0X0Y0", "M5", "G4P0.01"]


def test_pen_commands_are_paired():
    g = program([[(i, 0), (i, 5)] for i in range(10)])
    pen = [ln for ln in g.splitlines() if ln.startswith("G1Z")]
    down, up = "G1Z2F500", "G1Z0F500"
    assert pen.count(down) == 10
    body = pen[1:-1]   # leading and trailing safety lifts
    assert body == [down, up] * 10


def test_m5_comes_after_the_pen_left_the_sheet():
    lines = program([[(1, 1), (2, 2)]], SPINDLE).splitlines()
    assert lines.index("G0X0Y0") < lines.index("M5")
    assert lines[lines.index("G0X0Y0") - 2] == "M3S5"


def test_slow_travel_uses_g1_and_restores_the_drawing_feed():
    g = program([[(0, 0), (5, 0)], [(9, 9), (9, 12)]])
    assert "G1X9Y9F4000" in g and "G1X9Y12F2000" in g
    fast = dataclasses.replace(MachineProfile(), motion=MotionConfig(travel_feed=5000))
    assert "G0X9Y9" in program([[(9, 9), (9, 12)]], fast)


def test_lines_are_short_and_have_no_negative_zero():
    rnd = random.Random(1)
    g = program([[(rnd.uniform(-0.004, 300), rnd.uniform(-0.004, 300)) for _ in range(500)]])
    assert max(map(len, g.splitlines())) <= 24
    assert "-0Y" not in g and "X-0\n" not in g and not any(ln.endswith("-0") for ln in g.splitlines())


def test_every_random_drawing_is_accepted():
    rnd = random.Random(3)
    o = Orientation(MachineProfile(), 165, 205)
    for _ in range(20):
        strokes = [[(rnd.uniform(0, 165), rnd.uniform(0, 205)) for _ in range(rnd.randint(1, 6))]
                   for _ in range(rnd.randint(1, 30))]
        ready = prepare_strokes(o.strokes_to_machine(strokes), 0.03, 0.12)
        require_safe(program(ready), MachineProfile(), o.travel.intersect(o.sheet))


# ---- safety check -------------------------------------------------------------- #
HEAD = "G21\nG90\nG1Z0F500\n"
TAIL = "\nG1Z0F500\n"


@pytest.mark.parametrize("body, why", [
    ("G0X301Y0", "outside"),
    ("G0X0Y-0.5", "outside"),
    ("G1Z11F500", "Z must be"),
    ("G0X1Y1\nG1Z2F500\nG0X5Y5", "rapid move with the pen down"),
    ("G0X1Y1Z1", "on its own"),
    ("G0X1Y1\nG1X2Y2F9000", "feed must be"),
    ("G91\nG0X1Y1", "G91 is not allowed"),
    ("G2X1Y1I5J5F100", "not allowed"),
    ("G92X0Y0", "G92 is not allowed"),
    ("G10L2P1X0", "not allowed"),
    ("G28", "G28 is not allowed"),
    ("G53G0X1Y1", "G53 is not allowed"),
    ("$H", "not a plain"),
    ("$J=G91X10F100", "not a plain"),
    ("G0X1Y1!", "not a plain"),
    ("M3S26", "S must be"),
    ("M30", "M30 is not allowed"),
    ("G4P60", "dwell"),
    ("G0X5", "both X and Y"),
    ("G0X1Y1X2", "not allowed"),
    ("G0X" + "1" * 120 + "Y0", "longer than"),
])
def test_dangerous_lines_are_refused(body, why):
    found = violations(HEAD + body + TAIL)
    assert any(why in v for v in found), found


@pytest.mark.parametrize("gcode, why", [
    ("", "empty"),
    ("G0X1Y1", "before G21 and G90"),
    ("G20\nG90\nG0X1Y1", "G20 is not allowed"),
    ("G21\nG90\nG0X1Y1\nG1Z0F500", "before the pen was raised"),
    (HEAD + "G0X1Y1\nG1Z2F500\nG1X2Y2F900", "does not end with the pen up"),
    ("G21\nG90\nG1Z0F500\nX1Y1", None),          # modal G1 after a Z move is fine
])
def test_program_level_rules(gcode, why):
    found = violations(gcode)
    assert (not found) if why is None else any(why in v for v in found), found


def test_check_follows_the_configured_envelope():
    negative = Envelope(-300, 0, 0, 300)
    g = HEAD + "G0X-10Y10" + TAIL
    assert violations(g) and not violations(g, envelope=negative)


def test_spindle_pen_state_follows_s():
    head = "G21\nG90\nM3S5\nG0X1Y1\n"
    assert not violations(head + "M3S20\nG1X2Y2F900\nM3S5", SPINDLE)
    assert any("rapid" in v for v in violations(head + "M3S20\nG0X2Y2\nM3S5", SPINDLE))
    assert any("pen up" in v for v in violations(head + "S20\nG1X2Y2F900", SPINDLE))


def test_comments_and_blank_lines_are_stripped():
    assert clean_lines("; a\n(b) G21 (c)\n\n g90 ; d\n%\n") == ["G21", "G90"]


def test_error_message_names_the_line():
    with pytest.raises(UnsafeProgramError, match=r"line 4 \(G0X999Y0\): outside"):
        require_safe(HEAD + "G0X999Y0" + TAIL, MachineProfile(), AREA)
