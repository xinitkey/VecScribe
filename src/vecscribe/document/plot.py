"""Graphs of functions the way they are drawn by hand: axes with arrows, ticks, curves, points.

    y = sin(x)              f(x) = x^2/4 - 1            x = 2 (a vertical line)
    x = cos(t), y = sin(t)                              (1; 2) (3; 4,5)     line (0; 0) (2; 1)
    x: -2pi..2pi            y: -3..3                    t: 0..2pi
    width = 100             height = 70                 grid = yes          equal = yes         align = left
"""

from __future__ import annotations

import math
import re
from dataclasses import dataclass, field
from fractions import Fraction
from typing import Any, Callable, Iterator, List, NamedTuple, Optional, Sequence, Tuple

import numpy as np

from ..geometry.strokes import simplify
from .drawing import Sheet, dashed
from .expression import REASONS, RUSSIAN, Expression, FormulaError, constant, written
from .model import DocumentError

Point = Tuple[float, float]
Stroke = List[Point]
Pieces = List[Tuple[str, bool]]         # of a label, and whether they are raised
Box = Tuple[float, float, float, float]

WIDTH, RATIO, LEAST = 100.0, 0.7, 20.0  # mm, height to width, mm
MAX_LINE, MAX_CURVES, MAX_POINTS = 2000, 16, 400
MAX_NUMBER = 1e12
ROUGH = 0.25            # mm between the first points of a curve
FLAT = 0.015            # mm, how far a chord may be from its curve
HALVINGS = 12           # of the distance between points where a curve bends
MAX_SAMPLES = 12_000    # points of a curve
MAX_STROKES = 15_000    # of a graph: more would be a black spot
JUMP = 0.3              # mm between neighbouring points that may be a jump
FAR = 1e6               # mm, further away nothing is exact any more
BEYOND, BEFORE = 6.5, 2.0       # mm an axis goes on after the last value and before the first one
ARROW = (2.6, 0.9)      # mm, length and half the width
TICK = 0.9              # mm to both sides
AIR = 0.9               # mm between a tick and its figures
CROSS = 1.1             # mm, half the size of a point
STYLES: Tuple[Tuple[float, ...], ...] = ((), (3.0, 1.5), (0.3, 1.2), (4.0, 1.2, 0.3, 1.2))     # solid, dashed, dotted, dash-dot
GRID = (0.8, 2.6)
INK_COST, BOX_COST = 8.0, 80.0       # of a point of a curve and of another label under a label
RAISED, RAISED_BY = 0.68, 0.5           # size and height of an exponent, in heights of capitals
LABEL_LETTERS = 18
CELL = 0.5              # mm, squares for finding room for labels
PI_STEPS = [Fraction(1, 6), Fraction(1, 4), Fraction(1, 2), *(Fraction(k * 10 ** n) for n in range(12) for k in (1, 2, 5))]
WHY = {
    **REASONS, "unknown": "neither a function nor a range nor points: write y = x^2, x: -5..5 or (1; 2)",
    "range": "a range goes from a smaller number to a larger one: x: -5..5", "point": "points are written as (1; 2) (3; 4.5)",
    "setting": "unknown setting {what}", "many": "too many curves or points",
}
_RANGE = re.compile(r"^([xyt])\s*:\s*(.+?)\s*(?:\.\.\.?|…)\s*(.+)$")
_EQUATION = re.compile(r"^([^\W\d_][^\W_]{0,7})\s*(?:\(\s*([xt])\s*\))?\s*=\s*(.*)$")
_POINTS = re.compile(r"^(?:(line|points?|линия|ломаная|точки)\b\s*:?)?\s*(?=\()(.+)$", re.I)
_SETTINGS = ("width", "height", "grid", "equal", "align")
_YES, _NO = ("yes", "true", "on", "1", "да"), ("no", "false", "off", "0", "нет")


class Range(NamedTuple):
    lo: float
    hi: float
    pi: bool = False        # given in parts of pi


@dataclass
class Curve:
    kind: str               # "function", "parametric", "vertical", "points" or "line"
    x: Optional[Expression] = None
    y: Optional[Expression] = None
    points: List[Point] = field(default_factory=list)
    label: Pieces = field(default_factory=list)


@dataclass
class Graph:
    curves: List[Curve] = field(default_factory=list)
    x: Optional[Range] = None
    y: Optional[Range] = None
    t: Range = Range(0.0, 2 * math.pi)
    width: Optional[float] = None
    height: Optional[float] = None
    grid: bool = False
    equal: bool = False
    align: str = "center"
    comma: bool = False     # the decimal sign


# ---- reading ------------------------------------------------------------------------------- #
def _refused(line: int, reason: str, what: str = "") -> DocumentError:
    why = WHY[reason].format(what=what)
    return DocumentError(f"graph, line {line}: {why}", "graph_formula", line=line, why=why, reason=reason, what=what)


