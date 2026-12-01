"""Formulas: LaTeX -> tree -> text and LaTeX again, Markdown, and how they are drawn."""

import math
import random
import time

import pytest

from vecscribe.document import Align, Kind, parse_markdown, to_markdown
from vecscribe.document.formula import Grid, Lost, Row, latex
from vecscribe.document.latex import parse_latex
from vecscribe.fonts import FontLibrary
from vecscribe.layout.formula import FormulaWriter
from vecscribe.layout.notebook import layout_note
from vecscribe.layout.sheets import SHEETS, HandStyle, make_sheet
from vecscribe.layout.typeface import Typeface

FONT = FontLibrary().get("caveat")
CALM = HandStyle(jitter=0.0, variety=0.0, hyphenate=False)
MATRIX = r"\begin{pmatrix}1&2\\3&4\end{pmatrix}"
TALL = r"\frac{\frac{a}{b}}{\frac{c}{\sqrt{d}}}"


def pieces(source, display=True, room=float("inf")):
    writer = FormulaWriter(Typeface([FONT]), random.Random(1), 0.28, 0.0, 0.1)
    return writer.pieces(parse_latex(source, display).tree, display, room)


def one(source, display=True):
    boxes = pieces(source, display)
    assert len(boxes) == 1
    return boxes[0]


def ink(mark):
    return [p for stroke in mark for p in stroke]


def ys(*marks):
    return [y for m in marks for _, y in ink(m)]


def xs(*marks):
    return [x for m in marks for x, _ in ink(m)]


def note(text, sheet="notebook", style=CALM, **kw):
    return layout_note(parse_markdown(text), make_sheet(sheet, kw), [FONT], style)


def points(page):
    return [p for stroke in page.strokes for p in stroke]


def tree(source):
    return parse_latex(source).tree


# ---- text and LaTeX ------------------------------------------------------------------------- #
@pytest.mark.parametrize("source, text", [
    (r"\frac{a+b}{2}", "(a + b)/2"), (r"\frac12", "1/2"), (r"x^{y^{z}}", "x^(y^z)"), (r"x_{i}^{2}", "x_i^2"),
    (r"\sqrt[3]{x+1}", "3√(x + 1)"), (r"\sqrt{x}", "√x"), (r"\sum_{i=1}^{n} i", "∑_(i = 1)^n i"),
    (r"\int_0^1 f(x)\,dx", "∫_0^1 f(x) dx"), (r"\lim_{x\to 0} \frac{\sin x}{x}", "lim_(x → 0) (sin x)/x"),
    (r"\begin{pmatrix}1&2\\3&4\end{pmatrix}", "(1 2; 3 4)"), (r"\begin{bmatrix}a&b\\c&d\end{bmatrix}", "[a b; c d]"),
    (r"\begin{vmatrix}a&b\\c&d\end{vmatrix}", "|a b; c d|"), (r"\begin{aligned}a&=b\\c&=d\end{aligned}", "a = b; c = d"),
    (r"\vec{v}", "v"), (r"A\xrightarrow{f}B", "A →^f B"), (r"[0,1)", "[0,1)"), ("2,5", "2,5"),
    (r"90^\circ", "90°"), (r"\text{hello world}", "hello world"), (r"a \not= b", "a ≠ b"), (r"\binom{n}{k}", "(n/k)"),
    (r"\alpha+\beta", "α + β"), (r"\mathbb{R}", "ℝ"), (r"\left[ a \right)", "[a)"), (r"\overbrace{a+b}^{n}", "a + b^n"),
])
def test_a_formula_has_its_text(source, text):
    assert parse_latex(source).text == text


def test_a_comma_between_two_arguments_is_not_a_decimal_comma():
    assert parse_latex("f(2, 5)").text == "f(2, 5)"


