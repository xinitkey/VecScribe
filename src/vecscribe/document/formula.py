"""A formula as a tree, whatever it was written in.

``plain`` gives a line of text that can be searched and counted, ``latex`` the
source the formula is edited as.  How it looks is decided in layout/formula.py.
"""

from __future__ import annotations

import re
from dataclasses import dataclass
from typing import Dict, Iterable, List, Optional, Tuple


class Node:
    """One part of a formula."""


@dataclass(frozen=True)
class Sym(Node):
    """Letters, figures or one sign.  kind: ord, bin, rel, punct, open, close, func, text."""
    text: str
    kind: str = "ord"


@dataclass(frozen=True)
class Row(Node):
    items: Tuple[Node, ...] = ()


@dataclass(frozen=True)
class Frac(Node):
    top: Node
    bottom: Node
    bar: bool = True
    display: Optional[bool] = None      # None: as large as its place allows


@dataclass(frozen=True)
class Root(Node):
    body: Node
    degree: Optional[Node] = None


@dataclass(frozen=True)
class Script(Node):
    base: Node
    sub: Optional[Node] = None
    sup: Optional[Node] = None


@dataclass(frozen=True)
class Big(Node):
    """A large operator; limits None: above and below it in a formula of its own line."""
    sign: str
    sub: Optional[Node] = None
    sup: Optional[Node] = None
    limits: Optional[bool] = None


@dataclass(frozen=True)
class Stack(Node):
    """Something small below or above: the limit of "lim", the label of a brace."""
    base: Node
    below: Optional[Node] = None
    above: Optional[Node] = None


@dataclass(frozen=True)
class Arrow(Node):
    """As long as what is written over or under it."""
    sign: str
    below: Optional[Node] = None
    above: Optional[Node] = None


@dataclass(frozen=True)
class Fence(Node):
    """Brackets as high as what they hold; an empty string is no bracket."""
    left: str
    right: str
    body: Node


@dataclass(frozen=True)
class Grid(Node):
    """Matrices and systems; align: the columns, "l", "c" or "r", repeated."""
    rows: Tuple[Tuple[Node, ...], ...]
    align: str = "c"


@dataclass(frozen=True)
class Mark(Node):
    """kind: vec, bar, hat, tilde, dot, ddot, under, overbrace, underbrace, box, cancel."""
    kind: str
    body: Node


@dataclass(frozen=True)
class Gap(Node):
    width: float                        # in heights of a small letter


@dataclass(frozen=True)
class Lost(Node):
    """Something nobody here can draw; it is reported like a letter no font has."""
    name: str


@dataclass(frozen=True)
class Formula:
    source: str                         # LaTeX
    tree: Row
    display: bool = False               # on a line of its own

    @classmethod
    def of(cls, tree: Node, display: bool = False) -> "Formula":
        row = tree if isinstance(tree, Row) else Row((tree,))
        return cls(latex(row).strip(), row, display)

    @property
    def text(self) -> str:
        return plain(self.tree)


RELATIONS = set("=<>≤≥≠≈≡∼≅≃∝≪≫≺≻→←↔⇒⇐⇔↦⇄∈∉∋⊂⊃⊆⊇⊄⊅∣∥⊥:⟶⟹↑↓⇑⇓≜")
OPERATIONS = set("+−-±∓×÷·⋅∙∗*∪∩∧∨⊕⊗⊙∖∘•")
OPENING, CLOSING = set("([{⟨⌊⌈"), set(")]}⟩⌋⌉")
PUNCTUATION = set(",;")
BIG_SIGNS = "∑∏∐⋃⋂∫∬∭∮⨁⨂"
ACCENTS = {"⃗": "vec", "→": "vec", "⃑": "vec", "̅": "bar", "¯": "bar", "̄": "bar", "ˉ": "bar", "‾": "bar", "̂": "hat", "^": "hat",
           "̃": "tilde", "~": "tilde", "̇": "dot", "˙": "dot", "̈": "ddot", "¨": "ddot", "̲": "under", "_": "under", "̶": "cancel"}


