"""Engineering drawings (DXF, SVG, vector PDF) -> pen strokes, true to scale.

Lines keep their types: dashes are separate strokes, a thick line is drawn by
two passes next to each other.  Lettering is written with a stroke font,
because the outlines of a normal font would come out hollow.
"""

from __future__ import annotations

import copy
import ctypes
import io
import math
import os
import re
import threading
from contextlib import contextmanager
from dataclasses import dataclass, replace
from importlib import resources
from typing import Any, Callable, Dict, Iterable, Iterator, List, NamedTuple, Optional, Sequence, Tuple

from ..layout.typeface import EXPANSIONS, SUBSCRIPTS, SUPERSCRIPTS, GlyphShape, Typeface, kern
from .model import DocumentError

Point = Tuple[float, float]
Stroke = List[Point]

EXTENSIONS = (".dxf", ".svg")
FLAT = 0.04             # mm, how far a chord may be from its curve
PEN_STEP = 0.3          # mm between the two passes of a thick line
THICK = 0.45            # mm; and clearly thicker than the thin lines of the same drawing
GAP = 1.0               # mm, the smallest gap between dashes that still shows on paper
FILL_STEP = 0.35        # mm between the lines that blacken an arrow head
FILL_LIMIT = 8.0        # mm; larger filled shapes are only outlined
MAX_POINTS = 400_000
CAP = 1.45              # height of capitals in x-heights, if the font cannot be measured
_DXF_UNITS = {1: 25.4, 2: 304.8, 4: 1.0, 5: 10.0, 6: 1000.0, 14: 100.0}     # $INSUNITS
_GAP, _SPACE = 0.36, 1.1    # x-heights
METRICS = "technical.ttf"   # widths of the technical font, for the DXF library
_SMALL = 0.6                # size of raised and lowered figures


@dataclass(frozen=True)
class DrawingOptions:
    scale: float = 0.0          # 0: as large as the sheet allows
    rotate: int = 0             # degrees, clockwise
    thick: bool = True          # two passes for thick lines
    lettering: str = "technical"        # or "chosen": the font of the notes

    def __post_init__(self) -> None:
        if (not (self.scale == 0 or 0.001 <= self.scale <= 1000) or self.rotate not in (0, 90, 180, 270)
                or self.lettering not in ("technical", "chosen")):
            raise DocumentError("unknown drawing setting")

    @classmethod
    def build(cls, values: Dict[str, Any]) -> "DrawingOptions":
        try:
            return cls(float(values.get("scale") or 0), int(values.get("rotate") or 0),
                       str(values.get("thick", True)).lower() not in ("false", "0", "no"),
                       str(values.get("lettering") or "technical"))
        except DocumentError:
            raise
        except (TypeError, ValueError):
            raise DocumentError("a drawing setting is not a number") from None


@dataclass
class Line:
    points: Stroke              # mm, y down
    weight: float = 0.0         # mm
    dashes: Sequence[float] = ()        # mm, ink and gap in turn
    start: float = 0.0          # mm into the dashes


