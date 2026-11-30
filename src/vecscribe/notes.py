"""Note sources -> laid-out sheets."""

from __future__ import annotations

from dataclasses import dataclass
from typing import Any, Dict, List, Optional, Sequence, Tuple

from .document import Block, DocumentError, load_document, parse_text
from .document.drawing import DrawingOptions, draw_drawing, is_drawing
from .document.pdf import page_count, trace_page
from .document.photo import PhotoOptions, draw_photo, is_photo
from .fonts import StrokeFont
from .geometry import Orientation
from .layout.notebook import layout_note
from .layout.sheets import HandStyle, SheetSpec, make_sheet, make_style
from .profile import MachineProfile

Strokes = List[List[Tuple[float, float]]]


@dataclass(frozen=True)
class NoteOptions:
    sheet: SheetSpec
    style: HandStyle
    fonts: Sequence[StrokeFont]

    @classmethod
    def build(cls, sheet: str, overrides: Optional[Dict[str, Any]], style: Optional[Dict[str, Any]],
              fonts: Sequence[StrokeFont], profile: MachineProfile) -> "NoteOptions":
        """Everything outside the plotter's reach is off limits from the start."""
        spec = make_sheet(sheet, overrides or {})
        reach = Orientation(profile, spec.width, spec.height).reach_page
        return cls(spec.within(reach), make_style(style or {}), fonts)


@dataclass
class Note:
    sheets: List[Strokes]
    missing: List[str]
    spec: SheetSpec
    scale: Optional[float] = None       # of a drawing: 0.5 is 1:2

    @property
    def reach(self) -> Tuple[float, float, float, float]:
        s = self.spec
        return (s.min_left, s.min_top, s.width - s.min_right, s.height - s.min_bottom)


def note_from_blocks(blocks: Sequence[Block], options: NoteOptions) -> Note:
    result = layout_note(blocks, options.sheet, options.fonts, options.style)
    return Note([p.strokes for p in result.pages], result.missing, options.sheet)


def note_from_text(text: str, fmt: str, options: NoteOptions) -> Note:
    return note_from_blocks(parse_text(text, fmt), options)


def note_from_file(data: bytes, filename: str, options: NoteOptions,
                   pages: Optional[Sequence[int]] = None, trace: bool = False,
                   photo: Optional[PhotoOptions] = None,
                   drawing: Optional[DrawingOptions] = None) -> Note:
    """trace: copy the look of PDF pages instead of re-writing their text.
    drawing: take the lines of a PDF page as they are (DXF and SVG always are drawings)."""
    if is_drawing(filename, drawing is not None):
        return note_from_drawing(data, filename, drawing or DrawingOptions(), options, (pages or [1])[0])
    if is_photo(filename):
        return note_from_photo(data, photo or PhotoOptions(), options)
    if not trace:
        return note_from_blocks(load_document(data, filename, pages), options)
    if not filename.lower().endswith(".pdf"):
        raise DocumentError("only PDF pages can be traced")
    note = Note([], [], options.sheet)
    x0, y0, x1, y1 = note.reach
    for number in pages or range(1, page_count(data) + 1):
        strokes, _ = trace_page(data, number, x1 - x0, y1 - y0)
        note.sheets.append([[(x + x0, y + y0) for x, y in s] for s in strokes])
    return note


def note_from_photo(data: bytes, photo: PhotoOptions, options: NoteOptions) -> Note:
    note = Note([], [], options.sheet)
    x0, y0, x1, y1 = note.reach
    _place(note, *draw_photo(data, photo, x1 - x0, y1 - y0))
    return note


def note_from_drawing(data: bytes, filename: str, drawing: DrawingOptions, options: NoteOptions,
                      page: int = 1) -> Note:
    note = Note([], [], options.sheet)
    x0, y0, x1, y1 = note.reach
    drawn = draw_drawing(data, filename, drawing, options.fonts, x1 - x0, y1 - y0, page)
    note.scale, note.missing = drawn.scale, drawn.missing
    _place(note, drawn.strokes, drawn.width, drawn.height)
    return note


def _place(note: Note, strokes: Strokes, w: float, h: float) -> None:
    """One sheet: in the corner when writing starts at the zero, else in the middle."""
    x0, y0, x1, y1 = note.reach
    if not note.spec.from_zero:
        x0, y0 = (x0 + x1 - w) / 2, (y0 + y1 - h) / 2
    note.sheets.append([[(x + x0, y + y0) for x, y in s] for s in strokes])


def parse_page_list(text: str) -> Optional[List[int]]:
    """"1,3-5" -> [1, 3, 4, 5]; empty means all pages."""
    if not text.strip():
        return None
    out: List[int] = []
    for part in text.split(","):
        first, dash, last = part.strip().partition("-")
        try:
            lo, hi = int(first), int(last) if dash else int(first)
        except ValueError:
            raise DocumentError(f"bad page list: {text!r}") from None
        if not 1 <= lo <= hi <= 10000:
            raise DocumentError(f"bad page list: {text!r}")
        out.extend(range(lo, hi + 1))
    return out
