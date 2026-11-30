"""Plain text: every line is a paragraph."""

from __future__ import annotations

import re
from typing import List, Optional, Tuple

from .model import Align, Block, Kind, paragraph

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
        for line in page.split("\n"):
            aligned = split_alignment(line)
            if aligned:
                blocks.append(paragraph(aligned[0], align=aligned[1]))
            elif line.strip():
                blocks.append(paragraph(line.strip(), indent=True))
            else:
                blocks.append(Block(Kind.BLANK))
    while blocks and blocks[-1].kind is Kind.BLANK:
        blocks.pop()
    return blocks