class Sheet:
    """Collects lines in drawing coordinates (mm, y down)."""

    def __init__(self, fonts: Sequence) -> None:
        self.lines: List[Line] = []
        self.face = Typeface(fonts)
        shape = self.face.glyph("Н") or self.face.glyph("H")
        ys = [y for s in shape.strokes for _, y in s] if shape else []
        self.cap = -min(ys) if ys and min(ys) < -0.5 else CAP
        self._room = MAX_POINTS

    def add(self, points: Iterable[Point], weight: float = 0.0,
            dashes: Sequence[float] = (), start: float = 0.0) -> None:
        pts = [(float(x), float(y)) for x, y in points]
        if not pts or not all(math.isfinite(v) for p in pts for v in p):
            return
        self._room -= len(pts)
        if self._room < 0:
            raise DocumentError("the drawing has too many lines", "drawing_lines")
        self.lines.append(Line(pts, weight, dashes, start))

    def letter(self, ch: str) -> Tuple[Optional[GlyphShape], float, float]:
        """The glyph, its size and how far up it stands (x-heights)."""
        for small, up in ((SUPERSCRIPTS, 0.6 * self.cap), (SUBSCRIPTS, -0.2 * self.cap)):
            if ch in small:
                return self.face.glyph(small[ch]), _SMALL, up
        return (None if ch.isspace() else self.face.glyph(ch)), 1.0, 0.0

    def _set(self, text: str) -> Iterator[Tuple[float, float, float, GlyphShape]]:
        """(x, size, height above the baseline, glyph) of every letter, in x-heights."""
        x, previous, word = 0.0, None, False
        for ch in "".join(EXPANSIONS.get(c, c) for c in text):
            shape, size, up = self.letter(ch)
            if shape is None:
                x, previous = x + _SPACE, None
                continue
            # signs have little ink to face: letters would run into them
            x += _GAP - kern(previous, shape) * (1.0 if word and ch.isalnum() else 0.5) if previous else 0.0
            yield x, size, up, shape
            x, previous, word = x + shape.width * size, (shape if size == 1.0 else None), ch.isalnum()
            if previous is None:
                x += _GAP / 2

    def text_width(self, text: str) -> float:
        """In cap heights."""
        return max((x + shape.width * size for x, size, _, shape in self._set(text)), default=0.0) / self.cap

    def text(self, text: str, place: Callable[[float, float], Point], weight: float = 0.0) -> None:
        """place: (along the baseline, up from it), in cap heights -> drawing coordinates."""
        for x, size, up, shape in self._set(text):
            for stroke in shape.strokes:
                self.add((place((x + px * size) / self.cap, (up - py * size) / self.cap) for px, py in stroke), weight)

    def fill(self, loops: Sequence[Stroke], weight: float = 0.0) -> None:
        """A filled shape: blackened when it is small (an arrow head), else outlined."""
        loops = [lp for lp in loops if len(lp) > 1]
        if not loops:
            return
        xs, ys = zip(*(p for lp in loops for p in lp))
        w, h = max(xs) - min(xs), max(ys) - min(ys)
        if min(w, h) < 1.2 * PEN_STEP:          # a line drawn as a thin box
            if w >= h:
                return self.add([(min(xs), (min(ys) + max(ys)) / 2), (max(xs), (min(ys) + max(ys)) / 2)], max(h, weight))
            return self.add([((min(xs) + max(xs)) / 2, min(ys)), ((min(xs) + max(xs)) / 2, max(ys))], max(w, weight))
        for lp in loops:
            self.add(lp if lp[0] == lp[-1] else [*lp, lp[0]])
        if max(w, h) > FILL_LIMIT:
            return
        y = min(ys) + FILL_STEP
        while y < max(ys):
            cuts = []
            for lp in loops:
                for (x0, y0), (x1, y1) in zip(lp, [*lp[1:], lp[0]]):
                    if (y0 <= y) != (y1 <= y):
                        cuts.append(x0 + (y - y0) * (x1 - x0) / (y1 - y0))
            cuts.sort()
            for a, b in zip(cuts[::2], cuts[1::2]):
                if b - a > 0.1:
                    self.add([(a, y), (b, y)])
            y += FILL_STEP


# ---- the whole drawing ------------------------------------------------------------------- #
class Drawn(NamedTuple):
    strokes: List[Stroke]       # mm from the drawing's top left corner
    width: float                # mm on paper
    height: float
    scale: float                # 0.5 is 1:2
    missing: List[str]          # characters no font has


def is_drawing(filename: str, asked: bool = False) -> bool:
    """DXF and SVG always are, a PDF is when it is asked to be taken as one."""
    return filename.lower().endswith((*EXTENSIONS, ".pdf") if asked else EXTENSIONS)


