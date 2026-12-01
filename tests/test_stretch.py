"""Stretching what stands on a sheet: where it is, how far it goes, and what the text says afterwards."""

import json
import re

import pytest
from test_app import http       # noqa: F401  (the fixture)
from test_web import node

from vecscribe.document import Kind, parse_markdown, parse_text_with_places
from vecscribe.profile import ProfileStore
from vecscribe.server import note_dict
from vecscribe.studio import Studio

QR = "```qr\nhttps://example.com\n```"
GRAPH = "```graph\ny = x^2\n```"
TABLE = "| а | б |\n|---|---|\n| 1 | 2 |"


@pytest.fixture
def studio(tmp_path, monkeypatch):
    monkeypatch.setenv("VECSCRIBE_HOME", str(tmp_path))
    return Studio(profiles=ProfileStore(tmp_path / "p.json"))


@pytest.fixture
def photo(studio):
    from io import BytesIO
    from PIL import Image
    out = BytesIO()
    Image.linear_gradient("L").resize((300, 200)).save(out, "PNG")
    return studio.add_picture(out.getvalue(), "hill.png")


def note(studio, text, **options):
    return note_dict(studio.note_text(text, "markdown", sheet="notebook", **options))


def inside(strokes, e, slack=0.6):
    xs, ys = [p for s in strokes for p in s[::2]], [p for s in strokes for p in s[1::2]]
    return [s for s in strokes if all(e["x"] - slack <= x <= e["x"] + e["width"] + slack for x in s[::2])
            and all(e["y"] - slack <= y <= e["y"] + e["height"] + slack for y in s[1::2])] if xs and ys else []


def stretched(text, e, **size):
    """What the page makes of the text."""
    size = {"width": e["width"], "height": e["height"], **size}
    return node(f"console.log(JSON.stringify(stretchText({json.dumps(text)}, {json.dumps(e)}, {json.dumps(size)})))")


# ---- where the elements are ------------------------------------------------------------------- #
def test_every_element_is_framed_and_comes_from_its_lines(studio, photo):
    text = f"# Тема\n\nСлова.\n\n{QR}\n\nЕщё слова\nи ещё.\n\n![подпись]({photo}){{width=50}}\n\n{GRAPH}\n\n{TABLE}\n\nКонец."
    found = note(studio, text)
    assert [e["kind"] for e in found["elements"]] == ["qr", "picture", "graph", "table"]
    lines = text.split("\n")
    for e, start in zip(found["elements"], ("```qr", "![подпись]", "```graph", "| а")):
        a, b = e["lines"]
        assert lines[a].startswith(start) and (b == len(lines) or not lines[b].strip())
        sheet = found["sheets"][e["sheet"]]
        ink = inside(sheet, e)
        assert len(ink) > 2, e["kind"]
        xs = [x for s in ink for x in s[::2]]
        assert min(xs) >= found["reach"][0] - 0.1 and max(xs) <= found["reach"][2] + 0.1
        assert e["least"] <= e["width"] <= e["most"] + 0.01 and e["height"] <= e["tallest"] + 0.01


def test_plain_text_has_no_elements(studio):
    assert note_dict(studio.note_text(QR, "plain", sheet="notebook"))["elements"] == []


def test_what_is_not_drawn_is_not_an_element(studio):
    found = note(studio, "```graph\ny = )(\n```\n\n![](missing.png)\n\n```qr\nhi\nwidth = 5\n```")
    assert found["elements"] == [] and found["problems"]


def test_a_table_on_two_sheets_has_two_frames_of_the_same_lines(studio):
    rows = "\n".join(f"| {n} | строка |" for n in range(40))
    found = note(studio, f"| n | t |\n|---|---|\n{rows}")
    tables = [e for e in found["elements"] if e["kind"] == "table"]
    assert len(tables) > 1 and {e["sheet"] for e in tables} == set(range(len(tables)))
    assert len({tuple(e["lines"]) for e in tables}) == 1 and all(e["columns"] == tables[0]["columns"] for e in tables)


