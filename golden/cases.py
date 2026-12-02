"""The cases: what is asked for.  The answers lie in expected/, see README.md."""

from __future__ import annotations

from itertools import product
from typing import Any, Dict, Iterator, List

Case = Dict[str, Any]

# a plotter that does not reach the whole sheet, as most of them
SMALL = {"travel_x": 143, "travel_y": 188}
CALM = {"jitter": 0, "variety": 0}
STORY = ("Съешь же ещё этих мягких французских булок, да выпей чаю. Электрификация железнодорожного транспорта "
         "началась в тысяча девятьсот двадцать шестом году, 2,5 и 10 % — не одно и то же.")
PANGRAMS = ("Съешь ещё этих мягких французских булок, да выпей чаю.\nВ чащах юга жил бы цитрус? Да, но фальшивый экземпляр!\n"
            "The quick brown fox jumps over the lazy dog.\n0123456789 + − = ( ) [ ] { } « » „ “ ” ! ? № % $ € & @ # * / \\ ~ ^ _ | < >\n"
            "αβγδεζηθικλμνξοπρστυφχψω ΓΔΘΛΞΠΣΦΨΩ ≤ ≥ ≠ ≈ ∞ ∫ ∑ √ → ⇒ ↔ ∈ ∉ ⊂ ∪ ∩ ∀ ∃ ∅ ° ± × ÷")


def note(name: str, text: str, **more: Any) -> Case:
    return {"id": name, "source": {"text": text, "format": more.pop("format", "markdown")}, **more}


def file(name: str, source: str, **more: Any) -> Case:
    return {"id": name, "source": {"file": source}, **more}


def every() -> List[Case]:
    groups = {"plain": plain, "markdown": markdown, "style": style, "sheet": sheet, "font": font, "formula": formula, "table": table,
              "picture": picture, "qr": qr, "graph": graph, "photo": photo, "drawing": drawing, "document": document,
              "machine": machine, "rest": rest, "refused": refused, "check": check, "typeface": typeface, "parts": parts}
    out = []
    for group, make in groups.items():
        for case in make():
            out.append({**case, "id": f"{group}/{case['id']}"})
    ids = [c["id"] for c in out]
    assert len(set(ids)) == len(ids), sorted(i for i in ids if ids.count(i) > 1)
    return out


# ---- text ------------------------------------------------------------------------------------- #
def plain() -> Iterator[Case]:
    for name, text in (("letter", "Здравствуй, мир!"), ("lines", "первая\nвторая\n\nчетвёртая"), ("aligned", "-> по центру <-\n-> справа ->\nслева"),
                       ("pages", "одна\fдве\fтри"), ("table", "| a | b |\n|---|---|\n| 1 | 2 |"), ("not-markdown", "# не заголовок\n**не жирный** $x^2$"),
                       ("long-word", "Превысокомногорассмотрительствующий " * 3), ("no-spaces", "я" * 140), ("missing", "漢字 и смайл 🙂 и ещё ᚠ"),
                       ("long", "\n".join([STORY] * 9)), ("spaces", "   отступ   и    пробелы\t табуляция   "), ("dots", "...!!!???;;;:::,,,"), ("pangrams", PANGRAMS)):
        yield note(name, text, format="plain")
    yield note("ukrainian", "Їжак і ґава з'їли щось євтєшне", format="plain")
    yield note("latin", "Größe, naïve café, Ångström, señor, œuvre, ß", format="plain")


def markdown() -> Iterator[Case]:
    for name, text in (
            ("headings", "# Первый\n## Второй\n### Третий\n#### Четвёртый\n##### Пятый\n###### Шестой\nтекст"),
            ("heading-long", "# Очень длинный заголовок, который не помещается на одну строку тетради и переносится"),
            ("paragraphs", "Первый абзац\nпродолжается.\n\nВторой абзац.\n\nТретий."),
            ("hard-breaks", "строка  \nдругая\\\nтретья"),
            ("bold", "обычный **жирный** обычный __тоже жирный__"),
            ("italic", "обычный *курсив* и _тоже курсив_ snake_case_name"),
            ("both", "***и то и другое*** и ___ещё раз___"),
            ("strike", "~~зачёркнуто~~ и **~~всё вместе~~**"),
            ("bold-across-lines", "слово **" + STORY[:120] + "** слово"),
            ("italic-across-lines", "слово *" + STORY[:120] + "* слово"),
            ("code", "строка с `x = 1` и ``a`b``\n\n```\ndef f(x):\n    return x ** 2\n```"),
            ("escapes", "\\*не курсив\\* \\# \\[ \\] \\$5 \\\\ \\`"),
            ("links", "[текст](https://example.org \"имя\") <https://example.org/a> ![рисунок](https://example.org/a.png)"),
            ("bullets", "- один\n- два\n  - два с половиной\n    - глубже\n      - ещё глубже\n- три"),
            ("numbers", "1. один\n2. два\n   1) вложенный\n   2) второй\n10. десять\n100. сто"),
            ("list-long", "- " + STORY + "\n- " + STORY),
            ("list-continued", "- пункт\n  продолжение пункта\n- другой"),
            ("list-loose", "- один\n\n- два\n\n- три\n\nабзац"),
            ("tasks", "- [ ] надо\n- [x] сделано\n- [Х] по-русски\n  - [ ] вложенное"),
            ("quote", "> " + STORY + "\n>> вложенная\n\nпосле"),
            ("rules", "до\n\n---\n\nмежду\n\n***\n\n___\n\nпосле"),
            ("aligned", "-> по **центру** <-\n-> справа $x^2$ ->"),
            ("page-breaks", "первая\n\n\\newpage\n\nвторая\n\n<!-- pagebreak -->\n\nтретья"),
            ("blank", "до\n\n&nbsp;\n\n&nbsp;\n\nпосле"),
            ("money", "это 5$ и 10$, а $x$ — формула, $5 нет"),
            ("sub-sup", "H$_2$O и x$^2$, 10$^{-3}$, $v_0$"),
            ("inline-math", "Если $a^2 + b^2 = c^2$, то $c = \\sqrt{a^2 + b^2}$, и всё."),
            ("display-math", "до\n\n$$E = mc^2$$\n\nпосле\n\n$$\n\\frac{a}{b}\n= c\n$$"),
            ("everything", "# Лекция 5\n\n" + STORY + "\n\n## Вывод\n\n1. раз\n2. два\n\n> цитата\n\n$$\\int_0^1 x\\,dx = \\frac12$$\n\n| a | b |\n|---|--:|\n| 1 | 2,5 |\n\n- [x] *готово*"),
            ("three-pages", "\n\n".join(f"## Глава {n}\n\n{STORY}" for n in range(1, 9))),
            ("hyphens", "электрификация " * 12), ("abbreviations", "США СССР МГТУ " * 8), ("dash", "слово — слово – слово - слово-слово " * 4),
            ("empty-lines-only", "\n\n\nтекст\n\n\n\n"), ("tabs", "\tтекст\n\t- пункт"), ("unclosed", "**не закрыто и *тоже и `код и ~~вот и $x"),
            ("nested-marks", "**жирный с *курсивом* внутри** и *курсив с **жирным***"), ("numbers-decimal", "Ток 0,5 А, 1 234,56 руб., 3.14, −2, 10⁻³, x₁²")):
        yield note(name, text)


