"""Tables of a PDF, found by the lines drawn around their cells."""

from __future__ import annotations

from dataclasses import dataclass, field
from typing import Dict, List, Optional, Sequence, Tuple

from .model import Align, Cell, Span
from .tables import header_rows, make_table

Point = Tuple[float, float]
Segment = Tuple[float, float, float]        # where across, from, to
NEAR = 0.8              # mm, lines that are meant to be one
THIN = 0.9              # mm, a filled box that is a line
MIN_LENGTH = 1.5        # mm
MAX_PAIRS = 3_000_000
PAGE_PART = 0.55        # of the page in one cell: a frame around the page


class Lines:
    """Takes what is drawn on a page, like ``drawing.Sheet``, and keeps the straight lines."""

    def __init__(self) -> None:
        self.across: List[Segment] = []     # y, x0, x1
        self.down: List[Segment] = []       # x, y0, y1

    def add(self, points: Sequence[Point], *_) -> None:
        for (x0, y0), (x1, y1) in zip(points, points[1:]):
            if abs(y1 - y0) < 0.3 and abs(x1 - x0) > MIN_LENGTH:
                self.across.append(((y0 + y1) / 2, min(x0, x1), max(x0, x1)))
            elif abs(x1 - x0) < 0.3 and abs(y1 - y0) > MIN_LENGTH:
                self.down.append(((x0 + x1) / 2, min(y0, y1), max(y0, y1)))

    def fill(self, loops: Sequence[Sequence[Point]], *_) -> None:
        for lp in loops:
            xs, ys = [p[0] for p in lp], [p[1] for p in lp]
            x0, x1, y0, y1 = min(xs), max(xs), min(ys), max(ys)
            if y1 - y0 < THIN:
                self.add([(x0, (y0 + y1) / 2), (x1, (y0 + y1) / 2)])
            elif x1 - x0 < THIN:
                self.add([((x0 + x1) / 2, y0), ((x0 + x1) / 2, y1)])


@dataclass
class Grid:
    xs: List[float]
    ys: List[float]
    cells: Dict[Tuple[int, int], Tuple[int, int]]       # top left place -> rows, columns
    owner: Dict[Tuple[int, int], Tuple[int, int]]
    texts: Dict[Tuple[int, int], str] = field(default_factory=dict)
    reach: Dict[Tuple[int, int], Tuple[float, float]] = field(default_factory=dict)

    def find(self, x: float, y: float) -> Optional[Tuple[int, int]]:
        if not (self.xs[0] <= x <= self.xs[-1] and self.ys[0] <= y <= self.ys[-1]):
            return None
        c = next(i for i in range(len(self.xs) - 1) if x <= self.xs[i + 1])
        r = next(i for i in range(len(self.ys) - 1) if y <= self.ys[i + 1])
        return self.owner[r, c]

    def put(self, place: Tuple[int, int], text: str, x0: float, x1: float) -> None:
        self.texts[place] = self.texts.get(place, "") + text
        a, b = self.reach.get(place, (x0, x1))
        self.reach[place] = (min(a, x0), max(b, x1))

    def block(self):
        rows: List[List[Optional[Cell]]] = []
        for r in range(len(self.ys) - 1):
            rows.append([])
            for c in range(len(self.xs) - 1):
                if (r, c) not in self.cells:
                    rows[-1].append(None)
                    continue
                down, across = self.cells[r, c]
                text = " ".join(self.texts.get((r, c), "").split())
                rows[-1].append(Cell([Span(text)] if text else [], self._align(r, c, across), across, down))
        return make_table(rows, header_rows([[c.text if c else "" for c in row] for row in rows]))

    def _align(self, r: int, c: int, across: int) -> Align:
        if (r, c) not in self.reach:
            return Align.LEFT
        width = self.xs[c + across] - self.xs[c]
        left, right = self.reach[r, c][0] - self.xs[c], self.xs[c + across] - self.reach[r, c][1]
        if abs(left - right) < max(1.5, 0.12 * width) and left > 3:
            return Align.CENTER
        return Align.RIGHT if right < 0.4 * left and left > 4 else Align.LEFT


