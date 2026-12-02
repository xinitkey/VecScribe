"""Note sources and notebook layout."""

import io
import random
import zipfile

import pytest

from vecscribe.document import (Align, DocumentError, Kind, load_document, parse_markdown,
                              parse_plain)
from vecscribe.document.mathtext import math_spans
from vecscribe.document.pdf import parse_pdf, trace_page
from vecscribe.layout.hyphenation import break_points
from vecscribe.layout.notebook import layout_note
from vecscribe.layout.sheets import SHEETS, HandStyle, SheetError, make_sheet, make_style
from vecscribe.fonts import FontLibrary
from vecscribe.layout.typeface import MAX_KERN, Typeface, kern

FONT = FontLibrary().get("caveat")
CALM = HandStyle(jitter=0.0)
WHOLE = HandStyle(jitter=0.0, hyphenate=False)
LOREM = ("Производной функции в точке называется предел отношения приращения функции к "
         "приращению аргумента, если этот предел существует. ")

def note(text, sheet="notebook", style=CALM, fmt=parse_markdown, **kw):
    return layout_note(fmt(text), make_sheet(sheet, kw), [FONT], style)


def ink(mark):
    return [p for stroke in mark for p in stroke]


def points(page):
    return [p for stroke in page.strokes for p in stroke]


# ---- sources ------------------------------------------------------------------- #
def test_plain_text_keeps_lines_and_alignment():
    b = parse_plain("-> Шапка ->\n\n-> Заголовок <-\nТекст\r\nЕщё\n\n")
    assert [(x.kind, x.align) for x in b] == [
        (Kind.PARAGRAPH, Align.RIGHT), (Kind.BLANK, Align.LEFT), (Kind.PARAGRAPH, Align.CENTER),
        (Kind.PARAGRAPH, Align.LEFT), (Kind.PARAGRAPH, Align.LEFT)]


def test_markdown_structure():
    kinds = [b.kind for b in parse_markdown(
        "# A\ntext\nmore\n\n- x\n- [ ] y\n\n> q\n\n---\n\n| a | b |\n|---|---|\n| 1 |\n\n```\ncode\n```\n")]
    kinds = [k for k in kinds if k is not Kind.BLANK]
    assert kinds == [Kind.HEADING, Kind.PARAGRAPH, Kind.LIST_ITEM, Kind.LIST_ITEM, Kind.QUOTE,
                     Kind.RULE, Kind.TABLE, Kind.CODE]


def test_markdown_inline_styles():
    spans = parse_markdown("a **b** *c* ~~d~~ `e*f*` [g](http://x) snake_case_name 2*3*4")[0].spans
    style = {s.text.strip(): (s.underline, s.wavy, s.strike) for s in spans}
    assert style["b"] == (True, False, False)
    assert style["c"] == (False, True, False)
    assert style["d"] == (False, False, True)
    assert "".join(s.text for s in spans) == "a b c d e*f* g snake_case_name 2*3*4"


def test_markdown_never_hangs_or_crashes_on_noise():
    rnd = random.Random(5)
    alphabet = "*_`~[]()#>|-+.!$\\ \nабв1"
    for _ in range(300):
        parse_markdown("".join(rnd.choice(alphabet) for _ in range(120)))


@pytest.mark.parametrize("source, text", [
    (r"\frac{a+b}{2}", "(a + b)/2"), (r"\sqrt{x}", "√x"), (r"\frac{\Delta y}{\Delta x}", "Δy/Δx"),
    (r"a \leq b", "a ≤ b"), (r"\alpha\beta", "αβ"), (r"\unknown x", r"\unknownx"), ("x_{10}^2", "x_10^2"),
])
def test_math_text(source, text):
    assert "".join(s.text for s in math_spans(source)) == text


def test_a_lone_script_is_a_small_letter_of_the_text():
    assert [(s.text, s.shift, s.math) for s in math_spans("^{2}")] == [("2", 1, None)]
    assert [(s.text, s.shift, s.math) for s in math_spans("_i")] == [("i", -1, None)]


