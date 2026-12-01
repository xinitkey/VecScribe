"""G-code for a Grbl pen plotter.

Lines are kept short (modal G1, 0.01 mm) because every byte has to fit the
controller's 127-byte receive buffer and may cross a slow link.
"""

from __future__ import annotations

from typing import List, Sequence, Tuple

from ..profile import MachineProfile
from .pen import fmt, pen_move, safe_finish

Point = Tuple[float, float]

PROLOGUE = ("G21", "G90", "G94", "G17", "G54")


class ProgramBuilder:
    """Turns machine-space strokes into a complete, self-contained program."""

    def __init__(self, profile: MachineProfile) -> None:
        self._profile = profile
        self._lines: List[str] = []
        self._drawing = False   # G1 with the drawing feed is modal right now

    def build(self, strokes: Sequence[Sequence[Point]]) -> str:
        self._lines = list(PROLOGUE)
        self._pen(down=False)
        for stroke in strokes:
            if stroke:
                self._stroke(stroke)
        self._lines.extend(safe_finish(self._profile.pen, self._profile.go_home))
        return "\n".join(self._lines) + "\n"

    def _stroke(self, stroke: Sequence[Point]) -> None:
        self._travel(stroke[0])
        self._pen(down=True)
        last = self._words(stroke[0])
        for p in stroke[1:]:
            words = self._words(p)
            if words != last:          # shorter than the output resolution
                self._draw(words)
                last = words
        self._pen(down=False)

    @staticmethod
    def _words(p: Point) -> str:
        return f"X{fmt(p[0])}Y{fmt(p[1])}"

    def _travel(self, p: Point) -> None:
        motion = self._profile.motion
        if motion.travel_feed >= motion.max_feed:
            self._lines.append("G0" + self._words(p))
        else:  # G0 always runs at $110/$111; a slower travel needs G1 and a feed
            self._lines.append(f"G1{self._words(p)}F{motion.travel_feed:.0f}")
        self._drawing = False

    def _draw(self, words: str) -> None:
        if self._drawing:
            self._lines.append(words)
        else:
            self._lines.append(f"G1{words}F{self._profile.motion.draw_feed:.0f}")
            self._drawing = True

    def _pen(self, down: bool) -> None:
        self._lines.extend(pen_move(self._profile.pen, down))
        self._drawing = False


def build_program(strokes: Sequence[Sequence[Point]], profile: MachineProfile) -> str:
    return ProgramBuilder(profile).build(strokes)
