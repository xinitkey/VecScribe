"""Graphs of functions and the fenced blocks of a text: formulas, curves, axes, the way to the page."""

import io
import itertools
import math
import random
import re
import time
from pathlib import Path

import numpy as np
import pytest

from test_app import http     # noqa: F401  (the fixture)

import vecscribe
from vecscribe.document import Align, DocumentError, Kind, file_as_text, parse_markdown, to_markdown
from vecscribe.document import picture as pictures
from vecscribe.document import plot
from vecscribe.document.expression import Expression, FormulaError, constant, written
from vecscribe.document.model import Block, Picture, Span
from vecscribe.document.picture import draw_picture, fenced_picture
from vecscribe.document.plot import CROSS, Range, draw_graph, read_graph
from vecscribe.fonts import FontLibrary
from vecscribe.notes import with_pictures
from vecscribe.profile import ProfileStore
from vecscribe.studio import Studio

LIBRARY = FontLibrary()
FONTS = LIBRARY.chain("caveat")


def graph(text, width=140.0, height=180.0, **kw):
    return draw_graph(text.encode(), FONTS, width, height, **kw)


def drawing(text, width=100.0, height=70.0):
    return plot._Drawing(read_graph(text.encode()), FONTS, width, height)


def curves(text, width=100.0, height=70.0):
    """The strokes of every curve in the units of the graph."""
    d = drawing(text, width, height)

    def back(p):
        return (d.x.lo + (p[0] - d.left) / d.w * (d.x.hi - d.x.lo), d.y.hi - (p[1] - d.top) / d.h * (d.y.hi - d.y.lo))
    return [[[back(p) for p in s] for s in d._curve(c)] for c in d.g.curves]


def near(point):
    """As exact as a chord is."""
    return pytest.approx(point, abs=0.003)


def refused(text, width=140.0, height=180.0):
    with pytest.raises(DocumentError) as e:
        graph(text, width, height)
    return e.value


# ---- formulas ---------------------------------------------------------------------------------- #
X = 1.7


@pytest.mark.parametrize("text, python", [
    ("2x", "2*x"), ("3sin(x)", "3*sin(x)"), ("x(x+1)", "x*(x+1)"), ("(x+1)(x-1)", "(x+1)*(x-1)"), ("x^2/4 - 1", "x**2/4-1"),
    ("-x^2", "-x**2"), ("2^-x", "2**-x"), ("2^x^2", "2**(x**2)"), ("x**2", "x**2"), ("x²", "x**2"), ("x⁻¹", "1/x"), ("--x", "x"),
    ("|x-3|", "abs(x-3)"), ("||x|-3|", "abs(abs(x)-3)"), ("2|x|", "2*x"), ("|x||x-5|", "x*abs(x-5)"), ("|(|x|-2)|", "abs(x-2)"),
    ("sin²x", "sin(x)**2"), ("sin^2 x", "sin(x)**2"), ("sin 2x", "sin(2*x)"), ("sin 2(x+1)", "sin(2*(x+1))"), ("xsinx", "x*sin(x)"),
    ("sin x cos x", "sin(x)*cos(x)"), ("sin cos x", "sin(cos(x))"), ("sin -x", "-sin(x)"), ("cos(x)^2", "cos(x)**2"),
    ("tg x", "tan(x)"), ("tan(x)", "tan(x)"), ("ctg(x)", "1/tan(x)"), ("arctg x", "atan(x)"), ("arcctg x", "pi/2-atan(x)"), ("sh x", "sinh(x)"),
    ("lg x", "log10(x)"), ("ln x", "log(x)"), ("log(x)", "log10(x)"), ("log2(x)", "log2(x)"), ("log_3 x", "log(x,3)"), ("log(2; x)", "log2(x)"),
    ("root(x)", "sqrt(x)"), ("root(3; x)", "x**(1/3)"), ("root(x; 3)", "x**(1/3)"), ("√x", "sqrt(x)"), ("2√(x+1)", "2*sqrt(x+1)"),
    ("e^x", "e**x"), ("e^(-x)", "e**-x"), ("exp(x)", "exp(x)"), ("xe^x", "x*e**x"), ("2πx", "2*pi*x"), ("2pi x", "2*pi*x"), ("пи x", "pi*x"),
    ("0,5x", "0.5*x"), ("0.5x", "0.5*x"), (".5x", "0.5*x"), ("max(x; 1)", "x"), ("min(x, 1,5)", "1.5"), ("х^2", "x**2"), ("2·x", "2*x"),
    ("x÷2", "x/2"), ("x:2", "x/2"), ("1/2x", "x/2"), ("x*-2", "-2*x"), ("floor(x)", "1"), ("sign(-x)", "-1"), ("[x+1](x)", "(x+1)*x"), ("SIN(X)", "sin(x)"),
])
def test_formulas_as_people_type_them(text, python):
    assert Expression(text, "x")(np.array([X]))[0] == pytest.approx(eval(python, {**vars(math), "abs": abs, "x": X}), rel=1e-12)


