"""Photo -> pen strokes: a drawing traced, or the tones of a picture shaded.

A pen knows only ink and no ink, so a photo has to be drawn with the density of
lines.  Several ways, because pictures differ; "auto" takes lines for a drawing and pen
for everything else:

lines   dark lines on light paper (a drawing, a diagram, handwriting): uneven
        light is taken out, what is darker than the paper around it is traced
pen, contours   like a drawing with a pen, see portrait.py
waves   one line per row that swings more and faster where it is dark; hardly
        any pen lifts, so the quickest way to draw a portrait
hatch   crossed parallel lines, more layers where it is dark
shade   worked out like a pen drawing: rows as close as the line of the pen is wide,
        few where it is light, all of them and a layer across where it is black;
        thin dark lines and hard edges are drawn along.  The longest to draw
"""

from __future__ import annotations

import io
import math
from dataclasses import dataclass, fields
from typing import Any, Dict, List, Tuple

import numpy as np

from .model import DocumentError
from .portrait import contours, is_line_art, pen_drawing, steady

Stroke = List[Tuple[float, float]]

EXTENSIONS = (".jpg", ".jpeg", ".png", ".webp", ".bmp", ".gif", ".tif", ".tiff")
MODES = ("auto", "lines", "contours", "pen", "waves", "hatch", "shade")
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
PITCH_MM = {"coarse": 0.6, "normal": 0.45, "fine": 0.35}    # shading: from row to row, the width of a pen's line
ROW_PX = 4                      # pixels per row
LEAST_RANGE = 0.2               # a picture flatter than this is not stretched from paper to black
TONE_POWER, LIGHTEST, BLACK = 1.6, 0.04, 0.96       # of the light; the darkness of the first row and of all rows
# angle in degrees; from which to which tone the even rows come in, then the odd ones
SHADE_LAYERS = ((-52, (0.0, 0.5), (0.75, 1.0)), (14, (0.5, 0.75), (0.93, 0.99)))
EVEN_ORDER = np.array((0, 2, 1, 3))     # the rows between come in last, so light tones are even
DASH_ROWS, GAP_ROWS = 22, 10    # length of a pen stroke in a light tone, and of what closes a dark one
LINK, SOLID_LINK, SOLID = 2.1, 13.0, 0.85   # rows the pen goes on over without a lift; the latter where it is black
HAIR, FAINT_HAIR = 0.35, 0.2    # darker than both sides of it: a line of its own
EDGE_DARK, EDGE_LIGHT = 0.7, 0.2        # tones that meet in a hard edge


@dataclass(frozen=True)
class PhotoOptions:
    mode: str = "auto"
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
        except DocumentError:
            raise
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
    mode = chosen_mode(image, options)
    draw = {"lines": _lines, "waves": _waves, "hatch": _hatch, "shade": _shade, "pen": _pen, "contours": _contours}[mode]
    strokes = [_clip(s, w, h) for s in draw(image, options, w, h) if s]
    if not strokes:
        raise DocumentError("nothing dark enough to draw was found: make it darker", "photo_faint")
    return strokes, w, h


def chosen_mode(image, options: PhotoOptions) -> str:
    if options.mode != "auto":
        return options.mode
    return "lines" if is_line_art(image) else "pen"


def _pen(image, o: PhotoOptions, w: float, h: float) -> List[Stroke]:
    return pen_drawing(image, o.detail, o.dark, w, h)


def _contours(image, o: PhotoOptions, w: float, h: float) -> List[Stroke]:
    return contours(image, o.detail, o.dark, w, h)


def open_photo(data: bytes):
    from PIL import Image, ImageOps, UnidentifiedImageError
    if data[4:12] in (b"ftypheic", b"ftypheix", b"ftypmif1", b"ftypavif"):
        raise DocumentError("HEIC photos are not supported: save it as JPEG", "photo_heic")
    try:
        image = Image.open(io.BytesIO(data))
        if image.width * image.height > MAX_PIXELS:
            raise DocumentError("the photo is too large", "photo_large")
        image = ImageOps.exif_transpose(image)
        if image.mode[0] in "IF":       # 16 bits and more: Pillow would cut them off
            image = _eight_bits(image)
        if image.mode in ("RGBA", "LA", "PA") or "transparency" in image.info:
            image = image.convert("RGBA")
            paper = Image.new("RGBA", image.size, "white")
            image = Image.alpha_composite(paper, image)
        return image.convert("L")
    except DocumentError:
        raise
    except (UnidentifiedImageError, OSError, ValueError, SyntaxError, Image.DecompressionBombError) as e:
        raise DocumentError(f"cannot read the photo: {e}", "photo_unreadable") from None


