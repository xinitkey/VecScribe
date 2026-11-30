"""Quick raster preview of a sheet with its printed grid."""

from __future__ import annotations

import io
from typing import Iterable, Sequence, Tuple

from PIL import Image, ImageDraw

from .layout.sheets import SheetSpec

_PAPER, _GRID, _INK = (250, 250, 247), (190, 208, 226), (25, 25, 45)
_SUPERSAMPLE = 2


def render_sheet(strokes: Iterable[Sequence[Tuple[float, float]]], sheet: SheetSpec,
                 px_per_mm: float = 6.0, pen_mm: float = 0.4) -> bytes:
    k = px_per_mm * _SUPERSAMPLE
    size = (round(sheet.width * k), round(sheet.height * k))
    img = Image.new("RGB", size, _PAPER)
    draw = ImageDraw.Draw(img)
    if sheet.cell > 0:
        line = max(1, round(0.12 * k))
        x = sheet.grid_x % sheet.cell
        while x <= sheet.width:
            draw.line([(x * k, 0), (x * k, size[1])], fill=_GRID, width=line)
            x += sheet.cell
        y = sheet.grid_y % sheet.cell
        while y <= sheet.height:
            draw.line([(0, y * k), (size[0], y * k)], fill=_GRID, width=line)
            y += sheet.cell
    pen = max(1, round(pen_mm * k))
    r = pen / 2
    for stroke in strokes:
        pts = [(px * k, py * k) for px, py in stroke]
        if len(pts) > 1:
            draw.line(pts, fill=_INK, width=pen, joint="curve")
        for px, py in pts[:1] + pts[-1:]:
            draw.ellipse([px - r, py - r, px + r, py + r], fill=_INK)
    img = img.resize((size[0] // _SUPERSAMPLE, size[1] // _SUPERSAMPLE), Image.LANCZOS)
    buf = io.BytesIO()
    img.save(buf, "PNG", optimize=True)
    return buf.getvalue()
