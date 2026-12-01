"""The golden files, and the judge of them."""

import json
import subprocess
import sys
from pathlib import Path

import pytest

GOLDEN = Path(__file__).resolve().parent.parent / "golden"
if not (GOLDEN / "expected").is_dir():
    pytest.skip("the golden files are only in the repository", allow_module_level=True)
sys.path.insert(0, str(GOLDEN))

import compare  # noqa: E402

HEAD, TAIL = "G21\nG90\nG94\nG17\nG54\nG1Z0F500\nG4P0.2\n", "G90\nG1Z0F500\nG4P0.2\nG0X0Y0\nM5\nG4P0.01\n"


def program(*strokes):
    out = HEAD
    for first, *more in strokes:
        out += "G1X%gY%gF4000\nG1Z2F500\nG4P0.2\n" % first
        out += "".join(("X%gY%g\n" if n else "G1X%gY%gF2000\n") % p for n, p in enumerate(more)) + "G1Z0F500\nG4P0.2\n"
    return out + TAIL


A, B, DOT = [(10, 10), (20, 10), (20, 25)], [(40, 40), (40, 60)], [(5, 5)]


def level(a, b):
    return compare.programs(a, b).level


def test_the_program_answers_as_it_did():
    r = subprocess.run([sys.executable, str(GOLDEN / "golden.py"), "check", "--elsewhere"], capture_output=True, text=True,
                       encoding="utf-8", errors="replace")
    assert r.returncode == 0, r.stdout[-6000:] + r.stderr[-3000:]


def test_levels():
    whole = program(A, B, DOT)
    assert level(whole, whole) == "exact"
    assert level(whole, whole.replace("X20Y25", "X20.01Y25")) == "close"
    assert level(whole, program(DOT, B, A)) == level(whole, program(A, B[::-1], DOT)) == "same"
    assert level(whole, program(A, DOT)) == level(whole, program(A, [(40, 40), (40, 62)], DOT)) == "different"


@pytest.mark.parametrize("change", [
    lambda g: g.replace("G0X0Y0\nM5", "M5\nG0X0Y0"),                                # the pen may fall on the way home
    lambda g: g.replace("G1Z2F500\nG4P0.2", "G1Z2F500", 1),                         # a dwell less
    lambda g: g.replace("Z2F500", "Z3F500"),
    lambda g: g.replace("F2000", "F2500"),
    lambda g: g.replace("G1X40Y40F4000", "G0X40Y40"),
    lambda g: g.replace("G1Z0F500\nG4P0.2\nG1X40", "G1X40"),                        # the pen stays down
    lambda g: g.replace("G90\nG1Z0F500\nG4P0.2\nG0X0Y0", "G0X0Y0"),
    lambda g: g.replace("G21\n", ""),
])
def test_other_commands_are_never_the_same(change):
    whole = program(DOT, A, B)
    changed = change(whole)
    assert changed != whole and level(whole, changed) == "different"


def test_a_shift_is_seen_and_a_shade_is_compared_by_its_tone():
    rows = [[(0, y / 2), (60, y / 2)] for y in range(80)]
    moved = [[(x, y + 0.2) for x, y in r] for r in rows]
    lighter = [r for n, r in enumerate(rows) if n % 8]
    assert level(program(*rows), program(*rows[::-1])) == "same"
    assert level(program(*rows), program(*moved)) == "alike"
    assert level(program(*rows), program(*lighter)) == "different"


def test_answers():
    def v(a, b):
        return compare.values(a, b).level
    assert v({"a": [1, 2.5]}, {"a": [1, 2.5]}) == "exact" and v({"a": 2.5}, {"a": 2.505}) == "close"
    assert v({"lines": 5}, {"lines": 6}) == v({"a": 1}, {}) == v([1], [1, 2]) == v(True, 1) == v("a", "b") == v(None, 0) == "different"
    assert v({"code": "x", "message": "one"}, {"code": "x", "message": "two"}) == "exact"
    assert v({"code": "x", "message": "one"}, {"code": "y", "message": "one"}) == "different"


def test_counts_are_as_near_as_the_ink_they_count():
    """A photo drawn a little differently has other strokes in its rest; a rest that is not drawn at all is seen."""
    def case(sheets, rest, *programs):
        told = json.dumps({"answer": {"reach": 1.5, "sheets": sheets, "rest": rest}})
        return {"a.json": told, **{f"a.{n}.gcode": g for n, g in enumerate(programs, 1)}}
    one, other = program(A, B, DOT), program(DOT, B, A)
    want = case([{"mm": 50}], [{"mm": 30}], one)
    assert compare.files(want, case([{"mm": 51}], [{"mm": 29}], other)).level == "same"
    assert compare.files(want, case([{"mm": 51}], [{"mm": 29}], one)).level == "different"          # the ink is exact, so are the counts
    assert compare.files(want, case([{"mm": 50}], [], other)).level == "different"
    assert compare.files(want, case([], [{"mm": 30}], other)).level == "different"
    assert compare.files(want, {**case([{"mm": 50}], [{"mm": 30}], other), "a.json": json.dumps({"answer": {"reach": 9.0, "sheets": [{}], "rest": [{}]}})}).level == "different"
    assert compare.files(want, {"a.json": json.dumps({"answer": {"reach": 1.5, "sheets": [{"mm": 50}]}}), "a.1.gcode": other}).level == "different"


def test_a_missing_sheet_is_seen():
    whole = {"a.json": '{"answer": {}}', "a.1.gcode": program(A)}
    assert compare.files(whole, whole).level == "exact"
    assert compare.files(whole, {"a.json": '{"answer": {}}'}).level == compare.files(whole, {**whole, "a.2.gcode": program(B)}).level == "different"