@pytest.mark.parametrize("text, reason, what", [
    ("", "end", ""), ("x+", "end", ""), ("(", "end", ""), ("sin", "end", ""), ("x^", "end", ""), ("√", "end", ""), ("|", "end", ""), ("x|", "end", ""),
    ("(x", "bracket", ""), ("sin(x", "bracket", ""), ("|x", "bracket", ""), ("x)", "sign", ")"), ("sin()", "sign", ")"), ("*x", "sign", "*"),
    ("x^^2", "sign", "^"), ("x=2", "sign", "="), ("x,2", "sign", ","), ("(x,1)", "sign", ","), ("x!", "sign", "!"), ("²", "sign", "²"),
    ("foo(x)", "name", "foo"), ("lambda", "name", "lambda"), ("t", "name", "t"), ("sine(x)", "name", "sine"), ("__import__('os')", "sign", "_"),
    ("2 3", "number", "3"), ("x2", "number", "2"), ("1e5", "number", "5"), ("root(1;2;3)", "arguments", "root"), ("min(x)", "arguments", "min"),
    ("sin(x;1)", "arguments", "sin"), ("x" * 401, "long", ""), ("(" * 60 + "x" + ")" * 60, "deep", ""), ("^".join("x" * 100), "deep", ""),
    ("sin " * 90 + "x", "deep", ""), ("|" * 100, "deep", ""), ("√" * 100 + "x", "deep", ""),
])
def test_what_is_no_formula_is_refused_with_a_reason(text, reason, what):
    with pytest.raises(FormulaError) as e:
        Expression(text, "x")
    assert (e.value.reason, e.value.what) == (reason, what) and (not what or what in str(e.value))


def test_values_where_there_are_none():
    xs = np.array([-1.0, 0.0, 4.0])
    for text, want in (("sqrt(x)", [None, 0, 2]), ("ln(x)", [None, -math.inf, math.log(4)]), ("1/x", [-1, math.inf, 0.25]), ("0/x", [0, None, 0]),
                       ("root(3; x)", [-1, 0, 4 ** (1 / 3)]), ("root(2; x)", [None, 0, 2]), ("x^(1/3)", [None, 0, 4 ** (1 / 3)]),
                       ("9^9^9^9", [math.inf] * 3), ("5", [5, 5, 5]), ("0/0", [None] * 3)):
        got = Expression(text, "x")(xs)
        assert got.shape == xs.shape and all(math.isnan(g) if w is None else g == pytest.approx(w) for g, w in zip(got, want)), text
    assert constant("3pi/2") == pytest.approx(1.5 * math.pi) and Expression("2+x", "x").varies and not Expression("pi", "x").varies


@pytest.mark.parametrize("text, comma, pieces", [
    ("x^2/4-1", False, [("x", False), ("2", True), ("/4 - 1", False)]), ("sin(x)", False, [("sin x", False)]), ("2*sin(2x)", False, [("2sin(2x)", False)]),
    ("e^(-x)", False, [("e", False), ("-x", True)]), ("e^(-x^2)", False, [("e", False), ("-x²", True)]), ("sqrt(x+1)", False, [("√(x + 1)", False)]),
    ("sqrt(x)", False, [("√x", False)]), ("abs(x-2)+1", False, [("|x - 2| + 1", False)]), ("-x**2", False, [("-x", False), ("2", True)]),
    ("0.5x", True, [("0,5x", False)]), ("0,5x", False, [("0.5x", False)]), ("2pi*x", False, [("2π·x", False)]), ("log2(x)", False, [("log₂ x", False)]),
    ("|x|-1", False, [("|x| - 1", False)]), ("root(3;x)", False, [("root(3; x)", False)]),
    # a power of a power: 2^x^2 is 2^(x^2), not 2^x times something
    ("2^x^2", False, [("2", False), ("x²", True)]), ("e^x^2", False, [("e", False), ("x²", True)]), ("x^2^3", False, [("x", False), ("2³", True)]),
    ("2^-x^2", False, [("2", False), ("-x²", True)]), ("2^(x+1)^2", False, [("2", False), ("(x+1)²", True)]), ("x^2²", False, [("x", False), ("2²", True)]),
    ("2^x²", False, [("2", False), ("x²", True)]), ("2^2^x", False, [("2^2", False), ("x", True)]), ("x^2+x^3", False, [("x", False), ("2", True), (" + x", False), ("3", True)]),
])
def test_a_formula_is_written_as_by_hand(text, comma, pieces):
    assert written(text, "x", comma) == pieces


