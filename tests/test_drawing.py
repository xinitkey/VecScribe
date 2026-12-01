"""Engineering drawings: true to scale, line types, lettering, what is refused."""

import io
import math

import ezdxf
import pytest

from vecscribe import cli
from vecscribe.document import DocumentError
from vecscribe.document.drawing import PEN_STEP, DrawingOptions, dashed, draw_drawing
from vecscribe.fonts import TECHNICAL_FONT, FontLibrary
from vecscribe.profile import ProfileStore
from vecscribe.studio import Studio

THIN = DrawingOptions(scale=1, thick=False)
TWICE = DrawingOptions(scale=1)


@pytest.fixture(scope="module")
def draw():
    fonts = FontLibrary().chain(TECHNICAL_FONT)
    return lambda data, name, options=THIN, w=120, h=120, page=1: draw_drawing(data, name, options, fonts, w, h, page)


def dxf(build, units=4):
    doc = ezdxf.new("R2010", setup=True)
    doc.units = units
    build(doc.modelspace(), doc)
    out = io.StringIO()
    doc.write(out)
    return out.getvalue().encode()


def svg(body, width="100mm", height="80mm", box="0 0 100 80"):
    return (f'<svg xmlns="http://www.w3.org/2000/svg" width="{width}" height="{height}" viewBox="{box}">'
            f'<g fill="none" stroke="black" stroke-width="0.3">{body}</g></svg>').encode()


def pdf(content, width=200, height=150):
    """A one-page PDF in millimetres."""
    stream = f"2.834645669 0 0 2.834645669 0 0 cm 0.3 w\n{content}".encode()
    parts = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
             b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 %d %d]/Contents 4 0 R/Resources<</Font<</F 5 0 R>>>>>>"
             % (width * 72 / 25.4, height * 72 / 25.4),
             b"<</Length %d>>stream\n%s\nendstream" % (len(stream), stream),
             b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"]
    out, places = b"%PDF-1.4\n", []
    for n, part in enumerate(parts, 1):
        places.append(len(out))
        out += b"%d 0 obj%s endobj\n" % (n, part)
    start = len(out)
    out += b"xref\n0 %d\n0000000000 65535 f \n" % (len(parts) + 1) + b"".join(b"%010d 00000 n \n" % p for p in places)
    return out + b"trailer<</Size %d/Root 1 0 R>>startxref\n%d\n%%%%EOF" % (len(parts) + 1, start)


def frame(m):
    m.add_lwpolyline([(0, 0), (100, 0), (100, 80), (0, 80)], close=True)


def box(strokes):
    xs, ys = zip(*(p for s in strokes for p in s))
    return min(xs), min(ys), max(xs), max(ys)


def length(strokes):
    return sum(math.dist(a, b) for s in strokes for a, b in zip(s, s[1:]))


# ---- scale ---------------------------------------------------------------------------------- #
RECT = {"a.dxf": dxf(lambda m, d: m.add_lwpolyline([(10, 10), (90, 10), (90, 70), (10, 70)], close=True)),
        "a.svg": svg('<rect x="10" y="10" width="80" height="60"/>'),
        "a.pdf": pdf("10 10 80 60 re S")}


@pytest.mark.parametrize("name", RECT)
@pytest.mark.parametrize("scale", [0.5, 1, 1.5])
def test_drawings_are_true_to_scale(draw, name, scale):
    d = draw(RECT[name], name, DrawingOptions(scale=scale, thick=False), 143, 188)
    assert d.scale == scale and (d.width, d.height) == pytest.approx((80 * scale, 60 * scale), abs=0.02)
    assert box(d.strokes) == pytest.approx((0, 0, 80 * scale, 60 * scale), abs=0.02)
    assert length(d.strokes) == pytest.approx(280 * scale, abs=0.1)


@pytest.mark.parametrize("name", RECT)
def test_fit_uses_the_whole_room(draw, name):
    d = draw(RECT[name], name, DrawingOptions(thick=False), 120, 188)
    assert (d.width, d.height, d.scale) == pytest.approx((120, 90, 1.5), abs=0.01)
    d = draw(RECT[name], name, DrawingOptions(rotate=90, thick=False), 60, 80)
    assert (d.width, d.height) == pytest.approx((60, 80), abs=0.01)