# ---- how it is written ---------------------------------------------------------------------------- #
def style() -> Iterator[Case]:
    for key, values in (("x_height", (0.8, 1.6, 2.2, 3.5, 6)), ("letter_gap", (-0.2, 0, 0.6, 1.5)), ("word_gap", (0.5, 1, 3, 5)), ("slant", (-20, 0, 15, 40)),
                        ("indent", (0, 5, 30)), ("jitter", (0, 0.2, 1, 2)), ("variety", (0, 0.4, 1.5, 2)), ("seed", (0, 2, 77, 123456789)),
                        ("joined", (True,)), ("hyphenate", (False,))):
        for value in values:
            yield note(f"{key}-{value}".lower(), STORY, style={key: value})
    for joined, variety in product((False, True), (0, 1)):
        yield note(f"calm-joined-{joined}-variety-{variety}".lower(), STORY, style={"jitter": 0, "joined": joined, "variety": variety})
    yield note("joined-lively", STORY, style={"joined": True, "jitter": 1.5, "variety": 1.5, "seed": 9})
    yield note("joined-formula", "слово $\\frac{a+b}{c}$ и **слово** дальше", style={"joined": True})
    yield note("large-on-dense", "крупно на частых строках " * 4, sheet="notebook-dense", style={"x_height": 4})


def sheet() -> Iterator[Case]:
    text = "# Тема\n\n" + STORY + "\n\n- пункт\n\n$$\\frac{a}{b}$$\n\n" + STORY
    for name in ("notebook", "notebook-dense", "spiral-a5", "spiral-a4", "ruled", "a4", "a5"):
        yield note(name, text, sheet=name)
        yield note(f"{name}-small-plotter", text * 3, sheet=name, profile=SMALL)
    for name, values in (("line-step-7", {"line_step": 7}), ("line-step-20", {"line_step": 20}), ("margins", {"left": 40, "right": 30, "top": 50, "bottom": 60}),
                         ("no-margins", {"left": 0, "right": 0, "top": 0, "bottom": 0}), ("grid-offset", {"grid_x": 2.5, "grid_y": 3}), ("skip-3", {"skip": 3}),
                         ("skip-50", {"skip": 50}), ("mirror", {"mirror": True, "left": 35, "right": 5}), ("from-zero", {"from_zero": True}), ("blank", {"cell": 0}),
                         ("small", {"width": 60, "height": 70, "left": 5, "right": 5}), ("large", {"width": 290, "height": 290}), ("cell-8", {"cell": 8, "line_step": 8})):
        yield note(name, text if name != "mirror" else text * 4, overrides=values)
    yield note("from-zero-small-plotter", text, overrides={"from_zero": True}, profile=SMALL)


def font() -> Iterator[Case]:
    for name in ("caveat", "klee", "neucha", "pangolin", "playpen", "propis", "shantell", "technical", "vibes", "yomogi"):
        yield note(name, PANGRAMS, format="plain", font=name)
        yield note(f"{name}-note", "# Тема\n\n" + STORY + "\n\n$$x = \\frac{-b \\pm \\sqrt{b^2 - 4ac}}{2a}$$", font=name, style=CALM)
        yield note(f"{name}-joined", STORY[:110], font=name, style={"joined": True, "seed": 3})