ROUND = [
    r"\frac{a+b}{2}", r"\frac{\frac{1}{x}}{y}", r"x_{i}^{2}", r"x^{y^{z}}", r"a_{b_{c}}", r"\sqrt{x}", r"\sqrt[3]{x+1}", r"\sqrt{\sqrt{x}}",
    r"\sum_{i=1}^{n} i", r"\prod_{k=1}^{n} k", r"\int_0^1 f(x)\,dx", r"\iint_D f", r"\oint f", r"\lim_{x\to 0} \frac{\sin x}{x}",
    r"\max_{x} f", r"\begin{pmatrix}1&2\\3&4\end{pmatrix}", r"\begin{bmatrix}a&b\\c&d\end{bmatrix}", r"\begin{vmatrix}a&b\\c&d\end{vmatrix}",
    r"\begin{Vmatrix}a&b\\c&d\end{Vmatrix}", r"\begin{matrix}a&b\\c&d\end{matrix}",
    r"\begin{cases}x&x>0\\-x&x\le 0\end{cases}", r"\begin{aligned}a&=b\\c&=d\end{aligned}", r"\begin{array}{lr}a&b\\c&d\end{array}",
    r"\vec{v}", r"\hat{x}", r"\bar{x}", r"\dot{x}", r"\ddot{x}", r"\tilde{x}", r"\overline{AB}", r"\underline{x}",
    r"\overbrace{a+b}^{n}", r"\underbrace{a+b}_{n}", r"A\xrightarrow{f}B", r"A\xrightarrow[g]{f}B", r"A\xleftarrow{f}B",
    r"A\xRightarrow{f}B", r"\left\{ x \right.", r"\left\langle x \right\rangle", r"\left\lfloor x \right\rfloor", r"\left( x \right]",
    r"\left| x \right|", r"[0,1)", r"(0,1]", r"f'(x)", r"f''(x)", "2,5", "f(2, 5)", r"90^\circ", r"\text{hello world}",
    r"\operatorname{rg} x", r"\operatorname{sinc} x", r"a \not= b", r"\binom{n}{k}", r"\boxed{x}", r"\foo{x}", r"\alpha+\beta",
    r"\sin x + \cos y", r"\ln x", r"\overset{a}{=}", r"\underset{a}{=}", r"\int\limits_0^1", r"x \in A \cup B \subset C",
    r"a \leq b \neq c \approx d", r"\Delta y", r"\infty", r"a \cdot b \times c", r"100\%", r"a\,b\quad c", r"\sum_{i=1}^{n}\frac{1}{i^{2}}",
    r"e^{-\frac{x^{2}}{2}}", r"\frac{d}{dx}\left(x^{2}\right)", r"x_1, x_2, \ldots, x_n",
]


@pytest.mark.parametrize("source", ROUND)
def test_latex_written_again_is_read_as_the_same_formula(source):
    t = tree(source)
    assert tree(latex(t)) == t
    assert parse_latex(latex(t)).text == parse_latex(source).text


def test_a_matrix_in_braces_is_written_as_one():
    source = r"\begin{Bmatrix}a&b\\c&d\end{Bmatrix}"
    assert tree(latex(tree(source))) == tree(source)


def test_a_space_keeps_its_width_when_written_again():
    t = tree(r"a\ b")
    assert tree(latex(t)) == t


def test_a_middle_bar_keeps_its_kind_when_written_again():
    t = tree(r"\left( \frac{a}{b} \middle| c \right)")
    assert tree(latex(t)) == t


def test_a_formula_made_of_a_tree_keeps_its_source():
    t = tree(r"\frac{a}{b}")
    f = type(parse_latex("x")).of(t, True)
    assert f.display and f.tree == t and parse_latex(f.source).tree == t


def test_an_unknown_command_is_kept_as_lost_and_never_dropped():
    t = tree(r"a + \foo{x} + \bar")
    names = []

    def walk(node):
        if isinstance(node, Lost):
            names.append(node.name)
        for v in getattr(node, "__dict__", {}).values():
            for item in v if isinstance(v, tuple) else [v]:
                walk(item)
    walk(t)
    assert names[0] == "\\foo" and "\\foo" in latex(t)


