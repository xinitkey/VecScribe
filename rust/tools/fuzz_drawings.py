"""Asks the Python version and the Rust one to draw the same random drawings as notes, and compares every stroke to
the last bit.

    VECSCRIBE_PDFIUM=.../pypdfium2_raw/libpdfium.dylib python fuzz_drawings.py VECSCRIBE_REPOSITORY ANSWER_PROGRAM [COUNT [SEED]]

ANSWER_PROGRAM: target/release/examples/note_lines.  The drawings are vector PDF pages written here: lines, curves,
rectangles, closed and open paths, dashes, widths, colours (white and see-through too), forms within forms, turned
pages, lettering in turned and stretched fonts; and random settings, some of them wrong.  Rust must use the pdfium of
the pypdfium2 Python uses.  Differences go to fuzz_drawings.differ.jsonl.
"""

import json
import os
import random
import subprocess
import sys
import tempfile
from collections import Counter
from concurrent.futures import ProcessPoolExecutor
from pathlib import Path

ROOT, PROGRAM = Path(sys.argv[1]).resolve(), sys.argv[2]
COUNT, SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 300, int(sys.argv[4]) if len(sys.argv) > 4 else 1
KIND = sys.argv[5] if len(sys.argv) > 5 else "pdf"
os.environ["VECSCRIBE_HOME"] = tempfile.mkdtemp(prefix="vecscribe-fuzz-drawings-")
sys.path.insert(0, str(ROOT / "src"))

SHEETS = ["notebook", "spiral-a5", "a4", "a5", "ruled"]
FONTS = [None, "caveat", "propis", "technical"]
LETTERS = "ABCDEFGHKMNRSTWXYZabcdefghkmnpqrstxyz0123456789.,:;-+=/()?!%*\xb2\xb3\xb0\xb1\xd7"


def number(r, lo, hi):
    return f"{r.uniform(lo, hi):.{r.choice([0, 1, 2, 3, 4])}f}"


def path_ops(r, w, h):
    """A path, then how it is painted."""
    ops, here = [], False
    for _ in range(r.randint(1, 8)):
        kind = r.choice("mllllccvyhre")
        if kind == "m" or not here:
            ops.append(f"{number(r, 0, w)} {number(r, 0, h)} m")
            here = True
        elif kind == "l":
            ops.append(f"{number(r, 0, w)} {number(r, 0, h)} l")
        elif kind == "c":
            ops.append(" ".join(number(r, 0, w if i % 2 == 0 else h) for i in range(6)) + " c")
        elif kind in "vy":
            ops.append(" ".join(number(r, 0, w if i % 2 == 0 else h) for i in range(4)) + f" {kind}")
        elif kind == "h":
            ops.append("h")
        elif kind == "r":
            size = r.choice([(number(r, 0.1, 30), number(r, 0.1, 30)), (number(r, 0.1, 2), number(r, 0.05, 0.3)), (number(r, 10, w), number(r, 10, h))])
            ops.append(f"{number(r, 0, w)} {number(r, 0, h)} {size[0]} {size[1]} re")
    ops.append(r.choice(["S", "S", "S", "s", "f", "F", "f*", "B", "B*", "b", "b*", "n"]))
    return ops


def state(r):
    """Width, dashes and colours of what follows."""
    ops = []
    if r.random() < 0.5:
        ops.append(f"{r.choice(['0', '0.1', '0.5', '1', '2', '3.5', number(r, 0, 5)])} w")
    if r.random() < 0.3:
        dashes = " ".join(number(r, 0, 12) for _ in range(r.choice([0, 1, 2, 2, 3, 4])))
        ops.append(f"[{dashes}] {number(r, 0, 10)} d")
    if r.random() < 0.3:
        colour = r.choice(["0 0 0", "1 1 1", "0.99 0.99 0.99", "1 0 0", "0.5 0.5 0.5", "0 0 1"])
        ops.append(f"{colour} {r.choice(['RG', 'rg'])}")
    if r.random() < 0.1:
        ops.append("/Clear gs")
    if r.random() < 0.3:
        ops.append(" ".join(r.choice(["1 0 0 1", "0.5 0 0 0.5", "2 0 0 1", "0 1 -1 0", "0.7 0.7 -0.7 0.7", "1 0.3 0 1"]).split())
                   + f" {number(r, -50, 50)} {number(r, -50, 50)} cm")
    return ops


