"""Asks VecScribe for Python and the Rust crate vecscribe-photos to draw the same random photos, and compares every
coordinate to the last bit.

    python fuzz_photos.py VECSCRIBE_REPOSITORY ANSWER_PROGRAM [COUNT [SEED]]

ANSWER_PROGRAM: target/release/examples/photo_answers.  Differences go to fuzz_photos.differ.jsonl.
"""

import json
import re
import subprocess
import sys
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

import numpy as np

ROOT, PROGRAM = Path(sys.argv[1]).resolve(), sys.argv[2]
COUNT, SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 300, int(sys.argv[4]) if len(sys.argv) > 4 else 1
sys.path.insert(0, str(ROOT / "src"))
ASKS = (sys.argv[5].split(",") if len(sys.argv) > 5 else
        ["waves", "hatch", "lines", "lines", "shade", "shade", "shade", "pen", "pen", "contours", "line_art"])


def photo(r):
    h, w = int(r.integers(8, 260)), int(r.integers(8, 260))
    kind = r.integers(5)
    yy, xx = np.mgrid[0:h, 0:w]
    if kind == 0:           # a face: an oval on a dark ground
        a = np.where(((xx - w / 2) / (w * 0.3)) ** 2 + ((yy - h / 2) / (h * 0.4)) ** 2 < 1, 220, 40) + r.normal(0, 12, (h, w))
    elif kind == 1:         # smooth, as photos are
        a = np.cumsum(np.cumsum(r.normal(0, 3, (h, w)), 0), 1) / 10 + 128
    elif kind == 2:         # a gradient
        a = xx / max(w - 1, 1) * 255 + r.normal(0, 4, (h, w))
    elif kind == 3:
        a = r.integers(0, 256, (h, w))
    else:                   # a drawing: pen lines on paper lit unevenly
        a = 235 - 40 * xx / max(w, 1) + r.normal(0, 3, (h, w))
        for _ in range(int(r.integers(1, 12))):
            x0, y0, x1, y1 = r.uniform(0, w), r.uniform(0, h), r.uniform(0, w), r.uniform(0, h)
            dx, dy = x1 - x0, y1 - y0
            t = np.clip(((xx - x0) * dx + (yy - y0) * dy) / max(dx * dx + dy * dy, 1e-9), 0, 1)
            a = np.where(np.hypot(xx - x0 - t * dx, yy - y0 - t * dy) <= r.uniform(0.5, 3), r.uniform(20, 160), a)
    return np.clip(a, 0, 255).astype(np.uint8)