# ---- the block ------------------------------------------------------------------------------------- #
def test_all_that_a_graph_can_say():
    g = read_graph("""y = sin(x)
        f(x) = x^2
        x = cos(t), y = 0,5sin(t)
        y = t; x = t^2
        x = 2
        (1; 2) (3; 4,5), (-1, 2) (1.5, 2.5) (sqrt(4); -pi)
        line (0;0) (1,5; 2)
        линия (0;0) (1; 2)
        x: -2pi..2π
        y: -1,5 .. 3
        t: 0…4
        width = 80 mm
        height = 50,5
        grid = yes
        equal = да
        """.encode())
    assert [c.kind for c in g.curves] == ["function", "function", "parametric", "parametric", "vertical", "points", "line", "line"]
    assert (g.width, g.height, g.grid, g.equal) == (80, 50.5, True, True)
    assert g.x == Range(-2 * math.pi, 2 * math.pi, True) and g.y == Range(-1.5, 3) and g.t == Range(0, 4)
    assert g.curves[5].points == [(1, 2), (3, 4.5), (-1, 2), (1.5, 2.5), (2, -math.pi)] and g.curves[6].points == [(0, 0), (1.5, 2)]
    assert [c.label for c in g.curves[:4]] == [[("y = sin x", False)], [("f(x) = x", False), ("2", True)], [("f₃", False)], [("f₄", False)]]
    assert read_graph(b"y=1").width is None and read_graph(b"x: 0..2pi\ny=x").x.pi and not read_graph(b"x: 0..2\ny=x").x.pi


@pytest.mark.parametrize("text, line, reason, what", [
    ("y = foo(x)", 1, "name", "foo"), ("y = x\n\ny = (x", 3, "bracket", ""), ("y = x\nhello", 2, "unknown", ""), ("x: 5..1\ny = x", 1, "range", ""),
    ("x: 1..1\ny = x", 1, "range", ""), ("x: 0..1/0\ny = x", 1, "range", ""), ("x: 1000000000..1000000001\ny = x", 1, "range", ""),
    ("x: a..b\ny = x", 1, "name", "a"), ("(1; 2; 3)", 1, "point", ""), ("(1; 2", 1, "point", ""), ("(1)", 1, "point", ""), ("(1; 2) x (3; 4)", 1, "point", ""),
    ("(1/0; 2)", 1, "point", ""), ("y = x\ngrid = maybe", 2, "setting", "grid = maybe"), ("width = wide", 1, "setting", "width = wide"),
    ("x = t", 1, "name", "t"), ("y = cos(t)", 1, "name", "t"), ("foo = x", 1, "unknown", ""), ("y = x\n" * 20, 17, "many", ""),
    ("line " + "(1;2)" * 401, 1, "long", ""), ("line " + "(1;2)" * 390 + "\n(1;2) (1;2) (1;2) (1;2) (1;2) (1;2) (1;2) (1;2) (1;2) (1;2) (1;2)", 2, "many", ""),
    ("y = " + "x" * 10 ** 6, 1, "long", ""), ("y = x\n" + "(" * 10 ** 6, 2, "long", ""), ("width = " + " " * 10 ** 6 + "x", 1, "long", ""),
])
def test_a_wrong_line_is_named(text, line, reason, what):
    begin = time.monotonic()
    e = refused(text)
    assert (e.code, e.values["line"], e.values["reason"], e.values["what"]) == ("graph_formula", line, reason, what)
    assert e.values["why"] and f"line {line}" in str(e) and time.monotonic() - begin < 2


def test_a_graph_without_anything_to_draw():
    assert refused("").code == refused("x: 0..1\ngrid = yes").code == "graph_empty"
    assert refused("y = sqrt(-1 - x^2)").code == refused("y = x\nx: 0..1\ny: 5..6").code == refused("(9; 9)\nx: 0..1\ny: 0..1").code == "graph_nothing"
    assert refused("y = x", 15, 100).code == refused("y = x", 100, 15).code == refused("y = x\ny: 0..1000\nequal = yes").code == "graph_small"
    assert refused("\n".join(f"y = sin({300 + k}x)" for k in range(16))).code == "graph_dense"


# ---- curves ------------------------------------------------------------------------------------------ #
@pytest.mark.parametrize("text, f", [
    ("y = sin(x)", math.sin), ("y = x^2/4 - 1", lambda x: x * x / 4 - 1), ("y = |x| - 1", lambda x: abs(x) - 1), ("y = e^(-x^2)", lambda x: math.exp(-x * x)),
    ("y = sin(8x)", lambda x: math.sin(8 * x)), ("y = 2", lambda x: 2.0), ("y = arctg(20x)", lambda x: math.atan(20 * x))])
def test_a_curve_is_exact_smooth_and_has_few_points(text, f):
    d = drawing(text + "\ny: -3..3")
    [[*points]], mm = curves(text + "\ny: -3..3"), d.h / 6
    stroke = [p for s in points for p in s]
    assert len(points) == 1
    for (x0, y0), (x1, y1) in zip(stroke, stroke[1:]):
        for t in (0.0, 0.5):        # also between the points
            x, y = x0 + (x1 - x0) * t, y0 + (y1 - y0) * t
            near = [f(x + dx / (d.w / 10)) for dx in np.linspace(-0.06, 0.06, 13)]
            assert min(near) - 0.06 / mm <= y <= max(near) + 0.06 / mm, (x, y)
    assert len(stroke) < {"y = 2": 10, "y = sin(8x)": 700}.get(text, 150)


