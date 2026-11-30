"""PDF -> text blocks (to be re-written by hand) or traced strokes (a copy)."""

from __future__ import annotations

import re
import statistics
from dataclasses import dataclass
from typing import List, Optional, Sequence, Tuple

from .model import Align, Block, DocumentError, Kind, Span

_BULLET = re.compile(r"^\s*([•▪◦‣●○■–—*-])\s+(.*)$")
_NUMBER = re.compile(r"^\s*(\d{1,3}[.)])\s+(.*)$")
_TRACE_DPI = 200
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
            blocks.extend(_reflow(_page_lines(doc[index])))
    if not any(b.text.strip() for b in blocks):
        raise DocumentError("the PDF has no text layer (a scan?): import it as a traced page")
    return blocks


def _page_lines(page) -> List[_Line]:
    """Lines in reading order, from pdfium's character stream.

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

    for i in range(text_page.count_chars()):
        ch = text_page.get_text_range(i, 1)
        if ch in ("\r", "\n", ""):
            finish()
            continue
        chars.append(ch)
        if ch in _HYPHEN_MARKS:
            finish()
        elif not ch.isspace():
            boxes.append(text_page.get_charbox(i))
    finish()
    return lines


def _reflow(lines: List[_Line]) -> List[Block]:
    if not lines:
        return []
    body = statistics.median(ln.height for ln in lines)
    left = min(ln.left for ln in lines)
    right = max(ln.right for ln in lines)
    gaps = [a.bottom - b.top for a, b in zip(lines, lines[1:])]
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
