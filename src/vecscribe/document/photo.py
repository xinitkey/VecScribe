"""Photo -> pen strokes: a drawing traced, or the tones of a picture shaded.

A pen knows only ink and no ink, so a photo has to be drawn with the density of
lines.  Three ways, because pictures differ:

lines   dark lines on light paper (a drawing, a diagram, handwriting): uneven
        light is taken out, what is darker than the paper around it is traced
waves   one line per row that swings more and faster where it is dark; hardly
        any pen lifts, so the quickest way to draw a portrait
hatch   crossed parallel lines, more layers where it is dark
"""

from __future__ import annotations

import io
import math
from dataclasses import dataclass, fields
from typing import Any, Dict, List, Tuple

import numpy as np

from .model import DocumentError

Stroke = List[Tuple[float, float]]

EXTENSIONS = (".jpg", ".jpeg", ".png", ".webp", ".bmp", ".gif", ".tif", ".tiff")
MODES = ("lines", "waves", "hatch")
DETAILS = ("coarse", "normal", "fine")
FITS = ("whole", "fill", "stretch")     # all of the picture, its edges cut off, its shape changed
MAX_PIXELS = 80_000_000
SHADE_PX = 5.0                  # pixels per millimetre of paper for tones
LINE_PX = {"coarse": 6.0, "normal": 9.0, "fine": 12.0}
ROW_MM = {"coarse": 2.8, "normal": 2.0, "fine": 1.4}
HATCH_MM = {"coarse": 1.8, "normal": 1.3, "fine": 0.9}
WHITE = 0.12                    # lighter than this stays paper: a straight line is darker than that
INK, FAINT_INK = 0.74, 0.78     # brightness relative to the paper around it
FAINT_REACH = 1.0               # mm a faint line is followed from a clear one
# angle in degrees, offset in line spacings, darkness from which the layer is drawn
HATCH_LAYERS = ((45, 0.0, 0.16), (45, 0.5, 0.36), (135, 0.0, 0.52), (135, 0.5, 0.68), (0, 0.0, 0.82))


@dataclass(frozen=True)
class PhotoOptions:
    mode: str = "lines"
    detail: str = "normal"
    dark: float = 0.0           # -50..50: lighter or darker
    size: float = 100.0         # percent of the room on the sheet
    rotate: int = 0             # degrees, clockwise
    fit: str = "whole"

    def __post_init__(self) -> None:
        if (self.mode not in MODES or self.detail not in DETAILS or self.fit not in FITS
                or self.rotate not in (0, 90, 180, 270)):
            raise DocumentError("unknown photo setting")
        if not (-50 <= self.dark <= 50 and 10 <= self.size <= 100):
            raise DocumentError("photo: darkness must be within -50..50, size within 10..100 %")

    @classmethod
    def build(cls, values: Dict[str, Any]) -> "PhotoOptions":
        known = {f.name: f.type for f in fields(cls)}
        unknown = set(values) - set(known)
        if unknown:
            raise DocumentError(f"unknown photo setting: {sorted(unknown)[0]}")
        try:
            kinds = {"dark": float, "size": float, "rotate": int}
            return cls(**{k: kinds.get(k, str)(v) for k, v in values.items()})
        except (TypeError, ValueError):
            raise DocumentError("a photo setting is not a number") from None


def is_photo(filename: str) -> bool:
    return filename.lower().endswith(EXTENSIONS)


def draw_photo(data: bytes, options: PhotoOptions, width: float, height: float
               ) -> Tuple[List[Stroke], float, float]:
    """Strokes in millimetres from the picture's top left corner, and its size on paper."""
    image = open_photo(data)
    if options.rotate:
        image = image.rotate(-options.rotate, expand=True)
    w, h = width * options.size / 100.0, height * options.size / 100.0
    if options.fit == "whole":
        scale = min(w / image.width, h / image.height)
        w, h = image.width * scale, image.height * scale
    elif options.fit == "fill":
        image = _cropped(image, w / h)
    draw = {"lines": _lines, "waves": _waves, "hatch": _hatch}[options.mode]
    strokes = [_clip(s, w, h) for s in draw(image, options, w, h) if s]
    if not strokes:
        raise DocumentError("nothing dark enough to draw was found: make it darker", "photo_faint")
    return strokes, w, h


