"""Word .docx -> blocks, using only the standard library."""

from __future__ import annotations

import io
import re
import zipfile
from typing import Dict, Iterator, List, Optional
from xml.etree import ElementTree as ET

from .model import Align, Block, Cell, DocumentError, Kind, Span, Spans
from .tables import make_table

_W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
_MAX_XML = 64 * 1024 * 1024


def parse_docx(data: bytes) -> List[Block]:
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            root = _xml(z, "word/document.xml")
            styles = _style_names(z)
            ordered = _ordered_lists(z)
    except (zipfile.BadZipFile, KeyError, ET.ParseError) as e:
        raise DocumentError(f"not a readable .docx file: {e}") from None
    body = root.find(f"{_W}body")
    return _Reader(styles, ordered).read(body if body is not None else root)


def _xml(z: zipfile.ZipFile, name: str) -> ET.Element:
    info = z.getinfo(name)
    if info.file_size > _MAX_XML:
        raise DocumentError(f"{name} is too large")
    raw = z.read(name)
    if b"<!DOCTYPE" in raw[:2048] or b"<!ENTITY" in raw:
        raise DocumentError(f"{name} contains entity declarations")
    return ET.fromstring(raw)


def _style_names(z: zipfile.ZipFile) -> Dict[str, str]:
    try:
        root = _xml(z, "word/styles.xml")
    except KeyError:
        return {}
    out = {}
    for style in root.iter(f"{_W}style"):
        name = style.find(f"{_W}name")
        if name is not None:
            out[style.get(f"{_W}styleId", "")] = name.get(f"{_W}val", "").lower()
    return out


def _ordered_lists(z: zipfile.ZipFile) -> Dict[str, bool]:
    """numId -> True for numbered lists, False for bullets."""
    try:
        root = _xml(z, "word/numbering.xml")
    except KeyError:
        return {}
    abstract = {}
    for a in root.iter(f"{_W}abstractNum"):
        fmt = a.find(f"{_W}lvl/{_W}numFmt")
        abstract[a.get(f"{_W}abstractNumId")] = fmt is not None and fmt.get(f"{_W}val") != "bullet"
    out = {}
    for n in root.iter(f"{_W}num"):
        ref = n.find(f"{_W}abstractNumId")
        out[n.get(f"{_W}numId", "")] = abstract.get(ref.get(f"{_W}val"), False) if ref is not None else False
    return out