@pytest.mark.parametrize("before", ["", "* пункт\n* ещё\n\n", "> цитата\n\n", "1. раз\n2. два\n\n$$\nx^2\n$$\n\n", "```\nкод\n\nещё код\n```\n\n"])
def test_lines_are_right_after_anything(studio, before):
    text = before + QR + "\n\n" + TABLE
    blocks, places = parse_text_with_places(text)
    assert [b.kind for b in blocks] == [b.kind for b in parse_markdown(text)]
    assert sorted(places) == list(range(len(blocks)))
    for n, (a, b) in places.items():
        there = "\n".join(text.split("\n")[a:b])
        assert all(word in there for word in re.findall(r"[а-яё]+", blocks[n].text)), (blocks[n].kind, there)
    found = note(studio, text)
    for e in found["elements"]:
        assert text.split("\n")[e["lines"][0]].strip() == {"qr": "```qr", "table": "| а | б |", "formula": "$$"}[e["kind"]]


def test_a_photo_that_is_the_whole_note_can_be_stretched(studio, tmp_path):
    from io import BytesIO
    from PIL import Image
    out = BytesIO()
    Image.linear_gradient("L").resize((300, 200)).save(out, "PNG")
    for size in (100, 50):
        e, = note_dict(studio.note_file(out.getvalue(), "a.png", sheet="notebook", photo={"mode": "lines", "size": size}))["elements"]
        assert e["kind"] == "photo" and e["lines"] is None
        assert e["most"] == pytest.approx(e["width"] * 100 / size, abs=0.01) and e["least"] == pytest.approx(e["most"] / 10, abs=0.01)


# ---- what the text says ------------------------------------------------------------------------- #
CASES = {
    "qr": (QR, {"width": 44, "height": 44}),
    "qr with a width": ("```qr\nhttps://example.com\nwidth = 25\n```", {"width": 44, "height": 44}),
    "qr with options first": ("```qr\nwidth=40\nlevel = H\nhttps://example.com\n```", {"width": 44, "height": 44}),
    "qr of a text that looks like a setting": ("```qr\nhttps://a.b\nwidth = 9\nhttps://c.d\n```", {"width": 50, "height": 50}),
    "graph": (GRAPH, {"width": 70, "height": 70}),
    "graph with a size": ("```graph\ny = x^2\nwidth = 60\nheight = 40\n```", {"width": 70, "height": 55}),
    "picture": ("![](photo){width=60 mode=lines}", {"width": 35}),
    "table": (TABLE, {"width": 60}),
    "formula": (r"$$\frac{a}{b}=x$$", {"width": 40}),
    "formula with a size": (r"$$\frac{a}{b}=x$${size=150}", {"width": 40}),
    "formula on lines": ("$$\n\\frac{a}{b}=x\n$$", {"width": 40}),
    "table with options": ("<!-- table: 20 * noheader -->\n" + TABLE, {"width": 60}),
}


@pytest.mark.parametrize("name", CASES)
def test_the_text_says_the_new_size_and_the_sheet_has_it(studio, photo, name):
    text, size = CASES[name]
    text = ("Слова перед ним.\n\n" + text + "\n\nСлова после.").replace("(photo)", f"({photo})")
    before, = [e for e in note(studio, text)["elements"]]
    after_text = stretched(text, before, **size)
    after, = [e for e in note(studio, after_text)["elements"]]
    assert after["kind"] == before["kind"] and after["width"] == pytest.approx(size["width"], abs=0.2)
    if before["kind"] == "graph":
        assert after["height"] == pytest.approx(size["height"], abs=0.2)
    assert parse_markdown(after_text)[0].text == "Слова перед ним." and parse_markdown(after_text)[-1].text == "Слова после."


def test_what_was_chosen_before_stays(studio, photo):
    text = f"![подпись]({photo}){{width=60 mode=waves align=right}}"
    e, = note(studio, text)["elements"]
    after = stretched(text, e, width=40)
    assert re.search(r"width=40\b", after) and "mode=waves" in after and "align=right" in after and "подпись" in after
    table = "<!-- table: 20 * noheader -->\n" + TABLE
    e, = note(studio, table)["elements"]
    assert "noheader" in stretched(table, e, width=50)