def png(r, a):
    """The photo as a PNG file of some kind, as cameras and programs write them."""
    import io

    from PIL import Image
    kind = str(r.choice(["L", "RGB", "RGBA", "LA", "P", "P-alpha", "I;16", "1", "L-key", "RGB-key", "interlaced"]))
    im = Image.fromarray(a)
    extra = {}
    if kind == "RGB":
        im = Image.merge("RGB", [im, im.point(lambda v: 255 - v), im.point(lambda v: v // 2)])
    elif kind == "RGBA":
        im = Image.merge("RGBA", [im, im.point(lambda v: 255 - v), im, im.point(lambda v: (v * 7) % 256)])
    elif kind == "LA":
        im = Image.merge("LA", [im, im.point(lambda v: (v * 3) % 256)])
    elif kind in ("P", "P-alpha"):
        im = Image.merge("RGB", [im, im.point(lambda v: 255 - v), im]).quantize(int(r.integers(2, 64)))
        if kind == "P-alpha":
            extra["transparency"] = bytes(int(v) for v in r.integers(0, 256, 64))
    elif kind == "I;16":
        im = Image.fromarray((a.astype(np.uint16) * 257 + r.integers(0, 257, a.shape)).astype(np.uint16))
    elif kind == "1":
        im = im.convert("1")
    elif kind == "L-key":
        extra["transparency"] = int(np.median(a))
    elif kind == "RGB-key":
        im = im.convert("RGB")
        extra["transparency"] = (int(a.flat[0]),) * 3
    elif kind == "interlaced":
        extra["interlace"] = 1
    out = io.BytesIO()
    im.save(out, "PNG", **extra)
    return out.getvalue(), kind


def other_file(r, a):
    """The photo as a GIF, BMP, TIFF, WebP or JPEG file of some kind."""
    import io

    from PIL import Image
    fmt = str(r.choice(["GIF", "BMP", "TIFF", "WEBP", "JPEG"]))
    im = Image.fromarray(a)
    colour = Image.merge("RGB", [im, im.point(lambda v: 255 - v), im.point(lambda v: v // 2)])
    extra, kind = {}, fmt
    if fmt == "GIF":
        kind += "-" + str(r.choice(["L", "P", "P-key"]))
        im = colour.quantize(int(r.integers(2, 200))) if kind != "GIF-L" else im
        if kind == "GIF-P-key":
            extra["transparency"] = int(r.integers(0, 2))
    elif fmt == "BMP":
        kind += "-" + str(r.choice(["L", "P", "RGB", "1", "RGBA"]))
        im = {"BMP-L": im, "BMP-P": colour.quantize(int(r.integers(2, 200))), "BMP-RGB": colour, "BMP-1": im.convert("1"),
              "BMP-RGBA": Image.merge("RGBA", [im, im, im, im.point(lambda v: (v * 5) % 256)])}[kind]
    elif fmt == "TIFF":
        kind += "-" + str(r.choice(["L", "RGB", "RGBA", "P", "I;16"])) + "-" + str(r.choice(["raw", "tiff_lzw", "tiff_adobe_deflate"]))
        mode = kind.split("-")[1]
        im = {"L": im, "RGB": colour, "RGBA": Image.merge("RGBA", [im, im, im, im.point(lambda v: (v * 5) % 256)]),
              "P": colour.quantize(int(r.integers(2, 200))),
              "I;16": Image.fromarray((a.astype(np.uint16) * 257).astype(np.uint16))}[mode]
        extra["compression"] = kind.split("-")[2]
        if r.random() < 0.3:
            extra["tiffinfo"] = {274: int(r.integers(1, 9))}
            kind += "-turned"
    elif fmt == "WEBP":
        kind += "-" + str(r.choice(["lossless", "lossy", "lossy-alpha", "lossless-alpha"]))
        im = colour if "alpha" not in kind else Image.merge("RGBA", [im, im, im, im.point(lambda v: (v * 5) % 256)])
        extra["lossless"] = "lossless" in kind
        extra["quality"] = int(r.integers(5, 100))
    else:
        kind += "-" + str(r.choice(["L", "RGB", "CMYK", "YCCK"] if "jpeg4" in ASKS else ["L", "RGB"])) + "-" + str(r.choice([0, 1, 2]))
        im = colour if "RGB" in kind else im
        if "CMYK" in kind or "YCCK" in kind:
            im = Image.merge("CMYK", [im, im.point(lambda v: 255 - v), im.point(lambda v: v // 2), im.point(lambda v: (v * 3) % 256)])
        if "YCCK" in kind:      # Pillow cannot write it: the Rust program does, in main()
            return {"w": im.width, "h": im.height, "cmyk": im.tobytes().hex(), "quality": int(r.integers(5, 100)),
                    "subsamp": int(kind[-1])}, kind
        extra["quality"] = int(r.integers(5, 100))
        extra["subsampling"] = int(kind[-1])
        if r.random() < 0.3:
            exif = Image.Exif()
            exif[274] = int(r.integers(1, 9))
            extra["exif"] = exif.tobytes()
            kind += "-turned"
    out = io.BytesIO()
    im.save(out, fmt, **extra)
    return out.getvalue(), kind


def bmp_file(w, h, bits, compression, palette, pixels, *, colors=0, header=40, top_down=False, gap=0, offset=None):
    """A BMP file as written by hand: `palette` of (r, g, b), `pixels` as they go in the file."""
    import struct
    pal = b"".join(bytes([b, g, r_] + ([0] if header != 12 else [])) for r_, g, b in palette)
    at = 14 + header + len(pal) + gap
    if header == 12:
        info = struct.pack("<IHHHH", 12, w, h, 1, bits)
    else:
        info = struct.pack("<IiiHHIIiiII", header, w, -h if top_down else h, 1, bits, compression, len(pixels), 2835, 2835,
                           colors, 0) + bytes(header - 40)
    return b"BM" + struct.pack("<IHHI", at + len(pixels), 0, 0, at if offset is None else offset) + info + pal + bytes(gap) + pixels


def odd_bmp(r, a):
    """BMP files Pillow does not write: runs of 8 and 4 bits, grey palettes read as bits or bytes, short files."""
    h, w = a.shape
    kind = str(r.choice(["rle8", "rle4", "rle8", "rle4", "two", "grey16", "grey-big", "short", "offsets", "core"]))
    four = kind == "rle4" or (kind in ("grey16",) and r.random() < 0.7)
    levels = 16 if four else 256
    idx = (a.astype(int) * levels // 256).astype(np.uint8)
    pal_kind = str(r.choice(["grey", "colour", "two", "ramp"]))
    if pal_kind == "grey":
        palette = [(i, i, i) for i in range(levels)]
    elif pal_kind == "two":
        palette, idx = [(0, 0, 0), (255, 255, 255)], idx % 2
    elif pal_kind == "ramp":
        palette = [(i * 255 // (levels - 1),) * 3 for i in range(levels)]
    else:
        palette = [tuple(int(v) for v in r.integers(0, 256, 3)) for _ in range(levels)]
    colors = len(palette) if r.random() < 0.6 else 0
    top_down = r.random() < 0.15
    if kind in ("rle8", "rle4"):
        out = bytearray()
        gap = int(r.integers(0, 2)) if r.random() < 0.3 else 0
        start = 14 + 40 + 4 * len(palette) + gap
        rows = idx if top_down else idx[::-1]
        for row in rows:
            x = 0
            while x < w:
                c = r.random()
                if c < 0.04:                    # a jump
                    right, up = int(r.integers(0, 6)), int(r.random() < 0.3)
                    out += bytes([0, 2, right, up])
                    x += right
                    if up:
                        break
                elif c < 0.5:                   # a run
                    n = 1
                    while x + n < w and n < 255 and row[x + n] == row[x] and (not four or n < 254):
                        n += 1
                    if four and x + 1 < w and r.random() < 0.3:
                        n = min(int(r.integers(2, 12)), 255)
                        out += bytes([n, (int(row[x]) << 4) | int(row[min(x + 1, w - 1)])])
                    else:
                        out += bytes([n + (int(r.integers(0, 4)) if r.random() < 0.05 else 0), (int(row[x]) * 17) % 256 if four else int(row[x])])
                    x += n
                else:                           # as they are
                    n = int(min(w - x, r.integers(3, 40)))
                    if n < 3:
                        out += bytes([n, (int(row[x]) << 4) | int(row[x]) if four else int(row[x])])
                        x += n
                        continue
                    vals = [int(v) for v in row[x:x + n]]
                    out += bytes([0, n])
                    if four:
                        vals += [0] * (n % 2)
                        out += bytes((vals[i] << 4) | vals[i + 1] for i in range(0, n, 2))
                    else:
                        out += bytes(vals)
                    if (start + len(out)) % 2:
                        out += b"\0"
                    x += n
            if r.random() < 0.97:
                out += b"\0\0"
        if r.random() < 0.9:
            out += b"\0\1"
        if r.random() < 0.08:
            out = out[:int(r.integers(0, len(out) + 1))]
        if r.random() < 0.08 and out:
            for _ in range(int(r.integers(1, 6))):
                out[int(r.integers(0, len(out)))] = int(r.integers(0, 256))
        bits = 4 if four else 8
        if r.random() < 0.04:
            bits = int(r.choice([1, 24]))
        return bmp_file(w, h, bits, 2 if four else 1, palette, bytes(out), colors=colors, top_down=top_down, gap=gap), "BMP-" + kind
    bits = 4 if four else 8
    if kind == "two":
        palette, colors, bits = [(0, 0, 0), (255, 255, 255)], 2, int(r.choice([4, 8]))
    elif kind == "grey-big":
        palette, bits = [(i, i, i) for i in range(int(r.integers(2, 40)))], 8
        colors = len(palette)
    elif kind == "grey16":
        palette, colors = [(i, i, i) for i in range(16)], 16
    stride = (w * bits + 31) // 32 * 4
    rows = []
    for row in (idx if top_down else idx[::-1]):
        if bits == 8:
            line = bytes(int(v) for v in row)
        else:
            vals = [int(v) % 16 for v in row] + [0]
            line = bytes((vals[i] << 4) | vals[i + 1] for i in range(0, w, 2))
        rows.append(line + bytes(stride - len(line)))
    pixels = b"".join(rows)
    offset, header = None, 40
    if kind == "short":
        pixels = pixels[:int(r.integers(0, len(pixels)))]
    elif kind == "offsets":
        offset = int(r.choice([0, 54]))
    elif kind == "core":
        header, colors = 12, 0
        palette = palette[:1 << bits]
    data = bmp_file(w, h, bits, 0, palette, pixels, colors=colors, top_down=top_down and header != 12, offset=offset,
                    header=header)
    return data, "BMP-" + kind


def jpeg4(r, a):
    """A JPEG of four inks, CMYK as Pillow writes it, or YCCK."""
    while True:
        data, kind = other_file(r, a)
        if kind.startswith("JPEG-CMYK") or kind.startswith("JPEG-YCCK"):
            return data, kind


def question(n):
    r = np.random.default_rng([SEED, n])
    a = photo(r)
    if ASKS[n % len(ASKS)] in ("open", "draw", "file", "bmp", "jpeg4"):
        ask = ASKS[n % len(ASKS)]
        data, kind = {"file": other_file, "bmp": odd_bmp, "jpeg4": jpeg4}.get(ask, png)(r, a)
        if isinstance(data, dict):
            return {"ask": "open", "ycck": data, "kind": kind}
        q = {"ask": "open" if ask in ("file", "bmp", "jpeg4") else ask, "data": data.hex(), "kind": kind, "room_w": float(r.uniform(20, 120)), "room_h": float(r.uniform(20, 120))}
        if r.random() < 0.03:
            q["data"] = r.choice([b"not a picture", b"\xff\xd8\xff\xe0 jpeg", b"....ftypheic...."]).hex() if False else bytes(r.choice([b"not a picture", b"....ftypheic...."])).hex()
        settings = {}
        for key, values in (("mode", ["auto", "lines", "contours", "pen", "waves", "hatch", "shade", "oil"]),
                            ("detail", ["coarse", "normal", "fine"]), ("dark", [0, 30, -30, "12.5", "x", 900]),
                            ("size", [100, 40, "60", 5]), ("rotate", [0, 90, 180, 270, "90", 45]), ("fit", ["whole", "fill", "stretch"])):
            if r.random() < 0.4:
                settings[key] = values[int(r.integers(len(values)))]
        if r.random() < 0.02:
            settings["colour"] = "red"
        q["settings"] = settings
        return q
    return {"ask": ASKS[n % len(ASKS)], "w": a.shape[1], "h": a.shape[0], "pixels": a.tobytes().hex(),
            "detail": str(r.choice(["coarse", "normal", "fine"])),
            "dark": float(r.choice([0.0, 0.0, 30.0, -30.0, 25.0, -25.0, 50.0, -50.0, float(r.uniform(-50, 50))])),
            "mm_w": float(r.choice([40.0, 30.0, 25.0, float(r.uniform(10, 70))])), "mm_h": float(r.choice([40.0, float(r.uniform(10, 70))]))}


def answer(q):
    from PIL import Image
    if q["ask"] in ("open", "draw"):
        from vecscribe.document.model import DocumentError
        from vecscribe.document.photo import PhotoOptions, draw_photo, open_photo
        data = bytes.fromhex(q["data"])
        try:
            if q["ask"] == "open":
                g = open_photo(data)
                return {"w": g.width, "h": g.height, "pixels": g.tobytes().hex()}
            strokes, w, h = draw_photo(data, PhotoOptions.build(q["settings"]), q["room_w"], q["room_h"])
        except DocumentError as e:
            return {"refused": e.code, "message": re.sub(r" at 0x[0-9a-f]+>", ">", str(e))}
        return {"counts": [len(s) for s in strokes], "points": b"".join(np.asarray(s, "<f8").tobytes() for s in strokes).hex(),
                "size": [w, h]}

    from vecscribe.document.photo import PhotoOptions, _hatch, _lines, _shade, _waves
    from vecscribe.document.portrait import contours, is_line_art, pen_drawing
    image = Image.frombytes("L", (q["w"], q["h"]), bytes.fromhex(q["pixels"]))
    if q["ask"] == "line_art":
        return {"line_art": is_line_art(image)}
    if q["ask"] in ("pen", "contours"):
        strokes = {"pen": pen_drawing, "contours": contours}[q["ask"]](image, q["detail"], q["dark"], q["mm_w"], q["mm_h"])
        return {"counts": [len(s) for s in strokes],
                "points": b"".join(np.asarray(s, "<f8").tobytes() for s in strokes).hex()}
    o = PhotoOptions(detail=q["detail"], dark=q["dark"])
    strokes = {"waves": _waves, "hatch": _hatch, "lines": _lines, "shade": _shade}[q["ask"]](image, o, q["mm_w"], q["mm_h"])
    return {"counts": [len(s) for s in strokes],
            "points": b"".join(np.asarray(s, "<f8").tobytes() for s in strokes).hex()}


def main():
    questions = [question(n) for n in range(COUNT)]
    ycck = [q for q in questions if "ycck" in q]
    if ycck:
        made = subprocess.run([PROGRAM], input="".join(json.dumps({"ask": "ycck", **q.pop("ycck")}) + "\n" for q in ycck),
                              capture_output=True, text=True, check=True).stdout.splitlines()
        for q, line in zip(ycck, made):
            q["data"] = json.loads(line)["jpeg"]
    with ProcessPoolExecutor() as pool:
        theirs = list(pool.map(answer, questions, chunksize=4))
    run = subprocess.run([PROGRAM], input="".join(json.dumps(q) + "\n" for q in questions), capture_output=True, text=True, check=True)
    ours = [json.loads(ln) for ln in run.stdout.splitlines()]
    if len(ours) != len(questions):
        sys.exit(f"Rust answered {len(ours)} of {len(questions)}")
    differ = [{"question": {k: v for k, v in q.items() if k not in ("pixels", "data")}, "python": a.get("counts", a), "rust": b.get("counts", b)}
              for q, a, b in zip(questions, theirs, ours) if a != b]
    asked, by = Counter(q["ask"] for q in questions), Counter(d["question"]["ask"] for d in differ)
    strokes = sum(len(a.get("counts", ())) for a in theirs)
    print(f"{len(questions)} photos ({strokes} strokes): {len(differ)} differ")
    for ask in sorted(asked):
        print(f"  {ask:6} {asked[ask]:5} asked, {by[ask]} differ")
    Path(__file__).with_name("fuzz_photos.differ.jsonl").write_text("".join(json.dumps(d) + "\n" for d in differ), "utf-8")
    if differ:
        sys.exit(1)


if __name__ == "__main__":
    main()
