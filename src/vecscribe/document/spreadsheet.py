"""Spreadsheets (.xlsx, .ods, .csv, .tsv) -> one table per sheet, only the standard library.

What is taken over is what the program showed: the values that formulas had
when the file was saved, numbers and dates in their formats, merged cells.
"""

from __future__ import annotations

import csv
import datetime
import io
import math
import re
import zipfile
from dataclasses import dataclass, field
from decimal import ROUND_HALF_UP, Context, Decimal, InvalidOperation
from typing import Dict, List, Optional, Sequence, Tuple
from xml.etree import ElementTree as ET

from .model import Align, Block, Cell, DocumentError, Kind, Span
from .tables import MAX_CELLS, from_texts, header_rows, is_number, make_table, trimmed

_S = "{http://schemas.openxmlformats.org/spreadsheetml/2006/main}"
_R = "{http://schemas.openxmlformats.org/officeDocument/2006/relationships}"
_P = "{http://schemas.openxmlformats.org/package/2006/relationships}"
_MAX_XML = 64 * 1024 * 1024
_EXACT = Context(prec=60)       # figures before and after the comma
_ERRORS = {"#N/A": "#Н/Д", "#REF!": "#ССЫЛКА!", "#DIV/0!": "#ДЕЛ/0!", "#VALUE!": "#ЗНАЧ!", "#NAME?": "#ИМЯ?", "#NUM!": "#ЧИСЛО!"}


@dataclass
class _Sheet:
    name: str
    texts: Dict[Tuple[int, int], str] = field(default_factory=dict)
    aligns: Dict[Tuple[int, int], Align] = field(default_factory=dict)
    spans: Dict[Tuple[int, int], Tuple[int, int]] = field(default_factory=dict)     # down, across
    hidden_rows: set = field(default_factory=set)
    hidden_columns: set = field(default_factory=set)

    def put(self, r: int, c: int, text: str, align: Optional[Align] = None) -> None:
        text = text.replace("\r\n", "\n").strip()
        if not text:
            return
        if len(self.texts) >= MAX_CELLS:
            raise DocumentError("the sheet has too many cells", "sheet_large")
        self.texts[r, c] = text
        if align:
            self.aligns[r, c] = align

    def table(self) -> Optional[Block]:
        shown = [p for p in self.texts if p[0] not in self.hidden_rows and p[1] not in self.hidden_columns]
        if not shown:
            return None
        rows = [r for r in range(min(p[0] for p in shown), max(p[0] for p in shown) + 1) if r not in self.hidden_rows]
        columns = [c for c in range(min(p[1] for p in shown), max(p[1] for p in shown) + 1) if c not in self.hidden_columns]
        if len(rows) * len(columns) > MAX_CELLS:
            raise DocumentError("the sheet has too many cells", "sheet_large")
        grid: List[List[Optional[Cell]]] = []
        covered = set()
        for i, r in enumerate(rows):
            grid.append([])
            for j, c in enumerate(columns):
                if (i, j) in covered:
                    grid[-1].append(None)
                    continue
                text = self.texts.get((r, c), "")
                down, across = self.spans.get((r, c), (1, 1))
                down, across = sum(r <= x < r + down for x in rows), sum(c <= x < c + across for x in columns)
                covered |= {(i + a, j + b) for a in range(down) for b in range(across)}
                align = self.aligns.get((r, c)) or (Align.RIGHT if is_number(text) else Align.LEFT)
                grid[-1].append(Cell([Span(text)] if text else [], align, max(1, across), max(1, down)))
        return make_table(grid, header_rows([[c.text if c else "" for c in row] for row in grid]))


def _blocks(sheets: Sequence[_Sheet], pages: Optional[Sequence[int]]) -> List[Block]:
    if pages:
        bad = [p for p in pages if not 1 <= p <= len(sheets)]
        if bad:
            raise DocumentError(f"the book has {len(sheets)} sheets; no sheet {bad[0]}")
        sheets = [sheets[p - 1] for p in pages]
    tables = [(s, t) for s in sheets for t in [s.table()] if t]
    if not tables:
        raise DocumentError("the book is empty", "sheet_empty")
    out: List[Block] = []
    for sheet, table in tables:
        if len(tables) > 1:
            out += ([Block(Kind.BLANK)] if out else []) + [Block(Kind.HEADING, [Span(sheet.name)], level=2)]
        out.append(table)
    return out


