#!/usr/bin/env python3
"""Write the name the way the plotter would: the logo is real pen strokes.

Updates every place the name is drawn: the page header and the two logos.
"""

from __future__ import annotations

import re
from pathlib import Path
from typing import List, Tuple

from vexscribe.fonts import FontLibrary
from vexscribe.layout.typeface import Typeface, kern

NAME = "VexScribe"
ROOT = Path(__file__).resolve().parent.parent
WEB = ROOT / "src" / "vexscribe" / "web"
SIZE, GAP, SLANT, PAD = 20.0, 0.2, 0.06, 2.5
PEN = 'stroke-linecap="round" stroke-linejoin="round"'
BLUE, LIGHT_BLUE = "#1d46c4", "#a9c1ff"


def strokes() -> Tuple[str, List[float]]:
    """SVG path data of the name and its box: x, y, width, height."""
    face = Typeface([FontLibrary().get("caveat")])
    x, previous, paths, xs, ys = 0.0, None, [], [], []
    for ch in NAME:
        shape = face.glyph(ch)
        x += GAP - kern(previous, shape) if previous else 0.0
        for stroke in shape.strokes:
            points = [((x + px - py * SLANT) * SIZE, py * SIZE) for px, py in stroke]
            xs += [p[0] for p in points]
            ys += [p[1] for p in points]
            paths.append("M" + "L".join(f"{a:.1f} {b:.1f}" for a, b in points))
        x, previous = x + shape.width, shape
    return "".join(paths), [min(xs) - PAD, min(ys) - PAD, max(xs) - min(xs) + 2 * PAD,
                            max(ys) - min(ys) + 2 * PAD]


def logo(path: str, box: List[float], ink: str) -> str:
    """A notebook sheet with a pen stroke, and the name next to it."""
    _, y, w, side = box
    left = box[0] - side - 17.5
    grid = "".join(f"M{left + d:.1f} {y:.1f}v{side:.1f}M{left:.1f} {y + d:.1f}h{side:.1f}" for d in (10, 20, 30, 40))
    sheet = f'<rect x="{left:.1f}" y="{y:.1f}" width="{side:.1f}" height="{side:.1f}" rx="7"'
    return (f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{left - 3:.1f} {y - 3:.1f} '
            f'{box[0] + w - left + 6:.1f} {side + 6:.1f}" role="img" aria-label="{NAME}">'
            f'{sheet} fill="#ffffff"/><path d="{grid}" stroke="#cfdcf3" stroke-width="1" fill="none"/>'
            f'{sheet} fill="none" stroke="{BLUE}" stroke-width="2.4"/>'
            f'<g transform="translate({left + 8.5:.1f} {y + 0.6 * side:.1f}) scale(1.42)" fill="none" stroke="{BLUE}" '
            f'stroke-width="2.5" {PEN}><path d="M0 0C4-11 9-12 8.500-5S4.500 6 9 1 14-8 16.500-7.500 16 1.500 19 2 23-1 25-4"/></g>'
            f'<path d="{path}" fill="none" stroke="{ink}" stroke-width="2.6" {PEN}/></svg>\n')


def main() -> None:
    path, box = strokes()
    view = " ".join(f"{v:.1f}" for v in box)
    look = f'viewBox="{view}" fill="none" stroke="currentColor" stroke-width="2.6" {PEN}><path d="{path}"/></svg>'
    svg = "http://www.w3.org/2000/svg"
    (WEB / "wordmark.svg").write_text(f'<svg xmlns="{svg}" {look}\n', "utf-8")
    page = (WEB / "index.html").read_text("utf-8")
    header = f'<svg class="brand" role="img" aria-label="{NAME}" xmlns="{svg}" {look}'
    page, count = re.subn(r'<svg class="brand".*?</svg>', lambda m: header, page, flags=re.S)
    assert count == 1
    (WEB / "index.html").write_text(page, "utf-8")
    for name, ink in (("light", BLUE), ("dark", LIGHT_BLUE)):
        (ROOT / "docs" / f"logo-{name}.svg").write_text(logo(path, box, ink), "utf-8")
    print(NAME, view)


if __name__ == "__main__":
    main()
