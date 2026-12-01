"""Markdown subset used in notes -> blocks.

Headings, paragraphs, nested lists, task lists, quotes, fenced code, rules,
tables, pictures, fenced ```qr and ```graph; inline bold (drawn underlined), italic (wavy underline), strike, code,
links, ``$math$``, and "-> text <-" / "-> text ->" for centre / right.
"""

from __future__ import annotations

import re
from typing import Dict, List, Optional, Tuple

from .mathtext import math_spans
from .model import Align, Block, Kind, Span, Spans
from .picture import fenced_align, fenced_picture, picture_line
from .plain import split_alignment
from .tables import table_at

_HEADING = re.compile(r"^ {0,3}(#{1,6})\s+(.*?)\s*#*\s*$")
_RULE = re.compile(r"^ {0,3}([-*_])(?:\s*\1){2,}\s*$")
_FENCE = re.compile(r"^ {0,3}(```+|~~~+)")
Places = Dict[int, Tuple[int, int]]          # of a block: its first line and the one after its last
_ITEM = re.compile(r"^(\s*)([-*+]|\d{1,3}[.)])\s+(.*)$")
_TASK = re.compile(r"^\[([ xXхХ])\]\s+(.*)$")
_QUOTE = re.compile(r"^ {0,3}((?:>\s?)+)(.*)$")
_DISPLAY = re.compile(r"^\s*\$\$(.*)$")
_PAGE_BREAK = re.compile(r"^\s*(\\newpage|\\pagebreak|<!--\s*pagebreak\s*-->)\s*$", re.I)

_MAX_FORMULA = 60       # lines
_SIZE = re.compile(r"^\s*(?:\{\s*size\s*=\s*(\d{2,3})\s*%?\s*\})?\s*$")         # after $$: a formula in percent of its usual size
SMALLEST, LARGEST = 0.5, 4.0

_INLINE = re.compile(
    r"(?P<esc>\\[\\`*_{}\[\]()#+\-.!|>~$])"
    r"|(?P<code>`+)(?P<codetext>.+?)(?P=code)"
    r"|(?:(?<!\d)|(?=\$[\^_]))\$\$?(?=[^\s$])(?P<math>[^$\n]*[^\s$])\$\$?(?!\d)"       # "5$ and 10$" is money
    r"|!?\[(?P<link>[^\]]*)\]\((?:[^()\s]|\([^()]*\))*(?:\s+\"[^\"]*\")?\)"
    r"|<(?P<auto>https?://[^>\s]+)>"
    r"|(?P<both>\*\*\*|___)(?=\S)(?P<bothtext>.+?)(?<=\S)(?P=both)"
    r"|(?P<bold>\*\*|__)(?=\S)(?P<boldtext>.+?)(?<=\S)(?P=bold)"
    r"|(?P<strike>~~)(?=\S)(?P<striketext>.+?)(?<=\S)~~"
    r"|(?P<it>\*|(?<!\w)_)(?=\S)(?P<ittext>.+?)(?<=\S)(?P=it)(?!\w)"
)


def parse_inline(text: str, base: Span = Span("")) -> Spans:
    spans: Spans = []

    def plain(chunk: str) -> None:
        if chunk:
            spans.append(base.styled(text=chunk))

    pos = 0
    for m in _INLINE.finditer(text):
        plain(text[pos:m.start()])
        pos = m.end()
        if m.group("esc"):
            plain(m.group("esc")[1])
        elif m.group("code"):
            plain(m.group("codetext").strip() or m.group("codetext"))
        elif m.group("math"):
            spans.extend(s.styled(underline=base.underline, strike=base.strike)
                         for s in math_spans(m.group("math")))
        elif m.group("link") is not None:
            spans.extend(parse_inline(m.group("link"), base))
        elif m.group("auto"):
            plain(m.group("auto"))
        elif m.group("both"):
            spans.extend(parse_inline(m.group("bothtext"), base.styled(underline=True, wavy=True)))
        elif m.group("bold"):
            spans.extend(parse_inline(m.group("boldtext"), base.styled(underline=True)))
        elif m.group("strike"):
            spans.extend(parse_inline(m.group("striketext"), base.styled(strike=True)))
        else:
            spans.extend(parse_inline(m.group("ittext"), base.styled(wavy=True)))
    plain(text[pos:])
    return spans