# ---- formulas, tables ------------------------------------------------------------------------------- #
FORMULAS = [
    r"\frac{a+b}{2}", r"\frac{\frac{1}{x}}{y}", r"\dfrac{1}{2}+\tfrac{1}{2}", r"\cfrac{1}{1+\cfrac{1}{x}}", r"x_{i}^{2}", r"x^{y^{z}}", r"a_{b_{c}}", r"\sqrt{x}",
    r"\sqrt[3]{x+1}", r"\sqrt{\frac{a}{\sqrt{b}}}", r"\sum_{i=1}^{n} i", r"\prod_{k=1}^{n} k", r"\int_0^1 f(x)\,dx", r"\iint_D f + \iiint g", r"\oint f",
    r"\int\limits_0^1 x", r"\sum\nolimits_i a_i", r"\bigcup_i A_i \bigcap_j B_j", r"\lim_{x\to 0} \frac{\sin x}{x}", r"\max_{x} f + \min_y g",
    r"\begin{pmatrix}1&2\\3&4\end{pmatrix}", r"\begin{bmatrix}a&b\\c&d\end{bmatrix}", r"\begin{vmatrix}a&b\\c&d\end{vmatrix}", r"\begin{Vmatrix}a&b\\c&d\end{Vmatrix}",
    r"\begin{Bmatrix}a\\b\end{Bmatrix}", r"\begin{matrix}a&b\\c&d\end{matrix}", r"\begin{pmatrix}\frac12&0&\cdots\\\vdots&\ddots&0\\0&0&1\end{pmatrix}",
    r"\begin{cases}x&x>0\\-x&x\le 0\end{cases}", r"\begin{aligned}a&=b\\c&=d+e\end{aligned}", r"\begin{array}{lr}a&bbb\\ccc&d\end{array}", r"\begin{gathered}a\\bb\end{gathered}",
    r"\vec{v}+\hat{x}+\bar{x}+\dot{x}+\ddot{x}+\tilde{x}", r"\overline{AB}+\underline{x}", r"\overrightarrow{AB}", r"\overbrace{a+b}^{n}+\underbrace{c+d}_{m}",
    r"A\xrightarrow{f}B", r"A\xrightarrow[g]{f}B", r"A\xleftarrow{f}B\xRightarrow{t}C", r"2H_2+O_2\xrightleftarrows[p]{t}2H_2O", r"\left\{ x \right.", r"\left\langle x \right\rangle",
    r"\left\lfloor \frac{x}{2} \right\rfloor+\left\lceil x \right\rceil", r"\left( \frac{a}{b} \right]", r"\left| \frac{x}{y} \right|", r"\left( \frac{a}{b} \middle| c \right)", r"[0,1) \cup (2,5]",
    r"f'(x)+g''(x)", "2,5+f(2, 5)", r"90^\circ", r"\text{если }x>0", r"\operatorname{rg} A", r"a \not= b \not\in C", r"\binom{n}{k}", r"\boxed{x=1}", r"\cancel{x}",
    r"\alpha+\beta+\Gamma+\Omega", r"\sin x + \cos^2 y + \tan z + \ln w", r"\overset{a}{=}\underset{b}{=}", r"x \in A \cup B \subset \mathbb{R}", r"a \leq b \neq c \approx d \equiv e",
    r"\forall x\, \exists y : x \perp y", r"a \cdot b \times c \div d \pm e", r"100\%", r"a\,b\;c\quad d\qquad e\!f", r"e^{-\frac{x^{2}}{2}}", r"x_1, x_2, \ldots, x_n",
    r"\nabla \cdot \vec{E} = \frac{\rho}{\varepsilon_0}", r"\frac{\partial^2 u}{\partial t^2} = c^2 \Delta u", r"\hbar\omega = \ell", r"a \to b \Rightarrow c \Leftrightarrow d",
    r"\begin{align}a&=b&c&=d\\e&=f&g&=h\end{align}", r"\substack{a}", r"\foo{x}+1", r"\frac{1", r"}{", r"^2_3", r"x^{", r"\begin{weird}a\end{weird}", r"\left(", r"\sqrt",
    r"{}^{14}_{6}C", r"|x|+\|v\|", r"\tag{1} x", r"\mathbf{F}=m\mathbf{a}", r"скорость = \frac{путь}{время}"]
LONG = r"f(x) = a_0 + a_1 x + a_2 x^2 + a_3 x^3 + a_4 x^4 + a_5 x^5 + a_6 x^6 + a_7 x^7 + a_8 x^8 + a_9 x^9"


def formula() -> Iterator[Case]:
    for n, source in enumerate(FORMULAS, 1):
        yield note(f"{n:03d}", f"текст ${source}$ и ещё\n\n$${source}$$")
    yield note("long-display", f"$${LONG}$$")
    yield note("long-inline", f"Ряд ${LONG}$ сходится.")
    yield note("sized", "текст\n\n" + r"$$\frac{a}{b}=\sqrt{x}$${size=200}" + "\n\nпосле\n\n" + r"$$x^2+y^2$${size=50}" + "\n\nконец")
    yield note("sized-largest", r"$$\frac{a}{b}$${size=900}" + "\n\nпосле")
    yield note("in-places", "# Заголовок $x^2$\n\n- пункт $\\frac{a}{b}$\n\n> цитата $\\sqrt{x}$\n\n| $\\alpha$ | b |\n|---|---|\n| $\\frac{1}{2}$ | $x_1$ |\n\n**жирная $x$** ~~$y$~~")
    yield note("tall-on-dense", r"высокая $\frac{\frac{a}{b}}{\frac{c}{d}}$ в строке " * 3, sheet="notebook-dense")
    yield note("tall-on-notebook", r"высокая $\frac{\frac{a}{b}}{\frac{c}{d}}$ в строке " * 3)
    yield note("many", "\n\n".join(f"$${s}$$" for s in FORMULAS[:24]), sheet="a4")
    yield note("calm", "\n\n".join(f"$${s}$$" for s in FORMULAS[24:48]), style=CALM)


TABLE = "| Опыт | Ток, А | Примечание |\n|:----:|------:|------------|\n| 1 | 0,5 | первый |\n| 2 | 1,25 | второй, с длинным текстом в ячейке |"


def table() -> Iterator[Case]:
    for name, text in (
            ("simple", "| a | b |\n|---|---|\n| 1 | 2 |"), ("aligned", TABLE), ("between-text", "до\n\n" + TABLE + "\n\nпосле"),
            ("widths", "<!-- table: 20 * 35 -->\n" + TABLE), ("no-header", "<!-- table: noheader -->\n| № | квадрат |\n|---|---:|\n" + "\n".join(f"| {n} | {n * n} |" for n in range(1, 41))),
            ("merged", "<!-- table: 20 * 35 noheader -->\n| a | b | c |\n|---|:-:|--:|\n| one<br>two | << | x\\|y |\n| ^^ | << | 5 |"),
            ("merged-down", "| a | b |\n|---|---|\n| одно | 1 |\n| ^^ | 2 |\n| ^^ | 3 |"), ("merged-wrong", "| a | b | c |\n|---|---|---|\n| x | << | y |\n| ^^ | z | w |"),
            ("short-rows", "| a | **b** | c |\n|---|---|---|\n| 1 |\n|  | 2 |"), ("marks", "| **ж** | *к* | ~~з~~ | `код` |\n|---|---|---|---|\n| $x^2$ | $\\frac{a}{b}$ | H$_2$O | — |"),
            ("one-column", "| слово |\n|---|\n| раз |\n| два |"), ("wide", "|" + "|".join(f" столбец {n} " for n in range(9)) + "|\n|" + "---|" * 9 + "\n|" + "|".join(f" {n} " for n in range(9)) + "|"),
            ("too-wide-words", "|" + " Достопримечательность |" * 5 + "\n|" + "---|" * 5 + "\n|" + " 1234567890 |" * 5),
            ("long", "| № | квадрат |\n|---|---:|\n" + "\n".join(f"| {n} | {n * n} |" for n in range(1, 41))),
            ("long-cell", "| a | b |\n|---|---|\n| " + STORY * 4 + " | 1 |"), ("taller-than-sheet", "| a |\n|---|\n| " + STORY * 14 + " |"),
            ("center", "<!-- table: 20 30 center -->\n| a | b |\n|---|---|\n| 1 | 2 |"), ("right", "<!-- table: right noheader -->\n" + TABLE),
            ("center-long", "<!-- table: 20 30 center -->\n| № | квадрат |\n|---|---:|\n" + "\n".join(f"| {n} | {n * n} |" for n in range(1, 41))),
            ("two", TABLE + "\n\n" + TABLE), ("empty-cells", "| | |\n|---|---|\n| | |\n| | x |"), ("widths-too-large", "<!-- table: 200 200 200 -->\n" + TABLE)):
        yield note(name, text)
    for name in ("notebook-dense", "a4", "spiral-a5", "ruled"):
        yield note(f"on-{name}", TABLE + "\n\nтекст\n\n" + TABLE, sheet=name)
    yield note("calm", TABLE, style=CALM)
    yield note("from-zero", TABLE, overrides={"from_zero": True}, profile=SMALL)
    yield note("large-letters", TABLE, style={"x_height": 4})


