"""Asks the Python version and the Rust one to draw the same random graphs, and compares every stroke to the last bit.

    python fuzz_graphs.py VECSCRIBE_REPOSITORY ANSWER_PROGRAM [COUNT [SEED]]

ANSWER_PROGRAM: target/release/examples/graph_answers.  Also holds np.interp against its Rust copy.  Differences go to
fuzz_graphs.differ.jsonl.
"""

import json
import os
import random
import struct
import subprocess
import sys
import tempfile
import zlib
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROOT, PROGRAM = Path(sys.argv[1]).resolve(), sys.argv[2]
COUNT, SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 1000, int(sys.argv[4]) if len(sys.argv) > 4 else 1
os.environ["VECSCRIBE_HOME"] = tempfile.mkdtemp(prefix="vecscribe-fuzz-graphs-")
sys.path.insert(0, str(ROOT / "src"))

FONTS = [None, None, "caveat", "klee", "neucha", "propis", "technical", "vibes", "yomogi"]
ONE = ["sin", "cos", "tan", "cot", "sec", "csc", "arcsin", "arccos", "arctan", "arccot", "sinh", "cosh", "tanh", "coth", "exp",
       "ln", "lg", "log", "sqrt", "cbrt", "abs", "sign", "floor", "ceil", "round", "frac", "tg", "ctg", "sh", "ch", "th", "sgn"]
ATOMS = ["x", "2x", "x/2", "x^2", "x²", "x³", "-x", "(x+1)", "(x-2)", "1/x", "πx", "pi*x", "e^x", "0,5x", "0.25x", "3", "1e3x",
         "|x|", "√x", "x^x", "2^x", "2^-x^2", "(x/2)^2", "log(2; x)", "root(3; x)", "min(x; 1)", "max(x; -1)", "100000x",
         "0.0001x", "1/(x^2-1)", "sin(1/x)", "x(x+1)", "sin^2 x", "10^x"]


def term(r, depth=0):
    k = r.random()
    if k < 0.45 or depth > 2:
        return r.choice(ATOMS)
    if k < 0.75:
        return f"{r.choice(ONE)}({term(r, depth + 1)})"
    return f"{term(r, depth + 1)} {r.choice('+-*/')} {term(r, depth + 1)}"


def number(r):
    return r.choice(["0", "1", "-1", "2", "-2,5", "3.5", "pi", "2pi", "-pi", "pi/2", "10", "-10", "100", "1000", "0.01",
                     "-0.001", "1e5", "-3", "5", "1/3"])


def graph(r):
    lines = []
    for n in range(r.choice([1, 1, 2, 3, 5])):
        k = r.random()
        if k < 0.5:
            name = r.choice(["y", "f(x)", "g(x)", "y1", "h", "у", "F"])
            lines.append(f"{name} = {term(r)}")
        elif k < 0.62:
            lines.append(f"x = {term(r).replace('x', 't')}, y = {term(r).replace('x', 't')}")
        elif k < 0.7:
            lines.append(f"x = {number(r)}")
        elif k < 0.95:
            points = " ".join(f"({number(r)}; {number(r)})" for _ in range(r.randint(1, 8)))
            lines.append(r.choice(["", "line ", "points: ", "линия ", "точки "]) + points)
        else:
            lines.append(r.choice(["y = ", "x: 1..1", "z = 1", "(1; 2", "width = abc", "f(t) = t", "x = y"]) + r.choice(["", "x"]))
    for axis in "xyt":
        if r.random() < 0.35:
            lines.append(f"{axis}: " + r.choice(["-2..2", "0..10", "-pi..pi", "0..2pi", "-100..100", "1..1000", "-0,01..0,01",
                                                 "1e5..2e5", "-5...-1", "0…1", "-3 .. 7", f"{number(r)}..{number(r)}"]))
    for setting, values in (("grid", ["yes", "нет", "maybe"]), ("equal", ["yes", "no"]), ("width", ["60", "120,5", "30 mm", "5"]),
                            ("height", ["40", "90 мм", "200"]), ("align", ["left", "right"])):
        if r.random() < 0.12:
            lines.append(f"{setting} = {r.choice(values)}")
    r.shuffle(lines)
    return "\n".join(lines)


def question(n):
    r = random.Random(SEED * 1_000_003 + n)
    if n % 5 == 0:
        xp = sorted(r.choice([r.uniform(-5, 5), round(r.uniform(-5, 5), 1)]) for _ in range(r.randint(1, 40)))
        fp = [r.uniform(-100, 100) for _ in xp]
        x = [r.choice([r.uniform(-6, 6), r.choice(xp)]) for _ in range(r.randint(1, 60))]
        return {"ask": "interp", "x": x, "xp": xp, "fp": fp}
    return {"ask": "graph", "data": graph(r), "width": r.choice([100.0, 60.0, 150.0, r.uniform(15, 190)]),
            "height": r.choice([70.0, 50.0, 200.0, r.uniform(15, 250)]), "comma": r.random() < 0.3,
            "asked": r.choice([None, None, 40.0, 80.5]), "font": r.choice(FONTS)}


def answer(q):
    import numpy as np
    if q["ask"] == "interp":
        values = np.interp(q["x"], q["xp"], q["fp"])
        return {"bits": [str(struct.unpack("<Q", struct.pack("<d", v))[0]) for v in values]}
    from vecscribe.document.model import DocumentError
    from vecscribe.document.plot import draw_graph
    from vecscribe.fonts import FontLibrary
    fonts = FontLibrary().chain(q["font"])
    try:
        strokes, width, height, missing = draw_graph(q["data"].encode(), fonts, q["width"], q["height"], q["comma"], q["asked"])
    except DocumentError as e:
        return {"refused": e.code, "values": e.values, "message": str(e)}
    crc = zlib.crc32(b"".join(struct.pack("<dd", x, y) for s in strokes for x, y in s))
    return {"counts": [len(s) for s in strokes], "crc": crc, "width": width, "height": height, "missing": missing}


def main():
    questions = [question(n) for n in range(COUNT)]
    with ProcessPoolExecutor() as pool:
        theirs = list(pool.map(answer, questions, chunksize=4))
    run = subprocess.run([PROGRAM], input="".join(json.dumps(q, ensure_ascii=False) + "\n" for q in questions),
                         capture_output=True, text=True, check=True)
    ours = [json.loads(ln) for ln in run.stdout.splitlines()]
    if len(ours) != len(questions):
        sys.exit(f"Rust answered {len(ours)} of {len(questions)}")
    differ = [{"question": q, "python": a, "rust": b} for q, a, b in zip(questions, theirs, ours) if a != b]
    graphs = [a for q, a in zip(questions, theirs) if q["ask"] == "graph"]
    drawn = sum("crc" in a for a in graphs)
    print(f"{len(questions)} questions ({len(graphs)} graphs, {drawn} drawn, {len(graphs) - drawn} refused): {len(differ)} differ")
    out = Path(__file__).with_name("fuzz_graphs.differ.jsonl")
    out.write_text("".join(json.dumps(d, ensure_ascii=False) + "\n" for d in differ), "utf-8")
    if differ:
        sys.exit(1)


if __name__ == "__main__":
    main()
