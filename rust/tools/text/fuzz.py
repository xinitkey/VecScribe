"""Differential fuzzing: fuzz.py SEED COUNT -> what Python answers, what Rust answers, the differences.

The Rust side: cargo build --release -p vecscribe-text --example text_lines (ANSWER overrides where it is).
PYTHONPATH must lead to the src folder of the Python version.
"""
from pathlib import Path
import sys, os, json, random, glob, subprocess, time, re
sys.dont_write_bytecode = True
ROOT = Path(__file__).resolve().parents[2]
G = str(ROOT.parent / "golden")
sys.path.insert(0, G)
from concurrent.futures import ProcessPoolExecutor
from golden import _block, _plain
from vecscribe.document import parse_plain
from vecscribe.document import formula as F, model as M, tables as T
from vecscribe.document.formula import latex, plain, row, decimal_commas
from vecscribe.document.latex import parse_latex
from vecscribe.document.markdown import parse_inline, parse_with_places
from vecscribe.document.model import DocumentError
from vecscribe.document.qr import read_qr_with_align
from vecscribe.document.writer import to_markdown, inline
from vecscribe.document import writer

HERE = os.path.dirname(os.path.abspath(__file__))
RUST = os.environ.get("ANSWER", str(ROOT / "target/release/examples/text_lines"))

# ---- JSON -> objects (as support/mod.rs does) ----
def node_of(v):
    if v is None: return None
    k = dict(v); name = k.pop("is")
    if name == "Row": return F.Row(tuple(node_of(x) for x in k.get("items", [])))
    if name == "Grid": return F.Grid(tuple(tuple(node_of(x) for x in r) for r in k["rows"]), k.get("align", "c"))
    return getattr(F, name)(**{a: node_of(b) if isinstance(b, dict) else b for a, b in k.items()})

def span_of(v):
    k = dict(v); k.pop("is", None)
    if "math" in k:
        m = k["math"]; k["math"] = F.Formula(m["source"], node_of(m["tree"]), m.get("display", False))
    return M.Span(**k)

def block_of(v):
    k = dict(v); k.pop("is", None); fenced = k.pop("fenced", "")
    k["kind"] = M.Kind(k["kind"]); k["align"] = M.Align(k.get("align", "left"))
    k["spans"] = [span_of(s) for s in k["spans"]]
    k["rows"] = [[None if c is None else M.Cell([span_of(s) for s in c["spans"]], M.Align(c.get("align", "left")), c.get("across", 1), c.get("down", 1)) for c in r] for r in k.get("rows", [])]
    if "picture" in k:
        p = k["picture"]; k["picture"] = M.Picture(p["name"], fenced.encode(), p.get("width"), tuple(map(tuple, p.get("options", []))))
    return M.Block(**k)

def answer(q):
    t = q.get("text", "")
    try:
        a = q["ask"]
        if a == "markdown":
            blocks, places = parse_with_places(t)
            return {"blocks": [_block(b) for b in blocks], "places": [list(places[n]) for n in range(len(blocks))], "again": to_markdown(blocks), **({"extra": True} if len(places) != len(blocks) else {})}
        if a == "plain":
            blocks = parse_plain(t)
            return {"blocks": [_block(b) for b in blocks], "again": to_markdown(blocks)}
        if a == "inline":
            s = parse_inline(t)
            return {"spans": [_plain(x) for x in s], "again": inline(s)}
        if a == "latex":
            f = parse_latex(t, q.get("display", False))
            return {"formula": _plain(f), "text": f.text, "again": latex(f.tree)}
        if a == "node":
            n = node_of(q["node"]); return {"text": plain(n), "latex": latex(n)}
        if a == "row":
            return _plain(row(decimal_commas([node_of(n) for n in q["items"]])))
        if a == "write":
            return to_markdown([block_of(b) for b in q["blocks"]])
        if a == "qr":
            (text, width, level), align = read_qr_with_align(t.encode())
            return {"text": text, "width": width, "level": level, "align": align}
        if a == "texts":
            rows = q["rows"]
            return {"numbers": [T.is_number(x) for r in rows for x in r], "trimmed": T.trimmed(rows), "header": T.header_rows(rows), "table": _block(T.from_texts(rows))}
    except DocumentError as e:
        return {"refused": e.code or "DocumentError", "values": e.values, "message": str(e)}
    except (RecursionError, ValueError, IndexError, KeyError, MemoryError, AttributeError, AssertionError) as e:
        return {"crash": f"{type(e).__name__}: {str(e)[:80]}"}

