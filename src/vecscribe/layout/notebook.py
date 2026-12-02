"""Lay note blocks out on notebook sheets.

Baselines sit on the printed grid, words wrap (with hyphenation), and every
letter or line becomes one mark: a list of strokes in page millimetres.
"""

from __future__ import annotations

import math
import os
import random
from dataclasses import dataclass, field, replace
from typing import Any, Callable, Dict, List, NamedTuple, Optional, Sequence, Tuple

from ..document.markdown import LARGEST, SMALLEST
from ..document.model import Align, Block, DocumentError, Kind, Picture, Span
from ..document.picture import PictureStrokes, is_fenced
from ..fonts.strokefont import StrokeFont
from .formula import Box, FormulaWriter
from .hand import bend, join
from .hyphenation import break_points
from .sheets import HandStyle, SheetSpec
from .table import TableLayout
from .typeface import EXPANSIONS, SUBSCRIPTS, SUPERSCRIPTS, GlyphShape, Typeface, kern

SCRIPT_SCALE = 0.6
HEADING_SCALE = {1: 1.2, 2: 1.1}
_DASHES = {"—", "–", "-", "―"}
_BREAK_AFTER = {"-", "/", "—", "–"}
_POINTS = set(".,:;")
_PIECE = "\ue000"         # part of a formula, after which a line may end
_LAST_PIECE = "\ue001"
ABOVE, BELOW = 0.7, 0.3     # of a line's height that its letters may use
_MAX_PAGES = 200


@dataclass(frozen=True)
class Letter:
    ch: str
    span: Span
    shape: Optional[GlyphShape]     # None: a space inside an unbreakable word
    scale: float                    # relative to the x-height
    raise_by: float = 0.0           # up, in x-heights
    box: Optional[Box] = None       # part of a formula: drawn as it is

    @property
    def is_space(self) -> bool:
        return self.shape is None


Word = List[Letter]
Point = Tuple[float, float]
Mark = List[List[Point]]        # strokes of one letter, or one ruled line


@dataclass
class NotePage:
    marks: List[Mark] = field(default_factory=list)

    @property
    def strokes(self) -> Mark:
        return [stroke for mark in self.marks for stroke in mark]


@dataclass
class NoteResult:
    pages: List[NotePage]
    missing: List[str]
    left_out: Dict[str, int] = field(default_factory=dict)      # "picture", "equation", "file" -> how many
    problems: List[Dict[str, Any]] = field(default_factory=list)        # code, values, message: why a fenced block is not drawn
    elements: List["Element"] = field(default_factory=list)
    words: List["WrittenWord"] = field(default_factory=list)


class WrittenWord(NamedTuple):
    sheet: int
    block: int
    x: float            # of its left edge
    y: float            # of the line it stands on
    width: float
    text: str


@dataclass(frozen=True)
class Element:
    """What stands on a sheet in a frame of its own, so that it can be made larger or smaller."""
    kind: str           # "picture", "qr", "graph", "table", "formula", "photo"
    sheet: int
    block: int          # its number among the blocks
    x: float
    y: float
    width: float
    height: float
    align: str
    least: float        # mm, the narrowest
    most: float         # the widest
    tallest: float
    columns: Tuple[float, ...] = ()     # of a table
    scale: float = 1.0                  # of a formula


DrawPicture = Callable[[Picture, float, float], PictureStrokes]      # within a width and a height