def test_nothing_connects_the_branches_of_a_curve():
    [tangent] = curves("y = tg x\nx: -2pi..2pi\ny: -4..4")
    assert len(tangent) == 5 and sum(s[0][1] == pytest.approx(-4) and s[-1][1] == pytest.approx(4) for s in tangent) == 3
    for s in tangent:
        assert all(b[1] > a[1] for a, b in zip(s, s[1:])) and s[-1][0] - s[0][0] < math.pi
    [inverse] = curves("y = 1/x\nx: -5..5\ny: -3..3")
    assert [len(s) > 3 for s in inverse] == [True, True] and inverse[0][-1] == near((-1 / 3, -3)) and inverse[1][0] == near((1 / 3, 3))
    [steps] = curves("y = floor(x)\nx: -2..3\ny: -3..3")
    assert len(steps) == 5
    for n, s in enumerate(steps):
        assert s[0] == pytest.approx((n - 2, n - 2), abs=1e-6) and s[-1] == pytest.approx((n - 1, n - 2), abs=1e-6)
    [square] = curves("y = 1/x^2\nx: -5..5\ny: 0..4")
    assert len(square) == 2 and square[0][-1] == near((-0.5, 4)) and square[1][0] == near((0.5, 4))
    [sign] = curves("y = sign(x - 1/3)\ny: -2..2")
    assert [s[-1][0] for s in sign][0] == pytest.approx(1 / 3, abs=1e-6) and len(sign) == 2
    [steep] = curves("y = root(3; x)\nx: -1..1")        # upright at zero, and yet one line
    assert len(steep) == 1


def test_a_curve_begins_exactly_where_it_has_values():
    [root] = curves("y = sqrt(x)\nx: -2..4")
    assert len(root) == 1 and root[0][0] == pytest.approx((0, 0), abs=1e-6) and root[0][-1] == pytest.approx((4, 2))
    [circle] = curves("y = sqrt(1 - x^2)\nx: -2..2")
    assert circle[0][0] == pytest.approx((-1, 0), abs=1e-5) and circle[0][-1] == pytest.approx((1, 0), abs=1e-5)
    [log] = curves("y = ln x\nx: -1..4\ny: -3..2")
    assert len(log) == 1 and log[0][0] == near((math.exp(-3), -3))
    [two] = curves("y = sqrt(x^2 - 1)\nx: -2..2")
    assert len(two) == 2 and two[0][-1] == pytest.approx((-1, 0), abs=1e-5) and two[1][0] == pytest.approx((1, 0), abs=1e-5)


def test_curves_stay_within_the_frame_and_reach_its_edge():
    text = "y = 5sin(3x)\ny = x^3\nx = 4cos(t), y = 4sin(t)\nline (-9; -9) (9; 8)\nx = 1\nx: -3..3\ny: -2..2"
    d = drawing(text)
    for c in d.g.curves:
        for x, y in (p for s in d._curve(c) for p in s):
            assert d.left <= x <= d.left + d.w + 1e-9 and d.top - 1e-9 <= y <= d.top + d.h + 1e-9
    wave, cube, circle, line, upright = curves(text)
    assert {round(abs(p[1]), 9) for s in wave[1:-1] for p in (s[0], s[-1])} == {2} and len(circle) == 0
    assert cube[0][0] == near((-2 ** (1 / 3), -2)) and cube[0][-1] == near((2 ** (1 / 3), 2))
    assert len(line) == 1 and line[0][0] == near((-9 + 7 * 18 / 17, -2)) and line[0][-1] == near((-9 + 11 * 18 / 17, 2))
    assert upright == [[pytest.approx((1, -2)), pytest.approx((1, 2))]]


def test_equal_scales():
    d = drawing("x = 2cos(t), y = 2sin(t)\nequal = yes")
    assert d.w / (d.x.hi - d.x.lo) == pytest.approx(d.h / (d.y.hi - d.y.lo)) and d.width < 100 and d.height <= 70
    [circle] = d._curve(d.g.curves[0])
    xs, ys = zip(*circle)
    assert max(xs) - min(xs) == pytest.approx(max(ys) - min(ys), abs=0.1) and circle[0] == pytest.approx(circle[-1], abs=1e-6)


def test_ranges_nobody_gave():
    def ranges(text):
        d = drawing(text)
        return [round(v, 6) for v in (*d.x[:2], *d.y[:2])]
    assert ranges("y = sin(x)")[:2] == [-5, 5] and ranges("y = sin(x)")[2] == -ranges("y = sin(x)")[3] and 1 <= ranges("y = sin(x)")[3] <= 1.3
    assert ranges("y = x^2")[2] == 0 and 25 <= ranges("y = x^2")[3] <= 28
    for text in ("y = 1/x", "y = tg x", "y = 1/(x-1)^2"):           # poles do not squeeze the rest
        assert max(map(abs, ranges(text)[2:])) < 12, text
    assert ranges("(1; 2) (3; 4,5)")[0] == 0 and 3 < ranges("(1; 2) (3; 4,5)")[1] < 4
    assert ranges("(2000; 5) (2010; 7)")[0] > 1990 and ranges("y = x\n(8; 1)")[1] > 8 and ranges("y = 3")[2:] == [0, 4.8]


