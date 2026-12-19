"""Asks Pillow and the Rust crate vecscribe-imaging to do the same to random pictures, and compares every pixel.

    python fuzz_imaging.py ANSWER_PROGRAM [COUNT [SEED]]

ANSWER_PROGRAM: target/release/examples/imaging_answers.  Run with the Python of VecScribe (Pillow 13).  Differences
go to fuzz_imaging.differ.jsonl.
"""

import json
import subprocess
import sys
from collections import Counter
from pathlib import Path

import numpy as np
from PIL import Image, ImageFilter, ImageOps

PROGRAM = sys.argv[1]
COUNT, SEED = int(sys.argv[2]) if len(sys.argv) > 2 else 2000, int(sys.argv[3]) if len(sys.argv) > 3 else 1
ASKS = ["resize", "resize", "resize_box", "reduce", "thumbnail", "gauss", "gauss", "box", "max", "min", "autocontrast",
        "turn", "crop", "rgb", "rgba", "thin", "thin", "minimal", "half_width", "trace", "trace", "trace", "draw", "draw", "draw"]


def picture(r, channels=1):
    h, w = int(r.integers(1, 90)), int(r.integers(1, 90))
    kind = r.integers(4)
    shape = (h, w, channels) if channels > 1 else (h, w)
    if kind == 0:
        a = r.integers(0, 256, shape)
    elif kind == 1:         # smooth, as photos are
        a = np.clip(np.cumsum(r.normal(0, 9, shape), 1) + 128, 0, 255)
    elif kind == 2:         # few tones
        a = r.choice([0, 3, 128, 250, 255], shape)
    else:
        a = np.full(shape, int(r.integers(256)))
    return a.astype(np.uint8)


def mask(r):
    """Ink as photos and letters give it: blobs, strokes of some width, noise."""
    big = r.random() < 0.3
    h, w = (int(r.integers(120, 320)), int(r.integers(120, 320))) if big else (int(r.integers(1, 70)), int(r.integers(1, 70)))
    kind = r.integers(1, 4) if big else r.integers(3)
    if kind == 0:
        return (r.random((h, w)) < r.uniform(0.2, 0.8)).astype(np.uint8)
    yy, xx = np.mgrid[0:h, 0:w]
    m = np.zeros((h, w), bool)
    for _ in range(int(r.integers(1, 6))):
        x0, y0, x1, y1 = r.uniform(0, w), r.uniform(0, h), r.uniform(0, w), r.uniform(0, h)
        dx, dy = x1 - x0, y1 - y0
        t = np.clip(((xx - x0) * dx + (yy - y0) * dy) / max(dx * dx + dy * dy, 1e-9), 0, 1)
        m |= np.hypot(xx - x0 - t * dx, yy - y0 - t * dy) <= r.uniform(0.4, 6 if big else 4)
    if kind == 2:
        m |= r.random((h, w)) < 0.03
    if kind == 3:           # rings, as of "o", "0" and eyes
        for _ in range(int(r.integers(1, 4))):
            cx, cy, rad, thick = r.uniform(0, w), r.uniform(0, h), r.uniform(5, min(w, h) / 2), r.uniform(0.6, 6)
            m |= np.abs(np.hypot((xx - cx) * r.uniform(0.6, 1.4), yy - cy) - rad) <= thick
    return m.astype(np.uint8)


