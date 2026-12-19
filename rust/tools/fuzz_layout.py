"""Asks the Python version and the Rust one the same random questions about sheets, styles and the hand.

    python fuzz_layout.py VECSCRIBE_REPOSITORY ANSWER_PROGRAM [COUNT [SEED]]
"""

import dataclasses
import json
import random
import subprocess
import sys
from pathlib import Path

ROOT, PROGRAM = Path(sys.argv[1]).resolve(), sys.argv[2]
COUNT, SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 2000, int(sys.argv[4]) if len(sys.argv) > 4 else 1
sys.path.insert(0, str(ROOT / "src"))
from vecscribe.fonts import FontLibrary                                           # noqa: E402
from vecscribe.layout.hand import bend, join                                      # noqa: E402
from vecscribe.layout.sheets import SHEETS, HandStyle, SheetError, SheetSpec, make_sheet, make_style  # noqa: E402
from vecscribe.layout.typeface import Typeface                                    # noqa: E402

rnd = random.Random(SEED)
library = FontLibrary(Path("no such folder"))
faces = [Typeface(library.chain(f.id)) for f in library.list()]
LETTERS = "абвгдеёжзийклмнопрстуфхцчшщъыьэюяАБВГДЕabcdefghijklmnopqrstuvwxyz0123456789"
NUMBERS = {SheetSpec: ("width", "height", "cell", "line_step", "grid_x", "grid_y", "left", "right", "top", "bottom", "min_left", "min_right", "min_top", "min_bottom"),
           HandStyle: ("x_height", "letter_gap", "word_gap", "slant", "indent", "jitter", "variety")}


def number(lo, hi):
    return rnd.choice((rnd.uniform(lo, hi), round(rnd.uniform(lo, hi), 1), float(rnd.randint(int(lo), int(hi))), rnd.randint(int(lo), int(hi))))


def strange():
    return rnd.choice((None, "", "x", " 7 ", "1e1", True, False, 0, 1, -1, 2.75, 1e308, "inf", "nan", [], {}, [1], {"a": 1}))


def given(of):
    out = {}
    limits = {"width": (10, 650), "height": (10, 650), "cell": (-1, 55), "line_step": (0, 55), "x_height": (0, 17), "letter_gap": (-1, 3), "word_gap": (0, 7), "slant": (-35, 50),
              "indent": (-1, 65), "jitter": (-1, 3), "variety": (-1, 3)}
    for name in NUMBERS[of]:
        if rnd.random() < 0.25:
            out[name] = number(*limits.get(name, (-1, 40)))
    for f in dataclasses.fields(of):
        if f.name not in NUMBERS[of] and rnd.random() < 0.25:
            out[f.name] = rnd.choice((True, False, rnd.randint(-2, 210), "abc", 3.9))
    if rnd.random() < 0.3:
        out[rnd.choice([f.name for f in dataclasses.fields(of)] + ["colour"])] = strange()
    return out


def letter(x, y, size):
    face = rnd.choice(faces)
    g = face.glyph(rnd.choice(LETTERS))
    return [[(x + px * size, y + py * size) for px, py in s] for s in g.strokes], g.width * size


def question(n):
    kind = n % 4
    if kind == 0:
        reach = None if rnd.random() < 0.5 else [number(-5, 40), number(-5, 40), number(60, 300), number(60, 300)]
        return {"ask": "sheet", "name": rnd.choice([*SHEETS, *SHEETS, "papyrus"]), "given": given(SheetSpec), "reach": reach}
    if kind == 1:
        return {"ask": "style", "given": given(HandStyle)}
    if kind == 2:
        strokes, width = letter(0.0, 0.0, 1.0)
        return {"ask": "bend", "seed": rnd.randrange(2 ** 32), "width": rnd.choice((width, width, 0.1)), "amount": rnd.choice((0, 0.8, 1, rnd.uniform(-0.1, 2))), "strokes": strokes}
    xh, line = rnd.uniform(0.8, 6), rnd.uniform(5, 200)
    a, wide = letter(10.0, line, xh)
    b, _ = letter(10.0 + wide + rnd.uniform(-0.1, 0.35) * xh, line, xh)
    if rnd.random() < 0.1:
        a = rnd.choice(([], [[]], [[(1.0, line)]], a[::-1]))
    return {"ask": "join", "a": a, "b": b, "xh": xh, "line": line}


def answer(q):
    try:
        if q["ask"] == "sheet":
            s = make_sheet(q["name"], q["given"])
            s = s if q["reach"] is None else s.within(q["reach"])
            return {"name": s.name, "numbers": [getattr(s, n) for n in NUMBERS[SheetSpec]], "skip": s.skip, "flags": [s.mirror, s.from_zero], "margins": [s.margins(0), s.margins(1), s.margins(2)], "top": s.top_edge}
        if q["ask"] == "style":
            s = make_style(q["given"])
            return {"numbers": [getattr(s, n) for n in NUMBERS[HandStyle]], "seed": s.seed, "flags": [s.hyphenate, s.joined], "bending": s.bending}
    except (SheetError, OverflowError) as e:
        return {"refused": str(e)}
    if q["ask"] == "bend":
        r = random.Random(q["seed"])
        at = bend(r, q["width"], q["amount"])
        return {"bent": [at(x, y) for s in q["strokes"] for x, y in s], "next": r.random()}
    try:
        return join(q["a"], q["b"], q["xh"], q["line"])
    except ValueError:          # letters without a point
        return None


def known(q):
    """Python makes text of a list, an object or a flag, and a flag of nothing is no flag; Rust refuses the first."""
    seed = q["given"].get("seed") if q["ask"] == "style" else None
    too_large = isinstance(seed, (int, float)) and not isinstance(seed, bool) and abs(seed) >= 2 ** 63      # Rust stops at the largest i64
    return too_large or q["ask"] == "sheet" and isinstance(q["given"].get("name"), (list, dict, bool))


questions = [question(n) for n in range(COUNT)]
sent = "".join(json.dumps(q, ensure_ascii=False) + "\n" for q in questions)
ran = subprocess.run([PROGRAM], input=sent.encode("utf-8"), capture_output=True)
got = ran.stdout.decode("utf-8").split("\n")[:-1]
if ran.returncode or len(got) != COUNT:
    sys.exit(f"the program ended with {ran.returncode} after {len(got)} of {COUNT} answers\n{ran.stderr.decode()[-1500:]}")
counts, wrong, skipped = {}, 0, 0
for q, line_ in zip(questions, got):
    if known(q):
        skipped += 1
        continue
    a, b = json.loads(json.dumps(answer(q))), json.loads(line_)
    outcome = "refused" if isinstance(a, dict) and "refused" in a else "nothing" if a is None else "answered"
    counts[q["ask"], outcome] = counts.get((q["ask"], outcome), 0) + 1
    same = (isinstance(b, dict) and "refused" in b) if outcome == "refused" else a == b
    if not same:
        wrong += 1
        if wrong <= 5:
            print("DIFFERENT", json.dumps(q, ensure_ascii=False)[:500], "\n  python", json.dumps(a)[:400], "\n  rust  ", json.dumps(b)[:400])
print(f"{COUNT} questions, {wrong} different, {skipped} left out:", ", ".join(f"{k[0]} {k[1]} {n}" for k, n in sorted(counts.items())))
sys.exit(wrong > 0)