@pytest.mark.parametrize("turn, corner", [(0, (0, 0)), (90, (80, 0)), (180, (100, 80)), (270, (0, 100))])
def test_rotation_is_clockwise(draw, turn, corner):
    mark = svg('<rect x="0" y="0" width="100" height="80"/><path d="M0 0l3 3"/>')     # top left
    d = draw(mark, "a.svg", DrawingOptions(scale=1, rotate=turn, thick=False))
    assert any(p == pytest.approx(corner, abs=0.01) for p in min(d.strokes, key=lambda s: length([s])))


@pytest.mark.parametrize("units, factor", [(4, 1), (5, 10), (1, 25.4), (0, 1)])
def test_dxf_units(draw, units, factor):
    d = draw(dxf(lambda m, d: m.add_line((0, 0), (4, 3)), units), "a.dxf")
    assert (d.width, d.height) == pytest.approx((4 * factor, 3 * factor))


def test_svg_units_and_transformations(draw):
    inch = draw(svg('<path d="M0 0H1V1"/>', "1in", "1in", "0 0 1 1"), "a.svg")
    assert (inch.width, inch.height) == pytest.approx((25.4, 25.4), abs=0.01)
    turned = draw(svg('<ellipse cx="50" cy="40" rx="30" ry="5" transform="rotate(90 50 40)"/>'), "a.svg")
    assert (turned.width, turned.height) == pytest.approx((10, 60), abs=0.1)


def test_a_drawing_too_large_for_its_scale_is_refused(draw):
    with pytest.raises(DocumentError, match="at most 0.5") as e:
        draw(RECT["a.dxf"], "a.dxf", THIN, 40, 100)
    assert e.value.code == "drawing_large" and e.value.values == {"size": "80×60", "room": "40×100", "most": "1:2"}


# ---- lines ------------------------------------------------------------------------------------ #
@pytest.mark.parametrize("data, name", [
    (dxf(lambda m, d: m.add_circle((50, 50), 30)), "a.dxf"),
    (svg('<circle cx="50" cy="40" r="30"/>'), "a.svg"),
    (svg('<path d="M20 40A30 30 0 1 1 80 40A30 30 0 1 1 20 40"/>'), "a.svg"),
    (pdf("80 50 m 80 66.5685 66.5685 80 50 80 c 33.4315 80 20 66.5685 20 50 c 20 33.4315 33.4315 20 50 20 c "
         "66.5685 20 80 33.4315 80 50 c S"), "a.pdf")])
def test_curves_are_round(draw, data, name):
    strokes = draw(data, name).strokes
    for s in strokes:
        for (x0, y0), (x1, y1) in zip(s, s[1:]):
            assert math.dist((30, 30), ((x0 + x1) / 2, (y0 + y1) / 2)) == pytest.approx(30, abs=0.07)
    assert length(strokes) == pytest.approx(2 * math.pi * 30, rel=0.005)


def centre_line(m, d):
    d.linetypes.add("GOST4", [16, 10, -2, 2, -2])
    m.add_line((0, 0), (80, 0), dxfattribs={"linetype": "GOST4"})


@pytest.mark.parametrize("data, name", [
    (dxf(centre_line), "a.dxf"),
    (svg('<path d="M0 10H80" stroke-dasharray="10 2 2 2"/>'), "a.svg"),
    (svg('<g transform="scale(2)"><path d="M0 10H40" stroke-dasharray="5,1,1,1"/></g>'), "a.svg"),
    (pdf("[10 2 2 2] 0 d 0 10 m 80 10 l S"), "a.pdf")])
def test_line_types_are_dashes(draw, data, name):
    strokes = draw(data, name).strokes
    assert len(strokes) in (10, 11) and length(strokes) == pytest.approx(60, abs=3)


@pytest.mark.parametrize("pattern, offset, lengths", [
    ([3, 1], 0, [3, 3, 2]), ([3, 1], 2, [1, 3, 3]), ([3, 1], 3.5, [3, 3, 1.5]),
    ([2], 0, [2, 2, 2]), ([20, 5], 0, [10]), ([], 0, [10]), ([0, 0], 0, [10]), ([5, 0], 0, [10])])
