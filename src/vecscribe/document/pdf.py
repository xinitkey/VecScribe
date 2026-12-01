"""PDF -> text blocks (to be re-written by hand) or traced strokes (a copy)."""

from __future__ import annotations

import re
import statistics
from dataclasses import dataclass
from typing import List, Optional, Sequence, Tuple

from .drawing import pdf_paths, pdf_turn
from .model import Align, Block, DocumentError, Kind, Picture, Span
from .picture import png
from .ruling import Grid, Lines, grids

_BULLET = re.compile(r"^\s*([•▪◦‣●○■–—*-])\s+(.*)$")
_NUMBER = re.compile(r"^\s*(\d{1,3}[.)])\s+(.*)$")
_TRACE_DPI = 200
LEAST_PICTURE, MAX_PICTURES = 12.0, 30      # mm; of a page
_HYPHEN_MARKS = ("\ufffe", "\u00ad", "\u0002")   # pdfium's hyphenated line break, soft hyphen


@dataclass
class _Line:
    text: str
    left: float
    right: float
    top: float
    bottom: float

    @property
    def height(self) -> float:
        return self.top - self.bottom


def open_pdf(data: bytes):
    try:
        import pypdfium2 as pdfium
    except ImportError:
        raise DocumentError("PDF needs the pypdfium2 package: pip install pypdfium2") from None
    try:
        return pdfium.PdfDocument(data)
    except pdfium.PdfiumError as e:
        raise DocumentError(f"cannot read the PDF: {e}") from None


def page_count(data: bytes) -> int:
    with open_pdf(data) as doc:
        return len(doc)


def select_pages(total: int, pages: Optional[Sequence[int]]) -> List[int]:
    if not pages:
        return list(range(total))
    bad = [p for p in pages if not 1 <= p <= total]
    if bad:
        raise DocumentError(f"the PDF has {total} pages; no page {bad[0]}")
    return [p - 1 for p in pages]


def parse_pdf(data: bytes, pages: Optional[Sequence[int]] = None) -> List[Block]:
    """Reflow the PDF's text into paragraphs; pages are 1-based."""
    blocks: List[Block] = []
    with open_pdf(data) as doc:
        for index in select_pages(len(doc), pages):
            blocks.extend(_page_blocks(doc[index]))
    if not any(b.text.strip() or b.rows for b in blocks):
        raise DocumentError("the PDF has no text layer (a scan?): import it as a traced page")
    return blocks


def _page_blocks(page) -> List[Block]:
    """Text above, between and below the tables of the page."""
    lines = Lines()
    pdf_paths(page, lines)
    k = 25.4 / 72
    width, height = page.get_width() * k, page.get_height() * k
    tables = grids(lines, width * height)
    text = _page_lines(page, tables)
    tables = [g for g in tables if sum(bool(t.strip()) for t in g.texts.values()) > 1]
    between = sorted([(page.get_height() - g.ys[0] / k, n, g.block()) for n, g in enumerate(tables)]
                     + _pictures(page, len(tables)), key=lambda found: (-found[0], found[1]))
    blocks: List[Block] = []
    for n in range(len(between) + 1):
        blocks += _reflow([ln for ln in text if sum((ln.top + ln.bottom) / 2 < found[0] for found in between) == n], text)
        blocks += [between[n][2]] if n < len(between) else []
    return blocks


def _pictures(page, number: int) -> List[Tuple[float, int, Block]]:
    """The pictures of the page as (top, number, block); not a scan with its text behind it."""
    import pypdfium2.raw as raw
    k, whole = 25.4 / 72, page.get_width() * page.get_height()
    turn = page.get_rotation()
    out: List[Tuple[float, int, Block]] = []
    for obj in page.get_objects(filter=[raw.FPDF_PAGEOBJ_IMAGE], max_depth=5):
        try:
            left, bottom, right, top = _box(page, obj.get_pos() if hasattr(obj, "get_pos") else obj.get_bounds())
            w, h = (right - left) * k, (top - bottom) * k
            if min(w, h) < LEAST_PICTURE or (right - left) * (top - bottom) > 0.75 * whole or len(out) >= MAX_PICTURES:
                continue
            image = obj.get_bitmap(render=True).to_pil().convert("RGB")
            image = image.rotate(-turn, expand=True) if turn else image
            image.thumbnail((2400, 2400))
            picture = Picture(f"picture-{number + len(out) + 1}.png", png(image), w)
            out.append((top, number + len(out), Block(Kind.PICTURE, align=Align.CENTER, picture=picture)))
        except Exception:       # a damaged picture is reported, the text goes on
            out.append((0.0, number + len(out), Block(Kind.PICTURE, marker="picture")))
    return out


def _box(page, box: Sequence[float]) -> Tuple[float, float, float, float]:
    """left, bottom, right, top the way the page is shown."""
    at = pdf_turn(page)
    (x0, y0), (x1, y1) = at(box[0], box[1]), at(box[2], box[3])
    return min(x0, x1), min(y0, y1), max(x0, x1), max(y0, y1)


