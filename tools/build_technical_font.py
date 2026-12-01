"""Draws the technical font: lettering for engineering drawings after GOST 2.304, type B, sloped.

    python tools/build_technical_font.py

A tenth of the height of capitals is the unit, as in the standard: capitals are
10 high, small letters 7; y points up.  A glyph is strokes separated by ";", a
stroke is points "x,y", "x,y,r" is a corner rounded with radius r, and "z"
closes the stroke.  "o" stands for a ring: "o x0 y0 x1 y1 r".
"""

from __future__ import annotations

import math
from pathlib import Path

from vecscribe.fonts.strokefont import EXTENSION, StrokeFont

SLOPE = math.tan(math.radians(15))
UNIT = 100                      # font units per tenth of the height

BOWL = "5,4.6 5,7,2.5 0,7,2.5 0,0,2.5 5,0,2.5 5,2.4"
BOWL_RIGHT = "0,4.6 0,7,2.5 5,7,2.5 5,0,2.5 0,0,2.5 0,2.4"
CUP = "0,7 0,0,2.4 5,0,2.4 5,2.6; 5,7 5,0"
ARCH = "0,4.4 0,7,2.4 5,7,2.4 5,0"
BREVE = "1.4,{0} 1.7,{1},1 4.1,{1},1 4.4,{0}"
DOTS = "1.5,{0} 1.5,{1}; 3.5,{0} 3.5,{1}"

