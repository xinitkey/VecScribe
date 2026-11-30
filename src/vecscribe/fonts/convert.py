"""TTF/OTF -> stroke font, by drawing each letter large and tracing its middle."""

from __future__ import annotations

import io
from pathlib import Path
from typing import Iterable, Optional

import numpy as np

from .centerline import trace_centerline
from .strokefont import FontError, StrokeFont, Strokes

UNITS = 1000
_EM_PX = 360            # em size while tracing; half a pixel is 0.004 mm at 2.7 mm letters
_PAD = 24

RUSSIAN = "АБВГДЕЁЖЗИЙКЛМНОПРСТУФХЦЧШЩЪЫЬЭЮЯабвгдеёжзийклмнопрстуфхцчшщъыьэюя"
UKRAINIAN = "ҐЄІЇґєії"
LATIN = "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz"
DIGITS = "0123456789"
SIGNS = "!\"#$%&'()*+,-./:;<=>?@[\\]^_`{|}~«»„“”‘’–—…№§°±×÷≤≥≠≈√∞•→←ÄÖÜäöüßÉÈÀÇéèàç"
DEFAULT_CHARS = RUSSIAN + UKRAINIAN + LATIN + DIGITS + SIGNS


def convert_ttf(data: bytes, name: Optional[str] = None, chars: Optional[str] = None,
                license: str = "", source: str = "") -> StrokeFont:
    """Trace the characters the font really has; raises FontError if none."""
    from fontTools.ttLib import TTFont, TTLibError
    from PIL import ImageFont

    try:
        table = TTFont(io.BytesIO(data), fontNumber=0)
        available = set(table.getBestCmap() or {})
        family = table["name"].getDebugName(1) if "name" in table else None
        face = ImageFont.truetype(io.BytesIO(data), _EM_PX)
    except (TTLibError, OSError, KeyError, AssertionError) as e:
        raise FontError(f"not a TTF/OTF font: {e}") from None

    font = StrokeFont(name or family or "Font", units=UNITS, license=license, source=source)
    for ch in _unique(chars or DEFAULT_CHARS):
        if ch.isspace() or ord(ch) not in available:
            continue
        strokes = _trace(face, ch)
        if strokes:
            font.glyphs[ch] = strokes
    if not font.glyphs:
        raise FontError("the font has none of the requested characters")
    return font


def convert_file(path: Path, **kw) -> StrokeFont:
    return convert_ttf(path.read_bytes(), **kw)


def _unique(chars: Iterable[str]) -> Iterable[str]:
    return dict.fromkeys(chars)


def _trace(face, ch: str) -> Strokes:
    from PIL import Image, ImageDraw

    left, top, right, bottom = face.getbbox(ch, anchor="ls")
    if right <= left or bottom <= top:
        return []
    img = Image.new("L", (right - left + 2 * _PAD, bottom - top + 2 * _PAD))
    origin = (_PAD - left, _PAD - top)      # the baseline start in the picture
    ImageDraw.Draw(img).text(origin, ch, fill=255, font=face, anchor="ls")
    mask = np.asarray(img) > 127
    traced = trace_centerline(mask, sigma=3.0, eps=0.45)
    traced += [np.array([c]) for c in _untraced_blobs(mask, traced)]
    k = UNITS / _EM_PX
    return [[((float(x) - origin[0]) * k, (float(y) - origin[1]) * k) for x, y in s]
            for s in traced if len(s)]


def _untraced_blobs(mask: np.ndarray, traced) -> list:
    """Centres of round dots, whose skeleton is too short to be a stroke."""
    out = []
    for ys, xs in _components(mask):
        box = (xs.min(), ys.min(), xs.max(), ys.max())
        if not any(len(s) and box[0] <= s[:, 0].mean() <= box[2] and box[1] <= s[:, 1].mean() <= box[3]
                   for s in traced):
            out.append((xs.mean(), ys.mean()))
    return out


def _components(mask: np.ndarray):
    """8-connected ink regions as (ys, xs), by run-length union."""
    runs, parent, previous = [], [], []

    def find(i: int) -> int:
        while parent[i] != i:
            parent[i] = parent[parent[i]]
            i = parent[i]
        return i

    for y, row in enumerate(mask):
        edges = np.flatnonzero(np.diff(np.concatenate(([0], row.astype(np.int8), [0]))))
        current = []
        for a, b in zip(edges[::2], edges[1::2]):
            index = len(runs)
            runs.append((y, a, b))
            parent.append(index)
            for j in previous:
                if runs[j][1] <= b and a <= runs[j][2]:
                    parent[find(j)] = find(index)
            current.append(index)
        previous = current
    groups = {}
    for i, run in enumerate(runs):
        groups.setdefault(find(i), []).append(run)
    for members in groups.values():
        ys = np.concatenate([np.full(b - a, y) for y, a, b in members])
        xs = np.concatenate([np.arange(a, b) for _, a, b in members])
        yield ys, xs
