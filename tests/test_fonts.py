"""Stroke fonts: file format, tracing, library."""

import io
import json
import math

import numpy as np
import pytest

from vecscribe.fonts import TECHNICAL_FONT, FontError, FontLibrary, StrokeFont
from vecscribe.fonts.centerline import trace_centerline
from vecscribe.fonts.convert import RUSSIAN, convert_ttf
from vecscribe.fonts.thinning import half_width, thin


def bar(w=60, h=200, x=20, width=12):
    m = np.zeros((h, w), bool)
    m[20:h - 20, x:x + width] = True
    return m


def ring(n=200, r=70, width=12):
    y, x = np.mgrid[:n, :n]
    d = np.hypot(x - n / 2, y - n / 2)
    return np.abs(d - r) <= width / 2


def components(m):
    from vecscribe.fonts.convert import _components
    return sum(1 for _ in _components(m))


# ---- thinning ---------------------------------------------------------------- #
@pytest.mark.parametrize("mask", [bar(), ring(), bar() | bar(x=40), np.eye(50, dtype=bool)])
def test_skeleton_is_thin_connected_and_inside(mask):
    sk = thin(mask)
    assert sk.any() and not (sk & ~mask).any()
    assert components(sk) == components(mask)
    # no 2x2 block of skeleton pixels
    assert not (sk[:-1, :-1] & sk[1:, :-1] & sk[:-1, 1:] & sk[1:, 1:]).any()


def test_thinning_handles_ink_at_the_border_and_empty_masks():
    assert not thin(np.zeros((10, 10), bool)).any()
    assert thin(np.ones((9, 31), bool)).any()


def test_half_width_is_close_to_the_real_one():
    assert half_width(bar(width=20)).max() == pytest.approx(10, abs=1)
    y, x = np.mgrid[:101, :101]
    disc = np.hypot(x - 50, y - 50) <= 40
    assert half_width(disc).max() == pytest.approx(40, rel=0.08)


# ---- centre line ----------------------------------------------------------------- #
def test_a_bar_becomes_one_straight_stroke():
    strokes = trace_centerline(bar())
    assert len(strokes) == 1
    s = strokes[0]
    assert np.abs(s[:, 0] - 25.5).max() < 1.5
    assert s[:, 1].min() == pytest.approx(26, abs=3) and s[:, 1].max() == pytest.approx(173, abs=3)


def test_a_ring_becomes_one_closed_stroke_on_its_middle():
    (s,) = trace_centerline(ring())
    assert np.hypot(*(s[0] - s[-1])) < 2
    assert np.abs(np.hypot(s[:, 0] - 100, s[:, 1] - 100) - 70).max() < 2.5


def test_a_cross_is_drawn_through_the_crossing():
    m = np.zeros((200, 200), bool)
    m[94:106, 20:180] = m[20:180, 94:106] = True
    strokes = trace_centerline(m)
    assert len(strokes) == 2        # two long strokes, not four arms
    assert all(math.dist(s[0], s[-1]) > 140 for s in strokes)


def test_blank_mask_has_no_strokes():
    assert trace_centerline(np.zeros((20, 20), bool)) == []


# ---- conversion -------------------------------------------------------------------- #
@pytest.fixture(scope="module")
def ttf():
    """A small TrueType font with three letters, built on the spot."""
    from fontTools.fontBuilder import FontBuilder
    from fontTools.pens.ttGlyphPen import TTGlyphPen

    def box(*rects):
        pen = TTGlyphPen(None)
        for x0, y0, x1, y1 in rects:
            pen.moveTo((x0, y0)); pen.lineTo((x0, y1)); pen.lineTo((x1, y1)); pen.lineTo((x1, y0))
            pen.closePath()
        return pen.glyph()

    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder([".notdef", "l", "i", "period", "space"])
    fb.setupCharacterMap({ord("l"): "l", ord("i"): "i", ord("."): "period", ord(" "): "space"})
    fb.setupGlyf({".notdef": box(), "l": box((100, 0, 180, 700)),
                  "i": box((100, 0, 180, 450), (100, 560, 180, 640)), "period": box((100, 0, 180, 80)),
                  "space": box()})
    fb.setupHorizontalMetrics({g: (300, 100 if g in ("l", "i", "period") else 0)
                               for g in (".notdef", "l", "i", "period", "space")})
    fb.setupHorizontalHeader(ascent=800, descent=-200)
    fb.setupNameTable({"familyName": "Sticks", "styleName": "Regular"})
    fb.setupOS2()
    fb.setupPost()
    out = io.BytesIO()
    fb.save(out)
    return out.getvalue()


