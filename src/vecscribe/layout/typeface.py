"""A stroke font normalised for note layout.

Fonts differ in units, baseline and letter size, and store no advance widths.  ``Typeface`` measures the font itself and serves glyphs with the
baseline at y = 0 (up is negative), x-height 1 and the ink starting at x = 0.
Missing symbols common in notes are substituted or drawn from built-in shapes.
"""

from __future__ import annotations

import math
import statistics
from dataclasses import dataclass
from typing import Dict, List, Optional, Sequence, Set, Tuple

from ..fonts.strokefont import StrokeFont

Point = Tuple[float, float]
Strokes = List[List[Point]]


# horizontal bands used to compare the sides of neighbouring letters, x-heights
_BAND_TOP, _BAND_HEIGHT, _BANDS = -2.4, 0.15, 24
MAX_KERN = 0.9          # with ink of both letters facing each other
LOOSE_KERN = 0.45       # when they only pass above or below one another


@dataclass(frozen=True)
class GlyphShape:
    strokes: Tuple[Tuple[Point, ...], ...]
    width: float
    left: Tuple[Optional[float], ...] = ()      # leftmost ink of each band, None if empty
    right: Tuple[Optional[float], ...] = ()


def kern(a: GlyphShape, b: GlyphShape) -> float:
    """How much closer b may stand to a than their bounding boxes suggest.

    A flag, a bar or a tail makes the box wider than the part that actually
    faces the neighbour ("Го", "об"), which leaves visible holes in words.
    """
    room = None
    for i, inner in enumerate(b.left):
        if inner is None:
            continue
        near = [r for r in a.right[max(0, i - 1):i + 2] if r is not None]
        if near:
            gap = a.width - max(near) + inner
            room = gap if room is None else min(room, gap)
    return LOOSE_KERN if room is None else min(max(0.0, room), MAX_KERN)


class TypefaceError(ValueError):
    pass


def _arc(cx: float, cy: float, rx: float, ry: float, a0: float, a1: float, n: int = 14) -> List[Point]:
    return [(cx + rx * math.cos(math.radians(a0 + (a1 - a0) * i / n)),
             cy + ry * math.sin(math.radians(a0 + (a1 - a0) * i / n))) for i in range(n + 1)]


def _wave(x0: float, x1: float, y: float, amp: float, periods: float, n: int = 16) -> List[Point]:
    return [(x0 + (x1 - x0) * i / n, y - amp * math.sin(2 * math.pi * periods * i / n))
            for i in range(n + 1)]


