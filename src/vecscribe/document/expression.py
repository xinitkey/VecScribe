"""Formulas typed in one line -> functions of numpy arrays.

2x, 3sin(x), x(x+1), |x|, sin^2 x, √x, root(3; x), log(2; x), x² and x^2, the names
of both traditions (tg and tan), decimal comma and point.  log(x) is decimal, as on a
calculator; 1/2x is half of x.  A parser of our own: nothing is ever executed.
"""

from __future__ import annotations

import functools
import math
import re
from typing import Callable, Dict, List, NamedTuple, Tuple, Union

import numpy as np

Value = Union[np.ndarray, np.float64]
Run = Callable[[Value], Value]

MAX_LENGTH, MAX_DEPTH = 400, 40
REASONS = {
    "name": "unknown name “{what}”", "sign": "“{what}” is not expected here", "end": "the formula breaks off",
    "bracket": "a bracket is not closed", "long": "the formula is too long", "deep": "too many brackets inside each other",
    "arguments": "wrong number of arguments of {what}", "number": "“{what}” after a letter or a bracket: write x^2 or 2x",
}


class FormulaError(ValueError):
    def __init__(self, reason: str, what: str = "") -> None:
        super().__init__(REASONS[reason].format(what=what))
        self.reason, self.what = reason, what


def _root(degree: Value, value: Value) -> Value:
    """Odd roots of negative numbers, too."""
    size = np.power(np.abs(value), 1.0 / degree)
    return np.where(degree % 2 == 1, np.sign(value) * size, np.where(value >= 0, size, np.nan))


_ONE: Dict[str, Run] = {
    "sin": np.sin, "cos": np.cos, "tan": np.tan, "cot": lambda v: np.cos(v) / np.sin(v),
    "sec": lambda v: 1.0 / np.cos(v), "csc": lambda v: 1.0 / np.sin(v),
    "arcsin": np.arcsin, "arccos": np.arccos, "arctan": np.arctan, "arccot": lambda v: math.pi / 2 - np.arctan(v),
    "sinh": np.sinh, "cosh": np.cosh, "tanh": np.tanh, "coth": lambda v: 1.0 / np.tanh(v),
    "exp": np.exp, "ln": np.log, "lg": np.log10, "log": np.log10, "sqrt": np.sqrt, "root": np.sqrt, "cbrt": np.cbrt,
    "abs": np.abs, "sign": np.sign, "floor": np.floor, "ceil": np.ceil, "round": lambda v: np.floor(v + 0.5),
    "frac": lambda v: v - np.floor(v),
}
_ONE.update({alias: _ONE[name] for alias, name in {
    "tg": "tan", "ctg": "cot", "cotan": "cot", "cosec": "csc", "asin": "arcsin", "acos": "arccos", "atan": "arctan",
    "arctg": "arctan", "acot": "arccot", "arcctg": "arccot", "sh": "sinh", "ch": "cosh", "th": "tanh", "cth": "coth", "sgn": "sign"}.items()})
_TWO: Dict[str, Callable[[Value, Value], Value]] = {
    "root": _root, "log": lambda base, v: np.log(v) / np.log(base), "min": np.minimum, "max": np.maximum}
_CONSTANTS = {"pi": math.pi, "e": math.e}
RUSSIAN = re.compile(r"\b(?:arc)?c?tg|\blg\b|[а-яё]", re.I)      # as it is written where the decimal sign is a comma
_SIGNS = str.maketrans({"−": "-", "–": "-", "—": "-", "·": "*", "×": "*", "∙": "*", "⋅": "*", "÷": "/", ":": "/", "[": "(", "{": "(",
                        "]": ")", "}": ")", "π": "pi", "х": "x", "у": "y", "е": "e"})      # the last three: from a Russian keyboard
_RAISED, _LOWERED = str.maketrans("⁰¹²³⁴⁵⁶⁷⁸⁹⁻", "0123456789-"), str.maketrans("0123456789", "₀₁₂₃₄₅₆₇₈₉")


class Token(NamedTuple):
    kind: str       # "number", "name", "power" (a raised figure), "op", or "" after the last one
    text: str


class _Node(NamedTuple):
    run: Run
    varies: bool


