"""Word .docx -> blocks, using only the standard library."""

from __future__ import annotations

import io
import posixpath
import re
import zipfile
import zlib
from dataclasses import dataclass, field, replace
from typing import Dict, Iterator, List, Optional, Sequence, Tuple, Union
from xml.etree import ElementTree as ET

from .model import Align, Block, Cell, DocumentError, Kind, Picture, Span, Spans
from .omml import M as _M, children, formula, is_properties, symbol
from .tables import make_table

_W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
_R = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
_A = "{http://schemas.openxmlformats.org/drawingml/2006/main}"
_WP = "{http://schemas.openxmlformats.org/drawingml/2006/wordprocessingDrawing}"
_PIC = "{http://schemas.openxmlformats.org/drawingml/2006/picture}"
_WPS = "{http://schemas.microsoft.com/office/word/2010/wordprocessingShape}"
_WPG = "{http://schemas.microsoft.com/office/word/2010/wordprocessingGroup}"
_WPC = "{http://schemas.microsoft.com/office/word/2010/wordprocessingCanvas}"
_SVG = "{http://schemas.microsoft.com/office/drawing/2016/SVG/main}"
_VML = "{urn:schemas-microsoft-com:vml}"
_OLE = "{urn:schemas-microsoft-com:office:office}OLEObject"
_MAX_XML = 64 * 1024 * 1024
_MAX_PICTURE = 32 * 1024 * 1024
_MAX_PICTURES = 128 * 1024 * 1024
_READABLE = (".png", ".jpg", ".jpeg", ".gif", ".bmp", ".tif", ".tiff", ".webp")
_LEAST, _MOST = 3.0, 5000.0         # mm: smaller pictures are points and dashes, a larger width is nonsense
_CAPTIONS = ("caption", "название объекта")
_OBJECTS = (_OLE, f"{_W}objectEmbed")
_BROKEN = (zipfile.BadZipFile, zlib.error, KeyError, ET.ParseError, EOFError, OSError, RuntimeError)


def parse_docx(data: bytes) -> List[Block]:
    try:
        z = zipfile.ZipFile(io.BytesIO(data))
        root = _xml(z, "word/document.xml")
        styles = _style_names(z)
        ordered = _ordered_lists(z)
    except _BROKEN as e:
        raise DocumentError(f"not a readable .docx file: {e}") from None
    body = root.find(f"{_W}body")
    try:
        return _Reader(styles, ordered, _Pictures(z)).read(body if body is not None else root)
    except RecursionError:
        raise DocumentError("not a readable .docx file: too deeply nested") from None


def _xml(z: zipfile.ZipFile, name: str) -> ET.Element:
    info = z.getinfo(name)
    if info.file_size > _MAX_XML:
        raise DocumentError(f"{name} is too large")
    raw = z.read(name)
    if b"<!DOCTYPE" in raw[:2048] or b"<!ENTITY" in raw:
        raise DocumentError(f"{name} contains entity declarations")
    try:
        return ET.fromstring(raw)
    except (LookupError, ValueError) as e:      # an encoding nobody knows
        raise ET.ParseError(str(e)) from None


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


class _Pictures:
    """The files of the package that paragraphs refer to; nothing outside of it."""

    def __init__(self, z: zipfile.ZipFile) -> None:
        self.z = z
        self.room = _MAX_PICTURES
        self.read: Dict[str, bytes] = {}
        self.targets: Dict[str, str] = {}
        try:
            rels = _xml(z, "word/_rels/document.xml.rels")
        except _BROKEN:
            return
        for rel in rels.iter():
            part = _part(rel.get("Target", ""))
            if part and rel.get("TargetMode", "").lower() != "external":
                self.targets[rel.get("Id", "")] = part

    def picture(self, ids: Sequence[str], width: Optional[float]) -> Optional[Picture]:
        """The first one that can be drawn."""
        names = [self.targets[i] for i in ids if i in self.targets]
        for endings in (_READABLE, (".svg",)):
            for name in names:
                data = self._data(name) if name.lower().endswith(endings) else b""
                if data:
                    return Picture(posixpath.basename(name), data, width)
        return None

    def _data(self, name: str) -> bytes:
        if name not in self.read:
            try:
                size = self.z.getinfo(name).file_size
                self.read[name] = self.z.read(name) if size <= min(_MAX_PICTURE, self.room) else b""
            except _BROKEN:
                self.read[name] = b""
            self.room -= len(self.read[name])
        return self.read[name]