# ---- pictures, codes, graphs -------------------------------------------------------------------------- #
def picture() -> Iterator[Case]:
    for name, line in (("photo", "![](face.png)"), ("caption", "![Подпись к рисунку](face.png){width=50}"), ("left", "![](lined.png){width=60 align=left}"),
                       ("right", "![](lined.png){width=60 align=right}"), ("waves", "![](face.png){width=60 mode=waves}"), ("hatch", "![](face.png){width=40 mode=hatch detail=coarse}"),
                       ("dark", "![](face.png){width=40 mode=hatch dark=30}"), ("turned", "![](lined.png){width=50 rotate=90}"), ("drawing-dxf", "![](plate.dxf){width=80}"),
                       ("drawing-svg", "![](shapes.svg){width=70}"), ("drawing-thin", "![](shapes.svg){width=70 thick=false}"), ("too-wide", "![](wide.png){width=500}"),
                       ("tall", "![](face.png){width=140 mode=contours}"), ("missing-file", "до\n\n![нет](nothing.png)\n\nпосле"), ("bad-options", "![](face.png){width=-3 mode=oil dark=900}"),
                       ("small", "![](tiny.png)"), ("gif", "![](face.gif){width=30 mode=contours}")):
        yield note(name, "Текст до.\n\n" + line + "\n\nТекст после." if "\n" not in line else line)
    yield note("two-pages", "\n\n".join([STORY] * 5) + "\n\n![](lined.png){width=100}\n\nконец")
    yield note("several", "![а](lined.png){width=40}\n\n![б](handwriting.png){width=40}\n\n![в](paths.svg){width=40}")


def qr() -> Iterator[Case]:
    for name, text in (("number", "01234567"), ("letters", "HELLO WORLD"), ("address", "https://example.org"), ("russian", "Привет, мир!"), ("lines", "line one\nline two"),
                       ("emoji", "emoji 🙂"), ("long", "y = sin(x) " * 12), ("width", "https://example.org\nwidth = 45"), ("level-h", "level = H\nhttps://example.org"),
                       ("level-l", "level = L\nСъешь ещё этих мягких французских булок"), ("width-mm", "width = 25,5 мм\n1"), ("figures", "8" * 150)):
        yield note(name, f"код:\n\n```qr\n{text}\n```\n\nпосле")
    yield note("russian-word", "```qr-код\nтекст\n```")
    for name, text in (("left", "align = left\nhttps://example.org"), ("right", "https://example.org\nwidth = 40\nalign = right"),
                       ("setting-inside", "https://a.b\nwidth = 9\nhttps://c.d"), ("align-of-content", "https://a.b\nalign = somewhere")):
        yield note(name, f"до\n\n```qr\n{text}\n```\n\nпосле")
    for name, text in (("empty", ""), ("too-small", "width = 12\n" + "x" * 200), ("bad-setting", "level = Z\nx"), ("too-long", "x" * 3000)):
        yield note(f"problem-{name}", f"до\n\n```qr\n{text}\n```\n\nпосле")


GRAPHS = {
    "line": "y = 2x - 1", "parabola": "y = x^2/4 - 1", "sine": "y = sin(x)\nx: -2pi..2pi", "several": "y = sin x\ny = cos x\ny = x/3\nf(x) = 1", "named": "f(x) = x^2\ng(x) = x^3",
    "pole": "y = 1/x", "tangent": "y = tg x\nx: -pi..pi\ny: -4..4", "root": "y = sqrt(x+2)", "odd-root": "y = root(3; x)", "logarithm": "y = ln x\ny = lg x\ny = log2(x)",
    "exponent": "y = e^(-x^2)", "absolute": "y = ||x|-2|", "steps": "y = floor(x)\nx: -3..3", "sign": "y = sign(x)", "saw": "y = frac(x)\nx: 0..4",
    "fast": "y = sin(20x)\nx: -2..2", "wild": "y = sin(1/x)\nx: -1..1", "vertical": "x = 2\ny = x", "circle": "x = cos(t), y = sin(t)\nequal = yes",
    "lissajous": "x = sin(3t), y = sin(2t)", "spiral": "x = t*cos(t), y = t*sin(t)\nt: 0..6pi\nequal = yes", "points": "(1; 2) (3; 4,5) (-2; 1)", "broken-line": "line (0; 0) (2; 1) (3; 4) (5; 2)",
    "points-and-curve": "y = x^2\n(1; 1) (2; 4) (-1; 1)", "ranges": "y = x^2\nx: -3..3\ny: -2..8", "far-range": "y = x\nx: 1000..2000", "tiny-range": "y = x\nx: 0.001..0.002",
    "negative-range": "y = x^2\nx: -10..-5", "thirds-of-pi": "y = cos(x)\nx: -pi/2..3pi/2", "size": "y = x^2\nwidth = 60\nheight = 40", "size-wide": "y = sin x\nwidth = 130\nheight = 30",
    "grid": "y = x^2 - 2\ngrid = yes", "grid-equal": "y = x\ngrid = yes\nequal = yes\nx: -4..4\ny: -3..3", "decimal-comma": "y = 0,5x + 1,5", "decimal-point": "y = 0.5x + 1.5\nx: -2.5..2.5",
    "russian-names": "y = arctg x\ny = sh x\nx: -3..3", "russian-keyboard": "у = х^2", "constant": "y = 3", "zero": "y = 0", "degree-signs": "y = x² + x⁻¹", "powers": "y = 2^x\ny = x^(1/3)",
    "max-min": "y = max(x; -x)\ny = min(x; 1)", "dotted-styles": "y = x\ny = x+1\ny = x+2\ny = x+3\ny = x+4", "long-label": "y = sin(x)cos(x) + sin(2x)cos(2x) + x/10", "nothing-left": "y = sqrt(x-3)\nx: 0..10",
    "jump": "y = x/|x|", "large-values": "y = 1000000x", "small-values": "y = x/1000000", "cot": "y = ctg x\nx: 0..2pi", "hyperbola": "y = (x+1)/(x-1)",
    "power-of-power": "y = 2^-x^2\ny = 2^(x/2)^2 - 1\nx: -2..2"}