def _eight_bits(image):
    """Grey of 16 bits, or numbers of any size, as 0..255."""
    from PIL import Image
    tones = np.nan_to_num(np.asarray(image).astype(float))
    if image.mode[0] == "F":
        top = 1.0 if tones.max(initial=0.0) <= 1.0 else 255.0
    else:
        top = 65535.0 if image.mode != "I" or tones.max(initial=0.0) > 255 else 255.0
    return Image.fromarray(np.rint(np.clip(tones / top, 0.0, 1.0) * 255).astype(np.uint8))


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
    d = np.clip(d, 0.0, 1.0)
    return steady(np.power(d, 2.0 ** (-o.dark / 25.0)), 36) if o.dark else d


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
        # exact numbers: cos and sin of the computer would place the rows a hair apart elsewhere
        ux, uy = {0: (1.0, 0.0), 45: (math.sqrt(0.5), math.sqrt(0.5)), 135: (-math.sqrt(0.5), math.sqrt(0.5))}[angle]
        nx, ny = -uy, ux
        corners = [(0.0, 0.0), (w, 0.0), (0.0, h), (w, h)]
        across = [x * nx + y * ny for x, y in corners]
        along = [x * ux + y * uy for x, y in corners]
        first = math.ceil(min(across) / step - offset)
        for k in range(first, int(max(across) / step - offset) + 1):
            c = (k + offset) * step
            # steps counted, not added up: np.arange with a fractional step is not the same everywhere
            t = min(along) + 0.2 * np.arange(max(0, math.ceil((max(along) - min(along)) / 0.2)))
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


# ---- shading ----------------------------------------------------------------------------- #
def _shade(image, o: PhotoOptions, w: float, h: float) -> List[Stroke]:
    pitch = PITCH_MM[o.detail]
    strokes, light = _hairs(_worked_out(image, o.dark, w, h, pitch), o.dark, w, h)
    edges, tone = _edges(_tone(light, o.dark), w, h)
    strokes += edges
    for n, (angle, even, odd) in enumerate(SHADE_LAYERS):
        if n:                           # the layer across is for areas, not for details
            tone = np.minimum(tone, _blurred(tone, ROW_PX))
        strokes += _shade_rows(tone, w, h, pitch, angle, even, odd, np.random.default_rng(n))
    return strokes


def _worked_out(image, darker: float, w: float, h: float, pitch: float) -> np.ndarray:
    """0 (black) .. 1 (paper): stretched over the full range, details and edges made clearer."""
    per_mm = ROW_PX / pitch
    v = np.asarray(_resized(image, w, h, per_mm), np.float32) / 255
    low, dark, bright, high = np.percentile(v, (0.5, 4, 88, 99.5)).tolist()
    span = high - low
    known = min(1.0, span / LEAST_RANGE)
    black = min(dark, low + 0.06 * span) * known
    white = max(bright, high - 0.06 * span)     # a light background is paper, unless made darker
    white += (high - white) * max(darker, 0.0) / 50
    white = 1 - (1 - white) * known
    v = np.clip((v - black) / (white - black), 0, 1)
    lighter = 0.4 * (1 - max(darker, 0.0) / 50)                 # less than darker: light parts keep their shading
    for size, amount in ((0.07 * min(w, h), 0.2), (2.0, 0.45)):
        mean = _blurred(v, size * per_mm)
        more = amount / (mean + 0.25) * (v - mean)
        v = np.clip(v + np.where(more > 0, lighter * more, more), 0, 1)
    return _blurred(v + 0.9 * (v - _blurred(v, 1.7)), 1.0)


def _tone(light: np.ndarray, darker: float) -> np.ndarray:
    """From 0 (the first row) to 1 (all rows) and beyond."""
    p = steady(np.power(np.float64(1) * light, TONE_POWER), 36)       # in doubles
    return (steady(np.power(1 - p, 2.0 ** (-darker / 25.0)), 36) - LIGHTEST) / (BLACK - LIGHTEST)


def _blurred(a: np.ndarray, px: float) -> np.ndarray:
    from PIL import Image, ImageFilter
    image = Image.fromarray((np.clip(a, 0, 1) * 255 + 0.5).astype(np.uint8))
    return np.asarray(image.filter(ImageFilter.GaussianBlur(px)), np.float32) / 255


