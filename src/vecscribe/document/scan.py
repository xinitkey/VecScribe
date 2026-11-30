"""Photo of a text -> the text, to be corrected and then written by hand.

Reading is done by the system, on this computer: Vision on macOS, Windows OCR
on Windows, Tesseract elsewhere if it is installed.  All of them give lines
with their places; putting paragraphs together from those is done here.
"""

from __future__ import annotations

import io
import json
import os
import re
import shutil
import statistics
import subprocess
import sys
import tempfile
from dataclasses import dataclass
from importlib import resources
from pathlib import Path
from typing import List, Optional, Sequence, Tuple

from .model import DocumentError
from .photo import open_photo
from .tables import from_texts, write_table

MAX_SIDE, MIN_SIDE = 3600, 1600     # pixels; small letters are read better when enlarged
TIMEOUT = 180.0
_BULLET = re.compile(r"^\s*([•▪◦‣●○■–—*-])\s+(?=\S)")
_NUMBER = re.compile(r"^\s*\d{1,3}[.)]\s")


@dataclass(frozen=True)
class Line:
    text: str
    left: float
    top: float
    right: float
    bottom: float

    @property
    def height(self) -> float:
        return self.bottom - self.top

    @property
    def middle(self) -> float:
        return (self.top + self.bottom) / 2


def read_photo(data: bytes, rotate: int = 0) -> str:
    """The text of a photo as plain text: one paragraph per line."""
    image = open_photo(data)
    if rotate:
        image = image.rotate(-rotate, expand=True)
    side = max(image.size)
    scale = MAX_SIDE / side if side > MAX_SIDE else max(1.0, min(3.0, MIN_SIDE / side))
    if scale != 1.0:
        image = image.resize((round(image.width * scale), round(image.height * scale)))
    lines = [ln for ln in _recognise(image) if ln.text.strip()]
    if not lines:
        raise DocumentError("no text was found in the photo", "text_none")
    return "\n".join(paragraphs(lines))


# ---- reading --------------------------------------------------------------------------- #
def _recognise(image) -> List[Line]:
    if sys.platform == "darwin":
        return _with_vision(image)
    if sys.platform == "win32":
        return _with_windows(image)
    return _with_tesseract(image)


def _run(command: Sequence[str]) -> bytes:
    from ..update import child_env
    try:
        r = subprocess.run(list(command), capture_output=True, stdin=subprocess.DEVNULL,
                           timeout=TIMEOUT, env=child_env())
    except (OSError, subprocess.TimeoutExpired) as e:
        raise DocumentError(f"the text could not be read: {e}", "text_failed", why=str(e)) from None
    if r.returncode:
        raise DocumentError("the text could not be read: " + (why := r.stderr.decode("utf-8", "replace").strip()[-300:]),
                            "text_failed", why=why)
    return r.stdout


def _with_vision(image) -> List[Line]:
    script = resources.files("vecscribe") / "data" / "ocr_macos.js"
    with tempfile.TemporaryDirectory() as folder, resources.as_file(script) as path:
        picture = Path(folder) / "photo.png"
        image.save(picture)
        out = _run(["/usr/bin/osascript", "-l", "JavaScript", str(path), str(picture)])
    w, h = image.size
    try:
        return [Line(str(t), x * w, y * h, (x + bw) * w, (y + bh) * h) for t, x, y, bw, bh in json.loads(out)]
    except (ValueError, TypeError) as e:
        raise DocumentError(f"the text could not be read: {e}", "text_failed", why=str(e)) from None


