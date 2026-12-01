"""Tables on a sheet: columns as wide as they need, rows on the printed grid.

A table that is too wide gets smaller letters first, then broken words.  Rows go
on to the next sheet with the header above them; a row higher than a sheet is
continued on the next one.
"""

from __future__ import annotations

import math
from dataclasses import replace
from typing import TYPE_CHECKING, Dict, Iterable, List, Optional, Sequence, Tuple

from ..document.model import Align, Block, Cell, Span

if TYPE_CHECKING:
    from .notebook import NotebookLayout, Word

SCALES = (1.0, 0.92, 0.85, 0.78, 0.72, 0.66, 0.6)
PAD = 0.6               # x-heights on both sides of a cell
BASELINE = 0.72         # of a line's height
LEAST_COLUMN = 8.0      # mm, the narrowest a table is stretched to
TALL = 2.8              # x-heights a line needs, from "Й" to "р"
Line = List["Word"]


class TableLayout:
    def __init__(self, note: "NotebookLayout", block: Block) -> None:
        self.note = note
        self.rows: List[List[Optional[Cell]]] = [[c and replace(c) for c in row] for row in block.rows]
        self.header = block.header
        self.align = block.align
        self.count = len(self.rows[0])
        self.scale, self.widths = self._fit(block.widths)
        self.pad = PAD * note._xh * self.scale
        self.step = self._step()
        self._measure()
        self._undo_tall_merges()
        # merged cells may reach out of the header
        self.header = next((b for a, b in self._bands() if a < self.header <= b), self.header)

    # -- columns ----------------------------------------------------------------- #
    def _words(self, cell: Cell, scale: float) -> List[List["Word"]]:
        """The words of every line the author wrote."""
        parts: List[List[Span]] = [[]]
        for span in cell.spans:
            for n, text in enumerate([span.text] if span.math else span.text.split("\n")):
                if n:
                    parts.append([])
                if text:
                    parts[-1].append(span if span.math else span.styled(text=text))
        return [self.note._words(p, scale) for p in parts]

    def _fit(self, asked: Sequence[Optional[float]]) -> Tuple[float, List[float]]:
        room = self.note._right() - self.note._left()
        fixed = [w if w else None for w in asked]
        total = sum(w for w in fixed if w)
        free = fixed.count(None) * 4 * self.note._xh
        if total and total + free > room:       # more than there is: in proportion
            fixed = [w and w * max(room - free, 0.3 * room) / total for w in fixed]
        for scale in SCALES:
            natural, least = self._needs(scale)
            kept = [f if f else n for f, n in zip(fixed, least)]
            fits = sum(kept) <= room + 1e-6 and all(not f or f >= n - 1e-6 for f, n in zip(fixed, least))
            if fits or scale == SCALES[-1]:
                return scale, self._share(fixed, natural, least, room)
        raise AssertionError("unreachable")

    def _needs(self, scale: float) -> Tuple[List[float], List[float]]:
        """For every column: the width of its longest line, of its longest word."""
        note, pad = self.note, 2 * PAD * self.note._xh * scale
        natural, least = [3 * note._xh * scale] * self.count, [pad + note._xh * scale] * self.count
        wide = []
        for row in self.rows:
            for c, cell in enumerate(row):
                if cell is None:
                    continue
                lines = self._words(cell, scale)
                line = max((note._line_width(ln) for ln in lines), default=0.0) + pad
                word = max((note._width(w) for ln in lines for w in ln), default=0.0) + pad
                if cell.across > 1:
                    wide.append((c, cell.across, line, word))
                else:
                    natural[c], least[c] = max(natural[c], line), max(least[c], word)
        for c, n, line, word in wide:           # what a merged cell needs beyond its columns
            for needs, need in ((natural, line), (least, word)):
                lack = need - sum(needs[c:c + n])
                if lack > 0:
                    needs[c:c + n] = [w + lack / n for w in needs[c:c + n]]
        return [max(n, m) for n, m in zip(natural, least)], least

    def _share(self, fixed: Sequence[Optional[float]], natural: List[float], least: List[float], room: float) -> List[float]:
        free = [i for i in range(self.count) if not fixed[i]]
        room -= sum(w for w in fixed if w)
        out = [f or 0.0 for f in fixed]
        want, need = sum(natural[i] for i in free), sum(least[i] for i in free)
        for i in free:
            if want <= room:
                out[i] = natural[i]
            elif need >= room:
                out[i] = room * natural[i] / want
            else:
                out[i] = least[i] + (natural[i] - least[i]) * (room - need) / max(want - need, 1e-9)
        unit = self.note.sheet.cell
        if unit and want <= room:               # on the squares, if there is room
            rounded = [math.ceil(out[i] / unit - 1e-6) * unit for i in free]
            if sum(rounded) <= room:
                for i, w in zip(free, rounded):
                    out[i] = w
        return out

    # -- rows -------------------------------------------------------------------- #
    def _step(self) -> float:
        sheet, need = self.note.sheet, TALL * self.note._xh * self.scale
        if self.scale == 1.0:
            return sheet.line_step
        if sheet.cell:
            return min(sheet.line_step, math.ceil(need / sheet.cell - 1e-6) * sheet.cell)
        return min(sheet.line_step, max(need, sheet.line_step * self.scale))

    def _measure(self) -> None:
        self.lines: Dict[Tuple[int, int], List[Line]] = {}
        self.heights = [1] * len(self.rows)                 # in lines
        tall = []
        for r, row in enumerate(self.rows):
            for c, cell in enumerate(row):
                if cell is None:
                    continue
                width = sum(self.widths[c:c + cell.across]) - 2 * self.pad
                lines = [ln for words in self._words(cell, self.scale) for ln in self.note._wrap(words, width)]
                while lines and not lines[-1]:
                    lines.pop()
                lines = self._spread(lines)
                self.lines[r, c] = lines
                if cell.down > 1:
                    tall.append((r, cell.down, len(lines)))
                else:
                    self.heights[r] = max(self.heights[r], len(lines))
        for r, n, need in tall:
            lack = need - sum(self.heights[r:r + n])
            if lack > 0:
                self.heights[r + n - 1] += lack

    def _spread(self, lines: Sequence[Line]) -> List[Line]:
        """Empty lines around those that hold a high formula."""
        out: List[Line] = []
        for line in lines:
            above, below = self.note._overhang(line, self.step)
            if above + below and above + below - self._slack(line) > 1e-6:
                out += [[]] * math.ceil(above / self.step - 1e-6) + [line] + [[]] * math.ceil(below / self.step - 1e-6)
            else:
                out.append(line)
        return out

    def _slack(self, line: Line) -> float:
        """How far a line with a formula may be moved up or down within its height, mm."""
        up, down = self.note._reach(line)
        return max(0.0, self.step - up - down)

    def _lift(self, line: Line) -> float:
        """A fraction that hangs a little too low stands higher instead of taking another line."""
        above, below = self.note._overhang(line, self.step)
        return below if below and not above and below <= self._slack(line) else 0.0

    def _bands(self) -> List[Tuple[int, int]]:
        """Rows that merged cells tie together."""
        out, r = [], 0
        while r < len(self.rows):
            end = r + 1
            k = r
            while k < end:
                end = max([end, *(k + cell.down for cell in self.rows[k] if cell)])
                k += 1
            out.append((r, end))
            r = end
        return out

    def _undo_tall_merges(self) -> None:
        """Rows tied together that are higher than a sheet cannot stay together."""
        for a, b in self._bands():
            if b - a > 1 and sum(self.heights[a:b]) > self._page_lines():
                for r in range(a, b):
                    for c, cell in enumerate(list(self.rows[r])):
                        if cell and cell.down > 1:
                            for i in range(cell.down):
                                for j in range(cell.across):
                                    self.rows[r + i][c + j] = Cell() if i else (None if j else cell)
                            cell.down = 1
        self._measure()

    def _page_lines(self) -> int:
        return max(1, int((self.note._bottom - self.note._snap(self.note.sheet.top_edge) + 1e-6) / self.step))

    # -- drawing --------------------------------------------------------------------- #
    def draw(self) -> None:
        self.top = self._start()
        self.done: List[Tuple[int, float, float]] = []      # rows of this sheet: number, top, bottom
        header = self._header_height()
        for a, b in self._bands():
            height = sum(self.heights[a:b])
            fits = height <= self._page_lines() - (header if a >= self.header else 0)
            if b - a == 1 and not fits:
                self._draw_in_pieces(a)
                continue
            if height > self._room() and self._started():
                self._turn(a >= self.header and fits)
            for r in range(a, b):
                self._draw_row(r, 0, self.heights[r])
            # cells that reach over several rows, once all of them have a place
            self._draw_tall(a, b)
        self._rules()
        note = self.note
        note._y = note._snap(self.top + 0.7 * note.sheet.line_step) - note.sheet.line_step
        note._hang = 0.0

    def _started(self) -> bool:
        return bool(self.done) or not self.note._page_is_fresh() or self.note._top_edge() > self.note.sheet.top_edge

    def _start(self) -> float:
        note = self.note
        fresh = note._page_is_fresh()
        return note._snap(note._top_edge() if fresh else note._y + 0.45 * note.sheet.line_step)

    def _room(self) -> int:
        """Lines left on this sheet."""
        return max(0, int((self.note._bottom - self.top + 1e-6) / self.step))

    def _header_height(self) -> int:
        """Repeated on the next sheets unless it takes too much of them."""
        height = sum(self.heights[:self.header])
        return height if height <= self._page_lines() / 3 else 0

    def _turn(self, header: bool) -> None:
        self._rules()
        self.note._new_page()
        self.top = self._start()
        if header and self._header_height():
            for r in range(self.header):
                self._draw_row(r, 0, self.heights[r])
            self._draw_tall(0, self.header)

    def _draw_in_pieces(self, r: int) -> None:
        """One row higher than a sheet."""
        begun = 0
        while begun < self.heights[r]:
            if self._room() < min(2, self.heights[r] - begun) and self._started():
                self._turn(r >= self.header)
            n = max(1, min(self._room(), self.heights[r] - begun))
            self._draw_row(r, begun, n)
            begun += n
            if begun < self.heights[r]:
                self._turn(r >= self.header)

    def _draw_row(self, r: int, begun: int, n: int) -> None:
        """n lines of row r, from line ``begun`` on."""
        for c, cell in enumerate(self.rows[r]):
            if cell and cell.down == 1:
                self._write(self.lines[r, c][begun:begun + n], c, cell, self.top)
        self.done.append((r, self.top, self.top + n * self.step))
        self.top += n * self.step

    def _draw_tall(self, a: int, b: int) -> None:
        places = {r: (top, bottom) for r, top, bottom in self.done}
        for r in range(a, b):
            for c, cell in enumerate(self.rows[r]):
                if cell and cell.down > 1:
                    lines = self.lines[r, c]
                    height = places[r + cell.down - 1][1] - places[r][0]
                    above = (height - len(lines) * self.step) / 2
                    if self.note.sheet.cell:            # still on a printed line
                        above = math.floor(above / self.note.sheet.cell + 1e-6) * self.note.sheet.cell
                    self._write(lines, c, cell, places[r][0] + max(0.0, above))

    def _x(self) -> float:
        """The left edge; the margins may be others on the next sheet."""
        note = self.note
        slack = max(0.0, note._right() - note._left() - sum(self.widths))
        return note._left() + {Align.CENTER: slack / 2, Align.RIGHT: slack}.get(self.align, 0.0)

    def _write(self, lines: Sequence[Line], c: int, cell: Cell, top: float) -> None:
        note = self.note
        x0 = self._x() + sum(self.widths[:c]) + self.pad
        room = sum(self.widths[c:c + cell.across]) - 2 * self.pad
        for n, line in enumerate(lines):
            slack = max(0.0, room - note._line_width(line))
            x = x0 + {Align.CENTER: slack / 2, Align.RIGHT: slack}.get(cell.align, 0.0)
            note._y = top + (n + BASELINE) * self.step - self._lift(line)
            note._write_line(line, x)

    # -- ruled lines ---------------------------------------------------------------------- #
    def _rules(self) -> None:
        """Every line once, as long as it goes."""
        if not self.done:
            return
        owner = self._owners()
        xs = [self._x()]
        for w in self.widths:
            xs.append(xs[-1] + w)
        ys = [self.done[0][1], *(bottom for _, _, bottom in self.done)]
        numbers = [r for r, _, _ in self.done]
        for k, y in enumerate(ys):
            above, below = numbers[k - 1] if k else None, numbers[k] if k < len(numbers) else None
            drawn = [above is None or below is None or above == below or owner[above, c] != owner[below, c] for c in range(self.count)]
            if above is not None and above == below:
                drawn = [False] * self.count
            for i, j in _runs(drawn):
                self.note._line([(xs[i], y), (xs[j], y)])
        self.note._element("table", xs[0], ys[0], xs[-1] - xs[0], ys[-1] - ys[0], self.align.value,
                           min(LEAST_COLUMN * self.count, xs[-1] - xs[0]), ys[-1] - ys[0], self.widths)
        for c in range(self.count + 1):
            drawn = [c in (0, self.count) or owner[r, c - 1] != owner[r, c] for r in numbers]
            for i, j in _runs(drawn):
                self.note._line([(xs[c], ys[i]), (xs[c], ys[j])])
        self.done = []

    def _owners(self) -> Dict[Tuple[int, int], Tuple[int, int]]:
        out = {}
        for r, row in enumerate(self.rows):
            for c, cell in enumerate(row):
                if cell:
                    out.update({(r + i, c + j): (r, c) for i in range(cell.down) for j in range(cell.across)})
        return out


def _runs(flags: Sequence[bool]) -> Iterable[Tuple[int, int]]:
    start = None
    for i, flag in enumerate([*flags, False]):
        if flag and start is None:
            start = i
        elif not flag and start is not None:
            yield start, i
            start = None