def graph() -> Iterator[Case]:
    for name, text in GRAPHS.items():
        yield note(name, f"```graph\n{text}\n```")
    yield note("in-text", f"До графика.\n\n```график\n{GRAPHS['sine']}\n```\n\n" + STORY)
    yield note("right", f"```graph\n{GRAPHS['parabola']}\nwidth = 60\nalign = right\n```")
    yield note("english-text", "Before.\n\n```graph\ny = x/2\n```\n\nAfter.")
    yield note("another-font", f"```graph\n{GRAPHS['several']}\n```", font="neucha")
    yield note("small-sheet", f"```graph\n{GRAPHS['parabola']}\n```", overrides={"width": 70, "height": 70, "left": 5, "right": 5})
    for name, text in (("empty", ""), ("name", "y = foo(x)"), ("bracket", "y = (x"), ("end", "y = x+"), ("range", "y = x\nx: 5..1"), ("point", "(1; 2; 3)"), ("setting", "y = x\ncolour = red"),
                       ("setting-value", "y = x\nwidth = wide"), ("unknown", "просто слова"), ("nothing", "y = x\nx: 0..1\ny: 5..6"), ("dense", "\n".join(f"y = sin({300 + k}x)" for k in range(16)))):
        yield note(f"problem-{name}", f"до\n\n```graph\n{text}\n```\n\nпосле")


# ---- photos -------------------------------------------------------------------------------------------- #
def photo() -> Iterator[Case]:
    def ask(name: str, source: str, **values: Any) -> Case:
        return file(name, source, photo=values)
    for mode in ("auto", "lines", "contours", "pen", "waves", "hatch", "shade"):
        yield ask(f"face-{mode}", "face.png", mode=mode, size=40)
        yield ask(f"landscape-{mode}", "landscape.png", mode=mode, size=40)
        yield ask(f"lined-{mode}", "lined.png", mode=mode, size=40)
        for dark in (-30, 30):
            yield ask(f"face-{mode}-dark{dark}", "face.png", mode=mode, size=30, dark=dark)
    for mode, detail in product(("lines", "contours", "pen", "waves", "hatch", "shade"), ("coarse", "fine")):
        yield ask(f"face-{mode}-{detail}", "face.png", mode=mode, size=30, detail=detail)
    for turn in (90, 180, 270):
        yield ask(f"turned-{turn}", "landscape.png", mode="waves", size=30, rotate=turn)
    for fit in ("whole", "fill", "stretch"):
        yield ask(f"fit-{fit}", "landscape.png", mode="hatch", size=35, fit=fit)
        yield ask(f"fit-{fit}-lines", "lined.png", mode="lines", size=35, fit=fit)
    for source in ("colours.png", "see-through.png", "sideways.jpg", "colours.jpg", "face.gif", "face.bmp", "face.tif", "face.webp", "gradient.png", "tiny.png", "wide.png", "handwriting.png", "deep.png"):
        yield ask(f"file-{source.replace('.', '-')}", source, size=80 if source == "wide.png" else 30)
    yield ask("gradient-shade", "gradient.png", mode="shade", size=40)
    yield ask("gradient-waves", "gradient.png", mode="waves", size=40)
    yield ask("gradient-hatch", "gradient.png", mode="hatch", size=40)
    yield ask("flat-waves", "flat.png", mode="waves", size=25)
    yield ask("flat-pen", "flat.png", mode="pen", size=25)
    yield file("from-zero", "face.png", photo={"mode": "waves", "size": 30}, overrides={"from_zero": True}, profile=SMALL)
    yield file("whole-sheet", "face.png", photo={"mode": "contours"}, sheet="a5")
    for mode in ("lines", "pen", "contours", "hatch", "waves", "shade"):
        yield ask(f"white-{mode}", "white.png", mode=mode, size=25)


# ---- drawings --------------------------------------------------------------------------------------------- #
def drawing() -> Iterator[Case]:
    for source in ("plate.dxf", "curves.dxf", "line-types.dxf", "lettering.dxf", "inch.dxf", "plain-r12.dxf", "shapes.svg", "paths.svg", "text.svg", "use.svg", "inch.svg", "pixels.svg", "part.pdf",
                   "areas.dxf", "blocks.dxf", "texts.dxf", "style.svg", "symbol.svg"):
        stem = source.replace(".", "-")
        yield file(stem, source, drawing={})
        yield file(f"{stem}-thin", source, drawing={"thick": False})
        yield file(f"{stem}-turned", source, drawing={"rotate": 90})
        yield file(f"{stem}-half", source, drawing={"scale": 0.5})
    for turn in (180, 270):
        yield file(f"plate-{turn}", "plate.dxf", drawing={"rotate": turn})
    for scale in (0.1, 0.25, 1):
        yield file(f"plate-scale-{scale}", "plate.dxf", drawing={"scale": scale})
    for source in ("metres.dxf", "areas-r2018.dxf", "turned.pdf"):
        yield file(source.replace(".", "-"), source, drawing={})
    yield file("plate-too-large", "plate.dxf", drawing={"scale": 5})
    yield file("chosen-letters", "lettering.dxf", drawing={"lettering": "chosen"}, font="neucha")
    yield file("from-zero", "plate.dxf", drawing={}, overrides={"from_zero": True}, profile=SMALL)
    yield file("on-a4", "plate.dxf", drawing={}, sheet="a4")
    yield file("pdf-with-text", "pages.pdf", drawing={}, pages="2")