def test_what_cannot_be_drawn_is_reported():
    assert "\\foo" in note(r"$a + \foo x$").missing
    assert "\\foo" in note("$$\\frac{\\foo}{2}$$").missing
    assert note(r"$a + b$").missing == []
    assert "\\begin{weird}" in note(r"$\begin{weird}a&b\end{weird}$").missing


def test_a_decimal_comma_is_one_number_and_an_argument_comma_is_not():
    assert tree("2,5") == Row((tree("2,5").items[0],)) and tree("2,5").items[0].text == "2,5"
    assert len(tree("f(2, 5)").items) == 2         # f and the bracket
    assert tree("x_{10}").items[0].sub.items[0].text == "10"


def test_a_closing_bracket_that_matches_makes_a_fence_and_a_lone_one_does_not_crash():
    for source in ("(a", "a)", "[a)", "((a)", "{", "}", ")(", r"\left(", r"\right)", r"\left( a \right", "&", r"\\", "^", "_", "'", r"\frac", r"\sqrt",
                   r"\begin{pmatrix}", r"\end{pmatrix}", r"\begin{pmatrix}a&b", "x^", "x_{", r"\frac{a}{", "$", "{}", "\\", "\x00", "ё"):
        parse_latex(source)
        parse_latex(source, True)


# ---- never raises, never hangs ---------------------------------------------------------------- #
PIECES = [r"\frac", r"\sqrt", r"\sum", r"\int", r"\lim", r"\left", r"\right", r"\middle", r"\begin{pmatrix}", r"\end{pmatrix}", r"\begin{cases}",
          r"\end{cases}", r"\begin{aligned}", r"\end{aligned}", r"\begin{array}{lr}", r"\end", r"\\", "&", "{", "}", "(", ")", "[", "]", "|", "^", "_",
          "'", "a", "b", "x", "1", "2", ",", ".", "=", "+", "-", " ", "~", r"\,", r"\quad", r"\text{", r"\vec", r"\hat", r"\overbrace", r"\xrightarrow",
          r"\binom", r"\not", r"\operatorname", r"\boxed", r"\foo", r"\alpha", r"\infty", "я", "$", "\\", r"\{", r"\}", r"\limits", r"\mathbb", r"\tag"]


def test_random_formulas_never_raise_and_are_laid_out():
    rnd = random.Random(2024)
    writer = FormulaWriter(Typeface([FONT]), random.Random(3), 0.28, 0.5, 0.1, 1.9, 0.5)
    began = time.monotonic()
    for n in range(2000):
        source = "".join(rnd.choice(PIECES) for _ in range(rnd.randint(1, 40)))
        formula = parse_latex(source, bool(n % 2))
        formula.text
        assert isinstance(latex(formula.tree), str)
        parse_latex(latex(formula.tree))
        if n % 4 == 0:
            for box in writer.pieces(formula.tree, formula.display, 30.0):
                assert 0 <= box.width < 1e6 and all(math.isfinite(x) and math.isfinite(y) for m in box.marks for st in m for x, y in st)
    assert time.monotonic() - began < 30


def test_random_formulas_in_a_note_stay_on_the_sheet():
    rnd = random.Random(7)
    spec = SHEETS["notebook"]
    for _ in range(60):
        source = "".join(rnd.choice(PIECES) for _ in range(rnd.randint(1, 30)))
        r = note(f"текст $${source}$$\n\nещё $ {source} $ слова")
        for page in r.pages:
            for x, y in points(page):
                assert 0 <= x <= spec.width and 0 <= y <= spec.height