# ---- axes ------------------------------------------------------------------------------------------- #
def labels(text, width=100.0, height=70.0):
    d = drawing(text, width, height)
    return d.x_ticks.labels, d.y_ticks.labels


def test_ticks():
    assert labels("y = x\nx: -6..6\ny: -3..3")[0] == [str(n) for n in range(-6, 7)]
    assert labels("y = x\nx: 0..1\ny: 0..1")[0][:3] == ["0", "0.1", "0.2"] and "1" in labels("y = x\nx: 0..1\ny: 0..1")[0]
    assert labels("y = 0,5x\nx: 0..1\ny: 0..1")[0][:3] == ["0", "0,1", "0,2"]
    assert labels("y = tg x\nx: -2pi..2pi")[0][1::2] == ["-3π/2", "-π/2", "π/2", "3π/2"] or labels("y = tg x\nx: -2pi..2pi")[0] == ["-2π", "-π", "0", "π", "2π"]
    assert labels("y = x\nx: 0..pi\ny: 0..pi")[0][:3] == ["0", "π/6", "π/3"]
    assert labels("y = x\nx: 0..20pi")[0] [-1] == "20π"
    d = drawing("y = 1200000x\nx: 0..10")
    assert d.y_ticks.power == 7 and d.y_ticks.labels[-1] == "1.2"
    assert drawing("y = x/100000\nx: 0..10").y_ticks.power == -4
    for text, width in itertools.product(("y = x\nx: -50..50", "y = sin(x)\nx: -7pi..9pi", "y = x\nx: 1000..1002", "y = 12345x"), (30, 60, 140)):
        d = drawing(text, width, 60)
        for ticks, r, length in ((d.x_ticks, d.x, d.w), (d.y_ticks, d.y, d.h)):
            at = [(v - r.lo) / (r.hi - r.lo) * length for v in ticks.values]
            assert all(0 - 1e-6 <= a <= length + 1e-6 for a in at)
            if ticks is d.x_ticks:      # no label runs into the next one
                wide = [d._wide(s) for s in ticks.labels]
                assert all(b - a > (u + v) / 2 + 1 for a, b, u, v in zip(at, at[1:], wide, wide[1:]))


def test_the_axes_stand_at_zero_or_at_the_edge():
    d = drawing("y = x\nx: -2..6\ny: -1..3")
    assert (d.axis_x, d.axis_y) == (0, 0)
    d = drawing("y = x\nx: 2..6\ny: 1..3")
    assert (d.axis_x, d.axis_y) == (2, 1)
    d = drawing("y = x\nx: -6..-2\ny: -3..-1")
    assert (d.axis_x, d.axis_y) == (-2, -1) and d.labels_right and d.labels_above
    d.drawn()
    strokes = d.sheet.lines
    long, half = plot.ARROW
    heads = [ln.points for ln in strokes if len(ln.points) == 3 and math.dist(ln.points[0], ln.points[1]) == pytest.approx(math.hypot(long, half))]
    assert len(heads) == 2


@pytest.mark.parametrize("text", [
    "y = sin(x)\ny = x^2/4 - 1\nx: -6..6\ny: -3..3", "y = 1/x^2\nx: 2..10", "y = -x^2 - 3\nx: -8..-1", "y = 1200000x + 5000000\nx: 0..10", "y = x\ny = -x\ny = 2x\ny = x/2",
    "y = 1000 + sin(x)\nx: 100..110", "(1; 2) (3; 4,5)", "y = arctg x\ny: -pi..pi\ngrid = yes"])
@pytest.mark.parametrize("size", [(100, 70), (45, 45), (140, 30)])
def test_all_of_it_stands_on_its_place(text, size):
    d = graph(f"{text}\nwidth = {size[0]}\nheight = {size[1]}")
    assert (d.width, d.height) == size and not d.missing
    for x, y in (p for s in d.strokes for p in s):
        assert -0.8 <= x <= size[0] + 0.8 and -0.8 <= y <= size[1] + 0.8


def test_curves_are_told_apart_and_named():
    d = drawing("y = 1\ny = 2\ny = 3\ny = 4\nx: 0..9\ny: 0..5")
    d.drawn()
    level = {y: [ln for ln in d.sheet.lines if math.dist(ln.points[0], ln.points[-1]) > 50
                 and all(p[1] == pytest.approx(d._at(0, y)[1]) for p in ln.points)] for y in (1, 2, 3, 4)}
    assert [tuple(level[y][0].dashes) for y in (1, 2, 3, 4)] == list(plot.STYLES) and len(set(plot.STYLES)) == 4
    with_names, without = graph("y = x\nx: -3..3"), graph("y = x + 0x + 0x + 0x + 0x\nx: -3..3")
    assert len(with_names.strokes) > len(without.strokes) >= 10