def read_graph(data: bytes, comma: bool = False) -> Graph:
    """comma: the decimal sign of the note, unless the graph has numbers with a point."""
    g = Graph()
    for number, raw in enumerate(data.decode("utf-8", "replace").split("\n"), 1):
        if len(raw) > MAX_LINE:
            raise _refused(number, "long")
        line = raw.strip()
        if not line:
            continue
        if len(g.curves) >= MAX_CURVES:
            raise _refused(number, "many")
        try:
            _read_line(g, line, number)
        except FormulaError as e:
            raise _refused(number, e.reason, e.what) from None
        comma = comma or bool(RUSSIAN.search(line) or re.search(r"[0-9],[0-9]", line))
    if not g.curves:
        raise DocumentError("the graph has neither a function nor points", "graph_empty")
    g.comma = comma and not re.search(rb"[0-9]\.[0-9]", data)
    for n, curve in enumerate((c for c in g.curves if c.kind in ("function", "parametric")), 1):
        if sum(len(text) for text, _ in curve.label) > LABEL_LETTERS or not curve.label:
            several = sum(c.kind in ("function", "parametric") for c in g.curves) > 1
            curve.label = [("f" + str(n).translate(str.maketrans("0123456789", "₀₁₂₃₄₅₆₇₈₉")), False)] if several else []
    return g


def _read_line(g: Graph, line: str, number: int) -> None:
    low = line.lower().replace("х", "x").replace("у", "y")      # from a Russian keyboard
    points, interval, equation = _POINTS.match(low), _RANGE.match(low), _EQUATION.match(low)
    if points:
        g.curves.append(Curve("line" if points.group(1) in ("line", "линия", "ломаная") else "points", points=_read_points(points.group(2), number)))
        if sum(len(c.points) for c in g.curves) > MAX_POINTS:
            raise _refused(number, "many")
    elif interval:
        name, first, last = interval.groups()
        r = Range(constant(first), constant(last), any(p in low for p in ("pi", "π", "пи")))
        if not (max(abs(r.lo), abs(r.hi)) <= MAX_NUMBER and r.hi - r.lo > max(1e-9, 1e-6 * max(abs(r.lo), abs(r.hi)))):
            raise _refused(number, "range")
        setattr(g, name, r)
    elif equation and equation.group(1) in _SETTINGS and not equation.group(2):
        _read_setting(g, equation.group(1), equation.group(3).strip(), number)
    elif equation:
        _read_equation(g, *equation.groups(), number)        # type: ignore[call-arg]
    else:
        raise _refused(number, "unknown")


def _read_setting(g: Graph, key: str, value: str, number: int) -> None:
    if key == "align" and value in ("left", "center", "right"):
        g.align = value
    elif key in ("grid", "equal") and value in _YES + _NO:
        setattr(g, key, value in _YES)
    elif key in ("width", "height") and re.fullmatch(r"[0-9]{1,4}([.,][0-9]{1,4})?\s*(mm|мм)?", value):
        setattr(g, key, max(LEAST, float(re.match(r"[0-9.,]+", value).group().replace(",", "."))))      # type: ignore[union-attr]
    else:
        raise _refused(number, "setting", f"{key} = {value[:20]}")


def _read_equation(g: Graph, name: str, argument: Optional[str], text: str, number: int) -> None:
    second = re.search(r"[,;]\s*([xy])\s*(?:\(\s*t\s*\))?\s*=", text)
    if name in ("x", "y") and second and second.group(1) != name:
        parts = {name: Expression(text[:second.start()], "t"), second.group(1): Expression(text[second.end():], "t")}
        g.curves.append(Curve("parametric", parts["x"], parts["y"]))
    elif name == "x" and not argument:
        x = Expression(text)            # refuses what is not a number
        if not abs(float(x(np.zeros(())))) <= MAX_NUMBER:
            raise _refused(number, "range")
        g.curves.append(Curve("vertical", x, label=_joined([("x = ", False), *written(text, "", "," in text)])))
    elif argument == "x" or not argument and re.fullmatch(r"y[0-9]?|[^\W\d_][0-9]?", name):
        shown = f"{name}({argument})" if argument else name
        comma = "," in text
        g.curves.append(Curve("function", None, Expression(text, "x"),
                              label=_joined([(f"{shown} = ", False), *written(text, "x", comma)])))
    else:
        raise _refused(number, "unknown")


def _joined(pieces: Pieces) -> Pieces:
    out: Pieces = []
    for text, raised in pieces:
        if out and out[-1][1] == raised:
            text = out.pop()[0] + text
        out.append((text, raised))
    return out


def _read_points(text: str, number: int) -> List[Point]:
    out: List[Point] = []
    start, depth = 0, 0
    for i, ch in enumerate(text):
        depth += (ch == "(") - (ch == ")")
        if depth < 0 or depth == 0 and ch not in ") ,;":
            raise _refused(number, "point")
        if depth == 1 and ch == "(":
            start = i + 1
        if depth == 0 and ch == ")":
            inside = text[start:i]
            parts = inside.split(";") if ";" in inside else inside.split(", ") if ", " in inside else inside.split(",")
            if len(parts) != 2:
                raise _refused(number, "point")
            out.append((constant(parts[0]), constant(parts[1])))
    if depth or not all(abs(v) <= MAX_NUMBER for p in out for v in p):
        raise _refused(number, "point")
    return out