class NotebookLayout:
    def __init__(self, sheet: SheetSpec, face: Typeface, style: HandStyle, draw: Optional[DrawPicture] = None) -> None:
        self.sheet = sheet
        self._draw_picture = draw
        self.left_out: Dict[str, int] = {}
        self.problems: List[Dict[str, Any]] = []
        self.elements: List[Element] = []
        self.words: List[WrittenWord] = []
        self._number = 0            # of the block that is laid out
        self.face = face
        self.style = style
        self._rnd = random.Random(style.seed)
        self._tan = math.tan(math.radians(style.slant))
        self._formulas = FormulaWriter(face, self._rnd, style.letter_gap, style.jitter, self._tan, style.word_gap, style.bending)
        self._hang = 0.0            # how far the last line reaches down more than usual, mm
        self.pages: List[NotePage] = []
        self._y = 0.0               # baseline of the last written line
        self._new_page()

    # -- public ------------------------------------------------------------- #
    def layout(self, blocks: Sequence[Block]) -> NoteResult:
        blocks = self._without_first_indent(blocks)
        for i, block in enumerate(blocks):
            self._number = i
            if block.kind is Kind.BLANK and i and blocks[i - 1].kind is Kind.HEADING \
                    and blocks[i - 1].level > 1:
                continue            # a sub-heading stays with its text
            following = next((b.kind for b in blocks[i + 1:] if b.kind is not Kind.BLANK), None)
            self._block(block, following)
        while len(self.pages) > 1 and not self.pages[-1].marks:
            self.pages.pop()
        return NoteResult(self.pages, sorted(self.face.missing), self.left_out, self.problems, self.elements, self.words)

    def _without_first_indent(self, blocks: Sequence[Block]) -> Sequence[Block]:
        """Starting from zero, the first line starts at zero too."""
        if not self.sheet.from_zero:
            return blocks
        first = next((i for i, b in enumerate(blocks) if b.kind is not Kind.BLANK), None)
        if first is None:
            return blocks
        return [replace(b, indent=False) if i == first else b for i, b in enumerate(blocks)]

    # -- page geometry ------------------------------------------------------- #
    @property
    def _xh(self) -> float:
        return self.style.x_height

    # Slanted letters lean over the right margin and descenders hang below the
    # last line; where the plotter's reach ends there, leave room for them.
    def _left(self) -> float:
        lean = 0.15 * self._xh if self.sheet.from_zero else 0.0
        return self.sheet.margins(len(self.pages) - 1)[0] + lean

    def _right(self) -> float:
        lean = 0.6 * self._xh if self.sheet.min_right else 0.0
        margin = max(self.sheet.margins(len(self.pages) - 1)[1], self.sheet.min_right + lean)
        return self.sheet.width - margin

    @property
    def _bottom(self) -> float:
        hang = 1.1 * self._xh if self.sheet.min_bottom else 0.0
        return self.sheet.height - max(self.sheet.bottom, self.sheet.min_bottom + hang)

    def _snap(self, y: float) -> float:
        """The first printed line at or below y."""
        cell = self.sheet.cell
        if cell <= 0:
            return y
        return self.sheet.grid_y + math.ceil((y - self.sheet.grid_y) / cell - 1e-6) * cell

    def _new_page(self) -> None:
        if len(self.pages) >= _MAX_PAGES:
            raise ValueError(f"the note is longer than {_MAX_PAGES} pages")
        self.pages.append(NotePage())
        first = self._snap(self._top_edge() + min(self.sheet.line_step, 1.8 * self._xh))
        if first > self._bottom and len(self.pages) == 1:       # nothing fits below the lines that are skipped
            self.pages.append(NotePage())
            first = self._snap(self._top_edge() + min(self.sheet.line_step, 1.8 * self._xh))
        self._y = first - self.sheet.line_step
        self._hang = 0.0

    def _top_edge(self) -> float:
        """Where this sheet begins; on the first one some lines may be written already."""
        skipped = self.sheet.skip * self.sheet.line_step if len(self.pages) == 1 else 0.0
        return self.sheet.top_edge + skipped

    def _page_is_fresh(self) -> bool:
        return not self.pages[-1].marks

    def _advance(self, line: Sequence[Word] = ()) -> None:
        """To the baseline of the next line, which may hold something high."""
        above, below = self._overhang(line, self.sheet.line_step)
        self._y = self._snap(self._y + self.sheet.line_step + self._hang + above)
        if self._y + below > self._bottom + 1e-6 and not (self._page_is_fresh() and self._y <= self._bottom):
            self._new_page()
            self._y = self._snap(self._y + self.sheet.line_step)
        self._hang = below

    def _overhang(self, line: Sequence[Word], step: float) -> Tuple[float, float]:
        """How much more than a line of letters its formulas need above and below, mm."""
        up, down = self._reach(line)
        return max(0.0, up - ABOVE * step), max(0.0, down - BELOW * step)

    def _reach(self, line: Sequence[Word]) -> Tuple[float, float]:
        """What the formulas of a line take above and below the baseline, with some air, mm."""
        boxes = [(c.box, c.scale) for w in line for c in w if c.box]
        if not boxes:
            return 0.0, 0.0
        air = 0.2 * self._xh
        return max(b.up * k for b, k in boxes) * self._xh + air, max(b.down * k for b, k in boxes) * self._xh + air

    def _first_line_drop(self, words: Sequence[Word]) -> float:
        """How far the page's first line must go down so its tall letters fit.

        Usually a fraction of a millimetre (a heading, "Й"): that one line then
        sits just below the printed line and the next ones are on the grid.
        """
        if not self._page_is_fresh():
            return 0.0
        ascent = max((self._ascent(c) for w in words for c in w if c.shape), default=0.0)
        ascent *= 1 + 0.08 * self.style.jitter + 0.07 * self.style.bending      # taller, tilted or raised by chance
        return max(0.0, self.sheet.min_top + ascent - self._y)

    def _ascent(self, letter: Letter) -> float:
        if letter.box:
            return letter.box.up * letter.scale * self._xh
        top = -min(y for s in letter.shape.strokes for _, y in s)
        return (top * letter.scale + letter.raise_by) * self._xh

    def _lines_left(self) -> int:
        return int((self._bottom - self._y + 1e-6) / self.sheet.line_step)

    # -- blocks --------------------------------------------------------------- #
    def _block(self, b: Block, following: Optional[Kind]) -> None:
        if b.kind is Kind.PAGE_BREAK:
            if not self._page_is_fresh():
                self._new_page()
        elif b.kind is Kind.BLANK:
            if not self._page_is_fresh() and self._lines_left() > 1:
                self._y = self._snap(self._y + self._hang + self.sheet.line_step)
                self._hang = 0.0
        elif b.kind is Kind.HEADING:
            self._heading(b, following)
        elif b.kind is Kind.LIST_ITEM:
            self._list_item(b)
        elif b.kind is Kind.QUOTE:
            self._quote(b)
        elif b.kind is Kind.CODE:
            self._code(b)
        elif b.kind is Kind.RULE:
            self._advance()
            self._line([(self._left(), self._y - self._xh / 2), (self._right(), self._y - self._xh / 2)])
        elif b.kind is Kind.TABLE:
            if b.rows and b.rows[0]:
                TableLayout(self, b).draw()
        elif b.kind is Kind.PICTURE:
            self._picture(b)
        elif len(b.spans) == 1 and b.spans[0].math and b.spans[0].math.display:
            self._display(b)
        else:
            self._paragraph(b.spans, align=b.align, indent=self.style.indent if b.indent else 0.0)

    def _display(self, b: Block) -> None:
        """A formula on a line of its own, framed by its ink."""
        page, known = len(self.pages), len(self.pages[-1].marks)
        self._paragraph(b.spans, align=b.align, scale=b.scale)
        marks = self.pages[-1].marks[known if len(self.pages) == page else 0:]
        points = [p for mark in marks for stroke in mark for p in stroke]
        if not points:
            return
        x0, y0 = (min(p[k] for p in points) for k in (0, 1))
        width, height = max(p[0] for p in points) - x0, max(p[1] for p in points) - y0
        one = width / b.scale
        self._element("formula", x0, y0, width, height, b.align.value, min(width, SMALLEST * one), height * LARGEST / b.scale,
                      most=min(LARGEST * one, self._right() - self._left()), scale=b.scale)

    def _picture(self, b: Block) -> None:
        drawn = None
        step = self.sheet.line_step
        caption = 1.2 * step if b.text.strip() else 0.0
        fenced = bool(b.picture and is_fenced(b.picture.name))
        if b.picture and (b.picture.data or fenced) and self._draw_picture:
            try:
                drawn = self._draw_picture(b.picture, self._right() - self._left(), self._bottom - self.sheet.top_edge - caption)
            except DocumentError as e:
                if fenced:
                    return self.problems.append({"code": e.code or "", "values": e.values, "message": str(e)})
        if not drawn:
            why = b.marker or ("file" if b.picture and not b.picture.data else "picture")
            self.left_out[why] = self.left_out.get(why, 0) + 1
            return
        self.face.missing.update(drawn.missing)
        top = self._top_edge() if self._page_is_fresh() else self._y + self._hang + 0.5 * step
        if top + drawn.height + caption > self._bottom + 1e-6 and (top > self.sheet.top_edge + 1e-6):
            self._new_page()
            top = self._top_edge()
        slack = max(0.0, self._right() - self._left() - drawn.width)
        x = self._left() + {Align.CENTER: slack / 2, Align.RIGHT: slack}.get(b.align, 0.0)
        for stroke in drawn.strokes:
            self._line([(x + px, top + py) for px, py in stroke])
        kind = {".qr": "qr", ".graph": "graph"}.get(os.path.splitext(b.picture.name)[1], "picture") if fenced else "picture"
        self._element(kind, x, top, drawn.width, drawn.height, b.align.value, drawn.least, self._bottom - self.sheet.top_edge - caption)
        self._hang = 0.0
        self._y = self._snap(top + drawn.height + 0.85 * step) - step
        if caption:
            self._paragraph(b.spans, align=b.align, scale=0.9)

    def _element(self, kind: str, x: float, y: float, width: float, height: float, align: str, least: float, tallest: float,
                 columns: Sequence[float] = (), most: Optional[float] = None, scale: float = 1.0) -> None:
        self.elements.append(Element(kind, len(self.pages) - 1, self._number, x, y, width, height, align, least,
                                     most or self._right() - self._left(), tallest, tuple(columns), scale))

    def _heading(self, b: Block, following: Optional[Kind]) -> None:
        if following and self._lines_left() < 2 and not self._page_is_fresh():
            self._new_page()        # never leave a heading alone at the bottom
        spans = [s.styled(underline=True) for s in b.spans] if b.level != 1 else b.spans
        self._paragraph(spans, align=b.align, scale=HEADING_SCALE.get(b.level, 1.0))

    def _list_item(self, b: Block) -> None:
        unit = self.sheet.cell or 5.0
        if b.checked is not None:
            marker = "☑" if b.checked else "☐"
        else:
            marker = b.marker or ("•" if b.level % 2 == 0 else "-")
        letters = self._letters(marker, Span(""), 1.0)
        need = self._width(letters) + self._xh * 0.9
        offset = unit * (2 * b.level)
        hang = max(2 * unit if b.marker else unit, math.ceil(need / unit) * unit)
        self._paragraph(b.spans, left=offset + hang, marker=(letters, offset))

    def _quote(self, b: Block) -> None:
        unit = self.sheet.cell or 5.0
        bar = self._left() + unit * (b.level - 0.5)
        page, top = len(self.pages) - 1, self._y + self.sheet.line_step - 1.5 * self._xh
        self._paragraph(b.spans, left=unit * (b.level + 0.4))
        if len(self.pages) - 1 == page:
            self._line([(bar, top), (bar, self._y + 0.4 * self._xh)])

    def _code(self, b: Block) -> None:
        """Keep the author's spacing: every character gets the same room."""
        pitch = self._xh * 1.25
        room = max(1, int((self._right() - self._left()) / pitch))
        text = b.text.expandtabs(4)
        for start in range(0, max(len(text), 1), room):
            self._advance()
            x = self._left()
            for ch in text[start:start + room]:
                for letter in ([] if ch == " " else self._letters(ch, Span(""), 1.0)):
                    if letter.shape:
                        k = min(1.0, 1.1 / letter.shape.width) if letter.shape.width else 1.0
                        self._draw(replace(letter, scale=letter.scale * k), x, self._y)
                x += pitch

    # -- paragraphs ------------------------------------------------------------ #
    def _paragraph(self, spans: Sequence[Span], align: Align = Align.LEFT, indent: float = 0.0,
                   left: float = 0.0, scale: float = 1.0,
                   marker: Optional[Tuple[Word, float]] = None) -> None:
        words = self._words(spans, scale)
        first = True
        while words or (first and marker):
            x0 = self._left() + left + (indent if first else 0.0)
            line, rest = self._fill(words, self._right() - x0)
            page = len(self.pages)
            self._advance(line)
            if len(self.pages) != page:         # other margins there
                x0 = self._left() + left + (indent if first else 0.0)
                line, rest = self._fill(words, self._right() - x0)
            words = rest
            drop = self._first_line_drop(line)
            self._y += drop
            if first and marker:
                self._write_line([marker[0]], self._left() + marker[1])
            width = self._line_width(line)
            slack = self._right() - x0 - width
            if align is Align.CENTER:
                x0 = self._left() + left + max(0.0, (self._right() - self._left() - left - width) / 2)
            elif align is Align.RIGHT:
                x0 += max(0.0, slack)
            self._write_line(line, x0)
            if drop < 0.3 * self.sheet.line_step:
                self._y -= drop     # the next line is back on the grid
            first = False

    def _words(self, spans: Sequence[Span], scale: float) -> List[Word]:
        words: List[Word] = []
        current: Word = []
        for span in spans:
            if span.math:
                current.extend(self._formula(span, scale))
                continue
            for ch in span.text:
                if ch in " \n\u2009\u3000":
                    if current:
                        words.append(current)
                        current = []
                elif ch in "\u00a0\u202f":       # never breaks a line; the narrow one parts digits
                    current.append(Letter(" " if ch == "\u00a0" else ch, span, None, scale))
                else:
                    current.extend(self._letters(ch, span, scale))
        if current:
            words.append(current)
        return self._bind_dashes(words)

    def _formula(self, span: Span, scale: float) -> Word:
        assert span.math
        room = (self.sheet.width - sum(self.sheet.margins(0))) / (self._xh * scale)
        pieces = self._formulas.pieces(span.math.tree, span.math.display, room)
        return [Letter(_PIECE if n < len(pieces) - 1 else _LAST_PIECE, span, GlyphShape((), box.width), scale, 0.0, box)
                for n, box in enumerate(pieces)]

    @staticmethod
    def _bind_dashes(words: List[Word]) -> List[Word]:
        """A dash never starts a line: glue it to the word before it."""
        out: List[Word] = []
        for w in words:
            if out and len(w) == 1 and w[0].ch in _DASHES:
                out[-1] = out[-1] + [Letter(" ", w[0].span, None, w[0].scale)] + w
            else:
                out.append(w)
        return out

    def _letters(self, text: str, span: Span, scale: float) -> Word:
        out: Word = []
        for ch in "".join(EXPANSIONS.get(c, c) for c in text):
            shift = span.shift
            if ch in SUPERSCRIPTS:
                ch, shift = SUPERSCRIPTS[ch], 1
            elif ch in SUBSCRIPTS:
                ch, shift = SUBSCRIPTS[ch], -1
            if ch == " ":
                out.append(Letter(" ", span, None, scale))
                continue
            shape = self.face.glyph(ch)
            if shape:
                k = SCRIPT_SCALE if shift else 1.0
                out.append(Letter(ch, span, shape, scale * k,
                                  {1: 0.75, -1: -0.35}.get(shift, 0.0)))
        return out

    # -- measuring ---------------------------------------------------------------- #
    def _letter_width(self, letter: Letter) -> float:
        if letter.shape is None:
            return self.style.word_gap * (0.8 if letter.ch == " " else 0.25) * letter.scale * self._xh
        return letter.shape.width * letter.scale * self._xh

    def _gap(self, a: Letter, b: Letter) -> float:
        """Space between two neighbouring letters of a word."""
        if a.box and b.box:
            return 0.0
        gap = self.style.letter_gap
        if a.box or b.box:          # a comma after a formula, a bracket before it
            return gap * min(a.scale, b.scale) * self._xh
        if a.shape and b.shape and a.scale == b.scale and a.raise_by == b.raise_by:
            # a figure has no ink to face over a point: it would come to stand above it
            gap -= kern(a.shape, b.shape) * (0.35 if a.ch in _POINTS or b.ch in _POINTS else 1.0)
        return gap * a.scale * self._xh

    def _width(self, word: Word) -> float:
        return sum(map(self._letter_width, word)) + sum(map(self._gap, word, word[1:]))

    def _word_gap(self, word: Word) -> float:
        return self.style.word_gap * self._xh * (word[0].scale if word else 1.0)

    def _line_width(self, line: Sequence[Word]) -> float:
        return sum(self._width(w) for w in line) + sum(self._word_gap(w) for w in line[1:])

    # -- breaking ------------------------------------------------------------------ #
    def _fill(self, words: List[Word], room: float) -> Tuple[List[Word], List[Word]]:
        """Take as many words as fit; returns (line, rest)."""
        line: List[Word] = []
        used = 0.0
        for i, word in enumerate(words):
            gap = self._word_gap(word) if line else 0.0
            width = self._width(word)
            if used + gap + width <= room + 1e-6:
                line.append(word)
                used += gap + width
                continue
            head, tail = self._split(word, room - used - gap, force=not line)
            if head:
                # a letter or a formula wider than the line is all of its word: nothing of it is left
                return line + [head], ([tail] if tail else []) + words[i + 1:]
            return line, words[i:]
        return line, []

    def _split(self, word: Word, room: float, force: bool) -> Tuple[Word, Word]:
        """Longest part of the word that fits; force: split anywhere if needed."""
        text = "".join(c.ch for c in word)
        # a formula is broken when it would not fit into half a line
        long = force or self._width(word) > 0.5 * (self._right() - self._left())
        points = [(i + 1, False) for i, c in enumerate(text[:-1])
                  if c in _BREAK_AFTER or word[i].is_space or c == _PIECE and long]
        if self.style.hyphenate:
            points += [(i, True) for i in break_points(text)]
        for i, hyphen in sorted(points, reverse=True):
            head = self._with_hyphen(word[:i]) if hyphen else word[:i]
            if head and self._width(head) <= room + 1e-6:
                return head, word[i:]
        if force:
            first = word[0]
            if first.box and self._width(word[:1]) > room > 0:          # a formula in a list or a narrow column
                box = first.box.scaled(room / self._width(word[:1]))
                return [replace(first, box=box, shape=GlyphShape((), box.width))], word[1:]
            for i in range(len(word) - 1, 0, -1):
                if self._width(word[:i]) <= room:
                    return word[:i], word[i:]
            return word[:1], word[1:]   # a letter wider than the sheet: overflow once
        return [], word

    def _with_hyphen(self, head: Word) -> Word:
        return head + self._letters("-", head[-1].span.styled(shift=0), head[-1].scale)

    # -- drawing --------------------------------------------------------------------- #
    def _write_line(self, words: Sequence[Word], x: float) -> None:
        j = self.style.jitter
        drift = self._rnd.uniform(-0.0025, 0.0025) * j
        x_start = x
        runs: List[Tuple[str, float, float]] = []    # decoration, x0, x1
        for n, word in enumerate(words):
            if n:
                gap = self._word_gap(word) * (1 + self._rnd.uniform(-0.12, 0.0) * j)
                self._extend_run(runs, words[n - 1], word, x, x + gap)
                x += gap
            last: Optional[Tuple[Letter, Mark]] = None
            begins = x
            for k, letter in enumerate(word):
                width = self._letter_width(letter)
                y = self._y + (x - x_start) * drift
                if not letter.is_space:
                    self._draw(letter, x, y)
                    last = self._join(last, letter, y)
                else:
                    last = None
                for name in ("underline", "wavy", "strike"):
                    if getattr(letter.span, name):
                        self._add_run(runs, name, x, x + width, 0.6 * self._xh * letter.scale)
                x += width + (self._gap(letter, word[k + 1]) if k < len(word) - 1 else 0.0)
            text = "".join(letter.ch for letter in word if letter.box is None)
            if text.strip():
                self.words.append(WrittenWord(len(self.pages) - 1, self._number, begins, self._y, x - begins, text))
        for name, a, b in runs:
            self._decorate(name, a, b)

    @staticmethod
    def _add_run(runs: List[Tuple[str, float, float]], name: str, a: float, b: float, tol: float) -> None:
        for i in range(len(runs) - 1, -1, -1):
            if runs[i][0] == name:
                if a - runs[i][2] <= tol + 1e-6:
                    runs[i] = (name, runs[i][1], b)
                    return
                break
        runs.append((name, a, b))

    def _extend_run(self, runs: List[Tuple[str, float, float]], prev: Word, word: Word,
                    a: float, b: float) -> None:
        """Carry a decoration across the space between two decorated words."""
        for name in ("underline", "wavy", "strike"):
            if getattr(prev[-1].span, name) and getattr(word[0].span, name):
                self._add_run(runs, name, a, b, 1e-3)

    def _decorate(self, name: str, a: float, b: float) -> None:
        if name == "strike":
            return self._line([(a, self._y - 0.45 * self._xh), (b, self._y - 0.45 * self._xh)])
        y = self._y + 0.38 * self._xh
        if name == "underline":
            return self._line([(a, y), (b, y)])
        period = 1.1 * self._xh
        n = max(4, int((b - a) / period * 8))
        amp = 0.14 * self._xh
        self._line([(a + (b - a) * i / n, y + amp * math.sin(2 * math.pi * (b - a) * i / n / period))
                    for i in range(n + 1)])

    def _join(self, last: Optional[Tuple[Letter, Mark]], letter: Letter, line: float) -> Optional[Tuple[Letter, Mark]]:
        """Goes on from the letter before to the one that was just drawn."""
        if not self.style.joined or letter.box or not letter.ch.isalpha():
            return None
        mark = self.pages[-1].marks[-1]
        if last and last[0].scale == letter.scale and last[0].raise_by == letter.raise_by:
            joined = join(last[1], mark, self._xh * letter.scale, line)
            if joined:
                last[1][joined[0]] = joined[1]
        return letter, mark

    def _draw(self, letter: Letter, x: float, y: float) -> None:
        assert letter.shape is not None
        if letter.box:
            k = letter.scale * self._xh
            self.pages[-1].marks += [[[self._on_sheet((x + px * k, y + py * k)) for px, py in s] for s in mark]
                                     for mark in letter.box.marks]
            return
        j = self.style.jitter
        size = letter.scale * self._xh * (1 + self._rnd.uniform(-0.035, 0.035) * j)
        angle = math.radians(self._rnd.uniform(-1.6, 1.6) * j)
        cos_a, sin_a = math.cos(angle), math.sin(angle)
        dy = self._rnd.uniform(-0.04, 0.04) * j * self._xh - letter.raise_by * self._xh
        mark: Mark = []
        small = letter.shape.width < 0.35 or not letter.ch.isalnum()
        bent = bend(self._rnd, letter.shape.width, self.style.bending * (0.3 if small else 1.0))
        for stroke in letter.shape.strokes:
            points = []
            for px, py in (bent(*p) for p in stroke):
                sx, sy = (px - py * self._tan) * size, py * size
                points.append(self._on_sheet((x + sx * cos_a - sy * sin_a,
                                              y + dy + sx * sin_a + sy * cos_a)))
            mark.append(points)
        self.pages[-1].marks.append(mark)

    def _on_sheet(self, p: Tuple[float, float]) -> Tuple[float, float]:
        """Jitter and slant may push a margin letter over the very edge."""
        s = self.sheet
        return (min(max(p[0], s.min_left), s.width - s.min_right),
                min(max(p[1], s.min_top), s.height - s.min_bottom))

    def _line(self, points: Sequence[Tuple[float, float]]) -> None:
        self.pages[-1].marks.append([[self._on_sheet(p) for p in points]])

    def _wrap(self, words: List[Word], room: float) -> List[List[Word]]:
        out: List[List[Word]] = []
        while words:
            line, words = self._fill(words, max(room, self._xh))
            out.append(line)
        return out or [[]]


def layout_note(blocks: Sequence[Block], sheet: SheetSpec, fonts: Sequence[StrokeFont],
                style: HandStyle, draw: Optional[DrawPicture] = None) -> NoteResult:
    return NotebookLayout(sheet, Typeface(fonts), style, draw).layout(blocks)
