"""Sheet coordinates -> machine coordinates.

Layout works in page space: origin at the sheet's top-left corner, x to the
right, y down, millimetres.  The machine's zero is the sheet corner where the
carriage is parked, and its axes may run either way along either edge.  The
calibration records where the pen went on X+ and Y+, so mapping a point is two
dot products, whatever the wiring ($3 direction mask, swapped motors) is.
"""

from __future__ import annotations

import math
from dataclasses import dataclass
from typing import Iterable, List, Sequence, Tuple

from ..profile import AxesConfig, Corner, Direction, MachineProfile

Point = Tuple[float, float]


class OutOfBoundsError(ValueError):
    """Geometry does not fit the sheet or the machine's travel."""


@dataclass(frozen=True)
class Envelope:
    """Axis-aligned box of allowed coordinates, mm."""
    x_min: float
    x_max: float
    y_min: float
    y_max: float

    def contains(self, x: float, y: float, tol: float = 0.02) -> bool:
        return (self.x_min - tol <= x <= self.x_max + tol
                and self.y_min - tol <= y <= self.y_max + tol)

    def intersect(self, other: "Envelope") -> "Envelope":
        return Envelope(max(self.x_min, other.x_min), min(self.x_max, other.x_max),
                        max(self.y_min, other.y_min), min(self.y_max, other.y_max))

    def __str__(self) -> str:
        return f"X {self.x_min:g}..{self.x_max:g}, Y {self.y_min:g}..{self.y_max:g} mm"


def _corner_point(corner: Corner, width: float, height: float) -> Point:
    return (width if corner in (Corner.TOP_RIGHT, Corner.BOTTOM_RIGHT) else 0.0,
            height if corner in (Corner.BOTTOM_LEFT, Corner.BOTTOM_RIGHT) else 0.0)


def _inward(corner: Corner) -> Tuple[Direction, Direction]:
    """Directions that lead from the corner onto the sheet."""
    return (Direction.LEFT if corner in (Corner.TOP_RIGHT, Corner.BOTTOM_RIGHT) else Direction.RIGHT,
            Direction.UP if corner in (Corner.BOTTOM_LEFT, Corner.BOTTOM_RIGHT) else Direction.DOWN)


def travel_envelope(axes: AxesConfig, travel_x: float, travel_y: float) -> Envelope:
    """Machine coordinates reachable from the parked corner."""
    inward = _inward(axes.corner)

    def span(direction: Direction, travel: float) -> Tuple[float, float]:
        return (0.0, travel) if direction in inward else (-travel, 0.0)

    return Envelope(*span(axes.x_dir, travel_x), *span(axes.y_dir, travel_y))


class Orientation:
    """Maps one sheet size onto one machine.

    The sheet may be larger than the travel (a notebook on a small plotter):
    ``reach`` is the part of it the pen can get to.
    """

    def __init__(self, profile: MachineProfile, page_width: float, page_height: float) -> None:
        if not (page_width > 0 and page_height > 0):
            raise OutOfBoundsError("sheet size must be positive")
        self.page_width = page_width
        self.page_height = page_height
        axes = profile.axes
        self._corner = _corner_point(axes.corner, page_width, page_height)
        self._ux = axes.x_dir.vector
        self._uy = axes.y_dir.vector
        self.travel = travel_envelope(axes, profile.travel_x, profile.travel_y)
        self.sheet = self._sheet_envelope()
        self.reach = self.travel.intersect(self.sheet)
        a = self.to_page(self.reach.x_min, self.reach.y_min)
        b = self.to_page(self.reach.x_max, self.reach.y_max)
        # the reachable part in page coordinates: x0, y0, x1, y1
        self.reach_page = (min(a[0], b[0]), min(a[1], b[1]), max(a[0], b[0]), max(a[1], b[1]))

    def _sheet_envelope(self) -> Envelope:
        corners = [self.to_machine(x, y) for x in (0.0, self.page_width)
                   for y in (0.0, self.page_height)]
        xs, ys = zip(*corners)
        return Envelope(min(xs), max(xs), min(ys), max(ys))

    def to_machine(self, x: float, y: float) -> Point:
        dx, dy = x - self._corner[0], y - self._corner[1]
        return (dx * self._ux[0] + dy * self._ux[1], dx * self._uy[0] + dy * self._uy[1])

    def to_page(self, mx: float, my: float) -> Point:
        return (self._corner[0] + mx * self._ux[0] + my * self._uy[0],
                self._corner[1] + mx * self._ux[1] + my * self._uy[1])

    def strokes_to_machine(self, strokes: Iterable[Sequence[Point]],
                           tol: float = 0.05) -> List[List[Point]]:
        """Map page-space strokes; refuses anything the pen cannot or must not reach.

        Points within ``tol`` of the edge are snapped onto it (layout rounding);
        farther ones raise instead of being clamped, because clamping would
        silently distort the drawing.
        """
        x0, y0, x1, y1 = self.reach_page
        out: List[List[Point]] = []
        worst = 0.0
        for stroke in strokes:
            mapped = []
            for x, y in stroke:
                if not (math.isfinite(x) and math.isfinite(y)):
                    raise OutOfBoundsError("the drawing has a point that is not a number")
                cx = min(max(x, x0), x1)
                cy = min(max(y, y0), y1)
                worst = max(worst, abs(x - cx), abs(y - cy))
                mapped.append(self.to_machine(cx, cy))
            out.append(mapped)
        if worst > tol:
            raise OutOfBoundsError(
                f"the drawing runs {worst:.1f} mm out of reach: on the {self.page_width:g}x"
                f"{self.page_height:g} mm sheet the pen gets to x {x0:g}..{x1:g}, y {y0:g}..{y1:g} mm")
        return out


def jog_vector(axes: AxesConfig, direction: Direction, distance: float) -> Point:
    """Machine (dx, dy) that moves the pen in a direction as seen on the sheet."""
    px, py = direction.vector
    ux, uy = axes.x_dir.vector, axes.y_dir.vector
    return ((px * ux[0] + py * ux[1]) * distance, (px * uy[0] + py * uy[1]) * distance)