class _Reader:
    def __init__(self, styles: Dict[str, str], ordered: Dict[str, bool]) -> None:
        self.styles = styles
        self.ordered = ordered
        self.counters: Dict[tuple, int] = {}
        self.blocks: List[Block] = []

    def read(self, body: ET.Element) -> List[Block]:
        for el in _unwrapped(body):
            if el.tag == f"{_W}p":
                self.blocks.extend(self._paragraph(el))
            elif el.tag == f"{_W}tbl":
                self.blocks.append(self._table(el))
        while self.blocks and self.blocks[-1].kind is Kind.BLANK:
            self.blocks.pop()
        return self.blocks

    def _paragraph(self, p: ET.Element) -> List[Block]:
        out: List[Block] = []
        if any(br.get(f"{_W}type") == "page" for br in p.iter(f"{_W}br")):
            out.append(Block(Kind.PAGE_BREAK))
        spans = self._spans(p)
        if not "".join(s.text for s in spans).strip():
            return out or [Block(Kind.BLANK)]
        props = p.find(f"{_W}pPr")
        level = self._heading(props)
        align = self._align(props)
        item = self._list_item(props, spans)
        if level:
            out.append(Block(Kind.HEADING, spans, level=level,
                             align=Align.CENTER if level == 1 else align))
        elif item:
            out.append(item)
        else:
            out.append(Block(Kind.PARAGRAPH, spans, align=align, indent=align is Align.LEFT))
        return out

    def _heading(self, props: Optional[ET.Element]) -> int:
        style = props.find(f"{_W}pStyle") if props is not None else None
        name = self.styles.get(style.get(f"{_W}val", ""), style.get(f"{_W}val", "").lower()) \
            if style is not None else ""
        if name == "title":
            return 1
        m = re.match(r"(?:heading|заголовок)\s*(\d)", name)
        return int(m.group(1)) if m else 0

    @staticmethod
    def _align(props: Optional[ET.Element]) -> Align:
        jc = props.find(f"{_W}jc") if props is not None else None
        value = jc.get(f"{_W}val") if jc is not None else ""
        return {"center": Align.CENTER, "right": Align.RIGHT, "end": Align.RIGHT}.get(value, Align.LEFT)

    def _list_item(self, props: Optional[ET.Element], spans: Spans) -> Optional[Block]:
        num = props.find(f"{_W}numPr") if props is not None else None
        if num is None:
            return None
        ref, lvl = num.find(f"{_W}numId"), num.find(f"{_W}ilvl")
        num_id = ref.get(f"{_W}val", "") if ref is not None else ""
        level = int(lvl.get(f"{_W}val", "0")) if lvl is not None else 0
        marker = ""
        if self.ordered.get(num_id):
            key = (num_id, level)
            self.counters[key] = self.counters.get(key, 0) + 1
            for other in [k for k in self.counters if k[0] == num_id and k[1] > level]:
                del self.counters[other]
            marker = f"{self.counters[key]}."
        return Block(Kind.LIST_ITEM, spans, level=level, marker=marker)

    @staticmethod
    def _spans(p: ET.Element) -> Spans:
        out: Spans = []
        for run in p.iter(f"{_W}r"):
            text = ""
            for el in run:
                if el.tag == f"{_W}t":
                    text += el.text or ""
                elif el.tag in (f"{_W}tab", f"{_W}br", f"{_W}cr"):
                    text += " "
                elif el.tag == f"{_W}noBreakHyphen":
                    text += "-"
            if text:
                out.append(_run_style(run.find(f"{_W}rPr"), text))
        return out

    def _table(self, tbl: ET.Element) -> Block:
        rows: List[List[Optional[Cell]]] = []
        header = 0
        above: Dict[int, Cell] = {}         # cells that may go on in the next row, by column
        for tr in _unwrapped(tbl, f"{_W}tr"):
            props = tr.find(f"{_W}trPr")
            row: List[Optional[Cell]] = [Cell() for _ in range(_number(props, "gridBefore"))]
            going: Dict[int, Cell] = {}
            for tc in _unwrapped(tr, f"{_W}tc"):
                tc_props = tc.find(f"{_W}tcPr")
                across = max(1, _number(tc_props, "gridSpan", 1))
                merge = tc_props.find(f"{_W}vMerge") if tc_props is not None else None
                column = len(row)
                if merge is not None and merge.get(f"{_W}val") != "restart" and column in above:
                    cell = above[column]
                    cell.down += 1
                    row += [None] * across
                else:
                    cell = self._cell(tc)
                    cell.across = across
                    row += [cell, *[None] * (across - 1)]
                if merge is not None:
                    going[column] = cell
            above = going
            if props is not None and props.find(f"{_W}tblHeader") is not None and header == len(rows):
                header += 1
            rows.append(row)
        return make_table(rows, header)

    def _cell(self, tc: ET.Element) -> Cell:
        spans: Spans = []
        aligns: List[Align] = []
        for el in _unwrapped(tc):
            if el.tag == f"{_W}p":
                part = self._spans(el)
                if "".join(s.text for s in part).strip():
                    aligns.append(self._align(el.find(f"{_W}pPr")))
            elif el.tag == f"{_W}tbl":      # a table in a table: its rows as lines
                part = [Span("\n".join("  ".join(c.text for c in row if c) for row in self._table(el).rows))]
            else:
                continue
            spans += ([Span("\n")] if spans else []) + part
        while spans and not spans[-1].text.strip():
            spans.pop()
        return Cell(spans, aligns[0] if aligns else Align.LEFT)


def _unwrapped(parent: ET.Element, tag: str = "") -> Iterator[ET.Element]:
    """The children, also those inside content controls."""
    for el in parent:
        if el.tag in (f"{_W}sdt", f"{_W}sdtContent", f"{_W}customXml"):
            yield from _unwrapped(el, tag)
        elif not tag or el.tag == tag:
            yield el


def _number(props: Optional[ET.Element], tag: str, default: int = 0) -> int:
    el = props.find(f"{_W}{tag}") if props is not None else None
    try:
        return min(200, max(0, int(el.get(f"{_W}val", "")))) if el is not None else default
    except ValueError:
        return default


def _run_style(props: Optional[ET.Element], text: str) -> Span:
    def on(tag: str) -> bool:
        el = props.find(f"{_W}{tag}") if props is not None else None
        return el is not None and el.get(f"{_W}val", "1") not in ("0", "false", "none")

    vert = props.find(f"{_W}vertAlign") if props is not None else None
    shift = {"superscript": 1, "subscript": -1}.get(
        vert.get(f"{_W}val") if vert is not None else "", 0)
    return Span(text, underline=on("b") or on("u"), wavy=on("i"), strike=on("strike"), shift=shift)