def _part(target: str) -> str:
    """The name of a part in the package; nothing if it would leave it."""
    if not target or "\\" in target or "\0" in target or target.startswith("//") or re.match(r"[A-Za-z][\w+.-]*:", target):
        return ""
    name = posixpath.normpath(posixpath.join("word", target))
    return "" if name.startswith("..") else name.lstrip("/")


@dataclass
class _Flow:
    """What a paragraph says, in its order; a block in it is a formula on a line of its own."""
    align: Align = Align.LEFT
    parts: List[Union[Span, Block]] = field(default_factory=list)
    after: List[Block] = field(default_factory=list)        # pictures and text boxes
    page_break: bool = False

    def inline(self, between: str) -> Spans:
        out: Spans = []
        for part in self.parts:
            if isinstance(part, Span):
                out.append(part)
                continue
            math = part.spans[0].math
            if out and not out[-1].text.endswith(between):
                out.append(Span(between))
            out += [Span(part.text, math=replace(math, display=False) if math else None), Span(between)]
        if self.parts and isinstance(self.parts[-1], Block):
            out.pop()
        return out


class _Reader:
    def __init__(self, styles: Dict[str, str], ordered: Dict[str, bool], pictures: _Pictures) -> None:
        self.styles = styles
        self.ordered = ordered
        self.pictures = pictures
        self.counters: Dict[tuple, int] = {}
        self.captions: List[Block] = []

    def read(self, body: ET.Element) -> List[Block]:
        blocks = self._blocks(body)
        captions = set(map(id, self.captions))
        for above, b in zip(blocks, blocks[1:]):
            if above.kind is Kind.PICTURE and id(b) in captions:
                b.align, b.indent = Align.CENTER, False
        return blocks

    def _blocks(self, body: ET.Element) -> List[Block]:
        out: List[Block] = []
        for el in _unwrapped(body):
            if el.tag in _PARAGRAPHS:
                out += self._paragraph(_as_paragraph(el))
            elif el.tag == f"{_W}tbl":
                pictures: List[Block] = []
                out += [self._table(el, pictures), *pictures]
        while out and out[-1].kind is Kind.BLANK:
            out.pop()
        return out

    def _paragraph(self, p: ET.Element) -> List[Block]:
        flow = self._flow(p)
        out = [Block(Kind.PAGE_BREAK)] if flow.page_break else []
        spans = flow.inline(" ")
        if not _says(spans):
            return out + flow.after or [Block(Kind.BLANK)]
        props = p.find(f"{_W}pPr")
        level = self._heading(props)
        item = self._list_item(props, spans)
        if level:
            out.append(Block(Kind.HEADING, spans, level=level,
                             align=Align.CENTER if level == 1 else flow.align))
        elif item:
            out.append(item)
        else:
            paragraphs = _paragraphs(flow)
            if self._style(props) in _CAPTIONS:
                self.captions += paragraphs
            out += paragraphs
        return out + flow.after

    def _style(self, props: Optional[ET.Element]) -> str:
        style = props.find(f"{_W}pStyle") if props is not None else None
        return self.styles.get(style.get(f"{_W}val", ""), style.get(f"{_W}val", "").lower()) if style is not None else ""

    def _heading(self, props: Optional[ET.Element]) -> int:
        name = self._style(props)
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
        ref = num.find(f"{_W}numId")
        num_id = ref.get(f"{_W}val", "") if ref is not None else ""
        level = _number(num, "ilvl")
        marker = ""
        if self.ordered.get(num_id):
            key = (num_id, level)
            self.counters[key] = self.counters.get(key, 0) + 1
            for other in [k for k in self.counters if k[0] == num_id and k[1] > level]:
                del self.counters[other]
            marker = f"{self.counters[key]}."
        return Block(Kind.LIST_ITEM, spans, level=level, marker=marker)

    def _flow(self, p: ET.Element) -> _Flow:
        flow = _Flow(self._align(p.find(f"{_W}pPr")))
        self._walk(p, flow)
        return flow

    def _walk(self, parent: ET.Element, flow: _Flow) -> None:
        for el in children(parent):
            if el.tag == f"{_W}r":
                self._run(el, flow)
            elif el.tag == f"{_M}oMath":
                flow.parts += _math(el, False)
            elif el.tag == f"{_M}oMathPara":
                jc = el.find(f"{_M}oMathParaPr/{_M}jc")
                align = {"left": Align.LEFT, "right": Align.RIGHT}.get(jc.get(f"{_M}val", "") if jc is not None else "", Align.CENTER)
                flow.parts += [Block(Kind.PARAGRAPH, [span], align=align) for m in _formulas(el) for span in _math(m, True)]
            elif not is_properties(el):
                self._walk(el, flow)

    def _run(self, run: ET.Element, flow: _Flow) -> None:
        props = run.find(f"{_W}rPr")
        if _on(props, "vanish"):        # hidden text
            return
        fonts = props.find(f"{_W}rFonts") if props is not None else None
        font = fonts.get(f"{_W}ascii", "") if fonts is not None else ""
        text = ""
        for el in children(run):
            if el.tag == f"{_W}t":
                text += _readable(el.text or "", font)
            elif el.tag in (f"{_W}tab", f"{_W}ptab", f"{_W}br", f"{_W}cr"):
                flow.page_break |= el.tag == f"{_W}br" and el.get(f"{_W}type") == "page"
                text += " "
            elif el.tag == f"{_W}noBreakHyphen":
                text += "-"
            elif el.tag == f"{_W}sym":
                text += symbol(el.get(f"{_W}font", ""), el.get(f"{_W}char", ""))
            elif el.tag in (f"{_W}drawing", f"{_W}pict", f"{_W}object"):
                self._graphic(el, flow)
            elif len(el) and not is_properties(el):
                flow.parts += [_run_style(props, text)] if text else []
                text = ""
                self._walk(el, flow)
        if text:
            flow.parts.append(_run_style(props, text))

    def _graphic(self, el: ET.Element, flow: _Flow) -> None:
        """A drawing, a picture of VML or an embedded object."""
        found = list(_leaves(el, _Place()))
        objects = [leaf for leaf, _ in found if leaf.tag in _OBJECTS]
        if any(leaf.get("ProgID", leaf.get(f"{_W}progId", "")).lower().startswith("equation") for leaf in objects):
            flow.after.append(Block(Kind.PICTURE, marker="equation", align=flow.align))
            return
        if len(found) > len(objects) > 0:       # it is shown by a picture
            found = [(leaf, place) for leaf, place in found if leaf not in objects]
        for leaf, place in found:
            if leaf.tag == f"{_W}txbxContent":
                blocks = self._blocks(leaf)
                flow.after += blocks[next((i for i, b in enumerate(blocks) if b.kind is not Kind.BLANK), 0):]
            elif not place.tiny:
                width = place.width if place.width and place.width < _MOST else None
                picture = self.pictures.picture(_references(leaf), width)
                flow.after.append(Block(Kind.PICTURE, align=flow.align, picture=picture, marker="" if picture else "picture"))

    def _table(self, tbl: ET.Element, pictures: List[Block]) -> Block:
        """Pictures of its cells have no place in a table: they are put into the list."""
        rows: List[List[Optional[Cell]]] = []
        header = 0
        above: Dict[int, Cell] = {}         # cells that may go on in the next row, by column
        for tr in _unwrapped(tbl, f"{_W}tr"):
            props = tr.find(f"{_W}trPr")
            if props is not None and props.find(f"{_W}del") is not None:
                continue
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
                    cell = self._cell(tc, pictures)
                    cell.across = across
                    row += [cell, *[None] * (across - 1)]
                if merge is not None:
                    going[column] = cell
            above = going
            if props is not None and props.find(f"{_W}tblHeader") is not None and header == len(rows):
                header += 1
            rows.append(row)
        return make_table(rows, header)

    def _cell(self, tc: ET.Element, pictures: List[Block]) -> Cell:
        spans: Spans = []
        aligns: List[Align] = []
        for el in _unwrapped(tc):
            lines: List[Spans] = []
            if el.tag in _PARAGRAPHS:
                flow = self._flow(_as_paragraph(el))
                part = flow.inline("\n")
                if _says(part):
                    aligns.append(flow.align)
                if part or not flow.after:
                    lines.append(part)
                for b in flow.after:
                    if b.kind is Kind.PICTURE:
                        pictures.append(b)
                    else:
                        lines.append(_table_lines(b) if b.kind is Kind.TABLE else b.spans)
            elif el.tag == f"{_W}tbl":      # a table in a table: its rows as lines
                lines.append(_table_lines(self._table(el, pictures)))
            for line in lines:
                spans += ([Span("\n")] if spans else []) + line
        while spans and not spans[-1].text.strip():
            spans.pop()
        return Cell(spans, aligns[0] if aligns else Align.LEFT)