def text(r, w, h):
    letters = "".join(r.choice(LETTERS) for _ in range(r.randint(1, 12)))
    escaped = letters.replace("\\", "\\\\").replace("(", "\\(").replace(")", "\\)").encode("latin-1")
    size = r.choice(["8", "10", "12", "24", number(r, 2, 40)])
    if r.random() < 0.3:
        matrix = r.choice(["0 1 -1 0", "1 0 0 1", "0.8 0.6 -0.6 0.8", "-1 0 0 -1", "1.5 0 0 1", "1 0 0.3 1"])
        place = f"{matrix} {number(r, 0, w)} {number(r, 0, h)} Tm"
    else:
        place = f"{number(r, 0, w)} {number(r, 0, h)} Td"
    return [b"BT /F1 " + size.encode() + b" Tf " + place.encode() + b" (" + escaped + b") Tj ET"]


def content(r, w, h, depth=0):
    ops = []
    for _ in range(r.randint(1, 10)):
        c = r.random()
        if c < 0.12 and depth < 2:
            ops += ["q", *state(r), f"/X{depth + 1} Do", "Q"]
        elif c < 0.25:
            ops += [x.decode("latin-1") for x in text(r, w, h)]
        elif c < 0.35:
            ops += ["q", *state(r), *path_ops(r, w, h), "Q"]
        else:
            ops += state(r) + path_ops(r, w, h)
    return "\n".join(ops).encode("latin-1")


def pdf(r):
    """A PDF of one to three pages, the asked one drawn at random."""
    pages = r.randint(1, 3)
    w, h = r.choice([(595, 842), (842, 595), (200, 100), (1000, 700)])
    objects = {1: b"<< /Type /Catalog /Pages 2 0 R >>",
               3: b"<< /Type /Font /Subtype /Type1 /BaseFont /" + r.choice([b"Helvetica", b"Times-Roman", b"Courier"]) + b" /Encoding /WinAnsiEncoding >>",
               4: b"<< /Type /ExtGState /CA 0 /ca 0 >>"}
    forms = {}
    for depth in (2, 1):
        inner = b"/XObject << /X2 7 0 R >> " if depth == 1 else b""
        body = content(r, 300, 300, depth)
        matrix = r.choice(["1 0 0 1 0 0", "0.5 0 0 0.5 20 30", "0 1 -1 0 300 0", "1 0 0 1 100 50"])
        forms[5 + depth] = (b"<< /Type /XObject /Subtype /Form /BBox [-1000 -1000 2000 2000] /Matrix [" + matrix.encode()
                            + b"] /Resources << /Font << /F1 3 0 R >> /ExtGState << /Clear 4 0 R >> " + inner
                            + b">> /Length " + str(len(body)).encode() + b" >>\nstream\n" + body + b"\nendstream")
    objects.update(forms)
    kids = []
    for n in range(pages):
        page, stream = 10 + 2 * n, 11 + 2 * n
        kids.append(f"{page} 0 R".encode())
        body = content(r, w, h)
        turn = r.choice([0, 0, 0, 90, 180, 270])
        objects[page] = (b"<< /Type /Page /Parent 2 0 R /MediaBox [0 0 " + f"{w} {h}".encode() + b"] /Rotate " + str(turn).encode()
                         + b" /Contents " + f"{stream} 0 R".encode()
                         + b" /Resources << /Font << /F1 3 0 R >> /ExtGState << /Clear 4 0 R >> /XObject << /X1 6 0 R /X2 7 0 R >> >> >>")
        objects[stream] = b"<< /Length " + str(len(body)).encode() + b" >>\nstream\n" + body + b"\nendstream"
    objects[2] = b"<< /Type /Pages /Kids [" + b" ".join(kids) + b"] /Count " + str(pages).encode() + b" >>"
    out, offsets = bytearray(b"%PDF-1.4\n"), {}
    for k in sorted(objects):
        offsets[k] = len(out)
        out += f"{k} 0 obj\n".encode() + objects[k] + b"\nendobj\n"
    top = max(objects) + 1
    xref = len(out)
    out += f"xref\n0 {top}\n0000000000 65535 f \n".encode()
    for k in range(1, top):
        out += (f"{offsets[k]:010d} 00000 n \n" if k in offsets else "0000000000 65535 f \n").encode()
    out += f"trailer\n<< /Size {top} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n".encode()
    return bytes(out), pages


