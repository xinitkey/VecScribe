"""What makes writing look like a hand: letters that differ from one another, and letters that hold together."""

import math
import random
import tempfile
from pathlib import Path

import pytest

from vecscribe.document import parse_markdown
from vecscribe.fonts import FontLibrary
from vecscribe.layout.hand import BEND, bend, join
from vecscribe.layout.notebook import layout_note
from vecscribe.layout.sheets import SHEETS, HandStyle, make_sheet
from vecscribe.plotting import make_program
from vecscribe.profile import ProfileStore

FONT = FontLibrary().get("caveat")
XH = 2.7
LINE = 10.0
RUSSIAN = "Мама мыла раму. Привет, как дела? Это очень длинное слово: одиннадцать. Что-нибудь ещё, чтобы было что соединять."


def note(text, sheet="notebook", jitter=0.0, variety=0.0, joined=False, seed=1, **kw):
    style = HandStyle(jitter=jitter, variety=variety, joined=joined, seed=seed, hyphenate=False, **kw.pop("style", {}))
    return layout_note(parse_markdown(text), make_sheet(sheet, kw), [FONT], style)


def marks(text, **kw):
    return note(text, **kw).pages[0].marks


def shape(mark):
    """What a letter looks like wherever it stands."""
    x0, y0 = mark[0][0]
    return [[(round(x - x0, 6), round(y - y0, 6)) for x, y in s] for s in mark]


def angle(a, b):
    """Degrees between two directions."""
    cross = a[0] * b[1] - a[1] * b[0]
    return abs(math.degrees(math.atan2(cross, a[0] * b[0] + a[1] * b[1])))


def points(page):
    return [p for s in page.strokes for p in s]


# ---- bend ------------------------------------------------------------------------------------ #
def test_a_letter_that_is_not_bent_stays_as_it_is():
    f = bend(random.Random(3), 1.2, 0.0)
    rnd = random.Random(4)
    for _ in range(200):
        x, y = rnd.uniform(-1, 3), rnd.uniform(-4, 2)
        assert f(x, y) == (x, y)
    assert bend(random.Random(3), 1.2, -1.0)(0.5, -0.5) == (0.5, -0.5)


def test_every_amount_of_bending_uses_the_same_numbers_of_the_generator():
    """So that a style with less variety lays the same letters in the same places."""
    a, b = random.Random(7), random.Random(7)
    bend(a, 1.0, 0.0)
    bend(b, 1.0, 1.7)
    assert a.random() == b.random()


@pytest.mark.parametrize("amount", [0.2, 0.7, 1.0, 1.5, 2.0])
def test_bending_moves_no_point_far(amount):
    worst = 0.0
    for seed in range(150):
        f = bend(random.Random(seed), random.Random(seed).uniform(0.2, 1.6), amount)
        for x in (0.0, 0.4, 0.8, 1.2, 1.6):
            for y in (-3.0, -2.2, -1.5, -1.0, -0.5, 0.0, 0.5, 1.0):
                nx, ny = f(x, y)
                worst = max(worst, math.hypot(nx - x, ny - y))
    assert 0 < worst <= 0.45 * amount and BEND * amount < worst


def test_bending_is_smooth_neighbours_stay_neighbours():
    f = bend(random.Random(11), 1.0, 2.0)
    for y in (-2.0, -1.0, 0.0, 0.5):
        for x in (0.0, 0.5, 1.0):
            a, b = f(x, y), f(x + 0.01, y + 0.01)
            assert math.dist(a, b) < 0.03


def test_two_bends_of_one_letter_differ_and_the_same_seed_gives_the_same_bend():
    pts = [(x / 4, y / 2) for x in range(5) for y in range(-5, 2)]
    one = [bend(random.Random(1), 1.0, 1.0)(*p) for p in pts]
    again = [bend(random.Random(1), 1.0, 1.0)(*p) for p in pts]
    other = [bend(random.Random(2), 1.0, 1.0)(*p) for p in pts]
    assert one == again and one != other and one != pts


def test_a_very_narrow_letter_is_bent_like_a_letter_of_a_hand_not_exploded():
    f = bend(random.Random(5), 0.0, 2.0)
    assert all(math.hypot(*(a - b for a, b in zip(f(x, y), (x, y)))) < 1.0 for x in (0.0, 0.1) for y in (-1.0, 0.0))


