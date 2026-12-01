"""What makes writing look like a hand: no two letters alike, letters that hold together."""

from __future__ import annotations

import math
import random
from typing import Callable, List, Optional, Tuple

Point = Tuple[float, float]
Stroke = List[Point]

BEND = 0.085            # x-heights a point of a letter moves at most, about
_HIGH = 0.7             # x-heights above the line: a bar up there ("т", "г") is not joined
_OUT, _IN = 0.45, 0.35  # x-heights from the side of a letter where a joining line may begin and end


def bend(rnd: random.Random, width: float, amount: float) -> Callable[[float, float], Point]:
    """A soft change of a letter's shape: its waist, its width, its arms and tails."""
    r = [rnd.uniform(-1.0, 1.0) for _ in range(9)]
    if amount <= 0:
        return lambda x, y: (x, y)
    a, w = BEND * amount, max(width, 0.4)
    broad, arms, tails = 1 + 0.08 * amount * r[0], 0.16 * amount * r[1], 0.22 * amount * r[2]

    def at(x: float, y: float) -> Point:
        u, v = x / w, -y                        # v: 0 on the line, 1 the height of a small letter
        dx = a * (r[3] * math.sin(math.pi * (v + r[4])) + 0.5 * r[5] * math.sin(2 * math.pi * u))
        dy = a * (r[6] * math.sin(math.pi * (u + r[7])) + 0.5 * r[8] * math.sin(math.pi * v))
        if v > 1:
            dy -= arms * (v - 1)
        elif v < 0:
            dy -= tails * v
        return x * broad + dx, y + dy
    return at


def join(a: List[Stroke], b: List[Stroke], xh: float, line: float) -> Optional[Tuple[int, Stroke]]:
    """The way from letter a to the next one, b, both standing on the line: the stroke of a it goes on with, and that stroke made longer.

    Strokes of a font have no natural direction, so both ends of each are tried.
    Only an end that runs out to the right and one that comes in from the left are
    joined; a letter that has none stands alone, as in most hands.
    """
    if not a or not b:
        return None
    right = max(x for s in a for x, _ in s)
    left = min(x for s in b for x, _ in s)
    best: Optional[Tuple[float, int, bool, Point, Point]] = None
    for i, s in enumerate(a):
        for turned in (False, True):
            out = _end(s, turned, xh)
            if not out or out[0][0] < right - _OUT * xh or out[1][0] < 0.25 or line - out[0][1] > _HIGH * xh:
                continue
            for q in b:
                for other in (False, True):
                    into = _end(q, other, xh)
                    if not into or into[0][0] > left + _IN * xh or into[1][0] > 0.35:
                        continue
                    (x0, y0), (x1, y1) = out[0], into[0]
                    dx, dy = x1 - x0, y1 - y0
                    reach = math.hypot(dx, dy)
                    if not (0.02 * xh < dx < 1.0 * xh and reach < 1.15 * xh and dy < 0.35 * xh):
                        continue
                    facing = (out[1][0] * dx + out[1][1] * dy) / reach
                    coming = -(into[1][0] * dx + into[1][1] * dy) / reach
                    if facing < 0.3 or coming < -0.1:
                        continue
                    cost = reach / xh + 0.5 * (1 - facing) + 0.4 * (1 - coming) + 0.3 * abs(line - y0) / xh
                    if best is None or cost < best[0]:
                        best = (cost, i, turned, into[0], into[1])
    if best is None:
        return None
    _, i, turned, end, came = best
    stroke = a[i][::-1] if turned else list(a[i])
    p0 = stroke[-1]
    went = _end(a[i], turned, xh)[1]            # type: ignore[index]
    d = math.hypot(end[0] - p0[0], end[1] - p0[1])
    c0 = (p0[0] + went[0] * 0.4 * d, p0[1] + went[1] * 0.4 * d)
    c1 = (end[0] + came[0] * 0.4 * d, end[1] + came[1] * 0.4 * d)
    n = max(3, int(d / (0.12 * xh)))
    for k in range(1, n + 1):
        t = k / n
        m = 1 - t
        stroke.append((m ** 3 * p0[0] + 3 * m * m * t * c0[0] + 3 * m * t * t * c1[0] + t ** 3 * end[0],
                       m ** 3 * p0[1] + 3 * m * m * t * c0[1] + 3 * m * t * t * c1[1] + t ** 3 * end[1]))
    return i, stroke


def _end(s: Stroke, turned: bool, xh: float) -> Optional[Tuple[Point, Point]]:
    """The last point and the direction the stroke leaves it in; none for a dot or a ring."""
    if len(s) < 2 or math.dist(s[0], s[-1]) < 0.08 * xh:
        return None
    points = s if not turned else s[::-1]
    end = points[-1]
    for p in reversed(points[:-1]):
        d = math.dist(p, end)
        if d > 0.12 * xh:
            return end, ((end[0] - p[0]) / d, (end[1] - p[1]) / d)
    return None