def test_a_qr_code_that_says_it_twice_is_changed_once_and_again(studio):
    text = "```qr\nhello\nwidth = 30\n```"
    for width in (35, 41, 52):
        e, = note(studio, text)["elements"]
        text = stretched(text, e, width=width)
    assert text.count("width") == 1 and "width = 52" in text


def test_the_content_of_a_qr_code_is_never_touched(studio):
    content = "https://a.b/?x=1\nwidth = 9 is content\nlevel = not\nhttps://c.d"
    e, = note(studio, f"```qr\n{content}\n```")["elements"]
    assert e["width"] > 9
    after = stretched(f"```qr\n{content}\n```", e, width=60)
    assert after == f"```qr\nwidth = 60\n{content}\n```"
    assert note(studio, after)["elements"][0]["width"] == 60


def test_text_that_changed_meanwhile_is_left_alone(studio, photo):
    e, = note(studio, QR)["elements"]
    for text in ("", "просто слова", "# заголовок\n\nслова"):
        assert stretched(text, e, width=50) is None
    picture, = note(studio, f"![]({photo})")["elements"]
    assert stretched("слова", picture, width=50) is None


# ---- how the grips move ------------------------------------------------------------------------- #
def size_of(e, grip, dx, dy=0.0):
    return node(f"console.log(JSON.stringify(stretchedSize({json.dumps(e)}, {json.dumps(grip)}, {dx}, {dy})))")


def element(kind="qr", align="left", width=40, height=40, **more):
    return {"kind": kind, "align": align, "x": 50, "y": 50, "width": width, "height": height, "least": 20, "most": 100, "tallest": 180,
            "columns": [], **more}


def test_a_grip_moves_the_edge_it_is_on():
    assert size_of(element(), "se", 10, 10)["width"] == 50
    assert size_of(element(), "sw", -10, 10)["width"] == 50
    assert size_of(element(align="center"), "se", 10, 0)["width"] == 60          # it grows to both sides
    assert size_of(element(align="right"), "sw", -10, 0)["width"] == 50


def test_the_shape_stays_and_the_limits_hold():
    e = element(height=60, tallest=90)
    big = size_of(e, "se", 1000, 0)
    assert big["width"] == 60 and big["height"] == 90                                # no higher than the sheet
    assert size_of(element(), "se", -1000, 0)["width"] == 20
    assert size_of(element(most=70), "se", 1000, 0)["width"] == 70


def test_a_graph_has_a_width_and_a_height_and_a_table_a_width():
    g = element("graph", width=60, height=40)
    assert size_of(g, "e", 15) == {"width": 75, "height": 40} and size_of(g, "s", 0, 15) == {"width": 60, "height": 55}
    assert size_of(g, "se", 15, 5) == {"width": 75, "height": 45}
    t = element("table", width=60, height=30)
    assert size_of(t, "e", 20, 50) == {"width": 80, "height": 30}


def test_a_corner_pulled_by_its_larger_move():
    assert size_of(element(), "se", 0, 20)["width"] == 60
    assert size_of(element(), "se", 5, 20)["width"] == 60


def test_a_move_is_drawn_where_the_layout_puts_it(studio, photo):
    """The frame that follows the pointer stands where the sheet then has it."""
    for align in ("left", "center", "right"):
        text = f"![]({photo}){{width=50 align={align}}}"
        e, = note(studio, text)["elements"]
        after, = note(studio, stretched(text, e, width=70))["elements"]
        place = node(f"console.log(JSON.stringify(stretchedPlace({json.dumps(e)}, {json.dumps({'width': 70, 'height': after['height']})})))")
        assert place["x"] == pytest.approx(after["x"], abs=0.1) and place["y"] == pytest.approx(after["y"], abs=0.1)


def test_the_page_is_told_the_elements(http):
    status, body = http("POST", "/api/note", {"text": QR, "format": "markdown", "sheet": "notebook"})[:2]
    assert status == 200 and [e["kind"] for e in body["elements"]] == ["qr"] and body["elements"][0]["lines"] == [0, 3]