def docx(body):
    w = "http://schemas.openxmlformats.org/wordprocessingml/2006/main"
    buf = io.BytesIO()
    with zipfile.ZipFile(buf, "w") as z:
        z.writestr("word/document.xml",
                   f'<w:document xmlns:w="{w}"><w:body>{body}</w:body></w:document>')
    return buf.getvalue()


def test_docx():
    data = docx('<w:p><w:pPr><w:pStyle w:val="Heading1"/></w:pPr><w:r><w:t>T</w:t></w:r></w:p>'
                '<w:p><w:pPr><w:jc w:val="right"/></w:pPr><w:r><w:rPr><w:b/></w:rPr><w:t>bold</w:t></w:r></w:p>'
                '<w:tbl><w:tr><w:tc><w:p><w:r><w:t>1</w:t></w:r></w:p></w:tc></w:tr></w:tbl>')
    blocks = load_document(data, "a.docx")
    # style names come from styles.xml; without it the id is used
    assert [b.kind for b in blocks] == [Kind.HEADING, Kind.PARAGRAPH, Kind.TABLE]
    assert blocks[1].align is Align.RIGHT and blocks[1].spans[0].underline
    assert blocks[2].rows[0][0].text == "1"


def test_docx_rejects_entities_and_garbage():
    w = io.BytesIO()
    with zipfile.ZipFile(w, "w") as z:
        z.writestr("word/document.xml", '<!DOCTYPE a [<!ENTITY x "y">]><a/>')
    for data in (w.getvalue(), b"not a zip"):
        with pytest.raises(DocumentError):
            load_document(data, "a.docx")


def test_text_files_in_old_encodings():
    for enc in ("utf-8", "utf-8-sig", "cp1251", "utf-16"):
        assert load_document("Привет".encode(enc), "a.txt")[0].text == "Привет"
    with pytest.raises(DocumentError):
        load_document(b"", "a.exe")


# ---- pdf --------------------------------------------------------------------------- #
@pytest.fixture(scope="module")
def pdf_bytes():
    pytest.importorskip("pypdfium2")
    from matplotlib import rc_context
    from matplotlib.backends.backend_pdf import PdfPages
    from matplotlib.figure import Figure
    buf = io.BytesIO()
    # type 42: older matplotlib draws Cyrillic as pictures in its default type 3
    with rc_context({"pdf.fonttype": 42}), PdfPages(buf) as out:
        for n in (1, 2):
            fig = Figure(figsize=(8.27, 11.69))
            fig.text(0.1, 0.92, f"Страница {n}", size=22)
            for i, line in enumerate(["Первая строка абзаца, которая идёт до самого края стра-",
                                      "ницы и продолжается на следующей строке без разрыва тут.",
                                      "Конец."]):
                fig.text(0.1, 0.85 - 0.02 * i, line, size=11)
            fig.text(0.1, 0.70, "Второй абзац.", size=11)
            out.savefig(fig)
    return buf.getvalue()


def test_pdf_text_is_reflowed(pdf_bytes):
    blocks = parse_pdf(pdf_bytes, pages=[2])
    assert blocks[0].kind is Kind.HEADING and blocks[0].text == "Страница 2"
    assert blocks[1].text == ("Первая строка абзаца, которая идёт до самого края страницы и "
                              "продолжается на следующей строке без разрыва тут. Конец.")
    assert blocks[2].text == "Второй абзац."
    assert len(parse_pdf(pdf_bytes)) == 6


def test_pdf_page_out_of_range(pdf_bytes):
    with pytest.raises(DocumentError, match="2 pages"):
        parse_pdf(pdf_bytes, pages=[3])
    with pytest.raises(DocumentError):
        parse_pdf(b"%PDF-nonsense")


def test_pdf_page_can_be_traced(pdf_bytes):
    strokes, scale = trace_page(pdf_bytes, 1, 165, 205)
    assert 0.6 < scale < 0.8      # A4 shrunk onto the notebook sheet
    xs = [x for s in strokes for x, _ in s]
    ys = [y for s in strokes for _, y in s]
    assert len(strokes) > 50 and min(xs) >= 0 and max(xs) <= 165 and max(ys) <= 205