def _page_lines(page, tables: Sequence[Grid] = ()) -> List[_Line]:
    """Lines in reading order, from pdfium's character stream; what stands in a
    table goes there.

    pdfium inserts the spaces and line ends itself and marks a word hyphenated
    across lines with U+FFFE in place of the hyphen.
    """
    text_page = page.get_textpage()
    lines: List[_Line] = []
    chars: List[str] = []
    boxes: List[Tuple[float, float, float, float]] = []

    def finish() -> None:
        text = re.sub(r"\s+", " ", "".join(chars)).strip()
        if text and boxes:
            lines.append(_Line(text, min(b[0] for b in boxes), max(b[2] for b in boxes),
                               max(b[3] for b in boxes), min(b[1] for b in boxes)))
        chars.clear()
        boxes.clear()

    k, height = 25.4 / 72, page.get_height()
    cell: Optional[Tuple[Grid, Tuple[int, int]]] = None         # where the last letter stood
    for i in range(text_page.count_chars()):
        ch = text_page.get_text_range(i, 1)
        if ch in ("\r", "\n", "") or ch.isspace() or ch in _HYPHEN_MARKS:
            if cell:
                text = "" if ch in _HYPHEN_MARKS else " "
                cell[0].texts[cell[1]] = cell[0].texts.get(cell[1], "") + text
            elif ch in ("\r", "\n", ""):
                finish()
            else:
                chars.append(ch)
                if ch in _HYPHEN_MARKS:
                    finish()
            continue
        box = _box(page, text_page.get_charbox(i))
        x, y = (box[0] + box[2]) / 2 * k, (height - (box[1] + box[3]) / 2) * k
        before, cell = cell, next(((g, p) for g in tables for p in [g.find(x, y)] if p), None)
        if cell:
            if not before:
                finish()
            cell[0].put(cell[1], ch, box[0] * k, box[2] * k)
        else:
            if before:
                finish()
            chars.append(ch)
            boxes.append(box)
    finish()
    return lines


def _reflow(lines: List[_Line], page: Sequence[_Line] = ()) -> List[Block]:
    """page: all its lines, to tell what is usual there."""
    if not lines:
        return []
    page = page or lines
    body = statistics.median(ln.height for ln in page)
    left = min(ln.left for ln in page)
    right = max(ln.right for ln in page)
    gaps = [a.bottom - b.top for a, b in zip(page, page[1:])]
    usual_gap = statistics.median(gaps) if gaps else 0.0
    blocks: List[Block] = []
    previous: Optional[_Line] = None
    for line in lines:
        bullet, number = _BULLET.match(line.text), _NUMBER.match(line.text)
        centred = (line.left - left > 0.12 * (right - left)
                   and abs((line.left - left) - (right - line.right)) < 0.1 * (right - left))
        heading = len(line.text) < 80 and line.height > 1.25 * body
        starts_new = previous is None or (
            previous.bottom - line.top > usual_gap + 0.6 * body        # extra space
            or previous.right < right - 0.2 * (right - left)           # short last line
            or line.left - left > 0.6 * body and previous.left - left < 0.3 * body)  # indent
        if heading:
            blocks.append(Block(Kind.HEADING, [Span(line.text)], level=1 if centred else 2,
                                align=Align.CENTER if centred else Align.LEFT))
        elif bullet or number:
            m = bullet or number
            blocks.append(Block(Kind.LIST_ITEM, [Span(m.group(2))],
                                marker=number.group(1) if number else ""))
        elif starts_new or blocks[-1].kind is Kind.HEADING:
            blocks.append(Block(Kind.PARAGRAPH, [Span(line.text)],
                                align=Align.CENTER if centred else Align.LEFT, indent=not centred))
        else:
            blocks[-1].spans = [Span(_append(blocks[-1].text, line.text))]
        previous = line
    return blocks


def _append(text: str, line: str) -> str:
    """Join wrapped lines, undoing hyphenation."""
    if re.search(r"[а-яёa-z]-$", text) and re.match(r"[а-яёa-z]", line):
        return text[:-1] + line
    if text.endswith(_HYPHEN_MARKS):
        return text[:-1] + line
    return f"{text} {line}"


def trace_page(data: bytes, page: int, width: float, height: float
               ) -> Tuple[List[List[Tuple[float, float]]], float]:
    """One PDF page as centre-line strokes, scaled to fit the sheet (mm).

    Returns the strokes and the scale that was applied.
    """
    import numpy as np

    from ..fonts.centerline import trace_centerline

    with open_pdf(data) as doc:
        index = select_pages(len(doc), [page])[0]
        pdf_page = doc[index]
        w_pt, h_pt = pdf_page.get_size()
        bitmap = pdf_page.render(scale=_TRACE_DPI / 72, grayscale=True)
        gray = np.asarray(bitmap.to_numpy()).reshape(bitmap.height, bitmap.width, -1)[:, :, 0]
        mask = gray < 140
    if not mask.any():
        raise DocumentError("the PDF page is empty")
    mm_per_px = 25.4 / _TRACE_DPI
    scale = min(width / (w_pt * 25.4 / 72), height / (h_pt * 25.4 / 72), 1.0)
    k = mm_per_px * scale
    strokes = trace_centerline(mask)
    return [[(float(x) * k, float(y) * k) for x, y in s] for s in strokes if len(s)], scale
