"""The page: its texts, and the calibration arithmetic it shares with the server."""

import ast
import itertools
import json
import re
import shutil
import subprocess
from pathlib import Path

import pytest

import vecscribe
from vecscribe.geometry.orientation import Orientation, jog_vector
from vecscribe.profile import AxesConfig, Corner, Direction, MachineProfile

WEB = Path(vecscribe.__file__).parent / "web"
SCRIPTS = ("i18n.js", "wizard.js", "tutorial.js", "table.js", "app.js")
AXES = [(x, y) for x, y in itertools.product(Direction, Direction) if x.horizontal != y.horizontal]


def node(code):
    if not shutil.which("node"):
        pytest.skip("node is not installed")
    preamble = "const state = {}; const $ = () => null; const document = { querySelector: () => null };\n"
    source = preamble + "".join((WEB / name).read_text("utf-8") for name in SCRIPTS[:-1]) + "\n" + code
    r = subprocess.run(["node", "-"], input=source, capture_output=True, text=True, encoding="utf-8")
    assert r.returncode == 0, r.stderr
    return json.loads(r.stdout)


@pytest.fixture(scope="module")
def strings():
    return node("console.log(JSON.stringify(STRINGS))")


def test_every_text_is_in_both_languages(strings):
    for key, texts in strings.items():
        assert len(texts) == 2 and all(isinstance(x, str) and x.strip() for x in texts), key
        assert sorted(re.findall(r"\{(\w+)\}", texts[0])) == sorted(re.findall(r"\{(\w+)\}", texts[1])), key


def test_every_text_that_is_used_exists(strings):
    used = set()
    for name in SCRIPTS[1:]:
        code = (WEB / name).read_text("utf-8")
        used |= set(re.findall(r"\b(?:t|line)\(\"([\w.]+)\"[,)]", code))
        for group in re.findall(r"\blist\(([^)]*)\)", code):
            used |= set(re.findall(r"\"(\w+)\"", group))
        for a, b in re.findall(r"\b(?:t|line)\([^()]*? \? \"([\w.]+)\" : \"([\w.]+)\"", code):
            used |= {a, b}
        used |= set(re.findall(r"key: \"(\w+)\"", code)) | set(re.findall(r"extra: \[\"(\w+)\"", code))
        for lesson in re.findall(r"\{ id: \"(\w+)\", target", code):
            used |= {f"t.{lesson}", f"t.{lesson}Text"}
    used |= set(re.findall(r"data-t[pa]?=\"(\w+)\"", (WEB / "index.html").read_text("utf-8")))
    assert len(used) > 150 and not used - set(strings)


def test_every_refusal_of_a_document_is_translated(strings):
    codes = {}
    for path in (WEB.parent / "document").glob("*.py"):
        for node_ in ast.walk(ast.parse(path.read_text("utf-8"))):
            if isinstance(node_, ast.Call) and getattr(node_.func, "id", "") == "DocumentError" and len(node_.args) > 1:
                codes[node_.args[1].value] = {k.arg for k in node_.keywords}
    assert len(codes) > 10
    for code, values in codes.items():
        assert set(re.findall(r"\{(\w+)\}", strings["e." + code][0])) <= values, code


def test_every_element_the_scripts_ask_for_is_on_the_page():
    page = (WEB / "index.html").read_text("utf-8")
    ids = set(re.findall(r"\bid=\"(\w+)\"", page))
    assert len(ids) == len(re.findall(r"\bid=\"(\w+)\"", page))
    for name in SCRIPTS[1:]:
        code = (WEB / name).read_text("utf-8")
        asked = set(re.findall(r"(?:\$|\bon)\(\"(\w+)\"", code)) | set(re.findall(r"target: \"#(\w+)\"", code))
        assert not asked - ids, name


def test_the_wizard_moves_like_the_server():
    """A disagreement here would drive the carriage the wrong way after calibration."""
    cases = [(x.value, y.value) for x, y in AXES]
    got = node(f"""
        const out = [];
        for (const [x, y] of {json.dumps(cases)}) {{
          wizard.axes = {{ x_dir: x, y_dir: y }};
          for (const d of ["right", "left", "up", "down"]) {{ const m = machineMove(d, 10); out.push([m.dx, m.dy]); }}
        }}
        console.log(JSON.stringify(out));""")
    want = [list(jog_vector(AxesConfig(x_dir=x, y_dir=y), Direction(d), 10))
            for x, y in AXES for d in ("right", "left", "up", "down")]
    assert got == want


def test_the_measured_field_is_the_one_the_server_allows():
    """Driving from the parking corner to the far one, whatever way the motors are wired."""
    cases, want = [], []
    for (x, y), corner in itertools.product(AXES, Corner):
        # 140 x 180 mm on the sheet, parked at machine (5, -7)
        profile = MachineProfile(travel_x=140.0 if x.horizontal else 180.0, travel_y=180.0 if x.horizontal else 140.0,
                                 axes=AxesConfig(corner=corner, x_dir=x, y_dir=y))
        o = Orientation(profile, 140.0, 180.0)
        assert o.reach_page == (0.0, 0.0, 140.0, 180.0)
        far = o.to_machine(140.0 - o._corner[0], 180.0 - o._corner[1])
        cases.append([x.value, y.value, corner.value, {"x": 5, "y": -7}, {"x": 5 + far[0], "y": -7 + far[1]}])
        want.append({"width": 140, "height": 180})
    got = node(f"""
        const out = [];
        for (const [x, y, corner, park, far] of {json.dumps(cases)}) {{
          Object.assign(wizard, {{ axes: {{ x_dir: x, y_dir: y }}, corner }});
          out.push(measuredField(park, far));
        }}
        console.log(JSON.stringify(out));""")
    assert got == want


@pytest.mark.parametrize("here, ok, text", [
    ([100, 200], False, "wFieldNone"),          # pressed twice without moving
    ([95, 200], False, "wFieldNone"), ([80, 20], False, "wFieldNone"),
    ([130, 20], False, "wFieldWrong"), ([0, 230], False, "wFieldWrong"),
    ([78, 178], True, "wField"), ([0, 0], True, "wField")])
def test_the_field_counts_only_after_a_real_move(here, ok, text):
    got = node(f"""
        Object.assign(wizard, {{ axes: {{ x_dir: "right", y_dir: "down" }}, corner: "top-left", field: null,
                                far: {{ x: 100, y: 200 }}, here: {{ x: {here[0]}, y: {here[1]} }} }});
        t = (key) => key;
        console.log(JSON.stringify([fieldNow().ok, fieldText(fieldNow())]));""")
    assert got == [ok, text]


def test_answers_have_to_agree():
    sides = ["up", "left", "right", "down"]
    answers = [list(a) for a in itertools.product(sides, repeat=4)]
    got = node(f"console.log(JSON.stringify({json.dumps(answers)}.map((a) => contradiction(a) === null)))")
    accepted = [tuple(a) for a, ok in zip(answers, got) if ok]
    opposite = {"up": "down", "down": "up", "left": "right", "right": "left"}
    assert sorted(accepted) == sorted((x.value, opposite[x.value], y.value, opposite[y.value]) for x, y in AXES)


@pytest.mark.parametrize("answers, start_again_at", [
    (["left"], None), (["left", "right"], None), (["left", "right", "down"], None), (["left", "up"], 0),
    (["left", "left"], 0), (["left", "right", "left"], 0), (["left", "right", "up", "up"], 2)])
def test_a_contradiction_is_found_at_once(answers, start_again_at):
    got = node(f"console.log(JSON.stringify(contradiction({json.dumps(answers)})))")
    assert (got and got["from"]) == start_again_at
