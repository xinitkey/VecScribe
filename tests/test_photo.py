"""Photos: what is drawn, how big, and what is refused."""

import io
import math

import numpy as np
import pytest
from PIL import Image, ImageDraw

from vecscribe import cli
from vecscribe.document import DocumentError
from vecscribe.document.photo import HATCH_MM, MODES, PITCH_MM, ROW_MM, PhotoOptions, draw_photo
from vecscribe.profile import ProfileStore
from vecscribe.studio import Studio


def encoded(image, fmt="PNG", **kw):
    out = io.BytesIO()
    image.save(out, fmt, **kw)
    return out.getvalue()


def drawing(size=(800, 600), light=True):
    """Dark lines on paper that is lit unevenly and has a faint grid."""
    x = np.linspace(0, 1, size[0])
    paper = (np.tile(250 - 110 * x if light else 0 * x + 245, (size[1], 1))).astype(np.uint8)
    image = Image.fromarray(paper)
    grid = Image.new("L", size, 255)
    d = ImageDraw.Draw(grid)
    for k in range(0, size[0], 40):
        d.line([(k, 0), (k, size[1])], fill=225, width=2)
        d.line([(0, k), (size[0], k)], fill=225, width=2)
    d.line([(100, 100), (700, 100)], fill=60, width=6)
    d.line([(400, 200), (400, 500)], fill=60, width=6)
    return Image.fromarray((np.asarray(image, float) * np.asarray(grid, float) / 255).astype(np.uint8))


def gradient(size=(600, 300)):
    return Image.fromarray(np.tile(np.linspace(255, 0, size[0]), (size[1], 1)).astype(np.uint8))


def length(strokes):
    return sum(math.dist(a, b) for s in strokes for a, b in zip(s, s[1:]))


@pytest.fixture
def studio(tmp_path):
    s = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    s.update_profile({"travel_x": 143, "travel_y": 188})
    return s


def test_lines_follow_the_ink_and_not_the_grid_or_the_shade():
    strokes, w, h = draw_photo(encoded(drawing()), PhotoOptions(), 120, 120)
    assert (w, h) == (120, 90)
    k = 120 / 800
    assert length(strokes) == pytest.approx((600 + 300) * k, rel=0.04)
    for s in strokes:
        for x, y in s:
            on_bar = abs(y - 100 * k) < 0.5 and 100 * k - 1 < x < 700 * k + 1
            on_post = abs(x - 400 * k) < 0.5 and 200 * k - 1 < y < 500 * k + 1
            assert on_bar or on_post


@pytest.mark.parametrize("mode", ["waves", "hatch", "shade"])
def test_dark_gets_more_ink_than_light(mode):
    strokes, w, h = draw_photo(encoded(gradient()), PhotoOptions(mode=mode), 120, 120)
    parts = [0.0] * 4
    for s in strokes:
        for a, b in zip(s, s[1:]):
            steps = max(1, int(math.dist(a, b)))
            for n in range(steps):
                x = a[0] + (b[0] - a[0]) * (n + 0.5) / steps
                parts[min(3, int(x / w * 4))] += math.dist(a, b) / steps
    assert parts[0] < 0.6 * parts[1] and parts == sorted(parts) and parts[3] > 2 * parts[1]


def test_white_stays_paper():
    white = Image.new("L", (200, 200), 255)
    ImageDraw.Draw(white).rectangle([0, 0, 40, 200], fill=0)
    for mode in ("waves", "hatch", "shade"):
        strokes, w, _ = draw_photo(encoded(white), PhotoOptions(mode=mode), 100, 100)
        assert max(x for s in strokes for x, _ in s) < 0.2 * w + 4


def test_waves_hardly_lift_the_pen():
    strokes, _, h = draw_photo(encoded(gradient()), PhotoOptions(mode="waves"), 120, 120)
    assert len(strokes) <= h / ROW_MM["normal"] + 1


