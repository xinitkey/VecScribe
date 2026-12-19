"""Asks the Python version and the Rust one to lay out the same random notes, and compares every stroke to the last bit.

    python fuzz_notes.py VECSCRIBE_REPOSITORY ANSWER_PROGRAM [COUNT [SEED]]

ANSWER_PROGRAM: target/release/examples/note_lines.  Notes are made of pieces of the golden texts (formulas, tables,
lists, QR codes, graphs) and of words made up here, on random sheets, in random hands and fonts, on plotters of every
orientation.  Photos and drawings are left out: Rust does not draw them yet.  Differences go to fuzz_notes.differ.jsonl.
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
os.environ["VECSCRIBE_HOME"] = tempfile.mkdtemp(prefix="vecscribe-fuzz-notes-")
sys.path.insert(0, str(ROOT / "src"))

SHEETS = ["notebook", "notebook-dense", "spiral-a5", "spiral-a4", "ruled", "a4", "a5"]
FONTS = [None, None, "caveat", "klee", "neucha", "pangolin", "playpen", "propis", "shantell", "technical", "vibes", "yomogi"]
WORDS = ["конспект", "лекция", "интеграл", "производная", "функция", "определение", "теорема", "следовательно",
         "электромагнитный", "высокопроизводительный", "и", "в", "на", "с", "по", "ДНК", "США", "т.е.", "ёж", "Йод",
         "подъезд", "объявление", "сверхъестественный", "note", "the", "of", "hyperparameter", "internationalization",
         "e-mail", "x", "Q&A", "2024", "3,14", "1 000", "№5", "−7", "°C", "½", "H₂O", "x²", "km/h", "a/b", "—", "–", "-",
         "(скобка)", "«кавычки»", "…", "!", "?", ":", ";", "%", "€", "±", "×", "☑", "✓", "∑", "∞", "→", "ω", "Ω",
         " ", "a b", "10 000", " ", "дефис-слово", "очень-очень-длинное-составное-слово",
         "Ⅻ", "ﬁ", "💡", "�", "𝔸", "ﬀ", "́", "ǅ"]
MARKS = [("**", "**"), ("*", "*"), ("~~", "~~"), ("`", "`"), ("$", "$"), ("", "")]
FORMULAS = ["x^2", "\\frac{a}{b}", "\\sqrt{x+1}", "\\sum_{i=1}^{n} i", "\\int_0^1 f(x)\\,dx", "e^{i\\pi}+1=0",
            "\\left(\\frac{1}{2}\\right)^2", "\\vec{v}", "\\hat{x}", "\\overline{AB}", "a_{ij}", "\\lim_{x\\to 0}",
            "\\begin{pmatrix}1&2\\\\3&4\\end{pmatrix}", "x \\le y", "\\alpha+\\beta", "\\sqrt[3]{8}", "\\binom{n}{k}",
            "\\underbrace{a+b}_{c}", "\\boxed{E=mc^2}", "\\cancel{x}", "\\tilde{y}", "\\dot{x}+\\ddot{y}", "\\{a\\}",
            "\\lfloor x \\rfloor", "\\langle v \\rangle", "\\|x\\|", "f(x)=\\begin{cases}1&x>0\\\\0&x\\le0\\end{cases}",
            "\\xrightarrow{abc}", "a \\Rightarrow b \\iff c", "\\unknowncommand{x}", "(" * 6 + "x" + ")" * 6,
            "\\left[\\frac{\\frac{1}{2}}{\\frac{3}{4}}\\right]", "1+2+3+4+5+6+7+8+9+10+11+12+13+14+15+16+17+18+19+20+21+22"]


def pieces():
    """The golden texts, cut where blank lines are."""
    out = []
    for path in sorted((ROOT / "golden" / "expected").rglob("*.json")):
        source = json.loads(path.read_text("utf-8"))["case"].get("source", {})
        text = source.get("text")
        if not isinstance(text, str) or any(name in text for name in ("tanh", "th(", "th x", "coth", "cth")):
            continue        # numpy's tanh on arm64 is its own, off the C library's by the last bit
        out += [p for p in text.split("\n\n") if p.strip()]
    return out


def made_up(r):
    words = []
    for _ in range(r.randint(1, 60)):
        w = r.choice(WORDS)
        if r.random() < 0.08:
            w = "".join(r.choice("абвгдеёжзийклмнопрстуфхцчшщъыьэюя") for _ in range(r.randint(8, 40)))
        a, b = r.choice(MARKS) if r.random() < 0.15 else ("", "")
        if a == "$":
            w = r.choice(FORMULAS)
        words.append(a + w + b)
    return r.choice([" ", " ", " ", "  "]).join(words)


def line(r, golden):
    k = r.random()
    if k < 0.35:
        return r.choice(golden)
    if k < 0.55:
        return made_up(r)
    if k < 0.75:
        return r.choice(["# ", "## ", "### ", "- ", "  - ", "    - ", "1. ", "2) ", "- [ ] ", "- [x] ", "> ", ">> ", "\t", "    "]) + made_up(r)
    if k < 0.8:
        return "$$" + r.choice(FORMULAS) + "$$" + r.choice(["", "{size=50}", "{size=250}", "{size=400}"])
    if k < 0.85:
        return r.choice(["---", "***", "<!-- pagebreak -->", "\\pagebreak", "", "&nbsp;"])
    if k < 0.9:
        width = r.choice(["", "width = 20\n", "width = 60\n", "level = H\n", "align = right\n", "width = 5\n"])
        return "```qr\n" + width + made_up(r)[:r.choice([10, 200, 3000])] + "\n```"
    if k < 0.95:
        cols = r.randint(1, 6)
        rows = ["| " + " | ".join(made_up(r)[:r.choice([3, 20, 80])] for _ in range(cols)) + " |" for _ in range(r.randint(1, 12))]
        return "\n".join([rows[0], "|" + "---|" * cols] + rows[1:])
    return "![подпись](" + r.choice(["нет.png", "a.jpg", "b.dxf"]) + ")" + r.choice(["", "{width=40}", "{align=right}"])


def number(r, lo, hi):
    return r.choice((r.uniform(lo, hi), round(r.uniform(lo, hi), 1), r.randint(int(lo), int(hi))))


def question(n):
    r = random.Random(SEED * 1_000_003 + n)
    golden = QUESTION_PIECES
    text = "\n\n".join(line(r, golden) for _ in range(r.choice([1, 2, 3, 5, 8, 16])))
    q = {"text": text, "format": "plain" if r.random() < 0.1 else "markdown", "sheet": r.choice(SHEETS), "font": r.choice(FONTS)}
    overrides = {}
    for name, lo, hi in (("left", 0, 40), ("right", 0, 40), ("top", 0, 40), ("bottom", 0, 40), ("line_step", 4, 14), ("cell", 0, 8)):
        if r.random() < 0.1:
            overrides[name] = number(r, lo, hi)
    for name, values in (("skip", (0, 1, 3, 10, 40)), ("from_zero", (True, False)), ("mirror", (True, False))):
        if r.random() < 0.1:
            overrides[name] = r.choice(values)
    style = {}
    for name, lo, hi in (("x_height", 1.2, 7), ("letter_gap", -0.3, 1.5), ("word_gap", 0.5, 4), ("slant", -20, 30),
                         ("indent", 0, 30), ("jitter", 0, 2), ("variety", 0, 2)):
        if r.random() < 0.3:
            style[name] = number(r, lo, hi)
    for name, values in (("seed", (0, 1, 7, -3, 2 ** 40)), ("hyphenate", (True, False)), ("joined", (True, False, True))):
        if r.random() < 0.3:
            style[name] = r.choice(values)
    q.update({"overrides": overrides, "style": style})
    if r.random() < 0.3:
        corner = r.choice(["top-left", "top-right", "bottom-left", "bottom-right"])
        x_dir = r.choice(["left", "right", "up", "down"])
        y_dir = r.choice({"left": ["up", "down"], "right": ["up", "down"], "up": ["left", "right"], "down": ["left", "right"]}[x_dir])
        q["profile"] = {"axes": {"corner": corner, "x_dir": x_dir, "y_dir": y_dir}}
        for name in ("travel_x", "travel_y"):
            if r.random() < 0.5:
                q["profile"][name] = number(r, 60, 400)
    return q


QUESTION_PIECES = pieces()


def answer(q):
    from vecscribe.profile import ProfileStore
    from vecscribe.studio import Studio
    path = Path(os.environ["VECSCRIBE_HOME"]) / f"profile-{os.getpid()}.json"
    path.unlink(missing_ok=True)
    try:
        studio = Studio(profiles=ProfileStore(path))
        if q.get("profile"):
            studio.update_profile(q["profile"])
        note = studio.note_text(q["text"], q["format"], font=q["font"], sheet=q["sheet"], overrides=q["overrides"], style=q["style"])
    except Exception as e:      # noqa: BLE001 - every refusal counts the same
        return {"refused": f"{type(e).__name__}: {e}"}
    crc, sheets = 0, []
    for strokes in note.sheets:
        data = b"".join(struct.pack("<dd", x, y) for s in strokes for x, y in s)
        crc = zlib.crc32(data, crc)
        sheets.append([len(strokes), sum(map(len, strokes))])
    problems = [{"code": p["code"], "values": p["values"], "message": p["message"]} for p in note.problems]
    elements = [[e.kind, e.sheet, e.block, e.x, e.y, e.width, e.height, e.align, e.least, e.most, e.tallest, list(e.columns), e.scale]
                for e in note.elements]
    words = [[w.sheet, w.block, w.x, w.y, w.width, w.text] for w in note.words]
    return {"sheets": sheets, "crc": crc, "missing": note.missing, "left_out": note.left_out, "problems": problems,
            "elements": elements, "words": words}


def main():
    questions = [question(n) for n in range(COUNT)]
    with ProcessPoolExecutor() as pool:
        theirs = list(pool.map(answer, questions, chunksize=1))
    run = subprocess.run([PROGRAM], input="".join(json.dumps(q, ensure_ascii=False) + "\n" for q in questions),
                         capture_output=True, text=True, check=True)
    ours = [json.loads(ln) for ln in run.stdout.splitlines()]
    if len(ours) != len(questions):
        sys.exit(f"Rust answered {len(ours)} of {len(questions)}")
    differ = []
    for q, a, b in zip(questions, theirs, ours):
        if "refused" in a and "refused" in b:
            continue
        if a != b:
            differ.append({"question": q, "python": a, "rust": b})
    refused = sum("refused" in a for a in theirs)
    sheets = sum(len(a.get("sheets", [])) for a in theirs)
    print(f"{len(questions)} notes ({sheets} sheets, {refused} refused by both or one): {len(differ)} differ")
    out = Path(__file__).with_name("fuzz_notes.differ.jsonl")
    out.write_text("".join(json.dumps(d, ensure_ascii=False) + "\n" for d in differ), "utf-8")
    if differ:
        sys.exit(1)


if __name__ == "__main__":
    main()