def _extreme(a: np.ndarray, n: int, pick) -> np.ndarray:
    """np.maximum or np.minimum of the n x n pixels around, n odd."""
    for _ in range(2):
        a, seen = np.pad(a, ((n // 2, n // 2), (0, 0)), "edge"), 1
        while seen < n:
            step = min(seen, n - seen)
            a, seen = pick(a[:-step], a[step:]), seen + step
        a = a.T
    return a


def _hairs(light: np.ndarray, darker: float, w: float, h: float) -> Tuple[List[Stroke], np.ndarray]:
    """Thin dark lines, drawn along once, and the picture without them: rows would break them into crumbs."""
    def without(n: int) -> np.ndarray:
        return _extreme(_extreme(light, n, np.maximum), n, np.minimum)
    darker = min(darker, 0.0)           # the noise of a light background is not a line when made darker
    under = _tone(without(2 * ROW_PX - 1), darker)
    extra = _tone(light, darker) - under
    mask = _grown((extra > HAIR) & (under < 0.6), (extra > FAINT_HAIR) & (under < 0.7), 2 * ROW_PX)
    strokes = _traced(mask, w, h, 3 * ROW_PX)
    return strokes, np.where(_drawn(strokes, light.shape, w, h, 2 * ROW_PX), without(3 * ROW_PX + 1), light)


def _edges(tone: np.ndarray, w: float, h: float) -> Tuple[List[Stroke], np.ndarray]:
    """Lines just inside the hard edges of dark areas, and the tones that end there."""
    dark = _extreme(tone > EDGE_DARK, ROW_PX + 1, np.minimum)
    outside = _extreme(tone, 3 * ROW_PX + 1, np.minimum)
    ring = dark & ~_extreme(dark, 3, np.minimum) & (outside < EDGE_LIGHT)
    strokes = _traced(ring, w, h, 5 * ROW_PX)
    soft = (tone < EDGE_DARK) & _drawn(strokes, tone.shape, w, h, 3 * ROW_PX)
    tone = np.where(soft, outside, tone)
    return strokes, np.where(~dark & _drawn(strokes, tone.shape, w, h, ROW_PX + 1), -1.0, tone)


def _traced(mask: np.ndarray, w: float, h: float, least: float) -> List[Stroke]:
    """Strokes along the middle of the mask, longer than least pixels."""
    from ..fonts.centerline import trace_centerline
    if not mask.any():
        return []
    kx, ky = w / mask.shape[1], h / mask.shape[0]
    return [[((x + 0.5) * kx, (y + 0.5) * ky) for x, y in s]
            for s in trace_centerline(mask, sigma=2.0, eps=0.4) if _length(s) > least]


def _drawn(strokes: List[Stroke], shape: Tuple[int, ...], w: float, h: float, px: int) -> np.ndarray:
    """The pixels under these strokes, drawn px wide."""
    from PIL import Image, ImageDraw
    image = Image.new("L", (shape[1], shape[0]))
    draw = ImageDraw.Draw(image)
    for s in strokes:
        draw.line([(x * shape[1] / w - 0.5, y * shape[0] / h - 0.5) for x, y in s], fill=1, width=px)
    return np.asarray(image) > 0


def _shade_rows(tone: np.ndarray, w: float, h: float, pitch: float, angle: float, even: Tuple[float, float],
                odd: Tuple[float, float], rng) -> List[Stroke]:
    """Rows of one direction, each drawn where it is darker than its threshold."""
    ux, uy = round(math.cos(math.radians(angle)), 12), round(math.sin(math.radians(angle)), 12)     # see steady
    across = [y * ux - x * uy for x in (0, w) for y in (0, h)]
    along = [x * ux + y * uy for x in (0, w) for y in (0, h)]
    k = np.arange(math.ceil(min(across) / pitch), int(max(across) / pitch) + 1)
    s = min(along) + (pitch / ROW_PX) * np.arange(max(0, math.ceil((max(along) - min(along)) / (pitch / ROW_PX))))
    x, y = s * ux - k[:, None] * pitch * uy, s * uy + k[:, None] * pitch * ux
    t = _between(tone, x / w, y / h)
    over = t - _thresholds(k, len(s), even, odd, rng)
    rim = 0.4 * pitch                   # the pen is wide, its line stays within the picture
    over[(x < rim) | (x > w - rim) | (y < rim) | (y > h - rim)] = -1
    row, a, b = _stretches(over)
    keep = (b - a > 6 * ROW_PX) | (t[row, (a + b) // 2] > 0.3)      # short strokes in the light look like dirt
    return [s for s in _zigzags(row[keep], a[keep], b[keep], t, x, y) if _length(s) > 3 * pitch]


def _between(a: np.ndarray, x: np.ndarray, y: np.ndarray) -> np.ndarray:
    """a at these parts of its width and height."""
    px = np.clip(x * a.shape[1] - 0.5, 0, a.shape[1] - 1.001)
    py = np.clip(y * a.shape[0] - 0.5, 0, a.shape[0] - 1.001)
    c, r = px.astype(int), py.astype(int)
    fx, fy = px - c, py - r
    return (a[r, c] * (1 - fx) + a[r, c + 1] * fx) * (1 - fy) + (a[r + 1, c] * (1 - fx) + a[r + 1, c + 1] * fx) * fy


def _thresholds(k: np.ndarray, n: int, even: Tuple[float, float], odd: Tuple[float, float], rng) -> np.ndarray:
    """The tone from which each point of each row is drawn.

    A row consists of dashes of uneven length with thresholds of their own, so
    that a tone between two rows is drawn too and strokes end here and there.
    """
    half = k[:, None] // 2
    closing = k[:, None] % 2 == 1
    shift = np.where(closing, half % 2 * 0.5, rng.random(half.shape))
    cuts = np.arange(n // (GAP_ROWS * ROW_PX) + 4) + shift
    # not rng.uniform: numpy multiplies and adds it in one step on some processors only
    cuts = (cuts + (0.4 * rng.random(cuts.shape) - 0.2)) * np.where(closing, GAP_ROWS, DASH_ROWS) * ROW_PX
    dash = np.array([np.searchsorted(c, np.arange(n)) for c in cuts])
    # multiples of these spread evenly: over the dashes of many rows (disturbed, or it is a pattern), of one row
    stir = np.take_along_axis((0.24 * rng.random(cuts.shape) - 0.12), dash, 1)
    part = np.where(closing, half * 0.7549 + dash * 0.5698 + stir, rng.random(half.shape) + dash * 0.618) % 1
    light = even[0] + (even[1] - even[0]) * (EVEN_ORDER[half % 4] + part) / 4
    return np.where(closing, odd[0] + (odd[1] - odd[0]) * part, np.maximum(light, 0.05))


def _stretches(over: np.ndarray) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
    """Row, first and last sample of everything to be drawn; noise and short gaps that are not light do not count."""
    sure = np.where(np.abs(over) > 0.02, np.arange(over.shape[1]), 0)
    ink = np.take_along_axis(over, np.maximum.accumulate(sure, axis=1), 1) > 0
    row, a, b = _ink_runs(ink)
    for i in np.flatnonzero((row[1:] == row[:-1]) & (a[1:] - b[:-1] <= 2.5 * ROW_PX)).tolist():
        if over[row[i], b[i]:a[i + 1]].min() > -0.12:
            ink[row[i], b[i]:a[i + 1]] = True
    ink[:, 1:-1] &= ink[:, :-2] & ink[:, 2:]    # the pen is round
    return _ink_runs(ink)


def _ink_runs(ink: np.ndarray) -> Tuple[np.ndarray, np.ndarray, np.ndarray]:
    change = np.diff(np.pad(ink, ((0, 0), (1, 1))).astype(np.int8), axis=1)
    row, a = np.nonzero(change == 1)
    return row, a, np.nonzero(change == -1)[1] - 1


def _zigzags(row: np.ndarray, a: np.ndarray, b: np.ndarray, tone: np.ndarray, x: np.ndarray, y: np.ndarray
             ) -> List[Stroke]:
    """The pen goes on to a row below without a lift where the way there is short and dark.

    Stretch i has the ends 2i and 2i + 1; each end is joined to one other at most.
    """
    n = len(row)
    r, s = np.repeat(row, 2), np.column_stack((a, b)).ravel()
    wide = tone.shape[1] + 100
    key = r * wide + s
    order = np.argsort(key, kind="stable")       # the ends of a stretch of one sample have one key
    reach, found = int(SOLID_LINK * ROW_PX), []
    for down in (1, 2, 3):
        first = np.searchsorted(key[order], key + down * wide - reach)
        count = np.searchsorted(key[order], key + down * wide + reach, "right") - first
        i = np.repeat(np.arange(2 * n), count)
        j = order[np.arange(len(i)) + np.repeat(first - np.cumsum(count) + count, count)]
        away = np.sqrt(down * down + ((s[j] - s[i]) / ROW_PX) ** 2)
        way = np.linspace(0, 1, 33)[:, None]
        dark = tone[r[i] + np.rint(way * down).astype(int), s[i] + np.rint(way * (s[j] - s[i])).astype(int)].min(axis=0)
        good = ((away <= LINK) & (dark > 0.4)) | ((away <= SOLID_LINK) & (dark > SOLID))
        found.append(np.column_stack((r[j], away, i, j))[good])
    pairs = np.concatenate(found)
    pairs = pairs[np.lexsort((pairs[:, 1], pairs[:, 0]))][:, 2:].astype(int).tolist()
    link, group = [-1] * (2 * n), list(range(n))

    def root(i: int) -> int:
        while group[i] != i:
            group[i] = i = group[group[i]]
        return i

    for i, j in pairs:
        p, q = root(i // 2), root(j // 2)
        if link[i] < 0 and link[j] < 0 and p != q:
            group[p], link[i], link[j] = q, j, i
    points = list(zip(x[r, s].tolist(), y[r, s].tolist()))
    out, done = [], [False] * n
    for end in range(2 * n):
        if link[end] >= 0 or done[end // 2]:
            continue
        stroke: Stroke = []
        while end >= 0:
            done[end // 2] = True
            stroke += [points[end], points[end ^ 1]]
            end = link[end ^ 1]
        out.append(stroke)
    return out