# ---- documents ----------------------------------------------------------------------------------------------- #
def document() -> Iterator[Case]:
    for source in ("letter.txt", "letter-1251.txt", "letter-utf16.txt", "letter-bom.txt", "pages.txt", "note.md", "note-crlf.md", "text.docx", "formulas.docx", "tables.docx", "pictures.docx", "boxes.docx", "rare-formulas.docx", "old.docx", "dates.xlsx",
                   "prices.xlsx", "book.xlsx", "table.ods", "table-1251.csv", "table.csv", "table.tsv", "text.pdf", "pages.pdf", "table.pdf", "cyrillic.pdf", "picture.pdf"):
        yield file(source.replace(".", "-"), source)
    yield file("pdf-page-2", "pages.pdf", pages="2")
    yield file("pdf-pages-1-3", "pages.pdf", pages="1,3")
    yield file("pdf-no-page-9", "pages.pdf", pages="9")
    yield file("book-sheet-2", "book.xlsx", pages="2")
    yield file("book-no-sheet-9", "book.xlsx", pages="9")
    yield file("word-without-pictures", "pictures.docx", draw_pictures=False)
    yield file("pdf-without-pictures", "picture.pdf", draw_pictures=False)
    yield file("traced", "text.pdf", trace=True)
    yield file("traced-pages", "pages.pdf", trace=True, pages="2-3")
    yield file("traced-cyrillic", "cyrillic.pdf", trace=True)
    yield file("word-a4", "text.docx", sheet="a4")


# ---- the plotter ------------------------------------------------------------------------------------------------ #
def machine() -> Iterator[Case]:
    text = "# Угол\n\nНаписано к краю листа, чтобы было видно, где верх."
    flat = ("right", "left"), ("up", "down")
    for corner in ("top-left", "top-right", "bottom-left", "bottom-right"):
        for x, y in [*product(*flat), *((a, b) for b, a in product(*flat))]:
            yield note(f"{corner}-x-{x}-y-{y}", text, profile={"axes": {"corner": corner, "x_dir": x, "y_dir": y}})
            if (x, y) in (("right", "down"), ("down", "left")):
                yield note(f"{corner}-x-{x}-y-{y}-small", text + "\n\n" + STORY * 4, profile={**SMALL, "axes": {"corner": corner, "x_dir": x, "y_dir": y}})
    for name, patch in (("pen-z", {"pen": {"z_up": 1.5, "z_down": -0.75}}), ("pen-feed", {"pen": {"z_feed": 1234}}), ("pen-delays", {"pen": {"delay_up": 0.05, "delay_down": 1.25}}),
                        ("pen-no-delays", {"pen": {"delay_up": 0, "delay_down": 0}}), ("pen-spindle", {"pen": {"mechanism": "spindle", "s_up": 5, "s_down": 20}}),
                        ("pen-spindle-reversed", {"pen": {"mechanism": "spindle", "s_up": 25, "s_down": 0}}), ("pen-spindle-no-delays", {"pen": {"mechanism": "spindle", "delay_up": 0, "delay_down": 0}}),
                        ("feeds", {"motion": {"draw_feed": 750, "travel_feed": 3333.3}}), ("rapid", {"motion": {"travel_feed": 5000}}), ("slow", {"motion": {"draw_feed": 1, "travel_feed": 1}}),
                        ("fast", {"motion": {"max_feed": 12000, "draw_feed": 9000, "travel_feed": 12000}}), ("exact", {"motion": {"simplify": 0, "join": 0}}),
                        ("coarse", {"motion": {"simplify": 0.3, "join": 0.6}}), ("slow-motors", {"motion": {"max_accel": 50}}), ("small-travel", {"travel_x": 80, "travel_y": 90}), ("stays", {"go_home": False}),
                        ("stays-spindle", {"go_home": False, "pen": {"mechanism": "spindle", "s_up": 5, "s_down": 20}}),
                        ("stays-spindle-reversed", {"go_home": False, "pen": {"mechanism": "spindle", "s_up": 25, "s_down": 0}})):
        yield note(name, STORY, profile=patch)
    yield file("drawing-spindle", "plate.dxf", drawing={}, profile={"pen": {"mechanism": "spindle", "s_up": 5, "s_down": 20}, "axes": {"corner": "bottom-left", "y_dir": "up"}})
    yield file("drawing-not-ordered", "curves.dxf", drawing={}, optimize=False)
    yield note("text-not-ordered", STORY, optimize=False)


def rest() -> Iterator[Case]:
    """A sheet gone on with: the strokes from the one given on, also with another pen and other axes."""
    for after in (0, 1, 40, 150):
        yield note(f"after-{after}", STORY, rest={"after": after})
    yield note("another-pen", STORY, rest={"after": 60, "profile": {"pen": {"z_down": 3.25, "delay_down": 0.1}, "motion": {"draw_feed": 900}}})
    yield note("other-axes", STORY, rest={"after": 60, "profile": {"axes": {"corner": "bottom-right", "x_dir": "left", "y_dir": "up"}}})
    yield note("stays", STORY, rest={"after": 60, "profile": {"go_home": False}})
    yield file("drawing", "plate.dxf", drawing={}, rest={"after": 25})
    yield file("photo", "face.png", photo={"mode": "hatch", "size": 30}, rest={"after": 90})