# ---- hyphenation ------------------------------------------------------------------- #
@pytest.mark.parametrize("word, allowed", [
    ("командиром", {"ко-мандиром", "коман-диром", "команди-ром"}),
    ("посещению", {"по-сещению", "посе-щению", "посеще-нию"}),
    ("подъезд", {"подъ-езд"}), ("ОРСО", set()), ("я", set()), ("стр", set()),
])
def test_hyphenation(word, allowed):
    got = {f"{word[:i]}-{word[i:]}" for i in break_points(word)}
    assert allowed <= got
    if not allowed:
        assert not got
    for g in got:
        a, b = g.split("-")
        assert len(a) >= 2 and len(b) >= 2 and b[0] not in "ьъй"


# ---- typeface -------------------------------------------------------------------------- #
def test_typeface_normalises_the_font():
    face = Typeface([FONT])
    o, p = face.glyph("о"), face.glyph("П")
    ys = [y for s in o.strokes for _, y in s]
    assert max(ys) == pytest.approx(0, abs=0.1) and min(ys) == pytest.approx(-1, abs=0.1)
    assert min(y for s in p.strokes for _, y in s) < -1.2
    assert min(x for s in o.strokes for x, _ in s) == 0
    for ch in "→≤≥≠≈×÷±√°∞∑∫∈∅αβγδελμπρσφωΔΩ":
        assert face.glyph(ch), ch
    assert face.glyph("漢") is None and face.missing == {"漢"}


def test_kerning_closes_holes_but_never_overlaps_facing_ink():
    face = Typeface([FONT])
    g = face.glyph
    assert kern(g("Г"), g("о")) > 0.1          # the bar of Г hangs over о
    for a, b in ("мм", "ши", "пи"):
        assert kern(g(a), g(b)) < 0.12         # upright neighbours keep their distance
    for a in "АБВГДЖПРТУФабвгдёжзийкуфщ":
        for b in "АОТаовжхсу.,":
            assert 0 <= kern(g(a), g(b)) <= MAX_KERN


# ---- layout ------------------------------------------------------------------------------ #
def baselines(page, letter_count=None):
    return sorted({round(max(y for _, y in ink(p)) / 5) * 5 for p in page.marks})


def test_text_sits_on_the_grid_every_second_line():
    r = note("омомо " * 60, style=WHOLE)     # letters without descenders
    for path in r.pages[0].marks:
        bottom = max(y for _, y in ink(path))
        nearest = round(bottom / 5) * 5
        assert abs(bottom - nearest) < 0.3
    rows = baselines(r.pages[0])
    assert all(b - a == 10 for a, b in zip(rows, rows[1:]))


def test_grid_offset_and_dense_lines():
    r = note("омомо " * 60, sheet="notebook-dense", style=WHOLE, grid_y=2.0)
    bottoms = {round(max(y for _, y in ink(p))) for p in r.pages[0].marks}
    assert all(b % 5 == 2 for b in bottoms)
    assert sorted(bottoms)[1] - sorted(bottoms)[0] == 5


@pytest.mark.parametrize("sheet", sorted(SHEETS))
@pytest.mark.parametrize("jitter", [0.0, 2.0])
def test_everything_stays_on_the_sheet(sheet, jitter):
    r = note("# Заголовок\n\n" + LOREM * 30 + "\n\n| a | b |\n|-|-|\n| " + LOREM + " | x |\n",
             sheet=sheet, style=HandStyle(jitter=jitter, slant=20))
    spec = SHEETS[sheet]
    for page in r.pages:
        for x, y in points(page):
            assert 0 <= x <= spec.width and 0 <= y <= spec.height


@pytest.mark.parametrize("sheet", sorted(SHEETS))
@pytest.mark.parametrize("jitter", [0.0, 2.0])
def test_everything_stays_within_the_plotters_reach(sheet, jitter):
    spec = make_sheet(sheet, {"mirror": True}).within((0, 0, 140, 180))
    blocks = parse_markdown("# Заголовок\n\n" + LOREM * 30 + "\n\n---\n\n- " + LOREM + "\n\n> " + LOREM
                            + "\n\n| a | b |\n|-|-|\n| " + LOREM + " | x |\n")
    r = layout_note(blocks, spec, [FONT], HandStyle(jitter=jitter, slant=20))
    x1, y1 = min(140, spec.width), min(180, spec.height)
    squeezed = 0
    for page in r.pages:
        for x, y in points(page):
            assert 0 <= x <= x1 and 0 <= y <= y1
            squeezed += x == x1 or y == y1
    # the clamp is a last resort, not how the text is made to fit
    assert squeezed < 0.002 * sum(len(points(p)) for p in r.pages) + 12
    assert min(len(r.pages), 2) == 2


