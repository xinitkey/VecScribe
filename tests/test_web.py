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
SCRIPTS = ("i18n.js", "wizard.js", "tutorial.js", "table.js", "picture.js", "rest.js", "notify.js", "app.js")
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


def test_the_tab_title_follows_the_job():
    jobs = [
        {"running": True, "state": "running", "drawn": 21, "strokes": 50, "sent": 1, "total": 2},
        {"running": True, "state": "running", "drawn": 0, "strokes": 0, "sent": 1, "total": 4},
        {"running": True, "state": "running", "drawn": 0, "strokes": 0, "sent": 0, "total": 0},
        {"running": True, "state": "paused", "drawn": 21, "strokes": 50},
        {"running": True, "state": "held", "drawn": 21, "strokes": 50},
        {"running": False, "state": "done"},
        {"running": False, "state": "idle"},
    ]
    got = node(f"""
        const out = [];
        for (const lang_ of ["en", "ru"]) {{
          lang = lang_;
          for (const j of {json.dumps(jobs)}) out.push(jobTitle(j), jobTitle(j, true));
        }}
        console.log(JSON.stringify(out));""")
    assert got == [
        "42% · VecScribe", "42% · VecScribe", "25% · VecScribe", "25% · VecScribe", "0% · VecScribe", "0% · VecScribe",
        "Paused · VecScribe", "Paused · VecScribe", "Paused · VecScribe", "Paused · VecScribe",
        "VecScribe", "Done · VecScribe", "VecScribe", "Done · VecScribe",
        "42% · VecScribe", "42% · VecScribe", "25% · VecScribe", "25% · VecScribe", "0% · VecScribe", "0% · VecScribe",
        "Пауза · VecScribe", "Пауза · VecScribe", "Пауза · VecScribe", "Пауза · VecScribe",
        "VecScribe", "Готово · VecScribe", "VecScribe", "Готово · VecScribe"]


def test_only_a_finished_sheet_is_told_about():
    states = ["done", "failed", "stopped", "cancelled", "running", "paused", "idle"]
    got = node(f"""
        const out = [];
        for (const label of ["sheet", "outline"])
          for (const state_ of {json.dumps(states)}) out.push(worthTelling({{ state: state_, label }}));
        console.log(JSON.stringify(out));""")
    assert got == [True, True, True, False, False, False, False] + [False] * 7


def test_telling_never_throws_without_browser_features():
    got = node("""
        jobFinished({ state: "done", label: "x" }, {}, true);
        jobFinished({ state: "cancelled", label: "x" }, {}, true);
        showJobTitle({ running: false, state: "idle" });
        askForNotices().then((ok) => console.log(JSON.stringify(ok)));""")
    assert got is False


# ---- pictures in the text: the page and the server read the same line ------------------------------------ #
PICTURE_LINES = [
    "![](a.png)", "![cap](a.PNG)", "  ![cap](a.jpg){width=60}  ", "![c](a.jpg){width=60mm align=right mode=waves}",
    "![c](a.jpg){width=6,5 align=left}", "![c](a.jpg){width=-3}", "![c](a.jpg){width=0}", "![c](a.jpg){width=1e9}", "![c](a.jpg){align=up}",
    "![c](a.jpg){align=center}", "![c](http://x/a.jpg)", "![c](https://x/a.jpg)", "![c](a.txt)", "![c](a)", "![c](my file.png)", "![c](a.png){}",
    "![c](a.png){ width = 5 }", "![c](a.png){dark=10 dark=20}", "![c](a.png){bogus=1 thick=true rotate=90 detail=fine}", "![c [x]](a.png)",
    "text ![c](a.png)", "![c](a.png) text", "![c](a.png){width=60}{x}", "![c](dir/a.png)", "![c](a.svg){thick=false}", "![c](a.dxf){rotate=90}",
    "![](a.png){width=}", "![c](a.png){mode=}", "![c](a.heic)", "![c](a.pdf)", "![c](a.GIF)", "![c](a.tif)", "![c](a.TIFF)", "![c](a.webp)",
    "![c](a.bmp)", "![c](a.jpeg)", "![a](b.png){width=60 width=70}", "![подпись **x**](Мой-рисунок.png){width=60 dark=-10 detail=fine mode=waves rotate=90 thick=true align=right}",
    "[c](a.png)", "!(a.png)", "", "   ", "![c](a.png)\t", "![c](a.png){width=60 align=left mode=hatch dark=5 detail=coarse rotate=180 thick=false}",
]