# ---- CSV ------------------------------------------------------------------------------------- #
def parse_csv(text: str, tabs: bool = False) -> List[Block]:
    sample = "\n".join(text.splitlines()[:50])
    delimiter = "\t" if tabs else max(";,\t|", key=lambda d: _regular(sample, d))
    try:
        rows = trimmed([r for r in csv.reader(io.StringIO(text), delimiter=delimiter)])
    except csv.Error as e:
        raise DocumentError(f"cannot read the table: {e}", "sheet_unreadable") from None
    if not rows or not rows[0]:
        raise DocumentError("the table is empty", "sheet_empty")
    if len(rows) * len(rows[0]) > MAX_CELLS:
        raise DocumentError("the table has too many cells", "sheet_large")
    return [from_texts([[t.strip() for t in r] for r in rows])]


def _regular(sample: str, delimiter: str) -> float:
    """How much a character looks like the one between the columns."""
    counts = [len(r) - 1 for r in csv.reader(io.StringIO(sample), delimiter=delimiter) if r]
    usual = max(set(counts), key=counts.count) if counts else 0
    return usual and counts.count(usual) / len(counts) + min(usual, 20) / 100


# ---- XLSX -------------------------------------------------------------------------------------- #
def parse_xlsx(data: bytes, pages: Optional[Sequence[int]] = None) -> List[Block]:
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            return _blocks(_xlsx_sheets(z), pages)
    except (zipfile.BadZipFile, LookupError, ET.ParseError, ValueError, AttributeError, TypeError) as e:
        if isinstance(e, DocumentError):
            raise
        raise DocumentError(f"not a readable .xlsx file: {e}", "sheet_unreadable") from None


def _xml(z: zipfile.ZipFile, name: str) -> ET.Element:
    info = z.getinfo(name)
    if info.file_size > _MAX_XML:
        raise DocumentError(f"{name} is too large", "sheet_large")
    raw = z.read(name)
    if b"<!DOCTYPE" in raw[:2048] or b"<!ENTITY" in raw:
        raise DocumentError(f"{name} contains entity declarations", "sheet_unreadable")
    return ET.fromstring(raw)


def _xlsx_sheets(z: zipfile.ZipFile) -> List[_Sheet]:
    book = _xml(z, "xl/workbook.xml")
    links = {r.get("Id"): r.get("Target", "") for r in _xml(z, "xl/_rels/workbook.xml.rels").iter(f"{_P}Relationship")}
    shared = []
    if "xl/sharedStrings.xml" in z.namelist():
        shared = [_rich(si) for si in _xml(z, "xl/sharedStrings.xml").findall(f"{_S}si")]
    styles = _styles(z)
    props = book.find(f"{_S}workbookPr")
    since_1904 = props is not None and props.get("date1904") in ("1", "true")
    out = []
    for sheet in book.iter(f"{_S}sheet"):
        if sheet.get("state") in ("hidden", "veryHidden"):
            continue
        target = links.get(sheet.get(f"{_R}id"), "")
        path = target.lstrip("/") if target.startswith("/") else "xl/" + target
        if path in z.namelist() and "chartsheet" not in path:
            out.append(_xlsx_sheet(_xml(z, path), sheet.get("name", ""), shared, styles, since_1904))
    return out