def ink_start(page):
    return min(x for x, _ in points(page)), min(y for _, y in points(page))


@pytest.mark.parametrize("jitter", [0.0, 0.5])
def test_from_zero_starts_in_the_corner_and_stays_on_the_grid(jitter):
    r = note("Слово за словом. " * 120, style=HandStyle(jitter=jitter), from_zero=True)
    assert len(r.pages) > 1
    for page in r.pages:
        x, y = ink_start(page)
        assert 0 <= x < 1 and 0 <= y < 1.2
    flat = note("омомо " * 40, style=WHOLE, from_zero=True)
    assert {round(max(y for _, y in ink(p))) % 10 for p in flat.pages[0].marks} == {5}


@pytest.mark.parametrize("text", ["Производной функции ", "Йод и Ёлка ", "Слово за словом "])
def test_from_zero_has_no_gap_above_and_the_next_lines_are_on_the_grid(text):
    page = note(text * 30, style=HandStyle(jitter=0.5, hyphenate=False), from_zero=True).pages[0]
    assert min(y for _, y in points(page)) < 0.8
    letters = [p for p in page.marks if min(y for _, y in ink(p)) > 12]   # below the first line
    bottoms = sorted(round(max(y for _, y in ink(p)), 1) for p in letters)
    on_grid = [b for b in bottoms if min(b % 10, 10 - b % 10) > 4.4]        # 5, 15, 25 ...
    assert len(on_grid) > 0.6 * len(bottoms)


def test_from_zero_drops_only_the_first_indent_and_keeps_the_right_margin():
    r = note("\n\nПервый абзац.\n\nВторой абзац.", from_zero=True)
    rows = {}
    for p in r.pages[0].marks:
        rows.setdefault(round(min(y for _, y in ink(p)) / 10), []).append(min(x for x, _ in ink(p)))
    starts = [min(v) for _, v in sorted(rows.items())]
    assert starts[0] < 1 and 9 < starts[1] < 12
    wide = note(LOREM * 5, from_zero=True, right=30)
    assert max(x for x, _ in points(wide.pages[0])) < 165 - 30 + 2


@pytest.mark.parametrize("text", ["# ЙОД", "Йод и Ёлка", "- Йод", "1. Ёж"])
@pytest.mark.parametrize("jitter", [0.0, 1.0])
def test_tall_letters_of_the_first_line_are_not_cut(text, jitter):
    style = HandStyle(jitter=jitter)
    shape = lambda r: [[(round(x - ink(p)[0][0], 3), round(y - ink(p)[0][1], 3)) for x, y in ink(p)]
                       for p in r.pages[0].marks]
    tight = note(text, style=style, from_zero=True)
    roomy = note(text, style=style, top=40, left=40)
    assert min(y for _, y in points(tight.pages[0])) >= 0
    for a, b in zip(shape(tight), shape(roomy)):
        assert [y for _, y in a] == pytest.approx([y for _, y in b], abs=0.02)


def test_reach_too_small_for_text_is_refused():
    with pytest.raises(SheetError, match="reach"):
        make_sheet("notebook", {}).within((0, 0, 25, 100))


def test_text_respects_margins():
    spec = make_sheet("notebook", {"left": 30, "right": 25})
    r = layout_note(parse_markdown(LOREM * 5), spec, [FONT], CALM)
    xs = [x for x, _ in points(r.pages[0])]
    assert min(xs) > 29 and max(xs) < 165 - 25 + 2    # the slant leans out a little


def test_mirrored_margins_alternate():
    r = note(LOREM * 60, left=30, right=8, mirror=True)
    assert min(x for x, _ in points(r.pages[0])) > 29
    assert min(x for x, _ in points(r.pages[1])) < 12