# ---- questions ----
SOURCES = []
for p in sorted(glob.glob(G + "/expected/*/*.json")):
    c = json.load(open(p))["case"]
    if "text" in c.get("source", {}): SOURCES.append(c["source"]["text"])
LATEX = json.load(open(G + "/expected/parts/latex.json"))["case"]["sources"]
LATEX += [m for s in SOURCES for m in re.findall(r"\$\$?([^$]+)\$", s)]
BLOCKS = [json.loads(l) for p in sorted(glob.glob(G + "/expected/*/*.blocks.jsonl")) for l in open(p)]
for b in BLOCKS: b.pop("seen", None)
LINES = sorted({l for s in SOURCES for l in s.split("\n") if len(l) < 400})
NAMES = sorted(set(list(__import__("vecscribe.document.latex").document.latex._SIGNS) + list(F.FUNCTIONS | F.LIMIT_FUNCTIONS)
    + list(__import__("vecscribe.document.latex").document.latex._MARKS) + list(__import__("vecscribe.document.latex").document.latex._TEXT)
    + list(__import__("vecscribe.document.latex").document.latex._STYLES) + list(__import__("vecscribe.document.latex").document.latex._IGNORED)
    + list(__import__("vecscribe.document.latex").document.latex._BIG) + list(__import__("vecscribe.document.latex").document.latex._ARROWS)
    + "frac dfrac tfrac cfrac binom sqrt overset underset stackrel mathbb not left right middle begin end color textcolor tag label phantom operatorname quad qquad enspace thinspace foo endfoo".split()))
ENVS = "pmatrix bmatrix vmatrix Vmatrix Bmatrix cases rcases equation math displaymath array tabular matrix smallmatrix aligned align split alignedat alignat eqnarray gather gathered multline foo align* matrix* xmatrix".split()
WHITE = [" ", "  ", "\t", "\n", "\r", "\r\n", "\x0b", "\x0c", "\x1c", "\x1d", "\x1f", "\x85", "\xa0", "\u2003", "\u2028", "\u3000", "\u200b", "\ufeff", "   ", "    "]
ODD = list("٣７²½ⅷⅨªºßſıİKǅлЁёᲀ́ё๐𝟗𝔞😀日本́ͅ_ａ①〇")+["\0", "\x1b", "\x7f", "‖", "−", "₽", "\ue000", "𑜿", "㊈"]
MARKS = ["*", "**", "***", "_", "__", "___", "~~", "~", "`", "``", "```", "$", "$$", "$$$", "[", "]", "(", ")", "](", "![", "!", "<", ">", "http://", "https://a.b", "\\", "\\\\", "|", "||", "<<", "^^", "<br>", "<BR/>", "<br />",
         "{", "}", "\"", "^", "{size=150}", "{size = 20 %}", "{size=1000}", "-> ", " <-", " ->", "#", "## ", "- ", "* ", "+ ", "1. ", "12) ", "1234. ", "[ ] ", "[x] ", "[Х] ", "> ", ">>", "---", "***", "___", ":--", ":-:", "--:",
         "<!-- table: ", "20", "*", "noheader", "center", "right", " -->", "&nbsp;", "\\newpage", "\\PAGEBREAK", "<!-- pagebreak -->", "```qr", "```graph", "~~~ qr-код", "```график", "width = 30", "width=3,5 mm", "level = q", "align = left", "ALIGN=Right",
         "a.png", "{width=60 mode=waves align=right}", "{width=1_0mm}", "1", "10", "5", "a", "слово", "x", ".", ",", "=", "y = x^2", "&", "%", "'"]

def piece(r):
    k = r.random()
    if k < .45: return r.choice(MARKS)
    if k < .6: return r.choice(WHITE)
    if k < .7: return r.choice(ODD)
    if k < .85: return r.choice(["a", "b", "слово", "ab cd", "3", "42"])
    return r.choice(LINES)[:r.randint(0, 40)]

def junk_line(r): return "".join(piece(r) for _ in range(r.randint(1, 14)))

