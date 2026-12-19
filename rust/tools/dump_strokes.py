"""What the layout of the Python version hands over to the machine layer, case by case, to the last bit.

    python dump_strokes.py VECSCRIBE_REPOSITORY FOLDER [NAME ...]

FOLDER/GROUP/CASE.strokes: a line of JSON {"sheets": [{"width", "height", "optimize", "points": [count, ...]}, ...]}, then x, y, x, y ... of
all of them as little-endian doubles.  Only for tests: the machine layer of Rust can be held against the golden programs before
there is a layout in Rust.
"""

import json
import struct
import sys
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROOT, FOLDER = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
sys.path[:0] = [str(ROOT / "golden"), str(ROOT / "src")]


def dump(case):
    import golden

    golden.prepare()
    from vecscribe.studio import Studio

    asked, original = [], Studio.program

    def program(self, strokes, width, height, optimize=True):
        asked.append(([[(float(x), float(y)) for x, y in s] for s in strokes], float(width), float(height), bool(optimize)))
        return original(self, strokes, width, height, optimize)

    Studio.program = program
    try:
        golden.answer(case)
    finally:
        Studio.program = original
    if not asked:
        return 0
    head = {"sheets": [{"width": w, "height": h, "optimize": o, "points": [len(s) for s in strokes]} for strokes, w, h, o in asked]}
    values = [v for strokes, *_ in asked for s in strokes for p in s for v in p]
    path = FOLDER / f"{case['id']}.strokes"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(json.dumps(head).encode() + b"\n" + struct.pack(f"<{len(values)}d", *values))
    return len(asked)


if __name__ == "__main__":
    import golden

    cases = [c for c in golden.selected(sys.argv[3:]) if "source" in c]
    with ProcessPoolExecutor() as pool:
        sheets = list(pool.map(dump, cases))
    print(f"{len(cases)} cases, {sum(map(bool, sheets))} with sheets, {sum(sheets)} sheets")