GLYPHS = {
    # Russian capitals
    "А": "0,0 3.5,10 7,0; 1.05,3 5.95,3",
    "Б": "5.4,10 0,10 0,0 6,0,2.7 6,5.6,2.7 0,5.6",
    "В": "0,5.4 5.3,5.4,2.2 5.3,10,2.2 0,10 0,0 6,0,2.6 6,5.4,2.6 3.2,5.4",
    "Г": "0,0 0,10 5,10",
    "Д": "0,-2 0,0 7,0 7,-2; 1,0 2.4,10 6,10 6,0",
    "Е": "5,10 0,10 0,0 5,0; 0,5.4 4,5.4",
    "Ё": "5,10 0,10 0,0 5,0; 0,5.4 4,5.4; " + DOTS.format(12, 12.1),
    "Ж": "4,0 4,10; 0,10 4,5.2 0,0; 8,10 4,5.2 8,0",
    "З": "0,8.4 0,10,2 4.8,10,2.2 4.8,5.4,2.2 1.8,5.4; 2.4,5.4 5.2,5.4,2.6 5.2,0,2.6 0,0,2.2 0,1.8",
    "И": "0,10 0,0 6,10 6,0",
    "Й": "0,10 0,0 6,10 6,0; " + BREVE.format(12.8, 11.5),
    "К": "0,0 0,10; 6,10 0,4.2; 1.9,6 6,0",
    "Л": "0,0 1.8,10 6,10 6,0",
    "М": "0,0 0,10 3.5,3 7,10 7,0",
    "Н": "0,0 0,10; 6,0 6,10; 0,5.4 6,5.4",
    "О": "o 0 0 6 10 3",
    "П": "0,0 0,10 6,10 6,0",
    "Р": "0,0 0,10 6,10,2.7 6,4.6,2.7 0,4.6",
    "С": "6,7.6 6,10,3 0,10,3 0,0,3 6,0,3 6,2.4",
    "Т": "3,0 3,10; 0,10 6,10",
    "У": "6,10 2.4,0,1.6 0.6,0; 0,10 3.5,3",
    "Ф": "4,0 4,10; o 0 2 8 8.2 3",
    "Х": "0,0 6,10; 0,10 6,0",
    "Ц": "0,10 0,0 6.4,0 6.4,-2; 5.4,0 5.4,10",
    "Ч": "0,10 0,4.8,2.2 6,4.8; 6,10 6,0",
    "Ш": "0,10 0,0 8,0 8,10; 4,0 4,10",
    "Щ": "0,10 0,0 9,0 9,-2; 4,0 4,10; 8,0 8,10",
    "Ъ": "0,10 2,10 2,0 8,0,2.7 8,5.6,2.7 2,5.6",
    "Ы": "0,10 0,0 5,0,2.7 5,5.6,2.7 0,5.6; 7.2,0 7.2,10",
    "Ь": "0,10 0,0 6,0,2.7 6,5.6,2.7 0,5.6",
    "Э": "0,7.6 0,10,3 6,10,3 6,0,3 0,0,3 0,2.4; 2,5.2 6,5.2",
    "Ю": "0,0 0,10; 0,5.2 2.6,5.2; o 2.6 0 8 10 2.7",
    "Я": "6,0 6,10 0,10,2.7 0,4.6,2.7 6,4.6; 2.6,4.6 0,0",
    # Russian small letters
    "а": BOWL + "; 5,7 5,0",
    "б": "4.8,10 0,10,2.6 0,0,2.5 5,0,2.5 5,6.2,2.5 0,6.2,2.5 0,3.8",
    "в": "0,3.8 4.4,3.8,1.6 4.4,7,1.6 0,7 0,0 5,0,1.9 5,3.8,1.9 2.6,3.8",
    "г": "0,5.9 0,7,1.5 4.2,7,1.7 4.2,3.9,1.5 0,3.1,1.5 0,0,1.7 4.2,0,1.5 4.2,1.1",
    "д": BOWL + "; 5,7 5,-3,2.4 0.2,-3",
    "е": "0,3.7 5,3.7 5,7,2.5 0,7,2.5 0,0,2.5 5,0,2.2 5,1.3",
    "ё": "0,3.7 5,3.7 5,7,2.5 0,7,2.5 0,0,2.5 5,0,2.2 5,1.3; " + DOTS.format(8.8, 8.9),
    "ж": "3.5,0 3.5,7; 0,7 3.5,3.6 0,0; 7,7 3.5,3.6 7,0",
    "з": "0,5.9 0,7,1.5 4.1,7,1.6 4.1,3.8,1.6 1.5,3.8; 2,3.8 4.5,3.8,1.9 4.5,0,1.9 0,0,1.7 0,1.2",
    "и": CUP,
    "й": CUP + "; " + "1.2,9.6 1.4,8.4,1 3.6,8.4,1 3.8,9.6",
    "к": "0,0 0,7; 5,7 0,2.9; 1.6,4.2 5,0",
    "л": "0,0 1.5,7 5,7 5,0",
    "м": "0,0 0,7 3,2 6,7 6,0",
    "н": "0,0 0,7; 5,0 5,7; 0,3.7 5,3.7",
    "о": "o 0 0 5 7 2.5",
    "п": "0,0 0,7; " + ARCH,
    "р": "0,-3 0,7; " + BOWL_RIGHT,
    "с": "4.6,5.4 4.6,7,2.3 0,7,2.4 0,0,2.4 4.6,0,2.3 4.6,1.6",
    "т": "0,0 0,7; 0,4.8 0,7,1.75 3.5,7,1.75 3.5,0; 3.5,4.8 3.5,7,1.75 7,7,1.75 7,0",
    "у": "0,7 0,0,2.4 5,0,2.4 5,2.6; 5,7 5,-3,2.4 0.2,-3",
    "ф": "3.5,-3 3.5,10; o 0 0 7 7 2.8",
    "х": "0,0 5,7; 0,7 5,0",
    "ц": "0,7 0,0,2.4 5,0,2.4 5,2.6; 5,7 5,0 6,0 6,-2",
    "ч": "0,7 0,3,2 5,3; 5,7 5,0",
    "ш": "0,7 0,0,1.75 3.5,0,1.75 3.5,2.2; 3.5,7 3.5,0,1.75 7,0,1.75 7,2.2; 7,7 7,0",
    "щ": "0,7 0,0,1.75 3.5,0,1.75 3.5,2.2; 3.5,7 3.5,0,1.75 7,0,1.75 7,2.2; 7,7 7,0 8,0 8,-2",
    "ъ": "0,7 1.5,7 1.5,0 6,0,2 6,4,2 1.5,4",
    "ы": "0,7 0,0 4.2,0,2 4.2,4,2 0,4; 6.2,0 6.2,7",
    "ь": "0,7 0,0 4.8,0,2 4.8,4,2 0,4",
    "э": "0,5.4 0,7,2.3 4.8,7,2.4 4.8,0,2.4 0,0,2.3 0,1.6; 1.6,3.7 4.8,3.7",
    "ю": "0,0 0,7; 0,3.7 2.2,3.7; o 2.2 0 7 7 2.4",
    "я": "5,0 5,7 0,7,1.9 0,3.2,1.9 5,3.2; 2.2,3.2 0,0",
    # Latin
    "D": "0,0 0,10 6,10,3 6,0,3 0,0",
    "F": "0,0 0,10 5,10; 0,5.4 4,5.4",
    "G": "6,7.6 6,10,3 0,10,3 0,0,3 6,0,3 6,4.8 3.2,4.8",
    "I": "0,0 0,10",
    "J": "4.4,10 4.4,0,2.2 0,0,2.2 0,2",
    "L": "0,10 0,0 5,0",
    "N": "0,0 0,10 6,0 6,10",
    "Q": "o 0 0 6 10 3; 3.4,3 6.4,-1",
    "R": "0,0 0,10 6,10,2.7 6,4.6,2.7 0,4.6; 3,4.6 6,0",
    "S": "5.6,7.9 5.6,10,2.5 0,10,2.5 0,5.5,2.3 5.8,4.9,2.3 5.8,0,2.5 0,0,2.5 0,2.2",
    "U": "0,10 0,0,3 6,0,3 6,10",
    "V": "0,10 3,0 6,10",
    "W": "0,10 2,0 4.4,10 6.8,0 8.8,10",
    "Y": "0,10 3,4.8 6,10; 3,4.8 3,0",
    "Z": "0,10 6,10 0,0 6,0",
    "b": "0,10 0,0; " + BOWL_RIGHT,
    "d": BOWL + "; 5,10 5,0",
    "f": "4,10 1.5,10,1.6 1.5,0; 0,7 3.4,7",
    "h": "0,10 0,0; " + ARCH,
    "i": "0,7 0,0; 0,9.2 0,9.3",
    "j": "1.8,7 1.8,-3,1.6 0,-3; 1.8,9.2 1.8,9.3",
    "k": "0,10 0,0; 4.8,7 0,2.9; 1.6,4.2 5,0",
    "l": "0,10 0,0,1.4 1.6,0",
    "q": BOWL + "; 5,7 5,-3",
    "r": "0,0 0,7; 0,4.4 0,7,2.2 3.6,7,1.6 3.6,5.9",
    "s": "4.1,5.8 4.1,7,1.7 0,7,1.7 0,3.8,1.6 4.3,3.3,1.6 4.3,0,1.7 0,0,1.7 0,1.3",
    "t": "1.5,10 1.5,0,1.6 3.8,0; 0,7 3.4,7",
    "v": "0,7 2.5,0 5,7",
    "w": "0,7 1.75,0 3.6,7 5.45,0 7.2,7",
    "z": "0,7 4.6,7 0,0 4.6,0",
    # figures
    "0": "o 0 0 5 10 2.5",
    "1": "0,7.2 2.8,10 2.8,0",
    "2": "0,7.8 0,10,2.3 5,10,2.5 5,5.4,1.8 0,0 5,0",
    "3": "0,10 5,10 2,6 5,6,2.6 5,0,2.6 0,0,2.2 0,1.7",
    "4": "3.2,10 0,3 6,3; 4.4,5.6 4.4,0",
    "5": "4.8,10 0,10 0,6 5,6,2.7 5,0,2.7 0,0,2.2 0,1.6",
    "6": "4.2,10 0,4.8,3 0,0,2.5 5,0,2.5 5,5.6,2.5 0,5.6,2.5 0,3",
    "7": "0,10 5,10 1.6,0",
    "8": "o 0.4 5.6 4.6 10 2.1; o 0 0 5 5.6 2.5",
    "9": "0.8,0 5,5.2,3 5,10,2.5 0,10,2.5 0,4.4,2.5 5,4.4,2.5 5,7",
    # signs
    ".": "0,0 0.1,0",
    ",": "0.5,0.2 0,-1.8",
    ":": "0,0 0.1,0; 0,5 0.1,5",
    ";": "0.5,0.2 0,-1.8; 0.5,5 0.6,5",
    "!": "0,10 0,2.8; 0,0 0.1,0",
    "?": "0,7.8 0,10,2.3 4.8,10,2.4 4.8,5.8,2 2.2,4.2,1 2.2,2.6; 2.2,0 2.3,0",
    "(": "2,11.5 0,8.6,4 0,1.4,4 2,-1.5",
    ")": "0,11.5 2,8.6,4 2,1.4,4 0,-1.5",
    "[": "1.6,11.5 0,11.5 0,-1.5 1.6,-1.5",
    "]": "0,11.5 1.6,11.5 1.6,-1.5 0,-1.5",
    "/": "0,-1 2.4,11",
    "\\": "0,11 5,-1",
    "|": "0,-1.5 0,11.5",
    "_": "0,-1.6 6,-1.6",
    "-": "0,4.4 3,4.4",
    "–": "0,4.4 5,4.4",
    "—": "0,4.4 8,4.4",
    "+": "2.4,7.2 2.4,2.4; 0,4.8 4.8,4.8",
    "±": "2.4,8.4 2.4,3.6; 0,6 4.8,6; 0,1.4 4.8,1.4",
    "=": "0,6.1 4.8,6.1; 0,3.5 4.8,3.5",
    "≈": "0,5.6 1.4,7,1 3.4,5.2,1 4.8,6.6; 0,3 1.4,4.4,1 3.4,2.6,1 4.8,4",
    "≠": "0,6.1 4.8,6.1; 0,3.5 4.8,3.5; 1.4,1.6 3.4,8",
    "<": "4.6,8 0,4.8 4.6,1.6",
    ">": "0,8 4.6,4.8 0,1.6",
    "≤": "4.6,9 0,6 4.6,3; 0,1.2 4.6,1.2",
    "≥": "0,9 4.6,6 0,3; 0,1.2 4.6,1.2",
    "×": "0,2.4 4.4,6.8; 0,6.8 4.4,2.4",
    "·": "0,4.4 0.1,4.4",
    "*": "2,10 2,6; 0.3,9 3.7,7; 0.3,7 3.7,9",
    "°": "o 0 7.6 2.4 10 1.2",
    "'": "0,10 0,7.6",
    "\"": "0,10 0,7.6; 1.8,10 1.8,7.6",
    "«": "2.2,6.6 0,4.4 2.2,2.2; 4.6,6.6 2.4,4.4 4.6,2.2",
    "»": "0,6.6 2.2,4.4 0,2.2; 2.4,6.6 4.6,4.4 2.4,2.2",
    "%": "0,0 5.6,10; o 0 6.2 2.4 10 1.2; o 3.4 0 5.8 3.8 1.2",
    "№": "0,0 0,10 5.4,0 5.4,10; o 7 4.4 9.8 8.2 1.4; 7,2.6 9.8,2.6",
    "√": "0,4.4 1.2,5 3,0 5.4,11 9,11",
    "→": "0,4.6 8,4.6; 5.8,6 8,4.6 5.8,3.2",
    "←": "8,4.6 0,4.6; 2.2,6 0,4.6 2.2,3.2",
    "⌀": "o 0 1.6 6.8 8.4 3.4; 0.6,0 6.2,10",
    "□": "0,0.6 7,0.6 7,7.6 0,7.6 0,0.6",
    "∠": "6,0 0,0 5,6.4",
    "▽": "0,7.6 7,7.6 3.5,0.6 0,7.6",
}
SAME = {"A": "А", "B": "В", "C": "С", "E": "Е", "H": "Н", "K": "К", "M": "М", "O": "О", "P": "Р", "T": "Т", "X": "Х",
        "a": "а", "c": "с", "e": "е", "g": "д", "m": "т", "n": "п", "o": "о", "p": "р", "u": "и", "x": "х", "y": "у"}


