"""LaTeX formulas -> a tree: what notes use, not the whole language.

An unknown command is never dropped in silence: it stays in the tree as lost and
is reported.  Nothing here raises: a formula is laid out while it is typed.
"""

from __future__ import annotations

import re
from typing import Dict, List, Optional, Tuple

from .formula import (FUNCTIONS, LIMIT_FUNCTIONS, MARK_NAMES, Arrow, Big, Fence, Formula, Frac, Gap, Grid, Lost, Mark, Node, Root, Row,
                      Script, Stack, Sym, row, sign)

_TOKEN = re.compile(r"\\[A-Za-z]+\*?|\\.|\s+|.", re.S)
_MAX_DEPTH = 40

_SIGNS: Dict[str, str] = {
    "alpha": "α", "beta": "β", "gamma": "γ", "delta": "δ", "epsilon": "ε", "varepsilon": "ε", "zeta": "ζ", "eta": "η",
    "theta": "θ", "vartheta": "θ", "iota": "ι", "kappa": "κ", "varkappa": "κ", "lambda": "λ", "mu": "μ", "nu": "ν", "xi": "ξ",
    "omicron": "o", "pi": "π", "varpi": "π", "rho": "ρ", "varrho": "ρ", "sigma": "σ", "varsigma": "σ", "tau": "τ", "upsilon": "υ",
    "phi": "φ", "varphi": "φ", "chi": "χ", "psi": "ψ", "omega": "ω",
    "Gamma": "Γ", "Delta": "Δ", "Theta": "Θ", "Lambda": "Λ", "Xi": "Ξ", "Pi": "Π", "Sigma": "Σ", "Upsilon": "Υ", "Phi": "Φ",
    "Psi": "Ψ", "Omega": "Ω",
    "infty": "∞", "partial": "∂", "nabla": "∇", "forall": "∀", "exists": "∃", "nexists": "∄", "emptyset": "∅", "varnothing": "∅",
    "degree": "°", "angle": "∠", "triangle": "∆", "hbar": "ℏ", "ell": "ℓ", "ldots": "...", "dots": "...", "dotsc": "...",
    "cdots": "⋯", "dotsb": "⋯", "vdots": "⋮", "ddots": "⋱", "prime": "′", "neg": "¬", "lnot": "¬", "backslash": "\\",
    "leq": "≤", "le": "≤", "leqslant": "≤", "geq": "≥", "ge": "≥", "geqslant": "≥", "neq": "≠", "ne": "≠", "approx": "≈",
    "equiv": "≡", "sim": "∼", "simeq": "≅", "cong": "≅", "propto": "∝", "ll": "≪", "gg": "≫", "to": "→", "rightarrow": "→",
    "longrightarrow": "→", "leftarrow": "←", "gets": "←", "longleftarrow": "←", "leftrightarrow": "↔", "Rightarrow": "⇒",
    "implies": "⇒", "Longrightarrow": "⇒", "Leftarrow": "⇐", "Leftrightarrow": "⇔", "iff": "⇔", "Longleftrightarrow": "⇔",
    "mapsto": "↦", "uparrow": "↑", "downarrow": "↓", "in": "∈", "notin": "∉", "ni": "∋", "subset": "⊂", "supset": "⊃",
    "subseteq": "⊆", "supseteq": "⊇", "mid": "∣", "parallel": "∥", "perp": "⊥", "colon": ":", "therefore": "∴", "because": "∵",
    "cdot": "·", "times": "×", "div": "÷", "pm": "±", "mp": "∓", "ast": "∗", "cup": "∪", "cap": "∩", "wedge": "∧", "land": "∧",
    "vee": "∨", "lor": "∨", "oplus": "⊕", "otimes": "⊗", "setminus": "∖", "bullet": "•", "circ": "∘", "rightleftarrows": "⇄",
    "rightleftharpoons": "⇄",
    "langle": "⟨", "rangle": "⟩", "lfloor": "⌊", "rfloor": "⌋", "lceil": "⌈", "rceil": "⌉", "lbrace": "{", "rbrace": "}",
    "lbrack": "[", "rbrack": "]", "vert": "|", "lvert": "|", "rvert": "|", "Vert": "‖", "lVert": "‖", "rVert": "‖", "euro": "€",
}
_BIG = {"sum": "∑", "prod": "∏", "coprod": "∐", "bigcup": "⋃", "bigcap": "⋂", "int": "∫", "iint": "∬", "iiint": "∭", "oint": "∮",
        "bigoplus": "⨁", "bigotimes": "⨂"}