def test_dashes(pattern, offset, lengths):
    parts = dashed([(0, 0), (4, 0), (10, 0)], pattern, offset)
    assert [round(length([p]), 6) for p in parts] == lengths


def test_fine_dashes_are_coarsened_until_they_show(draw):
    fine = draw(svg('<path d="M0 10H80" stroke-dasharray="0.5 0.25"/>'), "a.svg").strokes
    assert len(fine) in (26, 27) and min(b[0][0] - a[-1][0] for a, b in zip(fine, fine[1:])) == pytest.approx(1, abs=0.01)
    small = draw(svg('<path d="M0 10H80" stroke-dasharray="4 2"/>'), "a.svg", DrawingOptions(scale=0.1)).strokes
    assert min(b[0][0] - a[-1][0] for a, b in zip(small, small[1:])) == pytest.approx(1, abs=0.01)


def test_a_dash_on_a_curve_is_one_stroke(draw):
    def build(m, d):
        d.linetypes.add("D", [9, 6, -3])
        m.add_circle((50, 50), 30, dxfattribs={"linetype": "D"})
    strokes = draw(dxf(build), "a.dxf").strokes
    assert len(strokes) in (21, 22) and length(strokes) == pytest.approx(126, abs=7)


def weights(*pairs):
    def build(m, d):
        for y, weight in pairs:
            m.add_line((0, y), (80, y), dxfattribs={"lineweight": weight})
    return dxf(build)


def test_thick_lines_are_drawn_twice(draw):
    data = weights((0, 70), (20, 25))
    d = draw(data, "a.dxf", TWICE)
    ys = sorted(round(s[0][1], 3) for s in d.strokes)
    assert len(ys) == 3 and ys[2] - ys[1] == pytest.approx(PEN_STEP, abs=1e-3)
    assert (d.width, d.height) == pytest.approx((80 + PEN_STEP, 20 + PEN_STEP))
    assert box(d.strokes)[1] >= 0 and box(d.strokes)[3] <= d.height + 1e-9
    assert len(draw(data, "a.dxf").strokes) == 2
    assert len(draw(weights((0, 70), (20, 70)), "a.dxf", TWICE).strokes) == 2      # nothing to set off


def test_the_second_pass_keeps_its_distance_at_corners(draw):
    def build(m, d):
        m.add_lwpolyline([(0, 0), (60, 0), (60, 40), (0, 40)], close=True, dxfattribs={"lineweight": 100})
        m.add_line((5, 5), (6, 5), dxfattribs={"lineweight": 18})
    strokes = draw(dxf(build), "a.dxf", TWICE).strokes
    outer, inner = sorted((s for s in strokes if length([s]) > 50), key=lambda s: -length([s]))[:2]
    assert length([outer]) - length([inner]) == pytest.approx(8 * PEN_STEP, abs=0.01)


def test_arrow_heads_are_black_and_large_areas_are_not(draw):
    small = svg('<path d="M10 10l6 2v-4z" fill="black" stroke="none"/>')
    large = svg('<rect x="0" y="0" width="60" height="50" fill="black" stroke="none"/>')
    assert len(draw(small, "a.svg").strokes) > 8
    assert len(draw(large, "a.svg").strokes) == 1
    assert len(draw(pdf("10 10 m 16 12 l 16 8 l f"), "a.pdf").strokes) > 8
    bar = draw(pdf("10 10 80 0.3 re f"), "a.pdf").strokes       # a line drawn as a thin box
    assert len(bar) == 1 and len(bar[0]) == 2


def test_white_and_hidden_things_are_not_drawn(draw):
    body = '<path d="M0 0H50"/><path d="M0 70H50" stroke="white"/><path d="M0 60H50" display="none"/>'
    assert len(draw(svg(body), "a.svg").strokes) == 1
    assert len(draw(pdf("0 0 m 50 0 l S 1 1 1 RG 0 70 m 50 70 l S"), "a.pdf").strokes) == 1


# ---- lettering ---------------------------------------------------------------------------------- #
def letters(strokes):
    return box([s for s in strokes if length([s]) < 60])


def dxf_text(**where):
    place = where.pop("at")
    return dxf(lambda m, d: [frame(m), m.add_text("HELP", height=7, **where).set_placement(place)])