class Expression:
    """The value of a formula where its variable has the given values; nan where it has none."""

    def __init__(self, text: str, variable: str = "") -> None:
        parser = _Parser(tokens(text, variable), variable)
        self._node = parser.whole()

    @property
    def varies(self) -> bool:
        return self._node.varies

    def __call__(self, values: np.ndarray) -> np.ndarray:
        with np.errstate(all="ignore"):
            return np.array(np.broadcast_to(np.asarray(self._node.run(values), float), np.shape(values)))


def constant(text: str) -> float:
    return float(Expression(text)(np.zeros(())))


@functools.lru_cache(8)
def _pattern(variable: str) -> "re.Pattern[str]":
    names = sorted({*_ONE, *_TWO, *_CONSTANTS, *([variable] if variable else [])}, key=len, reverse=True)
    return re.compile(r"\s*(?:(?P<number>[0-9]+(?:[.,][0-9]+)?|\.[0-9]+)|(?P<name>log_?[0-9]{1,3}(?![0-9])|" + "|".join(names) +
                      r")|(?P<power>⁻?[⁰¹²³⁴⁵⁶⁷⁸⁹]{1,5})|(?P<op>\*\*|[-+*/^()|,;√]))")


def tokens(text: str, variable: str = "") -> List[Token]:
    text = text.lower().translate(_SIGNS).replace("пи", "pi").strip()
    if len(text) > MAX_LENGTH:
        raise FormulaError("long")
    out: List[Token] = []
    pattern, at = _pattern(variable), 0
    while at < len(text):
        m = pattern.match(text, at)
        if not m or m.group() == "e" and out and out[-1].text in _ONE:      # "sine" is no sine of e
            at += len(text[at:]) - len(text[at:].lstrip())
            word = next((w.group() for w in re.finditer(r"[^\W\d_]+", text) if w.start() <= at < w.end()), "")
            raise FormulaError("name", word[:20]) if word else FormulaError("sign", text[at])
        out.append(Token(str(m.lastgroup), {"**": "^"}.get(m.group(m.lastgroup), m.group(m.lastgroup))))
        at = m.end()
    return out