def _xlsx_sheet(root: ET.Element, name: str, shared: List[str], styles, since_1904: bool) -> _Sheet:
    out = _Sheet(name)
    for col in root.iter(f"{_S}col"):
        if col.get("hidden") in ("1", "true"):
            out.hidden_columns |= set(range(int(col.get("min")) - 1, min(int(col.get("max")), 20_000)))
    last_row = -1
    for row in root.iter(f"{_S}row"):
        r = int(row.get("r", last_row + 2)) - 1
        last_row = r
        if row.get("hidden") in ("1", "true"):
            out.hidden_rows.add(r)
        c = -1
        for cell in row.findall(f"{_S}c"):
            place = _place(cell.get("r", ""))
            c = place[1] if place else c + 1
            fmt, align = styles[int(cell.get("s", 0))] if int(cell.get("s", 0)) < len(styles) else ("General", None)
            out.put(r, c, _value(cell, shared, fmt, since_1904), align)
    for merge in root.iter(f"{_S}mergeCell"):
        a, _, b = merge.get("ref", "").partition(":")
        start, end = _place(a), _place(b)
        if start and end:
            out.spans[start] = (end[0] - start[0] + 1, end[1] - start[1] + 1)
    return out


def _place(ref: str) -> Optional[Tuple[int, int]]:
    m = re.fullmatch(r"\$?([A-Z]{1,3})\$?(\d{1,7})", ref)
    if not m:
        return None
    c = 0
    for ch in m.group(1):
        c = c * 26 + ord(ch) - 64
    return int(m.group(2)) - 1, c - 1


def _rich(el: ET.Element) -> str:
    """The text of a string, without the pronunciation hints of Asian ones."""
    return "".join(t.text or "" for child in el for t in ([child] if child.tag == f"{_S}t" else
                   child.findall(f"{_S}t") if child.tag == f"{_S}r" else []))


def _value(cell: ET.Element, shared: List[str], fmt: str, since_1904: bool) -> str:
    kind, v = cell.get("t", "n"), cell.find(f"{_S}v")
    text = (v.text or "") if v is not None else ""
    if kind == "inlineStr":
        inline = cell.find(f"{_S}is")
        return _rich(inline) if inline is not None else ""
    if kind == "s":
        return shared[int(text)] if text else ""
    if kind == "b":
        return {"1": "ИСТИНА", "0": "ЛОЖЬ"}.get(text, text)
    if kind == "e":
        return _ERRORS.get(text, text)
    if kind in ("str", "d") or not text:
        return text
    return format_number(text, fmt, since_1904)


# built-in formats that matter; the others are shown as they are
_BUILT_IN = {1: "0", 2: "0.00", 3: "#,##0", 4: "#,##0.00", 9: "0%", 10: "0.00%", 14: "dd.mm.yyyy", 15: "d.mmm.yy", 16: "d.mmm",
             17: "mmm.yy", 18: "h:mm", 19: "h:mm:ss", 20: "h:mm", 21: "h:mm:ss", 22: "dd.mm.yyyy h:mm", 37: "#,##0", 38: "#,##0",
             39: "#,##0.00", 40: "#,##0.00", 45: "mm:ss", 46: "[h]:mm:ss", 47: "mm:ss"}
_ALIGNS = {"center": Align.CENTER, "centerContinuous": Align.CENTER, "right": Align.RIGHT, "left": Align.LEFT}


def _styles(z: zipfile.ZipFile) -> List[Tuple[str, Optional[Align]]]:
    if "xl/styles.xml" not in z.namelist():
        return []
    root = _xml(z, "xl/styles.xml")
    formats = {int(n.get("numFmtId")): n.get("formatCode", "General") for n in root.iter(f"{_S}numFmt")}
    out = []
    for xf in root.findall(f"{_S}cellXfs/{_S}xf"):
        number = int(xf.get("numFmtId", 0))
        alignment = xf.find(f"{_S}alignment")
        out.append((formats.get(number) or _BUILT_IN.get(number, "General"),
                    _ALIGNS.get(alignment.get("horizontal", "")) if alignment is not None else None))
    return out