_MARKS = {**{name: kind for kind, name in MARK_NAMES.items()}, "overrightarrow": "vec", "bar": "bar", "widehat": "hat",
          "widetilde": "tilde", "bcancel": "cancel", "xcancel": "cancel", "fbox": "box", "mathring": "dot"}
_TEXT = {"text", "textrm", "textit", "textbf", "textup", "textnormal", "mbox", "hbox", "mathrm", "mathop"}
_STYLES = {"mathbf", "mathit", "mathsf", "mathtt", "mathcal", "mathfrak", "mathscr", "boldsymbol", "bm", "mathnormal", "mathstrut",
           "mathbin", "mathrel", "mathord", "mathinner", "mathopen", "mathclose"}
_IGNORED = {"displaystyle", "textstyle", "scriptstyle", "scriptscriptstyle", "limits", "nolimits", "big", "Big", "bigg", "Bigg",
            "bigl", "bigr", "Bigl", "Bigr", "biggl", "biggr", "Biggl", "Biggr", "nonumber", "notag", "rm", "bf", "it", "left", "right",
            "middle", "hline", "centering", "strut", "allowbreak", "nobreak", "noindent", "quad*"}
_GAPS = {",": 0.25, ":": 0.35, ";": 0.4, "!": 0.0, " ": 0.5, "quad": 1.4, "qquad": 2.8, "enspace": 0.7, "thinspace": 0.25}
_ARROWS = {"xrightarrow": "→", "xleftarrow": "←", "xRightarrow": "⇒", "xrightleftarrows": "⇄", "xleftrightarrow": "↔", "xLeftrightarrow": "⇔"}
_BLACKBOARD = {"R": "ℝ", "N": "ℕ", "Z": "ℤ", "Q": "ℚ", "C": "ℂ"}
_FENCED = {"pmatrix": "()", "bmatrix": "[]", "vmatrix": "||", "Vmatrix": "‖‖", "Bmatrix": "{}"}


def parse_latex(source: str, display: bool = False) -> Formula:
    text = source.strip()
    return Formula(text, _Parser(text).whole(), display)