def _with_windows(image) -> List[Line]:
    import asyncio
    try:
        from winrt.windows.globalization import Language
        from winrt.windows.graphics.imaging import BitmapDecoder
        from winrt.windows.media.ocr import OcrEngine
        from winrt.windows.storage.streams import DataWriter, InMemoryRandomAccessStream
    except ImportError as e:
        raise DocumentError(f"the text recognition of Windows is not available: {e}", "text_windows") from None
    limit = int(OcrEngine.max_image_dimension)
    if max(image.size) > limit:
        image.thumbnail((limit, limit))
    buffer = io.BytesIO()
    image.convert("RGB").save(buffer, "PNG")

    engine = None
    for tag in ("ru", "ru-RU"):
        language = Language(tag)
        if OcrEngine.is_language_supported(language):
            engine = OcrEngine.try_create_from_language(language)
            break
    engine = engine or OcrEngine.try_create_from_user_profile_languages()
    if engine is None:
        raise DocumentError("Windows has no text recognition for your language: add it in "
                            "Settings, Time & language, Language", "text_language")

    async def read():
        stream = InMemoryRandomAccessStream()
        writer = DataWriter(stream.get_output_stream_at(0))
        writer.write_bytes(buffer.getvalue())
        await writer.store_async()
        await writer.flush_async()
        decoder = await BitmapDecoder.create_async(stream)
        bitmap = await decoder.get_software_bitmap_async()
        return await engine.recognize_async(bitmap)

    try:
        result = asyncio.run(read())
        out = []
        for line in result.lines:
            boxes = [w.bounding_rect for w in line.words]
            out.append(Line(line.text, min(b.x for b in boxes), min(b.y for b in boxes),
                            max(b.x + b.width for b in boxes), max(b.y + b.height for b in boxes)))
        return out
    except (OSError, ValueError, AttributeError, TypeError) as e:
        raise DocumentError(f"the text could not be read: {e}", "text_failed", why=str(e)) from None


def _with_tesseract(image) -> List[Line]:
    program = shutil.which("tesseract")
    if not program:
        raise DocumentError("reading text needs Tesseract: install tesseract-ocr and tesseract-ocr-rus", "text_tesseract")
    with tempfile.TemporaryDirectory() as folder:
        picture = os.path.join(folder, "photo.png")
        image.save(picture)
        out = _run([program, picture, "stdout", "-l", "rus+eng", "tsv"])
    return _tesseract_lines(out.decode("utf-8", "replace"))


def _tesseract_lines(tsv: str) -> List[Line]:
    rows: dict = {}
    for row in tsv.splitlines()[1:]:
        cells = row.split("\t")
        if len(cells) == 12 and cells[0] == "5" and cells[11].strip():
            x, y, w, h = (float(v) for v in cells[6:10])
            rows.setdefault(tuple(cells[1:5]), []).append(Line(cells[11], x, y, x + w, y + h))
    return [_joined(words) for words in rows.values()]


# ---- paragraphs --------------------------------------------------------------------------- #
def _joined(parts: Sequence[Line]) -> Line:
    parts = sorted(parts, key=lambda p: p.left)
    return Line(" ".join(p.text.strip() for p in parts), parts[0].left, min(p.top for p in parts),
                max(p.right for p in parts), max(p.bottom for p in parts))


def _pieces(lines: Sequence[Line]) -> List[List[Line]]:
    """Rows of pieces that stand next to each other."""
    rows: List[List[Line]] = []
    for line in sorted(lines, key=lambda ln: ln.middle):
        last = rows[-1] if rows else None
        if last and all(abs(line.middle - p.middle) < 0.7 * min(line.height, p.height)
                        and (line.left >= p.right or line.right <= p.left) for p in last):
            last.append(line)
        else:
            rows.append([line])
    return [sorted(r, key=lambda p: p.left) for r in rows]


def _table(rows: Sequence[List[Line]], height: float) -> Optional[List[List[str]]]:
    """Texts of a table whose columns stand clearly apart, else None.

    Rows with one piece continue a cell when they follow closely.
    """
    bands: List[List[float]] = []
    for left, right in sorted((p.left, p.right) for r in rows for p in r):
        if bands and left < bands[-1][1] + 0.5 * height:
            bands[-1][1] = max(bands[-1][1], right)
        else:
            bands.append([left, right])
    if len(bands) < 2:
        return None
    out: List[List[str]] = []
    previous = None
    for row in rows:
        places = [next(i for i, b in enumerate(bands) if p.left < b[1] and p.right > b[0]) for p in row]
        if len(set(places)) < len(places):
            return None
        middle = statistics.mean(p.middle for p in row)
        if previous is not None and middle - previous < 1.35 * height and len(row) < len(bands):
            for i, p in zip(places, row):
                out[-1][i] = f"{out[-1][i]} {p.text.strip()}".strip()
        else:
            out.append([""] * len(bands))
            for i, p in zip(places, row):
                out[-1][i] = p.text.strip()
        previous = middle
    return out if len(out) >= 3 and sum(bool(t) for r in out for t in r) > 0.6 * len(out) * len(bands) else None