SVG_FRAME = '<rect x="0" y="0" width="100" height="80"/>'
SVG_TEXT = SVG_FRAME + '<text {} font-size="10" fill="black" stroke="none">{}</text>'


@pytest.mark.parametrize("data, name", [
    (dxf_text(at=(20, 40)), "a.dxf"),
    (svg(SVG_TEXT.format('x="20" y="40"', "HELP")), "a.svg"),
    (svg(SVG_TEXT.format('', '<tspan x="20" y="40">HELP</tspan>')), "a.svg"),
    (pdf("0 0 100 80 re S BT /F 10 Tf 20 40 Td (HELP) Tj ET"), "a.pdf")])
def test_lettering_stands_where_it_was(draw, data, name):
    x0, y0, x1, y1 = letters(draw(data, name).strokes)
    assert 19 < x0 < 22 and 38 < y1 < 43 and 31 < y0 < 35 and 35 < x1 < 55


@pytest.mark.parametrize("data, name", [
    (dxf_text(at=(50, 20), rotation=90), "a.dxf"),
    (svg(SVG_TEXT.format('transform="translate(50 60) rotate(-90)"', "HELP")), "a.svg"),
    (pdf("0 0 100 80 re S BT /F 10 Tf 0 1 -1 0 50 20 Tm (HELP) Tj ET"), "a.pdf")])
def test_lettering_turns_with_the_drawing(draw, data, name):
    x0, y0, x1, y1 = letters(draw(data, name).strokes)      # read from the right: upwards, its top to the left
    assert 41 < x0 < 45 and 48 < x1 < 53 and 57 < y1 < 62 and y1 - y0 > 1.8 * (x1 - x0)


def test_the_technical_font_is_in_proportion():
    """GOST 2.304, type B: small letters 7/10 of the capitals, figures as high as capitals."""
    font = FontLibrary().get(TECHNICAL_FONT)

    def height(ch):
        ys = [y for s in font.strokes(ch) for _, y in s]
        return -min(ys), max(ys)
    assert all(height(c) == (1000, 0) for c in "АБВГЕЖЗИКЛМНОПРСТУХШЯ0123456789ABCDEFGHIJKLMNOPRSTUVWXYZ")
    assert all(height(c) == (700, 0) for c in "авгежзиклмнопстхшьыэюяacemnorsuvwxz")
    stem = font.strokes("I")[0]
    assert math.degrees(math.atan2(stem[-1][0] - stem[0][0], -stem[-1][1])) == pytest.approx(15, abs=0.1)
    assert all(len(s) > 1 for strokes in font.glyphs.values() for s in strokes)


def test_handwriting_is_not_mixed_with_the_technical_font():
    library = FontLibrary()
    technical = library.get(TECHNICAL_FONT)
    assert technical not in library.chain(None) and technical not in library.chain("caveat")
    assert library.chain(TECHNICAL_FONT)[0] == technical and len(library.chain(TECHNICAL_FONT)) > 4


def test_lettering_is_technical_unless_chosen(studio):
    data = dxf(lambda m, d: m.add_text("Втулка", height=7))
    plain = studio.note_file(data, "a.dxf").sheets
    assert studio.note_file(data, "a.dxf", "caveat").sheets == plain
    own = studio.note_file(data, "a.dxf", "caveat", drawing={"lettering": "chosen"}).sheets
    assert own != plain and own != studio.note_file(data, "a.dxf", "neucha", drawing={"lettering": "chosen"}).sheets


def test_technical_symbols(draw):
    d = draw(dxf(lambda m, _: m.add_text("%%c30%%p0.1 45%%d □10 ⊥ ∥ ⌀8 x² ½ ▽", height=5)), "a.dxf", THIN, 300, 100)
    assert not d.missing
    assert draw(dxf(lambda m, _: m.add_text("漢5", height=5)), "a.dxf").missing == ["漢"]


def test_dimensions_are_drawn(draw):
    def build(m, d):
        m.add_line((0, 0), (80, 0))
        m.add_linear_dim(base=(0, 15), p1=(0, 0), p2=(80, 0), dimstyle="EZDXF").render()
    d = draw(dxf(build), "a.dxf")
    assert d.height > 14 and len(d.strokes) > 6