# ---- variety and jitter -------------------------------------------------------------------------- #
def test_without_jitter_equal_letters_are_equal_whatever_the_variety():
    for variety in (0.0, 1.0, 2.0):
        m = marks("оооо ввв", variety=variety)
        assert len({str(shape(x)) for x in m[:4]}) == 1 and len({str(shape(x)) for x in m[4:]}) == 1


def test_with_variety_equal_letters_differ():
    m = marks("оооооо", jitter=0.5, variety=0.8)
    assert len({str(shape(x)) for x in m}) == 6
    m = marks("оооооо", jitter=1.0, variety=2.0)
    assert len({str(shape(x)) for x in m}) == 6


def test_variety_alone_changes_the_shape_and_nothing_else():
    """Bending uses the generator whether it bends or not: the letters stand where they stood."""
    plain, lively = marks("мама мыла раму", jitter=0.5, variety=0.0), marks("мама мыла раму", jitter=0.5, variety=0.8)
    assert len(plain) == len(lively) and plain != lively
    for a, b in zip(plain, lively):
        ax = [x for s in a for x, _ in s]
        bx = [x for s in b for x, _ in s]
        assert min(ax) == pytest.approx(min(bx), abs=0.9) and max(ax) == pytest.approx(max(bx), abs=0.9)
    assert sum(1 for a, b in zip(plain, lively) if a != b) > 0.8 * len(plain)


def test_no_variety_no_matter_the_amount_of_jitter_keeps_letters_a_little_different_but_alike():
    m = marks("оооооо", jitter=1.0, variety=0.0)
    assert len({str(shape(x)) for x in m}) == 6
    sizes = [max(y for s in x for _, y in s) - min(y for s in x for _, y in s) for x in m]
    assert max(sizes) / min(sizes) < 1.12


def test_a_hand_with_jitter_but_no_variety_cannot_bend_even_with_a_large_variety_setting():
    assert HandStyle(jitter=0.0, variety=2.0).bending == 0.0
    assert HandStyle(jitter=0.25, variety=1.0).bending == pytest.approx(0.5)
    assert HandStyle(jitter=1.0, variety=1.0).bending == 1.0 and HandStyle(jitter=2.0, variety=2.0).bending == 2.0


@pytest.mark.parametrize("joined", [False, True])
def test_the_same_seed_gives_the_same_hand_and_another_seed_another(joined):
    a, b, c = (marks(RUSSIAN, jitter=0.5, variety=0.8, joined=joined, seed=s) for s in (4, 4, 5))
    assert a == b and a != c


@pytest.mark.parametrize("jitter, variety", [(0.5, 0.8), (1.0, 1.0), (2.0, 2.0)])
def test_letters_never_leave_their_places_far(jitter, variety):
    calm, lively = marks(RUSSIAN), marks(RUSSIAN, jitter=jitter, variety=variety)
    assert len(calm) == len(lively)
    for a, b in zip(calm, lively):
        ax, ay = [x for s in a for x, _ in s], [y for s in a for _, y in s]
        bx, by = [x for s in b for x, _ in s], [y for s in b for _, y in s]
        centre = lambda v: (min(v) + max(v)) / 2
        assert abs(centre(ax) - centre(bx)) < 1.6 * XH and abs(centre(ay) - centre(by)) < 1.6 * XH
        assert abs((max(by) - min(by)) - (max(ay) - min(ay))) < 1.4 * XH


@pytest.mark.parametrize("sheet", sorted(SHEETS))
@pytest.mark.parametrize("joined", [False, True])
def test_letters_never_leave_the_sheet(sheet, joined):
    spec = SHEETS[sheet]
    text = "# Йод ЙОД\n\n" + RUSSIAN * 6 + "\n\nЖизнь, ёлка: «Щ» — 0123456789 jQ_gy"
    for from_zero in (False, True):
        r = note(text, sheet, jitter=2.0, variety=2.0, joined=joined, from_zero=from_zero, style={"slant": 30})
        for page in r.pages:
            for x, y in points(page):
                assert 0 <= x <= spec.width and 0 <= y <= spec.height