# x-height 1, baseline 0, up negative
_SYMBOLS: Dict[str, Strokes] = {
    "→": [[(0, -.5), (1.5, -.5)], [(1.15, -.8), (1.5, -.5), (1.15, -.2)]],
    "←": [[(1.5, -.5), (0, -.5)], [(.35, -.8), (0, -.5), (.35, -.2)]],
    "↔": [[(0, -.5), (1.6, -.5)], [(.35, -.8), (0, -.5), (.35, -.2)],
          [(1.25, -.8), (1.6, -.5), (1.25, -.2)]],
    "↑": [[(.3, 0), (.3, -1.4)], [(0, -1.05), (.3, -1.4), (.6, -1.05)]],
    "↓": [[(.3, -1.4), (.3, 0)], [(0, -.35), (.3, 0), (.6, -.35)]],
    "⇒": [[(0, -.65), (1.25, -.65)], [(0, -.35), (1.25, -.35)], [(1.0, -.9), (1.5, -.5), (1.0, -.1)]],
    "≤": [[(.9, -1.15), (.05, -.75), (.9, -.35)], [(.05, -.05), (.9, -.05)]],
    "≥": [[(0, -1.15), (.85, -.75), (0, -.35)], [(0, -.05), (.85, -.05)]],
    "≠": [[(0, -.7), (.9, -.7)], [(0, -.35), (.9, -.35)], [(.65, -1.0), (.25, -.05)]],
    "≈": [_wave(0, 1, -.7, .1, 1), _wave(0, 1, -.35, .1, 1)],
    "=": [[(0, -.7), (.9, -.7)], [(0, -.35), (.9, -.35)]],
    "+": [[(0, -.5), (.9, -.5)], [(.45, -.95), (.45, -.05)]],
    "<": [[(.85, -.95), (0, -.5), (.85, -.05)]],
    ">": [[(0, -.95), (.85, -.5), (0, -.05)]],
    "×": [[(0, -.85), (.7, -.15)], [(.7, -.85), (0, -.15)]],
    "÷": [[(0, -.5), (.9, -.5)], [(.42, -.87), (.48, -.87)], [(.42, -.13), (.48, -.13)]],
    "±": [[(0, -.65), (.9, -.65)], [(.45, -1.05), (.45, -.25)], [(0, 0), (.9, 0)]],
    "·": [[(0, -.5), (.06, -.5)]],
    "•": [_arc(.16, -.5, .16, .16, 0, 360, 10)],
    "√": [[(0, -.6), (.18, -.75), (.5, 0), (.95, -1.65), (1.5, -1.65)]],
    "°": [_arc(.2, -1.35, .2, .2, 0, 360, 10)],
    "∞": [[(.6 + .6 * math.sin(a), -.45 - .3 * math.sin(2 * a))
           for a in (i * 2 * math.pi / 28 for i in range(29))]],
    "∑": [[(1.05, -1.5), (0, -1.5), (.6, -.75), (0, .05), (1.05, .05)]],
    "∫": [[(.75, -1.6), (.6, -1.75), (.45, -1.55), (.35, .1), (.2, .35), (0, .25)]],
    "∈": [_arc(.5, -.5, .5, .45, -70, -290), [(0, -.5), (.65, -.5)]],
    "∅": [_arc(.45, -.5, .42, .5, 0, 360, 18), [(.85, -1.1), (.05, .1)]],
    "∀": [[(0, -1.4), (.5, 0), (1, -1.4)], [(.2, -.85), (.8, -.85)]],
    "∃": [[(0, -1.4), (.75, -1.4), (.75, 0), (0, 0)], [(.1, -.7), (.75, -.7)]],
    "∂": [_arc(.42, -.4, .4, .4, -20, -380) + [(.7, -1.1), (.45, -1.45), (.15, -1.3)]],
    "∆": [[(0, 0), (.6, -1.4), (1.2, 0), (0, 0)]],
    "Ω": [[(0, 0), (.4, 0), (.15, -.5)] + _arc(.62, -.85, .52, .6, 145, 395) + [(.84, 0), (1.24, 0)]],
    "Σ": [[(1.0, -1.4), (0, -1.4), (.55, -.7), (0, 0), (1.0, 0)]],
    "α": [[(1.0, -1.0), (.6, -.25)] + _arc(.4, -.48, .38, .48, 30, 330) + [(.85, 0), (1.0, -.05)]],
    "β": [[(0, .5), (.1, -1.1)] + _arc(.42, -1.1, .32, .4, 180, 370) + [(.35, -.75)]
          + _arc(.45, -.36, .36, .38, -80, 130)],
    "γ": [[(0, -.8), (.15, -1.0), (.4, -.1), (.3, .45), (.2, .2), (.8, -1.0)]],
    "δ": [[(.75, -1.35), (.4, -1.45), (.2, -1.2), (.6, -.8)] + _arc(.4, -.42, .38, .42, -55, 305)],
    "ε": [_arc(.42, -.74, .32, .24, -40, -250, 8) + _arc(.42, -.24, .38, .24, -120, -330, 8)],
    "θ": [_arc(.38, -.75, .36, .75, 0, 360, 18), [(.04, -.75), (.72, -.75)]],
    "λ": [[(0, -1.4), (.2, -1.35), (.85, 0)], [(.42, -.85), (0, 0)]],
    "μ": [[(0, .5), (.15, -1.0), (.1, -.2), (.3, 0), (.55, -.15), (.75, -1.0)], [(.68, -.4), (.75, 0), (.9, -.1)]],
    "π": [[(0, -.8), (.15, -.95), (1.15, -.95)], [(.4, -.95), (.25, 0)], [(.85, -.95), (.8, -.15), (1.0, 0)]],
    "ρ": [[(0, .5), (.1, -.5)] + _arc(.48, -.5, .38, .48, 180, 500)],
    "σ": [[(1.0, -.95), (.45, -.95)] + _arc(.42, -.47, .4, .47, -90, -450)],
    "τ": [[(0, -.8), (.15, -.95), (.85, -.95)], [(.45, -.95), (.4, -.15), (.6, 0)]],
    "φ": [_arc(.5, -.5, .48, .48, 0, 360, 18), [(.6, -1.4), (.4, .45)]],
    "ω": [[(.15, -.95), (0, -.45), (.2, 0), (.5, -.25), (.55, -.6), (.5, -.25), (.8, 0), (1.05, -.4), (.95, -.95)]],
    "—": [[(0, -.5), (1.6, -.5)]],
    "–": [[(0, -.5), (1.1, -.5)]],
    "-": [[(0, -.5), (.6, -.5)]],
    "_": [[(0, .15), (1.0, .15)]],
    "|": [[(0, -1.6), (0, .3)]],
    "~": [_wave(0, 1, -.5, .12, 1)],
    "/": [[(0, .2), (.7, -1.6)]],
    "\\": [[(0, -1.6), (.7, .2)]],
    "*": [[(.25, -1.5), (.25, -.9)], [(0, -1.35), (.5, -1.05)], [(.5, -1.35), (0, -1.05)]],
    "[": [[(.35, -1.6), (0, -1.6), (0, .3), (.35, .3)]],
    "]": [[(0, -1.6), (.35, -1.6), (.35, .3), (0, .3)]],
    "{": [[(.4, -1.6), (.2, -1.45), (.2, -.8), (0, -.65), (.2, -.5), (.2, .15), (.4, .3)]],
    "}": [[(0, -1.6), (.2, -1.45), (.2, -.8), (.4, -.65), (.2, -.5), (.2, .15), (0, .3)]],
    "«": [[(.35, -.85), (0, -.5), (.35, -.15)], [(.75, -.85), (.4, -.5), (.75, -.15)]],
    "»": [[(0, -.85), (.35, -.5), (0, -.15)], [(.4, -.85), (.75, -.5), (.4, -.15)]],
    "₽": [[(.2, 0), (.2, -1.45), (.65, -1.45)] + _arc(.65, -1.08, .37, .37, -90, 90) + [(0, -.71)], [(0, -.36), (.75, -.36)]],
    "€": [_arc(.65, -.72, .55, .72, -50, -310), [(0, -.88), (.8, -.88)], [(0, -.58), (.75, -.58)]],
    "£": [[(.95, -1.2)] + _arc(.6, -1.15, .3, .3, -20, -180) + [(.35, -.2), (.1, 0), (.95, 0)], [(.1, -.7), (.75, -.7)]],
    "¥": [[(0, -1.45), (.5, -.75), (1.0, -1.45)], [(.5, -.75), (.5, 0)], [(.1, -.6), (.9, -.6)], [(.1, -.32), (.9, -.32)]],
    # technical lettering
    "⌀": [_arc(.55, -.7, .5, .5, 0, 360, 24), [(0, .05), (1.1, -1.45)]],
    "□": [[(0, 0), (1.2, 0), (1.2, -1.2), (0, -1.2), (0, 0)]],
    "▽": [[(0, -1.2), (1.4, -1.2), (.7, 0), (0, -1.2)]],
    "∠": [[(1.2, 0), (0, 0), (1.0, -1.2)]],
    "⊥": [[(0, 0), (1.3, 0)], [(.65, 0), (.65, -1.4)]],
    "∥": [[(0, 0), (.4, -1.4)], [(.45, 0), (.85, -1.4)]],
    "◎": [_arc(.6, -.7, .6, .6, 0, 360, 24), _arc(.6, -.7, .3, .3, 0, 360, 16)],
    "⌖": [_arc(.7, -.7, .45, .45, 0, 360, 20), [(0, -.7), (1.4, -.7)], [(.7, 0), (.7, -1.4)]],
    "⌒": [_arc(.7, -.3, .7, .7, 180, 360)],
    "⌓": [_arc(.7, -.3, .7, .7, 180, 360) + [(0, -.3)]],
    "↧": [[(0, -1.4), (.8, -1.4)], [(.4, -1.4), (.4, 0)], [(.1, -.4), (.4, 0), (.7, -.4)]],
    "⌴": [[(0, -1.0), (0, 0), (1.3, 0), (1.3, -1.0)]],
    "⌵": [[(0, -1.1), (.65, 0), (1.3, -1.1)]],
    "☐": [[(0, 0), (1.1, 0), (1.1, -1.1), (0, -1.1), (0, 0)]],
    "☑": [[(0, 0), (1.1, 0), (1.1, -1.1), (0, -1.1), (0, 0)], [(.2, -.6), (.5, -.2), (1.3, -1.4)]],
}