def sign(ch: str) -> Sym:
    """A single character with the room it gets around itself."""
    kind = ("rel" if ch in RELATIONS else "bin" if ch in OPERATIONS else "open" if ch in OPENING
            else "close" if ch in CLOSING else "punct" if ch in PUNCTUATION else "ord")
    return Sym({"-": "−", "*": "∗"}.get(ch, ch), kind)


def row(items: Iterable[Node]) -> Row:
    """Letters side by side become one; brackets that match become a fence."""
    flat: List[Node] = []
    for item in items:
        flat += item.items if isinstance(item, Row) else [item]
    return Row(tuple(_joined(_fenced(flat))))


_MOST_FENCES = 30       # one in the other; more is nothing anybody writes


def _fenced(items: List[Node]) -> List[Node]:
    out: List[Node] = []
    opened: List[int] = []
    for item in items:
        if isinstance(item, Sym) and item.kind == "open" and item.text in "([{" and len(opened) < _MOST_FENCES:
            opened.append(len(out))
            out.append(item)
        elif isinstance(item, Sym) and item.kind == "close" and item.text in ")]}" and opened:
            start = opened.pop()
            left, body = out[start], out[start + 1:]
            assert isinstance(left, Sym)
            out[start:] = [Fence(left.text, item.text, Row(tuple(_joined(body))))]
        else:
            out.append(item)
    return out


def _joined(items: Iterable[Node]) -> List[Node]:
    out: List[Node] = []
    for item in items:
        last = out[-1] if out else None
        if isinstance(item, Sym) and isinstance(last, Sym) and item.kind == last.kind == "ord":
            out[-1] = Sym(last.text + item.text)
        else:
            out.append(item)
    return out


def decimal_commas(items: List[Node]) -> List[Node]:
    """2,5 is one number, f(2, 5) is not."""
    for i in range(1, len(items) - 1):
        a, b, c = items[i - 1:i + 2]
        if b == Sym(",", "punct") and all(isinstance(x, Sym) and x.text[-1:].isdigit() for x in (a, c)):
            items[i] = Sym(",")
    return items


# -- a line of text --------------------------------------------------------------------- #
def plain(node: Optional[Node]) -> str:
    if node is None:
        return ""
    if isinstance(node, Sym):
        space = {"rel": " ", "bin": " "}.get(node.kind, "")
        return space + node.text + (space or (" " if node.kind in ("punct", "func") else ""))
    if isinstance(node, Row):
        return re.sub(r" {2,}", " ", "".join(map(plain, node.items))).strip()
    if isinstance(node, Frac):
        return f"{_group(node.top)}/{_group(node.bottom)}"
    if isinstance(node, Root):
        return (f"{plain(node.degree)}" if node.degree else "") + "√" + _group(node.body)
    if isinstance(node, Script):
        space = " " if isinstance(node.base, Sym) and node.base.kind == "func" else ""
        return plain(node.base).rstrip() + _scripts(node.sub, node.sup) + space
    if isinstance(node, Big):
        return node.sign + _scripts(node.sub, node.sup) + " "
    if isinstance(node, Stack):
        return plain(node.base).rstrip() + _scripts(node.below, node.above) + " "
    if isinstance(node, Arrow):
        return f" {node.sign}{_scripts(node.below, node.above)} "
    if isinstance(node, Fence):
        return node.left + plain(node.body) + node.right
    if isinstance(node, Grid):
        return "; ".join(" ".join(map(plain, r)).strip() for r in node.rows)
    if isinstance(node, Mark):
        return plain(node.body)
    return " " if isinstance(node, Gap) else getattr(node, "name", "")


def _group(node: Node) -> str:
    text = plain(node)
    return text if re.fullmatch(r"[\w.,√]*|\([^()]*\)", text) else f"({text})"


def _scripts(sub: Optional[Node], sup: Optional[Node]) -> str:
    return (f"_{_group(sub)}" if sub else "") + (f"^{_group(sup)}" if sup else "")


