"""Note sources (text, Markdown, Word, PDF) -> a common block model."""

from __future__ import annotations

import os
from typing import List, Optional, Sequence

from .docx import parse_docx
from .markdown import parse_markdown
from .model import Align, Block, DocumentError, Kind, Span, paragraph
from .pdf import parse_pdf
from .plain import parse_plain

__all__ = ["Align", "Block", "DocumentError", "Kind", "Span", "load_document", "paragraph",
           "parse_docx", "parse_markdown", "parse_pdf", "parse_plain", "parse_text"]

TEXT_EXTENSIONS = {".txt": "plain", ".text": "plain", ".md": "markdown", ".markdown": "markdown"}


def parse_text(text: str, fmt: str = "markdown") -> List[Block]:
    if fmt not in ("plain", "markdown"):
        raise DocumentError(f"unknown text format: {fmt}")
    return parse_markdown(text) if fmt == "markdown" else parse_plain(text)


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
    """Parse by file extension; ``pages`` (1-based) applies to PDF."""
    ext = os.path.splitext(filename)[1].lower()
    if ext in TEXT_EXTENSIONS:
        return parse_text(decode_text(data), TEXT_EXTENSIONS[ext])
    if ext == ".docx":
        return parse_docx(data)
    if ext == ".pdf":
        return parse_pdf(data, pages)
    raise DocumentError(f"unsupported file type: {ext or filename}")