def grids(lines: Lines, page_area: float) -> List[Grid]:
    if len(lines.across) * len(lines.down) > MAX_PAIRS:
        return []
    out = [g for part in _connected(lines) for g in [_grid(*part, page_area)] if g]
    return sorted(out, key=lambda g: g.ys[0])


def _connected(lines: Lines):
    """Groups of lines that touch each other."""
    h, v = lines.across, lines.down
    parent = list(range(len(h) + len(v)))

    def root(i: int) -> int:
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i
    for i, (y, x0, x1) in enumerate(h):
        for j, (x, y0, y1) in enumerate(v):
            if x0 - NEAR <= x <= x1 + NEAR and y0 - NEAR <= y <= y1 + NEAR:
                parent[root(i)] = root(len(h) + j)
    groups: Dict[int, Tuple[List[Segment], List[Segment]]] = {}
    for i, s in enumerate(h):
        groups.setdefault(root(i), ([], []))[0].append(s)
    for j, s in enumerate(v):
        groups.setdefault(root(len(h) + j), ([], []))[1].append(s)
    return [g for g in groups.values() if g[0] and g[1]]


def _clusters(values: Sequence[float]) -> List[float]:
    out: List[List[float]] = []
    for v in sorted(values):
        if out and v - out[-1][-1] < NEAR:
            out[-1].append(v)
        else:
            out.append([v])
    return [sum(g) / len(g) for g in out]


def _covered(segments: Sequence[Segment], at: float, a: float, b: float) -> bool:
    """Most of the way from a to b is drawn."""
    parts = sorted((max(a, s[1]), min(b, s[2])) for s in segments if abs(s[0] - at) < NEAR and s[1] < b and s[2] > a)
    drawn, end = 0.0, a
    for p, q in parts:
        drawn += max(0.0, q - max(p, end))
        end = max(end, q)
    return drawn > 0.7 * (b - a)


def _grid(h: List[Segment], v: List[Segment], page_area: float) -> Optional[Grid]:
    xs = _clusters([s[0] for s in v] + [min(s[1] for s in h), max(s[2] for s in h)])
    ys = _clusters([s[0] for s in h] + [min(s[1] for s in v), max(s[2] for s in v)])
    rows, columns = len(ys) - 1, len(xs) - 1
    if rows < 1 or columns < 1 or rows * columns < 2 or rows * columns > 5000:
        return None
    parent = {(r, c): (r, c) for r in range(rows) for c in range(columns)}

    def root(p):
        while parent[p] != p:
            p = parent[p]
        return p

    def join(a, b) -> None:
        a, b = root(a), root(b)
        parent[max(a, b)] = min(a, b)
    for r in range(rows):
        for c in range(columns):
            if c + 1 < columns and not _covered(v, xs[c + 1], ys[r], ys[r + 1]):
                join((r, c), (r, c + 1))
            if r + 1 < rows and not _covered(h, ys[r + 1], xs[c], xs[c + 1]):
                join((r, c), (r + 1, c))
    groups: Dict[Tuple[int, int], List[Tuple[int, int]]] = {}
    for p in parent:
        groups.setdefault(root(p), []).append(p)
    cells, owner = {}, {}
    for places in groups.values():
        r0, c0 = min(p[0] for p in places), min(p[1] for p in places)
        down, across = max(p[0] for p in places) - r0 + 1, max(p[1] for p in places) - c0 + 1
        if down * across == len(places):
            if (xs[c0 + across] - xs[c0]) * (ys[r0 + down] - ys[r0]) > PAGE_PART * page_area:
                return None
            cells[r0, c0] = (down, across)
            owner.update({p: (r0, c0) for p in places})
        else:
            cells.update({p: (1, 1) for p in places})
            owner.update({p: p for p in places})
    return Grid(xs, ys, cells, owner) if len(cells) > 1 else None