def format_number(text: str, fmt: str, since_1904: bool = False) -> str:
    """A number the way the spreadsheet shows it, with a decimal comma."""
    try:
        value = Decimal(text)
    except InvalidOperation:
        return text
    if not value.is_finite() or abs(value) >= Decimal(10) ** 300:
        return text
    sections = _split_sections(fmt)
    section = sections[1] if value < 0 and len(sections) > 1 else sections[2] if value == 0 and len(sections) > 2 else sections[0]
    own_sign = value < 0 and len(sections) > 1
    bare = re.sub(r"\"[^\"]*\"|\\.|_.|\*.|\[[^\]]*\]", "", section)
    if section.lower() in ("general", "standard", "", "@") or "General" in bare:
        return _general(value)
    if re.search(r"[ymdhsгдчс]", re.sub(r"(?i)general|e[+-]0+", "", bare), re.I) and not re.search(r"[0#?]", re.sub(r"s+\.0+", "", bare)):
        return _date(value, section, since_1904) if 0 <= value < 2_958_466 else _general(value)
    m = re.search(r"[#0?](?:[#0?, ]*[#0?])?(?:\.([#0?]*))?", bare)
    if not m:       # only words
        return _words(section)
    decimals = m.group(1) or ""
    if "e+" in bare.lower() or "/" in bare:
        return _general(value)
    if "%" in bare:
        value *= 100
    if own_sign:
        value = -value
    least, most = decimals.count("0") + decimals.count("?"), len(decimals)
    # format "f": str() writes 0.0000001 as 1E-7
    number = format(value.copy_abs().quantize(Decimal(1).scaleb(-most), ROUND_HALF_UP, _EXACT), "f") if abs(value) < Decimal(10) ** 20 else _general(abs(value))
    whole, _, part = number.partition(".")
    while len(part) > least and part.endswith("0"):
        part = part[:-1]
    if "," in m.group(0) or re.search(r"#\s+#", m.group(0)):
        whole = re.sub(r"(?<=\d)(?=(\d{3})+$)", "\u202f", whole)
    shown = whole.zfill(len(re.match(r"[^.]*", m.group(0)).group(0).replace("#", "").replace(",", "").replace("?", "").replace(" ", ""))) if "," not in m.group(0) else whole
    shown += "," + part if part else ""
    negative = value < 0 and any(ch not in "0, " for ch in shown)
    start, end = _outside(section)
    return (("-" if negative else "") + start + shown + end).replace(" ", "\u00a0")     # never broken


def _outside(section: str) -> Tuple[str, str]:
    """What stands before and after the digits of a format: currency, %, words."""
    tokens = re.findall(r"\"[^\"]*\"|\\.|_.|\*.|\[[^\]]*\]|.", section)
    digits = [i for i, t in enumerate(tokens) if t in "0#?"]
    return _words("".join(tokens[:digits[0]])), _words("".join(tokens[digits[-1] + 1:]))


def _words(section: str) -> str:
    out = ""
    for t in re.findall(r"\"[^\"]*\"|\\.|_.|\*.|\[[^\]]*\]|.", section):
        if t.startswith('"'):
            out += t[1:-1]
        elif t.startswith("\\"):
            out += t[1:]
        elif t.startswith("["):
            out += re.sub(r"^\[\$([^-\]]*).*", r"\1", t) if t.startswith("[$") else ""
        elif t[0] in "_*":
            out += " " if t[0] == "_" else ""
        elif t not in "0#?,.@":
            out += t
    return re.sub(r"\s+", " ", out.rstrip()) if out.strip() else ""


def _split_sections(fmt: str) -> List[str]:
    return [s for s in re.findall(r"(?:\"[^\"]*\"|\\.|[^;\"\\])+", fmt)] or ["General"]


def _general(value: Decimal) -> str:
    number = float(value)
    if math.isfinite(number) and abs(number) >= 1e15:
        return f"{number:.6g}".replace(".", ",")
    text = f"{number:.10f}".rstrip("0").rstrip(".") if abs(number) >= 1e-6 or not number else f"{number:.4g}"
    return text.replace(".", ",") if text not in ("-0", "") else "0"


_MONTHS = "янв фев мар апр май июн июл авг сен окт ноя дек".split()
_MONTHS_LONG = "января февраля марта апреля мая июня июля августа сентября октября ноября декабря".split()
_DAYS = "пн вт ср чт пт сб вс".split()