# -- LaTeX --------------------------------------------------------------------------------- #
_NAMED: Dict[str, str] = {
    "α": "alpha", "β": "beta", "γ": "gamma", "δ": "delta", "ε": "varepsilon", "ζ": "zeta", "η": "eta", "θ": "theta",
    "ι": "iota", "κ": "kappa", "λ": "lambda", "μ": "mu", "ν": "nu", "ξ": "xi", "π": "pi", "ρ": "rho", "σ": "sigma",
    "τ": "tau", "υ": "upsilon", "φ": "varphi", "χ": "chi", "ψ": "psi", "ω": "omega", "Γ": "Gamma", "Δ": "Delta",
    "Θ": "Theta", "Λ": "Lambda", "Ξ": "Xi", "Π": "Pi", "Σ": "Sigma", "Φ": "Phi", "Ψ": "Psi", "Ω": "Omega",
    "≤": "le", "≥": "ge", "≠": "ne", "≈": "approx", "→": "to", "⇒": "Rightarrow", "∞": "infty", "∂": "partial",
    "∇": "nabla", "±": "pm", "×": "times", "·": "cdot", "∈": "in", "∣": "mid",
}
_GAPS = ((0.0, "\\!"), (0.25, "\\,"), (0.35, "\\:"), (0.4, "\\;"), (0.5, "\\ "), (0.7, "\\enspace "), (1.4, "\\quad "), (2.8, "\\qquad "))
_BIG_NAMES = {"∑": "sum", "∏": "prod", "∫": "int", "∬": "iint", "∭": "iiint", "∮": "oint", "⋃": "bigcup", "⋂": "bigcap",
              "∐": "coprod", "⨁": "bigoplus", "⨂": "bigotimes"}
MARK_NAMES = {"vec": "vec", "bar": "overline", "hat": "hat", "tilde": "tilde", "dot": "dot", "ddot": "ddot", "under": "underline",
              "overbrace": "overbrace", "underbrace": "underbrace", "box": "boxed", "cancel": "cancel"}
FUNCTIONS = {"sin", "cos", "tan", "tg", "ctg", "cot", "sec", "csc", "cosec", "arcsin", "arccos", "arctan", "arctg", "arcctg", "arccot",
             "sinh", "cosh", "tanh", "coth", "sh", "ch", "th", "cth", "ln", "lg", "log", "exp", "det", "dim", "ker", "deg", "gcd",
             "hom", "arg", "rank", "rang", "sgn", "sign", "const", "div", "rot", "grad", "Re", "Im"}
LIMIT_FUNCTIONS = {"lim", "max", "min", "sup", "inf", "limsup", "liminf", "argmax", "argmin"}


def latex(node: Optional[Node]) -> str:
    if node is None:
        return ""
    if isinstance(node, Sym):
        return _sym_latex(node)
    if isinstance(node, Row):
        out, last = "", None
        for item in node.items:
            part = latex(item)
            if re.search(r"\\[A-Za-z]+$", out) and re.match(r"[A-Za-z]", part) or last == Sym(",", "punct") and part[:1].isdigit():
                out += " "
            out += part
            last = item
        return out
    if isinstance(node, Frac):
        return (f"\\frac{{{latex(node.top)}}}{{{latex(node.bottom)}}}" if node.bar else
                f"\\begin{{matrix}}{latex(node.top)} \\\\ {latex(node.bottom)}\\end{{matrix}}")
    if isinstance(node, Root):
        return f"\\sqrt{f'[{latex(node.degree)}]' if node.degree else ''}{{{latex(node.body)}}}"
    if isinstance(node, Script):
        base = latex(node.base).strip()
        simple = isinstance(node.base, (Fence, Mark)) or len(base) == 1 or re.fullmatch(r"\\[A-Za-z]+", base) or not base
        return (base if simple else f"{{{base}}}") + _latex_scripts(node.sub, node.sup)
    if isinstance(node, Big):
        limits = {True: "\\limits", False: "\\nolimits"}.get(node.limits, "") if node.limits is not None else ""
        name = f"\\{_BIG_NAMES[node.sign]}" if node.sign in _BIG_NAMES else node.sign
        return f"{name}{limits}{_latex_scripts(node.sub, node.sup)} "
    if isinstance(node, Stack):
        if isinstance(node.base, Sym) and node.base.text in LIMIT_FUNCTIONS and not node.above:
            return latex(node.base).rstrip() + _latex_scripts(node.below, None) + " "
        if isinstance(node.base, Mark) and node.base.kind in ("overbrace", "underbrace"):
            return latex(node.base) + _latex_scripts(node.below, node.above)
        out = latex(node.base)
        out = f"\\overset{{{latex(node.above)}}}{{{out}}}" if node.above else out
        return f"\\underset{{{latex(node.below)}}}{{{out}}}" if node.below else out
    if isinstance(node, Arrow):
        name = {"←": "xleftarrow", "⇒": "xRightarrow", "⇄": "xrightleftarrows", "↔": "xleftrightarrow", "⇔": "xLeftrightarrow"}.get(node.sign, "xrightarrow")
        return f"\\{name}{f'[{latex(node.below)}]' if node.below else ''}{{{latex(node.above)}}}"
    if isinstance(node, Fence):
        return _fence_latex(node)
    if isinstance(node, Grid):
        return _grid_latex(node, {"rl": "aligned", "c": "matrix"}.get(node.align, "array"))
    if isinstance(node, Mark):
        body = latex(node.body)
        name = "overrightarrow" if node.kind == "vec" and len(body) > 1 else MARK_NAMES[node.kind]
        return f"\\{name}{{{body}}}"
    if isinstance(node, Gap):
        return min(_GAPS, key=lambda gap: abs(gap[0] - node.width))[1]
    return getattr(node, "name", "")