def read_pictures(lines):
    from vecscribe.document.picture import picture_line
    got = node(f"console.log(JSON.stringify({json.dumps(lines)}.map((l) => pictureLine(l))))")
    return got, [picture_line(line) for line in lines]


def test_the_page_and_the_server_agree_on_what_is_a_picture_line():
    js, py = read_pictures(PICTURE_LINES)
    assert sum(p is not None for p in py) > 25 and sum(p is None for p in py) > 10
    for line, a, b in zip(PICTURE_LINES, js, py):
        assert (a is None) == (b is None), line
        if a:
            assert (a["caption"], a["name"]) == (b[0], b[1].name), line


def test_the_page_and_the_server_agree_on_the_options_of_a_picture():
    from vecscribe.document.picture import _DRAWING_SETTINGS, _PHOTO_SETTINGS
    js, py = read_pictures(PICTURE_LINES)
    for line, a, b in zip(PICTURE_LINES, js, py):
        if not a:
            continue
        known = {k: v for k, v in a["options"].items() if k in _PHOTO_SETTINGS | _DRAWING_SETTINGS and v}
        assert dict(b[1].options) == known, line
        assert b[2] == (a["options"]["align"] if a["options"].get("align") in ("left", "center", "right") else "center"), line
        raw = a["options"].get("width", "")
        if b[1].width is not None:
            assert b[1].width == pytest.approx(min(float(raw.removesuffix("mm").replace(",", ".")), 1000.0)), line
        else:
            assert not re.fullmatch(r"\d+(\.\d+)?(mm)?", raw) or float(raw.removesuffix("mm")) == 0, line


def test_a_picture_line_written_by_the_page_is_read_by_the_server_as_it_was():
    from vecscribe.document.picture import picture_line
    lines = [line for line in PICTURE_LINES if picture_line(line)]
    written = node(f"console.log(JSON.stringify({json.dumps(lines)}.map((l) => writePicture(pictureLine(l)))))")
    for line, again in zip(lines, written):
        assert picture_line(again) == picture_line(line), (line, again)
        assert read_pictures([again])[0][0]["name"] == picture_line(line)[1].name


def test_the_page_and_the_server_write_a_picture_line_the_same_way():
    from vecscribe.document.picture import picture_line, write_picture
    lines = [line.strip() for line in PICTURE_LINES if picture_line(line) and write_picture(*[picture_line(line)[1], picture_line(line)[0], picture_line(line)[2]]) == line.strip()]
    assert len(lines) > 12
    written = node(f"console.log(JSON.stringify({json.dumps(lines)}.map((l) => writePicture(pictureLine(l)))))")
    assert written == lines
    # what the server would write from what the page read, for every option the page knows
    options = {"width": "60", "dark": "-20", "detail": "fine", "mode": "shade", "rotate": "270", "thick": "false", "align": "right"}
    from vecscribe.document.model import Picture
    py = write_picture(Picture("a b.png".replace(" ", "-"), b"", 60.0, tuple(sorted((k, v) for k, v in options.items() if k not in ("width", "align")))), "x", "right")
    js = node(f"console.log(JSON.stringify(writePicture({{ caption: 'x', name: 'a-b.png', options: {json.dumps(options)} }})))")
    assert js == py == "![x](a-b.png){width=60 dark=-20 detail=fine mode=shade rotate=270 thick=false align=right}"


def test_the_page_keeps_a_caption_a_line_can_hold():
    from vecscribe.document.picture import picture_line
    got = node("console.log(JSON.stringify([writePicture({ caption: 'a [b]\\nc', name: 'a.png', options: {} }), "
               "writePicture({ caption: '', name: 'a.png', options: { align: 'center', width: '' } })]))")
    assert got == ["![a bc](a.png)", "![](a.png)"]
    assert picture_line(got[0])[0] == "a bc"


