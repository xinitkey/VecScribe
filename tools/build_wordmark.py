#!/usr/bin/env python3
"""Write the name the way the plotter would: the logo is real pen strokes."""

from __future__ import annotations

from pathlib import Path

from plotscribe.fonts import FontLibrary
from plotscribe.layout.typeface import Typeface, kern

OUT = Path(__file__).resolve().parent.parent / "src" / "plotscribe" / "web" / "wordmark.svg"
SIZE, GAP, SLANT = 20.0, 0.2, 0.06


def main() -> None:
    face = Typeface([FontLibrary().get("caveat")])
    x, previous, paths, xs, ys = 0.0, None, [], [], []
    for ch in "PlotScribe":
        shape = face.glyph(ch)
        x += GAP - kern(previous, shape) if previous else 0.0
        for stroke in shape.strokes:
            points = [((x + px - py * SLANT) * SIZE, py * SIZE) for px, py in stroke]
            xs += [p[0] for p in points]
            ys += [p[1] for p in points]
            paths.append("M" + "L".join(f"{a:.1f} {b:.1f}" for a, b in points))
        x, previous = x + shape.width, shape
    pad = 2.5
    box = (min(xs) - pad, min(ys) - pad, max(xs) - min(xs) + 2 * pad, max(ys) - min(ys) + 2 * pad)
    OUT.write_text(f'<svg xmlns="http://www.w3.org/2000/svg" viewBox="{box[0]:.1f} {box[1]:.1f} {box[2]:.1f} {box[3]:.1f}" '
                   f'fill="none" stroke="currentColor" stroke-width="2.6" stroke-linecap="round" '
                   f'stroke-linejoin="round"><path d="{"".join(paths)}"/></svg>\n', "utf-8")
    print(OUT, f"{box[2]:.0f}x{box[3]:.0f}")


if __name__ == "__main__":
    main()
