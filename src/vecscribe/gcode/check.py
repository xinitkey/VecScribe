"""Static safety check of a g-code program.

The controller has no soft limits, no hard limits and no homing, so nothing
stops a bad program except this check.  It interprets the program the way Grbl
would (modal state included) and accepts only a small whitelist of commands;
anything it cannot reason about is refused rather than let through.
"""

from __future__ import annotations

import math
import re
from dataclasses import dataclass, field
from typing import Dict, List, Optional, Tuple

from ..geometry.orientation import Envelope
from ..profile import MachineProfile, PenMechanism

_WORD = re.compile(r"([A-Z])([-+]?(?:[0-9]+\.?[0-9]*|\.[0-9]+))")
_COMMENT = re.compile(r"\([^)]*\)|;.*$")
_ALLOWED_G = {0, 1, 4, 17, 21, 54, 90, 94}
_ALLOWED_M = {3, 5, 7, 8, 9}
_MAX_VIOLATIONS = 20


class UnsafeProgramError(ValueError):
    """The program must not be sent."""

    def __init__(self, report: "ProgramReport") -> None:
        self.report = report
        shown = "; ".join(report.violations[:3])
        more = len(report.violations) - 3
        super().__init__(shown + (f"; and {more} more" if more > 0 else ""))


@dataclass
class InkStroke:
    """One pen-down polyline and the program lines that draw it (1-based)."""
    first: int
    last: int
    points: List[Tuple[float, float]]


@dataclass
class ProgramReport:
    lines: int = 0
    strokes: int = 0
    draw_mm: float = 0.0
    travel_mm: float = 0.0
    seconds: float = 0.0
    bounds: Optional[Tuple[float, float, float, float]] = None  # x0, y0, x1, y1 (pen down)
    violations: List[str] = field(default_factory=list)

    @property
    def ok(self) -> bool:
        return not self.violations


def clean_lines(gcode: str) -> List[str]:
    """Strip comments, blanks and spaces; one upper-case command per item."""
    out = []
    for raw in gcode.splitlines():
        line = re.sub(r"\s+", "", _COMMENT.sub("", raw)).upper()
        if line and line != "%":
            out.append(line)
    return out