def test_a_grid_is_dashed_and_spares_the_letters():
    d = drawing("y = x/9\nx: -4..4\ny: -3..3\ngrid = yes")
    plain, grid = len(drawing("y = x/9\nx: -4..4\ny: -3..3").drawn().strokes), d.drawn()
    assert len(grid.strokes) > plain + 100
    dashes = [ln.points for ln in d.sheet.lines[-200:]]
    assert all(len(s) == 2 and math.dist(*s) <= plot.GRID[0] + 1e-6 for s in dashes)
    assert not any(d.places.met((min(a[0], b[0]), min(a[1], b[1]), max(a[0], b[0]), max(a[1], b[1])), 0, 0) for a, b in dashes)


def test_points_are_crosses_and_a_line_joins_them():
    d = drawing("(1; 2) (3; 4) (99; 1)\nx: 0..5\ny: 0..5")
    strokes = [[tuple(round(v, 6) for v in p) for p in s] for s in d.drawn().strokes]
    for x, y in (d._at(1, 2), d._at(3, 4)):
        assert [(round(x - CROSS, 6), round(y - CROSS, 6)), (round(x + CROSS, 6), round(y + CROSS, 6))] in strokes
    joined = curves("line (1; 2) (3; 4) (4; 1)\nx: 0..5\ny: 0..5")[0]
    assert len(joined) == 1 and [pytest.approx(p) for p in joined[0]] == [(1, 2), (3, 4), (4, 1)]


def test_the_figures_are_of_the_note_s_font():
    ink = {font: draw_graph(b"y = x", LIBRARY.chain(font), 100, 70).strokes for font in ("caveat", "shantell")}
    assert ink["caveat"] != ink["shantell"]
    pictures._cache.clear()
    p = Picture("plot.graph", b"y = x")
    for font in ("caveat", "shantell", "caveat"):           # also when it is remembered
        assert draw_picture(p, LIBRARY.chain(font), 100, 70).strokes == ink[font]
    assert draw_picture(p, FONTS, 100, 70) is draw_picture(p, FONTS, 100, 70)


# ---- in a text ------------------------------------------------------------------------------------------ #
@pytest.fixture
def studio(tmp_path):
    s = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    pictures._cache.clear()
    yield s
    s.disconnect()


TEXT = """before

```qr
https://example.org
width = 30
```

```graph
y = sin(x)
grid = no
```

after
"""


def test_a_fenced_block_is_a_picture():
    qr, graph_ = [b for b in parse_markdown(TEXT) if b.kind is Kind.PICTURE]
    assert qr == Block(Kind.PICTURE, align=Align.CENTER, picture=Picture("code.qr", b"https://example.org\nwidth = 30", 30.0))
    assert graph_ == Block(Kind.PICTURE, align=Align.CENTER, picture=Picture("plot.graph", b"y = sin(x)\ngrid = no"))
    assert [b.text for b in parse_markdown(TEXT) if b.kind is Kind.PARAGRAPH] == ["before", "after"]
    assert not any(b.kind is Kind.CODE for b in parse_markdown(TEXT))


@pytest.mark.parametrize("word, name", [("qr", "code.qr"), ("QR", "code.qr"), (" qr ", "code.qr"), ("qr-код", "code.qr"), ("graph", "plot.graph"),
                                        ("График", "plot.graph"), ("graph wide", "plot.graph"), ("", None), ("python", None), ("qrcode", None), ("graphs", None)])
def test_the_words_of_fences(word, name):
    for marks in ("```", "~~~~"):
        blocks = parse_markdown(f"{marks}{word}\ny = x\n\nb\n{marks}\n")
        if name:
            assert [(b.kind, b.picture.name, b.picture.data) for b in blocks] == [(Kind.PICTURE, name, b"y = x\n\nb")]
        else:
            assert blocks == [Block(Kind.CODE, [Span(t)]) for t in ("y = x", "", "b")]


@pytest.mark.parametrize("text", [
    TEXT, "```график\ny = tg x\n```", "```qr-код\nтекст\n\nещё\nwidth = 40\n```", "```qr\n```", "~~~qr\n```\ninside\n```\n~~~", "```graph\n\n\n```",
    "текст\n\n```graph\ny = |x|\nx: -1,5..1,5\n```\n\n- a\n- b", "````qr\n```\n~~~\n````", "```qr\n  kept  \n| a | b |\n# x\n```"])
def test_a_block_is_written_as_it_was_read(text):
    blocks = parse_markdown(text)
    again = to_markdown(blocks)
    found = [b.picture.data for b in blocks if b.picture]
    assert found and [b.picture.data for b in parse_markdown(again) if b.picture] == found
    assert parse_markdown(to_markdown(parse_markdown(again))) == parse_markdown(again) and to_markdown(parse_markdown(again)) == again
    words = re.findall(r"^\s*(?:```+|~~~+)([a-zа-я-]+)", text, re.M)
    assert re.findall(r"^\s*(?:```+|~~~+)([a-zа-я-]+)", again, re.M) == words