def draw_drawing(data: bytes, filename: str, options: DrawingOptions, fonts: Sequence,
                 width: float, height: float, page: int = 1) -> Drawn:
    """What the pen has to draw; refused when it does not fit into width x height."""
    sheet = Sheet(fonts)
    ext = os.path.splitext(filename)[1].lower()
    read = {".dxf": _read_dxf, ".svg": _read_svg, ".pdf": _read_pdf}.get(ext)
    if read is None:
        raise DocumentError(f"not a drawing: {filename}")
    read(data, sheet, *([page] if ext == ".pdf" else []))
    if not sheet.lines:
        raise DocumentError("the drawing has no lines: a scan is a picture, open it as a photo", "drawing_empty")
    lines = [replace(ln, points=_turned(ln.points, options.rotate)) for ln in sheet.lines]
    xs, ys = zip(*(p for ln in lines for p in ln.points))
    x0, y0, w, h = min(xs), min(ys), max(xs) - min(xs), max(ys) - min(ys)
    room = PEN_STEP if options.thick else 0.0      # the second pass must fit, too
    fit = min((width - room) / w if w else math.inf, (height - room) / h if h else math.inf)
    if not math.isfinite(fit):
        raise DocumentError("the drawing is a single point")
    k = options.scale or fit
    if k > fit * 1.0005:
        raise DocumentError(f"the drawing is {w * k:.0f} x {h * k:.0f} mm at this scale and the plotter reaches "
                            f"{width:.0f} x {height:.0f} mm: choose a smaller scale (at most {fit:.3g})", "drawing_large",
                            size=f"{w * k:.0f}×{h * k:.0f}", room=f"{width:.0f}×{height:.0f}", most=_ratio(fit))
    half = room / 2
    strokes: List[Stroke] = []
    thick = _thick_from([ln.weight for ln in lines])
    for ln in lines:
        points = [((x - x0) * k + half, (y - y0) * k + half) for x, y in ln.points]
        pattern = [abs(d) * k for d in ln.dashes]
        grow = max(1.0, GAP / max(min(pattern[1::2], default=0.0), 1e-3))
        for part in dashed(points, [d * grow for d in pattern], ln.start * k * grow):
            if options.thick and ln.weight >= thick and len(part) > 1:
                strokes += [_beside(part, PEN_STEP / 2), _beside(part, -PEN_STEP / 2)]
            else:
                strokes.append(part)
    return Drawn(strokes, w * k + room, h * k + room, k, sorted(sheet.face.missing))


def _ratio(scale: float) -> str:
    """Rounded to the smaller side."""
    return f"{math.floor(scale * 100) / 100:g}:1" if scale >= 1 else f"1:{math.ceil(100 / scale) / 100:g}"


def _turned(points: Stroke, degrees: int) -> Stroke:
    turn = {0: lambda x, y: (x, y), 90: lambda x, y: (-y, x), 180: lambda x, y: (-x, -y), 270: lambda x, y: (y, -x)}[degrees]
    return [turn(x, y) for x, y in points]


def _thick_from(weights: Sequence[float]) -> float:
    known = [w for w in weights if w > 0.02]
    return max(THICK, 1.6 * min(known)) if known else math.inf


def _beside(points: Stroke, d: float) -> Stroke:
    """The polyline moved sideways by d, corners mitred."""
    closed = len(points) > 2 and math.dist(points[0], points[-1]) < 1e-6
    pts = [p for i, p in enumerate(points) if not i or math.dist(p, points[i - 1]) > 1e-9]
    if len(pts) < 2:
        return points
    normals = []
    for (x0, y0), (x1, y1) in zip(pts, pts[1:]):
        n = math.hypot(x1 - x0, y1 - y0)
        normals.append((-(y1 - y0) / n, (x1 - x0) / n))
    out: Stroke = []
    for i, (x, y) in enumerate(pts):
        a = normals[i - 1] if i else (normals[-1] if closed else normals[0])
        b = normals[i] if i < len(normals) else (normals[0] if closed else normals[-1])
        mx, my = a[0] + b[0], a[1] + b[1]
        size = mx * mx + my * my
        f = min(2.0 / size, 2.0) if size > 1e-6 else 0.0
        out.append((x + mx * f * d, y + my * f * d))
    return out


def _curve(at: Callable[[float], Point], length: float) -> Stroke:
    """A smooth curve as chords, finer where it is long."""
    n = max(4, min(400, math.ceil(math.sqrt(length) * 3)))
    return [at(i / n) for i in range(n + 1)]


def _cubic(p0: Point, p1: Point, p2: Point, p3: Point) -> Stroke:
    def at(t: float) -> Point:
        u = 1 - t
        a, b, c, d = u * u * u, 3 * u * u * t, 3 * u * t * t, t * t * t
        return (a * p0[0] + b * p1[0] + c * p2[0] + d * p3[0], a * p0[1] + b * p1[1] + c * p2[1] + d * p3[1])
    return _curve(at, math.dist(p0, p1) + math.dist(p1, p2) + math.dist(p2, p3))