@pytest.mark.parametrize("body, boxes", [
    ("<svg x='60' y='60' width='30' height='15' viewBox='0 0 10 5'><rect width='10' height='5'/></svg>", [(60, 60, 90, 75)]),
    ("<svg x='60' y='60'><rect width='10' height='5'/></svg>", [(60, 60, 70, 65)]),
    ("<svg x='10' y='10' width='40' height='20' viewBox='0 0 10 10'><rect width='10' height='10'/></svg>", [(20, 10, 40, 30)]),
    ("<svg x='10' y='10' width='40' height='20' viewBox='0 0 10 10' preserveAspectRatio='xMaxYMid slice'><rect y='4' width='10' height='2'/></svg>", [(10, 16, 50, 24)]),
    ("<svg x='10' y='10' width='40' height='20' viewBox='0 0 10 10' preserveAspectRatio='none'><rect width='10' height='10'/></svg>", [(10, 10, 50, 30)]),
    ("<svg x='10%' y='10%' width='50%' height='50%' viewBox='0 0 10 8'><rect width='10' height='8'/></svg>", [(10, 8, 60, 48)]),
    ("<symbol id='s' viewBox='0 0 10 10'><circle cx='5' cy='5' r='4'/></symbol><use xlink:href='#s' x='10' y='10' width='20' height='20'/>", [(12, 12, 28, 28)]),
    ("<defs><symbol id='s'><rect width='5' height='5'/></symbol></defs><use href='#s' x='10' y='10' transform='translate(5 0)'/>", [(15, 10, 20, 15)]),
    ("<defs><g id='a'><rect width='5' height='5'/></g></defs><use xlink:href='#a' x='12' y='3'/>", [(12, 3, 17, 8)]),
    ("<marker id='m'><rect width='9' height='9'/></marker><mask id='n'><rect width='9' height='9'/></mask><path d='M10 10H50' marker-end='url(#m)'/>", [(10, 10, 50, 10)]),
    ("<circle cx='30' cy='30' r='10' transform='skewX(20)'/>", [(30.28, 20, 51.56, 40)]),
    ("<path d='M20 30A10 10 0 0 1 40 30A10 10 0 0 1 20 30' transform='skewX(20)'/>", [(30.28, 20, 51.56, 40)]),
    ("<ellipse cx='10' cy='10' rx='5' ry='3' transform='scale(2 3)'/>", [(10, 21, 30, 39)]),
    ("<path opacity='0' d='M5 35H95'/><g style='fill:none; opacity:0.0'><path d='M5 35H95'/></g><path opacity='.5' d='M5 40H95'/>", [(5, 40, 95, 40)]),
])
def test_pictures_in_pictures_and_what_is_never_seen(draw, body, boxes):
    d = draw(svg(SVG_FRAME + body).replace(b"<svg ", b'<svg xmlns:xlink="http://www.w3.org/1999/xlink" ', 1), "a.svg")
    found = [box([s]) for s in d.strokes if length([s]) < 300]
    assert len(found) == len(boxes) and all(f == pytest.approx(b, abs=0.06) for f, b in zip(found, boxes)), found


def test_symbols_that_use_themselves_come_to_an_end(draw):
    inside = "".join(f"<use href='#s' x='{n}'/>" for n in range(12))
    body = f"<symbol id='s'><rect width='5' height='5'/>{inside}</symbol><use href='#s'/>"
    with pytest.raises(DocumentError) as e:
        draw(svg(body), "a.svg")
    assert e.value.code == "drawing_lines"