@pytest.mark.parametrize("mode", MODES)
@pytest.mark.parametrize("detail", ["coarse", "normal", "fine"])
def test_every_mode_fits_the_sheet_and_the_safety_check(studio, mode, detail):
    for from_zero in (True, False):
        note = studio.note_file(encoded(drawing()), "a.png", overrides={"from_zero": from_zero},
                                photo={"mode": mode, "detail": detail})
        p = studio.program(note.sheets[0], note.spec.width, note.spec.height)
        assert p.report.ok and p.report.strokes > 0


def test_finer_means_more_lines():
    for mode, steps in (("waves", ROW_MM), ("hatch", HATCH_MM), ("shade", PITCH_MM)):
        ink = [length(draw_photo(encoded(gradient()), PhotoOptions(mode=mode, detail=d), 100, 100)[0])
               for d in sorted(steps, key=steps.get, reverse=True)]
        assert ink == sorted(ink)


@pytest.mark.parametrize("mode", MODES)
def test_darker_draws_more(mode):
    image = gradient()
    if mode in ("lines", "contours"):
        image = Image.new("L", (800, 600), 255)
        for n, gray in enumerate((100, 178, 200) if mode == "lines" else (40, 215, 238)):      # clear, pale, very pale
            ImageDraw.Draw(image).line([(100, 100 + 150 * n), (700, 100 + 150 * n)], fill=gray, width=10 if mode == "lines" else 4)
    image = encoded(image)
    ink = [length(draw_photo(image, PhotoOptions(mode=mode, dark=d), 100, 100)[0]) for d in (-40, 0, 40)]
    assert ink[0] <= ink[1] <= ink[2] and ink[0] < ink[2]


def test_size_and_place(studio):
    for size in (50, 100):
        strokes, w, h = draw_photo(encoded(gradient()), PhotoOptions(mode="hatch", size=size), 120, 120)
        assert (w, h) == (1.2 * size, 0.6 * size)
    corner, middle = (studio.note_file(encoded(gradient()), "a.png", overrides={"from_zero": z},
                                       photo={"mode": "hatch", "size": 50}).sheets[0] for z in (True, False))
    assert max(x for s in corner for x, _ in s) < 72
    xs = [x for s in middle for x, _ in s]
    assert min(xs) > 30 and max(xs) == pytest.approx(143 / 2 + 143 / 4, abs=1)


@pytest.mark.parametrize("rotate, size", [(0, (120, 60)), (90, (60, 120)), (180, (120, 60)), (270, (60, 120))])
def test_rotation(rotate, size):
    strokes, w, h = draw_photo(encoded(gradient()), PhotoOptions(mode="hatch", rotate=rotate), 120, 120)
    assert (w, h) == size
    xs, ys = zip(*(p for s in strokes for p in s))
    dark = {0: sum(xs) / len(xs) / w, 90: sum(ys) / len(ys) / h,
            180: 1 - sum(xs) / len(xs) / w, 270: 1 - sum(ys) / len(ys) / h}[rotate]
    assert dark > 0.55              # the dark right side went where a clockwise turn takes it


def halves():
    """White with a black bar on the left and right edge, twice as wide as high."""
    a = np.full((300, 600), 255, np.uint8)
    a[:, :30] = a[:, -30:] = 0
    return Image.fromarray(a)


@pytest.mark.parametrize("mode", ["waves", "hatch", "shade"])
def test_a_photo_can_fill_the_sheet(mode):
    def size(fit, percent=100):
        strokes, w, h = draw_photo(encoded(halves()), PhotoOptions(mode, fit=fit, size=percent), 100, 140)
        xs = [x for s in strokes for x, _ in s]
        ys = [y for s in strokes for _, y in s]
        assert min(xs) >= 0 and max(xs) <= w + 1e-9 and min(ys) >= 0 and max(ys) <= h + 1e-9
        return round(w), round(h), xs, ys
    assert size("whole")[:2] == (100, 50)
    w, h, xs, ys = size("stretch")
    assert (w, h) == (100, 140) and max(ys) - min(ys) > 130 and min(xs) < 5 and max(xs) > 95     # both bars, pulled long
    assert size("stretch", 50)[:2] == (50, 70)
    with pytest.raises(DocumentError):
        size("fill")                    # the bars are cut off and nothing is left


