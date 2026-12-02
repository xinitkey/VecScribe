"""Photos the way they are drawn with a pen: clear lines for the features, strokes for the tones.

The lines come first: what is darker than both its sides, made smooth along the
way the picture flows.  Then strokes are laid where ink is still missing, nearly
parallel and bent a little by the form, and every stroke takes off the paper the
darkness it gives.  The dark gets a second layer across the first.
"""

from __future__ import annotations

import math
from typing import Dict, List, Optional, Sequence, Tuple

import numpy as np

Point = Tuple[float, float]
Stroke = List[Point]

PEN_MM = {"coarse": 0.6, "normal": 0.45, "fine": 0.35}      # the width of the pen's line
PX_PER_PEN, MOST_PX = 3.15, 2_000_000
ANGLE, ACROSS = -52.0, 68.0     # degrees, of the strokes and of the layer over them
PULL = 1.0                      # towards that angle, against the flow of the picture
CROSS = 0.45                    # darker than this the second layer joins in
PAPER, GAMMA, TOP = 0.03, 1.6, 0.97
NO_INK = 0.035                  # lighter than this stays paper
STEP, LONGEST = 0.35, 45.0      # mm
LINK, LINK_DARK = 0.95, 0.30    # mm from one stroke to the next without a lift, where it is at least so dark


def steady(a, bits: int):
    """Rounded to a multiple of 2^-bits.  Powers, exp, sin, cos and arctan2 of numpy are a little different on
    every computer, and a threshold or the greedy choice of a stroke must not depend on their last bits."""
    k = float(1 << bits)
    return np.rint(a * k) / k


def is_line_art(image) -> bool:
    """A drawing, a diagram or writing on light paper, unevenly lit perhaps: nearly no tones between."""
    from PIL import Image, ImageFilter
    small = image.copy()
    small.thumbnail((400, 400))
    small = Image.fromarray((_stretched(np.asarray(small, float) / 255) * 255).astype(np.uint8))
    v = np.asarray(small, float) / 255
    paper = np.asarray(small.filter(ImageFilter.MaxFilter(11)).filter(ImageFilter.GaussianBlur(8)), float) / 255
    ratio = v / np.maximum(paper, 0.02)
    between = float(((ratio > 0.45) & (ratio < 0.8)).mean())
    return bool((ratio > 0.85).mean() > 0.8 and between < 0.13 and (v > 0.5).mean() > 0.6)


def pen_drawing(image, detail: str, darker: float, w: float, h: float) -> List[Stroke]:
    pen = PEN_MM[detail]
    px = _resolution(pen, w, h)
    v = _loaded(image, w, h, px)
    dark = _darkness(v, px, darker)
    lines = _features(v, px, 0.016, 1.2) + _spots(v, px, pen)
    paper = _Paper(dark, pen, px)
    for line in lines:
        paper.draw(line, np.maximum(dark, 0.6))
    way = _flow(v, px, 1.6, PULL)
    first = _Paper(np.minimum(dark, CROSS), pen, px)
    first.left += 0.8 * (paper.left - dark.astype(np.float32))
    along = first.fill(way, w, h, dark < NO_INK)
    rest = np.clip(dark - CROSS, 0, 1)
    second = _Paper(rest, pen, px)
    second.left += (np.clip(first.left, -0.08, 0.08) * (rest > 0.03)).astype(np.float32)
    across = second.fill(way + math.radians(ACROSS), w, h, rest < 0.02)
    return [_softened(s) for s in lines] + _linked([_thinned(s) for s in along], dark, px) + _linked([_thinned(s) for s in across], dark, px)


def contours(image, detail: str, darker: float, w: float, h: float) -> List[Stroke]:
    """Only the lines: a few minutes."""
    pen = PEN_MM[detail]
    px = _resolution(pen, w, h)
    v = _loaded(image, w, h, px)
    level = {"coarse": 0.026, "normal": 0.018, "fine": 0.012}[detail] * 2.0 ** (-darker / 25)
    least = {"coarse": 4.0, "normal": 2.6, "fine": 1.8}[detail]
    return [_softened(s) for s in _features(v, px, level, least) + _spots(v, px, pen)]


# -- tones ------------------------------------------------------------------------------------ #
def _resolution(pen: float, w: float, h: float) -> float:
    return min(PX_PER_PEN / pen, math.sqrt(MOST_PX / max(w * h, 1.0)))