class _Parser:
    def __init__(self, text: str) -> None:
        self.tokens = _TOKEN.findall(text)
        self.i = 0
        self.depth = 0

    def whole(self) -> Row:
        items: List[Node] = []
        rows: List[List[Node]] = [[]]
        lines: List[List[List[Node]]] = [rows]
        while self.i < len(self.tokens):
            items = list(self._row(("&", "\\\\", "}")).items)
            rows[-1] += items
            token = self._next()
            if token == "&":
                rows.append([])
            elif token == "\\\\":
                rows = [[]]
                lines.append(rows)
        if len(lines) == 1 and len(rows) == 1:
            return row(rows[0])
        return Row((_grid([[row(c) for c in ln] for ln in lines], "rl"),))

    # -- tokens ---------------------------------------------------------------------- #
    def _peek(self) -> str:
        return self.tokens[self.i] if self.i < len(self.tokens) else ""

    def _next(self) -> str:
        token = self._peek()
        self.i += 1
        return token

    def _skip_spaces(self) -> None:
        while self._peek().isspace():
            self.i += 1

    def _raw_group(self) -> str:
        """The characters of {...} as they are."""
        self._skip_spaces()
        if self._peek() != "{":
            return self._next()
        self.i += 1
        out, level = "", 1
        while self.i < len(self.tokens):
            token = self._next()
            level += (token == "{") - (token == "}")
            if level == 0:
                break
            out += token
        return out

    def _option(self) -> Optional[Row]:
        self._skip_spaces()
        if self._peek() != "[":
            return None
        self.i += 1
        inside = self._row(("]",))
        self.i += 1
        return inside

    def _argument(self) -> Row:
        self._skip_spaces()
        if self._peek() == "{":
            self.i += 1
            inside = self._row(("}",))
            self.i += 1
            return inside
        atom = self._atom()
        return row([atom] if atom else [])

    # -- rows ------------------------------------------------------------------------ #
    def _row(self, until: Tuple[str, ...]) -> Row:
        self.depth += 1
        items: List[Node] = []
        while self.i < len(self.tokens) and self._peek() not in until and self.depth < _MAX_DEPTH:
            if self._peek() == "}" or self._peek().startswith("\\end"):
                break
            atom = self._scripted()
            if atom is not None:
                items.append(atom)
        if self.depth >= _MAX_DEPTH:            # deeper than anybody writes
            self.i = len(self.tokens)
        self.depth -= 1
        return row(items)

    def _scripted(self) -> Optional[Node]:
        start = self.i
        atom: Optional[Node] = None if self._peek() in ("^", "_") else self._atom()
        if atom is None and self.i > start:
            return None
        sub: Optional[Node] = None
        sup: Optional[Node] = None
        limits: Optional[bool] = None
        while True:
            before = self.i
            self._skip_spaces()
            token = self._peek()
            if token in ("\\limits", "\\nolimits"):
                limits = token == "\\limits"
                self.i += 1
            elif token in ("^", "_"):
                self.i += 1
                part = self._argument()
                if token == "^":
                    sup = row([sup, part]) if sup else part
                else:
                    sub = row([sub, part]) if sub else part
            elif token == "'":
                primes = ""
                while self._peek() == "'":
                    primes += "′"
                    self.i += 1
                sup = row([sup, Sym(primes)]) if sup else Row((Sym(primes),))
            else:
                self.i = before
                break
        if isinstance(atom, Big):
            return Big(atom.sign, sub, sup, limits)
        if sub is None and sup is None:
            return atom
        if sub is None and sup == Row((Sym("∘", "bin"),)):      # 90^\circ
            return row([atom or Row(), Sym("°")])
        if isinstance(atom, Sym) and atom.text in LIMIT_FUNCTIONS or isinstance(atom, Mark) and atom.kind in ("overbrace", "underbrace"):
            return Stack(atom, sub, sup)
        return Script(atom or Row(), sub, sup)

    def _atom(self) -> Optional[Node]:
        token = self._next()
        if token.isspace() and any(re.match("[А-Яа-яЁё]", t) for t in (self._peek(), *self.tokens[max(self.i - 2, 0):self.i - 1])):
            return Gap(0.5)             # words that were not put into \text
        if token.startswith("\\") and len(token) > 1:
            return self._command(token[1:].rstrip("*"))
        if token == "{":
            inside = self._row(("}",))
            self.i += 1
            return inside if len(inside.items) != 1 else inside.items[0]
        if token == "~":
            return Gap(0.5)
        if not token or token.isspace() or token in "}&$":
            return None
        if token == "," and self._peek().isdigit() and self.i > 1 and self.tokens[self.i - 2].isdigit():
            return Sym(",")             # 2,5 is one number, f(2, 5) is not
        return sign(token)

    # -- commands ---------------------------------------------------------------------- #
    def _command(self, name: str) -> Optional[Node]:
        if name in _SIGNS:
            text = _SIGNS[name]
            return sign(text) if len(text) == 1 else Sym(text)
        if name in _BIG:
            return Big(_BIG[name])
        if name in FUNCTIONS or name in LIMIT_FUNCTIONS:
            return Sym({"tan": "tg", "cot": "ctg"}.get(name, name) if name in ("tan", "cot") else name, "func")
        if name in _GAPS:
            return Gap(_GAPS[name])
        if name in _MARKS:
            return Mark(_MARKS[name], self._argument())
        if name in _TEXT:
            return Sym(self._raw_group().replace("~", " "), "text")
        if name == "operatorname":
            return Sym(self._raw_group(), "func")
        if name in ("frac", "dfrac", "tfrac", "cfrac"):
            return Frac(self._argument(), self._argument(), True, {"dfrac": True, "cfrac": True, "tfrac": False}.get(name))
        if name == "binom":
            return Fence("(", ")", Frac(self._argument(), self._argument(), bar=False))
        if name == "sqrt":
            degree = self._option()
            return Root(self._argument(), degree)
        if name in ("overset", "stackrel", "underset"):
            small, base = self._argument(), self._argument()
            return Stack(base, small, None) if name == "underset" else Stack(base, None, small)
        if name in _ARROWS:
            below = self._option()
            return Arrow(_ARROWS[name], below, self._argument())
        if name == "mathbb":
            letters = self._raw_group()
            return Sym("".join(_BLACKBOARD.get(c, c) for c in letters))
        if name == "not":
            return self._negated()
        if name == "left":
            return self._left_right()
        if name == "begin":
            return self._environment(self._raw_group().rstrip("*"))
        if name in ("color", "textcolor", "phantom", "hspace", "vspace", "label", "tag"):
            inside = self._raw_group()
            return Sym(f"({inside})", "text") if name == "tag" else None
        if name in _STYLES:
            inside_row = self._argument()
            return inside_row if len(inside_row.items) != 1 else inside_row.items[0]
        if name in _IGNORED:
            return None
        if len(name) == 1 and not name.isalpha():       # \{ \% \& \_ \|
            return sign("‖" if name == "|" else name)
        return Lost("\\" + name)

    def _negated(self) -> Node:
        self._skip_spaces()
        what = self._atom()
        text = what.text if isinstance(what, Sym) else ""
        other = {"=": "≠", "∈": "∉", "∃": "∄", "⊂": "⊄"}.get(text)
        return sign(other) if other else Mark("cancel", what or Row())

    def _delimiter(self) -> str:
        self._skip_spaces()
        token = self._next()
        if token == ".":
            return ""
        name = token[1:]
        return _SIGNS.get(name, {"{": "{", "}": "}", "|": "‖"}.get(name, "")) if token.startswith("\\") else token

    def _left_right(self) -> Node:
        left = self._delimiter()
        items: List[Node] = []
        while self.i < len(self.tokens):
            items += self._row(("\\right", "\\middle")).items
            token = self._next()
            if token == "\\middle":
                items.append(Sym(self._delimiter().replace("|", "∣"), "rel"))
            elif token == "\\right":
                return Fence(left, self._delimiter(), row(items))
            elif token.startswith("\\end"):
                self.i -= 1
                break
        return Fence(left, "", row(items))

    def _environment(self, name: str) -> Node:
        align = "c"
        if name in ("array", "tabular"):
            align = re.sub(r"[^lcr]", "", self._raw_group()) or "c"
        elif name.endswith("matrix") and self._peek() == "[":
            align = re.sub(r"[^lcr]", "", plain_option(self._option())) or "c"
        elif name in ("alignedat", "alignat"):
            self._raw_group()
        rows: List[List[Node]] = [[]]
        while self.i < len(self.tokens):
            cell = self._row(("&", "\\\\"))
            rows[-1].append(cell)
            token = self._next()
            if token == "\\\\":
                self._option()
                rows.append([])
            elif token.startswith("\\end"):
                self._raw_group()
                break
            elif token != "&":          # a stray brace
                continue
        while len(rows) > 1 and all(c == Row() for c in rows[-1]):
            rows.pop()
        if name in _FENCED:
            return Fence(_FENCED[name][0], _FENCED[name][1], _grid(rows, align))
        if name == "cases":
            return Fence("{", "", _grid(rows, "l"))
        if name == "rcases":
            return Fence("", "}", _grid(rows, "l"))
        if name in ("equation", "math", "displaymath") and len(rows) == 1:
            return row(rows[0])
        if name in ("array", "tabular", "matrix", "smallmatrix"):
            return _grid(rows, align)
        if name in ("aligned", "align", "split", "alignedat", "alignat", "eqnarray", "equation"):
            return _grid(rows, "rl")
        if name in ("gather", "gathered", "multline"):
            return _grid(rows, "c")
        return Row((Lost(f"\\begin{{{name}}}"), _grid(rows, "l")))


def plain_option(option: Optional[Row]) -> str:
    from .formula import plain
    return plain(option)


def _grid(rows: List[List[Node]], align: str) -> Grid:
    width = max((len(r) for r in rows), default=1)
    return Grid(tuple(tuple(r) + (Row(),) * (width - len(r)) for r in rows), align)