def test_filling_cuts_the_edges_and_keeps_the_shape():
    a = np.full((300, 600), 255, np.uint8)
    yy, xx = np.mgrid[0:300, 0:600]
    a[np.hypot(yy - 150, xx - 300) < 80] = 0
    strokes, w, h = draw_photo(encoded(Image.fromarray(a)), PhotoOptions("hatch", fit="fill"), 100, 100)
    xs, ys = zip(*(p for s in strokes for p in s))
    assert (round(w), round(h)) == (100, 100)
    assert max(xs) - min(xs) == pytest.approx(max(ys) - min(ys), abs=3) and max(xs) - min(xs) > 45     # still round


@pytest.mark.parametrize("fit", ["whole", "fill", "stretch"])
def test_every_fit_stays_within_reach(studio, fit):
    for mode in MODES:
        note = studio.note_file(encoded(drawing()), "a.jpg", photo={"mode": mode, "fit": fit})
        assert studio.program(note.sheets[0], note.spec.width, note.spec.height).report.ok


@pytest.mark.parametrize("ends", [(100, 900, 900, 100), (100, 100, 900, 900), (120, 870, 890, 100), (100, 500, 900, 480)])
@pytest.mark.parametrize("width", [3, 5, 6, 7])
def test_slanted_lines_are_not_eaten_from_their_ends(ends, width):
    image = Image.new("L", (1000, 1000), 255)
    ImageDraw.Draw(image).line(ends, fill=0, width=width)
    strokes, w, _ = draw_photo(encoded(image, "JPEG", quality=90), PhotoOptions("lines"), 148, 148)
    drawn = sum(math.dist(a, b) for s in strokes for a, b in zip(s, s[1:]))
    assert drawn == pytest.approx(math.dist(ends[:2], ends[2:]) * w / 1000, rel=0.04)


@pytest.mark.parametrize("mode", ["waves", "hatch", "pen"])
def test_deep_pictures_are_not_cut_off(mode):
    grey = np.tile(np.linspace(0, 255, 300).round(), (150, 1))
    options = PhotoOptions(mode=mode)
    want = draw_photo(encoded(Image.fromarray(grey.astype(np.uint8))), options, 60, 60)
    deep = [Image.fromarray((grey * 257).astype(np.uint16)), Image.fromarray((grey * 257).astype(np.int32)), Image.fromarray(grey.astype(np.int32))]
    for image in deep:
        assert draw_photo(encoded(image, "TIFF" if image.mode == "I" else "PNG"), options, 60, 60) == want, image.mode
    for values in (grey, grey / 255):
        assert draw_photo(encoded(Image.fromarray(values.astype(np.float32)), "TIFF"), options, 60, 60)[1:] == want[1:]


def test_the_phone_held_sideways_is_understood():
    exif = Image.Exif()
    exif[0x0112] = 6                # the top of the picture is on the right
    _, w, h = draw_photo(encoded(gradient(), "JPEG", exif=exif), PhotoOptions(mode="hatch"), 120, 120)
    assert (w, h) == (60, 120)


def test_transparent_means_paper():
    image = Image.new("RGBA", (200, 200), (0, 0, 0, 0))
    ImageDraw.Draw(image).line([(50, 100), (150, 100)], fill=(0, 0, 0, 255), width=4)
    strokes, _, _ = draw_photo(encoded(image), PhotoOptions(), 100, 100)
    assert length(strokes) == pytest.approx(50, abs=3)


@pytest.mark.parametrize("data", [b"", b"not a photo", encoded(gradient())[:200], b"\0\0\0\x18ftypheic" + b"\0" * 40])
def test_what_is_not_a_photo_is_refused(data):
    with pytest.raises(DocumentError):
        draw_photo(data, PhotoOptions(), 100, 100)


def test_an_empty_photo_is_refused():
    for mode in MODES:
        with pytest.raises(DocumentError, match="dark"):
            draw_photo(encoded(Image.new("L", (100, 100), 250)), PhotoOptions(mode=mode), 100, 100)


@pytest.mark.parametrize("options", [{"mode": "oil"}, {"detail": "huge"}, {"dark": 51}, {"size": 5}, {"rotate": 45},
                                     {"dark": "much"}, {"dark": "nan"}, {"size": None}, {"colour": "red"}])