def dashed(points: Stroke, pattern: Sequence[float], offset: float = 0.0) -> List[Stroke]:
    """Cut a polyline into dashes; pattern: lengths of ink and gap in turn."""
    pattern = list(pattern) * (1 + len(pattern) % 2)
    if not pattern or min(pattern[1::2]) < 0.2 or sum(pattern) > 1e5:
        return [points]
    i, left = 0, 0.0
    offset %= sum(pattern)
    while offset >= pattern[i]:
        offset -= pattern[i]
        i = (i + 1) % len(pattern)
    left = pattern[i] - offset
    out: List[Stroke] = []
    current: Stroke = [points[0]] if i % 2 == 0 else []
    for (x0, y0), (x1, y1) in zip(points, points[1:]):
        length, done = math.hypot(x1 - x0, y1 - y0), 0.0
        while length - done > left:
            done += left
            p = (x0 + (x1 - x0) * done / length, y0 + (y1 - y0) * done / length)
            if i % 2 == 0:
                out.append([*current, p])
                current = []
            else:
                current = [p]
            i = (i + 1) % len(pattern)
            left = max(pattern[i], 1e-6)
        left -= length - done
        if i % 2 == 0:
            current.append((x1, y1))
    if len(current) > 1:
        out.append(current)
    return out


# ---- DXF ------------------------------------------------------------------------------------ #
_measured, _ours = threading.Lock(), False


def _measure_with_our_letters() -> None:
    """The library aligns and wraps lettering by the fonts of the computer: a drawing would
    look different on every one.  Here it knows one font, as wide as the letters that are drawn."""
    global _ours
    from ezdxf.fonts.fonts import font_manager
    with _measured:
        if not _ours:
            font_manager.clear()
            font_manager.scan_all([str(resources.files("vecscribe") / "data" / "fonts")])
            font_manager.add_synonyms({METRICS: "ArialUni.ttf"})        # what it takes for a font it has not
            _ours = True