# ---- formulas ------------------------------------------------------------------------------------ #
@pytest.mark.parametrize("said, scale", [("", 1.0), ("{size=200}", 2.0), (" { size = 50 % } ", 0.5), ("{size=10}", 0.5), ("{size=900}", 4.0)])
def test_a_formula_has_a_size(studio, said, scale):
    usual, = note(studio, r"$$\frac{a}{b}=x$$")["elements"]
    e, = note(studio, r"$$\frac{a}{b}=x$$" + said)["elements"]
    assert e["kind"] == "formula" and e["scale"] == scale and e["width"] == pytest.approx(usual["width"] * scale, rel=0.02)


@pytest.mark.parametrize("size", [50, 100, 200, 400])
def test_the_words_around_a_large_formula_do_not_touch_it(studio, size):
    found = note(studio, "Слова перед ней.\n\n" + r"$$\frac{a}{b}=\sqrt{x}$$" + f"{{size={size}}}\n\nСлова после неё, целая строка слов.")
    e, = found["elements"]
    sheet = found["sheets"][e["sheet"]]
    for s in sheet:
        ys = s[1::2]
        own = e["y"] - 0.01 <= min(ys) and max(ys) <= e["y"] + e["height"] + 0.01 and e["x"] - 0.01 <= min(s[::2]) and max(s[::2]) <= e["x"] + e["width"] + 0.01
        assert own or max(ys) <= e["y"] + 1e-6 or min(ys) >= e["y"] + e["height"] - 1e-6, (size, min(ys), max(ys), e["y"], e["height"])


@pytest.mark.parametrize("text", [r"$$a$$ и слова", r"$$a$${size=}", r"$$a$${size=abc}", r"$$a$${width=20}"])
def test_what_is_no_size_is_no_size(studio, text):
    assert not [e for e in note(studio, text)["elements"] if e["scale"] != 1.0]


def test_the_size_of_a_formula_survives_the_text(studio):
    from vecscribe.document import to_markdown
    text = r"$$\frac{a}{b}$${size=150}"
    assert to_markdown(parse_markdown(text)).strip() == text
    assert to_markdown(parse_markdown(r"$$\frac{a}{b}$$")).strip() == r"$$\frac{a}{b}$$"


def test_a_formula_at_its_usual_size_says_nothing(studio):
    e, = note(studio, r"$$\frac{a}{b}$${size=200}")["elements"]
    assert stretched(r"$$\frac{a}{b}$${size=200}", e, width=e["width"] / 2) == r"$$\frac{a}{b}$$"


# ---- at the left, in the middle, at the right ------------------------------------------------------ #
def aligned(text, e, side):
    return node(f"console.log(JSON.stringify(alignText({json.dumps(text)}, {json.dumps(e)}, {json.dumps(side)})))")


@pytest.mark.parametrize("what", ["qr", "graph", "picture"])
def test_an_element_is_moved_to_a_side_and_back(studio, photo, what):
    text = {"qr": QR, "graph": "```graph\ny = x\nwidth = 50\n```", "picture": f"![]({photo}){{width=40}}"}[what]
    e, = note(studio, text)["elements"]
    middle = e["x"]
    xs = {}
    for side in ("left", "right", "center"):
        changed = aligned(text, e, side)
        moved, = note(studio, changed)["elements"]
        xs[side] = moved["x"]
        assert moved["align"] == side and moved["width"] == e["width"]
        text, e = changed, moved
    assert xs["left"] < xs["center"] < xs["right"] and xs["center"] == pytest.approx(middle, abs=0.01)
    assert "align" not in text


def test_an_element_is_moved_to_the_side_it_is_nearer_to():
    e = {**element(width=40, align="center"), "most": 140, "x": 65}
    sides = [node(f"console.log(JSON.stringify(movedSide({json.dumps(e)}, {dx})))") for dx in (-60, -10, 0, 10, 60)]
    assert sides == ["left", "center", "center", "center", "right"]
    wide = {**element(width=140, align="center"), "most": 140, "x": 15}
    assert node(f"console.log(JSON.stringify(movedSide({json.dumps(wide)}, 50)))") == "center"       # nowhere to go


def test_a_line_of_a_qr_code_that_looks_like_an_alignment_is_content(studio):
    text = "```qr\nhttps://a.b\nalign = somewhere\n```"
    e, = note(studio, text)["elements"]
    assert e["align"] == "center" and "align = somewhere" in aligned(text, e, "left").split("\n")


