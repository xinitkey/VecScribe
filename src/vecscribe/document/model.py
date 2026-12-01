"""What a note is made of, independent of where it came from."""

from __future__ import annotations

from dataclasses import dataclass, field, replace
from enum import Enum
from typing import Any, List, Optional, Tuple

from .formula import Formula


class DocumentError(ValueError):
    """The source cannot be read as a note; code and values are for translations."""

    def __init__(self, message: str, code: Optional[str] = None, **values: Any) -> None:
        super().__init__(message)
        self.code, self.values = code, values


class Align(str, Enum):
    LEFT = "left"
    CENTER = "center"
    RIGHT = "right"


class Kind(str, Enum):
    PARAGRAPH = "paragraph"
    HEADING = "heading"
    LIST_ITEM = "list_item"
    QUOTE = "quote"
    CODE = "code"
    RULE = "rule"
    TABLE = "table"
    PICTURE = "picture"
    BLANK = "blank"
    PAGE_BREAK = "page_break"


@dataclass(frozen=True)
class Span:
    """A run of text with one style.  shift: 1 superscript, -1 subscript."""
    text: str
    underline: bool = False     # bold in the source
    wavy: bool = False          # italic in the source
    strike: bool = False
    shift: int = 0
    math: Optional[Formula] = None      # drawn instead of the text, which says the same in one line

    def styled(self, **kw) -> "Span":
        return replace(self, **kw)


Spans = List[Span]


@dataclass
class Cell:
    """A cell of a table; a line feed in its text begins a new line."""
    spans: Spans = field(default_factory=list)
    align: Align = Align.LEFT
    across: int = 1             # columns and rows it takes
    down: int = 1

    @property
    def text(self) -> str:
        return "".join(s.text for s in self.spans)


@dataclass(frozen=True)
class Picture:
    """A photo or a drawing standing in the text."""
    name: str                           # of its file; the ending tells what it is
    data: bytes = field(default=b"", repr=False)
    width: Optional[float] = None       # mm; None: as in the source, or what there is room for
    options: Tuple[Tuple[str, str], ...] = ()       # how it is drawn: ("mode", "waves"), ...


@dataclass
class Block:
    kind: Kind
    spans: Spans = field(default_factory=list)
    level: int = 0                          # heading level, list/quote depth
    marker: str = ""                        # list marker, e.g. "1."
    checked: Optional[bool] = None          # task list item
    align: Align = Align.LEFT
    indent: bool = False                    # first-line indent
    scale: float = 1.0                      # of a formula on a line of its own
    # table: all rows equally long, None where another cell reaches over
    rows: List[List[Optional[Cell]]] = field(default_factory=list)
    header: int = 0                         # rows repeated on the next sheet
    widths: List[Optional[float]] = field(default_factory=list)     # of the columns, mm
    # picture: its spans are the caption; without one nothing can be drawn and the
    # marker tells what it was: "picture" or "equation" (of an old editor)
    picture: Optional[Picture] = None

    @property
    def text(self) -> str:
        return "".join(s.text for s in self.spans)


def paragraph(text: str, **kw) -> Block:
    return Block(Kind.PARAGRAPH, [Span(text)], **kw)