# ---- paragraphs --------------------------------------------------------------------------- #
_PARAGRAPHS = (f"{_W}p", f"{_M}oMath", f"{_M}oMathPara")
_WRAPPERS = {_W + tag for tag in ("sdt", "sdtContent", "customXml", "smartTag", "ins", "moveTo")}


def _unwrapped(parent: ET.Element, tag: str = "") -> Iterator[ET.Element]:
    """The children, also those inside content controls."""
    for el in children(parent):
        if el.tag in _WRAPPERS:
            yield from _unwrapped(el, tag)
        elif not tag or el.tag == tag:
            yield el


def _as_paragraph(el: ET.Element) -> ET.Element:
    """Formulas may also stand between the paragraphs."""
    if el.tag == f"{_W}p":
        return el
    p = ET.Element(f"{_W}p")
    p.append(el)
    return p


def _says(spans: Spans) -> bool:
    return bool("".join(s.text for s in spans).strip())


def _paragraphs(flow: _Flow) -> List[Block]:
    out: List[Block] = []
    part: Spans = []
    for n, item in enumerate([*flow.parts, None]):
        if isinstance(item, Span):
            part.append(item)
            continue
        if _says(part):
            out.append(Block(Kind.PARAGRAPH, part, align=flow.align, indent=flow.align is Align.LEFT and n == len(part)))
        out += [item] if item else []
        part = []
    return out