def table(r):
    n = r.randint(1, 5); cell = lambda: r.choice(["", " ", "<<", "^^", "a", "**b**", "1,5", "x<br>y", "\\|", "$x^2$", "`a|b`", junk_line(r).replace("\n", "")[:15]])
    rows = ["|".join([""]*(r.random()<.8) + [cell() for _ in range(r.randint(1, n + 1))] + [""]*(r.random()<.8)) for _ in range(r.randint(1, 5))]
    rule = r.choice(["", "|"]) + "|".join(r.choice(["---", ":-:", "--:", ":--", " - ", "-", "", ":", "::", "- -", "\x1c---\xa0"]) if r.random() < .15 else r.choice(["---", ":-:", "--:", ":--", " - "]) for _ in range(r.randint(1, n + 1))) + r.choice(["", "|", "||", " | "])
    rows.insert(1, rule)
    if r.random() < .4: rows.insert(0, "<!-- table: " + " ".join(r.choice(["20", "*", "12.5", "٣", "1000", "1.", ".5", "5.٣٣", "center", "right", "left", "noheader", "x", "999.999999999"]) for _ in range(r.randint(0, 5))) + r.choice([" -->", "-->", " --> ", "->"]))
    return "\n".join(rows)

def mutate(r, s):
    s = list(s)
    for _ in range(r.randint(1, 6)):
        k = r.random(); i = r.randint(0, len(s)); j = min(len(s), i + r.randint(0, 12))
        if k < .3: s[i:i] = list(piece(r))
        elif k < .5: del s[i:j]
        elif k < .65: s[i:i] = s[i:j] * r.randint(1, 4)
        elif k < .8 and s: s[min(i, len(s) - 1)] = r.choice(r.choice([MARKS, WHITE, ODD]))
        else: part = s[i:j]; del s[i:j]; k2 = r.randint(0, len(s)); s[k2:k2] = part
    return "".join(s)

def note(r):
    k = r.random()
    if k < .3: return mutate(r, r.choice(SOURCES)[:3000])
    if k < .5: return "\n".join(r.choice(LINES) if r.random() < .6 else mutate(r, r.choice(LINES)) for _ in range(r.randint(1, 14)))
    if k < .65: return r.choice(["\n", "\n\n", "x\n"]).join(table(r) for _ in range(r.randint(1, 3)))
    if k < .8: return "\n".join(r.choice([junk_line(r), "", "- " + junk_line(r), " " * r.randint(0, 6) + r.choice(["- ", "1. ", "* [x] "]) + junk_line(r), "> " * r.randint(0, 3) + junk_line(r), "$$" + junk_line(r) + r.choice(["", "$$", "$${size=80}"]), "```" + r.choice(["", "qr", "graph", "py"]), "```", junk_line(r) + r.choice(["  ", "\\", ""])]) for _ in range(r.randint(1, 16)))
    if k < .9: return "".join(piece(r) for _ in range(r.randint(1, 60)))
    return mutate(r, "\n\n".join(r.choice(SOURCES)[:500] for _ in range(3)))