def test_ttf_is_traced_to_single_lines_on_the_baseline(ttf):
    font = convert_ttf(ttf)
    assert font.name == "Sticks" and set(font.glyphs) == {"l", "i", "."}
    (stem,) = font.strokes("l")
    ys = [y for _, y in stem]
    assert max(ys) == pytest.approx(0, abs=50) and min(ys) == pytest.approx(-700, abs=50)
    assert all(abs(x - 140) < 12 for x, _ in stem)
    assert len(font.strokes("i")) == 2      # the dot survives
    assert len(font.strokes(".")) == 1


def test_bad_fonts_are_refused(ttf):
    for data in (b"", b"not a font", ttf[:200]):
        with pytest.raises(FontError):
            convert_ttf(data)
    with pytest.raises(FontError, match="none of the requested"):
        convert_ttf(ttf, chars="Я")


# ---- files ------------------------------------------------------------------------------ #
def test_font_files_round_trip(tmp_path):
    font = StrokeFont("F", {"a": [[(0, 0), (10, -20)], [(5, 5)]], "\"": [[(1, 2), (3, 4)]]}, 500, "L", "S")
    font.save(tmp_path / "f.strokefont")
    assert StrokeFont.load(tmp_path / "f.strokefont") == font


@pytest.mark.parametrize("text", ["", "[]", "{}", '{"format": "other"}',
                                  '{"format":"strokefont","version":2,"name":"x","units":1,"glyphs":{}}',
                                  '{"format":"strokefont","version":1,"name":"x","units":1,"glyphs":{"a":[[1]]}}'])
def test_damaged_font_files_are_refused(tmp_path, text):
    path = tmp_path / "f.strokefont"
    path.write_text(text)
    with pytest.raises(FontError):
        StrokeFont.load(path)


# ---- library ------------------------------------------------------------------------------ #
def test_bundled_fonts_are_free_and_write_russian():
    fonts = FontLibrary().list()
    assert len(fonts) >= 5 and all(f.bundled and f.russian for f in fonts)
    library = FontLibrary()
    for f in fonts:
        if f.id == TECHNICAL_FONT:          # drawn here, see tools
            assert f.license == "MIT"
        else:
            assert f.license == "SIL Open Font License 1.1" and f.source.startswith("https://")
            text = (library.bundled_dir / f"{f.id}.OFL.txt").read_text("utf-8")
            assert "SIL Open Font License" in text
        assert all(c in library.get(f.id).glyphs for c in RUSSIAN + "0123456789.,:;!?-")


def test_users_fonts_are_added_replaced_and_removed(ttf, tmp_path):
    lib = FontLibrary(tmp_path / "fonts")
    info = lib.add_ttf(ttf, "My Sticks (1).ttf", name="Mine")
    assert info.id == "my-sticks-1" and info.name == "Mine" and not info.bundled
    lib.add_ttf(ttf, "My Sticks (1).ttf", name="Again")
    assert [f.name for f in lib.list() if not f.bundled] == ["Again"]
    assert [f.name for f in lib.chain("my-sticks-1")][:2] == ["Again", "Bad Script (single line)"]
    lib.remove("my-sticks-1")
    assert all(f.bundled for f in lib.list())


def test_library_is_confined_to_its_directories(ttf, tmp_path):
    lib = FontLibrary(tmp_path / "fonts")
    for name in ("../secret", "a/b", "", "x" * 200, "no-such-font"):
        with pytest.raises(FontError):
            lib.get(name)
    with pytest.raises(FontError):
        lib.remove("bad-script")
    assert lib.add_ttf(ttf, "../../bad-script.ttf").id == "bad-script-mine"
    assert lib.get("bad-script").name.startswith("Bad Script")      # not shadowed


def test_a_damaged_user_font_does_not_hide_the_others(tmp_path):
    (tmp_path / "broken.strokefont").write_text(json.dumps({"format": "nope"}))
    assert len(FontLibrary(tmp_path).list()) >= 5