def question(n):
    r = np.random.default_rng([SEED, n])
    ask = ASKS[n % len(ASKS)]
    channels = {"rgb": 3, "rgba": 4}.get(ask, 1)
    a = picture(r, channels)
    if ask in ("thin", "minimal", "half_width", "trace"):
        a = mask(r)
    if ask == "draw":
        a = np.zeros((int(r.integers(5, 140)), int(r.integers(5, 140))), np.uint8)
        q_extra = {"pen": int(r.choice([2, 3, 5, 8, 12, 4, 7, 20])), "strokes": [
            [[float(r.uniform(-20, a.shape[1] + 20)), float(r.uniform(-20, a.shape[0] + 20))] for _ in range(int(r.integers(1, 6)))]
            for _ in range(int(r.integers(1, 6)))]}
        if r.random() < 0.3:        # whole numbers and steep or flat lines, where corners meet
            q_extra["strokes"] = [[[float(round(x)), float(round(y))] for x, y in s] for s in q_extra["strokes"]]
    elif ask == "trace":
        q_extra = {"sigma": float(r.choice([4.0, 2.0, 3.0, 0.0, 1.0])), "eps": float(r.choice([0.5, 0.4, 0.45, 0.1]))}
    else:
        q_extra = {}
    q = {"ask": ask, "w": a.shape[1], "h": a.shape[0], "pixels": a.tobytes().hex(), **q_extra}
    if ask in ("resize", "resize_box", "thumbnail"):
        q["W"], q["H"] = int(r.integers(1, 200)), int(r.integers(1, 200))
        q["filter"] = str(r.choice(["lanczos", "bicubic"]))
    if ask == "thumbnail":
        big = np.clip(np.cumsum(r.normal(0, 9, (int(r.integers(50, 700)), int(r.integers(50, 700)))), 1) + 128, 0, 255)
        big = big.astype(np.uint8)
        q.update(w=big.shape[1], h=big.shape[0], pixels=big.tobytes().hex(), W=int(r.integers(5, 400)), H=int(r.integers(5, 400)))
    if ask == "resize_box":
        x0, y0 = float(r.uniform(0, a.shape[1] - 0.5)), float(r.uniform(0, a.shape[0] - 0.5))
        x1, y1 = float(r.uniform(x0 + 0.1, a.shape[1])), float(r.uniform(y0 + 0.1, a.shape[0]))
        q["box"] = [x0, y0, x1, y1] if r.random() < 0.7 else [0, 0, a.shape[1] / int(r.integers(1, 4)), a.shape[0]]
    if ask == "reduce":
        q["fx"], q["fy"] = int(r.integers(1, 9)), int(r.integers(1, 9))
    if ask in ("gauss", "box"):
        q["radius"] = float(r.choice([0.7, 0.8, 1.0, 1.7, 15.0, 22.5, 30.0, 8.0, 7.0, 5.0, 3.5, float(r.uniform(0.01, 40)),
                                      float(r.uniform(0.3, 6)), 0.0, 100.0]))
    if ask in ("max", "min"):
        q["size"] = int(r.choice([1, 3, 5, 9, 11, 13, 19, 31]))
    if ask == "autocontrast":
        q["cutoff"] = int(r.choice([0, 1, 1, 2, 5, 49]))
    if ask == "turn":
        q["degrees"] = int(r.choice([90, 180, 270]))
    if ask == "crop":
        q["x"], q["y"] = int(r.integers(0, a.shape[1])), int(r.integers(0, a.shape[0]))
        q["W"], q["H"] = int(r.integers(0, a.shape[1] - q["x"] + 1)), int(r.integers(0, a.shape[0] - q["y"] + 1))
    return q


