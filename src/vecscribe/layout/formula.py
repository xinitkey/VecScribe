"""A formula -> strokes: fraction bars, roots with a roof, limits, matrices.

Everything is measured in heights of a small letter, with the baseline at y = 0
and up negative.  Letters tremble and lean like those of the text, the bars and
brackets stay straight.
"""

from __future__ import annotations

import math
import random
from dataclasses import dataclass, field
from typing import List, Optional, Sequence, Tuple

from ..document.formula import Arrow, Big, Fence, Frac, Gap, Grid, Lost, Mark, Node, Root, Row, Script, Stack, Sym
from .hand import bend
from .typeface import EXPANSIONS, SUBSCRIPTS, SUPERSCRIPTS, Typeface, kern

Point = Tuple[float, float]
Strokes = List[List[Point]]

AXIS = 0.5              # bars and big signs are centred here
SMALL = 0.62            # scripts and limits
LEAST = 0.45            # nothing is written smaller
INLINE = 0.8            # a fraction in a line of text
_SPACE = {"rel": 0.45, "bin": 0.32}
_NEEDS_LEFT = {"", "rel", "bin", "open", "punct", "func", "big"}      # what a sign of "+" cannot join to


@dataclass
class Box:
    width: float = 0.0
    up: float = 0.0                     # above the baseline
    down: float = 0.0                   # below it
    marks: List[Strokes] = field(default_factory=list)      # one for every letter and line
    kind: str = "ord"                   # what stands at its sides: see _gap

    def put(self, other: "Box", dx: float, dy: float = 0.0) -> None:
        """Add another one at dx, with its baseline at dy."""
        self.marks += [[[(x + dx, y + dy) for x, y in s] for s in mark] for mark in other.marks]
        self.width = max(self.width, dx + other.width)
        self.up, self.down = max(self.up, other.up - dy), max(self.down, other.down + dy)

    def line(self, points: Sequence[Point]) -> None:
        self.marks.append([list(points)])
        self.up = max(self.up, -min(y for _, y in points))
        self.down = max(self.down, max(y for _, y in points))

    def scaled(self, k: float) -> "Box":
        return Box(self.width * k, self.up * k, self.down * k,
                   [[[(x * k, y * k) for x, y in s] for s in mark] for mark in self.marks], self.kind)