class _Parser:
    def __init__(self, found: List[Token], variable: str) -> None:
        self.tokens = found
        self.variable = variable
        self.i = self.depth = self.bars = 0     # bars: how many |...| are open

    @property
    def token(self) -> Token:
        return self.tokens[self.i] if self.i < len(self.tokens) else Token("", "")

    def whole(self) -> _Node:
        node = self._sum()
        if self.token.kind:
            raise FormulaError("sign", self.token.text)
        return node

    def _take(self) -> Token:
        token = self.token
        self.i += 1
        return token

    def _is(self, *signs: str) -> bool:
        return self.token.kind == "op" and self.token.text in signs

    def _expect(self, sign: str) -> None:
        if not self._is(sign):
            raise FormulaError("sign", self.token.text) if self.token.kind else FormulaError("bracket")
        self.i += 1

    def _deeper(self) -> None:
        self.depth += 1
        if self.depth > MAX_DEPTH:
            raise FormulaError("deep")

    # ---- what stands beside each other -------------------------------------------------- #
    def _sum(self) -> _Node:
        parts = [("+", self._product())]
        while self._is("+", "-"):
            parts.append((self._take().text, self._product()))
        return _folded(parts, {"+": np.add, "-": np.subtract})

    def _product(self) -> _Node:
        parts = [("*", self._signed())]
        while True:
            if self._is("*", "/"):
                parts.append((self._take().text, self._signed()))
            elif self.token.kind == "name" or self._is("(", "√") or self._is("|") and not self.bars:
                parts.append(("*", self._power()))
            elif self.token.kind == "number":
                raise FormulaError("number", self.token.text)
            else:
                return _folded(parts, {"*": np.multiply, "/": np.divide})

    def _signed(self) -> _Node:
        minus = False
        while self._is("+", "-"):
            minus ^= self._take().text == "-"
        node = self._power()
        return _Node(lambda v: -node.run(v), node.varies) if minus else node

    def _power(self) -> _Node:
        node = self._primary()
        while self.token.kind == "power":
            node = _raised(node, _fixed(float(self._take().text.translate(_RAISED))))
        if self._is("^"):
            self.i += 1
            self._deeper()
            node = _raised(node, self._signed())
            self.depth -= 1
        return node

    # ---- what stands by itself ------------------------------------------------------------ #
    def _primary(self) -> _Node:
        self._deeper()
        kind, text = self._take()
        if kind == "number":
            node = _fixed(float(text.replace(",", ".")))
        elif kind == "name" and text == self.variable:
            node = _Node(lambda v: v, True)
        elif kind == "name":
            node = _fixed(_CONSTANTS[text]) if text in _CONSTANTS else self._function(text)
        elif text == "(":
            node, *more = self._bracket()
            if more:
                raise FormulaError("sign", ",")
        elif text == "|":
            self.bars += 1
            inside = self._sum()
            self._expect("|")
            self.bars -= 1
            node = _called(np.abs, inside)
        elif text == "√":
            node = _called(np.sqrt, self._primary())
        else:
            raise FormulaError("sign", text) if kind else FormulaError("end")
        self.depth -= 1
        return node

    def _bracket(self) -> List[_Node]:
        """What is in a bracket that is open already."""
        bars, self.bars = self.bars, 0
        out = [self._sum()]
        while self._is(",", ";"):
            self.i += 1
            out.append(self._sum())
        self._expect(")")
        self.bars = bars
        return out

    def _function(self, name: str) -> _Node:
        exponent = None         # sin^2 x
        if self.token.kind == "power":
            exponent = _fixed(float(self._take().text.translate(_RAISED)))
        elif self._is("^"):
            self.i += 1
            minus = self._is("-")
            self.i += minus
            if not (self.token.kind == "number" or self._is("(")):
                raise FormulaError("sign", self.token.text) if self.token.kind else FormulaError("end")
            exponent = self._primary()
            if minus:
                inner = exponent
                exponent = _Node(lambda v: -inner.run(v), inner.varies)
        if self._is("("):
            self.i += 1
            arguments = self._bracket()
        else:
            arguments = [self._argument()]
        base = name[3:].lstrip("_") if name.startswith("log") else ""
        if base and len(arguments) == 1:
            node = _called(lambda v: np.log(v) / np.log(float(base)), arguments[0])
        elif len(arguments) == 1 and name in _ONE:
            node = _called(_ONE[name], arguments[0])
        elif len(arguments) == 2 and name in _TWO:
            f, (first, second) = _TWO[name], arguments
            if name == "root" and first.varies and not second.varies:
                first, second = second, first       # root(x; 3) is root(3; x)
            node = _Node(lambda v: f(first.run(v), second.run(v)), first.varies or second.varies)
        else:
            raise FormulaError("arguments", name)
        return _raised(node, exponent) if exponent else node

    def _argument(self) -> _Node:
        """What a function is taken of when it has no bracket: sin 2x, ln |x|, sin -x."""
        minus = False
        while self._is("+", "-"):
            minus ^= self._take().text == "-"
        number = self.token.kind == "number"
        parts = [("*", self._power())]
        while self.token.kind == "name" and (self.token.text == self.variable or self.token.text in _CONSTANTS) \
                or number and self._is("("):
            number = False
            parts.append(("*", self._power()))
        node = _folded(parts, {"*": np.multiply})
        return _Node(lambda v: -node.run(v), node.varies) if minus else node


def _fixed(value: float) -> _Node:
    number = np.float64(value)
    return _Node(lambda v: number, False)


def _called(f: Run, argument: _Node) -> _Node:
    return _Node(lambda v: f(argument.run(v)), argument.varies)


def _raised(base: _Node, exponent: _Node) -> _Node:
    return _Node(lambda v: np.power(base.run(v), exponent.run(v)), base.varies or exponent.varies)


def _folded(parts: List[Tuple[str, _Node]], signs: Dict[str, Callable[[Value, Value], Value]]) -> _Node:
    if len(parts) == 1:
        return parts[0][1]

    def run(v: Value) -> Value:
        total = parts[0][1].run(v)
        for sign, node in parts[1:]:
            total = signs[sign](total, node.run(v))
        return total
    return _Node(run, any(node.varies for _, node in parts))


