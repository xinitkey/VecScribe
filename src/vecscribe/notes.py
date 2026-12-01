"""Note sources -> laid-out sheets."""

from __future__ import annotations

from dataclasses import dataclass, field, replace
from typing import Any, Callable, Dict, List, Optional, Sequence, Tuple

from .document import Block, DocumentError, Kind, Places, load_document, parse_text_with_places
from .document.drawing import DrawingOptions, draw_drawing, is_drawing
from .document.pdf import page_count, trace_page
from .document.photo import PhotoOptions, chosen_mode, draw_photo, is_photo, open_photo
from .document.picture import draw_picture, is_fenced
from .fonts import StrokeFont
from .geometry import Orientation
from .layout.notebook import Element, WrittenWord, layout_note
from .layout.sheets import HandStyle, SheetSpec, make_sheet, make_style
from .profile import MachineProfile

Strokes = List[List[Tuple[float, float]]]


@dataclass(frozen=True)
class NoteOptions:
    sheet: SheetSpec
    style: HandStyle
    fonts: Sequence[StrokeFont]
    technical: Sequence[StrokeFont] = ()                # for drawings in the text
    pictures: Callable[[str], Optional[bytes]] = lambda name: None      # those a text mentions

    @classmethod
    def build(cls, sheet: str, overrides: Optional[Dict[str, Any]], style: Optional[Dict[str, Any]],
              fonts: Sequence[StrokeFont], profile: MachineProfile, technical: Sequence[StrokeFont] = (),
              pictures: Callable[[str], Optional[bytes]] = lambda name: None) -> "NoteOptions":
        """Everything outside the plotter's reach is off limits from the start."""
        spec = make_sheet(sheet, overrides or {})
        reach = Orientation(profile, spec.width, spec.height).reach_page
        return cls(spec.within(reach), make_style(style or {}), fonts, technical, pictures)


@dataclass
class Note:
    sheets: List[Strokes]
    missing: List[str]
    spec: SheetSpec
    scale: Optional[float] = None       # of a drawing: 0.5 is 1:2
    mode: Optional[str] = None          # how a photo is drawn, when that was left to the program
    left_out: Dict[str, int] = field(default_factory=dict)      # what the source has and the sheets have not
    problems: List[Dict[str, Any]] = field(default_factory=list)        # why a QR code or a graph is not drawn
    elements: List[Element] = field(default_factory=list)               # what can be stretched
    words: List[WrittenWord] = field(default_factory=list)
    places: Places = field(default_factory=dict)                        # the lines its blocks come from

    @property
    def reach(self) -> Tuple[float, float, float, float]:
        s = self.spec
        return (s.min_left, s.min_top, s.width - s.min_right, s.height - s.min_bottom)


def note_from_blocks(blocks: Sequence[Block], options: NoteOptions) -> Note:
    blocks = [_with_data(b, options) for b in blocks]
    result = layout_note(blocks, options.sheet, options.fonts, options.style,
                         lambda p, w, h: draw_picture(p, options.fonts if is_fenced(p.name) else options.technical or options.fonts, w, h))
    return Note([p.strokes for p in result.pages], result.missing, options.sheet, left_out=result.left_out, problems=result.problems,
                elements=result.elements, words=result.words)


def _with_data(b: Block, options: NoteOptions) -> Block:
    """The picture a text only mentions."""
    if not b.picture or b.picture.data or is_fenced(b.picture.name):
        return b
    data = options.pictures(b.picture.name)
    return replace(b, picture=replace(b.picture, data=data)) if data else b


def note_from_text(text: str, fmt: str, options: NoteOptions) -> Note:
    blocks, places = parse_text_with_places(text, fmt)
    note = note_from_blocks(blocks, options)
    note.places = places
    return note


def note_from_file(data: bytes, filename: str, options: NoteOptions,
                   pages: Optional[Sequence[int]] = None, trace: bool = False,
                   photo: Optional[PhotoOptions] = None,
                   drawing: Optional[DrawingOptions] = None, pictures: bool = True) -> Note:
    """pictures: also those in a document.  trace: copy the look of PDF pages instead of re-writing their text.
    drawing: take the lines of a PDF page as they are (DXF and SVG always are drawings)."""
    if is_drawing(filename, drawing is not None):
        return note_from_drawing(data, filename, drawing or DrawingOptions(), options, (pages or [1])[0])
    if is_photo(filename):
        return note_from_photo(data, photo or PhotoOptions(), options)
    if not trace:
        return note_from_blocks(with_pictures(load_document(data, filename, pages), pictures), options)
    if not filename.lower().endswith(".pdf"):
        raise DocumentError("only PDF pages can be traced")
    note = Note([], [], options.sheet)
    x0, y0, x1, y1 = note.reach
    for number in pages or range(1, page_count(data) + 1):
        strokes, _ = trace_page(data, number, x1 - x0, y1 - y0)
        note.sheets.append([[(x + x0, y + y0) for x, y in s] for s in strokes])
    return note


def with_pictures(blocks: Sequence[Block], wanted: bool) -> Sequence[Block]:
    return blocks if wanted else [b for b in blocks if b.kind is not Kind.PICTURE or b.marker == "equation"
                                  or b.picture and is_fenced(b.picture.name)]


def note_from_photo(data: bytes, photo: PhotoOptions, options: NoteOptions) -> Note:
    note = Note([], [], options.sheet)
    x0, y0, x1, y1 = note.reach
    strokes, w, h = draw_photo(data, photo, x1 - x0, y1 - y0)
    x, y = _place(note, strokes, w, h)
    grown = 100.0 / photo.size
    note.elements.append(Element("photo", 0, 0, x, y, w, h, "left" if note.spec.from_zero else "center", w * grown / 10, w * grown, h * grown))
    note.mode = chosen_mode(open_photo(data), photo) if photo.mode == "auto" else None
    return note


def note_from_drawing(data: bytes, filename: str, drawing: DrawingOptions, options: NoteOptions,
                      page: int = 1) -> Note:
    note = Note([], [], options.sheet)
    x0, y0, x1, y1 = note.reach
    drawn = draw_drawing(data, filename, drawing, options.fonts, x1 - x0, y1 - y0, page)
    note.scale, note.missing = drawn.scale, drawn.missing
    _place(note, drawn.strokes, drawn.width, drawn.height)
    return note


def _place(note: Note, strokes: Strokes, w: float, h: float) -> Tuple[float, float]:
    """One sheet: in the corner when writing starts at the zero, else in the middle."""
    x0, y0, x1, y1 = note.reach
    if not note.spec.from_zero:
        x0, y0 = (x0 + x1 - w) / 2, (y0 + y1 - h) / 2
    note.sheets.append([[(x + x0, y + y0) for x, y in s] for s in strokes])
    return x0, y0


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