def _loaded(image, w: float, h: float, px: float) -> np.ndarray:
    from PIL import Image
    size = (max(16, round(w * px)), max(16, round(h * px)))
    v = np.asarray(image.resize(size, Image.LANCZOS), float) / 255
    return _stretched(v)


def _stretched(v: np.ndarray) -> np.ndarray:
    """Over the full range; a picture of a single tone stays what it is."""
    low, high = np.percentile(v, (0.3, 99.7)).tolist()
    return np.clip((v - low) / max(high - low, 0.1), 0, 1) if high - low > 0.04 else v


def _darkness(v: np.ndarray, px: float, darker: float) -> np.ndarray:
    """How much of the paper the ink is to cover: a dark picture gets its tones back, features stand out."""
    calm = _guided(v, px * 0.35, 0.001)         # grain and cracks go, edges stay
    even = 0.65 * calm + 0.35 * _equalised(calm, 4.0, (1, 1))       # limited: grain on a white wall is no tone
    light = 0.7 * even + 0.3 * _equalised(even, 2.0)
    light = light + 1.1 * (calm - _blur(calm, px * 0.7)) + 0.7 * (calm - _blur(calm, px * 2.5))
    dark = np.clip((np.clip(1 - light, 0, 1) - PAPER) / (1 - PAPER), 0, 1)
    return steady(np.power(dark, GAMMA * 2.0 ** (-darker / 30)) * TOP, 20)


def _blur(a: np.ndarray, sigma: float) -> np.ndarray:
    """A Gaussian of three boxes; the edges go on as they are."""
    n = max(3, int(round(math.sqrt(4 * sigma * sigma + 1))) | 1)
    if sigma < 0.3:
        return a
    r = n // 2
    for _ in range(3):
        for axis in (0, 1):
            padded = np.pad(a, [(r + 1, r) if i == axis else (0, 0) for i in (0, 1)], "edge")
            total = np.cumsum(padded, axis=axis, dtype=np.float64)
            a = (total[n:] - total[:-n] if axis == 0 else total[:, n:] - total[:, :-n]) / n
    return a


def _guided(a: np.ndarray, radius: float, eps: float) -> np.ndarray:
    """Smooth but for the edges."""
    mean = _blur(a, radius)
    var = _blur(a * a, radius) - mean * mean
    k = var / (var + eps)
    return _blur(k, radius) * a + _blur(mean * (1 - k), radius)


def _equalised(v: np.ndarray, limit: float, tiles: Tuple[int, int] = (6, 4), bins: int = 256) -> np.ndarray:
    """The contrast of every part of the picture, limited, blended from tile to tile."""
    height, width = v.shape
    ty, tx = tiles
    index = np.clip((v * (bins - 1)).astype(int), 0, bins - 1)
    ys, xs = np.linspace(0, height, ty + 1).astype(int), np.linspace(0, width, tx + 1).astype(int)
    maps = np.zeros((ty, tx, bins))
    for i in range(ty):
        for j in range(tx):
            part = index[ys[i]:ys[i + 1], xs[j]:xs[j + 1]]
            hist = np.bincount(part.ravel(), minlength=bins) / max(part.size, 1)
            over = np.maximum(hist - limit / bins, 0).sum()
            maps[i, j] = np.cumsum(np.minimum(hist, limit / bins) + over / bins)
    cy, cx = (np.arange(height) + 0.5) / height * ty - 0.5, (np.arange(width) + 0.5) / width * tx - 0.5
    y0, x0 = np.clip(np.floor(cy).astype(int), 0, ty - 1), np.clip(np.floor(cx).astype(int), 0, tx - 1)
    y1, x1 = np.minimum(y0 + 1, ty - 1), np.minimum(x0 + 1, tx - 1)
    fy, fx = np.clip(cy - y0, 0, 1)[:, None], np.clip(cx - x0, 0, 1)[None, :]

    def at(rows: np.ndarray, columns: np.ndarray) -> np.ndarray:
        return maps[rows[:, None], columns[None, :], index]
    return (at(y0, x0) * (1 - fy) * (1 - fx) + at(y0, x1) * (1 - fy) * fx + at(y1, x0) * fy * (1 - fx) + at(y1, x1) * fy * fx)