@pytest.mark.parametrize("make", [
    lambda n: r"\frac{" * n + "x" + "}{1}" * n, lambda n: "{" * n + "x" + "}" * n, lambda n: "x^{" * n + "y" + "}" * n,
    lambda n: r"\sqrt{" * n + "x" + "}" * n, lambda n: r"\left(" * n + "x" + r"\right)" * n,
    lambda n: r"\begin{pmatrix}" * n + "x" + r"\end{pmatrix}" * n, lambda n: "a_{" * n, lambda n: r"\frac{" * n,
])
def test_deep_nesting_is_fast(make):
    began = time.monotonic()
    f = parse_latex(make(300), True)
    f.text
    latex(f.tree)
    r = note("$$" + make(300) + "$$")
    assert r.pages and time.monotonic() - began < 5


def test_three_hundred_brackets_in_a_row_are_laid_out():
    r = note("$$" + "(" * 300 + "x" + ")" * 300 + "$$")
    assert r.pages


# ---- Markdown -------------------------------------------------------------------------------- #
def formulas(text):
    return [(s.math.source, s.math.display) for b in parse_markdown(text) for s in b.spans if s.math]


def test_inline_formulas_are_inside_the_line():
    b = parse_markdown("а $x^2$ б $\\frac{a}{b}$ в")[0]
    assert b.align is Align.LEFT and "".join(s.text for s in b.spans) == "а x^2 б a/b в"
    assert formulas("а $x^2$ б $\\frac{a}{b}$ в") == [("x^2", False), ("\\frac{a}{b}", False)]


def test_a_display_formula_is_alone_and_centred():
    for text in ("$$\\frac{a}{b}$$", "до\n$$\\frac{a}{b}$$\nпосле", "до\n$$\n\\frac{a}{b}\n$$\nпосле", "  $$ \\frac{a}{b} $$  "):
        found = [b for b in parse_markdown(text) if b.spans and b.spans[0].math]
        assert len(found) == 1 and found[0].align is Align.CENTER and found[0].spans[0].math.display
        assert found[0].spans[0].math.tree == tree(r"\frac{a}{b}")
    assert [b.text for b in parse_markdown("до\n$$\nx\n$$\nпосле") if not b.spans[0].math] == ["до", "после"]


def test_a_formula_over_several_lines_is_one_formula():
    b = parse_markdown("$$\n\\begin{aligned}\na &= b \\\\\nc &= d\n\\end{aligned}\n$$")
    assert len(b) == 1 and b[0].spans[0].math.display and isinstance(b[0].spans[0].math.tree.items[0], Grid)


def test_dollars_that_are_money_stay_text():
    for text in ("Я заплатил 5$ и 10$ за это", "$5 и $10", "стоит $ 5 $ рублей"):
        assert formulas(text) == [], text
    assert parse_markdown("Я заплатил 5$ и 10$ за это")[0].text == "Я заплатил 5$ и 10$ за это"


def test_money_followed_by_a_comma_stays_text():
    assert formulas("Цена 5$, потом 10$.") == []


def test_an_unclosed_display_formula_stays_text_and_does_not_swallow_the_note():
    b = parse_markdown("$$ a + b\n\nследующий абзац\n\n$$\\frac{a}{b}$$")
    assert [x.text for x in b if x.kind is Kind.PARAGRAPH] == ["$$ a + b", "следующий абзац", "a/b"]
    assert formulas("$$ a + b\n\nследующий абзац\n\n$$\\frac{a}{b}$$") == [("\\frac{a}{b}", True)]
    unclosed = parse_markdown("$$ a\nещё\nстроки")
    assert len(unclosed) == 1 and not formulas("$$ a\nещё\nстроки") and "ещё" in unclosed[0].text
    far = "$$\n" + "x\n" * 80 + "$$"             # more lines than a formula may have
    assert len(parse_markdown(far + "\n\nпосле")) >= 2