def svg(r):
    """An SVG drawing as programs write them, and some as nobody would."""
    n = lambda lo, hi: number(r, lo, hi)
    colours = ["black", "#000", "#123456", "#1234", "#12345678", "red", "none", "white", "#fff", "#ffffff", "transparent",
               "rgb(10, 20, 30)", "rgba(0,0,0,0.5)", "rgb(50%, 0%, 10%)", "hsl(120, 50%, 50%)", "currentColor", "aliceblue", "Blue"]

    def paint():
        out = []
        if r.random() < 0.6:
            out.append(f'stroke="{r.choice(colours)}"')
        if r.random() < 0.5:
            out.append(f'fill="{r.choice(colours)}"')
        if r.random() < 0.3:
            out.append(f'stroke-width="{r.choice(["0", "0.5", "1", "2", "3px", "1mm", "1%", "2pt", n(0, 4)])}"')
        if r.random() < 0.2:
            out.append(f'stroke-dasharray="{r.choice(["5 3", "4,2,1", "10", "1 1", "none", "3px 2px", n(0, 9) + " " + n(0, 9)])}"')
            if r.random() < 0.5:
                out.append(f'stroke-dashoffset="{n(-5, 5)}"')
        if r.random() < 0.1:
            out.append(f'{r.choice(["stroke-opacity", "fill-opacity", "opacity"])}="{r.choice(["0", "0.5", "1", "0%", ".0"])}"')
        if r.random() < 0.05:
            out.append(r.choice(['display="none"', 'visibility="hidden"', 'color="red"', 'class="a"', 'class="b c"']))
        if r.random() < 0.15:
            out.append(f'style="{r.choice(["stroke:black", "stroke:#00f;stroke-width:2", "fill:none;stroke:red", "opacity:0", "display:none", "fill:white"])}"')
        if r.random() < 0.3:
            out.append(f'transform="{transform()}"')
        return " ".join(out)

    def transform():
        return " ".join(r.choice([f"translate({n(-50, 50)} {n(-50, 50)})", f"translate({n(-50, 50)})", f"scale({n(0.2, 3)})",
                                  f"scale({n(0.2, 3)}, {n(-2, 3)})", f"rotate({n(-180, 180)})", f"rotate({n(-180, 180)} {n(0, 50)} {n(0, 50)})",
                                  f"skewX({n(-40, 40)})", f"skewY({n(-40, 40)})", f"matrix({n(-2, 2)} {n(-1, 1)} {n(-1, 1)} {n(-2, 2)} {n(-30, 30)} {n(-30, 30)})",
                                  "rotate(45deg)", "translate(10,20)"]) for _ in range(r.randint(1, 3)))

    def pathd():
        out, cmds = [], "MLHVCSQTAZmlhvcsqtaz"
        out.append(f"{r.choice('Mm')}{n(0, 100)},{n(0, 100)}")
        for _ in range(r.randint(1, 9)):
            c = r.choice(cmds)
            if c in "Mm":
                out.append(f"{c}{n(0, 100)} {n(0, 100)}")
            elif c in "Ll":
                out.append(c + " ".join(f"{n(-50, 100)},{n(-50, 100)}" for _ in range(r.randint(1, 3))))
            elif c in "HhVv":
                out.append(c + " ".join(n(-50, 100) for _ in range(r.randint(1, 2))))
            elif c in "Cc":
                out.append(c + " ".join(n(-50, 100) for _ in range(6 * r.randint(1, 2))))
            elif c in "SsQq":
                out.append(c + " ".join(n(-50, 100) for _ in range(4)))
            elif c in "Tt":
                out.append(c + f"{n(-50, 100)} {n(-50, 100)}")
            elif c in "Aa":
                out.append(c + f"{n(0, 60)} {n(0, 60)} {n(-90, 90)} {r.randint(0, 1)} {r.randint(0, 1)} {n(-50, 100)} {n(-50, 100)}")
            else:
                out.append(c)
        d = " ".join(out)
        if r.random() < 0.05:
            d = d.replace(" ", "", r.randint(0, 3))
        return d

    def shape():
        k = r.choice(["path", "path", "path", "rect", "circle", "ellipse", "line", "polyline", "polygon", "text"])
        if k == "path":
            return f'<path d="{pathd()}" {paint()}/>'
        if k == "rect":
            width = r.choice([n(0, 80), "50%", "0", "20mm"])
            # corners of a rectangle sized in % or mm are not ported: Python reckons with lengths it cannot solve
            extra = r.choice(["", f'rx="{n(0, 10)}"', f'rx="{n(0, 10)}" ry="{n(0, 20)}"', f'ry="{n(0, 5)}"', 'rx="10%"'] if not width.endswith(("%", "mm")) else [""])
            return f'<rect x="{n(-10, 80)}" y="{n(-10, 80)}" width="{width}" height="{n(0, 80)}" {extra} {paint()}/>'
        if k == "circle":
            return f'<circle cx="{n(0, 100)}" cy="{n(0, 100)}" r="{r.choice([n(0, 40), "0", "10%"])}" {paint()}/>'
        if k == "ellipse":
            return f'<ellipse cx="{n(0, 100)}" cy="{n(0, 100)}" rx="{n(0, 40)}" ry="{n(0, 40)}" {paint()}/>'
        if k == "line":
            return f'<line x1="{n(0, 100)}" y1="{n(0, 100)}" x2="{n(0, 100)}" y2="{n(0, 100)}" {paint()}/>'
        if k in ("polyline", "polygon"):
            pts = r.choice([",", " ", ", "]).join(f"{n(-20, 100)}{r.choice([',', ' '])}{n(-20, 100)}" for _ in range(r.randint(1, 6)))
            return f'<{k} points="{pts}" {paint()}/>'
        words = " ".join(r.choice(["A1", "Ø20", "M6x1", "R5", "x²", "45°", "Тест", "  wide  ", "a"]) for _ in range(r.randint(1, 3)))
        tspan = f'<tspan x="{n(0, 50)}" dy="5">{r.choice(["B", "two", "3"])}</tspan>' if r.random() < 0.2 else ""
        anchor = r.choice(["", 'text-anchor="middle"', 'text-anchor="end"', 'style="text-anchor:end"'])
        return f'<text x="{n(0, 100)}" y="{n(0, 100)}" font-size="{r.choice(["8", "12px", "10pt", "4mm", n(2, 30)])}" {anchor} {paint()}>{words}{tspan}</text>'

    def body(depth=0):
        out = []
        for _ in range(r.randint(1, 6)):
            c = r.random()
            if c < 0.12 and depth < 3:
                out.append(f"<g {paint()}>{body(depth + 1)}</g>")
            elif c < 0.17 and depth < 2:
                out.append(f'<svg x="{n(0, 50)}" y="{n(0, 50)}" width="{n(10, 80)}" height="{n(10, 80)}" viewBox="0 0 {n(10, 100)} {n(10, 100)}">{body(depth + 1)}</svg>')
            elif c < 0.22:
                out.append(f'<use href="#{r.choice(["s1", "p1", "g1", "missing"])}" x="{n(0, 40)}" y="{n(0, 40)}" {paint()}/>')
            elif c < 0.24:
                out.append("<!-- a comment -->")
            else:
                out.append(shape())
        return "".join(out)

    defs = ""
    if r.random() < 0.4:
        defs = (f'<defs><path id="p1" d="{pathd()}" stroke="black"/><g id="g1">{shape()}</g></defs>'
                f'<symbol id="s1" viewBox="0 0 {n(10, 50)} {n(10, 50)}" {r.choice(["", "preserveAspectRatio=\"none\"", "preserveAspectRatio=\"xMinYMax slice\""])}>{shape()}</symbol>')
    style = ""
    if r.random() < 0.3:
        style = "<style>/* c */ .a { stroke: blue; fill: none } #p1, path { stroke-width: 2 } rect.b{stroke:black}</style>"
    root = []
    if r.random() < 0.7:
        root.append(f'viewBox="{n(-20, 20)} {n(-20, 20)} {n(20, 300)} {n(20, 300)}"')
    if r.random() < 0.6:
        root.append(f'width="{r.choice([n(50, 300), "210mm", "100%", "8in", "300px"])}" height="{r.choice([n(50, 300), "297mm", "50%", "6in"])}"')
    if r.random() < 0.2:
        root.append(f'preserveAspectRatio="{r.choice(["none", "xMinYMin meet", "xMaxYMid slice", "xMidYMax"])}"')
    xmlns = 'xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink"' if r.random() < 0.9 else ""
    text = f'<?xml version="1.0" encoding="UTF-8"?>\n<svg {xmlns} {" ".join(root)}>{style}{defs}{body()}</svg>'
    text = text.replace('href="#', r.choice(['href="#', 'xlink:href="#']))
    data = text.encode()
    if r.random() < 0.02:
        data = data[: r.randint(0, len(data))]
    return data