def _flow(v: np.ndarray, px: float, reach: float, pull: float) -> np.ndarray:
    """The direction along the edges, fine where they are clear, drawn to ANGLE elsewhere."""
    calm = _blur(_guided(v, px * 0.6, 0.002), px * 0.4)
    gy, gx = np.gradient(calm)
    strength = gx * gx + gy * gy
    weight = 1 / (strength + 0.7 * _blur(strength, px * 5) + 2e-6)
    xx = yy = xy = 0.0
    for size, share in ((reach, 1.0), (3 * reach, 0.35)):
        xx = xx + share * _blur(gx * gx * weight, px * size)
        yy = yy + share * _blur(gy * gy * weight, px * size)
        xy = xy + share * _blur(gx * gy * weight, px * size)
    t = math.radians(ANGLE)
    nx, ny = -round(math.sin(t), 12), round(math.cos(t), 12)
    return steady(0.5 * np.arctan2(2 * (xy + pull * nx * ny), xx + pull * nx * nx - yy - pull * ny * ny) + math.pi / 2, 20)


# -- lines -------------------------------------------------------------------------------------- #
def _features(v: np.ndarray, px: float, level: float, least: float) -> List[Stroke]:
    from ..fonts.centerline import trace_centerline
    way = _flow(v, px, 1.2, 0.05)
    calm = _guided(v, px * 0.35, 0.0006)
    thin = _blur(calm, px * 0.2) - _blur(calm, px * 0.44)         # below zero on a dark line
    height, width = v.shape
    total, count = np.zeros_like(thin), 0
    for side in (1, -1):                # averaged along the flow, so that a line goes on
        y, x = np.mgrid[0:height, 0:width].astype(float)
        cosine, sine = steady(np.cos(way), 20), steady(np.sin(way), 20)
        dx, dy = side * cosine, side * sine
        for _ in range(6):
            iy, ix = np.clip(y.astype(int), 0, height - 1), np.clip(x.astype(int), 0, width - 1)
            total += thin[iy, ix]
            count += 1
            ex, ey = cosine[iy, ix], sine[iy, ix]
            turn = np.where(ex * dx + ey * dy < 0, -1, 1)
            dx, dy = ex * turn, ey * turn
            x, y = x + dx * 1.2, y + dy * 1.2
    mask = total / count < -level * (0.55 + 0.45 * np.clip(_blur(v, px * 1.2) / 0.6, 0, 1.4))
    rim = max(2, int(1.0 * px))         # the edge of the picture is no line of it
    mask[:rim] = mask[-rim:] = mask[:, :rim] = mask[:, -rim:] = False
    lines = [[(float(x) / px, float(y) / px) for x, y in s] for s in trace_centerline(mask)] if mask.any() else []
    return [s for s in lines if _length(s) >= least]


def _spots(v: np.ndarray, px: float, pen: float) -> List[Stroke]:
    """Small dark spots in the light, such as pupils: a little spiral."""
    calm = _guided(v, px * 0.3, 0.0006)
    spot = _blur(calm, px * 0.45) - _blur(calm, px * 1.3)
    cell = max(2, int(px * 1.2))
    rows, columns = spot.shape[0] // cell, spot.shape[1] // cell
    if not rows or not columns:
        return []
    part = spot[:rows * cell, :columns * cell].reshape(rows, cell, columns, cell).swapaxes(1, 2).reshape(rows, columns, -1)
    where, depth = part.argmin(2), part.min(2)
    out: List[Stroke] = []
    around = _blur(v, px * 2.5)
    for r, c in zip(*np.nonzero(depth < -0.11)):
        near = depth[max(0, r - 1):r + 2, max(0, c - 1):c + 2]
        y, x = r * cell + where[r, c] // cell, c * cell + where[r, c] % cell
        if depth[r, c] > near.min() or around[y, x] < 0.42 or not _alone(calm, x, y, 1.1 * px):
            continue
        turns, radius = 2.0, 0.9 * pen
        points = [(x / px + radius * t * math.cos(2 * math.pi * turns * t), y / px + radius * t * math.sin(2 * math.pi * turns * t))
                  for t in (k / 22 for k in range(23))]
        out.append(points)
    return out