# ---- ranges nobody gave ---------------------------------------------------------------------- #
def _around(lo: float, hi: float) -> Range:
    """Round numbers a little outside; from zero on if that is not far away."""
    if hi - lo < 1e-9 * max(1.0, abs(lo), abs(hi)):
        lo, hi = lo - max(1.0, abs(lo) / 2), hi + max(1.0, abs(hi) / 2)
    lo = 0.0 if 0 < lo <= hi / 2 else lo
    hi = 0.0 if lo / 2 <= hi < 0 else hi
    air, step = 0.05 * (hi - lo), _round_up((hi - lo) / 25)
    return Range(0.0 if lo == 0 else math.floor((lo - air) / step) * step, 0.0 if hi == 0 else math.ceil((hi + air) / step) * step)


def _round_up(value: float) -> float:
    """1, 2 or 5 and noughts."""
    power = 10.0 ** math.floor(math.log10(value))
    return next(k * power for k in (1, 2, 5, 10) if k * power >= value * (1 - 1e-9))


def _along(curve: Curve, t: Range) -> Tuple[np.ndarray, np.ndarray]:
    """Values of a curve that is not a function of x."""
    if curve.kind == "parametric":
        assert curve.x and curve.y
        ts = np.linspace(t.lo, t.hi, 801)
        return curve.x(ts), curve.y(ts)
    xs = [p[0] for p in curve.points]
    return np.array(xs, float), np.array([p[1] for p in curve.points], float)


def _finite(values: np.ndarray) -> np.ndarray:
    return values[np.isfinite(values) & (np.abs(values) < 1e9)]


def _x_range(g: Graph) -> Range:
    if g.x:
        return g.x
    found = _finite(np.concatenate([np.zeros(0), *(_along(c, g.t)[0] for c in g.curves if c.kind in ("parametric", "points", "line")),
                                    *(np.atleast_1d(c.x(np.zeros(1))) for c in g.curves if c.kind == "vertical" and c.x)]))
    if any(c.kind in ("function", "vertical") for c in g.curves):
        if not len(found) or found.min() >= -5 and found.max() <= 5:
            return Range(-5.0, 5.0)
        found = np.concatenate([found, [-5.0, 5.0]])
    return _around(float(found.min()), float(found.max())) if len(found) else Range(-5.0, 5.0)


def _y_range(g: Graph, x: Range, shape: float) -> Range:
    """shape: height to width, for equal scales."""
    if g.y:
        return g.y
    lows, highs = [], []
    for c in g.curves:
        if c.kind == "function":
            assert c.y
            xs = x.lo + (x.hi - x.lo) * (np.arange(1000) + 0.5) / 1000
            values = _finite(c.y(xs))
            if not len(values):
                continue
            q5, q10, q90, q95 = np.percentile(values, (5, 10, 90, 95))
            lo, hi = values.min(), values.max()
            if q95 > q5:            # a pole would leave nothing of the rest
                hi = q90 + 0.6 * (q90 - q10) if hi > q95 + 2.5 * (q95 - q5) else hi
                lo = q10 - 0.6 * (q90 - q10) if lo < q5 - 2.5 * (q95 - q5) else lo
        else:
            values = _finite(_along(c, g.t)[1])
            if not len(values):
                continue
            lo, hi = values.min(), values.max()
        lows.append(float(lo))
        highs.append(float(hi))
    if not lows:
        return Range(-5.0, 5.0)
    r = _around(min(lows), max(highs))
    most = shape * (x.hi - x.lo)
    if g.equal and r.hi - r.lo > most and any(c.kind == "function" for c in g.curves):
        k = most / (r.hi - r.lo)
        r = Range(r.lo * k, r.hi * k) if r.lo <= 0 <= r.hi else Range(r.lo, r.lo + most)
    return r


# ---- ticks --------------------------------------------------------------------------------------- #
class Ticks(NamedTuple):
    values: List[float]
    labels: List[str]
    power: int              # the labels are in units of 10 to this power


def _ticks(r: Range, length: float, comma: bool, room: Callable[[List[str]], float]) -> Ticks:
    """As many as there is room for; room: how far apart they have to be for their labels, mm."""
    out = Ticks([], [], 0)
    for out, step in _choices(r, length, comma):
        if step * length / (r.hi - r.lo) >= room(out.labels):
            break
    return out