def test_letters_stay_within_the_reach_of_the_plotter():
    spec = make_sheet("notebook", {}).within((0, 0, 140, 180))
    r = layout_note(parse_markdown(RUSSIAN * 6), spec, [FONT], HandStyle(jitter=2.0, variety=2.0, joined=True, slant=30))
    for page in r.pages:
        for x, y in points(page):
            assert 0 <= x <= 140 and 0 <= y <= 180


# ---- join ---------------------------------------------------------------------------------------- #
A = [[(0.0, LINE - 3), (1.5, LINE - 0.5), (3.0, LINE - 0.2), (4.2, LINE - 0.15)]]       # runs out to the right at the line
B = [[(5.2, LINE - 0.15), (6.5, LINE - 2.5), (8.0, LINE - 0.2)]]                         # comes in from the left


def test_a_right_running_end_is_joined_to_a_left_coming_one_with_a_smooth_curve_ending_at_its_point():
    i, stroke = join(A, B, XH, LINE)
    assert i == 0 and stroke[:4] == A[0] and stroke[-1] == B[0][0] and len(stroke) > len(A[0]) + 2
    curve = stroke[3:]
    assert angle((stroke[3][0] - stroke[2][0], stroke[3][1] - stroke[2][1]), (curve[1][0] - curve[0][0], curve[1][1] - curve[0][1])) < 35
    arrive = (curve[-1][0] - curve[-2][0], curve[-1][1] - curve[-2][1])
    assert angle(arrive, (B[0][1][0] - B[0][0][0], B[0][1][1] - B[0][0][1])) < 100         # goes on up the stroke of the next letter
    xs, ys = [p[0] for p in curve], [p[1] for p in curve]
    assert min(xs) >= 4.2 - 1e-9 and max(xs) <= 5.2 + 1e-9 and min(ys) > LINE - 1.2 * XH and max(ys) < LINE + 0.5 * XH
    assert all(a[0] <= b[0] + 1e-9 for a, b in zip(curve, curve[1:]))                      # never goes back
    assert join(A, B, XH, LINE) == (i, stroke)                                            # nothing random in it


def test_the_joining_stroke_may_have_to_be_turned_round():
    turned = [list(reversed(A[0]))]
    i, stroke = join(turned, B, XH, LINE)
    assert i == 0 and stroke[:4] == A[0] and stroke[-1] == B[0][0]        # a stroke may run either way: this one is turned to meet the next
    i, stroke = join(A, [list(reversed(B[0]))], XH, LINE)
    assert stroke[-1] == B[0][0] and stroke[:4] == A[0]


def test_the_stroke_of_a_letter_that_is_joined_is_the_one_that_ends_at_the_right():
    other = [(0.2, LINE - 2.0), (0.3, LINE - 0.4), (1.0, LINE - 0.1)]
    i, stroke = join([other, *A], B, XH, LINE)
    assert i == 1 and stroke[:4] == A[0]
    i, stroke = join([*A, other], B, XH, LINE)
    assert i == 0


def ring(cx, r=1.3):
    return [[(cx + 2.7 * math.cos(t / 12 * 2 * math.pi), LINE - r + r * math.sin(t / 12 * 2 * math.pi)) for t in range(13)]]


@pytest.mark.parametrize("a, b", [
    (ring(2.5), B), (A, ring(6.5)),                                                     # rings have no end
    ([[(4.3, LINE - 0.2), (4.33, LINE - 0.2)]], B), (A, [[(5.2, LINE - 0.2), (5.23, LINE - 0.2)]]),     # dots
    ([[(0, LINE - 2.5), (2, LINE - 2.5), (4.2, LINE - 2.45)]], B),                      # a bar high above the line ("т", "г")
    (A, [[(p[0] + 3.5, p[1]) for p in B[0]]]),                                          # too far
    (A, [[(3.0, LINE - 0.1), (4.0, LINE - 2), (5.0, LINE - 0.2)]]),                     # the next one begins before this one ends
    ([[(4.2, LINE - 2), (3, LINE - 0.5), (2, LINE - 0.2)]], B),                         # runs out to the left
    ([], B), (A, []), ([], []),
])
def test_what_cannot_be_joined_is_not(a, b):
    assert join(a, b, XH, LINE) is None