def rounded(points, closed):
    """A polyline with rounded corners: [(x, y, r)] -> [(x, y)]."""
    n = len(points)
    out = []
    for i, (x, y, r) in enumerate(points):
        before, after = points[i - 1], points[(i + 1) % n]
        if not r or not closed and i in (0, n - 1):
            out.append((x, y))
            continue

        def leg(end, last):
            d = math.dist((x, y), end[:2])
            return d if last or not end[2] else d / 2
        ax, ay = before[0] - x, before[1] - y
        bx, by = after[0] - x, after[1] - y
        a, b = math.hypot(ax, ay), math.hypot(bx, by)
        angle = math.acos(max(-1.0, min(1.0, (ax * bx + ay * by) / (a * b))))
        # the radii of neighbouring corners share the side between them
        cut = min(r / math.tan(angle / 2), leg(before, not closed and i == 1), leg(after, not closed and i == n - 2))
        p0, p3 = (x + ax / a * cut, y + ay / a * cut), (x + bx / b * cut, y + by / b * cut)
        bend = 4 / 3 * math.tan((math.pi - angle) / 4) * math.tan(angle / 2)      # of an arc drawn as a cubic
        p1 = (p0[0] + (x - p0[0]) * bend, p0[1] + (y - p0[1]) * bend)
        p2 = (p3[0] + (x - p3[0]) * bend, p3[1] + (y - p3[1]) * bend)
        for k in range(9):
            t = k / 8
            u = 1 - t
            out.append(tuple(u ** 3 * p0[j] + 3 * u * u * t * p1[j] + 3 * u * t * t * p2[j] + t ** 3 * p3[j] for j in (0, 1)))
    return [*out, out[0]] if closed else out