def _choices(r: Range, length: float, comma: bool) -> Iterator[Tuple[Ticks, float]]:
    least = (r.hi - r.lo) / length * 4.0        # 4 mm

    def numbers(step: float) -> range:
        return range(math.ceil(r.lo / step - 1e-6), math.floor(r.hi / step + 1e-6) + 1)

    if r.pi:
        for part in PI_STEPS:
            step = float(part) * math.pi
            if step >= least:
                yield Ticks([k * step for k in numbers(step)], [_parts_of_pi(k * part) for k in numbers(step)], 0), step
        return
    largest = max(abs(r.lo), abs(r.hi))
    power = math.floor(math.log10(largest)) if largest >= 1e5 or largest < 1e-2 else 0
    step = _round_up(least)
    for _ in range(40):
        shown = step / 10.0 ** power
        decimals = max(0, -math.floor(math.log10(shown) + 1e-6))
        labels = [f"{k * shown:.{decimals}f}" for k in numbers(step)]
        labels = [s.rstrip("0").rstrip(".") if decimals else s for s in labels]
        labels = [("0" if float(s or 0) == 0 else s).replace(".", "," if comma else ".") for s in labels]
        yield Ticks([k * step for k in numbers(step)], labels, power), step
        step = _round_up(step * 1.5)


def _parts_of_pi(part: Fraction) -> str:
    if not part:
        return "0"
    top = "π" if abs(part.numerator) == 1 else f"{abs(part.numerator)}π"
    return ("-" if part < 0 else "") + top + (f"/{part.denominator}" if part.denominator > 1 else "")


# ---- curves --------------------------------------------------------------------------------------- #
At = Callable[[np.ndarray], np.ndarray]         # parameters -> points, mm from the frame's lower left corner; nan: none


def _trace(at: At, s: np.ndarray, w: float, h: float) -> List[Stroke]:
    """The curve inside the frame, broken where it jumps or has no values."""
    p = at(s)
    for _ in range(2):
        s, p = _with_ends(at, s, p)
        s, p = _refined(at, s, p, w, h)
    s, p = _parted(at, *_with_ends(at, s, p))
    out: List[Stroke] = []
    whole = ~np.isnan(p).any(axis=1)
    edges = np.flatnonzero(np.diff(np.concatenate(([0], whole.astype(np.int8), [0]))))
    for a, b in zip(edges[::2], edges[1::2]):
        out += _clipped(p[a:b], w, h)
    return out


def _with_ends(at: At, s: np.ndarray, p: np.ndarray) -> Tuple[np.ndarray, np.ndarray]:
    """With the last points that have values, where a region without values begins."""
    none = np.isnan(p).any(axis=1)
    i = np.flatnonzero(none[1:] != none[:-1])
    if not len(i):
        return s, p
    good, bad = np.where(none[i], s[i + 1], s[i]), np.where(none[i], s[i], s[i + 1])
    for _ in range(60):
        middle = (good + bad) / 2
        ok = ~np.isnan(at(middle)).any(axis=1)
        good, bad = np.where(ok, middle, good), np.where(ok, bad, middle)
    return np.insert(s, i + 1, good), np.insert(p, i + 1, at(good), axis=0)


def _refined(at: At, s: np.ndarray, p: np.ndarray, w: float, h: float) -> Tuple[np.ndarray, np.ndarray]:
    """With more points where the curve bends."""
    todo = np.ones(len(s) - 1, bool)
    for _ in range(HALVINGS):
        none = np.isnan(p).any(axis=1)
        i = np.flatnonzero(todo & ~none[1:] & ~none[:-1])
        if not len(i):
            break
        middle = (s[i] + s[i + 1]) / 2
        m, a, b = at(middle), p[i], p[i + 1]
        unseen = np.zeros(len(i), bool)
        for axis, most in ((0, w), (1, h)):
            values = np.stack([a[:, axis], m[:, axis], b[:, axis]])
            unseen |= (values < -1).all(axis=0) | (values > most + 1).all(axis=0)
        split = np.isnan(m).any(axis=1) | (_distance(m, a, b) > FLAT) & ~unseen
        k = i[split]
        if len(s) + len(k) > MAX_SAMPLES:
            break
        s, p = np.insert(s, k + 1, middle[split]), np.insert(p, k + 1, m[split], axis=0)
        todo = np.zeros(len(s) - 1, bool)
        halves = k + np.arange(len(k))
        todo[halves] = todo[halves + 1] = True
    return s, p


def _distance(m: np.ndarray, a: np.ndarray, b: np.ndarray) -> np.ndarray:
    """From points to segments."""
    d = b - a
    along = np.clip(((m - a) * d).sum(axis=1) / np.maximum((d * d).sum(axis=1), 1e-30), 0.0, 1.0)
    return np.hypot(*(m - a - along[:, None] * d).T)


def _parted(at: At, s: np.ndarray, p: np.ndarray) -> Tuple[np.ndarray, np.ndarray]:
    """With a gap wherever the curve jumps: there the points stay apart however close their parameters are."""
    i = np.flatnonzero(np.hypot(*np.diff(p, axis=0).T) > JUMP)
    a, b, pa, pb = s[i], s[i + 1], p[i], p[i + 1]
    for _ in range(60):
        if not len(i):
            return s, p
        middle = (a + b) / 2
        m = at(middle)
        left, right = np.hypot(*(m - pa).T), np.hypot(*(pb - m).T)
        first = np.nan_to_num(left, nan=np.inf) >= np.nan_to_num(right, nan=np.inf)
        a, pa = np.where(first, a, middle), np.where(first[:, None], pa, m)
        b, pb = np.where(first, middle, b), np.where(first[:, None], m, pb)
        apart = ~(np.hypot(*(pb - pa).T) < JUMP / 2)
        i, a, b, pa, pb = i[apart], a[apart], b[apart], pa[apart], pb[apart]
    gap = np.full_like(pa, np.nan)
    where = np.repeat(i + 1, 3)
    return np.insert(s, where, np.stack([a, a, b], axis=1).ravel()), \
        np.insert(p, where, np.stack([pa, gap, pb], axis=1).reshape(-1, 2), axis=0)


