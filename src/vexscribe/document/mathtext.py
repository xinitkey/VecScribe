"""Small LaTeX subset -> plain symbols with super- and subscripts."""

from __future__ import annotations

import re
from typing import List

from .model import Span

_SYMBOLS = {
    "alpha": "α", "beta": "β", "gamma": "γ", "delta": "δ", "epsilon": "ε", "varepsilon": "ε",
    "theta": "θ", "lambda": "λ", "mu": "μ", "pi": "π", "rho": "ρ", "sigma": "σ", "tau": "τ",
    "phi": "φ", "varphi": "φ", "omega": "ω", "Delta": "Δ", "Omega": "Ω", "Sigma": "Σ",
    "sum": "∑", "int": "∫", "infty": "∞", "cdot": "·", "times": "×", "div": "÷", "pm": "±",
    "leq": " ≤ ", "le": " ≤ ", "geq": " ≥ ", "ge": " ≥ ", "neq": " ≠ ", "ne": " ≠ ",
    "approx": " ≈ ", "to": " → ", "rightarrow": " → ", "leftarrow": " ← ",
    "Rightarrow": " ⇒ ", "in": " ∈ ",
    "emptyset": "∅", "degree": "°", "circ": "°", "ldots": "...", "dots": "...",
    "quad": " ", ",": " ", ";": " ", "!": "", "%": "%", "left": "", "right": "",
    "lim": "lim ", "sin": "sin ", "cos": "cos ", "tan": "tg ", "tg": "tg ", "ln": "ln ", "log": "log ",
}
_FRACTION = re.compile(r"\\[dt]?frac\{((?:[^{}]|\{[^{}]*\})*)\}\{((?:[^{}]|\{[^{}]*\})*)\}")
_ROOT = re.compile(r"\\sqrt\{((?:[^{}]|\{[^{}]*\})*)\}")
_WRAPPER = re.compile(r"\\(?:text|mathrm|mathbf|vec|overline|operatorname)\{([^{}]*)\}")
_COMMAND = re.compile(r"\\([A-Za-z]+|[,;!%])\s?")
_SCRIPT = re.compile(r"([\^_])(?:\{([^{}]*)\}|(\S))")


def _group(text: str) -> str:
    return text if re.fullmatch(r"(?:\\[A-Za-z]+\s*)?\w*", text.strip()) else f"({text})"


def math_spans(source: str) -> List[Span]:
    text = source.strip()
    for _ in range(4):      # nested fractions and roots
        text = _WRAPPER.sub(r"\1", text)
        text = _FRACTION.sub(lambda m: f"{_group(m.group(1))}/{_group(m.group(2))}", text)
        text = _ROOT.sub(lambda m: f"√{_group(m.group(1))}", text)
    text = _COMMAND.sub(lambda m: _SYMBOLS.get(m.group(1), m.group(1)), text)
    text = re.sub(r" {2,}", " ", text)
    spans: List[Span] = []
    pos = 0
    for m in _SCRIPT.finditer(text):
        if m.start() > pos:
            spans.append(Span(_bare(text[pos:m.start()])))
        script = _bare(m.group(2) if m.group(2) is not None else m.group(3))
        spans.append(Span(script, shift=1 if m.group(1) == "^" else -1))
        pos = m.end()
    if pos < len(text):
        spans.append(Span(_bare(text[pos:])))
    return [s for s in spans if s.text]


def _bare(text: str) -> str:
    return text.replace("{", "").replace("}", "")
