"""A photo drawn like with a pen: features, tones, and the choice between drawing and photo."""

import io
import math

import numpy as np
import pytest
from PIL import Image, ImageDraw, ImageFilter

from vecscribe.document.photo import PhotoOptions, chosen_mode, draw_photo
from vecscribe.document.portrait import PEN_MM, is_line_art
from vecscribe.studio import Studio


def data(image):
    out = io.BytesIO()
    image.convert("L").save(out, "PNG")
    return out.getvalue()


def face(size=(480, 600)):
    """A soft oval on a dark ground with eyes, nose and mouth."""
    w, h = size
    im = Image.new("L", size, 45)
    d = ImageDraw.Draw(im)
    d.ellipse((w * .2, h * .1, w * .8, h * .9), fill=210)
    im = im.filter(ImageFilter.GaussianBlur(14))
    d = ImageDraw.Draw(im)
    for x in (.38, .62):
        d.ellipse((w * x - 14, h * .42 - 9, w * x + 14, h * .42 + 9), fill=25)
    d.arc((w * .38, h * .6, w * .62, h * .72), 20, 160, fill=60, width=6)
    return im.filter(ImageFilter.GaussianBlur(1.2))


def page(light=True):
    im = Image.new("L", (900, 1200), 245)
    d = ImageDraw.Draw(im)
    for y in range(60, 1150, 44):
        d.line([(60 + 9 * k, y + 6 * math.sin(1.7 * k + y)) for k in range(85)], fill=40, width=4)
    if light:
        shade = np.linspace(.55, 1, 900)[None, :] * np.linspace(1, .75, 1200)[:, None]
        im = Image.fromarray((np.asarray(im, float) * shade).astype(np.uint8))
    return im


def ink(strokes, w, h, pen=0.45, k=8):
    im = Image.new("L", (int(w * k), int(h * k)), 0)
    d = ImageDraw.Draw(im)
    for s in strokes:
        d.line([(x * k, y * k) for x, y in s], fill=255, width=max(1, round(pen * k)))
    return np.asarray(im) > 127


@pytest.mark.parametrize("picture, lines", [(page(), True), (page(False), True), (face(), False), (Image.linear_gradient("L"), False),
                                            (Image.new("L", (300, 300), 90), False), (face().point(lambda v: 255 - v // 3), False)])
def test_a_drawing_is_told_from_a_photo(picture, lines):
    assert is_line_art(picture) is lines
    assert chosen_mode(picture, PhotoOptions()) == ("lines" if lines else "pen")
    assert chosen_mode(picture, PhotoOptions(mode="waves")) == "waves"


def test_left_to_itself_the_program_draws_as_it_would_when_asked():
    for picture, mode in ((page(), "lines"), (face(), "pen")):
        assert draw_photo(data(picture), PhotoOptions(), 60, 75) == draw_photo(data(picture), PhotoOptions(mode=mode), 60, 75)


def test_the_tones_of_a_pen_drawing_follow_those_of_the_photo():
    steps = Image.new("L", (1200, 400))
    d = ImageDraw.Draw(steps)
    for n, tone in enumerate((250, 190, 130, 70, 5)):
        d.rectangle((n * 240, 0, n * 240 + 239, 399), fill=tone)
    strokes, w, h = draw_photo(data(steps), PhotoOptions(mode="pen"), 120, 40)
    on = ink(strokes, w, h)
    cover = [on[40:-40, int(on.shape[1] * (n + .2) / 5):int(on.shape[1] * (n + .8) / 5)].mean() for n in range(5)]
    assert cover == sorted(cover) and cover[0] < 0.03 and cover[4] > 0.6 and cover[2] > 0.1


def test_features_are_lines_of_their_own():
    strokes, w, h = draw_photo(data(face()), PhotoOptions(mode="contours"), 96, 120)
    assert 2 <= len(strokes) < 60
    near = [s for s in strokes if all(.3 * w < x < .7 * w and .55 * h < y < .75 * h for x, y in s)]
    assert near                                     # the mouth
    on = ink(strokes, w, h)
    assert on.mean() < 0.08
    for x in (.38, .62):                            # an eye is there
        cy, cx, r = int(.42 * on.shape[0]), int(x * on.shape[1]), int(.06 * on.shape[1])
        assert on[cy - r:cy + r, cx - r:cx + r].any()


def test_contours_take_a_small_part_of_the_time():
    st = Studio()
    seconds = {}
    for mode in ("pen", "contours"):
        strokes, w, h = draw_photo(data(face()), PhotoOptions(mode=mode), 96, 120)
        seconds[mode] = st.program(strokes, w, h).report.seconds
    assert seconds["contours"] < 0.3 * seconds["pen"]


@pytest.mark.parametrize("mode", ["pen", "contours"])
@pytest.mark.parametrize("detail", sorted(PEN_MM))
@pytest.mark.parametrize("dark", [-50, 0, 50])
def test_everything_stays_within_the_picture(mode, detail, dark):
    strokes, w, h = draw_photo(data(face((240, 300))), PhotoOptions(mode=mode, detail=detail, dark=dark), 60, 75)
    for s in strokes:
        assert len(s) > 1 and all(0 <= x <= w and 0 <= y <= h and math.isfinite(x + y) for x, y in s)
    assert sum(map(len, strokes)) < 60_000


def test_darker_means_more_ink():
    amount = []
    for dark in (-40, 0, 40):
        strokes, w, h = draw_photo(data(face()), PhotoOptions(mode="pen", dark=dark), 60, 75)
        amount.append(ink(strokes, w, h).mean())
    assert amount[0] < amount[1] < amount[2]


def test_the_same_photo_gives_the_same_drawing():
    a, b = (draw_photo(data(face()), PhotoOptions(mode="pen"), 60, 75) for _ in range(2))
    assert a == b


@pytest.mark.parametrize("size", [(3, 3), (1, 400), (400, 1), (12, 900)])
def test_odd_sizes_do_no_harm(size):
    from vecscribe.document import DocumentError
    im = Image.linear_gradient("L").resize(size)
    for mode in ("auto", "pen", "contours"):
        try:
            draw_photo(data(im), PhotoOptions(mode=mode), 60, 75)
        except DocumentError:
            pass                        # nothing to draw


def test_a_flat_picture_is_refused_or_drawn_but_never_a_crash():
    from vecscribe.document import DocumentError
    for tone in (0, 128, 255):
        for mode in ("pen", "contours"):
            try:
                draw_photo(data(Image.new("L", (200, 200), tone)), PhotoOptions(mode=mode), 60, 60)
            except DocumentError:
                pass


def test_the_page_hears_what_was_chosen():
    st = Studio()
    assert st.note_file(data(face()), "a.png").mode == "pen"
    assert st.note_file(data(page()), "a.png").mode == "lines"
    assert st.note_file(data(face()), "a.png", photo={"mode": "hatch"}).mode is None