def test_bad_settings_are_refused(options):
    with pytest.raises(DocumentError):
        PhotoOptions.build(options)


def test_photo_from_the_command_line(tmp_path):
    src = tmp_path / "drawing.jpg"
    src.write_bytes(encoded(drawing(), "JPEG"))
    assert cli.main(["write", str(src), "--dry-run", "--out", str(tmp_path / "o"), "--photo", "mode=waves",
                     "--photo", "detail=coarse"]) == 0
    assert (tmp_path / "o" / "drawing-1.gcode").read_text().startswith("G21")


# ---- shading ------------------------------------------------------------------------------ #
def inked(strokes, w, h, pen=0.45, px=20):
    """The share of the paper under the ink, away from the edges."""
    image = Image.new("1", (round(w * px), round(h * px)))
    d = ImageDraw.Draw(image)
    for s in strokes:
        d.line([(x * px, y * px) for x, y in s], fill=1, width=round(pen * px))
    return np.asarray(image)[3 * px:-3 * px, 3 * px:-3 * px].mean()


def scene(size=(400, 500)):
    """Something like a portrait: a shaded ball with a highlight, hard and thin dark things, a light background."""
    yy, xx = np.mgrid[0:size[1], 0:size[0]] / size[0]
    r = np.hypot(xx - 0.5, yy - 0.55) / 0.35
    lit = np.clip(0.8 - 1.2 * (xx - 0.35) - 0.8 * (yy - 0.4), 0.02, 1)
    image = Image.fromarray((np.where(r < 1, lit, 0.95) * 255).astype(np.uint8))
    d = ImageDraw.Draw(image)
    d.ellipse([120, 180, 150, 210], fill=0)
    d.rectangle([0, 440, 400, 500], fill=10)
    for k in range(8):
        d.line([(60 + 30 * k, 40), (90 + 30 * k, 100)], fill=30, width=2)
    return image


def test_shading_goes_from_bare_paper_to_solid_black():
    ink = []
    for gray in range(255, -1, -15):
        try:
            strokes, w, h = draw_photo(encoded(Image.new("L", (90, 90), gray)), PhotoOptions("shade"), 45, 45)
            ink.append(inked(strokes, w, h))
        except DocumentError:
            ink.append(0.0)
    assert ink[0] == 0 and ink[-1] > 0.97
    assert all(a < b + 0.005 for a, b in zip(ink, ink[1:]))             # no step back
    assert max(b - a for a, b in zip(ink, ink[1:])) < 0.17              # and no jump: no banding
    assert len({round(v, 2) for v in ink}) > 12


def test_the_tones_of_one_picture_are_shaded_in_their_order():
    grays = [255, 215, 180, 145, 110, 75, 40, 0]
    image = np.repeat(np.array(grays, np.uint8), 100)[None, :].repeat(300, 0)
    strokes, w, h = draw_photo(encoded(Image.fromarray(image)), PhotoOptions("shade"), 160, 60)
    ink = []
    for n in range(8):                                                  # the middle of each patch
        part = [[(x - n * 20 - 1, y) for x, y in s] for s in strokes]
        ink.append(inked(part, 18, h))
    assert ink == sorted(ink) and ink[0] < 0.01 and ink[-1] > 0.97


def test_a_flat_photo_is_drawn_with_the_full_range():
    wide = np.asarray(scene(), float)
    flat = Image.fromarray((110 + wide / 255 * 60).astype(np.uint8))
    a, b = (draw_photo(encoded(i), PhotoOptions("shade"), 100, 125) for i in (scene(), flat))
    assert length(b[0]) == pytest.approx(length(a[0]), rel=0.1)
    floor = [[(x, y - 110) for x, y in s] for s in b[0]]                # all of it was darker than 110 + 3
    assert inked(floor, 100, 15) > 0.97
    assert not [p for s in b[0] for p in s if p[0] < 12 and 30 < p[1] < 100]     # the light background is paper