# ---- what is refused -------------------------------------------------------------------------------------------------- #
def refused() -> Iterator[Case]:
    for name, values in (("unknown", {"colour": 1}), ("width", {"width": 5}), ("not-a-number", {"width": "wide"}), ("cell", {"cell": 60}), ("line-step", {"line_step": 1}), ("margin", {"left": -1}),
                         ("no-room", {"left": 100, "right": 60}), ("skip", {"skip": 201}), ("no-height", {"top": 150, "bottom": 60})):
        yield note(f"sheet-{name}", "текст", overrides=values)
    for name, values in (("unknown", {"colour": 1}), ("x-height", {"x_height": 0.1}), ("slant", {"slant": 90}), ("jitter", {"jitter": 3}), ("word", {"indent": "far"})):
        yield note(f"style-{name}", "текст", style=values)
    yield note("sheet-name", "текст", sheet="papyrus")
    yield note("font-name", "текст", font="nothing")
    yield note("font-path", "текст", font="../x")
    yield note("format", "текст", format="html")
    yield note("no-reach", "текст", profile={"travel_x": 15, "travel_y": 15})
    for name, patch in (("z", {"pen": {"z_down": 11}}), ("s", {"pen": {"s_down": 26}}), ("same", {"pen": {"z_up": 2.0}}), ("axes", {"axes": {"x_dir": "up"}}), ("corner", {"axes": {"corner": "middle"}}),
                        ("feed", {"motion": {"draw_feed": 6000}}), ("unknown", {"nonsense": 1}), ("word", {"pen": {"z_down": "deep"}})):
        yield note(f"profile-{name}", "текст", profile=patch)
    for name, values in (("mode", {"mode": "oil"}), ("detail", {"detail": "ultra"}), ("dark", {"dark": 80}), ("size", {"size": 5}), ("rotate", {"rotate": 45}), ("fit", {"fit": "tile"}),
                         ("unknown", {"colour": 1}), ("word", {"dark": "very"})):
        yield file(f"photo-{name}", "face.png", photo=values)
    for name, values in (("scale", {"scale": -1}), ("scale-word", {"scale": "big"}), ("rotate", {"rotate": 45}), ("lettering", {"lettering": "comic"})):
        yield file(f"drawing-{name}", "plate.dxf", drawing=values)
    for name, data in (("photo.png", "not a picture"), ("a.dxf", "garbage"), ("a.svg", "<svg"), ("entities.svg", '<!DOCTYPE s [<!ENTITY a "b">]><svg/>'), ("a.pdf", "garbage"), ("a.docx", "garbage"), ("a.xlsx", "garbage"),
                       ("a.ods", "garbage"), ("a.csv", " ;; \n;;"), ("a.xls", "x"), ("a.doc", "x"), ("a.exe", "x"), ("a.heic", "x")):
        yield {"id": f"file-{name.replace('.', '-')}", "source": {"bytes": data, "name": name}}
    yield file("pages", "pages.pdf", pages="3-1")
    yield file("pages-word", "pages.pdf", pages="all")
    yield file("trace-text", "letter.txt", trace=True)
    yield note("empty", "")


HEAD, TAIL = "G21\nG90\nG1Z0F500\n", "\nG1Z0F500\n"
SPINDLE = {"pen": {"mechanism": "spindle", "s_up": 5, "s_down": 20}}


def check() -> Iterator[Case]:
    """Programs for the safety check: nothing it refuses may ever be sent."""
    bodies = {"outside-x": "G0X301Y0", "outside-y": "G0X0Y-0.5", "on-the-edge": "G0X300Y300", "just-outside": "G0X300.03Y0", "z-deep": "G1Z11F500", "rapid-down": "G0X1Y1\nG1Z2F500\nG0X5Y5",
              "xyz": "G0X1Y1Z1", "feed": "G0X1Y1\nG1X2Y2F9000", "feed-zero": "G1X2Y2F0", "relative": "G91\nG0X1Y1", "arc": "G2X1Y1I5J5F100", "g92": "G92X0Y0", "g10": "G10L2P1X0", "g28": "G28", "g53": "G53G0X1Y1",
              "home": "$H", "jog": "$J=G91X10F100", "real-time": "G0X1Y1!", "s": "M3S26", "m30": "M30", "dwell-long": "G4P60", "dwell-none": "G4", "dwell-moves": "G4P1X5", "one-word": "G0X5",
              "twice": "G0X1Y1X2", "long-line": "G0X" + "1" * 120 + "Y0", "no-motion": "X1Y1", "line-number": "N1G0X1Y1", "lower": "g0 x1 y1", "comment": "(go) G0X1Y1 ; there", "spaces": "G0 X 1 Y 1",
              "exponent": "G0X1e1Y1", "no-digit": "G0XY1", "arabic-digits": "G0X٣Y١", "plus": "G0X+1Y+1", "dot": "G0X.5Y5.", "two-motions": "G0G1X1Y1F100", "inch": "G20", "block-delete": "/G0X1Y1", "percent": "%\nG0X1Y1",
              "stroke": "G0X1Y1\nG1Z2F500\nG1X20Y30F900\nX40\nY5\nG1Z0F500", "dot-stroke": "G0X5Y5\nG1Z2F500\nG4P0.2\nG1Z0F500", "pen-up-start": "M3S0\nG0X1Y1\nM5"}
    for name, body in bodies.items():
        yield {"id": name, "gcode": HEAD + body + TAIL}
    for name, gcode in (("empty", ""), ("only-comments", "; a\n(b)\n%\n"), ("no-units", "G0X1Y1"), ("inches", "G20\nG90\nG0X1Y1"), ("pen-unknown", "G21\nG90\nG0X1Y1\nG1Z0F500"),
                        ("ends-down", HEAD + "G0X1Y1\nG1Z2F500\nG1X2Y2F900"), ("modal", "G21\nG90\nG1Z0F500\nX1Y1"), ("no-feed", "G21\nG90\nG1Z0"), ("many-faults", HEAD + "G28\n" * 40 + TAIL)):
        yield {"id": f"whole-{name}", "gcode": gcode}
    head = "G21\nG90\nM3S5\nG0X1Y1\n"
    for name, gcode in (("stroke", head + "M3S20\nG1X2Y2F900\nM3S5"), ("rapid-down", head + "M3S20\nG0X2Y2\nM3S5"), ("ends-down", head + "S20\nG1X2Y2F900"), ("m5", head + "M3S20\nG1X2Y2F900\nM5"), ("no-s", head + "M3")):
        yield {"id": f"spindle-{name}", "gcode": gcode, "profile": SPINDLE}
    yield {"id": "negative-area", "gcode": HEAD + "G0X-10Y10" + TAIL, "profile": {"axes": {"corner": "top-right"}}}