# ---- columns -------------------------------------------------------------------------------------- #
def test_the_border_of_two_columns_moves(studio):
    text = "<!-- table: 20 30 40 noheader -->\n| а | б | в |\n|---|---|---|\n| 1 | 2 | 3 |"
    e, = note(studio, text)["elements"]
    assert e["columns"] == [20, 30, 40]
    size = size_of(e, "c1", 7)
    assert size["columns"] == [27, 23, 40] and size["width"] == e["width"]
    after = stretched(text, e, columns=size["columns"])
    assert after.startswith("<!-- table: 27 23 40 noheader -->") and note(studio, after)["elements"][0]["columns"] == [27, 23, 40]
    assert size_of(e, "c2", -1000)["columns"] == [20, 8, 62] and size_of(e, "c2", 1000)["columns"] == [20, 62, 8]


# ---- away with it, and back ------------------------------------------------------------------------ #
@pytest.mark.parametrize("block, kind", [(QR, "qr"), (GRAPH, "graph"), (TABLE, "table"), ("<!-- table: 20 30 -->\n" + TABLE, "table"),
                                         (r"$$\frac{a}{b}$${size=150}", "formula"), ("$$\na\n$$", "formula"), ("```qr\nhttps://a.b", "qr")])
@pytest.mark.parametrize("around", ["Слова.\n\n{}\n\nЕщё.", "{}", "Слова.\n{}\nЕщё.", "{}\n\nЕщё."])
def test_an_element_is_removed_and_nothing_else(studio, block, kind, around):
    if kind != "qr" or block.endswith("```") or around.endswith("{}") or around == "{}":
        text = around.format(block)
        e = next((e for e in note(studio, text)["elements"] if e["kind"] == kind), None)
        if e is None:           # a formula in the middle of a paragraph is none
            return
        after = node(f"console.log(JSON.stringify(removeText({json.dumps(text)}, {json.dumps(e)})))")
        assert note(studio, after["text"])["elements"] == [] and 0 <= after["start"] <= len(after["text"])
        for words in ("Слова.", "Ещё."):
            assert (words in text) == (words in after["text"])
        assert "\n\n\n" not in after["text"]


def test_the_lines_of_an_element_are_selected(studio):
    text = f"Слова.\n\n{QR}\n\nЕщё."
    e, = note(studio, text)["elements"]
    r = node(f"console.log(JSON.stringify(selectText({json.dumps(text)}, {json.dumps(e)})))")
    assert text[r["start"]:r["end"]] == QR


# ---- every block has its lines ---------------------------------------------------------------------- #
LONG = """# Первый заголовок

Абзац в две
строки подряд.
-> посередине <-
Ещё абзац.

* пункт один
  продолжение пункта
* пункт два
    1. вложенный

> цитата
> в две строки

```
код раз

код два
```

| имя | число |
|---|---|
| альфа | 1 |

## Второй заголовок
Последний абзац."""


def test_every_block_knows_its_lines():
    blocks, places = parse_text_with_places(LONG)
    lines = LONG.split("\n")
    assert sorted(places) == list(range(len(blocks)))
    last = 0
    for n, b in enumerate(blocks):
        a, e = places[n]
        assert 0 <= a < e <= len(lines) and a >= last - 5
        last = a
        there = "\n".join(lines[a:e]).lower()
        said = b.text if b.kind is not Kind.TABLE else " ".join(c.text for row in b.rows for c in row if c)
        assert all(word in there for word in re.findall(r"[а-яё]+", said.lower())), (b.kind, said, there)
    assert lines[places[next(n for n, b in enumerate(blocks) if b.text.startswith("Абзац в две"))][0]] == "Абзац в две"
    item = next(n for n, b in enumerate(blocks) if b.text.startswith("пункт один"))
    assert "продолжение" in lines[places[item][1] - 1]


# ---- a word of the sheet, in the text ---------------------------------------------------------------- #
def word_place(text, found, sheet, x, y):
    note_ = {k: found[k] for k in ("words", "places", "elements")}
    return node(f"console.log(JSON.stringify(wordInText({json.dumps(text)}, {json.dumps(note_)}, {sheet}, {x}, {y})))")