def open_photo(data: bytes):
    from PIL import Image, ImageOps, UnidentifiedImageError
    if data[4:12] in (b"ftypheic", b"ftypheix", b"ftypmif1", b"ftypavif"):
        raise DocumentError("HEIC photos are not supported: save it as JPEG", "photo_heic")
    try:
        image = Image.open(io.BytesIO(data))
        if image.width * image.height > MAX_PIXELS:
            raise DocumentError("the photo is too large", "photo_large")
        image = ImageOps.exif_transpose(image)
        if image.mode in ("RGBA", "LA", "PA") or "transparency" in image.info:
            image = image.convert("RGBA")
            paper = Image.new("RGBA", image.size, "white")
            image = Image.alpha_composite(paper, image)
        return image.convert("L")
    except DocumentError:
        raise
    except (UnidentifiedImageError, OSError, ValueError, SyntaxError, Image.DecompressionBombError) as e:
        raise DocumentError(f"cannot read the photo: {e}", "photo_unreadable") from None


def _cropped(image, shape: float):
    """The middle of the picture with this width to height."""
    w = min(image.width, max(1, round(image.height * shape)))
    h = min(image.height, max(1, round(image.width / shape)))
    x, y = (image.width - w) // 2, (image.height - h) // 2
    return image.crop((x, y, x + w, y + h))


def _clip(stroke: Stroke, w: float, h: float) -> Stroke:
    return [(min(max(x, 0.0), w), min(max(y, 0.0), h)) for x, y in stroke]


def _resized(image, w: float, h: float, per_mm: float):
    from PIL import Image
    size = (max(8, round(w * per_mm)), max(8, round(h * per_mm)))
    return image.resize(size, Image.LANCZOS)


# ---- lines ------------------------------------------------------------------------------ #
def _lines(image, o: PhotoOptions, w: float, h: float) -> List[Stroke]:
    from PIL import ImageFilter

    from ..fonts.centerline import trace_centerline

    per_mm = LINE_PX[o.detail]
    small = _resized(image, w, h, per_mm).filter(ImageFilter.GaussianBlur(0.7))
    # the paper: what is left when thin dark lines are painted over with their surroundings
    reach = max(3, int(per_mm * 1.5)) | 1
    paper = small.filter(ImageFilter.MaxFilter(reach)).filter(ImageFilter.GaussianBlur(per_mm * 2.5))
    ratio = np.asarray(small, float) / np.maximum(np.asarray(paper, float), 1.0)
    shift = o.dark / 50 * 0.12
    mask = _grown(ratio < INK + shift, ratio < FAINT_INK + shift, int(FAINT_REACH * per_mm))
    if not mask.any():
        return []
    strokes = [[((x + 0.5) / per_mm, (y + 0.5) / per_mm) for x, y in s] for s in trace_centerline(mask) if len(s)]
    return [s for s in strokes if len(s) == 1 or _length(s) > 0.4]


def _grown(sure: np.ndarray, maybe: np.ndarray, steps: int) -> np.ndarray:
    """Faint ink counts where it continues a clear line; a faint grid on its own does not."""
    mask = sure
    for _ in range(steps):
        p = np.pad(mask, 1)
        wide = p[1:-1, :-2] | p[1:-1, 1:-1] | p[1:-1, 2:]
        q = np.pad(wide, ((1, 1), (0, 0)))
        grown = (q[:-2] | q[1:-1] | q[2:]) & maybe
        if grown.sum() == mask.sum():
            break
        mask = grown
    return mask


def _length(s: Stroke) -> float:
    return sum(math.dist(a, b) for a, b in zip(s, s[1:]))


# ---- tones ------------------------------------------------------------------------------- #
def _darkness(image, o: PhotoOptions, w: float, h: float) -> np.ndarray:
    """0 (paper) .. 1 (full ink), SHADE_PX per millimetre."""
    from PIL import ImageFilter, ImageOps
    small = _resized(image, w, h, SHADE_PX).filter(ImageFilter.GaussianBlur(0.8))
    small = ImageOps.autocontrast(small, cutoff=1)
    d = 1.0 - np.asarray(small, float) / 255.0
    return np.clip(d, 0.0, 1.0) ** (2.0 ** (-o.dark / 25.0))