def _sym_latex(node: Sym) -> str:
    if node.kind == "text":
        return "\\text{" + re.sub(r"[{}$\\]", "", node.text) + "}"
    if node.kind == "func":
        known = node.text in FUNCTIONS | LIMIT_FUNCTIONS and node.text not in ("tan", "cot")     # read as tg, ctg
        return f"\\{node.text} " if known else f"\\operatorname{{{node.text}}}"
    out = ""
    for ch in node.text:
        if ch in _NAMED:
            part = "\\" + _NAMED[ch]
        else:
            part = {"−": "-", "∗": "*", "{": "\\{", "}": "\\}", "%": "\\%", "$": "", "\\": "\\backslash", "_": "\\_", "&": "\\&", "#": "\\#"}.get(ch, ch)
        if re.search(r"\\[A-Za-z]+$", out) and part[:1].isalpha():
            out += " "
        out += part
    return out


def _latex_scripts(sub: Optional[Node], sup: Optional[Node]) -> str:
    return (f"_{{{latex(sub)}}}" if sub else "") + (f"^{{{latex(sup)}}}" if sup else "")


def _fence_latex(node: Fence) -> str:
    only = node.body.items[0] if isinstance(node.body, Row) and len(node.body.items) == 1 else node.body
    if isinstance(only, Frac) and not only.bar and node.left + node.right == "()":
        return f"\\binom{{{latex(only.top)}}}{{{latex(only.bottom)}}}"
    if isinstance(only, Grid) and only.align == ("l" if node.left + node.right == "{" else "c"):
        name = {"()": "pmatrix", "[]": "bmatrix", "||": "vmatrix", "‖‖": "Vmatrix", "{}": "Bmatrix", "{": "cases"}.get(node.left + node.right)
        if name:
            return _grid_latex(only, name)
    signs = {"": ".", "{": "\\{", "}": "\\}", "‖": "\\|", "⟨": "\\langle ", "⟩": "\\rangle ", "⌊": "\\lfloor ", "⌋": "\\rfloor ",
             "⌈": "\\lceil ", "⌉": "\\rceil "}
    if node.left in "([" and node.right in ")]" and node.left and node.right:
        return node.left + latex(node.body) + node.right
    return f"\\left{signs.get(node.left, node.left)}{latex(node.body)}\\right{signs.get(node.right, node.right)}"


def _grid_latex(node: Grid, name: str) -> str:
    rows = " \\\\ ".join(" & ".join(map(latex, r)) for r in node.rows)
    columns = "{" + (node.align * 9)[:max(1, len(node.rows[0]) if node.rows else 1)] + "}" if name == "array" else ""
    return f"\\begin{{{name}}}{columns}{rows}\\end{{{name}}}"