def test_dollars_in_code_stay_as_they_are():
    b = parse_markdown("`a $x$ b` и $y$")[0]
    assert b.spans[0].text == "a $x$ b" and not b.spans[0].math and b.spans[2].math.source == "y"
    code = parse_markdown("```\n$$x$$\n$y$\n```")
    assert [c.text for c in code] == ["$$x$$", "$y$"] and not formulas("```\n$$x$$\n$y$\n```")
    assert not formulas("\\$x\\$")


def test_a_lone_script_is_a_shifted_span_not_a_formula():
    for text, shift, what in (("м$^2$", 1, "2"), ("к$_{i}$", -1, "i"), ("м$^{23}$", 1, "23")):
        spans = parse_markdown(text)[0].spans
        assert [(s.text, s.shift, s.math) for s in spans] == [(text[0], 0, None), (what, shift, None)]
    assert parse_markdown("м$^{a}_{b}$")[0].spans[1].math         # both scripts: a formula


def test_markdown_written_again_has_the_same_formulas():
    text = ("# Т\n\nа $x^2$ б м$^2$ и к$_{i}$\n\n$$\\frac{a}{b}$$\n\n- $a_1$ x\n\n| a | $b$ |\n|---|---|\n| 1 | $\\frac12$ |\n\n"
            "5$ и 10$\n\n$$\\begin{pmatrix}1&2\\\\3&4\\end{pmatrix}$$\n")
    first = parse_markdown(text)
    again = parse_markdown(to_markdown(first))

    def shape(blocks):
        return [(b.kind, b.align, [(s.text, s.shift, s.math and s.math.tree) for s in b.spans]) for b in blocks if b.kind is not Kind.BLANK]
    assert shape(first) == shape(again)
    assert [r for b in first if b.rows for r in b.rows][1][1].spans[0].math.tree == tree(r"\frac12")


def test_markdown_written_twice_is_the_same_text():
    once = to_markdown(parse_markdown("# Т\n\nтекст\n"))
    assert to_markdown(parse_markdown(once)) == once


def test_a_display_formula_with_text_after_it_is_not_taken_for_a_display():
    b = parse_markdown("$$a$$ хвост")[0]
    assert b.align is Align.LEFT and b.spans[0].math and not b.spans[0].math.display


# ---- how it is drawn --------------------------------------------------------------------------- #
@pytest.mark.parametrize("display", [True, False])
def test_the_numerator_is_above_the_bar_the_denominator_below_and_the_bar_covers_both(display):
    box = one(r"\frac{a+b}{cd}", display)
    bar = box.marks[-1][0]
    assert len(bar) == 2 and bar[0][1] == bar[1][1]
    y = bar[0][1]
    top, bottom = box.marks[:3], box.marks[3:-1]
    assert max(ys(*top)) < y < min(ys(*bottom))
    assert bar[0][0] <= min(xs(*top, *bottom)) and bar[1][0] >= max(xs(*top, *bottom))


def test_a_fraction_in_a_fraction_keeps_every_bar_wider_than_what_is_over_and_under_it():
    box = one(r"\frac{\frac{a}{b}}{c}")
    bars = [m[0] for m in box.marks if len(m) == 1 and len(m[0]) == 2 and m[0][0][1] == m[0][1][1]]
    assert len(bars) == 2
    wide, small = sorted(bars, key=lambda b: b[1][0] - b[0][0], reverse=True)
    assert wide[0][0] <= small[0][0] and small[1][0] <= wide[1][0] and wide[0][1] < small[0][1] or wide[0][1] > small[0][1]


def test_a_root_roof_covers_its_body():
    box = one(r"\sqrt{x^2+1}")
    roof = box.marks[0][0]
    assert len(roof) == 5
    top, start, end = roof[-1][1], roof[-2][0], roof[-1][0]
    body = box.marks[1:]
    assert max(xs(*body)) <= end + 1e-6 and min(xs(*body)) >= start - 1e-6
    assert min(ys(*body)) > top
    degree = one(r"\sqrt[3]{x}")
    assert min(xs(*degree.marks[2:])) >= degree.marks[1][0][0][0] and degree.width > one(r"\sqrt{x}").width