def question(n):
    r = random.Random(f"{SEED}-{n}")
    if KIND == "svg":
        data, pages = svg(r), 1
    else:
        data, pages = pdf(r)
    if r.random() < 0.03:
        data = r.choice([b"garbage", data[: len(data) // 2], b""])
    drawing = {}
    for key, values, wrong in (("scale", [0, 0.5, 1, 2, "0.25", 0.3], ["x", 5000, 0.0001]), ("rotate", [0, 90, 180, 270, "90"], [45]),
                               ("thick", [True, False, "no", 0, "false"], []), ("lettering", ["technical", "chosen"], ["fancy"])):
        if r.random() < 0.4:
            drawing[key] = r.choice(wrong if wrong and r.random() < 0.05 else values)
    page = r.randint(1, pages + (1 if r.random() < 0.05 else 0))
    return {"file": data.hex(), "name": "part.svg" if KIND == "svg" else r.choice(["part.pdf", "PART.PDF"]), "drawing": drawing, "page": page,
            "sheet": r.choice(SHEETS), "font": r.choice(FONTS), "overrides": {}, "style": {}, "profile": None}


def answer(q):
    from vecscribe.profile import ProfileStore
    from vecscribe.studio import Studio
    home = Path(os.environ["VECSCRIBE_HOME"]) / f"p{os.getpid()}.json"
    studio = Studio(profiles=ProfileStore(home))
    try:
        note = studio.note_file(bytes.fromhex(q["file"]), q["name"], font=q["font"], sheet=q["sheet"], drawing=q["drawing"],
                                pages=str(q["page"]))
    except Exception as e:      # what the page would show
        return {"refused": str(e)}
    import struct
    import zlib
    crc, sheets = 0, []
    for sheet in note.sheets:
        for s in sheet:
            for x, y in s:
                crc = zlib.crc32(struct.pack("<d", x), crc)
                crc = zlib.crc32(struct.pack("<d", y), crc)
        sheets.append([len(sheet), sum(map(len, sheet))])
    return {"sheets": sheets, "crc": crc, "missing": note.missing, "scale": note.scale}


def main():
    questions = [question(n) for n in range(COUNT)]
    with ProcessPoolExecutor() as pool:
        theirs = list(pool.map(answer, questions, chunksize=4))
    run = subprocess.run([PROGRAM], input="".join(json.dumps(q) + "\n" for q in questions), capture_output=True, text=True, check=True)
    ours = [json.loads(ln) for ln in run.stdout.splitlines()]
    if len(ours) != len(questions):
        sys.exit(f"Rust answered {len(ours)} of {len(questions)}")
    keep = ("sheets", "crc", "missing", "scale", "refused")
    differ = [{"question": {k: v for k, v in q.items() if k != "file"}, "n": n, "python": a, "rust": {k: b.get(k) for k in keep if k in b}}
              for n, (q, a, b) in enumerate(zip(questions, theirs, ours)) if a != {k: b.get(k) for k in keep if k in b}]
    kinds = Counter("refused" if "refused" in a else "drawn" for a in theirs)
    print(f"{len(questions)} drawings ({kinds['drawn']} drawn, {kinds['refused']} refused): {len(differ)} differ")
    print("  refusals:", Counter(a["refused"][:50] for a in theirs if "refused" in a).most_common(8))
    Path(__file__).with_name("fuzz_drawings.differ.jsonl").write_text("".join(json.dumps(d) + "\n" for d in differ), "utf-8")
    if differ:
        sys.exit(1)


if __name__ == "__main__":
    main()
