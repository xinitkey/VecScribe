"""Plain text: every line is a paragraph, except in tables."""

from __future__ import annotations

import re
from typing import List, Optional, Tuple

from .model import Align, Block, Kind, Span, paragraph
from .tables import table_at

_ALIGNED = re.compile(r"^\s*->\s*(.+?)\s*(->|<-)\s*$")


def split_alignment(line: str) -> Optional[Tuple[str, Align]]:
    """"-> text <-" is centred, "-> text ->" is set to the right."""
    m = _ALIGNED.match(line)
    if not m:
        return None
    return m.group(1), Align.CENTER if m.group(2) == "<-" else Align.RIGHT


def parse_plain(text: str) -> List[Block]:
    blocks: List[Block] = []
    for page_no, page in enumerate(text.replace("\r\n", "\n").replace("\r", "\n").split("\f")):
        if page_no:
            blocks.append(Block(Kind.PAGE_BREAK))
        lines, i = page.split("\n"), 0
        while i < len(lines):
            line, table = lines[i], table_at(lines, i, lambda t: [Span(t)] if t else [])
            i += 1
            aligned = split_alignment(line)
            if table:
                block, i = table
                blocks.append(block)
            elif aligned:
                blocks.append(paragraph(aligned[0], align=aligned[1]))
            elif line.strip():
                blocks.append(paragraph(line.strip(), indent=True))
            else:
                blocks.append(Block(Kind.BLANK))
    while blocks and blocks[-1].kind is Kind.BLANK:
        blocks.pop()
    return blocks