@pytest.mark.parametrize("source", [MATRIX, r"\begin{bmatrix}1\\2\\3\end{bmatrix}", r"\begin{vmatrix}a&b\\c&d\end{vmatrix}",
                                    r"\left( \frac{a}{b} \right)", r"\left[ \sum_{i=1}^{n} \frac{1}{i} \right]"])
def test_brackets_are_as_high_as_what_they_hold(source):
    box = one(source)
    left, right, inside = box.marks[0], box.marks[-1], box.marks[1:-1]
    for bracket in (left, right):
        assert min(ys(bracket)) <= min(ys(*inside)) + 1e-6 and max(ys(bracket)) >= max(ys(*inside)) - 1e-6
    assert max(xs(left)) <= min(xs(*inside)) + 1e-6 and min(xs(right)) >= max(xs(*inside)) - 0.15     # the slant leans a little over
    assert box.up >= max(-y for y in ys(*inside))


def test_a_matrix_is_centred_on_the_axis_and_its_columns_do_not_overlap():
    box = one(MATRIX)
    cells = box.marks[1:-1]
    assert len(cells) == 4
    low, high = min(ys(*cells)), max(ys(*cells))
    assert abs((low + high) / 2 + 0.5) < 0.3
    left, right = cells[0::2], cells[1::2]                  # 1, 3 and 2, 4
    assert max(xs(*left)) < min(xs(*right))
    assert max(ys(cells[0])) < min(ys(cells[2])) and max(ys(cells[1])) < min(ys(cells[3]))


def test_limits_stand_above_and_below_in_a_display_and_beside_inline():
    sign, under, over = one(r"\sum_{a}^{b}", True).marks
    assert max(ys(over)) <= min(ys(sign)) and min(ys(under)) >= max(ys(sign))
    assert min(xs(over)) < max(xs(sign)) and min(xs(under)) < max(xs(sign))      # in the middle of it, not beside
    sign, over, under = one(r"\sum_{a}^{b}", False).marks
    assert min(xs(under)) >= max(xs(sign)) - 0.05 and min(xs(over)) >= max(xs(sign)) - 0.05
    assert min(ys(over)) < min(ys(under)) and one(r"\sum_{a}^{b}", True).up > one(r"\sum_{a}^{b}", False).up
    lim = one(r"\lim_{x\to 0}", False).marks
    assert len(lim) == 6 and min(ys(*lim[3:])) > min(ys(*lim[:3]))       # what it tends to is below the word
    assert max(ys(*lim[:3])) <= min(ys(*lim[3:])) + 0.7


def test_an_integral_keeps_its_limits_aside_even_in_a_display():
    sign, over, under = one(r"\int_{a}^{b}", True).marks
    assert min(xs(over)) >= max(xs(sign)) - 0.3 and min(xs(under)) >= max(xs(sign)) - 0.3


def test_scripts_are_smaller_and_shifted():
    base, script = one("2^{2}", False).marks
    height = lambda m: max(ys(m)) - min(ys(m))
    assert height(script) == pytest.approx(0.62 * height(base), rel=0.1)
    assert max(ys(script)) < max(ys(base)) and min(xs(script)) > max(xs(base)) - 0.2


def test_an_arrow_is_as_long_as_its_label():
    short, long = one(r"\xrightarrow{f}"), one(r"\xrightarrow{fffffff}")
    assert long.width > short.width + 1
    shaft = long.marks[0][0]
    label = long.marks[2:]                  # after the shaft and the head
    assert len(shaft) == 2 and len(label) == 7 and shaft[1][0] - shaft[0][0] >= max(xs(*label)) - min(xs(*label))
    assert max(ys(*label)) < shaft[0][1]