def test_the_decimal_sign_is_that_of_the_text():
    def options(text):
        return dict(next(b.picture.options for b in parse_markdown(text) if b.picture))
    assert options("Рисунок\n\n```graph\ny = x\n```") == {"comma": "true"} and options("Figure\n\n```graph\ny = x\n```") == {}
    assert options("Рисунок\n\n```qr\ny = x\n```") == {}
    assert graph("y = x/10").strokes != graph("y = x/10", comma=True).strokes
    assert graph("y = 0.1x").strokes == graph("y = 0.1x", comma=True).strokes
    assert fenced_picture("python", ["y = x"]) is None and fenced_picture("", []) is None


def test_they_stand_on_the_sheet_in_the_middle(studio):
    note = studio.note_text(TEXT)
    plain = studio.note_text("before\n\nafter")
    assert not note.problems and not note.left_out and not note.missing and len(note.sheets) == 1
    new = len(note.sheets[0]) - len(plain.sheets[0])
    assert new > 120
    program = studio.program(note.sheets[0], note.spec.width, note.spec.height)     # and it can be plotted
    assert program.report.strokes > 100


def test_a_block_that_cannot_be_drawn_is_explained_and_the_note_goes_on(studio):
    note = studio.note_text("before\n\n```graph\ny = foo(x)\n```\n\n```qr\n" + "x" * 100 + "\nwidth = 25\n```\n\n```qr\n```\n\n```graph\n```\n\n![](gone.png)\n\nafter")
    assert [(p["code"], p["message"]) for p in note.problems] == [
        ("graph_formula", "graph, line 1: unknown name “foo”"),
        ("qr_small", "the squares of this QR code would be too small for a pen: it has to be at least 35 mm wide"),
        ("qr_empty", "the QR code has nothing to say"), ("graph_empty", "the graph has neither a function nor points")]
    assert note.problems[0]["values"] == {"line": 1, "why": "unknown name “foo”", "reason": "name", "what": "foo"}
    assert note.problems[1]["values"] == {"least": 35}
    assert note.left_out == {"file": 1}         # the rest is told as before
    assert len(note.sheets[0]) == len(studio.note_text("before\n\nafter").sheets[0])


def test_no_file_is_looked_up_for_them(studio, tmp_path):
    asked = []
    text = TEXT + "\n\n```qr\n```\n\n![](a.png)\n"
    note = studio.note_file(text.encode(), "n.md", pictures=lambda name: asked.append(name))
    assert asked == ["a.png"] and [p["code"] for p in note.problems] == ["qr_empty"]
    studio.pictures.folder.mkdir(parents=True)
    (studio.pictures.folder / "code.qr").write_bytes(b"not this")
    assert [p["code"] for p in studio.note_text("```qr\n```").problems] == ["qr_empty"]
    with pytest.raises(DocumentError):
        studio.add_picture(b"y = x", "plot.graph")
    assert parse_markdown("![](code.qr)")[0].kind is Kind.PARAGRAPH


def test_a_file_as_a_text_keeps_them(monkeypatch):
    import vecscribe.document as document
    blocks = parse_markdown(TEXT) + [Block(Kind.PICTURE, picture=Picture("a.png", b"x"))]
    monkeypatch.setattr(document, "load_document", lambda *a: blocks)
    kept = file_as_text(b"", "a.docx", None, lambda p: f"kept-{p.name}")[0]
    assert "![](kept-a.png)" in kept and "```qr\nhttps://example.org\nwidth = 30\n```" in kept and "kept-code" not in kept
    without = file_as_text(b"", "a.docx")[0]
    assert "a.png" not in without and "```graph\ny = sin(x)\ngrid = no\n```" in without
    assert [b.picture.name for b in with_pictures(blocks, False) if b.picture] == ["code.qr", "plot.graph"]


def test_the_page_is_told(http):
    status, note = http("POST", "/api/note", {"text": "```graph\ny = x +\n```\n\n```qr\nhello\n```"})
    assert status == 200 and note["problems"] == [{"code": "graph_formula", "message": "graph, line 1: the formula breaks off",
                                                   "values": {"line": 1, "why": "the formula breaks off", "reason": "end", "what": ""}}]
    assert len(note["sheets"][0]) > 20 and http("POST", "/api/note", {"text": "x"})[1]["problems"] == []


def test_every_reason_is_translated_and_said():
    from test_web import node
    strings = (Path(vecscribe.__file__).parent / "web" / "i18n.js").read_text("utf-8")
    for reason, text in plot.WHY.items():
        assert f'"why.{reason}":' in strings and ("{what}" in text) == ("{what}" in strings.split(f'"why.{reason}":')[1].split("]")[0]), reason
    said = node("""lang = "ru"; const out = [];
        for (const p of [{code: "graph_formula", values: {line: 2, why: "unknown name foo", reason: "name", what: "foo"}, message: "m"},
                         {code: "qr_small", values: {least: 35}, message: "m"}, {code: "", values: {}, message: "as it is"},
                         {code: "graph_formula", values: {line: 1, why: "because", reason: "new"}, message: "m"}]) out.push(problemText(p));
        console.log(JSON.stringify(out));""")
    assert said == ["График, строка 2: непонятное имя «foo»", "QR-код получится слишком мелким для пера: нужна ширина не меньше 35 мм", "as it is",
                    "График, строка 1: because"]