# tried in order when the font has no glyph of its own
_ALIASES: Dict[str, str] = {
    "ё": "е", "Ё": "Е", "−": "-", "‐": "-", "‑": "-", "―": "—", "“": "\"", "”": "\"", "„": "\"",
    "‟": "\"", "‘": "'", "’": "'", "`": "'", "′": "'", "″": "\"", "Δ": "∆", "µ": "μ", "⋅": "·",
    "∙": "·", "◦": "•", "▪": "•", "●": "•", "∗": "*", "⟶": "→", "➔": "→", "⩽": "≤", "⩾": "≥",
    "Ø": "⌀", "ø": "⌀", "⟂": "⊥", "‖": "∥", "◻": "□", "ϕ": "φ", "ϵ": "ε", "ı": "i", "і": "i", "І": "I",
}

EXPANSIONS: Dict[str, str] = {
    "…": "...", "½": "1/2", "¼": "1/4", "¾": "3/4", "⅓": "1/3", "⅔": "2/3", "\t": "    ",
    "­": "", "​": "", "﻿": "", "⁠": "", "ﬁ": "fi", "ﬂ": "fl",
}

SUPERSCRIPTS = {c: d for c, d in zip("⁰¹²³⁴⁵⁶⁷⁸⁹⁺⁻⁼⁽⁾ⁿ", "0123456789+-=()n")}
SUBSCRIPTS = {c: d for c, d in zip("₀₁₂₃₄₅₆₇₈₉₊₋₌₍₎", "0123456789+-=()")}