def test_a_long_formula_is_cut_after_relations_and_operations_and_each_piece_fits():
    source = " + ".join(f"a_{{{n}}}" for n in range(1, 25)) + " = b"
    boxes = pieces(source, False, 40.0)
    assert len(boxes) > 8 and all(b.width <= 40.0 + 1e-6 for b in boxes)
    assert sum(len(b.marks) for b in boxes) == sum(len(b.marks) for b in pieces(source, False))     # nothing is lost by cutting


def test_what_cannot_be_cut_is_made_smaller():
    wide = r"\begin{pmatrix}" + "&".join(["1000000"] * 8) + r"\end{pmatrix}"
    [box] = pieces(wide, True, 25.0)
    assert 20 < box.width <= 25.0 + 1e-6
    assert min(xs(*box.marks)) >= -1e-6


def test_what_is_far_too_wide_is_still_made_to_fit():
    wide = r"\begin{pmatrix}" + "&".join(["1000000"] * 12) + r"\end{pmatrix}"
    [box] = pieces(wide, True, 25.0)
    assert box.width <= 25.0 + 1e-6


@pytest.mark.parametrize("sheet", sorted(SHEETS))
def test_a_long_formula_stays_on_the_sheet(sheet):
    spec = SHEETS[sheet]
    terms = " + ".join(f"\\frac{{a_{{{n}}}}}{{b^{{{n}}}}}" for n in range(1, 31))
    wide = r"\begin{pmatrix}" + "&".join(["12345678"] * 14) + r"\end{pmatrix}"
    for text in (f"$${terms} = x$$", f"перед ${terms} = x$ после", f"$${wide}$$", f"$$\\sqrt{{{terms}}}$$"):
        for jitter in (0.0, 2.0):
            r = note(text, sheet, HandStyle(jitter=jitter, slant=20))
            assert r.pages
            for page in r.pages:
                assert points(page)
                for x, y in points(page):
                    assert 0 <= x <= spec.width and 0 <= y <= spec.height, (sheet, text[:30])


def test_a_long_formula_is_broken_into_lines_and_does_not_run_past_the_margins():
    terms = " + ".join(f"a_{{{n}}}" for n in range(1, 31))
    r = note(f"$${terms} = b$$")
    xs_ = [x for x, _ in points(r.pages[0])]
    assert min(xs_) > 14 and max(xs_) < 165 - 8 + 2
    rows = {round(max(ys(m)) / 5) for m in r.pages[0].marks}
    assert len(rows) >= 3


# ---- not over the lines around it ------------------------------------------------------------- #
SHEETS_TO_TRY = ["notebook", "notebook-dense", "ruled", "a5", "spiral-a4"]
FORMULAS = [r"\frac{a}{b}", TALL, MATRIX, r"\begin{pmatrix}1\\2\\3\\4\end{pmatrix}", r"\sum_{i=1}^{n}\frac{1}{i}", r"\int_{0}^{1}x^{2}dx",
            r"\lim_{x\to0}\frac{\sin x}{x}", r"x^{x^{x^{x}}}", r"\sqrt{\frac{a}{\sqrt{b}}}", r"\overbrace{a+b+c}^{n}_{k}"]


def y_range(marks):
    return min(ys(*marks)), max(ys(*marks))


@pytest.mark.parametrize("sheet", SHEETS_TO_TRY)
@pytest.mark.parametrize("source", FORMULAS)
def test_a_tall_formula_does_not_touch_the_lines_above_and_below(sheet, source):
    r = note(f"ру ру\n\n$${source}$$\n\nом ом", sheet)
    page = r.pages[0]
    assert len(r.pages) == 1
    above, formula, below = page.marks[:4], page.marks[4:-4], page.marks[-4:]
    assert len(formula) >= 3
    a, f, b = y_range(above), y_range(formula), y_range(below)
    assert a[1] < f[0] + 0.1 and f[1] < b[0], (sheet, source, a, f, b)       # a descender may touch a bracket