# ---- as it is written by hand ---------------------------------------------------------------- #
def written(text: str, variable: str, comma: bool) -> List[Tuple[str, bool]]:
    """The formula as pieces of text, and whether a piece is raised: x^2 -> x, raised 2."""
    found = tokens(text, variable)
    out: List[Tuple[str, bool]] = []
    bars, i = 0, 0

    def put(piece: str, raised: bool = False) -> None:
        if out and out[-1][1] == raised:
            piece = out.pop()[0] + piece
        out.append((piece, raised))

    def plain(some: List[Token]) -> str:
        return "".join(_sign(t, comma) for t in some)

    while i < len(found):
        kind, token = found[i]
        previous, following = found[i - 1] if i else Token("", ""), found[i + 1] if i + 1 < len(found) else Token("", "")
        i += 1
        if token == "^":
            end = _operand(found, i)
            chained = end < len(found) and (found[end].text == "^" or found[end].kind == "power")     # 2^x^2 is 2^(x^2)
            while end < len(found) and (found[end].text == "^" or found[end].kind == "power"):
                end = _operand(found, end + 1) if found[end].text == "^" else end + 1
            inside = found[i:end] if chained or following.text != "(" else found[i + 1:end - 1]
            raised = _squared(inside)
            allowed = "+-*/()" if chained else "+-*/"
            if inside and len(raised if chained else inside) < 7 and all(t.kind == "power" or t.kind in ("number", "name") and t.text not in _ONE
                                                                         or t.text in allowed for t in raised):
                put(plain(raised), True)
                i = end
            else:
                put("^")
        elif kind == "power":
            put(token.translate(_RAISED), True)
        elif token in ("+", "-") and kind == "op":
            opened = previous.text == "|" and bars % 2
            binary = previous.kind in ("number", "power") or previous.text in (")", "|") and not opened \
                or previous.kind == "name" and previous.text not in _ONE
            put(f" {token} " if binary else token)
        elif token == "*":
            if not (previous.kind == "number" and (following.kind == "name" or following.text == "(")):
                put("·")
        elif kind == "name" and (token in _ONE or token.startswith("log")):
            simple = following.text == "(" and _closing(found, i) == i + 2
            root = token == "sqrt" or token == "root" and len(_split(found, i)) < 2
            if token == "abs" and following.text == "(":
                end = _closing(found, i)
                found = [*found[:i], Token("op", "|"), *found[i + 1:end], Token("op", "|"), *found[end + 1:]]
                continue
            base = token[3:].lstrip("_") if token.startswith("log") else ""
            put("√" if root else "log" + base.translate(_LOWERED) if base else token)
            if simple and (root or found[i + 1].kind == "name"):
                found = [*found[:i], found[i + 1], *found[i + 3:]]
                following = found[i]
            if not root and following.text not in ("(", "^") and following.kind != "power":
                put(" ")
        else:
            bars += token == "|"
            put(_sign(Token(kind, token), comma))
    return out


def _squared(found: List[Token]) -> List[Token]:
    """With x^2 as x²: an exponent of an exponent."""
    out: List[Token] = []
    for t in found:
        single = t.kind == "number" and len(t.text) == 1 and len(out) > 1 and out[-1] == Token("op", "^")
        if single:
            out[-1] = Token("power", t.text.translate(str.maketrans("0123456789", "⁰¹²³⁴⁵⁶⁷⁸⁹")))
        else:
            out.append(t)
    return out


def _sign(token: Token, comma: bool) -> str:
    if token.kind == "number":
        return token.text.replace(".", ",") if comma else token.text.replace(",", ".")
    return {"pi": "π", ",": "; ", ";": "; ", "*": "·"}.get(token.text, token.text)


def _operand(found: List[Token], at: int) -> int:
    """Where the operand of a ^ that begins at ``at`` ends: a bracket, or a token with its sign."""
    if at < len(found) and found[at].text == "(":
        return _closing(found, at) + 1
    return at + 1 + (at < len(found) and found[at].text in ("-", "+"))


def _closing(found: List[Token], at: int) -> int:
    """The bracket that closes the one at ``at``."""
    depth = 0
    for i in range(at, len(found)):
        depth += (found[i].text == "(") - (found[i].text == ")")
        if depth == 0:
            return i
    return len(found)


def _split(found: List[Token], at: int) -> List[int]:
    """Where the arguments in the bracket at ``at`` begin."""
    out, depth = [at + 1], 0
    for i in range(at, _closing(found, at)):
        depth += (found[i].text == "(") - (found[i].text == ")")
        if depth == 1 and found[i].text in (",", ";"):
            out.append(i + 1)
    return out