def _clipped(run: np.ndarray, w: float, h: float) -> List[Stroke]:
    a, d = run[:-1], np.diff(run, axis=0)
    enter, leave = np.zeros(len(a)), np.ones(len(a))
    for axis, most in ((0, w), (1, h)):
        with np.errstate(all="ignore"):
            near, far = (0.0 - a[:, axis]) / d[:, axis], (most - a[:, axis]) / d[:, axis]
        still = d[:, axis] == 0
        inside = (a[:, axis] >= -1e-9) & (a[:, axis] <= most + 1e-9)
        near, far = np.minimum(near, far), np.maximum(near, far)
        enter = np.maximum(enter, np.where(still, np.where(inside, 0.0, 2.0), near))
        leave = np.minimum(leave, np.where(still, 1.0, far))
    out: List[Stroke] = []
    current: Stroke = []
    end = -1
    for k in np.flatnonzero(enter < leave):
        p, q = (tuple(np.clip(a[k] + t * d[k], 0.0, (w, h)).tolist()) for t in (enter[k], leave[k]))
        if not (current and end == k and enter[k] == 0):
            current = [p]               # type: ignore[list-item]
            out.append(current)
        current.append(q)               # type: ignore[arg-type]
        end = k + 1 if leave[k] == 1 else -1
    # in parts: a wild curve has thousands of points
    return [[p for n in range(0, len(line) - 1, 300) for p in simplify(line[n:n + 301], FLAT)[n > 0:]] for line in out]


# ---- where labels may stand ------------------------------------------------------------------------ #
class _Ink:
    """Squares with a curve in them, to be counted quickly."""

    def __init__(self, cells: np.ndarray) -> None:
        self.cells = cells
        self._sums = np.pad(cells.cumsum(axis=0).cumsum(axis=1), ((1, 0), (1, 0)))

    @classmethod
    def of(cls, strokes: Sequence[Stroke], width: float, height: float) -> "_Ink":
        cells = np.zeros((int(height / CELL) + 2, int(width / CELL) + 2), int)
        for stroke in strokes:
            p = (_dense(stroke) / CELL).astype(int)
            cells[p[:, 1], p[:, 0]] = 1
        return cls(cells)

    def within(self, box: Box, air: float) -> int:
        most = self.cells.shape[1], self.cells.shape[0]
        x0, y0, x1, y1 = (min(max(0, int((v + (air if n > 1 else -air)) / CELL) + (n > 1)), most[n % 2]) for n, v in enumerate(box))
        return int(self._sums[y1, x1] - self._sums[y0, x1] - self._sums[y1, x0] + self._sums[y0, x0])


class _Places:
    """What labels should not run into."""

    def __init__(self, width: float, height: float, curves: Sequence[_Ink]) -> None:
        self.width, self.height = width, height
        self.ink = _Ink(np.add.reduce([c.cells for c in curves]))
        self._boxes = np.zeros((0, 4))

    def add(self, *boxes: Box) -> None:
        self._boxes = np.concatenate([self._boxes, np.array(boxes, float).reshape(-1, 4)])

    def met(self, box: Box, air_x: float, air_y: float) -> int:
        b = self._boxes
        return int(((np.minimum(box[2], b[:, 2]) - np.maximum(box[0], b[:, 0]) > -air_x)
                    & (np.minimum(box[3], b[:, 3]) - np.maximum(box[1], b[:, 1]) > -air_y)).sum())

    def cost(self, box: Box, air: float) -> float:
        if box[0] < -0.01 or box[1] < -0.01 or box[2] > self.width + 0.01 or box[3] > self.height + 0.01:
            return 1000.0
        return INK_COST * self.ink.within(box, air) + BOX_COST * self.met(box, air, air)

    def choose(self, choices: Sequence[Tuple[Box, float]], air: float = 0.2) -> Box:
        best = min((self.cost(b, air) + extra, n) for n, (b, extra) in enumerate(choices))[1]
        self.add(choices[best][0])
        return choices[best][0]


def _dense(stroke: Stroke, step: float = CELL / 2) -> np.ndarray:
    """Points along a stroke, close to each other."""
    p = np.array(stroke, float)
    along = np.concatenate(([0.0], np.hypot(*np.diff(p, axis=0).T).cumsum()))
    at = np.linspace(0.0, along[-1], math.ceil(along[-1] / step) + 1)
    return np.stack([np.interp(at, along, p[:, 0]), np.interp(at, along, p[:, 1])], axis=1)


# ---- the whole graph --------------------------------------------------------------------------------- #
class Plotted(NamedTuple):
    strokes: List[Stroke]       # mm from the top left corner
    width: float
    height: float
    missing: List[str]


