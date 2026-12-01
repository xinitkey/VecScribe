"""Note sources (text, Markdown, Word, spreadsheets, PDF) -> a common block model."""

from __future__ import annotations

import os
from dataclasses import replace
from typing import Callable, List, Optional, Sequence, Tuple

from .docx import parse_docx
from .markdown import Places, parse_markdown, parse_with_places
from .model import Align, Block, DocumentError, Kind, Picture, Span, paragraph
from .pdf import parse_pdf
from .picture import is_fenced
from .plain import parse_plain
from .spreadsheet import parse_csv, parse_ods, parse_xlsx
from .writer import to_markdown

__all__ = ["Align", "Block", "DocumentError", "Kind", "Span", "file_as_text", "load_document", "paragraph",
           "parse_docx", "parse_markdown", "parse_pdf", "parse_plain", "parse_text", "to_markdown"]

TEXT_EXTENSIONS = {".txt": "plain", ".text": "plain", ".md": "markdown", ".markdown": "markdown"}


def parse_text(text: str, fmt: str = "markdown") -> List[Block]:
    if fmt not in ("plain", "markdown"):
        raise DocumentError(f"unknown text format: {fmt}")
    return parse_markdown(text) if fmt == "markdown" else parse_plain(text)


def parse_text_with_places(text: str, fmt: str = "markdown") -> Tuple[List[Block], Places]:
    """Also the lines every block comes from."""
    return parse_with_places(text) if fmt == "markdown" else (parse_text(text, fmt), {})


def decode_text(data: bytes) -> str:
    """UTF-8 (with or without BOM), UTF-16 with BOM, else Windows-1251."""
    if data[:2] in (b"\xff\xfe", b"\xfe\xff"):
        return data.decode("utf-16", "replace")
    try:
        return data.decode("utf-8-sig")
    except UnicodeDecodeError:
        return data.decode("cp1251", "replace")


def load_document(data: bytes, filename: str,
                  pages: Optional[Sequence[int]] = None) -> List[Block]:
    """Parse by file extension; ``pages`` (1-based) applies to PDF and to the sheets of a book."""
    ext = os.path.splitext(filename)[1].lower()
    if ext in TEXT_EXTENSIONS:
        return parse_text(decode_text(data), TEXT_EXTENSIONS[ext])
    if ext == ".docx":
        return parse_docx(data)
    if ext in (".xlsx", ".xlsm"):
        return parse_xlsx(data, pages)
    if ext == ".ods":
        return parse_ods(data, pages)
    if ext in (".csv", ".tsv"):
        return parse_csv(decode_text(data), tabs=ext == ".tsv")
    if ext in (".xls", ".doc"):
        raise DocumentError(f"old {ext} files are not read: save it as {ext}x", "file_old", ext=ext)
    if ext == ".pdf":
        return parse_pdf(data, pages)
    raise DocumentError(f"unsupported file type: {ext or filename}")


def file_as_text(data: bytes, filename: str, pages: Optional[Sequence[int]] = None,
                 keep: Optional[Callable[[Picture], str]] = None) -> Tuple[str, str]:
    """What ``load_document`` reads, as a text that gives the same note, and its format.
    keep: stores a picture and tells the name the text mentions it by; without it there are none."""
    ext = os.path.splitext(filename)[1].lower()
    if ext in TEXT_EXTENSIONS:
        return decode_text(data).replace("\r\n", "\n"), TEXT_EXTENSIONS[ext]
    blocks = load_document(data, filename, pages)
    if not keep:
        blocks = [b for b in blocks if b.kind is not Kind.PICTURE or b.picture and is_fenced(b.picture.name)]
    else:
        blocks = [replace(b, picture=replace(b.picture, name=keep(b.picture), data=b""))
                  if b.picture and not is_fenced(b.picture.name) else b for b in blocks]
    return to_markdown(blocks), "markdown"