def typeface() -> Iterator[Case]:
    """A TTF of the user's becomes a font of strokes."""
    yield {"id": "sticks", "font_file": "sticks.ttf"}
    yield {"id": "caveat", "font_file": "caveat-letters.ttf"}
    yield {"id": "neucha", "font_file": "neucha-letters.ttf"}
    yield {"id": "some-letters", "font_file": "neucha-letters.ttf", "chars": "абв"}
    yield {"id": "none-of-them", "font_file": "sticks.ttf", "chars": "Я"}
    yield {"id": "not-a-font", "font_file": "letter.txt"}


# ---- single parts, for finding where a difference begins ------------------------------------------------------------------ #
WORDS = ("электрификация железнодорожный подъезд объявление майка район чья-то параллелограмм быстрое ещё яблоко аэропорт США МГТУ мама я он это взгляд вскользь съёмка "
         "programming dictionary straightforward rhythm їжак євро соль-бемоль человеконенавистничество").split()
NUMBERS = [("1234.5", "General"), ("0.1", "General"), ("3", "0.00"), ("1234567.891", "#,##0"), ("-5.5", "#,##0.00"), ("-5.5", "0.0;(0.0)"), ("0", "0;-0;нет"), ("0.256", "0%"), ("0.256", "0.0%"), ("1.5", "0.0##"),
           ("1.23456", "0.0##"), ("5", '0" шт."'), ("7", "000"), ("12", "[$₽-419]#,##0"), ("45000", "dd.mm.yyyy"), ("45000.5", "dd/mm/yy h:mm"), ("0.75", "h:mm:ss"), ("1.5", "[h]:mm"), ("45000", "d mmmm yyyy"),
           ("45000", "mmm.yy"), ("0.0423611", "mm:ss"), ("1e20", "General"), ("abc", "0.00"), ("-0.001", "0.00"), ("2", "@"), ("0.125", "0.00"), ("0.375", "0.00"), ("2.5", "0"), ("3.5", "0"), ("1e-7", "General"), ("NaN", "0.00"), ("Infinity", "General"), ("1e400", "0"), ("1234567890123456789.1234567891", "0.0000000000"),
           ("0.0000001", "0.0000000"), ("1.0E-10", "0.0000000"), ("1e-10", "0.00000000000")]
EXPRESSIONS = ["2x", "3sin(x)", "x(x+1)", "x^2/4 - 1", "-x^2", "2^-x", "2^x^2", "x²", "x⁻¹", "|x-3|", "||x|-3|", "sin²x", "sin^2 x", "sin 2x", "xsinx", "sin x cos x", "tg x", "ctg(x)", "arctg x", "arcctg x", "sh x", "lg x",
               "ln x", "log2(x)", "log_3 x", "log(2; x)", "root(3; x)", "√x", "e^x", "2πx", "пи x", "0,5x", ".5x", "max(x; 1)", "min(x, 1,5)", "х^2", "1/2x", "floor(x)", "round(x)", "frac(x)", "sign(-x)", "1/x", "0/x",
               "9^9^9^9", "x^(1/3)", "coth x", "sec x", "cbrt(x)", "arcsin(x/5)", "", "x+", "(x", "x)", "foo(x)", "2 3", "x2", "1e5", "root(1;2;3)", "x" * 401, "(" * 60 + "x" + ")" * 60]
QR_TEXTS = [("1", "M"), ("01234567", "M"), ("HELLO WORLD", "Q"), ("https://example.org", "M"), ("Привет, мир!", "L"), ("Съешь ещё этих мягких французских булок", "H"), ("8" * 400, "Q"), ("ABC-123 " * 20, "M"),
            ("line one\nline two", "H"), ("emoji 🙂", "Q"), ("x" * 300, "M"), ("こんにちは世界", "M")]
LETTERS_OF_PEN = [0, -0.0, 0.004, -0.004, 0.005, 0.015, 0.025, 0.125, 1.005, 2.675, -2.675, 10, 99.995, 299.999, 300, 1 / 3, -1 / 3, 123.456789]


SEEN = [    # what text recognition found: text, left, top, right, bottom
    [["Закон Ома", 300, 20, 520, 60], ["Ток прямо пропорционален напряжению и обратно пропор-", 60, 100, 900, 130], ["ционален сопротивлению проводника.", 20, 140, 560, 170], ["Опыт показал, что это верно.", 60, 180, 480, 210]],
    [["• первый пункт", 40, 20, 300, 50], ["• второй пункт", 40, 60, 310, 90], ["1. Раз", 40, 100, 160, 130], ["2) Два", 40, 140, 160, 170], ["- три", 40, 180, 140, 210]],
    [["Опыт", 100, 60, 156, 80], ["Ток, А", 400, 60, 484, 80], ["Путь, м", 700, 60, 798, 80], ["1", 100, 100, 114, 120], ["0,5", 400, 100, 442, 120], ["2", 700, 101, 714, 121], ["2", 100, 140, 114, 160], ["0,7", 400, 141, 442, 161],
     ["3", 100, 180, 114, 200], ["0,9", 400, 180, 442, 200], ["6", 700, 180, 714, 200]],
    [["одно", 5, 5, 60, 25]]]


def parts() -> Iterator[Case]:
    for seed in (0, 1, 2, 77, 123456789):
        yield {"id": f"random-{seed}", "part": "random", "seed": seed}       # random.Random of Python
        yield {"id": f"numpy-random-{seed}", "part": "numpy_random", "seed": seed}   # default_rng of numpy
    yield {"id": "hyphens", "part": "hyphens", "words": WORDS}
    yield {"id": "numbers", "part": "numbers", "values": [list(v) for v in NUMBERS]}
    yield {"id": "latex", "part": "latex", "sources": FORMULAS}
    yield {"id": "expressions", "part": "expressions", "sources": EXPRESSIONS, "at": [-4.0, -1.5, -1.0, 0.0, 0.5, 1.7, 3.0, 4.0]}
    yield {"id": "qr", "part": "qr", "texts": [list(v) for v in QR_TEXTS]}
    yield {"id": "pen-words", "part": "pen_words", "values": LETTERS_OF_PEN}
    yield {"id": "strokes", "part": "strokes", "seed": 7, "count": 60, "simplify": 0.5, "join": 2.0}
    yield {"id": "read-text", "part": "read_text", "pages": SEEN}
    yield {"id": "typefaces", "part": "typefaces", "text": "Аг q8Щ"}