def _split_tables(rows: List[List[Line]]) -> List[Tuple[List[List[Line]], Optional[List[List[str]]]]]:
    """Runs of rows, with the texts of those that are tables."""
    height = statistics.median(p.height for r in rows for p in r)
    parted = [len(r) > 1 and all(b.left - a.right > 1.2 * height for a, b in zip(r, r[1:])) for r in rows]
    out: List[Tuple[List[List[Line]], Optional[List[List[str]]]]] = []
    i = 0
    while i < len(rows):
        j = i
        while j < len(rows) and (parted[j] or (j > i and len(rows[j]) == 1 and j + 1 < len(rows) and parted[j + 1]
                                               and rows[j][0].middle - rows[j - 1][0].middle < 1.35 * height)):
            j += 1
        table = _table(rows[i:j], height) if j - i >= 3 else None
        if table:
            out.append((rows[i:j], table))
            i = j
        else:
            if out and out[-1][1] is None:
                out[-1][0].append(rows[i])
            else:
                out.append(([rows[i]], None))
            i += 1
    return out


def _slanted(points: Sequence[Tuple[float, float]]) -> Tuple[float, float]:
    """A margin as x = a + b * y, from the median of slopes: single lines that do not
    reach the margin do not matter, and a sheet photographed askew has slanted ones."""
    slopes = [(x2 - x1) / (y2 - y1) for i, (x1, y1) in enumerate(points) for x2, y2 in points[i + 1:] if y2 != y1]
    b = statistics.median(slopes) if slopes else 0.0
    return statistics.median(x - b * y for x, y in points), b


def paragraphs(lines: Sequence[Line]) -> List[str]:
    """Plain text lines, centred and right-aligned ones marked as in notes, tables as pipe tables."""
    out: List[str] = []
    for rows, table in _split_tables(_pieces(lines)):
        if out:
            out.append("")
        if table:
            out += write_table(from_texts(table), lambda spans: "".join(s.text for s in spans))
        else:
            out += _prose([_joined(r) for r in rows])
    return out


def _prose(rows: Sequence[Line]) -> List[str]:
    widest = max(r.right - r.left for r in rows)
    body = [r for r in rows if r.right - r.left > 0.75 * widest] or rows
    la, lb = _slanted([(r.left, r.middle) for r in body])
    ra, rb = _slanted([(r.right, r.middle) for r in body])
    full = [r for r in body if r.right > ra + rb * r.middle - 0.02 * widest]    # a ragged edge
    ra, rb = _slanted([(r.right, r.middle) for r in full])
    height = statistics.median(r.height for r in rows)
    gaps = [b.middle - a.middle for a, b in zip(rows, rows[1:])]
    pitch = statistics.median(gaps) if gaps else height
    out: List[str] = []
    previous: Optional[Tuple[Line, str, float]] = None     # line, alignment, room left at its end
    for row in rows:
        width = (ra + rb * row.middle) - (la + lb * row.middle)
        indent, tail = row.left - (la + lb * row.middle), (ra + rb * row.middle) - row.right
        align = _alignment(indent, tail, width, height)
        text = _BULLET.sub("- ", re.sub(r"\s+", " ", row.text).strip())
        far = previous is not None and row.middle - previous[0].middle > 1.6 * pitch
        new = (previous is None or far or align != previous[1] or align != ""
               or indent > max(0.9 * height, 0.02 * width) or previous[2] > 0.15 * width
               or bool(_BULLET.match(row.text) or _NUMBER.match(row.text)))
        if new:
            if far:
                out.append("")
            out.append({"": text, "center": f"-> {text} <-", "right": f"-> {text} ->"}[align])
        else:
            out[-1] = _continued(out[-1], text)
        previous = (row, align, tail)
    return out


def _alignment(indent: float, tail: float, width: float, height: float) -> str:
    if indent > 0.3 * width and tail < 0.12 * width and indent > 3 * tail:
        return "right"
    if indent > 0.12 * width and tail > 0.12 * width and abs(indent - tail) < max(0.15 * width, height):
        return "center"
    return ""


def _continued(text: str, line: str) -> str:
    if re.search(r"[а-яёa-z][-­]$", text) and re.match(r"[а-яёa-z]", line):
        return text[:-1] + line
    return f"{text} {line}"