def tex(r, depth=0):
    out = ""
    for _ in range(r.randint(0, 6 if depth < 3 else 2)):
        k = r.random()
        if k < .25: out += r.choice(["a", "x", "2", "3,5", "1, 2", "+", "-", "=", "(", ")", "[", "]", "{", "}", "|", ",", ";", "'", "''", "^", "_", "&", "\\\\", "~", "$", "%", "слово ", "а ", " ", "\\ ", "\\,", "\\!", "\;", "\\:", "\\{", "\\}", "\\|", "\\_", "\\&", "\\#", "\\\n", "\n", "\\", "*", "\\*", "٣", "²", "\\ж", "∘"])
        elif k < .5: out += "\\" + r.choice(NAMES) + r.choice(["", " ", "*", "{}"])
        elif k < .6: out += r.choice(["\\frac", "\\binom", "\\overset", "\\underset", "\\stackrel", "\\dfrac", "\\tfrac"]) + "".join(r.choice(["{" + tex(r, depth + 1) + "}", r.choice("ab12"), " ", "\\alpha"]) for _ in range(r.randint(0, 3)))
        elif k < .68: out += r.choice(["\\sqrt", "\\xrightarrow", "\\xleftarrow", "\\hat", "\\vec", "\\not", "\\mathbf", "\\text", "\\mathbb", "\\operatorname", "\\underbrace", "\\overbrace", "\\mathrm"]) + r.choice(["", "[" + tex(r, depth + 1) + "]"]) + r.choice(["{" + tex(r, depth + 1) + "}", "x", ""])
        elif k < .8: out += r.choice("xyaα2)") + "".join(r.choice("^_") + r.choice(["{" + tex(r, depth + 1) + "}", "2", "\\circ", "'", "n"]) for _ in range(r.randint(1, 3)))
        elif k < .87: out += "\\left" + r.choice(["(", "[", "\\{", "|", ".", "\\|", "<", "\\langle", "", "a"]) + tex(r, depth + 1) + r.choice(["\\middle|" + tex(r, depth + 1), ""]) + r.choice(["\\right" + r.choice([")", "]", "\\}", ".", "|", "\\rangle", ""]), ""])
        elif k < .95:
            e = r.choice(ENVS)
            out += "\\begin{" + e + "}" + r.choice(["", "[rcl]", "{lcr}", "{l|c}", "{2}", "[]", " [l]"]) + r.choice([" \\\\ ", "\\\\[2pt]", "\\\\"]).join(" & ".join(tex(r, depth + 1) for _ in range(r.randint(0, 3))) for _ in range(r.randint(0, 3))) + r.choice(["\\end{" + e + "}", "\\end{x}", "", "\\endfoo"])
        else: out += r.choice(LATEX)[:60]
    return out

def formula(r):
    k = r.random()
    if k < .25: return mutate(r, r.choice(LATEX))
    if k < .35: return "".join(r.choice([r.choice(LATEX)[:20], "\\" + r.choice(NAMES), piece(r)]) for _ in range(r.randint(1, 10)))
    if k < .4: return "".join(r.choice(["(", ")", "[", "]", "{", "}", "x", "^", "_", "\\left(", "\\right)", "\\hat", "\\frac"]) for _ in range(r.randint(1, 200)))
    return tex(r)

def rnode(r, d=0):
    S = lambda: {"is": "Sym", "text": r.choice(["a", "12", "x", "α", "αb", "−", "∗", "{", "}", "%", "$", "\\", "_", "&", "#", "lim", "sin", "tan", "max", "слово", "α\n", "α\nb", "≤x", "", ",", "2", "²", "\\alpha", "\\x", "(", ")", "∘", "ab c"]), "kind": r.choice(["ord", "bin", "rel", "punct", "open", "close", "func", "text"])}
    if d > 4 or r.random() < .35:
        k = r.random()
        return S() if k < .8 else {"is": "Gap", "width": r.choice([0.0, 0.1, 0.25, 0.3, 0.45, 0.6, 1.0, 1.05, 2.1, 5.0, 0.125, 0.375])} if k < .9 else {"is": "Lost", "name": r.choice(["\\foo", "\\begin{x}", "abc", ""])}
    n = lambda: rnode(r, d + 1)
    o = lambda: r.choice([None, n()])
    R = lambda: {"is": "Row", "items": [n() for _ in range(r.randint(0, 4))]}
    k = r.randint(0, 9)
    clean = lambda v: {a: b for a, b in v.items() if b is not None}
    if k == 0: return R()
    if k == 1: return clean({"is": "Frac", "top": n(), "bottom": n(), "bar": r.random() < .7, "display": r.choice([None, True, False])})
    if k == 2: return clean({"is": "Root", "body": n(), "degree": o()})
    if k == 3: return clean({"is": "Script", "base": n(), "sub": o(), "sup": o()})
    if k == 4: return clean({"is": "Big", "sign": r.choice(list(F.BIG_SIGNS) + ["X", "lim", "⋀"]), "sub": o(), "sup": o(), "limits": r.choice([None, True, False])})
    if k == 5: return clean({"is": "Stack", "base": n(), "below": o(), "above": o()})
    if k == 6: return clean({"is": "Arrow", "sign": r.choice("→←⇒⇄↔⇔↦"), "below": o(), "above": o()})
    if k == 7: return {"is": "Fence", "left": r.choice(["(", "[", "{", "|", "", "‖", "⟨", "⌊", "<", "a"]), "right": r.choice([")", "]", "}", "|", "", "‖", "⟩", "⌋", ">"]), "body": n()}
    if k == 8:
        w = r.randint(0, 3); return {"is": "Grid", "rows": [[n() for _ in range(w)] for _ in range(r.randint(0, 3))], "align": r.choice(["c", "l", "r", "rl", "lcr", "cc"])}
    return {"is": "Mark", "kind": r.choice(list(F.MARK_NAMES)), "body": n()}