def _alone(v: np.ndarray, x: int, y: int, radius: float) -> bool:
    """Lighter on nearly all sides: a spot, not a part of a line."""
    turns = np.arange(12) * math.pi / 6
    iy = np.clip(np.round(y + radius * steady(np.sin(turns), 32)).astype(int), 0, v.shape[0] - 1)
    ix = np.clip(np.round(x + radius * steady(np.cos(turns), 32)).astype(int), 0, v.shape[1] - 1)
    return int((v[iy, ix] > v[y, x] + 0.09).sum()) >= 10


# -- strokes ----------------------------------------------------------------------------------- #
class _Paper:
    """What is still missing in every place, as a share of it that the ink has to cover."""

    def __init__(self, dark: np.ndarray, pen: float, px: float) -> None:
        self.dark, self.pen, self.px = dark, pen, px
        self.left = dark.astype(np.float32)
        self.height, self.width = dark.shape
        self._kernels: Dict[int, Tuple[int, np.ndarray]] = {}

    def _kernel(self, reach: float) -> Tuple[int, np.ndarray]:
        n = max(2, int(round(reach * self.px * 4)))
        if n not in self._kernels:
            s = n / 4
            r = int(math.ceil(2.6 * s))
            y, x = np.mgrid[-r:r + 1, -r:r + 1]
            g = steady(np.exp(-(x ** 2 + y ** 2) / (2 * s * s)), 32)
            self._kernels[n] = r, (g / g.sum() * self.pen * self.px).astype(np.float32)
        return self._kernels[n]

    def draw(self, stroke: Stroke, dark: Optional[np.ndarray] = None) -> None:
        """Takes the ink of a stroke off, spread as far as its neighbours will be."""
        px, dark = self.px, self.dark if dark is None else dark
        for (ax, ay), (bx, by) in zip(stroke, stroke[1:]):
            d = math.hypot(bx - ax, by - ay)
            n = max(1, int(d / 0.25))
            for k in range(n):
                t = (k + 0.5) / n
                ix, iy = int((ax + (bx - ax) * t) * px), int((ay + (by - ay) * t) * px)
                tone = float(dark[min(max(iy, 0), self.height - 1), min(max(ix, 0), self.width - 1)])
                r, kernel = self._kernel(min(max(0.4 * self.pen / max(tone, 0.05), 0.22), 0.95))
                y0, y1, x0, x1 = max(0, iy - r), min(self.height, iy + r + 1), max(0, ix - r), min(self.width, ix + r + 1)
                if y1 > y0 and x1 > x0:
                    self.left[y0:y1, x0:x1] -= kernel[y0 - iy + r:y1 - iy + r, x0 - ix + r:x1 - ix + r] * (d / n * px)

    def fill(self, way: np.ndarray, w: float, h: float, bare: np.ndarray, begin: float = 0.065, go: float = 0.015,
             least: float = 1.6) -> List[Stroke]:
        """Strokes along ``way``, always where most is missing; none through what is bare."""
        px, cell, height, width, rim = self.px, 4, self.height, self.width, 0.5 * self.pen
        rows, columns = height // cell, width // cell
        left = memoryview(self.left.reshape(-1))
        cos = memoryview(np.ascontiguousarray(steady(np.cos(way), 20).astype(np.float32)).reshape(-1))
        sin = memoryview(np.ascontiguousarray(steady(np.sin(way), 20).astype(np.float32)).reshape(-1))
        free = memoryview(np.ascontiguousarray(bare.astype(np.uint8)).reshape(-1))

        def missing(r0: int, r1: int, c0: int, c1: int) -> np.ndarray:
            return self.left[r0 * cell:r1 * cell, c0 * cell:c1 * cell].reshape(r1 - r0, cell, c1 - c0, cell).mean((1, 3))

        def place(x: float, y: float) -> int:
            return min(int(y * px), height - 1) * width + min(int(x * px), width - 1)

        def need(x: float, y: float) -> float:
            return left[place(x, y)] if rim < x < w - rim and rim < y < h - rim else -9.0

        def side(x: float, y: float, dx: float, dy: float) -> Stroke:
            points: Stroke = []
            short = 0                   # points at the end where nothing was missing
            while len(points) * STEP < LONGEST:
                i = place(x, y)
                ex, ey = cos[i], sin[i]
                if ex * dx + ey * dy < 0:
                    ex, ey = -ex, -ey
                if ex * dx + ey * dy < 0.35:
                    break
                ex, ey = (dx + ex) / 2, (dy + ey) / 2
                n = math.hypot(ex, ey) or 1.0
                dx, dy = ex / n, ey / n
                x, y = x + dx * STEP, y + dy * STEP
                mean = 0.5 * need(x, y) + 0.25 * need(x - dy * 0.2, y + dx * 0.2) + 0.25 * need(x + dy * 0.2, y - dx * 0.2)
                if mean < -1.5 or free[place(x, y)]:
                    break
                short = short + 1 if mean < go else 0
                if short > 1 or mean < go - 0.15:
                    break
                points.append((x, y))
            return points[:len(points) - 1] if short and points else points

        out: List[Stroke] = []
        if not rows or not columns:
            return out
        where = missing(0, rows, 0, columns)
        while True:
            r, c = divmod(int(where.argmax()), columns)
            if where[r, c] < begin:
                return out
            x, y = (c + 0.5) * cell / px, (r + 0.5) * cell / px
            i = place(x, y)
            stroke = side(x, y, -cos[i], -sin[i])[::-1] + [(x, y)] + side(x, y, cos[i], sin[i])
            if len(stroke) * STEP < least:
                where[r, c] = -1        # no room for one here
                continue
            self.draw(stroke)
            out.append(stroke)
            xs, ys = [p[0] for p in stroke], [p[1] for p in stroke]
            c0, c1 = max(0, int((min(xs) - 3) * px) // cell), min(columns, int((max(xs) + 3) * px) // cell + 1)
            r0, r1 = max(0, int((min(ys) - 3) * px) // cell), min(rows, int((max(ys) + 3) * px) // cell + 1)
            old = where[r0:r1, c0:c1]
            where[r0:r1, c0:c1] = np.where(old < 0, old, missing(r0, r1, c0, c1))


def _linked(strokes: Sequence[Stroke], dark: np.ndarray, px: float) -> List[Stroke]:
    """Goes on from the end of a stroke to the next one where the link is lost in the dark."""
    ends: Dict[Tuple[int, int], List[Tuple[int, int]]] = {}
    for n, s in enumerate(strokes):
        for end in (0, -1):
            ends.setdefault((int(s[end][0] / LINK), int(s[end][1] / LINK)), []).append((n, end))

    def lost(a: Point, b: Point) -> bool:
        return all(dark[min(int((a[1] + (b[1] - a[1]) * t) * px), dark.shape[0] - 1),
                        min(int((a[0] + (b[0] - a[0]) * t) * px), dark.shape[1] - 1)] >= LINK_DARK for t in (0.25, 0.5, 0.75))

    def nearest(p: Point) -> Optional[Tuple[int, int]]:
        best, found = LINK, None
        for i in range(int(p[0] / LINK) - 1, int(p[0] / LINK) + 2):
            for j in range(int(p[1] / LINK) - 1, int(p[1] / LINK) + 2):
                for n, end in ends.get((i, j), ()):
                    d = math.dist(p, strokes[n][end])
                    if not used[n] and d < best and lost(p, strokes[n][end]):
                        best, found = d, (n, end)
        return found

    used = [False] * len(strokes)
    out: List[Stroke] = []
    for n in range(len(strokes)):
        if used[n]:
            continue
        used[n] = True
        s = list(strokes[n])
        for _ in range(2):
            while True:
                step = nearest(s[-1])
                if not step:
                    break
                used[step[0]] = True
                s += strokes[step[0]] if step[1] == 0 else strokes[step[0]][::-1]
            s.reverse()
        out.append(s)
    return out


def _thinned(s: Stroke) -> Stroke:
    """A smooth stroke with one point per millimetre."""
    return [*s[:-1:3], s[-1]] if len(s) > 4 else s


def _softened(s: Stroke) -> Stroke:
    """Its corners cut twice, its ends kept."""
    for _ in range(2):
        if len(s) < 3:
            return s
        cut = [s[0]]
        for (ax, ay), (bx, by) in zip(s, s[1:]):
            cut += [(0.75 * ax + 0.25 * bx, 0.75 * ay + 0.25 * by), (0.25 * ax + 0.75 * bx, 0.25 * ay + 0.75 * by)]
        s = [*cut, s[-1]]
    return s


def _length(s: Stroke) -> float:
    return sum(math.dist(a, b) for a, b in zip(s, s[1:]))