@pytest.mark.parametrize("detail", PITCH_MM)
def test_shading_stays_inside_the_picture(detail):
    for size, rotate in (((130, 180), 0), ((50, 40), 90)):
        strokes, w, h = draw_photo(encoded(scene()), PhotoOptions("shade", detail, rotate=rotate), *size)
        for x, y in (p for s in strokes for p in s):
            assert 0 <= x <= w and 0 <= y <= h


def test_shading_hardly_lifts_the_pen_where_it_is_dark():
    black = encoded(Image.new("L", (90, 90), 0))
    strokes, w, h = draw_photo(black, PhotoOptions("shade"), 45, 45)
    assert len(strokes) < 12                                            # two layers of 140 rows each
    strokes, w, h = draw_photo(encoded(scene()), PhotoOptions("shade"), 100, 125)
    rows = sum(1 for s in strokes for a, b in zip(s, s[1:])
               if abs(math.degrees(math.atan2(b[1] - a[1], b[0] - a[0])) % 180 - 128) < 0.5
               or abs(math.degrees(math.atan2(b[1] - a[1], b[0] - a[0])) % 180 - 14) < 0.5)
    assert len(strokes) < 0.5 * rows
    assert sum(map(len, strokes)) < 5 * rows                            # no dense points on straight rows
    assert min(length([s]) for s in strokes) > 0.6                      # no crumbs


def test_shading_is_the_same_every_time():
    a, b = (draw_photo(encoded(scene()), PhotoOptions("shade"), 80, 100) for _ in range(2))
    assert a == b


def test_thin_lines_and_hard_edges_are_drawn_along():
    strokes, w, h = draw_photo(encoded(scene()), PhotoOptions("shade"), 100, 125)
    k = 100 / 400
    for n in range(8):                                                  # each thin line by a stroke of its own
        ends = ((60 + 30 * n) * k, 40 * k), ((90 + 30 * n) * k, 100 * k)
        assert any(all(min(math.dist(e, p) for p in s) < 1.2 for e in ends) and length([s]) < 22 for s in strokes)
    edge = [abs(a[0] - b[0]) for s in strokes for a, b in zip(s, s[1:])
            if all(abs(y - 440 * k - 0.25) < 0.25 for _, y in (a, b))]
    assert max(edge) > 40                                               # along the edge of the floor, not across it


@pytest.mark.parametrize("detail", PITCH_MM)
@pytest.mark.parametrize("dark", [-50, 0, 50])
@pytest.mark.parametrize("fit", ["whole", "fill", "stretch"])
def test_shading_with_every_setting(detail, dark, fit):
    for rotate, size in ((0, 100), (90, 40), (180, 10), (270, 100)):
        options = PhotoOptions("shade", detail, dark, size, rotate, fit)
        strokes, w, h = draw_photo(encoded(scene()), options, 60, 80)
        assert strokes and all(0 <= x <= w and 0 <= y <= h for s in strokes for x, y in s)


def test_darkest_shades_almost_everything():
    image = Image.fromarray((np.asarray(scene(), float) * 0.85 + 20).astype(np.uint8))
    share = [inked(*draw_photo(encoded(image), PhotoOptions("shade", dark=d), 80, 100)) for d in (-50, 0, 50)]
    assert share == sorted(share) and share[0] < 0.4 and share[2] > 0.6


@pytest.mark.parametrize("size", [(3, 3), (1, 1), (2, 900), (900, 2), (3000, 40), (40, 3000), (1, 200)])
@pytest.mark.parametrize("kind", ["black", "noise"])
def test_odd_pictures_do_not_crash_the_shading(size, kind):
    noise = np.random.default_rng(0).integers(0, 255, size[::-1]).astype(np.uint8)
    image = Image.new("L", size, 0) if kind == "black" else Image.fromarray(noise)
    for fit in ("whole", "fill", "stretch"):
        try:
            strokes, w, h = draw_photo(encoded(image), PhotoOptions("shade", fit=fit), 60, 80)
        except DocumentError:                                           # a sliver with no room for a stroke
            assert fit != "stretch" or kind == "noise"
            continue
        assert all(0 <= x <= w and 0 <= y <= h for s in strokes for x, y in s)