def strokes(recipe):
    for part in recipe.split(";"):
        words = part.split()
        if words[0] == "o":
            x0, y0, x1, y1, r = map(float, words[1:])
            yield rounded([(x0, y1, r), (x0, y0, r), (x1, y0, r), (x1, y1, r)], True)
        else:
            yield rounded([(*map(float, w.split(",")), 0.0)[:3] for w in words], False)


def build():
    glyphs = {}
    for ch, recipe in GLYPHS.items():
        glyphs[ch] = [[((x + y * SLOPE) * UNIT, -y * UNIT) for x, y in s] for s in strokes(recipe)]
    glyphs.update((latin, glyphs[russian]) for latin, russian in SAME.items())
    return StrokeFont("ГОСТ 2.304 (technical)", glyphs, 1000, "MIT", "tools/build_technical_font.py")


def metrics(font):
    """A TrueType font without letters, only as wide as they are: the DXF library measures with it."""
    from fontTools.fontBuilder import FontBuilder
    from fontTools.pens.ttGlyphPen import TTGlyphPen

    from vecscribe.document.drawing import _GAP, Sheet
    from vecscribe.fonts import FontLibrary
    fonts = [font, *FontLibrary().chain("technical")[1:]]
    sheet = Sheet(fonts)
    letters = sorted({ch for f in fonts for ch in f.glyphs if len(ch) == 1 and ord(ch) < 0x10000})
    between = sheet.text_width("НН")
    advance = {ch: round(1000 * (sheet.text_width(f"Н{ch}Н") - between)) for ch in [" ", *letters]}
    boxes = {"A": (0, 1000), "x": (0, 700), "p": (-300, 700)}        # by these its heights are taken
    names = {ch: f"uni{ord(ch):04X}" for ch in advance}
    glyphs = {}
    for name, (low, high) in [(".notdef", (0, 0)), *((names[ch], boxes.get(ch, (0, 0))) for ch in advance)]:
        pen = TTGlyphPen(None)
        if high > low:
            pen.moveTo((0, low))
            for p in ((0, high), (500, high), (500, low)):
                pen.lineTo(p)
            pen.closePath()
        glyphs[name] = pen.glyph()
    fb = FontBuilder(1000, isTTF=True)
    fb.setupGlyphOrder(list(glyphs))
    fb.setupCharacterMap({ord(ch): name for ch, name in names.items()})
    fb.setupGlyf(glyphs)
    fb.setupHorizontalMetrics({".notdef": (round(1000 * _GAP / sheet.cap) + 500, 0), **{names[ch]: (max(1, w), 0) for ch, w in advance.items()}})
    fb.setupHorizontalHeader(ascent=1000, descent=-300)
    fb.setupNameTable({"familyName": "VecScribe technical widths", "styleName": "Regular"})
    fb.setupOS2()
    fb.setupPost(keepGlyphNames=False)
    fb.font["head"].created = fb.font["head"].modified = 3_850_000_000
    fb.font.recalcTimestamp = False
    return fb.font


if __name__ == "__main__":
    target = Path(__file__).resolve().parents[1] / "src/vecscribe/data/fonts" / ("technical" + EXTENSION)
    build().save(target)
    print(target, len(build().glyphs))
    metrics(build()).save(target.with_suffix(".ttf"))