def answer(q):
    raw = bytes.fromhex(q["pixels"])
    if q["ask"] == "draw":
        from PIL import ImageDraw
        im = Image.new("L", (q["w"], q["h"]))
        d = ImageDraw.Draw(im)
        for st in q["strokes"]:
            d.line([tuple(p) for p in st], fill=1, width=q["pen"])
        return {"w": q["w"], "h": q["h"], "pixels": im.tobytes().hex()}
    if q["ask"] == "trace":
        from vecscribe.fonts.centerline import trace_centerline
        m = np.frombuffer(raw, np.uint8).reshape(q["h"], q["w"]) > 0
        strokes = trace_centerline(m, sigma=q["sigma"], eps=q["eps"])
        return {"counts": [len(s) for s in strokes],
                "points": b"".join(np.asarray(s, "<f8").tobytes() for s in strokes).hex()}
    if q["ask"] in ("thin", "minimal", "half_width"):
        from vecscribe.fonts.centerline import minimal_skeleton
        from vecscribe.fonts.thinning import half_width, thin
        m = np.frombuffer(raw, np.uint8).reshape(q["h"], q["w"]) > 0
        out = {"thin": lambda: thin(m).astype(np.uint8), "minimal": lambda: minimal_skeleton(m).astype(np.uint8),
               "half_width": lambda: half_width(m).astype("<f4")}[q["ask"]]()
        return {"w": q["w"], "h": q["h"], "pixels": out.tobytes().hex()}
    mode = {"rgb": "RGB", "rgba": "RGBA"}.get(q["ask"], "L")
    im = Image.frombytes(mode, (q["w"], q["h"]), raw)
    ask = q["ask"]
    f = Image.Resampling.BICUBIC if q.get("filter") == "bicubic" else Image.Resampling.LANCZOS
    if ask == "resize":
        out = im.resize((q["W"], q["H"]), f)
    elif ask == "resize_box":
        out = im.resize((q["W"], q["H"]), f, box=tuple(q["box"]))
    elif ask == "reduce":
        out = im.reduce((q["fx"], q["fy"]))
    elif ask == "thumbnail":
        out = im.copy()
        out.thumbnail((q["W"], q["H"]))
    elif ask == "gauss":
        out = im.filter(ImageFilter.GaussianBlur(q["radius"]))
    elif ask == "box":
        out = im.filter(ImageFilter.BoxBlur(q["radius"]))
    elif ask == "max":
        out = im.filter(ImageFilter.MaxFilter(q["size"]))
    elif ask == "min":
        out = im.filter(ImageFilter.MinFilter(q["size"]))
    elif ask == "autocontrast":
        out = ImageOps.autocontrast(im, cutoff=q["cutoff"])
    elif ask == "turn":
        out = im.rotate(-q["degrees"], expand=True)
    elif ask == "crop":
        out = im.crop((q["x"], q["y"], q["x"] + q["W"], q["y"] + q["H"]))
    elif ask == "rgb":
        out = im.convert("L")
    else:
        out = Image.alpha_composite(Image.new("RGBA", im.size, "white"), im).convert("L")
    return {"w": out.width, "h": out.height, "pixels": out.tobytes().hex()}


def main():
    questions = [question(n) for n in range(COUNT)]
    theirs = [answer(q) for q in questions]
    run = subprocess.run([PROGRAM], input="".join(json.dumps(q) + "\n" for q in questions), capture_output=True, text=True, check=True)
    ours = [json.loads(ln) for ln in run.stdout.splitlines()]
    if len(ours) != len(questions):
        sys.exit(f"Rust answered {len(ours)} of {len(questions)}")
    differ, asked = [], Counter(q["ask"] for q in questions)
    for q, a, b in zip(questions, theirs, ours):
        if a != b:
            worst = None
            if "w" in a and (a["w"], a["h"]) == (b.get("w"), b.get("h")):
                x, y = np.frombuffer(bytes.fromhex(a["pixels"]), np.uint8), np.frombuffer(bytes.fromhex(b["pixels"]), np.uint8)
                worst = int(np.abs(x.astype(int) - y.astype(int)).max())
            differ.append({"question": {k: v for k, v in q.items() if k != "pixels"}, "pillow": {k: a.get(k) for k in ("w", "h", "counts")},
                           "rust": {k: b.get(k) for k in ("w", "h", "counts", "error")}, "worst": worst})
    by = Counter(d["question"]["ask"] for d in differ)
    print(f"{len(questions)} questions: {len(differ)} differ")
    for ask in sorted(asked):
        print(f"  {ask:13} {asked[ask]:5} asked, {by[ask]} differ")
    Path(__file__).with_name("fuzz_imaging.differ.jsonl").write_text("".join(json.dumps(d) + "\n" for d in differ), "utf-8")
    if differ:
        sys.exit(1)


if __name__ == "__main__":
    main()
