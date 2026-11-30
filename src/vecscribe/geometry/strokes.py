"""Stroke clean-up: split, simplify, order, join.

A stroke is a polyline drawn with the pen down.  Fewer points mean less data on
a slow link, and a better order means fewer and shorter pen-up moves.
"""

from __future__ import annotations

import math
from typing import Dict, Iterable, List, Sequence, Set, Tuple

Point = Tuple[float, float]
Stroke = List[Point]

READING_ORDER_ALLOWANCE = 3.0


def _segment_distance_sq(p: Point, a: Point, b: Point) -> float:
    dx, dy = b[0] - a[0], b[1] - a[1]
    length_sq = dx * dx + dy * dy
    if length_sq == 0.0:
        return (p[0] - a[0]) ** 2 + (p[1] - a[1]) ** 2
    t = ((p[0] - a[0]) * dx + (p[1] - a[1]) * dy) / length_sq
    t = min(1.0, max(0.0, t))
    return (p[0] - a[0] - t * dx) ** 2 + (p[1] - a[1] - t * dy) ** 2


def simplify(stroke: Sequence[Point], tolerance: float) -> Stroke:
    """Ramer-Douglas-Peucker (iterative); keeps both end points."""
    pts = [stroke[0]] if stroke else []
    for p in stroke[1:]:                # exact repeats carry no motion
        if p != pts[-1]:
            pts.append(p)
    if tolerance <= 0 or len(pts) < 3:
        return pts
    keep = [False] * len(pts)
    keep[0] = keep[-1] = True
    limit = tolerance * tolerance
    stack = [(0, len(pts) - 1)]
    while stack:
        lo, hi = stack.pop()
        worst, index = limit, -1
        for i in range(lo + 1, hi):
            d = _segment_distance_sq(pts[i], pts[lo], pts[hi])
            if d > worst:
                worst, index = d, i
        if index >= 0:
            keep[index] = True
            stack.append((lo, index))
            stack.append((index, hi))
    return [p for p, k in zip(pts, keep) if k]


def travel_length(strokes: Sequence[Stroke], start: Point = (0.0, 0.0)) -> float:
    total, pos = 0.0, start
    for s in strokes:
        total += math.dist(pos, s[0])
        pos = s[-1]
    return total


def _flip_greedily(strokes: Sequence[Stroke], start: Point) -> List[Stroke]:
    """Keep the order, but draw a stroke backwards when that is closer."""
    out: List[Stroke] = []
    pos = start
    for s in strokes:
        if math.dist(pos, s[-1]) < math.dist(pos, s[0]):
            s = s[::-1]
        out.append(list(s))
        pos = s[-1]
    return out


class _EndpointGrid:
    """Spatial hash of stroke end points for nearest-neighbour queries."""

    def __init__(self, strokes: Sequence[Stroke], cell: float) -> None:
        self.cell = cell
        self.strokes = strokes
        self.cells: Dict[Tuple[int, int], Set[Tuple[int, bool]]] = {}
        for i, s in enumerate(strokes):
            self._bucket(s[0]).add((i, False))
            self._bucket(s[-1]).add((i, True))
        xs, ys = zip(*self.cells)
        self.reach = max(max(xs) - min(xs), max(ys) - min(ys)) + 1
        self.box = (min(xs), max(xs), min(ys), max(ys))

    def _key(self, p: Point) -> Tuple[int, int]:
        return (math.floor(p[0] / self.cell), math.floor(p[1] / self.cell))

    def _bucket(self, p: Point) -> Set[Tuple[int, bool]]:
        return self.cells.setdefault(self._key(p), set())

    def remove(self, index: int) -> None:
        s = self.strokes[index]
        for p, flag in ((s[0], False), (s[-1], True)):
            key = self._key(p)
            bucket = self.cells.get(key)
            if bucket:
                bucket.discard((index, flag))
                if not bucket:
                    del self.cells[key]

    def nearest(self, p: Point) -> Tuple[int, bool]:
        kx, ky = self._key(p)
        # a start point outside the drawing must still reach its far side
        x0, x1, y0, y1 = self.box
        outside = max(x0 - kx, kx - x1, y0 - ky, ky - y1, 0)
        best = (math.inf, -1, False)
        for ring in range(0, self.reach + outside + 1):
            if best[1] >= 0 and best[0] <= (ring - 1) * self.cell:
                break
            for key in self._ring(kx, ky, ring):
                for index, rev in self.cells.get(key, ()):
                    s = self.strokes[index]
                    d = math.dist(p, s[-1] if rev else s[0])
                    if (d, index, rev) < best:
                        best = (d, index, rev)
        return best[1], best[2]

    @staticmethod
    def _ring(kx: int, ky: int, r: int) -> Iterable[Tuple[int, int]]:
        if r == 0:
            yield (kx, ky)
            return
        for dx in range(-r, r + 1):
            yield (kx + dx, ky - r)
            yield (kx + dx, ky + r)
        for dy in range(-r + 1, r):
            yield (kx - r, ky + dy)
            yield (kx + r, ky + dy)


def _nearest_neighbour(strokes: Sequence[Stroke], start: Point) -> List[Stroke]:
    grid = _EndpointGrid(strokes, cell=8.0)
    out: List[Stroke] = []
    pos = start
    for _ in range(len(strokes)):
        index, rev = grid.nearest(pos)
        s = strokes[index]
        out.append(list(s[::-1] if rev else s))
        grid.remove(index)
        pos = out[-1][-1]
    return out


def order_strokes(strokes: Sequence[Stroke], start: Point = (0.0, 0.0)) -> List[Stroke]:
    """Reading order for text, nearest-neighbour for drawings.

    Text written line by line looks natural, dries before the next line and
    survives an interruption, so it may cost some extra pen-up travel.
    """
    strokes = [s for s in strokes if s]
    if len(strokes) < 2:
        return _flip_greedily(strokes, start)
    written = _flip_greedily(strokes, start)
    nearest = _nearest_neighbour(strokes, start)
    if travel_length(written, start) <= READING_ORDER_ALLOWANCE * travel_length(nearest, start):
        return written
    return nearest


def join_strokes(strokes: Sequence[Stroke], tolerance: float) -> List[Stroke]:
    """Draw consecutive strokes without lifting when their ends (nearly) touch."""
    out: List[Stroke] = []
    for s in strokes:
        if out and len(s) > 1 and len(out[-1]) > 1 and math.dist(out[-1][-1], s[0]) <= tolerance:
            out[-1].extend(s if s[0] != out[-1][-1] else s[1:])
        else:
            out.append(list(s))
    return out


def prepare_strokes(strokes: Iterable[Stroke], simplify_tol: float, join_tol: float,
                    optimize: bool = True, start: Point = (0.0, 0.0)) -> List[Stroke]:
    """Full clean-up in machine coordinates, ready for g-code."""
    cleaned = [simplify(s, simplify_tol) for s in strokes if s]
    if optimize:
        cleaned = order_strokes(cleaned, start)
    return join_strokes(cleaned, join_tol) if join_tol > 0 else cleaned
