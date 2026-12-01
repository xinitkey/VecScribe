"""Tables: merging, and the way they are written in a text.

Pipe tables as in Markdown, with what it lacks added so that other programs
still show the table:

    <!-- table: 20 * 35 noheader -->      widths in mm, * for automatic; center or right for the whole table
    | Name | Number ||
    |:-----|-------:|:--:|
    | two lines<br>in a cell | << | ^^ |

A cell "<<" belongs to the one on its left, "^^" to the one above.
"""

from __future__ import annotations

import re
from typing import Callable, List, Optional, Sequence, Tuple

from .model import Align, Block, Cell, Kind, Span, Spans

LEFT, UP = "<<", "^^"
MAX_CELLS = 20_000
_RULE = re.compile(r"^\s*\|?\s*:?-+:?\s*(\|\s*:?-+:?\s*)*\|?\s*$")
_OPTIONS = re.compile(r"^\s*<!--\s*table:\s*(.*?)\s*-->\s*$")
_BREAK = re.compile(r"\s*<br\s*/?>\s*", re.I)
Inline = Callable[[str], Spans]


# ---- building ---------------------------------------------------------------------------- #
def make_table(rows: Sequence[Sequence[Optional[Cell]]], header: int = 0,
               widths: Sequence[Optional[float]] = (), aligns: Sequence[Align] = ()) -> Block:
    """Rows of any length; None is covered by a cell that spans it."""
    count = max((len(r) for r in rows), default=0)
    grid = [[*r, *(Cell() for _ in range(count - len(r)))] for r in rows]
    for row in grid:
        for c, cell in enumerate(row):
            if cell and c < len(aligns) and cell.align is Align.LEFT:
                cell.align = aligns[c]
    _clip(grid)
    return Block(Kind.TABLE, rows=grid, header=min(header, len(grid)),
                 widths=[*list(widths)[:count], *[None] * (count - len(widths))])


def _clip(grid: List[List[Optional[Cell]]]) -> None:
    """Every place belongs to exactly one cell, whatever the source claims."""
    height, width = len(grid), len(grid[0]) if grid else 0
    taken = set()
    for r in range(height):
        for c in range(width):
            cell = grid[r][c]
            if (r, c) in taken:
                grid[r][c] = None
                continue
            if cell is None:
                cell = grid[r][c] = Cell()
            cell.across, cell.down = min(cell.across, width - c), min(cell.down, height - r)
            room = next((i for i in range(1, cell.across) if (r, c + i) in taken), cell.across)
            cell.across = room
            taken |= {(r + i, c + j) for i in range(cell.down) for j in range(cell.across)}


def from_texts(rows: Sequence[Sequence[str]], header: Optional[int] = None) -> Block:
    """A table of plain texts, as spreadsheets give them; numbers stand on the right."""
    cells = [[Cell([Span(t)] if t else [], Align.RIGHT if is_number(t) else Align.LEFT) for t in row] for row in rows]
    return make_table(cells, header_rows(rows) if header is None else header)


def header_rows(rows: Sequence[Sequence[str]]) -> int:
    """1 if the first row looks like names of columns."""
    if len(rows) < 3:
        return 0
    first = [t for t in rows[0] if t.strip()]
    return int(len(first) > 1 and not any(is_number(t) for t in first) and len(first) >= 0.6 * len(rows[0]))


def is_number(text: str) -> bool:
    return bool(re.fullmatch(r"[-+−]?[\d\s  ]*\d([.,]\d+)?\s*[%₽$€]?", text.strip()))


def trimmed(rows: Sequence[Sequence[str]]) -> List[List[str]]:
    """Without the empty rows and columns around the table."""
    rows = [list(r) for r in rows]
    while rows and not any(t.strip() for t in rows[-1]):
        rows.pop()
    while rows and not any(t.strip() for t in rows[0]):
        rows.pop(0)
    used = [c for r in rows for c, t in enumerate(r) if t.strip()]
    first, last = (min(used), max(used)) if used else (0, -1)
    return [[*r, *[""] * (last + 1 - len(r))][first:last + 1] for r in rows]