def test_the_pictures_of_a_text_are_found_where_the_server_finds_them():
    from vecscribe.document import Kind, parse_markdown
    text = ("# Тема\n\n![один](a.png){width=60}\n\nтекст ![не](b.png) тут\n\n![](c.svg)\n![два](d.jpg){align=right}\n"
            "```\n![в коде](e.png)\n```\n\n![x](http://x/y.png)\n\n![](f.txt)\n\n  ![с отступом](g.png)  \n")
    got = node(f"console.log(JSON.stringify(picturesOf({json.dumps(text)})))")
    lines = text.split("\n")
    assert [lines[p["at"]].strip() for p in got] == [
        "![один](a.png){width=60}", "![](c.svg)", "![два](d.jpg){align=right}", "![в коде](e.png)", "![с отступом](g.png)"]
    assert [p["name"] for p in got] == ["a.png", "c.svg", "d.jpg", "e.png", "g.png"]
    server = [b.picture.name for b in parse_markdown(text) if b.kind is Kind.PICTURE]
    assert server == ["a.png", "c.svg", "d.jpg", "g.png"]                  # a fence hides its lines from the server, the page lists every line
    assert node("console.log(JSON.stringify([picturesOf(''), picturesOf('abc'), picturesOf('\\n\\n')]))") == [[], [], []]