def test_long_text_flows_over_pages_without_losing_letters():
    text = LOREM * 40
    r = note(text, style=WHOLE)
    assert len(r.pages) > 2
    letters = sum(1 for c in text if not c.isspace())
    assert sum(len(p.marks) for p in r.pages) == letters


def test_wrapping_hyphenates_with_a_visible_hyphen():
    plain = note(LOREM * 10, style=WHOLE)
    hyph = note(LOREM * 10, style=CALM)
    assert sum(len(p.marks) for p in hyph.pages) > sum(len(p.marks) for p in plain.pages)


def test_word_longer_than_the_sheet_is_split():
    r = note("о" * 300, style=WHOLE)
    assert sum(len(p.marks) for p in r.pages) == 300
    assert max(x for x, _ in points(r.pages[0])) < 160


def test_heading_is_not_left_alone_at_the_bottom():
    spec = SHEETS["notebook"]
    for filler in range(10, 20):
        r = note("\n\n".join(["ом"] * filler) + "\n\n## Заголовок\n\nтекст")
        heading_page = max(i for i, p in enumerate(r.pages))
        last = [y for _, y in points(r.pages[0])]
        assert heading_page in (0, 1) and max(last) <= spec.height - spec.bottom + 1.5


def test_layout_is_reproducible_by_seed():
    a, b = (note(LOREM, style=HandStyle(seed=4)) for _ in range(2))
    c = note(LOREM, style=HandStyle(seed=5))
    assert points(a.pages[0]) == points(b.pages[0]) != points(c.pages[0])


def test_missing_characters_are_reported():
    assert note("ом 漢 ом").missing == ["漢"]


def test_scripts_are_smaller_and_shifted():
    base = note("о").pages[0].marks[0]
    sup = note("$о^о$").pages[0].marks[1]
    h = lambda p: max(y for _, y in ink(p)) - min(y for _, y in ink(p))
    assert h(sup) == pytest.approx(0.6 * h(base), rel=0.05)
    assert max(y for _, y in ink(sup)) < max(y for _, y in ink(base))


def test_empty_note_is_one_empty_page():
    r = note("")
    assert len(r.pages) == 1 and not r.pages[0].marks


@pytest.mark.parametrize("bad", [{"width": 5}, {"line_step": 0}, {"left": 160}, {"nope": 1},
                                 {"cell": "x"}, {"top": float("nan")}])
def test_bad_sheets_are_refused(bad):
    with pytest.raises(SheetError):
        make_sheet("notebook", bad)


@pytest.mark.parametrize("sheet", list(SHEETS))
def test_settings_of_every_sheet_keep_their_fractions(sheet):
    """A4, A5 and the spiral notebooks are written with whole numbers; what is set on them must not be cut off."""
    values = {"width": 150.5, "height": 199.25, "left": 12.5, "right": 7.5, "top": 11.75, "bottom": 9.5, "line_step": 8.5, "cell": 4.5}
    spec = make_sheet(sheet, {**values, "skip": "2", "mirror": True})
    assert {name: getattr(spec, name) for name in values} == values
    assert type(spec.skip) is int and spec.skip == 2 and spec.mirror is True
    assert make_sheet(sheet, {"left": "12.5"}).left == 12.5


def test_bad_styles_are_refused():
    for bad in ({"x_height": 0}, {"slant": 80}, {"jitter": -1}):
        with pytest.raises(SheetError):
            make_style(bad)


@pytest.mark.parametrize("font", [f.id for f in FontLibrary().list() if f.bundled])
def test_points_stand_clear_of_the_figures_around_them(font):
    spec = make_sheet("a4", {"width": 200, "height": 60, "from_zero": False})
    page = layout_note(parse_plain("01.11,26:04"), spec, FontLibrary().chain(font), HandStyle(jitter=0, slant=0)).pages[0]
    marks = sorted(((min(x for x, _ in ink(m)), max(x for x, _ in ink(m))) for m in page.marks), key=lambda m: m[0])
    assert len(marks) == 11
    for i in (2, 5, 8):             # . , :
        before, sign, after = marks[i - 1], marks[i], marks[i + 1]
        assert sign[0] > before[1] - 0.35 and after[0] > (sign[0] + sign[1]) / 2 + 0.1, (font, i, before, sign, after)