def _date(value: Decimal, section: str, since_1904: bool) -> str:
    days = float(value)
    elapsed = round(days * 86400)
    if since_1904:
        days += 1462
    elif days < 60:
        days += 1               # the 29 February 1900 that never was
    moment = datetime.datetime(1899, 12, 30) + datetime.timedelta(seconds=round(days * 86400))
    tokens = re.findall(r"\[h+\]|\[m+\]|\[s+\]|\"[^\"]*\"|\\.|_.|\[[^\]]*\]|am/pm|a/p|y+|m+|d+|h+|s+(?:\.0+)?|.", section, re.I)
    out, clock = "", False
    letters = [t.lower() for t in tokens]
    for i, t in enumerate(letters):
        if re.fullmatch(r"\[h+\]", t):
            out, clock = out + str(elapsed // 3600), True
        elif re.fullmatch(r"\[[ms]+\]", t):
            out, clock = out + str(elapsed // 60 if "m" in t else elapsed), True
        elif t.startswith("h"):
            out, clock = out + str(moment.hour).zfill(len(t)), True
        elif t.startswith("s"):
            out += str(moment.second).zfill(2)
        elif t.startswith("m") and (clock or any(x.startswith("s") for x in letters[i + 1:i + 3])):
            out, clock = out + str(moment.minute).zfill(2), False
        elif t.startswith("m"):
            out += {1: str(moment.month), 2: f"{moment.month:02d}", 3: _MONTHS[moment.month - 1]}.get(len(t), _MONTHS_LONG[moment.month - 1])
        elif t.startswith("y"):
            out += f"{moment.year % 100:02d}" if len(t) < 3 else str(moment.year)
        elif t.startswith("d"):
            out += {1: str(moment.day), 2: f"{moment.day:02d}"}.get(len(t), _DAYS[moment.weekday()])
        else:
            out += _words(tokens[i]) if len(t) > 1 else t if t not in "@;" else ""
    return out.strip()


# ---- ODS ------------------------------------------------------------------------------------------ #
_T = "{urn:oasis:names:tc:opendocument:xmlns:table:1.0}"
_X = "{urn:oasis:names:tc:opendocument:xmlns:text:1.0}"


def parse_ods(data: bytes, pages: Optional[Sequence[int]] = None) -> List[Block]:
    try:
        with zipfile.ZipFile(io.BytesIO(data)) as z:
            root = _xml(z, "content.xml")
        return _blocks([_ods_sheet(t) for t in root.iter(f"{_T}table")], pages)
    except (zipfile.BadZipFile, KeyError, ET.ParseError, ValueError) as e:
        if isinstance(e, DocumentError):
            raise
        raise DocumentError(f"not a readable .ods file: {e}", "sheet_unreadable") from None


def _ods_sheet(table: ET.Element) -> _Sheet:
    out = _Sheet(table.get(f"{_T}name", ""))
    r = 0
    for row in table.iter(f"{_T}table-row"):
        repeat = int(row.get(f"{_T}number-rows-repeated", 1))
        cells = [c for c in row if c.tag in (f"{_T}table-cell", f"{_T}covered-table-cell")]
        if any(_ods_text(c) for c in cells):
            for k in range(min(repeat, MAX_CELLS)):
                c = 0
                for cell in cells:
                    times, text = int(cell.get(f"{_T}number-columns-repeated", 1)), _ods_text(cell)
                    for n in range(times if text else 0):
                        out.put(r + k, c + n, text)
                    down, across = (int(cell.get(f"{_T}number-{w}-spanned", 1)) for w in ("rows", "columns"))
                    if down > 1 or across > 1:
                        out.spans[r + k, c] = (down, across)
                    c += times
        if row.get(f"{_T}visibility") in ("collapse", "filter"):
            out.hidden_rows |= set(range(r, r + min(repeat, MAX_CELLS)))
        r += repeat
    return out


def _ods_text(cell: ET.Element) -> str:
    def text(el: ET.Element) -> str:
        out = el.text or ""
        for child in el:
            out += {f"{_X}s": " " * int(child.get(f"{_X}c", 1)), f"{_X}line-break": "\n", f"{_X}tab": " "}.get(child.tag) or text(child)
            out += child.tail or ""
        return out
    return "\n".join(text(p) for p in cell.findall(f"{_X}p")).strip()