def test_lettering_of_a_dxf_is_the_same_on_every_computer(draw):
    """Not as wide as in a font that this computer happens to have."""
    from ezdxf.enums import TextEntityAlignment
    from ezdxf.fonts.fonts import font_manager
    from vecscribe.document.drawing import Sheet

    def build(m, d):
        frame(m)
        d.styles.add("Arial", font="arial.ttf")
        for n, style in enumerate(("Standard", "Arial")):
            m.add_text("Плита 120 шт.", height=5, dxfattribs={"style": style}).set_placement((10, 20 + 20 * n))
        m.add_text("середина", height=5).set_placement((50, 60), align=TextEntityAlignment.CENTER)
    strokes = [s for s in draw(dxf(build), "a.dxf").strokes if length([s]) < 60]
    rows = [[s for s in strokes if abs(box([s])[3] - y) < 8 and abs(box([s])[1] - y) < 12] for y in (60, 40)]
    natural = Sheet(FontLibrary().chain(TECHNICAL_FONT)).text_width("Плита 120 шт.") * 5
    for row in rows:
        x0, _, x1, _ = box(row)
        assert x1 - x0 == pytest.approx(natural, rel=0.06)
    x0, _, x1, _ = box([s for s in strokes if box([s])[3] < 24])
    assert (x0 + x1) / 2 == pytest.approx(50, abs=1.5)
    assert font_manager.has_font("technical.ttf") and not font_manager.has_font("arial.ttf")


@pytest.mark.parametrize("turn, corner", [(0, (10, 130)), (90, (20, 10)), (180, (180, 20)), (270, (130, 180))])
def test_a_page_is_drawn_the_way_it_is_shown(draw, turn, corner):
    """A cross near the lower left corner of a page of 200 x 150 mm, and a frame."""
    data = pdf("0 0 200 150 re S 10 20 m 20 20 l S").replace(b"/MediaBox", b"/Rotate %d/MediaBox" % turn)
    d = draw(data, "a.pdf", THIN, 220, 220)
    assert (d.width, d.height) == pytest.approx((200, 150) if turn % 180 == 0 else (150, 200), abs=0.5)
    x0, y0, x1, y1 = box([s for s in d.strokes if length([s]) < 20])
    assert (x0, y0) == pytest.approx(corner, abs=0.5) and (x1 - x0 > y1 - y0) is (turn % 180 == 0)


# ---- application ----------------------------------------------------------------------------------- #
@pytest.fixture
def studio(tmp_path):
    s = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    s.update_profile({"travel_x": 143, "travel_y": 188})
    return s


@pytest.mark.parametrize("name", RECT)
def test_a_drawing_becomes_a_safe_program(studio, name):
    for from_zero in (True, False):
        for options in ({}, {"scale": 1, "thick": False}, {"rotate": 270}):
            note = studio.note_file(RECT[name], name.upper(), overrides={"from_zero": from_zero}, drawing=options)
            p = studio.program(note.sheets[0], note.spec.width, note.spec.height)
            assert p.report.ok and p.report.strokes and note.scale > 0


def test_a_pdf_is_a_text_unless_asked(studio):
    with pytest.raises(DocumentError):
        studio.note_file(RECT["a.pdf"], "a.pdf")


@pytest.mark.parametrize("data, name", [
    (b"", "a.dxf"), (b"garbage", "a.dxf"), (b"\x00" * 500, "a.dxf"), (b"", "a.svg"), (b"<svg", "a.svg"),
    (b"garbage", "a.pdf"), (svg(""), "a.svg"), (dxf(lambda m, d: None), "a.dxf"), (pdf(""), "a.pdf"),
    (b'<!DOCTYPE s [<!ENTITY a "b">]>' + RECT["a.svg"], "a.svg")])
def test_what_cannot_be_drawn_is_refused(studio, data, name):
    with pytest.raises(DocumentError):
        studio.note_file(data, name, drawing={})


@pytest.mark.parametrize("options", [{"scale": "big"}, {"scale": -1}, {"scale": "nan"}, {"rotate": 45}, {"scale": 1e9},
                                     {"lettering": "comic"}])
def test_bad_settings_are_refused(options):
    with pytest.raises(DocumentError):
        DrawingOptions.build(options)


def test_drawing_from_the_command_line(tmp_path):
    for name, data, extra in (("p.dxf", RECT["a.dxf"], []), ("q.svg", RECT["a.svg"], ["--drawing", "scale=1"]),
                              ("r.pdf", RECT["a.pdf"], ["--drawing", "thick=false"])):
        (tmp_path / name).write_bytes(data)
        assert cli.main(["write", str(tmp_path / name), "--dry-run", "--out", str(tmp_path / "o"), *extra]) == 0
    assert list((tmp_path / "o").glob("*.gcode"))
