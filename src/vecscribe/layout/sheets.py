"""Sheet formats and handwriting style for notes."""

from __future__ import annotations

import dataclasses
import math
from dataclasses import dataclass
from typing import Any, Dict


class SheetError(ValueError):
    pass


def _finite(obj: Any) -> None:
    for f in dataclasses.fields(obj):
        v = getattr(obj, f.name)
        if isinstance(v, float) and not math.isfinite(v):
            raise SheetError(f"{f.name} must be a finite number")


@dataclass(frozen=True)
class SheetSpec:
    """One sheet; millimetres.

    cell: printed grid step (0: blank paper).  line_step: distance between baselines.  grid_x, grid_y:
    where the first printed grid line is, from the sheet's left and top edge.
    """
    name: str = "notebook"
    width: float = 165.0
    height: float = 205.0
    cell: float = 5.0
    line_step: float = 10.0
    grid_x: float = 0.0
    grid_y: float = 0.0
    left: float = 15.0
    right: float = 8.0
    top: float = 10.0
    bottom: float = 8.0
    skip: int = 0            # lines left free at the top of the first sheet, for one that is written already
    mirror: bool = False     # swap left and right margins on even pages
    from_zero: bool = False  # start in the very corner: no left and top margin
    # strips along the edges the plotter cannot reach, on every page
    min_left: float = 0.0
    min_right: float = 0.0
    min_top: float = 0.0
    min_bottom: float = 0.0

    def __post_init__(self) -> None:
        _finite(self)
        if min(self.min_left, self.min_right, self.min_top, self.min_bottom) < 0:
            raise SheetError("unreachable strips cannot be negative")
        if not (20 <= self.width <= 600 and 20 <= self.height <= 600):
            raise SheetError("sheet sides must be within 20..600 mm")
        if not 0 <= self.cell <= 50:
            raise SheetError("the cell must be within 0..50 mm")
        if not 2 <= self.line_step <= 50:
            raise SheetError("the line step must be within 2..50 mm")
        if min(self.left, self.right, self.top, self.bottom) < 0:
            raise SheetError("margins cannot be negative")
        if not 0 <= self.skip <= 200:
            raise SheetError("lines to skip must be within 0..200")
        left, right = self.margins(0)
        if self.width - left - right < 20 or self.height - self.top_edge \
                - max(self.bottom, self.min_bottom) < self.line_step:
            raise SheetError("the margins and the plotter's reach leave no room for text")

    @property
    def top_edge(self) -> float:
        return max(0.0 if self.from_zero else self.top, self.min_top)

    def margins(self, page: int) -> "tuple[float, float]":
        """(left, right) of a page; page is 0-based."""
        left, right = (self.right, self.left) if self.mirror and page % 2 else (self.left, self.right)
        if self.from_zero:
            left = 0.0
        return (max(left, self.min_left), max(right, self.min_right))

    def within(self, reach: "tuple[float, float, float, float]") -> "SheetSpec":
        """The same sheet, with everything outside x0, y0, x1, y1 off limits."""
        x0, y0, x1, y1 = reach
        return dataclasses.replace(self, min_left=max(0.0, x0), min_top=max(0.0, y0),
                                   min_right=max(0.0, self.width - x1),
                                   min_bottom=max(0.0, self.height - y1))


@dataclass(frozen=True)
class HandStyle:
    """Letter size and liveliness; lengths are multiples of the x-height."""
    x_height: float = 2.7        # mm, height of small letters
    letter_gap: float = 0.28
    word_gap: float = 1.9
    slant: float = 6.0           # degrees, added to the font's own slant
    indent: float = 10.0         # mm, first line of a paragraph
    jitter: float = 0.5          # 0: every letter identical, 1: lively
    seed: int = 1
    hyphenate: bool = True
    variety: float = 0.8         # how much the shape of a letter changes from one to the next
    joined: bool = False         # lines from letter to letter

    @property
    def bending(self) -> float:
        """Without jitter every letter is the same, whatever the variety."""
        return self.variety * min(1.0, 2 * self.jitter)

    def __post_init__(self) -> None:
        _finite(self)
        limits = {"x_height": (0.8, 15), "letter_gap": (-0.5, 2), "word_gap": (0.3, 6),
                  "slant": (-30, 45), "indent": (0, 60), "jitter": (0, 2), "variety": (0, 2)}
        for name, (lo, hi) in limits.items():
            if not lo <= getattr(self, name) <= hi:
                raise SheetError(f"{name} must be within {lo}..{hi}")


SHEETS: Dict[str, SheetSpec] = {s.name: s for s in (
    SheetSpec("notebook"),
    SheetSpec("notebook-dense", line_step=5.0),
    SheetSpec("spiral-a5", width=148, height=205, left=15),
    SheetSpec("spiral-a4", width=205, height=290, left=20, right=10, top=10, bottom=10),
    SheetSpec("ruled", cell=8.0, line_step=8.0),
    SheetSpec("a4", width=210, height=297, cell=0.0, line_step=9.0,
              left=25, right=15, top=20, bottom=20),
    SheetSpec("a5", width=148, height=210, cell=0.0, line_step=8.0,
              left=15, right=10, top=12, bottom=12),
)}


_KINDS = {"float": float, "int": int, "bool": bool, "str": str}


def _apply(base: Any, overrides: Dict[str, Any]) -> Any:
    known = {f.name: f for f in dataclasses.fields(base)}
    values = {}
    for k, v in overrides.items():
        if k not in known:
            raise SheetError(f"unknown setting: {k}")
        if v is None:
            continue
        # the kind the field is declared with: a sheet written as width=148 must still take 148.5
        kind = _KINDS[known[k].type]
        try:
            values[k] = kind(v)
        except (TypeError, ValueError):
            raise SheetError(f"bad value for {k}: {v!r}") from None
    return dataclasses.replace(base, **values)


def make_sheet(name: str, overrides: Dict[str, Any]) -> SheetSpec:
    if name not in SHEETS:
        raise SheetError(f"unknown sheet: {name}")
    return _apply(SHEETS[name], overrides)


def make_style(overrides: Dict[str, Any]) -> HandStyle:
    return _apply(HandStyle(), overrides)