_X_HEIGHT_LETTERS = "аеинопстмхкшгя" "aceimnorsuvwxz"


class Typeface:
    """One or more fonts; the first one that has the character wins."""

    def __init__(self, fonts: Sequence[StrokeFont]) -> None:
        if not fonts:
            raise TypefaceError("no fonts")
        self._fonts = [(f, *_metrics(f)) for f in fonts]
        self._cache: Dict[str, Optional[GlyphShape]] = {}
        self.missing: Set[str] = set()

    def glyph(self, ch: str) -> Optional[GlyphShape]:
        if ch not in self._cache:
            self._cache[ch] = self._find(ch)
            if self._cache[ch] is None:
                self.missing.add(ch)
        return self._cache[ch]

    def _find(self, ch: str) -> Optional[GlyphShape]:
        for candidate in (ch, _ALIASES.get(ch)):
            if candidate is None:
                continue
            for font, baseline, unit in self._fonts:
                shape = _shape([[(x / unit, (y - baseline) / unit) for x, y in s]
                                for s in font.strokes(candidate)])
                if shape:
                    return shape
            if candidate in _SYMBOLS:
                return _shape(_SYMBOLS[candidate])
        return None


def _shape(strokes: Strokes) -> Optional[GlyphShape]:
    strokes = [s for s in strokes if s]
    if not strokes:
        return None
    left = min(x for s in strokes for x, _ in s)
    right = max(x for s in strokes for x, _ in s)
    moved = tuple(tuple((x - left, y) for x, y in s) for s in strokes)
    return GlyphShape(moved, right - left, *_sides(moved))


def _sides(strokes) -> Tuple[Tuple[Optional[float], ...], Tuple[Optional[float], ...]]:
    lefts: List[Optional[float]] = [None] * _BANDS
    rights: List[Optional[float]] = [None] * _BANDS
    for s in strokes:
        for (x0, y0), (x1, y1) in zip(s, s[1:] or s[:1]):
            n = max(1, math.ceil(abs(y1 - y0) / (_BAND_HEIGHT / 2)))
            for k in range(n + 1):
                x, y = x0 + (x1 - x0) * k / n, y0 + (y1 - y0) * k / n
                i = min(max(int((y - _BAND_TOP) / _BAND_HEIGHT), 0), _BANDS - 1)
                lefts[i] = x if lefts[i] is None else min(lefts[i], x)
                rights[i] = x if rights[i] is None else max(rights[i], x)
    return tuple(lefts), tuple(rights)


def _metrics(font: StrokeFont) -> Tuple[float, float]:
    """(baseline y, x-height) in font units, measured from plain small letters."""
    tops, bottoms = [], []
    for ch in _X_HEIGHT_LETTERS:
        ys = [y for s in font.strokes(ch) for _, y in s]
        if ys:
            tops.append(min(ys))
            bottoms.append(max(ys))
    if len(tops) < 3:
        raise TypefaceError("the font has no Cyrillic or Latin small letters")
    baseline = statistics.median(bottoms)
    unit = baseline - statistics.median(tops)
    if unit <= 0:
        raise TypefaceError("cannot measure the font's letters")
    return baseline, unit