# ---- reading ------------------------------------------------------------------------------- #
def table_at(lines: Sequence[str], i: int, inline: Inline) -> Optional[Tuple[Block, int]]:
    """The table that begins in this line and the line after it."""
    options = _OPTIONS.match(lines[i])
    start = i + 1 if options else i
    if start + 1 >= len(lines) or "|" not in lines[start] or "|" not in lines[start + 1] \
            or not _RULE.match(lines[start + 1]):
        return None
    texts = [split_row(lines[start])]
    aligns = [_align(c) for c in split_row(lines[start + 1])]
    end = start + 2
    while end < len(lines) and "|" in lines[end] and lines[end].strip():
        texts.append(split_row(lines[end]))
        end += 1
    words = options.group(1).split() if options else []
    widths = [None if w == "*" else float(w) for w in words if w == "*" or re.fullmatch(r"\d{1,3}(\.\d+)?", w)]
    block = make_table(_cells(texts, inline), 0 if "noheader" in words else 1, widths, aligns)
    block.align = next((Align(w) for w in words if w in ("center", "right")), Align.LEFT)
    return block, end


def split_row(line: str) -> List[str]:
    parts = re.split(r"(?<!\\)\|", line.strip())
    if parts and not parts[0].strip():
        parts = parts[1:]
    if parts and not parts[-1].strip():
        parts = parts[:-1]
    return [p.replace("\\|", "|").strip() for p in parts]


def _align(rule: str) -> Align:
    return {(True, True): Align.CENTER, (False, True): Align.RIGHT}.get((rule.startswith(":"), rule.endswith(":")), Align.LEFT)


def _cells(texts: List[List[str]], inline: Inline) -> List[List[Optional[Cell]]]:
    width = max(len(r) for r in texts)
    texts = [[*r, *[""] * (width - len(r))] for r in texts]
    owner = {}
    for r, row in enumerate(texts):
        for c, text in enumerate(row):
            if text == LEFT and c:
                owner[r, c] = owner[r, c - 1]
            elif text == UP and r:
                owner[r, c] = owner[r - 1, c]
            else:
                owner[r, c] = (r, c)
    grid: List[List[Optional[Cell]]] = []
    for r, row in enumerate(texts):
        grid.append([])
        for c, text in enumerate(row):
            mine = [p for p, o in owner.items() if o == (r, c)]
            if not mine:
                grid[-1].append(None)
                continue
            down = max(p[0] for p in mine) - r + 1
            across = max(p[1] for p in mine) - c + 1
            whole = len(mine) == down * across          # an odd shape cannot be one cell
            spans = [] if text in (LEFT, UP) else _lines(text, inline)
            wide = whole and across > 1         # a column's alignment says nothing about it
            grid[-1].append(Cell(spans, Align.CENTER if wide else Align.LEFT, across if whole else 1, down if whole else 1))
    return grid


def _lines(text: str, inline: Inline) -> Spans:
    spans: Spans = []
    for n, part in enumerate(_BREAK.split(text)):
        spans += ([Span("\n")] if n else []) + inline(part)
    return spans


# ---- writing ------------------------------------------------------------------------------- #
def write_table(b: Block, inline: Callable[[Spans], str]) -> List[str]:
    """The lines ``table_at`` reads back."""
    if not b.rows:
        return []
    width = len(b.rows[0])
    texts = [[""] * width for _ in b.rows]
    for r, row in enumerate(b.rows):
        for c, cell in enumerate(row):
            if cell is None:
                continue
            for i in range(cell.down):
                for j in range(cell.across):
                    texts[r + i][c + j] = LEFT if j else UP
            texts[r][c] = inline(cell.spans).replace("\n", "<br>").replace("|", "\\|").strip() or " "
    out = []
    options = ["*" if w is None else f"{w:g}" for w in b.widths] if any(b.widths) else []
    if b.align is not Align.LEFT:
        options.append(b.align.value)
    if not b.header:
        options.append("noheader")
    if options:
        out.append(f"<!-- table: {' '.join(options)} -->")
    rules = {Align.LEFT: "---", Align.CENTER: ":-:", Align.RIGHT: "--:"}
    aligns = [_usual([row[c].align for row in b.rows if row[c] and row[c].across == 1]) for c in range(width)]
    for n, row in enumerate(texts):
        out.append("| " + " | ".join(row) + " |")
        if not n:
            out.append("| " + " | ".join(rules[a] for a in aligns) + " |")
    return out


def _usual(aligns: List[Align]) -> Align:
    return max(sorted(set(aligns), key=lambda a: a.value), key=aligns.count) if aligns else Align.LEFT