def rspan(r):
    s = {"is": "Span", "text": r.choice([junk_line(r), junk_line(r), "слово", " ", "", "a b ", " *a*", "x\ny", "1. a", "# b", "~~~", "a_b", "5$"])}
    for k in ("underline", "wavy", "strike"):
        if r.random() < .2: s[k] = True
    if r.random() < .15: s["shift"] = r.choice([1, -1])
    if r.random() < .1:
        s["math"] = {"source": r.choice(LATEX)[:30], "tree": {"is": "Row", "items": [{"is": "Sym", "text": "x"}]}, "display": r.random() < .5}
    return s

def rblock(r):
    if r.random() < .3: return r.choice(BLOCKS)
    b = {"kind": r.choice(["paragraph", "paragraph", "heading", "list_item", "quote", "code", "rule", "table", "picture", "blank", "page_break"]), "spans": [rspan(r) for _ in range(r.randint(0, 3))], "align": r.choice(["left", "left", "center", "right"]), "rows": [], "widths": []}
    k = b["kind"]
    if k == "paragraph":
        b["indent"] = r.random() < .5
        if r.random() < .3: b["scale"] = r.choice([0.5, 1.5, 0.505, 0.515, 1.005, 2.675, 0.125, 4.0, 0.145, 1e-9])
    if k in ("heading", "quote"): b["level"] = r.randint(0, 8)
    if k == "list_item":
        b["level"] = r.randint(0, 3); b["marker"] = r.choice(["", "1.", "2)", "•"])
        if r.random() < .3: b["checked"] = r.random() < .5
    if k == "table":
        w = r.randint(1, 4); rows = [[None if r.random() < .15 else {"is": "Cell", "spans": [rspan(r) for _ in range(r.randint(0, 2))], "align": r.choice(["left", "center", "right"])} for _ in range(w)] for _ in range(r.randint(1, 4))]
        for y, rw in enumerate(rows):
            for x, c in enumerate(rw):
                if c and r.random() < .15: c["across"] = r.randint(1, w - x); c["down"] = r.randint(1, len(rows) - y)
        b.update(rows=rows, header=r.randint(0, 1), widths=[r.choice([None, 20.0, 12.5, 1234567.0, 0.1, 1e-5, 33.33333333, 0.0, 999999.5, 1234565.0, 100000.0]) for _ in range(w)] if r.random() < .5 else [])
    if k == "picture":
        c = r.random()
        if c < .2: b["marker"] = r.choice(["picture", "equation"])
        elif c < .6: b["picture"] = {"name": r.choice(["a.png", "b c.svg", "x.dxf"]), "width": r.choice([None, 60.0, 12.345678, 0.0]), "options": [["mode", "waves"]] if r.random() < .5 else []}
        else:
            b["picture"] = {"name": r.choice(["code.qr", "plot.graph"]), "width": None, "options": r.choice([[], [["comma", "true"]], [["fence", "qr-код"]], [["comma", "true"], ["fence", "график"]]])}
            b["fenced"] = r.choice(["", "y = x", "```\n~~~", "a\n  ```x", "~~~\nb", "https://a.b\nwidth = 3"])
        if "picture" in b and b["picture"].get("width") is None: b["picture"].pop("width")
    return b

def qr_text(r):
    return "\n".join(r.choice(["width = 30", "width=3,5 mm", "width = 12345", "width = ٣٣мм", "width = 1.1234567", "width = 30  mm", "width=.5", "width = 5.", "level = q", "LEVEL=H", "level = x", "level = ß", "level=", "align = left", "Align = RIGHT", "align = up", "", " ", "\x1c", "https://a.b", "слово", "a=b", "width", "level = " + "x" * 90, " width = 5 ", "x" * 81 + "=1", "wİdth = 5", junk_line(r)]) for _ in range(r.randint(0, 8)))