def _sample(d: np.ndarray, x: np.ndarray, y: np.ndarray) -> np.ndarray:
    col = np.clip((x * SHADE_PX).astype(int), 0, d.shape[1] - 1)
    row = np.clip((y * SHADE_PX).astype(int), 0, d.shape[0] - 1)
    return d[row, col]


def _waves(image, o: PhotoOptions, w: float, h: float) -> List[Stroke]:
    from PIL import Image, ImageFilter
    step = ROW_MM[o.detail]
    d = _darkness(image, o, w, h)
    # what one row stands for: the average over its height
    blurred = Image.fromarray((d * 255).astype(np.uint8)).filter(ImageFilter.BoxBlur(step * SHADE_PX / 2))
    d = np.asarray(blurred, float) / 255.0
    strokes: List[Stroke] = []
    for n in range(max(1, int(h / step))):
        y = (n + 0.5) * step
        tone = _sample(d, np.arange(0.0, w, 0.1), np.full(int(math.ceil(w / 0.1)), y))
        strokes.extend(_wave_row(tone, y, step, w))
    return strokes


def _wave_row(tone: np.ndarray, y: float, step: float, w: float) -> List[Stroke]:
    out: List[Stroke] = []
    current: Stroke = []
    x = phase = blank = 0.0
    while x <= w:
        dark = float(tone[min(int(x / 0.1), len(tone) - 1)])
        if dark < WHITE:
            blank += 0.5
            if blank > 3.0 and current:         # a short light gap is not worth a pen lift
                out.append(current)
                current = []
            if current:
                current.append((x, y))
            x += 0.5
            continue
        if blank > 0:
            phase = blank = 0.0
        cycles = (0.3 + 0.75 * dark) * 2.0 / step      # per millimetre
        current.append((x, y + 0.47 * step * min(1.0, dark * 1.15) * math.sin(phase)))
        dx = min(0.4, 1.0 / (cycles * 8.0))
        phase += 2 * math.pi * cycles * dx
        x += dx
    if current:
        out.append(current)
    return [_trim(s, y) for s in out if len(s) > 2]


def _trim(s: Stroke, y: float) -> Stroke:
    """Without the straight piece that led into the light."""
    while len(s) > 2 and s[-1][1] == y and s[-2][1] == y:
        s = s[:-1]
    return s


def _hatch(image, o: PhotoOptions, w: float, h: float) -> List[Stroke]:
    d = _darkness(image, o, w, h)
    step = HATCH_MM[o.detail]
    strokes: List[Stroke] = []
    for angle, offset, level in HATCH_LAYERS:
        ux, uy = math.cos(math.radians(angle)), math.sin(math.radians(angle))
        nx, ny = -uy, ux
        corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)]
        across = [x * nx + y * ny for x, y in corners]
        along = [x * ux + y * uy for x, y in corners]
        first = math.ceil(min(across) / step - offset)
        for k in range(first, int(max(across) / step - offset) + 1):
            c = (k + offset) * step
            t = np.arange(min(along), max(along), 0.2)
            x, y = c * nx + t * ux, c * ny + t * uy
            inside = (x >= 0) & (x <= w) & (y >= 0) & (y <= h)
            ink = inside & (_sample(d, x, y) >= level)
            for a, b in _runs(ink, bridge=3, least=4):
                strokes.append([(float(x[a]), float(y[a])), (float(x[b]), float(y[b]))])
    return strokes


def _runs(ink: np.ndarray, bridge: int, least: int) -> List[Tuple[int, int]]:
    """First and last index of every stretch of ink; short gaps closed, short stretches dropped."""
    out: List[Tuple[int, int]] = []
    for i in np.flatnonzero(ink).tolist():
        if out and i - out[-1][1] <= bridge:
            out[-1] = (out[-1][0], i)
        else:
            out.append((i, i))
    return [(a, b) for a, b in out if b - a >= least]