@pytest.mark.parametrize("sheet", SHEETS_TO_TRY)
@pytest.mark.parametrize("source", [TALL, MATRIX, r"\sum_{i=1}^{n}\frac{1}{i}"])
def test_a_tall_formula_inside_a_line_does_not_touch_the_lines_around_it(sheet, source):
    r = note(f"ру ру\n\nом ${source}$ ом\n\nом ом", sheet)
    page = r.pages[0]
    above, formula, below = page.marks[:4], page.marks[6:-6], page.marks[-4:]
    assert len(formula) >= 3
    a, f, b = y_range(above), y_range(formula), y_range(below)
    assert a[1] < f[0] + 0.1 and f[1] < b[0], (sheet, source, a, f, b)       # a descender may touch a bracket


@pytest.mark.parametrize("sheet", ["notebook", "ruled", "a5", "notebook-dense"])
def test_a_formula_at_the_bottom_of_a_page_goes_to_the_next_page(sheet):
    spec = SHEETS[sheet]
    pages_of_formula = set()
    for filler in range(1, 60):
        r = note("\n\n".join(["ом"] * filler) + f"\n\n$${MATRIX}$$\n\nконец", sheet)
        for i, page in enumerate(r.pages):
            brackets = [m for m in page.marks if max(ys(m)) - min(ys(m)) > 7]       # no letter is that high
            assert len(brackets) in (0, 2)
            if brackets:
                pages_of_formula.add(i)
                assert max(ys(*brackets)) <= spec.height - spec.bottom + 1.5, (sheet, filler)
                low, high = min(ys(*brackets)), max(ys(*brackets))
                assert len([m for m in page.marks if low <= min(ys(m)) and max(ys(m)) <= high and m not in brackets]) >= 4
    assert {0, 1} <= pages_of_formula, "the page never ran out"


# ---- in a table ---------------------------------------------------------------------------------- #
def is_line(mark):
    return len(mark) == 1 and len(mark[0]) == 2 and (mark[0][0][0] == mark[0][1][0] or mark[0][0][1] == mark[0][1][1])


def long_rules(page):
    """Horizontal lines as long as the table is wide."""
    lines = [m[0] for m in page.marks if is_line(m) and m[0][0][1] == m[0][1][1]]
    widest = max(b[0] - a[0] for a, b in lines)
    return sorted({a[1] for a, b in lines if b[0] - a[0] >= widest - 1e-6})


@pytest.mark.parametrize("sheet", ["notebook", "ruled", "a5"])
@pytest.mark.parametrize("source", [r"\frac{a}{b}", TALL, MATRIX, r"\sum_{i=1}^{n}\frac{1}{i}", r"\sqrt{\frac{a}{\sqrt{b}}}"])
def test_a_row_is_high_enough_for_the_formula_in_it(sheet, source):
    page = note(f"| ом |\n|---|\n| ${source}$ |\n| ом |", sheet).pages[0]
    rules = long_rules(page)
    assert len(rules) == 4
    own = [m for m in page.marks if not (is_line(m) and (m[0][0][0] == m[0][1][0] and max(ys(m)) - min(ys(m)) > 15 or m[0][0][1] in rules))]
    inside = [m for m in own if rules[1] - 1e-6 <= min(ys(m)) and max(ys(m)) <= rules[2] + 1e-6]
    assert len(inside) >= len(one(source, False).marks), (sheet, source)
    assert not [m for m in own if any(min(ys(m)) < r - 0.3 and max(ys(m)) > r + 0.3 for r in rules)], (sheet, source)


def test_a_tall_formula_makes_its_table_row_higher():
    low = long_rules(note("| ом |\n|---|\n| $a$ |", "notebook").pages[0])
    high = long_rules(note(f"| ом |\n|---|\n| ${TALL}$ |", "notebook").pages[0])
    assert high[-1] - high[-2] > low[-1] - low[-2]
