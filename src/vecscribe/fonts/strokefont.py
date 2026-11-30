"""Stroke font: letters as pen strokes instead of outlines.

The file is plain JSON, so a font can be inspected, edited or generated with
any tool:

    {"format": "strokefont", "version": 1, "name": "...", "license": "...",
     "source": "...", "units": 1000,
     "glyphs": {"a": [[x, y, x, y, ...], ...]}}

Coordinates are integers in font units, y grows downwards and the baseline is
y = 0, so capitals have negative y.  Spaces have no glyph.
"""

from __future__ import annotations

import json
from dataclasses import dataclass, field
from pathlib import Path
from typing import Dict, List, Tuple

Point = Tuple[float, float]
Strokes = List[List[Point]]

EXTENSION = ".strokefont"
_MAX_BYTES = 32 * 1024 * 1024


class FontError(ValueError):
    """The font file is damaged or unsuitable."""


@dataclass
class StrokeFont:
    name: str
    glyphs: Dict[str, Strokes] = field(default_factory=dict)
    units: int = 1000
    license: str = ""
    source: str = ""

    def has(self, ch: str) -> bool:
        return ch in self.glyphs

    def strokes(self, ch: str) -> Strokes:
        return self.glyphs.get(ch, [])

    def save(self, path: Path) -> None:
        glyphs = {ch: [[round(v) for p in stroke for v in p] for stroke in strokes]
                  for ch, strokes in sorted(self.glyphs.items())}
        data = {"format": "strokefont", "version": 1, "name": self.name, "license": self.license,
                "source": self.source, "units": self.units, "glyphs": glyphs}
        path.write_text(json.dumps(data, ensure_ascii=False, separators=(",", ":")) + "\n", "utf-8")

    @classmethod
    def load(cls, path: Path) -> "StrokeFont":
        if path.stat().st_size > _MAX_BYTES:
            raise FontError(f"{path.name} is too large")
        try:
            data = json.loads(path.read_text("utf-8"))
            if data["format"] != "strokefont" or data["version"] != 1:
                raise FontError(f"{path.name}: unknown font format")
            glyphs = {str(ch): [_points(s) for s in strokes] for ch, strokes in data["glyphs"].items()}
            return cls(str(data["name"]), glyphs, int(data["units"]),
                       str(data.get("license", "")), str(data.get("source", "")))
        except (KeyError, TypeError, AttributeError, UnicodeDecodeError, json.JSONDecodeError) as e:
            raise FontError(f"{path.name} is not a stroke font: {e}") from None


def _points(flat: List[float]) -> List[Point]:
    if len(flat) % 2 or not flat:
        raise FontError("a stroke must hold x, y pairs")
    return [(float(flat[i]), float(flat[i + 1])) for i in range(0, len(flat), 2)]