def draw_graph(data: bytes, fonts: Sequence[Any], width: float, height: float, comma: bool = False,
               asked: Optional[float] = None) -> Plotted:
    g = read_graph(data, comma)
    w = min(width, max(LEAST, asked or g.width or WIDTH))
    h = min(height, g.height or max(LEAST, RATIO * w))
    if min(w, h) < LEAST:
        raise DocumentError(f"there is no room for a graph: it needs {LEAST:.0f} mm", "graph_small", least=round(LEAST))
    return _Drawing(g, fonts, w, h).drawn()


class _Drawing:
    def __init__(self, g: Graph, fonts: Sequence[Any], width: float, height: float) -> None:
        self.g = g
        self.sheet = Sheet(fonts)
        self.cap = min(3.2, max(2.0, 0.032 * min(width, 1.4 * height)))      # height of capitals and figures, mm
        self.x = _x_range(g)
        self.y = _y_range(g, self.x, height / width)
        self._lay_out(width, height)

    def drawn(self) -> Plotted:
        curves = [self._curve(c) for c in self.g.curves]
        if not any(curves):
            raise DocumentError("nothing of the graph is within its ranges", "graph_nothing")
        ink = [_Ink.of(strokes, self.width, self.height) for strokes in curves]
        self.places = _Places(self.width, self.height, ink)
        marked = [self._at(x, y) for c in self.g.curves for x, y in c.points if self._within(x, y)]
        self.places.add(*((x - CROSS, y - CROSS, x + CROSS, y + CROSS) for x, y in marked))
        self._axes()
        styled = 0
        for c, strokes in zip(self.g.curves, curves):
            pattern = STYLES[styled % len(STYLES)] if c.kind != "points" else ()
            styled += c.kind not in ("points", "vertical")
            for stroke in strokes:
                self.sheet.add(stroke, dashes=() if c.kind == "vertical" else pattern)
        for x, y in marked:
            self.sheet.add([(x - CROSS, y - CROSS), (x + CROSS, y + CROSS)])
            self.sheet.add([(x - CROSS, y + CROSS), (x + CROSS, y - CROSS)])
        for n, (c, strokes) in enumerate(zip(self.g.curves, curves)):
            if c.label and strokes:
                self._label_curve(c.label, strokes, _Ink(self.places.ink.cells - ink[n].cells))
        if self.g.grid:
            self._grid()
        strokes = [part for line in self.sheet.lines for part in (dashed(line.points, line.dashes) if line.dashes else [line.points])]
        if len(strokes) > MAX_STROKES:
            raise DocumentError("the curves are too dense to be drawn", "graph_dense")
        return Plotted(strokes, self.width, self.height, sorted(self.sheet.face.missing))

    # -- geometry --------------------------------------------------------------------------- #
    def _lay_out(self, width: float, height: float) -> None:
        """The margins depend on the figures, which depend on the room that is left."""
        x, y, cap = self.x, self.y, self.cap
        self.beyond = min(BEYOND, 1.5 + 0.12 * min(width, height))
        left = bottom = BEFORE
        top = right = self.beyond
        self.axis_x, self.axis_y = min(max(0.0, x.lo), x.hi), min(max(0.0, y.lo), y.hi)      # where the axes stand
        self.labels_right, self.labels_above = x.hi <= 0 and x.lo < 0, y.hi <= 0 and y.lo < 0
        for _ in range(4):
            w, h = width - left - right, height - top - bottom
            if min(w, h) < LEAST / 4:
                raise DocumentError("there is no room for a graph of this shape", "graph_small", least=round(LEAST))
            if self.g.equal:
                k = min(w / (x.hi - x.lo), h / (y.hi - y.lo))
                w, h = (x.hi - x.lo) * k, (y.hi - y.lo) * k
                if min(w, h) < LEAST / 4:
                    raise DocumentError("there is no room for a graph of this shape", "graph_small", least=round(LEAST))
            self.x_ticks = _ticks(x, w, self.g.comma, lambda labels: max(7.0, max(map(self._wide, labels), default=0.0) + 3.0))
            self.y_ticks = _ticks(y, h, self.g.comma, lambda labels: max(6.0, 2.2 * cap))
            beside = max(map(self._wide, self.y_ticks.labels), default=0.0) + TICK + AIR
            below = cap + TICK + AIR + 0.4
            from_left, from_bottom = (self.axis_x - x.lo) / (x.hi - x.lo) * w, (self.axis_y - y.lo) / (y.hi - y.lo) * h
            half = self._wide(self.x_ticks.labels[0]) / 2 - (self.x_ticks.values[0] - x.lo) / (x.hi - x.lo) * w if self.x_ticks.labels else 0.0
            left = max(BEFORE, half, 0.0 if self.labels_right else beside - from_left)
            right = max(self.beyond, beside) if self.labels_right else self.beyond
            bottom = max(BEFORE, cap / 2 + 0.3, 0.0 if self.labels_above else below - from_bottom)
            top = max(self.beyond, below) if self.labels_above else self.beyond
        self.left, self.top, self.w, self.h = left, top, w, h
        self.width, self.height = (left + w + right, top + h + bottom) if self.g.equal else (width, height)
        if not self.g.equal:
            self.w, self.h = width - left - right, height - top - bottom

    def _at(self, x: float, y: float) -> Point:
        return (self.left + (x - self.x.lo) / (self.x.hi - self.x.lo) * self.w,
                self.top + (self.y.hi - y) / (self.y.hi - self.y.lo) * self.h)

    def _within(self, x: float, y: float) -> bool:
        return self.x.lo <= x <= self.x.hi and self.y.lo <= y <= self.y.hi

    def _frame(self, x: np.ndarray, y: np.ndarray) -> np.ndarray:
        """Millimetres from the frame's lower left corner."""
        with np.errstate(all="ignore"):
            u = (x - self.x.lo) / (self.x.hi - self.x.lo) * self.w
            v = (y - self.y.lo) / (self.y.hi - self.y.lo) * self.h
        return np.clip(np.stack([u, v], axis=1), -FAR, FAR)

    def _curve(self, c: Curve) -> List[Stroke]:
        """On paper."""
        if c.kind == "points":
            return [[self._at(*p)] for p in c.points if self._within(*p)]
        if c.kind == "line":
            strokes = _clipped(self._frame(*np.array(c.points, float).T), self.w, self.h) if len(c.points) > 1 else []
        elif c.kind == "vertical":
            assert c.x
            x = float(c.x(np.zeros(())))
            strokes = _clipped(self._frame(np.array([x, x]), np.array([self.y.lo, self.y.hi])), self.w, self.h)
        else:
            assert c.y
            y, t, curve_x = c.y, self.g.t, c.x
            n = max(60, min(2000, math.ceil(self.w / ROUGH))) if c.kind == "function" else 1000
            # not quite evenly, or a wave might be met only where it is zero
            s = np.arange(n + 1) + np.concatenate(([0], np.random.default_rng(1).uniform(-0.3, 0.3, n - 1), [0]))

            def at(s: np.ndarray) -> np.ndarray:
                if curve_x:
                    ts = t.lo + s / n * (t.hi - t.lo)
                    return self._frame(curve_x(ts), y(ts))
                xs = self.x.lo + s / n * (self.x.hi - self.x.lo)
                return self._frame(xs, y(xs))
            strokes = _trace(at, s, self.w, self.h)
        bottom = self.top + self.h
        return [[(self.left + u, bottom - v) for u, v in stroke] for stroke in strokes if len(stroke) > 1]

    # -- axes --------------------------------------------------------------------------------- #
    def _grid(self) -> None:
        """Nothing of it goes through letters, figures or the axes."""
        x0, x1, y0, y1 = self.x.lo, self.x.hi, self.y.lo, self.y.hi
        lines = [[self._at(x, y0), self._at(x, y1)] for x in self.x_ticks.values if abs(x - self.axis_x) > 1e-9 * (x1 - x0)]
        lines += [[self._at(x0, y), self._at(x1, y)] for y in self.y_ticks.values if abs(y - self.axis_y) > 1e-9 * (y1 - y0)]
        for line in lines:
            for dash in dashed(line, GRID):
                (ax, ay), (bx, by) = dash[0], dash[-1]
                if not self.places.met((min(ax, bx), min(ay, by), max(ax, bx), max(ay, by)), 0.9, 0.4):
                    self.sheet.add(dash)

    def _axes(self) -> None:
        cap, (ax, ay) = self.cap, self._at(self.axis_x, self.axis_y)
        crossing = self.axis_x == 0 == self.axis_y
        x_begin = self.left - (BEFORE if crossing or abs(ax - self.left) > 0.1 else 0.0)
        y_begin = self.top + self.h + (BEFORE if crossing or abs(ay - self.top - self.h) > 0.1 else 0.0)
        x_begin, y_begin = max(0.0, x_begin), min(self.height, y_begin)
        x_end, y_end = self.left + self.w + self.beyond, self.top - self.beyond
        long, half = ARROW
        self.sheet.add([(x_begin, ay), (x_end, ay)])
        self.sheet.add([(x_end - long, ay - half), (x_end, ay), (x_end - long, ay + half)])
        self.sheet.add([(ax, y_begin), (ax, y_end)])
        self.sheet.add([(ax - half, y_end + long), (ax, y_end), (ax + half, y_end + long)])
        self.places.add((x_begin, ay - 0.2, x_end, ay + 0.2), (ax - 0.2, y_end, ax + 0.2, y_begin),
                        (x_end - long, ay - half, x_end, ay + half), (ax - half, y_end, ax + half, y_end + long))
        for value in self.x_ticks.values:
            if abs(value - self.axis_x) > 1e-9 * (self.x.hi - self.x.lo):
                px = self._at(value, 0)[0]
                self.sheet.add([(px, ay - TICK), (px, ay + TICK)])
        for value in self.y_ticks.values:
            if abs(value - self.axis_y) > 1e-9 * (self.y.hi - self.y.lo):
                py = self._at(0, value)[1]
                self.sheet.add([(ax - TICK, py), (ax + TICK, py)])
        off = TICK + AIR
        for value, label in zip(self.x_ticks.values, self.x_ticks.labels):
            if label != "0" or not crossing:
                px, wide = self._at(value, 0)[0], self._wide(label)
                rows, aside = [ay + off, ay - off - cap], wide / 2 + 0.7
                self._figure(label, [(px + dx - wide / 2, y) for y in (rows[::-1] if self.labels_above else rows) for dx in (0.0, aside, -aside)])
        for value, label in zip(self.y_ticks.values, self.y_ticks.labels):
            if label != "0" or not crossing:
                py, wide = self._at(0, value)[1], self._wide(label)
                columns, aside = [ax - off - wide, ax + off], cap / 2 + 0.7
                self._figure(label, [(x, py + dy - cap / 2) for x in (columns[::-1] if self.labels_right else columns) for dy in (0.0, -aside, aside)])
        if crossing:
            wide = self._wide("0")
            self._figure("0", [(x, y) for y in (ay + AIR, ay - AIR - cap) for x in (ax - AIR - wide, ax + AIR)])
        self._name_axis("x", self.x_ticks.power, [(x_end, ay + 1.5), (x_end, ay + 2.5), (x_end, ay - 1.6 - cap)], True)
        self._name_axis("y", self.y_ticks.power, [(ax - 1.6, y_end), (ax + 1.6, y_end)], False)

    def _figure(self, label: str, corners: Sequence[Point]) -> None:
        """At the first corner, unless there is a curve."""
        wide = self._wide(label)
        self._write([(label, False)], self.places.choose([((x, y, x + wide, y + self.cap), 1.5 * n) for n, (x, y) in enumerate(corners)]))

    def _name_axis(self, name: str, power: int, places: List[Point], ends: bool) -> None:
        """ends: the text ends at the place, else it ends there or begins there on the other side."""
        pieces: Pieces = [(name + (", ×10" if power else ""), False)] + ([(str(power), True)] if power else [])
        (wide, up, down), ax = self._extent(pieces), self._at(self.axis_x, self.axis_y)[0]
        choices = []
        for n, (x, y) in enumerate(places):
            x0 = max(0.0, min(x - wide if ends or x < ax else x, self.width - wide))
            choices.append(((x0, y, x0 + wide, y + up + down), 2.0 * n))
        x0, y0, x1, y1 = self.places.choose(choices)
        self._write(pieces, (x0, y0, x1, y1 - down))

    # -- lettering --------------------------------------------------------------------------------- #
    def _wide(self, text: str) -> float:
        return self.sheet.text_width(text) * self.cap

    def _measure(self, pieces: Pieces) -> float:
        return sum((self.sheet.text_width(text) * (RAISED if raised else 1.0) + (0.2 if raised else 0.08)) * self.cap for text, raised in pieces)

    def _write(self, pieces: Pieces, box: Box) -> None:
        x, baseline = box[0], box[3]
        for text, raised in pieces:
            size, up = (RAISED, RAISED_BY) if raised else (1.0, 0.0)
            self.sheet.text(text, lambda a, b, x=x, size=size, up=up: (x + a * size * self.cap, baseline - (b * size + up) * self.cap))
            x += (self.sheet.text_width(text) * size + (0.2 if raised else 0.08)) * self.cap

    def _extent(self, pieces: Pieces) -> Tuple[float, float, float]:
        """Width, and how far it reaches above and below the line of writing."""
        before = len(self.sheet.lines)
        self._write(pieces, (0.0, 0.0, 0.0, 0.0))
        ys = [y for line in self.sheet.lines[before:] for _, y in line.points] or [0.0]
        del self.sheet.lines[before:]
        return self._measure(pieces), -min(ys), max(ys)

    def _label_curve(self, pieces: Pieces, strokes: List[Stroke], others: _Ink) -> None:
        """Near the end of the curve, or where there is room on the way to it."""
        wide, up, down = self._extent(pieces)
        if wide > 0.5 * self.width:
            return
        path = np.concatenate([_dense(s, 0.6) for s in strokes])[::-1]
        choices: List[Tuple[Box, float]] = []
        gap, high = 1.0, up + down
        for n in range(0, min(len(path), 400), 4):
            x, y = path[n]
            for k, (dx, dy) in enumerate(((1, -1), (-1, -1), (1, 1), (-1, 1), (0, -1), (0, 1), (1, 0), (-1, 0))):
                cx, cy = x + dx * (wide / 2 + gap), y + dy * (high / 2 + gap)
                box = (cx - wide / 2, cy - high / 2, cx + wide / 2, cy + high / 2)
                # not where it could be taken for the name of another curve
                away = 6.0 * (others.within(box, 1.2) > 0) + 4.0 * (others.within(box, 2.4) > 0)
                choices.append((box, 0.15 * n + 0.3 * k + away))
        x0, y0, x1, y1 = self.places.choose(choices, 0.6)
        self._write(pieces, (x0, y0, x1, y1 - down))
