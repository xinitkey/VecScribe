"""Photos and drawings that stand in a text."""

from __future__ import annotations

import hashlib
import io
import math
import os
import re
import threading
import time
from collections import OrderedDict
from pathlib import Path
from typing import Any, Dict, List, NamedTuple, Optional, Sequence, Tuple

from .drawing import DrawingOptions, draw_drawing, is_drawing
from .model import DocumentError, Picture
from .photo import PhotoOptions, draw_photo, is_photo, open_photo

Stroke = List[Tuple[float, float]]

DOTS = 150 / 25.4               # per mm, for a photo that does not say how large it is
LEAST = 15.0                    # mm; nothing is drawn narrower unless asked
MAX_PICTURE = 32 * 1024 * 1024
KEPT_DAYS = 30                  # a picture no text mentions
_PHOTO_SETTINGS, _DRAWING_SETTINGS = {"mode", "detail", "dark", "rotate"}, {"rotate", "thick"}


class PictureStrokes(NamedTuple):
    strokes: List[Stroke]       # mm from its top left corner
    width: float
    height: float
    missing: List[str]


_cache: "OrderedDict[Tuple[Any, ...], PictureStrokes]" = OrderedDict()
_cache_lock = threading.Lock()


def draw_picture(picture: Picture, fonts: Sequence[Any], width: float, height: float) -> PictureStrokes:
    """As wide as asked, within the room.  Remembered: a text is laid out while it is typed."""
    key = (hashlib.sha1(picture.data).digest(), os.path.splitext(picture.name.lower())[1], picture.width, picture.options,
           round(width, 1), round(height, 1))
    with _cache_lock:
        if key in _cache:
            _cache.move_to_end(key)
            return _cache[key]
    drawn = _draw(picture, fonts, width, height)
    with _cache_lock:
        _cache[key] = drawn
        while len(_cache) > 32:
            _cache.popitem(last=False)
    return drawn


def _draw(picture: Picture, fonts: Sequence[Any], width: float, height: float) -> PictureStrokes:
    settings: Dict[str, Any] = dict(picture.options)
    if is_drawing(picture.name):
        options = DrawingOptions.build({k: v == "true" if k == "thick" else v for k, v in settings.items() if k in _DRAWING_SETTINGS})
        d = draw_drawing(picture.data, picture.name, options, fonts, min(width, picture.width or width), height)
        return PictureStrokes(d.strokes, d.width, d.height, d.missing)
    if not is_photo(picture.name):
        raise DocumentError(f"not a picture: {picture.name}")
    photo = PhotoOptions.build({k: v for k, v in settings.items() if k in _PHOTO_SETTINGS})
    image = open_photo(picture.data)
    across = image.height if photo.rotate in (90, 270) else image.width
    wanted = picture.width or max(LEAST, across / DOTS)
    strokes, w, h = draw_photo(picture.data, photo, min(width, wanted), height)
    return PictureStrokes(strokes, w, h, [])


class PictureStore:
    """The pictures of the texts, next to the settings."""

    def __init__(self, folder: Path) -> None:
        self.folder = folder

    def get(self, name: str) -> Optional[bytes]:
        path = self.folder / os.path.basename(name)
        try:
            return path.read_bytes() if path.name == name else None
        except OSError:
            return None

    def add(self, name: str, data: bytes) -> str:
        """The name it is mentioned by; the same picture is kept once."""
        if len(data) > MAX_PICTURE:
            raise DocumentError("the picture is too large")
        stem, ext = os.path.splitext(os.path.basename(name.replace("\\", "/")))
        ext = ext.lower()
        if not (is_photo(ext) or is_drawing(ext)):
            raise DocumentError(f"not a picture: {name}", "not_a_picture")
        if is_photo(ext):
            open_photo(data)                    # refuses what it cannot read
        stem = re.sub(r"[^\w-]+", "-", stem).strip("-")[:40] or "picture"
        self.folder.mkdir(parents=True, exist_ok=True)
        for n in range(1, 1000):
            candidate = f"{stem}{'' if n == 1 else f'-{n}'}{ext}"
            kept = self.get(candidate)
            if kept is None:
                part = self.folder / (candidate + ".part")
                part.write_bytes(data)
                os.replace(part, self.folder / candidate)
                return candidate
            if kept == data:
                os.utime(self.folder / candidate)
                return candidate
        raise DocumentError("too many pictures of one name")

    def tidy(self, text: str) -> None:
        """Forget old pictures the text does not mention."""
        oldest = time.time() - KEPT_DAYS * 86400
        try:
            for path in self.folder.iterdir():
                if path.name not in text and path.stat().st_mtime < oldest:
                    path.unlink()
        except OSError:
            pass


def png(image: Any) -> bytes:
    """A Pillow image as a file."""
    out = io.BytesIO()
    image.save(out, "PNG")
    return out.getvalue()


# -- in a text -------------------------------------------------------------------------- #
LINE = re.compile(r"^\s*!\[(?P<caption>[^\]]*)\]\((?P<name>[^()\s]+)\)(?:\{(?P<options>[^{}]*)\})?\s*$")
ALIGNS = ("left", "center", "right")


def picture_line(line: str) -> Optional[Tuple[str, Picture, str]]:
    """``![caption](file.jpg){width=60 mode=waves align=right}`` -> caption, picture, alignment."""
    m = LINE.match(line)
    if not m or "://" in m.group("name") or not (is_photo(m.group("name")) or is_drawing(m.group("name"))):
        return None
    options: Dict[str, str] = {}
    for part in (m.group("options") or "").split():
        key, _, value = part.partition("=")
        options[key] = value
    align = options.pop("align", "center")
    width = _millimetres(options.pop("width", ""))
    known = tuple(sorted((k, v) for k, v in options.items() if k in _PHOTO_SETTINGS | _DRAWING_SETTINGS and v))
    return m.group("caption"), Picture(m.group("name"), b"", width, known), align if align in ALIGNS else "center"


def _millimetres(text: str) -> Optional[float]:
    try:
        value = float(text.removesuffix("mm").replace(",", "."))
    except ValueError:
        return None
    return min(value, 1000.0) if math.isfinite(value) and value > 0 else None


def write_picture(picture: Picture, caption: str, align: str) -> str:
    options = [f"width={picture.width:g}"] if picture.width else []
    options += [f"{k}={v}" for k, v in picture.options]
    options += [f"align={align}"] if align != "center" else []
    return f"![{caption}]({picture.name})" + (f"{{{' '.join(options)}}}" if options else "")