def test_a_next_letter_that_begins_high_is_not_joined_down_to_the_line():
    high = [[(5.2, LINE - 3.0), (6.5, LINE - 3.2), (8.0, LINE - 3.0)]]
    assert join(A, high, XH, LINE) is None


def test_the_join_depends_on_the_size_of_the_letters():
    assert join(A, B, XH, LINE) is not None and join(A, B, 0.8, LINE) is None             # as seen by a very small hand it is far


# ---- joined text ------------------------------------------------------------------------------------ #
def test_a_joined_hand_lifts_the_pen_less_often():
    plain, joined = (note(RUSSIAN, joined=j).pages[0].strokes for j in (False, True))
    profile = ProfileStore(Path(tempfile.mkdtemp()) / "p.json").get()
    n = [make_program(s, 165, 205, profile, True).report.strokes for s in (plain, joined)]
    assert n[1] < n[0] and n[0] - n[1] >= 2
    assert len(plain) == len(joined)                       # the same strokes, some of them made longer


def test_a_joined_hand_lifts_the_pen_less_often_whatever_the_liveliness():
    profile = ProfileStore(Path(tempfile.mkdtemp()) / "p.json").get()
    for jitter, variety in ((0.0, 0.0), (0.5, 0.8)):
        n = [make_program(note(RUSSIAN, jitter=jitter, variety=variety, joined=j).pages[0].strokes, 165, 205, profile, True).report.strokes
             for j in (False, True)]
        assert n[1] < n[0], (jitter, variety)


def test_joining_changes_no_letter_of_its_own():
    plain, joined = (marks(RUSSIAN, joined=j) for j in (False, True))
    assert len(plain) == len(joined)
    changed = 0
    for a, b in zip(plain, joined):
        assert len(a) == len(b)
        for sp, sj in zip(a, b):
            assert len(sj) >= len(sp)
            if sj != sp:
                changed += 1
                assert sj[:len(sp)] in (sp, sp[::-1])         # what was there is still there, and a stroke goes on from it
    assert changed >= 8


def test_a_joined_stroke_ends_where_the_next_letter_has_its_start():
    plain, joined = (marks("мама мыла раму ало", joined=j) for j in (False, True))
    meetings = 0
    for k, (a, b) in enumerate(zip(plain, joined)):
        for sp, sj in zip(a, b):
            if sj != sp:
                nxt = [p for s in plain[k + 1] for p in (s[0], s[-1])]
                assert sj[-1] in nxt
                meetings += 1
    assert meetings >= 3


def test_joining_never_crosses_a_space_a_word_or_a_line():
    plain, joined = marks("о о о о", joined=False), marks("о о о о", joined=True)
    assert plain == joined
    plain, joined = marks("м\n\nм\n\nм", joined=False), marks("м\n\nм\n\nм", joined=True)
    assert plain == joined


def test_digits_punctuation_and_formulas_are_untouched():
    text = "1234 5678 90 .,:; +-=() 100%"
    assert marks(text, joined=False) == marks(text, joined=True)
    text = "$\\frac{a}{b}+\\sqrt{x}$ и $$\\sum_{i=1}^{n} i$$ 123"
    assert marks(text, joined=False) == marks(text, joined=True)
    text = "мама 12 мыла x² раму. ща-ща"
    plain, joined = (marks(text, joined=j) for j in (False, True))
    characters = [c for c in text if not c.isspace()]
    assert len(characters) == len(plain) == len(joined)
    for c, a, b in zip(characters, plain, joined):
        if not c.isalpha():
            assert a == b, c
    assert any(a != b for c, a, b in zip(characters, plain, joined) if c.isalpha())


def test_a_letter_of_another_size_is_not_joined_to_the_one_before_it():
    plain, joined = marks("а$^{2}$а", joined=False), marks("а$^{2}$а", joined=True)
    assert plain == joined
    plain, joined = marks("# мама\n\nмама", joined=False), marks("# мама\n\nмама", joined=True)
    assert len(plain) == len(joined)


def test_a_joined_hand_stays_on_the_sheet_and_in_the_reach():
    for sheet in sorted(SHEETS):
        spec = SHEETS[sheet]
        r = note(RUSSIAN * 5, sheet, jitter=1.0, variety=1.0, joined=True)
        for page in r.pages:
            for x, y in points(page):
                assert 0 <= x <= spec.width and 0 <= y <= spec.height