def test_a_picture_is_put_in_a_block_of_its_own_at_the_cursor():
    from vecscribe.document import Kind, parse_markdown
    line = "![](new.png)"
    texts = ["", "abc", "abc\ndef", "abc\n\ndef", "abc\n\n", "\n\n\n", "   ", "один абзац\nс двумя строками\n\nвторой", "# заголовок\n- пункт\n- пункт", "a\n![](old.png)\nb"]
    cases = [(t, c) for t in texts for c in sorted({0, 1, len(t) // 2, max(len(t) - 1, 0), len(t)})]
    got = node(f"console.log(JSON.stringify({json.dumps(cases)}.map(([t, c]) => putLine(t, c, {json.dumps(line)}))))")
    for (text, cursor), result in zip(cases, got):
        lines, before = result.split("\n"), text.split("\n")
        assert lines.count(line) == 1, (text, cursor)
        at = lines.index(line)
        assert 1 <= len(lines) - len(before) <= 3
        # what was written is there in the same order, around it
        rest = lines[:at] + lines[at + 1:]
        it = iter(rest)
        assert all(any(x == y for y in it) for x in before), (text, cursor, result)
        if at and any(before):
            assert not lines[at - 1].strip(), (text, cursor, result)
        if at + 1 < len(lines) and any(x.strip() for x in lines[at + 1:]):
            assert not lines[at + 1].strip(), (text, cursor, result)
        blocks = [b for b in parse_markdown(result) if b.kind is Kind.PICTURE]
        assert [b.picture.name for b in blocks].count("new.png") == 1
    # the paragraphs on both sides stay separate paragraphs
    blocks = parse_markdown(got[cases.index(("abc\ndef", 1))])
    assert [b.kind for b in blocks if b.kind is not Kind.BLANK] == [Kind.PARAGRAPH, Kind.PICTURE, Kind.PARAGRAPH]


# ---- a part of a sheet ---------------------------------------------------------------------------------- #
def test_the_middle_of_a_stroke_is_the_middle_of_its_box():
    strokes = [[], [3, 4], [0, 0, 4, 2, -2, 6], [1, 1, 1, 1], [10, 0, 0, 10], [-5, -5, -7, -9, -6, -2], [0.5, 0.25, 0.75, 0.5], [1e6, -1e6, -1e6, 1e6]]
    got = node(f"console.log(JSON.stringify({json.dumps(strokes)}.map(strokeMiddle)))")
    assert got[0] == [None, None]                          # no points, no middle
    for s, middle in zip(strokes[1:], got[1:]):
        xs, ys = s[0::2], s[1::2]
        assert middle == [(min(xs) + max(xs)) / 2, (min(ys) + max(ys)) / 2], s


def test_a_box_is_made_from_two_corners_whatever_the_order():
    corners = [([0, 0], [5, 7]), ([5, 7], [0, 0]), ([5, 0], [0, 7]), ([0, 7], [5, 0]), ([3, 3], [3, 3]), ([-2, -3], [-5, 4]), ([1.5, 2.5], [0.5, 9.5])]
    got = node(f"console.log(JSON.stringify({json.dumps(corners)}.map(([a, b]) => boxOf(a, b))))")
    assert got == [[min(a[0], b[0]), min(a[1], b[1]), max(a[0], b[0]), max(a[1], b[1])] for a, b in corners]
    assert got[0] == got[1] == got[2] == got[3] == [0, 0, 5, 7]


def test_a_stroke_is_inside_a_part_when_the_middle_of_it_is_and_the_edge_counts():
    import random
    rnd = random.Random(12)
    cases = []
    for _ in range(300):
        stroke = [round(rnd.uniform(-20, 120), 1) for _ in range(2 * rnd.randint(1, 6))]
        a, b = [round(rnd.uniform(-20, 120), 1) for _ in range(2)], [round(rnd.uniform(-20, 120), 1) for _ in range(2)]
        cases.append((stroke, [min(a[0], b[0]), min(a[1], b[1]), max(a[0], b[0]), max(a[1], b[1])]))
    cases += [([0, 0, 10, 10], [5, 5, 5, 5]), ([0, 0, 10, 10], [5, 5, 6, 6]), ([0, 0, 10, 10], [5.01, 5, 9, 9]), ([0, 0, 10, 10], [0, 0, 5, 5]),
              ([0, 0, 10, 10], [4.99, 4.99, 5, 5]), ([], [0, 0, 1, 1]), ([2, 2], [2, 2, 2, 2]), ([0, 0, 100, 0], [0, 0, 10, 10])]
    got = node(f"console.log(JSON.stringify({json.dumps(cases)}.map(([s, box]) => isInside(s, box))))")
    for (stroke, (x0, y0, x1, y1)), inside in zip(cases, got):
        if not stroke:
            assert inside is False
            continue
        x, y = (min(stroke[0::2]) + max(stroke[0::2])) / 2, (min(stroke[1::2]) + max(stroke[1::2])) / 2
        assert inside == (x0 <= x <= x1 and y0 <= y <= y1), (stroke, (x0, y0, x1, y1))
    assert 30 < sum(got) < 280                   # not a test of one answer


def test_a_label_tells_the_sheet_and_whether_it_was_a_part():
    labels = ["sheet 1", "sheet 3 part", "sheet 12", "sheet 120 part", "outline", "sheet", "sheet x", " sheet 3", "sheet 3 ", "sheet  3",
              "Sheet 3", "sheet 3 parts", "sheet 3part", "sheet 3 part ", "sheet -3", "sheet 3.5", "sheet 3\n", "", "лист 3", "sheet 1 part part"]
    got = node(f"console.log(JSON.stringify({json.dumps(labels)}.map(labelParts)))")
    assert dict(zip(labels, got)) == {
        "sheet 1": {"page": 1, "part": False}, "sheet 3 part": {"page": 3, "part": True}, "sheet 12": {"page": 12, "part": False},
        "sheet 120 part": {"page": 120, "part": True}, "outline": None, "sheet": None, "sheet x": None, " sheet 3": None, "sheet 3 ": None,
        "sheet  3": None, "Sheet 3": None, "sheet 3 parts": None, "sheet 3part": None, "sheet 3 part ": None, "sheet -3": None, "sheet 3.5": None,
        "sheet 3\n": None, "": None, "лист 3": None, "sheet 1 part part": None}


def test_text_can_be_read_wherever_a_photo_may_be():
    page = (WEB / "index.html").read_text("utf-8")
    photo = page[page.index('id="photoRow"'):page.index('id="readText"')]
    dialog = page[page.index('id="pictureDialog"'):].split("</dialog>")[0]
    assert "</section>" not in photo and 'id="pictureRead"' in dialog
    for name in ("readText", "pictureRead"):
        assert any(f'on("{name}", "click"' in (WEB / script).read_text("utf-8") for script in SCRIPTS)