class FormulaWriter:
    def __init__(self, face: Typeface, rnd: random.Random, letter_gap: float, jitter: float, lean: float,
                 word_gap: float = 0.8, variety: float = 0.0) -> None:
        """lean: the tangent of the slant."""
        self.face, self.rnd = face, rnd
        self.letter_gap, self.word_gap = letter_gap, word_gap
        self.jitter, self.lean, self.variety = jitter, lean, variety

    def pieces(self, tree: Row, display: bool, room: float = math.inf) -> List[Box]:
        """The formula, cut where a line may end: after a relation or an operation."""
        size = 1.0
        boxes = self._cut(tree.items, size, display)
        if any(b.width > room for b in boxes):          # open the brackets
            boxes = self._cut(_opened(tree.items), size, display)
        return [b if b.width <= room else b.scaled(room / b.width) for b in boxes]

    def _cut(self, items: Sequence[Node], size: float, display: bool) -> List[Box]:
        boxes = self._classes([self._node(i, size, display) for i in items])
        out: List[Box] = []
        current = Box()
        before: Optional[Box] = None
        for i, box in enumerate(boxes):
            current.put(box, current.width + (self._gap(before, box, size) if before else 0.0))
            after = boxes[i + 1] if i + 1 < len(boxes) else None
            before = box
            if after and box.kind in ("rel", "bin", "punct"):
                current.width += self._gap(box, after, size)
                out.append(current)
                current, before = Box(), None
        return out + [current] if current.marks or current.width else out

    # -- rows --------------------------------------------------------------------------- #
    def _row(self, items: Sequence[Node], size: float, display: bool) -> Box:
        out = Box()
        before: Optional[Box] = None
        for box in self._classes([self._node(i, size, display) for i in items]):
            out.put(box, out.width + (self._gap(before, box, size) if before else 0.0))
            before = box
        return out

    @staticmethod
    def _classes(boxes: List[Box]) -> List[Box]:
        """A minus at the beginning or after another sign belongs to what follows."""
        before = ""
        for box in boxes:
            if box.kind == "bin" and before in _NEEDS_LEFT:
                box.kind = "ord"
            if box.kind != "gap":
                before = box.kind
        return boxes

    def _gap(self, a: Box, b: Box, size: float) -> float:
        if "gap" in (a.kind, b.kind):
            return 0.0
        near = 0.6 * self.letter_gap * size
        tight = size < 0.75
        if "open" == a.kind or "close" == b.kind or b.kind == "punct":
            return near
        if a.kind == "punct":
            return near + 0.35 * size
        if a.kind == "rel" and b.kind == "rel":
            return near
        space = max(_SPACE.get(a.kind, 0.0), _SPACE.get(b.kind, 0.0))
        if space:
            return near + (0.25 if tight else 1.0) * space * size
        if a.kind in ("func", "big") or b.kind in ("func", "big"):
            return near + (0.0 if b.kind in ("open", "fence") else 0.3 * size)
        if "inner" in (a.kind, b.kind):
            return near + 0.12 * size
        return near

    # -- nodes --------------------------------------------------------------------------- #
    def _node(self, node: Optional[Node], size: float, display: bool) -> Box:
        size = max(size, LEAST)
        if isinstance(node, Row):
            return self._row(node.items, size, display)
        if isinstance(node, Sym):
            return self._sym(node, size)
        if isinstance(node, Frac):
            return self._frac(node, size, display)
        if isinstance(node, Script):
            base = self._node(node.base, size, display)
            return self._scripts(base, node.sub, node.sup, size)
        if isinstance(node, Root):
            return self._root(node, size, display)
        if isinstance(node, Big):
            return self._big(node, size, display)
        if isinstance(node, Stack):
            base = self._node(node.base, size, display)
            return self._stacked(base, node.below, node.above, size)
        if isinstance(node, Arrow):
            return self._arrow(node, size)
        if isinstance(node, Fence):
            return self._fence(node, size, display)
        if isinstance(node, Grid):
            return self._grid(node, size, display)
        if isinstance(node, Mark):
            return self._mark(node, size, display)
        if isinstance(node, Gap):
            return Box(width=node.width * size, kind="gap")
        if isinstance(node, Lost):
            self.face.missing.add(node.name)
        return Box()

    def _sym(self, node: Sym, size: float) -> Box:
        out = Box(kind=node.kind if node.kind in ("rel", "bin", "punct", "open", "close", "func") else "ord")
        before = None
        for ch in "".join(EXPANSIONS.get(c, c) for c in node.text):
            if ch in SUPERSCRIPTS or ch in SUBSCRIPTS:
                small = SUPERSCRIPTS.get(ch) or SUBSCRIPTS[ch]
                out.put(self._letter(small, SMALL * size), out.width + 0.1 * size, (-0.75 if ch in SUPERSCRIPTS else 0.35) * size)
                before = None
                continue
            if ch.isspace():
                out.width += 0.8 * self.word_gap * size
                before = None
                continue
            shape = self.face.glyph(ch)
            if not shape:
                continue
            gap = (self.letter_gap - kern(before, shape)) * size if before else 0.0
            out.put(self._letter(ch, size), max(0.0, out.width + gap))
            before = shape
        return out

    def _letter(self, ch: str, size: float) -> Box:
        shape = self.face.glyph(ch)
        if not shape:
            return Box()
        j = self.jitter * (1.0 if size > 0.75 else 0.6)
        k = size * (1 + self.rnd.uniform(-0.03, 0.03) * j)
        angle = math.radians(self.rnd.uniform(-1.5, 1.5) * j)
        dy = self.rnd.uniform(-0.03, 0.03) * j * size
        cos_a, sin_a = math.cos(angle), math.sin(angle)
        mark = []
        bent = bend(self.rnd, shape.width, self.variety * (0.7 if ch.isalnum() and size > 0.5 else 0.2))
        for stroke in shape.strokes:
            moved = [((x - y * self.lean) * k, y * k) for x, y in (bent(*p) for p in stroke)]
            mark.append([(x * cos_a - y * sin_a, dy + x * sin_a + y * cos_a) for x, y in moved])
        ys = [y for s in shape.strokes for _, y in s]
        return Box(shape.width * size, max(-min(ys), 0.0) * size, max(max(ys), 0.0) * size, [mark])

    def _frac(self, node: Frac, size: float, display: bool) -> Box:
        large = display if node.display is None else node.display
        inner = size if large else size * INLINE
        top, bottom = self._node(node.top, inner, False), self._node(node.bottom, inner, False)
        width = max(top.width, bottom.width) + (0.4 if node.bar else 0.0) * size
        gap = (0.28 if node.bar else 0.15) * size
        out = Box(kind="inner")
        out.put(top, (width - top.width) / 2, -(AXIS * size + gap + top.down))
        out.put(bottom, (width - bottom.width) / 2, -AXIS * size + gap + max(bottom.up, size * 0.6))
        if node.bar:
            out.line([(0.0, -AXIS * size), (width, -AXIS * size)])
        out.width = width
        return out

    def _scripts(self, base: Box, sub: Optional[Node], sup: Optional[Node], size: float) -> Box:
        small = max(SMALL * size, LEAST)
        x = base.width + (0.14 if base.width else 0.0) * size
        out = Box(kind=base.kind)
        out.put(base, 0.0)
        lower = self._node(sub, small, False) if sub else None
        upper = self._node(sup, small, False) if sup else None
        raise_by = max(0.75 * size, base.up - 0.75 * small)
        drop = max(0.35 * size, base.down - 0.2 * small)
        if upper:
            raise_by = max(raise_by, upper.down + 0.3 * size)
        if lower and upper:
            drop += max(0.0, 0.18 * size - ((drop - lower.up) - (upper.down - raise_by)))
        if upper:
            out.put(upper, x + self.lean * raise_by, -raise_by)
        if lower:
            out.put(lower, x, drop)
        return out

    def _root(self, node: Root, size: float, display: bool) -> Box:
        body = self._node(node.body, size, display)
        top = max(body.up, size) + 0.3 * size
        bottom = max(body.down, 0.05 * size)
        out = Box(kind="inner")
        x = 0.0
        if node.degree:
            degree = self._node(node.degree, max(0.5 * size, LEAST), False)
            out.put(degree, 0.0, -0.75 * size - degree.down)
            x = max(0.0, degree.width - 0.3 * size)
        rise = 0.25 * size + 0.12 * (top + bottom)
        left = x + 0.4 * size + rise
        right = left + 0.15 * size + max(body.width, 0.5 * size) + 0.15 * size
        out.line([(x, -0.5 * size), (x + 0.16 * size, -0.62 * size), (x + 0.4 * size, bottom), (left, -top), (right, -top)])
        out.put(body, left + 0.15 * size)
        out.width = right
        return out

    def _big(self, node: Big, size: float, display: bool) -> Box:
        sign = self._letter(node.sign, size * (1.6 if display else 1.15))
        middle = (sign.down - sign.up) / 2 + AXIS * size
        base = Box(kind="big")
        base.put(sign, 0.0, -middle)
        integral = node.sign in "∫∬∭∮"
        limits = node.limits if node.limits is not None else display and not integral
        if limits:
            out = self._stacked(base, node.sub, node.sup, size)
        else:
            out = self._scripts(base, node.sub, node.sup, size)
        out.kind = "big"
        return out

    def _stacked(self, base: Box, below: Optional[Node], above: Optional[Node], size: float) -> Box:
        small = max(SMALL * size, LEAST)
        return self._piled(base, self._node(below, small, False) if below else None,
                           self._node(above, small, False) if above else None, size)

    @staticmethod
    def _piled(base: Box, below: Optional[Box], above: Optional[Box], size: float) -> Box:
        under, over = below or Box(), above or Box()
        width = max(base.width, under.width, over.width)
        out = Box(kind=base.kind)
        out.put(base, (width - base.width) / 2)
        if below:
            out.put(under, (width - under.width) / 2, base.down + 0.25 * size + under.up)
        if above:
            out.put(over, (width - over.width) / 2, -(base.up + 0.25 * size + over.down))
        out.width = width
        return out

    def _arrow(self, node: Arrow, size: float) -> Box:
        small = max(SMALL * size, LEAST)
        under = self._node(node.below, small, False) if node.below else None
        over = self._node(node.above, small, False) if node.above else None
        width = max([1.5 * size, *(b.width + 0.8 * size for b in (under, over) if b)])
        y, head = -AXIS * size, 0.3 * size
        out = Box(kind="rel", width=width)
        for dy in (-0.13 * size, 0.13 * size) if node.sign in "⇒⇄⇔" else (0.0,):
            out.line([(0.0, y + dy), (width, y + dy)])
        if node.sign in "→⇒⇄↔⇔":
            out.line([(width - head, y - head), (width, y), (width - head, y + head)])
        if node.sign in "←⇄↔⇔":
            out.line([(head, y - head), (0.0, y), (head, y + head)])
        return self._piled(out, under, over, size)

    def _fence(self, node: Fence, size: float, display: bool) -> Box:
        body = self._node(node.body, size, display)
        half = max(body.up - AXIS * size, body.down + AXIS * size) + 0.08 * size
        out = Box(kind="fence")
        x = 0.0
        if node.left:
            left = self._bracket(node.left, half, size)
            out.put(left, 0.0)
            x = left.width + 0.18 * size
        out.put(body, x)
        x += body.width
        if node.right:
            out.put(self._bracket(node.right, half, size), x + 0.18 * size)
        out.width = max(out.width, x)
        return out

    def _bracket(self, sign: str, half: float, size: float) -> Box:
        """Centred on the axis; of the font's own size unless something high is inside."""
        if half < 1.25 * size and self.face.glyph(sign):
            return self._letter(sign, size)
        y, h = -AXIS * size, half
        w = min(0.22 * size + 0.1 * h, 0.7 * size)
        out = Box()
        arc = [(w * (1 - math.sin(math.pi * k / 12)), y - h + 2 * h * k / 12) for k in range(13)]
        shapes = {
            "(": [arc], ")": [[(w - x, p) for x, p in arc]],
            "[": [[(w, y - h), (0, y - h), (0, y + h), (w, y + h)]], "]": [[(0, y - h), (w, y - h), (w, y + h), (0, y + h)]],
            "⌊": [[(0, y - h), (0, y + h), (w, y + h)]], "⌋": [[(w, y - h), (w, y + h), (0, y + h)]],
            "⌈": [[(w, y - h), (0, y - h), (0, y + h)]], "⌉": [[(0, y - h), (w, y - h), (w, y + h)]],
            "⟨": [[(w, y - h), (0, y), (w, y + h)]], "⟩": [[(0, y - h), (w, y), (0, y + h)]],
            "|": [[(0, y - h), (0, y + h)]], "‖": [[(0, y - h), (0, y + h)], [(0.3 * size, y - h), (0.3 * size, y + h)]],
            "/": [[(0, y + h), (w, y - h)]], "\\": [[(0, y - h), (w, y + h)]],
            "{": [_brace(h, w, y)], "}": [[(w - x, p) for x, p in _brace(h, w, y)]],
            "↑": [[(w / 2, y + h), (w / 2, y - h)]], "↓": [[(w / 2, y - h), (w / 2, y + h)]],
        }
        if sign not in shapes:
            return self._letter(sign, size)
        for points in shapes[sign]:
            out.line(points)
        out.width = max(x for s in shapes[sign] for x, _ in s)
        return out

    def _grid(self, node: Grid, size: float, display: bool) -> Box:
        cells = [[self._node(c, size, display and "r" in node.align) for c in r] for r in node.rows]
        count = len(cells[0]) if cells else 0
        widths = [max(r[c].width for r in cells) for c in range(count)]
        aligned = "r" in node.align and "l" in node.align
        gaps = [(0.45 if aligned and c % 2 == 0 else 1.2) * size for c in range(count)]
        out = Box(kind="inner")
        y = 0.0
        for n, r in enumerate(cells):
            up, down = max([0.9 * size, *(b.up for b in r)]), max([0.25 * size, *(b.down for b in r)])
            y += up if n else 0.0
            x = 0.0
            for c, box in enumerate(r):
                slack = widths[c] - box.width
                how = node.align[c % len(node.align)]
                out.put(box, x + {"r": slack, "c": slack / 2}.get(how, 0.0), y)
                x += widths[c] + gaps[c]
            y += down + 0.5 * size
        out.width = sum(widths) + sum(gaps[:-1])
        middle = Box(kind="inner")
        middle.put(out, 0.0, (out.up - out.down) / 2 - AXIS * size)     # its middle on the axis
        return middle

    def _mark(self, node: Mark, size: float, display: bool) -> Box:
        body = self._node(node.body, size, display)
        out = Box(kind=body.kind if node.kind != "box" else "inner")
        out.put(body, 0.0)
        w, y, lean = max(body.width, 0.5 * size), -(body.up + 0.28 * size), self.lean * body.up
        mid = w / 2 + lean
        if node.kind == "vec":
            head = 0.2 * size
            w = max(w, 0.8 * size)
            out.line([(lean, y), (w + lean, y)])
            out.line([(w + lean - head, y - head), (w + lean, y), (w + lean - head, y + head)])
        elif node.kind == "bar":
            out.line([(lean, y), (w + lean, y)])
        elif node.kind == "under":
            out.line([(0.0, body.down + 0.25 * size), (w, body.down + 0.25 * size)])
        elif node.kind == "hat":
            reach = min(w / 2, 0.45 * size)
            out.line([(mid - reach, y + 0.05 * size), (mid, y - 0.2 * size), (mid + reach, y + 0.05 * size)])
        elif node.kind == "tilde":
            reach = min(w / 2, 0.5 * size)
            out.line([(mid + reach * (k / 6 - 1), y - 0.1 * size * math.sin(math.pi * k / 6)) for k in range(13)])
        elif node.kind in ("dot", "ddot"):
            for dx in (-0.2, 0.2) if node.kind == "ddot" else (0.0,):
                out.line([(mid + dx * size - 0.03, y), (mid + dx * size + 0.03, y)])
        elif node.kind in ("overbrace", "underbrace"):
            high = 0.35 * size
            turned = [(x, p) for p, x in _brace(w / 2, high, w / 2)]
            if node.kind == "overbrace":
                out.line([(x, p - body.up - 0.2 * size - high) for x, p in turned])
            else:
                out.line([(x, body.down + 0.2 * size + high - p) for x, p in turned])
        elif node.kind == "box":
            pad = 0.3 * size
            boxed = Box(kind="inner")
            boxed.put(body, pad)
            right, top, low = w + 2 * pad, -(body.up + pad), body.down + pad
            boxed.line([(0.0, low), (0.0, top), (right, top), (right, low), (0.0, low)])
            boxed.width = right
            return boxed
        elif node.kind == "cancel":
            out.line([(-0.05 * size, body.down + 0.1 * size), (w + lean, -body.up - 0.05 * size)])
        out.width = max(body.width, w if node.kind == "vec" else 0.0)
        return out


def _brace(half: float, w: float, y: float) -> List[Point]:
    """A "{" of the given half height around y, its point at x = 0."""
    out = []
    for k in range(25):
        t = k / 24 * 2 - 1                      # -1 top, 0 the point, 1 bottom
        a = abs(t)
        if a < 0.2:
            x = 0.5 * w * math.sin(a / 0.2 * math.pi / 2)
        elif a > 0.8:
            x = 0.5 * w + 0.5 * w * (1 - math.cos((a - 0.8) / 0.2 * math.pi / 2))
        else:
            x = 0.5 * w
        out.append((x, y + half * t))
    return out


def _opened(items: Sequence[Node]) -> List[Node]:
    out: List[Node] = []
    for item in items:
        if isinstance(item, Fence) and isinstance(item.body, Row) and len(item.body.items) > 1:
            out += [Sym(item.left, "open"), *_opened(item.body.items), Sym(item.right, "close")]
        elif isinstance(item, Row):
            out += _opened(item.items)
        else:
            out.append(item)
    return [i for i in out if not (isinstance(i, Sym) and not i.text)]