def _read_dxf(data: bytes, sheet: Sheet) -> None:
    try:
        import ezdxf
        from ezdxf import recover
        from ezdxf.addons.drawing import RenderContext
        from ezdxf.addons.drawing.backend import BackendInterface
        from ezdxf.addons.drawing.config import Configuration, HatchPolicy, ImagePolicy, LinePolicy
        from ezdxf.addons.drawing.frontend import UniversalFrontend
        from ezdxf.addons.drawing.pipeline import RenderPipeline2d
        from ezdxf.addons.drawing.pipeline import prepare_string_for_rendering
    except ImportError:
        raise DocumentError("DXF needs the ezdxf package: pip install ezdxf") from None
    _measure_with_our_letters()
    try:
        doc, _ = recover.read(io.BytesIO(data))
    except (ezdxf.DXFError, OSError, ValueError, KeyError, IndexError) as e:
        raise DocumentError(f"cannot read the DXF: {e}", "drawing_unreadable", why=str(e)) from None
    k = _DXF_UNITS.get(doc.units, 1.0)

    def at(p) -> Point:
        return (p.x * k, -p.y * k)

    class Collector(BackendInterface):
        dashes: Sequence[float] = ()

        def draw_line(self, start, end, properties) -> None:
            sheet.add([at(start), at(end)], properties.lineweight, self.dashes)

        def draw_solid_lines(self, lines, properties) -> None:
            for start, end in lines:
                self.draw_line(start, end, properties)

        def draw_point(self, pos, properties) -> None:
            sheet.add([at(pos)], 0.0)

        def draw_path(self, path, properties) -> None:
            sheet.add((at(p) for p in path.to_path().flattening(FLAT / k)), properties.lineweight, self.dashes)

        def draw_filled_paths(self, paths, properties) -> None:
            sheet.fill([[at(p) for p in path.to_path().flattening(FLAT / k)] for path in paths])

        def draw_filled_polygon(self, points, properties) -> None:
            sheet.fill([[at(p) for p in points.vertices()]])

        def ignore(self, *args: Any) -> None:
            pass
        configure = enter_entity = exit_entity = set_background = draw_image = clear = finalize = ignore

    class Pipeline(RenderPipeline2d):       # the dashes of the library fall apart at every chord of a curve
        def draw_line(self, start, end, properties) -> None:
            with self.linetype(properties):
                super().draw_line(start, end, properties)

        def draw_path(self, path, properties) -> None:
            with self.linetype(properties):
                super().draw_path(path, properties)

        @contextmanager
        def linetype(self, properties) -> Iterator[None]:
            size = properties.linetype_scale * self.get_vp_ltype_scale() * k
            pattern = properties.linetype_pattern
            self.backend.dashes = [abs(v) * size for v in pattern[:len(pattern) // 2 * 2]]
            yield
            self.backend.dashes = ()

        def draw_text(self, text, transform, properties, cap_height, dxftype="TEXT") -> None:
            text = prepare_string_for_rendering(text, dxftype)
            if not text.strip():
                return
            own = (sheet.text_width(text) + _GAP / sheet.cap) * cap_height
            try:        # the room the library left for it
                real = self.text_engine.get_text_line_width(text, properties.font or self.default_font_face, cap_height)
            except (RuntimeError, ValueError, KeyError, OSError):
                real = own
            squeeze = min(max(real / own, 0.6), 1.5) if own > 0 and real > 0 else 1.0
            sheet.text(text, lambda x, y: at(transform.transform((x * cap_height * squeeze, y * cap_height, 0))))

    config = Configuration(line_policy=LinePolicy.SOLID, hatch_policy=HatchPolicy.NORMAL, hatching_timeout=10.0,
                           image_policy=ImagePolicy.IGNORE, max_flattening_distance=FLAT / k)
    layout = doc.modelspace()
    if not len(layout):         # drawn on the paper
        layout = next((lo for lo in doc.layouts if len(lo)), layout)
    try:
        UniversalFrontend(RenderContext(doc), Pipeline(Collector()), config).draw_layout(layout)
    except DocumentError:
        raise
    except Exception as e:      # the library meets files of many programs
        raise DocumentError(f"cannot draw the DXF: {type(e).__name__}: {e}", "drawing_unreadable", why=str(e)) from None


# ---- SVG ------------------------------------------------------------------------------------- #
_SVG = "{http://www.w3.org/2000/svg}"
_HREF = "{http://www.w3.org/1999/xlink}href"
_SVG_PX = {"": 1.0, "px": 1.0, "pt": 96 / 72, "pc": 16.0, "mm": 96 / 25.4, "cm": 96 / 2.54, "in": 96.0, "q": 96 / 101.6, "em": 16.0, "ex": 8.0}
_MAX_USED = 200_000     # elements of symbols, drawn wherever they are used


def plain_svg(data: bytes) -> bytes:
    """Without what the library does not understand: pictures in pictures, symbols, and what is never seen."""
    import xml.etree.ElementTree as ET
    root = ET.fromstring(data)
    names = {el.get("id"): el for el in root.iter() if el.get("id")}
    changed = 0

    def name(el) -> str:
        return el.tag[len(_SVG):] if isinstance(el.tag, str) and el.tag.startswith(_SVG) else str(el.tag)

    def unseen(el) -> bool:
        styled = re.search(r"(?:^|;)\s*opacity\s*:\s*([^;]+)", el.get("style", ""))
        value = (styled.group(1) if styled else el.get("opacity", "1")).strip()
        return bool(re.fullmatch(r"0*(\.0*)?%?", value)) and value != ""

    def length(text: Optional[str], whole: float, default: float) -> float:
        m = re.fullmatch(r"\s*([-+]?(?:\d+\.?\d*|\.\d+)(?:[eE][-+]?\d+)?)\s*(%|[a-zA-Z]*)\s*", text or "")
        if not m or m.group(2).lower() not in (*_SVG_PX, "%"):
            return default
        return float(m.group(1)) * (whole / 100 if m.group(2) == "%" else _SVG_PX[m.group(2).lower()])

    def view(el) -> Optional[List[float]]:
        box = _numbers(el.get("viewBox"))
        return box if len(box) == 4 and min(box[2:]) > 0 else None

    def window(el, size: Tuple[float, float], place: str) -> Tuple[str, Tuple[float, float]]:
        """The transformation into a picture of this size, and the size of what is in it."""
        box = view(el)
        if not box:
            return place, size
        sx, sy = size[0] / box[2], size[1] / box[3]
        how = el.get("preserveAspectRatio", "xMidYMid").replace("defer", "").split() or ["xMidYMid"]
        dx = dy = 0.0
        if how[0] != "none":
            sx = sy = max(sx, sy) if "slice" in how else min(sx, sy)
            part = {"Min": 0.0, "Mid": 0.5, "Max": 1.0}
            dx = (size[0] - box[2] * sx) * part.get(how[0][1:4], 0.5)
            dy = (size[1] - box[3] * sy) * part.get(how[0][5:8], 0.5)
        return f"{place} translate({dx!r} {dy!r}) scale({sx!r} {sy!r}) translate({-box[0]!r} {-box[1]!r})", (box[2], box[3])

    def group(el, children, size: Tuple[float, float], inner, depth: int):
        x, y = length(el.get("x"), size[0], 0.0), length(el.get("y"), size[1], 0.0)
        own = (length(el.get("width"), size[0], length(inner.get("width"), size[0], size[0])),
               length(el.get("height"), size[1], length(inner.get("height"), size[1], size[1])))
        place, within = window(inner, own, f"translate({x!r} {y!r})")
        kept = {k: v for k, v in el.attrib.items() if k not in ("x", "y", "width", "height", "viewBox", "preserveAspectRatio", "href", _HREF)}
        kept["transform"] = f"{el.get('transform', '')} {place}".strip()
        g = ET.Element(_SVG + "g", kept)
        g.extend(copy.deepcopy(list(children)))
        walk(g, within, depth + 1)
        return g

    def walk(parent, size: Tuple[float, float], depth: int) -> None:
        nonlocal changed
        for el in list(parent):
            kind = name(el)
            if kind in ("symbol", "marker", "mask") or unseen(el):
                changed += 1
                parent.remove(el)
                continue
            target = names.get((el.get("href") or el.get(_HREF) or "").lstrip("#")) if kind == "use" else None
            inner = el if kind == "svg" else target if target is not None and name(target) in ("symbol", "svg") else None
            if inner is None:
                walk(el, size, depth)
                continue
            changed += sum(1 for _ in inner.iter())
            if changed > _MAX_USED:
                raise DocumentError("the drawing has too many lines", "drawing_lines")
            place = list(parent).index(el)
            parent.remove(el)
            if depth < 8:
                parent.insert(place, group(el, inner, size, inner, depth))

    box = view(root)
    whole = (box[2], box[3]) if box else (length(root.get("width"), 100.0, 100.0), length(root.get("height"), 100.0, 100.0))
    walk(root, whole, 0)
    if not changed:
        return data
    return ET.tostring(root)


def _read_svg(data: bytes, sheet: Sheet) -> None:
    try:
        import svgelements as svg
    except ImportError:
        raise DocumentError("SVG needs the svgelements package: pip install svgelements") from None
    if b"<!ENTITY" in data[:20000]:
        raise DocumentError("SVG files that define entities are not accepted")
    try:
        root = svg.SVG.parse(io.BytesIO(plain_svg(data)), reify=False, ppi=96)
        elements = list(root.elements())
    except DocumentError:
        raise
    except Exception as e:
        raise DocumentError(f"cannot read the SVG: {type(e).__name__}: {e}", "drawing_unreadable", why=str(e)) from None
    k = 25.4 / 96

    def at(p) -> Point:
        return (p.x * k, p.y * k)

    def hidden(e) -> bool:
        return e.values.get("display") == "none" or e.values.get("visibility") in ("hidden", "collapse")

    for e in elements:
        if isinstance(e, svg.Text) and e.text and not hidden(e):
            _svg_text(e, sheet, k, svg)
        if not isinstance(e, svg.Shape) or hidden(e):
            continue
        stroke = e.stroke is not None and e.stroke.value is not None and e.stroke.alpha != 0 and e.stroke.hex != "#ffffff"
        fill = e.fill is not None and e.fill.value is not None and e.fill.alpha != 0 and e.fill.hex != "#ffffff"
        loops = []
        path = svg.Path(e)
        shown, size = path.transform, math.sqrt(abs(path.transform.determinant)) * k
        path.transform = svg.Matrix()       # applied to the points: an arc does not stay one when it is skewed

        def of(p, shown=shown) -> Point:
            return at(shown.point_in_matrix_space(p))

        for sub in path.as_subpaths():
            points: Stroke = []
            for seg in svg.Path(sub):
                if isinstance(seg, svg.Move) or seg.end is None:
                    if seg.end is not None:
                        points = [of(seg.end)]
                elif isinstance(seg, (svg.Line, svg.Close)):
                    points.append(of(seg.end))
                else:
                    points += _curve(lambda t, seg=seg: of(seg.point(t)), seg.length(error=1e-2) * size)[1:]
            if points:
                loops.append(points)
        if stroke:
            weight = float(e.stroke_width or 0) * size
            pattern = [v * size for v in _numbers(e.values.get("stroke-dasharray"))]
            pattern *= 1 + len(pattern) % 2
            start = sum(_numbers(e.values.get("stroke-dashoffset"))[:1]) * size
            for points in loops:
                sheet.add(points, weight, pattern, start)
        elif fill:
            sheet.fill(loops)


def _numbers(text: Optional[str]) -> List[float]:
    out = []
    for word in (text or "").replace(",", " ").split():
        try:
            out.append(float(word.rstrip("pxmt")))
        except ValueError:
            return []
    return out


def _svg_text(e, sheet: Sheet, k: float, svg) -> None:
    size = float(e.font_size or 16) * 0.7       # capitals of a normal font
    text = " ".join(str(e.text).split())
    width = sheet.text_width(text) * size
    shift = {"middle": -width / 2, "end": -width}.get(e.anchor, 0.0)
    m = e.transform

    def place(x: float, y: float) -> Point:
        p = m.point_in_matrix_space(svg.Point(float(e.x) + shift + x * size, float(e.y) - y * size))
        return (p.x * k, p.y * k)
    sheet.text(text, place)


# ---- PDF -------------------------------------------------------------------------------------- #
_Matrix = Tuple[float, float, float, float, float, float]


def _read_pdf(data: bytes, sheet: Sheet, page: int) -> None:
    import pypdfium2.raw as c

    from .pdf import open_pdf, select_pages
    with open_pdf(data) as doc:
        p = doc[select_pages(len(doc), [page])[0]]
        pdf_paths(p, sheet)
        _pdf_text(p.get_textpage(), _pdf_place(p), sheet, c)


def _pdf_place(page) -> Callable[[float, float], Point]:
    """From the points of a page to mm from its top left corner, the way it is shown."""
    place, k = pdf_turn(page), 25.4 / 72
    height = page.get_height()

    def at(x: float, y: float) -> Point:
        x, y = place(x, y)
        return (x * k, (height - y) * k)
    return at


def pdf_turn(page) -> Callable[[float, float], Point]:
    """A page may be shown turned: where a point of it is then, y up."""
    turn, w, h = page.get_rotation(), page.get_width(), page.get_height()      # as it is shown
    return {90: lambda x, y: (y, h - x), 180: lambda x, y: (w - x, h - y),
            270: lambda x, y: (w - y, x)}.get(turn, lambda x, y: (x, y))


def pdf_paths(page, sheet) -> None:
    """Every line and filled shape of a page, in mm from its top left corner."""
    import pypdfium2.raw as c
    at = _pdf_place(page)

    def walk(count: int, get: Callable[[int], Any], m: _Matrix, depth: int) -> None:
        for i in range(count):
            obj = get(i)
            kind = c.FPDFPageObj_GetType(obj)
            own = _times(_matrix(obj, c), m)
            if kind == c.FPDF_PAGEOBJ_PATH:
                _pdf_path(obj, own, at, sheet, 25.4 / 72, c)
            elif kind == c.FPDF_PAGEOBJ_FORM and depth < 8:
                walk(c.FPDFFormObj_CountObjects(obj), lambda n, o=obj: c.FPDFFormObj_GetObject(o, n), own, depth + 1)

    walk(c.FPDFPage_CountObjects(page), lambda n: c.FPDFPage_GetObject(page, n), (1, 0, 0, 1, 0, 0), 0)


def _matrix(obj, c) -> _Matrix:
    m = c.FS_MATRIX()
    c.FPDFPageObj_GetMatrix(obj, m)
    return (m.a, m.b, m.c, m.d, m.e, m.f)


def _times(m: _Matrix, n: _Matrix) -> _Matrix:
    a, b, cc, d, e, f = m
    A, B, C, D, E, F = n
    return (a * A + b * C, a * B + b * D, cc * A + d * C, cc * B + d * D, e * A + f * C + E, e * B + f * D + F)


def _pdf_path(obj, m: _Matrix, at: Callable[[float, float], Point], sheet: Sheet, k: float, c) -> None:
    fill, stroke = ctypes.c_int(), c.FPDF_BOOL()
    c.FPDFPath_GetDrawMode(obj, fill, stroke)
    colours = [ctypes.c_uint() for _ in range(4)]
    (c.FPDFPageObj_GetStrokeColor if stroke.value else c.FPDFPageObj_GetFillColor)(obj, *colours)
    if not (fill.value or stroke.value) or min(v.value for v in colours[:3]) > 250 or colours[3].value == 0:
        return          # nothing, or white

    def point(x: float, y: float) -> Point:
        return at(x * m[0] + y * m[2] + m[4], x * m[1] + y * m[3] + m[5])

    loops: List[Stroke] = []
    bezier: List[Point] = []
    x, y = ctypes.c_float(), ctypes.c_float()
    for i in range(c.FPDFPath_CountSegments(obj)):
        seg = c.FPDFPath_GetPathSegment(obj, i)
        c.FPDFPathSegment_GetPoint(seg, x, y)
        p = point(x.value, y.value)
        kind = c.FPDFPathSegment_GetType(seg)
        if kind == c.FPDF_SEGMENT_MOVETO or not loops:
            loops.append([p])
        elif kind == c.FPDF_SEGMENT_BEZIERTO:
            bezier.append(p)
            if len(bezier) == 3:
                loops[-1] += _cubic(loops[-1][-1], *bezier)[1:]
                bezier = []
        else:
            loops[-1].append(p)
        if c.FPDFPathSegment_GetClose(seg) and loops[-1][0] != loops[-1][-1]:
            loops[-1].append(loops[-1][0])
    if not stroke.value:
        return sheet.fill(loops)
    size = math.sqrt(abs(m[0] * m[3] - m[1] * m[2])) * k
    width = ctypes.c_float()
    c.FPDFPageObj_GetStrokeWidth(obj, width)
    phase = ctypes.c_float()
    c.FPDFPageObj_GetDashPhase(obj, phase)
    count = c.FPDFPageObj_GetDashCount(obj)
    pattern: List[float] = []
    if count > 0:
        array = (ctypes.c_float * count)()
        c.FPDFPageObj_GetDashArray(obj, array, count)
        pattern = [v * size for v in array] * (1 + count % 2)
    for points in loops:
        if len(points) > 1:
            sheet.add(points, width.value * size, pattern, phase.value * size)


def _pdf_text(text_page, at: Callable[[float, float], Point], sheet: Sheet, c) -> None:
    """Every character where it stands; its box tells the size, whatever the font claims."""
    x, y = ctypes.c_double(), ctypes.c_double()
    for i in range(text_page.count_chars()):
        ch = text_page.get_text_range(i, 1)
        if not ch or ch.isspace() or not ch.isprintable():
            continue
        shape = sheet.letter(ch)[0]
        if shape is None or not c.FPDFText_GetCharOrigin(text_page, i, x, y):
            continue
        angle = -float(c.FPDFText_GetCharAngle(text_page, i))      # pdfium counts clockwise
        cos, sin = math.cos(angle), math.sin(angle)
        left, bottom, right, top = text_page.get_charbox(i)
        upright = abs(sin) < 0.5
        wide, tall = (right - left, top - bottom) if upright else (top - bottom, right - left)
        ys = [py for s in shape.strokes for _, py in s]
        ink = max(ys) - min(ys)
        if tall <= 0 or ink <= 0.05:        # a dash or a dot: the font size has to do
            unit = c.FPDFText_GetFontSize(text_page, i) * 0.48
        else:
            unit = tall / ink
        sx = min(max(wide / (shape.width * unit), 0.5), 2.0) if shape.width * unit > 0 and wide > 0 else 1.0
        if upright and cos > 0 and ink > 0.05:
            ox, oy = left, bottom + max(ys) * unit       # boxes are more exact than origins
        else:
            ox, oy = x.value, y.value
        for s in shape.strokes:
            sheet.add(at(ox + px * unit * sx * cos + py * unit * sin, oy + px * unit * sx * sin - py * unit * cos)
                      for px, py in s)