class _Parser:
    def __init__(self, text: str) -> None:
        text = text.replace("\r\n", "\n").replace("\r", "\n").replace("\t", "    ")
        self.lines = text.split("\n")
        self.comma = bool(re.search("[а-яё]", text, re.I))     # the decimal sign
        self.i = 0
        self.blocks: List[Block] = []
        self.places: Places = {}
        self.buffer: List[str] = []
        self.list_indents: List[int] = []

    def run(self) -> List[Block]:
        while self.i < len(self.lines):
            line, known = self.i, len(self.blocks)
            self._line(self.lines[self.i])
            for n in range(known, len(self.blocks)):
                self.places.setdefault(n, (line, self.i))
            if known == len(self.blocks) and known and not self.buffer and self.lines[line].strip():
                self.places[known - 1] = (self.places[known - 1][0], self.i)        # a list item goes on
        self._flush()
        return self.blocks

    def _flush(self) -> None:
        if not self.buffer:
            return
        joined = ""
        for line in self.buffer:
            hard = line.endswith("  ") or line.endswith("\\")
            joined += line.rstrip().rstrip("\\").strip() + ("\n" if hard else " ")
        first, self.buffer = self.i - len(self.buffer), []
        known = len(self.blocks)
        for n, part in enumerate(joined.strip().split("\n")):
            aligned = split_alignment(part)
            if aligned:
                self.blocks.append(Block(Kind.PARAGRAPH, parse_inline(aligned[0]), align=aligned[1]))
            elif part.strip():
                self.blocks.append(Block(Kind.PARAGRAPH, parse_inline(part.strip()), indent=n == 0))
        for n in range(known, len(self.blocks)):
            self.places[n] = (first, self.i)

    def _line(self, line: str) -> None:
        heading, item, quote = _HEADING.match(line), _ITEM.match(line), _QUOTE.match(line)
        if not line.strip():
            self._blank()
        elif _FENCE.match(line):
            self._code(_FENCE.match(line).group(1))
        elif _PAGE_BREAK.match(line):
            self._add(Block(Kind.PAGE_BREAK))
        elif heading:
            self._add(Block(Kind.HEADING, parse_inline(heading.group(2)),
                            level=len(heading.group(1)),
                            align=Align.CENTER if len(heading.group(1)) == 1 else Align.LEFT))
        elif _DISPLAY.match(line) and self._display(line):
            pass
        elif _RULE.match(line):
            self._add(Block(Kind.RULE))
        elif quote and not split_alignment(line):
            self._quote()
        elif item:
            self._item(item)
        elif table_at(self.lines, self.i, parse_inline):
            self._flush()
            self.list_indents = []
            block, self.i = table_at(self.lines, self.i, parse_inline)
            self.blocks.append(block)
        elif picture_line(line):
            caption, picture, align = picture_line(line)
            self._add(Block(Kind.PICTURE, parse_inline(caption), align=Align(align), picture=picture))
        elif line.strip() == "&nbsp;":
            self._add(Block(Kind.BLANK))
        elif split_alignment(line):
            self._flush()
            self.buffer.append(line)
            self.i += 1
            self._flush()
        elif self.list_indents and line.startswith(" ") and not self.buffer \
                and self.blocks and self.blocks[-1].kind is Kind.LIST_ITEM:
            self.blocks[-1].spans += [Span(" "), *parse_inline(line.strip())]
            self.i += 1
        else:
            self.list_indents = []
            self.buffer.append(line)
            self.i += 1

    def _add(self, block: Block) -> None:
        self._flush()
        self.list_indents = []
        self.blocks.append(block)
        self.i += 1

    def _blank(self) -> None:
        self._flush()
        self.i += 1
        previous = self.blocks[-1].kind if self.blocks else Kind.BLANK
        following = next((ln for ln in self.lines[self.i:] if ln.strip()), "")
        loose_list = previous is Kind.LIST_ITEM and _ITEM.match(following)
        # a blank line separates paragraphs; in a notebook the indent does that,
        # so keep the gap only around structure, not between plain paragraphs
        both_text = previous is Kind.PARAGRAPH and not _starts_block(following)
        if previous is not Kind.BLANK and following and not loose_list and not both_text and following.strip() != "&nbsp;":
            self.blocks.append(Block(Kind.BLANK))

    def _code(self, fence: str) -> None:
        self._flush()
        word, first = self.lines[self.i].strip()[len(fence):], len(self.blocks)
        self.i += 1
        while self.i < len(self.lines) and not self.lines[self.i].strip().startswith(fence):
            self.blocks.append(Block(Kind.CODE, [Span(self.lines[self.i])]))
            self.i += 1
        self.i += 1
        picture = fenced_picture(word, [b.text for b in self.blocks[first:]], self.comma)
        if picture:
            self.list_indents = []
            self.blocks[first:] = [Block(Kind.PICTURE, align=Align(fenced_align(picture)), picture=picture)]

    def _display(self, line: str) -> bool:
        """$$...$$ on lines of its own, with {size=150} after it."""
        parts: List[str] = []
        for n in range(self.i, min(self.i + _MAX_FORMULA, len(self.lines))):
            rest = self.lines[n] if n > self.i else _DISPLAY.match(line).group(1)
            inside, end, after = rest.partition("$$")
            parts.append(inside)
            if end:
                size = _SIZE.match(after)
                if not size or not "".join(parts).strip():
                    return False
                self._flush()
                self.list_indents = []
                scale = min(max(int(size.group(1)) / 100, SMALLEST), LARGEST) if size.group(1) else 1.0
                self.places[len(self.blocks)] = (self.i, n + 1)
                self.blocks.append(Block(Kind.PARAGRAPH, math_spans(" ".join(parts), True), align=Align.CENTER, scale=scale))
                self.i = n + 1
                return True
            if n > self.i and not rest.strip():
                return False
        return False

    def _quote(self) -> None:
        self._flush()
        parts: List[str] = []
        level = 1
        while self.i < len(self.lines):
            m = _QUOTE.match(self.lines[self.i])
            if not m:
                break
            level = max(level, m.group(1).count(">"))
            parts.append(m.group(2).strip())
            self.i += 1
        for chunk in "\n".join(parts).split("\n\n"):
            text = " ".join(chunk.split())
            if text:
                self.blocks.append(Block(Kind.QUOTE, parse_inline(text), level=level))

    def _item(self, m: "re.Match[str]") -> None:
        self._flush()
        indent = len(m.group(1))
        while self.list_indents and indent < self.list_indents[-1]:
            self.list_indents.pop()
        if not self.list_indents or indent > self.list_indents[-1]:
            self.list_indents.append(indent)
        task = _TASK.match(m.group(3))
        marker = m.group(2) if m.group(2)[0].isdigit() else ""
        self.blocks.append(Block(
            Kind.LIST_ITEM, parse_inline(task.group(2) if task else m.group(3)),
            level=len(self.list_indents) - 1, marker=marker,
            checked=(task.group(1) != " ") if task else None))
        self.i += 1


def _starts_block(line: Optional[str]) -> bool:
    return bool(line) and any(p.match(line) for p in (_HEADING, _RULE, _FENCE, _ITEM, _QUOTE)) \
        or bool(line and line.strip().startswith(("|", "<!-- table:", "&nbsp;", "![")))


def parse_markdown(text: str) -> List[Block]:
    return _Parser(text).run()


def parse_with_places(text: str) -> Tuple[List[Block], Places]:
    parser = _Parser(text)
    return parser.run(), parser.places
