"""``$...$`` of a text -> spans."""

from __future__ import annotations

from typing import List

from .formula import Row, Script, Sym
from .latex import parse_latex
from .model import Span


def math_spans(source: str, display: bool = False) -> List[Span]:
    formula = parse_latex(source, display)
    if not formula.tree.items:
        return []
    only = formula.tree.items[0]
    if len(formula.tree.items) == 1 and isinstance(only, Script) and only.base == Row() and not (only.sub and only.sup):
        script = only.sup or only.sub           # "м$^2$": a small letter of the text, not a formula
        if isinstance(script, Row) and all(isinstance(s, Sym) for s in script.items):
            return [Span(formula_text(script), shift=1 if only.sup else -1)]
    return [Span(formula.text, math=formula)]


def formula_text(script: Row) -> str:
    return "".join(s.text for s in script.items if isinstance(s, Sym))