def graph_text(r):
    return "```graph\n" + "\n".join(r.choice(["align = left", "ALIGN = Right", "alİgn = center", "align", "=", "right", "", " ", "align=left x", "align = left\x1c", "  align\u2003=\xa0center", "y = x", "align = lefty", "width = 60", "width = 5mm", "width=", "width = x", "Width = 1e3", "xalign = left"]) for _ in range(r.randint(0, 7))) + "\n```\n" + junk_line(r)

def texts(r):
    c = lambda: r.choice(["", " ", "a", "Имя", "5", "-5", "1 000,50 ₽", "5%", "1.000.000", "−3", "٣٣", "5 $", "1,", ",5", "+ 7", "--1", "€", "12\xa0345.6\u202f€", "1.5,5", "x5", "%", "5%%", junk_line(r)])
    n = r.randint(1, 4)
    return [[c() for _ in range(n if r.random() < .7 else r.randint(0, 5))] for _ in range(r.randint(0, 6))]

def question(r):
    k = r.random()
    if k < .2: return {"ask": "markdown", "text": __import__("structured").structured(r, sys.modules[__name__])}
    if k < .38: return {"ask": "markdown", "text": note(r)}
    if k < .45: return {"ask": "plain", "text": note(r)}
    if k < .55: return {"ask": "inline", "text": r.choice([junk_line(r), mutate(r, r.choice(LINES)), "".join(r.choice(["*", "_", "**", "__", "~~", "`", "a", " ", "$", "[", "](", ")", "x"]) for _ in range(r.randint(1, 40)))])}
    if k < .78: return {"ask": "latex", "text": formula(r), "display": r.random() < .5}
    if k < .83: return {"ask": "node", "node": rnode(r)}
    if k < .86: return {"ask": "row", "items": [rnode(r, 3) for _ in range(r.randint(0, 12))]}
    if k < .92: return {"ask": "write", "blocks": [rblock(r) for _ in range(r.randint(1, 6))]}
    if k < .95: return {"ask": "qr", "text": qr_text(r)}
    if k < .97: return {"ask": "markdown", "text": graph_text(r)}
    return {"ask": "texts", "rows": texts(r)}