def center_of(found, word, n=0):
    w = [w for w in found["words"] if word in w[5]][n]
    return w[0], w[2] + w[4] / 2, w[3] - 1


def test_every_word_of_the_sheet_leads_to_itself(studio):
    found = note(studio, LONG)
    for w in found["words"]:
        bare = re.sub(r"[^\w]", "", w[5])
        if len(bare) < 3 or re.search(r"\d", bare) or not re.search(r"[а-яёА-ЯЁ]", bare):
            continue
        place = word_place(LONG, found, w[0], w[2] + w[4] / 2, w[3] - 1)
        assert place and bare.lower().strip("-")[:3] in LONG[place["start"]:place["end"]].lower(), (w, place)


def test_the_second_of_two_same_words_is_the_second(studio):
    text = "Кот спит. Кот ест. Кот поёт."
    found = note(studio, text)
    starts = [word_place(text, found, *center_of(found, "Кот", n))["start"] for n in range(3)]
    assert starts == [m.start() for m in re.finditer("Кот", text)]


def test_bold_and_lists_are_found_in_the_marked_text(studio):
    text = "* один **важное** слово\n* второе слово"
    found = note(studio, text)
    place = word_place(text, found, *center_of(found, "важное"))
    assert text[place["start"]:place["end"]] == "важное"
    place = word_place(text, found, *center_of(found, "слово", 1))
    assert place["start"] == text.rindex("слово")


def test_a_place_without_words_leads_nowhere(studio):
    found = note(studio, "Слово.")
    assert word_place("Слово.", found, 0, 100, 150) is None


def test_plain_text_leads_to_its_words_too(studio):
    text = "Первая строка.\n\nВторая строка."
    found = note_dict(studio.note_text(text, "plain", sheet="notebook"))
    place = word_place(text, found, *center_of(found, "Вторая"))
    assert text[place["start"]:place["end"]] == "Вторая"
    place = word_place(text, found, *center_of(found, "строка", 1))
    assert place["start"] == text.rindex("строка")


# ---- tables in the middle and at the right ------------------------------------------------------------ #
@pytest.mark.parametrize("side", ["left", "center", "right"])
def test_a_table_stands_at_a_side(studio, side):
    options = {"left": "", "center": "<!-- table: 20 20 center -->\n", "right": "<!-- table: 20 20 right noheader -->\n"}[side]
    text = options + TABLE
    e, = note(studio, text)["elements"]
    assert e["align"] == side
    xs = {"left": 15.0, "center": 15 + (142 - e["width"]) / 2, "right": 15 + 142 - e["width"]}[side]
    assert e["x"] == pytest.approx(xs, abs=0.2)
    from vecscribe.document import to_markdown
    blocks = parse_markdown(text)
    again = parse_markdown(to_markdown(blocks))
    assert again[0].align is blocks[0].align and blocks[0].align.value == side


def test_a_table_is_moved_to_the_right_and_back(studio):
    text = TABLE
    for side in ("right", "center", "left"):
        e, = note(studio, text)["elements"]
        text = aligned(text, e, side)
        assert note(studio, text)["elements"][0]["align"] == side
    assert "table:" not in text or "right" not in text and "center" not in text
    e, = note(studio, "<!-- table: 20 30 noheader -->\n" + TABLE)["elements"]
    moved = aligned("<!-- table: 20 30 noheader -->\n" + TABLE, e, "center")
    assert moved.startswith("<!-- table: 20 30 center noheader -->") or moved.startswith("<!-- table: 20 30 noheader center -->")
    assert note(studio, moved)["elements"][0]["columns"] == [20, 30]


def test_the_editor_keeps_the_side_of_a_table():
    text = "<!-- table: 20 30 right -->\n| а | б |\n|---|---|\n| 1 | 2 |"
    again = node(f"console.log(JSON.stringify(writeTable(tablesOf({json.dumps(text)})[0].model).join('\\n')))")
    assert again.startswith("<!-- table: 20 30 right -->")


def test_stretching_keeps_the_side_of_a_table(studio):
    text = "<!-- table: 20 30 right -->\n" + TABLE
    e, = note(studio, text)["elements"]
    after = stretched(text, e, width=60)
    assert note(studio, after)["elements"][0]["align"] == "right"