# ---- whatever is typed -------------------------------------------------------------------------------------- #
BITS = ["y", "x", "t", "=", "(", ")", "+", "-", "*", "/", "^", "**", "|", ",", ";", ":", "..", "sin", "cos", "tg", "ln", "lg", "sqrt", "root", "abs",
        "floor", "exp", "pi", "e", "π", "√", "²", "1", "2", "0", "0,5", "3.25", "999999999", "9^9^9", "line", "x:", "y:", "t:", "width = ", "grid = yes",
        "equal = yes", "height = 30", "\n", "\n", "\n", " ", "f(x) = ", "y = ", "x = cos(t), y = ", "(1; 2)", "(0;0)", "-5..5", "2x", "х", "log2", "max(",
        "1e9", "∞", "\x00", "й", "'", "\\", "__import__", "🙂", "%", "!"]
VALUES = ["x", "2", "0", "x^2", "sin(x)", "1/x", "ln(x)", "sqrt(x)", "tan(9x)", "floor(x)", "|x|", "9^x", "x^x", "exp(exp(x))", "1/sin(x)", "0*x", "1/0", "0/0"]
RANGES = ["", "x: -1000000..1000000", "x: 0..0.00001", "y: 0..1", "x: -2pi..7pi\nequal = yes", "x: 999999999..1000099999", "y: -100000..-1\nx: -9..-8\ngrid=yes"]


def anything(rnd):
    kind = rnd.random()
    if kind < 0.4:
        return "".join(rnd.choice(BITS) for _ in range(rnd.randint(1, 30)))
    if kind < 0.7:
        return "\n".join(rnd.choice(["y = ", "f(x) = ", "x = cos(t), y = ", "x: ", "y: "])
                         + "".join(rnd.choice(BITS[:35]) for _ in range(rnd.randint(1, 9))).replace("=", "") for _ in range(rnd.randint(1, 4)))
    a, b, c = (rnd.choice(VALUES) for _ in range(3))
    return f"y = {a}{rnd.choice('+-*/^')}({b}){rnd.choice('+-*/^')}({c})\n{rnd.choice(RANGES)}"


def test_whatever_is_typed_is_drawn_or_refused():
    rnd, drawn, slowest = random.Random(20), 0, 0.0
    for n in range(2000):
        text = anything(rnd)
        for name in ("plot.graph", "code.qr") if n % 4 == 0 else ("plot.graph",):
            begin = time.process_time()
            try:
                d = pictures._draw(Picture(name, text.encode()), FONTS, rnd.choice([25, 60, 140]), rnd.choice([25, 60, 200]))
                drawn += 1
                assert all(math.isfinite(v) for s in d.strokes for p in s for v in p), text
                assert all(-1.5 < x < d.width + 1.5 and -1.5 < y < d.height + 1.5 for s in d.strokes for x, y in s), text
            except DocumentError as e:
                assert e.code, text
            slowest = max(slowest, time.process_time() - begin)
    assert drawn > 400 and slowest < 5


@pytest.mark.parametrize("text", ["y = " + "(" * 10 ** 6, "y = " + "x" * 10 ** 6, "a" * 10 ** 6, "\n" * 10 ** 5, "line " + "(1;2)" * 2 * 10 ** 5, "y = x\n" * 10 ** 5,
                                  "x: " + "1" * 10 ** 6 + "..2", "level = " + " " * 10 ** 6 + "x", "y = 9^9^9^9^9", "y = 0/0", "y = " + "-" * 390 + "x"])
def test_hostile_input_is_quick(text):
    for name in ("plot.graph", "code.qr"):
        begin = time.process_time()
        try:
            draw_picture(Picture(name, text.encode()), FONTS, 140, 200)
        except DocumentError as e:
            assert e.code
        assert time.process_time() - begin < 2


def test_a_wild_curve_is_not_slow():
    for text in ("y = sin(1/x)", "y = 1/sin(300x)", "y = floor(40x) + tan(50x)", "x = t*sin(97t), y = t*cos(89t)\nt: 0..1000", "y = sin(exp(x^2))\nx: -50..50\ny: -2..2"):
        begin = time.process_time()
        d = graph(text, 170, 250)
        assert time.process_time() - begin < 5 and sum(map(len, d.strokes)) < 60_000, text


def test_the_preview_shows_them(studio):
    from PIL import Image
    note = studio.note_text(TEXT)
    program = studio.program(note.sheets[0], note.spec.width, note.spec.height)
    image = Image.open(io.BytesIO(studio.preview(program.gcode, note.spec)))
    assert image.size[0] > 500
