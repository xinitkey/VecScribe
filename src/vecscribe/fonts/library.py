"""Bundled fonts plus the ones the user converted."""

from __future__ import annotations

import os
import re
import threading
from dataclasses import dataclass
from importlib import resources
from pathlib import Path
from typing import Dict, List, Optional, Tuple

from ..profile import home_dir
from .convert import RUSSIAN, convert_ttf
from .strokefont import EXTENSION, FontError, StrokeFont

DEFAULT_FONT = "bad-script"
TECHNICAL_FONT = "technical"        # lettering of drawings; never stands in for handwriting


@dataclass(frozen=True)
class FontInfo:
    id: str
    name: str
    glyphs: int
    russian: bool
    bundled: bool
    license: str
    source: str


class FontLibrary:
    def __init__(self, user_dir: Optional[Path] = None) -> None:
        self.user_dir = user_dir or home_dir() / "fonts"
        self.bundled_dir = Path(str(resources.files("vecscribe") / "data" / "fonts"))
        self._lock = threading.Lock()
        self._cache: Dict[Path, Tuple[Tuple[int, int], StrokeFont]] = {}

    def list(self) -> List[FontInfo]:
        out = []
        for directory, bundled in ((self.bundled_dir, True), (self.user_dir, False)):
            for path in sorted(directory.glob("*" + EXTENSION)) if directory.is_dir() else []:
                try:
                    font = self._load(path)
                except (FontError, OSError):
                    continue
                out.append(FontInfo(path.stem, font.name, len(font.glyphs),
                                    all(c in font.glyphs for c in RUSSIAN), bundled,
                                    font.license, font.source))
        return out

    def get(self, font_id: str) -> StrokeFont:
        return self._load(self.path(font_id))

    def path(self, font_id: str) -> Path:
        if not re.fullmatch(r"[\w\-]{1,80}", font_id):
            raise FontError(f"bad font name: {font_id!r}")
        for directory in (self.user_dir, self.bundled_dir):
            path = directory / (font_id + EXTENSION)
            if path.is_file():
                return path
        raise FontError(f"no such font: {font_id}")

    def chain(self, font_id: Optional[str]) -> List[StrokeFont]:
        """The chosen font, then the bundled ones that fill in missing letters."""
        ids = [font_id] if font_id else []
        bundled = sorted(p.stem for p in self.bundled_dir.glob("*" + EXTENSION))
        if DEFAULT_FONT in bundled:
            bundled.insert(0, bundled.pop(bundled.index(DEFAULT_FONT)))
        ids += [b for b in bundled if b not in (*ids, TECHNICAL_FONT)]
        fonts = [self.get(i) for i in ids]
        if not fonts:
            raise FontError("no fonts are installed")
        return fonts

    def add_ttf(self, data: bytes, filename: str, name: str = "", chars: str = "") -> FontInfo:
        """Convert an uploaded TTF/OTF into the user's font directory."""
        stem = re.sub(r"[^\w\-]+", "-", Path(filename).stem).strip("-").lower() or "font"
        if (self.bundled_dir / (stem + EXTENSION)).exists():
            stem += "-mine"
        font = convert_ttf(data, name.strip() or None, chars.strip() or None, source=filename)
        self.user_dir.mkdir(parents=True, exist_ok=True)
        path = self.user_dir / (stem[:60] + EXTENSION)
        part = path.with_suffix(".part")
        font.save(part)
        os.replace(part, path)
        return next(f for f in self.list() if f.id == path.stem and not f.bundled)

    def remove(self, font_id: str) -> None:
        path = self.path(font_id)
        if path.parent != self.user_dir:
            raise FontError("a bundled font cannot be removed")
        path.unlink()

    def _load(self, path: Path) -> StrokeFont:
        st = path.stat()
        key = (st.st_size, st.st_mtime_ns)
        with self._lock:
            cached = self._cache.get(path)
            if cached and cached[0] == key:
                return cached[1]
            font = StrokeFont.load(path)
            self._cache[path] = (key, font)
            return font