def _table_lines(table: Block) -> Spans:
    out: Spans = []
    for n, row in enumerate(table.rows):
        out += [Span("\n")] if n else []
        for i, cell in enumerate(cell for cell in row if cell):
            out += [Span("  ")] if i else []
            out += cell.spans
    return out


def _math(el: ET.Element, display: bool) -> List[Span]:
    math = formula(el, display)
    return [Span(math.text, math=math)] if math.text else []


def _formulas(el: ET.Element) -> Iterator[ET.Element]:
    for child in children(el):
        if child.tag == f"{_M}oMath":
            yield child
        else:
            yield from _formulas(child)


def _readable(text: str, font: str) -> str:
    """Signs of a symbol font, kept in the private area of Unicode."""
    if font.lower() not in ("symbol", "wingdings", "wingdings 2", "wingdings 3", "webdings"):
        return text
    return "".join(symbol(font, f"{ord(ch):x}") if 0xF000 <= ord(ch) <= 0xF0FF else ch for ch in text)


# ---- drawings ------------------------------------------------------------------------------- #
@dataclass(frozen=True)
class _Place:
    """The size of what is looked at, mm, and of a unit inside of its group."""
    width: Optional[float] = None
    height: Optional[float] = None
    unit: Optional[float] = None

    @property
    def tiny(self) -> bool:
        return self.width is not None and self.height is not None and max(self.width, self.height) < _LEAST


