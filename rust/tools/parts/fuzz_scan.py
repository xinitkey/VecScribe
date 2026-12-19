import random, sys, math
from multiprocessing import Pool
from common import *
from vecscribe.document.scan import Line, paragraphs
R = random.Random(int(sys.argv[1]) if len(sys.argv) > 1 else 17)
WORDS = "ток напряжение сопротив- ление опыт показал что это верно и в на по 12 0,5 −3 1 000 % ₽ A B c сопро-".split()
def text():
    k = R.random()
    t = " ".join(R.choice(WORDS) for _ in range(R.randint(1, 8)))
    if k < .1: t = R.choice(["•", "▪", "◦", "‣", "●", "○", "■", "–", "—", "*", "-"]) + R.choice([" ", "  ", "", " ", "\x1f"]) + t
    elif k < .2: t = f"{R.randint(0, 1200)}{R.choice('.)')}{R.choice([' ', '', chr(9)])}{t}"
    elif k < .25: t = R.choice(["", " ", "\x1c", "\n"]) + t + R.choice(["-", "­", " -", "|", "", "\n"])
    elif k < .3: t = R.choice(["", "   ", "\t", "|", "a|b", "١٢", "x\ny"])
    return t
def prose(top, skew, rows):
    out = []
    left, right, h = R.uniform(10, 200), R.uniform(500, 1500), R.choice([20, 30, R.uniform(8, 40)])
    for i in range(rows):
        y = top + i * h * R.choice([1.5, 1.5, 1.4, 2.0, 3.5])
        kind = R.random()
        l, r = left, right
        if kind < .1: l = left + R.uniform(0, 300)
        elif kind < .2: r = right - R.uniform(0, 400)
        elif kind < .25: w = R.uniform(50, 300); c = (left + right) / 2 + R.uniform(-20, 20); l, r = c - w, c + w
        elif kind < .3: l = right - R.uniform(50, 300)
        out.append([text(), l + skew * y, y, r + skew * y, y + h * R.uniform(.8, 1.2)])
    return out, top + rows * h * 1.6
def table(top, skew):
    out = []
    cols = [R.uniform(0, 100) + i * R.uniform(150, 400) for i in range(R.randint(2, 5))]
    h = R.choice([20, 25])
    for i in range(R.randint(1, 7)):
        y = top + i * h * R.choice([2, 2, 1.2, 1.3])
        for c in cols:
            if R.random() < .85: out.append([text() if R.random() < .5 else str(R.randint(0, 99)), c + skew * y + R.uniform(-5, 5), y + R.uniform(-2, 2), c + R.uniform(20, 120) + skew * y, y + h])
    return out, top + 8 * h * 2
def page():
    lines, top, skew = [], R.uniform(0, 50), R.choice([0, 0, .05, -.1, R.uniform(-.3, .3)])
    for _ in range(R.randint(1, 5)):
        part, top = (table(top, skew) if R.random() < .35 else prose(top, skew, R.randint(1, 9))) if R.random() < .9 else (prose(top, skew, 1))
        lines += part
    R.shuffle(lines) if R.random() < .5 else None
    if R.random() < .2: lines = [[t, round(a), round(b), round(c), round(d)] for t, a, b, c, d in lines]
    return lines
def odd():
    k = R.random()
    n = R.randint(0, 6)
    vals = [0.0, 1.0, 10.0, 20.0, -5.0, 1e9, 5e-324, 1e-300, 100.5]
    return [[text(), R.choice(vals) * R.random() if k < .5 else R.choice(vals), R.choice(vals), R.choice(vals), R.choice(vals)] for _ in range(n)]
def py(lines):
    try: return paragraphs([Line(*l) for l in lines])
    except Exception as e: return {"crashed": type(e).__name__}
def q(lines): return {"part": "scan", "lines": [[t, bits(a), bits(b), bits(c), bits(d)] for t, a, b, c, d in lines]}
if __name__ == "__main__":
    pages = [page() for _ in range(20000)] + [odd() for _ in range(5000)]
    golden = [[["Закон Ома", 300, 20, 520, 60], ["Ток прямо пропорционален напряжению и обратно пропор-", 60, 100, 900, 130], ["ционален сопротивлению проводника.", 20, 140, 560, 170]]]
    pages += [[[t, a + R.uniform(-1e-9, 1e-9), b, c, d] for t, a, b, c, d in golden[0]] for _ in range(100)]
    with Pool() as pool: wants = pool.map(py, pages, chunksize=50)
    gots = run("scan", [q(p) for p in pages])
    same = lambda w, g: w == g or isinstance(w, dict) and isinstance(g, dict)
    bad = [(p, w, g) for p, w, g in zip(pages, wants, gots) if not same(w, g)]
    print(f"scan: {len(pages)} pages, {sum(map(len, pages))} lines, {len(bad)} differ; Python crashed on {sum(isinstance(w, dict) for w in wants)} ({sorted({w['crashed'] for w in wants if isinstance(w, dict)})}), Rust refused {sum(isinstance(g, dict) for g in gots)} ({sorted({g['refused'] for g in gots if isinstance(g, dict)})}); tables {sum(any(s.startswith('| ') for s in w) for w in wants if isinstance(w, list))}")
    for p, w, g in bad[:8]: print("  P", p[:6]); print("    python", str(w)[:300]); print("    rust  ", str(g)[:300])