def special():
    """Very long and very deep ones."""
    out = []
    for n in (1, 2, 5, 29, 30, 31, 38, 39, 40, 41, 60, 100, 150, 190, 250, 300, 320, 340, 400, 1000, 3000):
        for c in ("\\hat", "\\frac", "\\sqrt", "\\not", "\\mathbf", "\\overset", "\\binom", "\\xrightarrow", "\\underbrace"):
            out.append({"ask": "latex", "text": c * n + " x"})
        for a, b in (("{", "}"), ("(", ")"), ("\\left(", "\\right)"), ("\\frac{", "}{2}"), ("\\sqrt[", "]x"), ("x^{", "}"), ("\\begin{matrix}", "\\end{matrix}"), ("\\begin{cases}a&", "\\end{cases}"), ("\\hat{", "}"), ("{(", ")}"), ("((\\hat{", "}))"), ("\\text{", "}"), ("\\vec\\hat{", "}"), ("\\left\\{", "\\right.")):
            out.append({"ask": "latex", "text": a * n + "x" + b * n}); out.append({"ask": "latex", "text": a * n + "x"}); out.append({"ask": "latex", "text": "x" + b * n})
        out.append({"ask": "latex", "text": "x" + "^a" * n}); out.append({"ask": "latex", "text": "x" + "^+" * n + "_(" * n + "_)" * n}); out.append({"ask": "latex", "text": "x" + "^(" * n + "^)" * n}); out.append({"ask": "latex", "text": "x" + "'^2" * n})
        out.append({"ask": "latex", "text": "((((((((((" * n + "x" + "))))))))))" * n})
        out.append({"ask": "latex", "text": "{((((((((((" * n + "x" + "))))))))))}" * n})
        out.append({"ask": "inline", "text": "_a " * n + "b" + "_" * n}); out.append({"ask": "inline", "text": "*a " * n + "b" + "*" * n}); out.append({"ask": "inline", "text": "[" * n + "a" + "](b)" * n}); out.append({"ask": "inline", "text": "`" * n + "a" + "`" * (n // 2)})
        out.append({"ask": "inline", "text": "`" * n}); out.append({"ask": "inline", "text": "$" * n + "a$"}); out.append({"ask": "inline", "text": "*" * n}); out.append({"ask": "inline", "text": "_" * n + "a" + "_" * n}); out.append({"ask": "inline", "text": "<http://" * n}); out.append({"ask": "inline", "text": "[](" * n + ")" * n})
        out.append({"ask": "inline", "text": "**a *b ~~c __d _e " * min(n, 400) + "_ __ ~~ * **"})
        out.append({"ask": "markdown", "text": "> " * n + "a"}); out.append({"ask": "markdown", "text": "\n".join(" " * k + "- a" for k in range(n))}); out.append({"ask": "markdown", "text": "\n" * n + "a" + "\n" * n}); out.append({"ask": "markdown", "text": "```\n" * n}); out.append({"ask": "markdown", "text": "$$\n" * n}); out.append({"ask": "markdown", "text": "a\n" * n + "$$\nx\n" * min(n, 100) + "$$"})
        if n <= 60: out.append({"ask": "markdown", "text": "|a" * n + "\n" + "|-" * n + "\n" + "|\n" * n}); out.append({"ask": "markdown", "text": "|<<" * n + "\n|-|\n" + ("|^^" * n + "\n") * n})
        out.append({"ask": "latex", "text": "\\begin{matrix}" + "&" * min(n, 300) + "\\\\" * min(n, 300)}); out.append({"ask": "latex", "text": "a&" * n + "\\\\" * min(n, 300)})
    return out

def canon(x): return json.dumps(x, ensure_ascii=False, sort_keys=True)

def main():
    sys.setrecursionlimit(30000)   # only for reading and comparing the answers; Python answers with its usual limit
    seed, count = int(sys.argv[1]), int(sys.argv[2])
    if count == 0: qs = special()
    else:
        r = random.Random(seed); qs = [question(r) for _ in range(count)]
    for q in qs:        # no lone surrogates: Rust has none
        assert not re.search("[\ud800-\udfff]", json.dumps(q, ensure_ascii=False))
    t = time.time()
    with ProcessPoolExecutor(8) as pool: want = list(pool.map(answer, qs, chunksize=20))
    tp = time.time() - t
    data = "\n".join(json.dumps(q, ensure_ascii=True) for q in qs) + "\n"
    t = time.time()
    p = subprocess.run([RUST], input=data.encode(), stdout=subprocess.PIPE, stderr=subprocess.PIPE, timeout=900)
    tr = time.time() - t
    lines = p.stdout.decode().split("\n")[:-1]
    if p.returncode or len(lines) != len(qs):
        print("RUST DIED", p.returncode, p.stderr.decode()[-600:], "at", len(lines), canon(qs[len(lines)])[:600] if len(lines) < len(qs) else "")
        sys.exit(f"the Rust side gave {len(lines)} answers to {len(qs)} questions")      # no answers are no agreement
    crashes, bad = {}, []
    kinds = {}
    for q, w, g in zip(qs, want, lines):
        kinds[q["ask"]] = kinds.get(q["ask"], 0) + 1
        g = json.loads(g)
        if isinstance(w, dict) and "crash" in w:
            crashes.setdefault(w["crash"], []).append(q); continue
        w = json.loads(json.dumps(w, default=str))
        if canon(w) != canon(g): bad.append((q, w, g))
    print(f"seed {seed}: {len(lines)} answers, {len(bad)} differ, python crashed {sum(map(len, crashes.values()))}; python {tp:.1f} s, rust {tr:.1f} s; {kinds}")
    for c, v in crashes.items(): print("   crash", len(v), c, canon(min(v, key=lambda q: len(canon(q))))[:200])
    bad.sort(key=lambda b: len(canon(b[0])))
    for q, w, g in bad[:int(os.environ.get("SHOW", "6"))]:
        cw, cg = canon(w), canon(g)
        i = next((i for i, (a, b) in enumerate(zip(cw, cg)) if a != b), min(len(cw), len(cg)))
        print("-----", canon(q)[:900]); print("  py  ..." + cw[max(0, i - 80):i + 160]); print("  rust..." + cg[max(0, i - 80):i + 160])
    return bool(bad or p.returncode)

if __name__ == "__main__": sys.exit(main())