class _Checker:
    def __init__(self, profile: MachineProfile, envelope: Envelope, max_line: int) -> None:
        self.p = profile
        self.envelope = envelope
        self.max_line = max_line
        self.report = ProgramReport()
        self.pos: Optional[Tuple[float, float]] = None  # unknown until the first XY move
        self.z: Optional[float] = None
        self.pen_down: Optional[bool] = None            # None: not commanded yet
        self.motion: Optional[int] = None
        self.feed = 0.0
        self.mm = self.absolute = False
        self.ink: List[InkStroke] = []
        self.up: List[bool] = []        # after each line
        self._n = 0
        self._line = ""

    def run(self, lines: List[str]) -> ProgramReport:
        self.report.lines = len(lines)
        for self._n, self._line in enumerate(lines, 1):
            self._check_line(self._line)
            self.up.append(self.pen_down is False)
        if not lines:
            self._bad("the program is empty")
        elif self.pen_down is not False:
            self._bad("the program does not end with the pen up")
        return self.report

    def _bad(self, why: str) -> None:
        if len(self.report.violations) < _MAX_VIOLATIONS:
            where = f"line {self._n} ({self._line}): " if self._line else ""
            self.report.violations.append(where + why)

    def _check_line(self, line: str) -> None:
        if len(line) + 1 > self.max_line:
            return self._bad("the line is longer than the controller's buffer")
        words = _WORD.findall(line)
        if "".join(letter + number for letter, number in words) != line:
            return self._bad("not a plain g-code line")
        values: Dict[str, float] = {}
        gs: List[float] = []
        ms: List[float] = []
        for letter, number in words:
            value = float(number)
            if letter == "G":
                gs.append(value)
            elif letter == "M":
                ms.append(value)
            elif letter in "XYZFSP" and letter not in values:
                values[letter] = value
            else:
                return self._bad(f"word {letter} is not allowed here")
        bad = [f"G{g:g}" for g in gs if g not in _ALLOWED_G]
        bad += [f"M{m:g}" for m in ms if m not in _ALLOWED_M]
        if bad:
            return self._bad(f"{', '.join(bad)} is not allowed")
        self._apply(gs, ms, values)

    def _apply(self, gs: List[float], ms: List[float], v: Dict[str, float]) -> None:
        self.mm = self.mm or 21 in gs
        self.absolute = self.absolute or 90 in gs
        if "F" in v:
            self._set_feed(v["F"], axis="Z" if "Z" in v else "XY")
        if 4 in gs:
            seconds = v.get("P", -1.0)
            if not 0 <= seconds <= 10:
                self._bad("a dwell must be within 0..10 s")
            else:
                self.report.seconds += seconds
            if set(v) & set("XYZ"):
                self._bad("a dwell cannot carry coordinates")
            return
        for g in gs:
            if g in (0, 1):
                self.motion = int(g)
        self._spindle(ms, v)
        if set(v) & set("XYZ"):
            self._move(v)

    def _set_feed(self, feed: float, axis: str) -> None:
        limit = 8000.0 if axis == "Z" else self.p.motion.max_feed
        if not 0 < feed <= limit:
            self._bad(f"feed must be within 1..{limit:g} mm/min")
        self.feed = feed

    def _spindle(self, ms: List[float], v: Dict[str, float]) -> None:
        pen = self.p.pen
        s = v.get("S")
        if s is not None and not 0 <= s <= pen.s_max:
            self._bad(f"S must be within 0..{pen.s_max}")
        if pen.mechanism is not PenMechanism.SPINDLE:
            return
        if 3 in ms or (s is not None and 5 not in ms):
            if s is None:
                return self._bad("M3 needs an S value")
            self._set_pen(s != pen.s_up)
        elif 5 in ms and self.pen_down and pen.s_down != 0:
            self._set_pen(False)

    def _set_pen(self, down: bool) -> None:
        if down and self.pen_down is not True:
            self.report.strokes += 1
            self.ink.append(InkStroke(self._n, self._n, [self.pos] if self.pos else []))
            self._extend_bounds(self.pos)
        self.pen_down = down

    def _move(self, v: Dict[str, float]) -> None:
        if not (self.mm and self.absolute):
            return self._bad("motion before G21 and G90")
        if self.motion is None:
            return self._bad("motion without G0 or G1")
        if self.motion == 1 and self.feed <= 0:
            return self._bad("G1 without a feed rate")
        if "Z" in v:
            if "X" in v or "Y" in v:
                return self._bad("Z must move on its own")
            return self._move_z(v["Z"])
        self._move_xy(v)

    def _move_z(self, z: float) -> None:
        pen = self.p.pen
        if abs(z) > pen.z_limit:
            return self._bad(f"Z must be within +-{pen.z_limit:g} mm")
        feed = self.feed if self.motion == 1 else 8000.0
        self.report.seconds += abs(z - (self.z or 0.0)) / feed * 60.0
        self.z = z
        if pen.mechanism is PenMechanism.Z:
            self._set_pen(abs(z - pen.z_up) > 1e-6)

    def _move_xy(self, v: Dict[str, float]) -> None:
        if self.pen_down is None:
            return self._bad("XY motion before the pen was raised")
        if self.pos is None and not ("X" in v and "Y" in v):
            return self._bad("the first move must give both X and Y")
        px, py = self.pos or (0.0, 0.0)
        x, y = v.get("X", px), v.get("Y", py)
        if not self.envelope.contains(x, y):
            self._bad(f"outside the allowed area ({self.envelope})")
        if self.pen_down and self.motion == 0:
            self._bad("rapid move with the pen down")
        length = math.dist((px, py), (x, y)) if self.pos else 0.0
        feed = self.feed if self.motion == 1 else self.p.motion.max_feed
        self.report.seconds += self._move_seconds(length, feed)
        if self.pen_down:
            self.report.draw_mm += length
            self.ink[-1].points.append((x, y))
            self.ink[-1].last = self._n
            self._extend_bounds((x, y))
        else:
            self.report.travel_mm += length
        self.pos = (x, y)

    def _move_seconds(self, length: float, feed: float) -> float:
        """Straight move; only travel is long enough for acceleration to matter."""
        speed = feed / 60.0
        ramp = speed * speed / self.p.motion.max_accel
        if self.pen_down or length >= ramp:
            return length / speed + (0.0 if self.pen_down else speed / self.p.motion.max_accel)
        return 2.0 * math.sqrt(length / self.p.motion.max_accel)

    def _extend_bounds(self, p: Optional[Tuple[float, float]]) -> None:
        if p is None:
            return
        b = self.report.bounds
        self.report.bounds = (p + p if b is None else
                              (min(b[0], p[0]), min(b[1], p[1]), max(b[2], p[0]), max(b[3], p[1])))


def check_program(gcode: str, profile: MachineProfile, envelope: Envelope,
                  max_line: int = 100) -> ProgramReport:
    """Analyse a program; ``report.ok`` tells whether it may be sent."""
    return _Checker(profile, envelope, max_line).run(clean_lines(gcode))


def trace_program(gcode: str, profile: MachineProfile,
                  envelope: Envelope) -> List[InkStroke]:
    """What the program draws, in machine coordinates."""
    checker = _Checker(profile, envelope, 100)
    checker.run(clean_lines(gcode))
    return [s for s in checker.ink if s.points]


def pen_up_lines(gcode: str, profile: MachineProfile, envelope: Envelope) -> List[bool]:
    """After each line: is the pen up, with its dwell over?"""
    lines = clean_lines(gcode)
    checker = _Checker(profile, envelope, 100)
    checker.run(lines)
    settled = [not line.startswith("G4") for line in lines[1:]] + [True]
    return [up and done for up, done in zip(checker.up, settled)]


def require_safe(gcode: str, profile: MachineProfile, envelope: Envelope,
                 max_line: int = 100) -> ProgramReport:
    report = check_program(gcode, profile, envelope, max_line)
    if not report.ok:
        raise UnsafeProgramError(report)
    return report