def _leaves(parent: ET.Element, place: _Place) -> Iterator[Tuple[ET.Element, _Place]]:
    """Pictures, text boxes and what cannot be drawn, with their sizes."""
    for el in children(parent):
        if el.tag in (f"{_W}txbxContent", f"{_VML}imagedata", *_OBJECTS) or el.tag.endswith("}contentPart"):
            yield el, place
        elif el.tag == f"{_PIC}pic":
            yield el, _inner(el.find(f"{_PIC}spPr/{_A}xfrm"), place)
        elif el.tag == f"{_A}graphicData" and not any(part.tag.startswith((_PIC, _WPS, _WPG, _WPC)) for part in children(el)):
            yield el, place             # a chart, a diagram
        else:
            yield from _leaves(el, _place(el, place))


def _place(el: ET.Element, place: _Place) -> _Place:
    extent = el.find(f"{_WP}extent")
    if extent is not None:
        return _Place(_length(extent.get("cx"), 1 / 36000), _length(extent.get("cy"), 1 / 36000))
    if el.tag.startswith(_VML):
        style = dict(re.findall(r"(?:^|;)\s*(width|height)\s*:\s*([\d.]+(?:pt|in|cm|mm|px|pc))", el.get("style", "")))
        sizes = [_length(style[k][:-2], _UNITS[style[k][-2:]]) if k in style else None for k in ("width", "height")]
        return _Place(*sizes) if any(sizes) else place
    if el.tag == f"{_WPC}wpc":
        return replace(place, unit=1 / 36000)
    if el.tag in (f"{_WPG}wgp", f"{_WPG}grpSp"):
        xfrm = el.find(f"{_WPG}grpSpPr/{_A}xfrm")
        own = _inner(xfrm, place)
        inside = _length(xfrm.find(f"{_A}chExt").get("cx")) if xfrm is not None and xfrm.find(f"{_A}chExt") is not None else None
        return replace(own, unit=own.width / inside if own.width and inside else None)
    return place


_UNITS = {"pt": 25.4 / 72, "in": 25.4, "cm": 10.0, "mm": 1.0, "px": 25.4 / 96, "pc": 25.4 / 6}


def _inner(xfrm: Optional[ET.Element], place: _Place) -> _Place:
    """The size of one in a group; one that stands alone is as large as its frame."""
    ext = xfrm.find(f"{_A}ext") if xfrm is not None and place.unit else None
    return place if ext is None else _Place(_length(ext.get("cx"), place.unit), _length(ext.get("cy"), place.unit), place.unit)


def _length(value: Optional[str], unit: Optional[float] = 1.0) -> Optional[float]:
    if not value or not unit or not re.fullmatch(r"\d{1,15}(\.\d*)?|\.\d+", value):
        return None
    return float(value) * unit


def _references(leaf: ET.Element) -> List[str]:
    """What it shows, the best first."""
    if leaf.tag == f"{_VML}imagedata":
        return [leaf.get(f"{_R}id", "")]
    blip = leaf.find(f"{_PIC}blipFill/{_A}blip")
    if blip is None:
        return []
    return [blip.get(f"{_R}embed", ""), *(svg.get(f"{_R}embed", "") for svg in blip.iter(f"{_SVG}svgBlip"))]


def _number(props: Optional[ET.Element], tag: str, default: int = 0) -> int:
    el = props.find(f"{_W}{tag}") if props is not None else None
    try:
        return min(200, max(0, int(el.get(f"{_W}val", "")))) if el is not None else default
    except ValueError:
        return default


def _on(props: Optional[ET.Element], tag: str) -> bool:
    el = props.find(f"{_W}{tag}") if props is not None else None
    return el is not None and el.get(f"{_W}val", "1") not in ("0", "false", "none", "off")


def _run_style(props: Optional[ET.Element], text: str) -> Span:
    def on(tag: str) -> bool:
        return _on(props, tag)

    vert = props.find(f"{_W}vertAlign") if props is not None else None
    shift = {"superscript": 1, "subscript": -1}.get(
        vert.get(f"{_W}val") if vert is not None else "", 0)
    return Span(text, underline=on("b") or on("u"), wavy=on("i"), strike=on("strike"), shift=shift)
