#!/usr/bin/env python3
"""Rebuild the bundled stroke fonts from their OFL sources.

    python tools/build_fonts.py path/to/google-fonts/ofl

The argument is the ``ofl`` directory of https://github.com/google/fonts.
"""

from __future__ import annotations

import io
import sys
from pathlib import Path

from vecscribe.fonts.convert import convert_ttf

OUT = Path(__file__).resolve().parent.parent / "src" / "vecscribe" / "data" / "fonts"

# id: (directory, file, variable-font axes, display name)
FONTS = {
    "caveat": ("caveat", "Caveat[wght].ttf", {"wght": 400}, "Caveat"),
    "neucha": ("neucha", "Neucha.ttf", None, "Neucha"),
    "pangolin": ("pangolin", "Pangolin-Regular.ttf", None, "Pangolin"),
    "shantell": ("shantellsans", "ShantellSans-Italic[BNCE,INFM,SPAC,wght].ttf",
                 {"wght": 300, "BNCE": 0, "INFM": 0, "SPAC": 0}, "Shantell Sans"),
    # the name of Marck Script is reserved for the original
    "propis": ("marckscript", "MarckScript-Regular.ttf", None, "Propis"),
    "playpen": ("playpensans", "PlaypenSans[wght].ttf", {"wght": 200}, "Playpen Sans"),
    "yomogi": ("yomogi", "Yomogi-Regular.ttf", None, "Yomogi"),
    "klee": ("kleeone", "KleeOne-Regular.ttf", None, "Klee One"),
    "vibes": ("greatvibes", "GreatVibes-Regular.ttf", None, "Great Vibes"),
}


def read(path: Path, axes) -> bytes:
    if not axes:
        return path.read_bytes()
    from fontTools.ttLib import TTFont
    from fontTools.varLib import instancer
    buffer = io.BytesIO()
    instancer.instantiateVariableFont(TTFont(path), axes).save(buffer)
    return buffer.getvalue()


def main() -> int:
    root = Path(sys.argv[1])
    OUT.mkdir(parents=True, exist_ok=True)
    for font_id, (directory, file, axes, name) in FONTS.items():
        if not (root / directory / file).exists():
            print(font_id, "is left as it is:", file, "is not there")
            continue
        font = convert_ttf(read(root / directory / file, axes), f"{name} (single line)",
                           license="SIL Open Font License 1.1",
                           source=f"https://github.com/google/fonts/tree/main/ofl/{directory}")
        font.save(OUT / f"{font_id}.strokefont")
        (OUT / f"{font_id}.OFL.txt").write_bytes((root / directory / "OFL.txt").read_bytes())
        print(font_id, len(font.glyphs), "letters")
    return 0


if __name__ == "__main__":
    sys.exit(main())
