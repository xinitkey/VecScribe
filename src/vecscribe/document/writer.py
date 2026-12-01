"""Blocks -> Markdown, so that an opened file can be edited as a text."""

from __future__ import annotations

import re
from typing import Iterable, List

from .markdown import parse_inline
from .model import Align, Block, Kind, Span, Spans
from .picture import is_fenced, write_fenced, write_picture
from .tables import write_table

_SPECIAL = re.compile(r"([\\`*_\[\]~$])")
_BEGINS = re.compile(r"^(\s*)(#{1,6}\s|[-*+]\s|>|\d{1,3}[.)]\s|\||```|~~~|->|---)")


def to_markdown(blocks: Iterable[Block]) -> str:
    lines: List[str] = []
    previous = None
    for b in blocks:
        if b.kind is Kind.BLANK:
            lines += ["", "&nbsp;"]
        elif b.kind is Kind.PAGE_BREAK:
            lines += ["", "\\newpage"]
        elif b.kind is Kind.RULE:
            lines += ["", "---"]
        elif b.kind is Kind.HEADING:
            lines += ["", "#" * max(1, min(6, b.level)) + " " + _one_line(b.spans)]
        elif b.kind is Kind.LIST_ITEM:
            box = "" if b.checked is None else "[x] " if b.checked else "[ ] "
            lines += [] if previous is Kind.LIST_ITEM else [""]
            lines.append("   " * b.level + (b.marker or "-") + " " + box + _one_line(b.spans))
        elif b.kind is Kind.QUOTE:
            lines += ["", ">" * max(1, b.level) + " " + _one_line(b.spans)]
        elif b.kind is Kind.CODE:
            if previous is Kind.CODE:
                lines.pop()
            else:
                lines += ["", "```"]
            lines += [b.text, "```"]
        elif b.kind is Kind.PICTURE:
            if b.picture and is_fenced(b.picture.name):
                lines += ["", *write_fenced(b.picture)]
            elif b.picture:
                lines += ["", write_picture(b.picture, re.sub(r"[\[\]]", "", _one_line(b.spans)), b.align.value)]
        elif b.kind is Kind.TABLE:
            lines += ["", *write_table(b, inline)]
        elif len(b.spans) == 1 and b.spans[0].math and b.spans[0].math.display:
            lines += ["", f"$${b.spans[0].math.source}$$" + (f"{{size={100 * b.scale:.0f}}}" if b.scale != 1.0 else "")]
        else:
            text = _one_line(b.spans)
            if b.align is Align.LEFT:
                lines += ["", _BEGINS.sub(lambda m: m.group(1) + _quoted(m.group(2)), text)]
            else:
                lines += ["", f"-> {text} " + ("<-" if b.align is Align.CENTER else "->")]
        previous = b.kind
    return "\n".join(lines).strip("\n") + "\n"


def _quoted(mark: str) -> str:
    number = re.match(r"(\d{1,3})([.)])(\s)", mark)
    return f"{number.group(1)}\\{number.group(2)}{number.group(3)}" if number else "\\" + mark


def _one_line(spans: Spans) -> str:
    return re.sub(r"\s*\n\s*", " ", inline(spans)).strip()


def inline(spans: Spans) -> str:
    out = ""
    for span in _merged(spans):
        text = span.text
        if span.math:
            out += f"${span.math.source}$"
            continue
        if span.shift and text.strip():
            out += "$" + ("^" if span.shift > 0 else "_") + "{" + re.sub(r"[{}$\\]", "", text.strip()) + "}$"
            continue
        marks = "**" * span.underline + "*" * span.wavy + "~~" * span.strike
        inner = text.strip()
        if not inner or not marks:
            out += _escaped(text)
            continue
        ahead, behind = text[:len(text) - len(text.lstrip())], text[len(text.rstrip()):]
        close = "~~" * span.strike + "*" * span.wavy + "**" * span.underline
        out += ahead + marks + _escaped(inner) + close + behind
    return out


def _merged(spans: Spans) -> Spans:
    """Word cuts a sentence into many runs of the same style."""
    out: Spans = []
    for s in spans:
        if out and not s.math and out[-1].styled(text="") == s.styled(text=""):
            out[-1] = out[-1].styled(text=out[-1].text + s.text)
        else:
            out.append(s)
    return out


def _escaped(text: str) -> str:
    """Only where the text would be read as marks."""
    plain = [s for part in text.split("\n") for s in parse_inline(part)]
    if all(s == Span(s.text) for s in plain) and "".join(s.text for s in plain) == text.replace("\n", ""):
        return text
    return _SPECIAL.sub(r"\\\1", text)

