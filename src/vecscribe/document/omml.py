"""Formulas of Word (OMML) -> a tree.

Nothing here raises: what cannot be understood is read for its letters.
"""

from __future__ import annotations

import re
import unicodedata
from typing import Callable, Dict, Iterator, List, Optional, Sequence
from xml.etree import ElementTree as ET

from .formula import (ACCENTS, BIG_SIGNS, FUNCTIONS, LIMIT_FUNCTIONS, Arrow, Big, Fence, Formula, Frac, Gap, Grid, Lost, Mark, Node,
                      Root, Row, Script, Stack, Sym, decimal_commas, row, sign)

M = "{http://schemas.openxmlformats.org/officeDocument/2006/math}"
W = "{http://schemas.openxmlformats.org/wordprocessingml/2006/main}"
_MC = "{http://schemas.openxmlformats.org/markup-compatibility/2006}"
_MAX_DEPTH = 50
_MAX_CELLS = 10_000
_KNOWN, _ANY = 1, 2             # which letters are the name of a function
_COLUMN = Sym("&", "column")    # only until the rows of an array are cut
_WIDE = 2.8

_BRACKETS = "()[]{}⟨⟩⌊⌋⌈⌉|‖/↑↓"
_HIDDEN = set("\u00ad\u200b\u200c\u200d\u200e\u200f\u2060\u2061\u2062\u2063\u2064\ufe00\ufe0e\ufe0f\ufeff")
_SPACES = {" ": 0.5, "\u00a0": 0.5, "\t": 1.4, "\u2000": 0.7, "\u2001": 1.4, "\u2002": 0.7, "\u2003": 1.4, "\u2004": 0.5, "\u2005": 0.35,
           "\u2006": 0.25, "\u2007": 0.6, "\u2008": 0.25, "\u2009": 0.25, "\u200a": 0.1, "\u202f": 0.25, "\u205f": 0.35, "\u3000": 1.4}
_ALIKE = str.maketrans({"–": "−", "'": "′", "″": "′′", "‴": "′′′", "⩽": "≤", "⩾": "≥", "≃": "≅", "⟶": "→", "⟵": "←", "⟷": "↔",
                        "⟹": "⇒", "⟸": "⇐", "⟺": "⇔", "⇌": "⇄", "⋀": "∧", "⋁": "∨", "\u2329": "⟨", "\u232a": "⟩", "\u3008": "⟨", "\u3009": "⟩",
                        "ς": "σ", "∕": "/", "⁄": "/"})
_AS_THEY_ARE = set("ℂℕℚℝℤℏℓℵ№™℠℗℡")
_BLACKBOARD = str.maketrans("CNQRZ", "ℂℕℚℝℤ")
_ABOVE = {"\u0300": "`", "\u0301": "´", "\u0306": "˘", "\u030a": "°", "\u030c": "ˇ", "\u20d0": "←", "\u20d6": "←", "\u20e1": "↔",
          "\u20db": "...", "\u20dc": "...."}


def formula(el: ET.Element, display: bool = False) -> Formula:
    """What an m:oMath element says."""
    try:
        return Formula.of(_Reader().row(el), display)
    except RecursionError:
        return Formula.of(Lost("formula"), display)


def children(el: ET.Element) -> Iterator[ET.Element]:
    """In their order, only one of the alternatives, nothing that was deleted."""
    for child in el:
        if child.tag == f"{_MC}AlternateContent":
            one = child.find(f"{_MC}Choice")
            one = child.find(f"{_MC}Fallback") if one is None else one
            if one is not None:
                yield from children(one)
        elif isinstance(child.tag, str) and child.tag not in (f"{W}del", f"{W}moveFrom"):
            yield child


def is_properties(el: ET.Element) -> bool:
    return el.tag.endswith("Pr")


# -- structures ----------------------------------------------------------------------------- #
class _Reader:
    def __init__(self) -> None:
        self.depth = 0

    def row(self, el: Optional[ET.Element], name: int = 0) -> Row:
        return _row(self.items(el, name))

    def part(self, el: ET.Element, tag: str, name: int = 0) -> Row:
        return self.row(el.find(M + tag), name)

    def base(self, el: ET.Element, name: int = 0) -> Node:
        inside = self.part(el, "e", name)
        return inside.items[0] if len(inside.items) == 1 else inside

    def items(self, el: Optional[ET.Element], name: int = 0, array: bool = False) -> List[Node]:
        if el is None:
            return []
        if self.depth >= _MAX_DEPTH:        # deeper than anybody writes
            return [Lost("formula")]
        self.depth += 1
        out: List[Node] = []
        for child in children(el):
            out += self.nodes(child, name, array)
        self.depth -= 1
        return out

    def nodes(self, el: ET.Element, name: int, array: bool) -> List[Node]:
        if is_properties(el):
            return []
        if el.tag == f"{M}r":
            return _run(el, name, array)
        read = _STRUCTURES.get(el.tag)
        if read is None:
            return self.items(el, name, array)
        if el.find(f"{el.tag}Pr/{M}ctrlPr/{W}del") is not None:
            return []
        node = read(self, el, name)
        return list(node.items) if isinstance(node, Row) else [node]

    def fraction(self, el: ET.Element, name: int) -> Node:
        kind = _value(el, "type") or "bar"
        top, bottom = self.part(el, "num"), self.part(el, "den")
        if kind in ("lin", "skw"):
            return Row((*_grouped(top).items, Sym("/"), *_grouped(bottom).items))
        return Frac(top, bottom, kind != "noBar")

    def scripts(self, el: ET.Element, name: int) -> Node:
        return _scripted(self.base(el, name), _some(self.part(el, "sub")), _some(self.part(el, "sup")))

    def before(self, el: ET.Element, name: int) -> Node:
        return Row((_scripted(Row(), _some(self.part(el, "sub")), _some(self.part(el, "sup"))), *self.part(el, "e", name).items))

    def root(self, el: ET.Element, name: int) -> Node:
        return Root(self.part(el, "e"), None if _on(el, "degHide") else _some(self.part(el, "deg")))

    def operator(self, el: ET.Element, name: int) -> Node:
        ch = _value(el, "chr")
        ch = "∫" if ch is None else ch.translate(_ALIKE)[:1]
        sub = None if _on(el, "subHide") else _some(self.part(el, "sub"))
        sup = None if _on(el, "supHide") else _some(self.part(el, "sup"))
        where = {"undOvr": True, "subSup": False}.get(_value(el, "limLoc") or "")
        if ch and ch in BIG_SIGNS:
            big: Node = Big(ch, sub, sup, where if sub or sup else None)
        elif where and ch:
            big = _stacked(sign(ch), sub, sup)
        else:
            big = _scripted(sign(ch) if ch else Row(), sub, sup)
        return Row((big, *self.part(el, "e").items))

    def function(self, el: ET.Element, name: int) -> Node:
        return Row((*self.part(el, "fName", _ANY).items, *self.part(el, "e").items))

    def limit(self, el: ET.Element, name: int) -> Node:
        base, small = self.base(el, max(name, _KNOWN)), _some(self.part(el, "lim"))
        return _stacked(base, small, None) if el.tag == f"{M}limLow" else _stacked(base, None, small)

    def fence(self, el: ET.Element, name: int) -> Node:
        left, right, between = (ch if given is None else given.translate(_ALIKE)[:1] for ch, given in
                                (("(", _value(el, "begChr")), (")", _value(el, "endChr")), ("|", _value(el, "sepChr"))))
        inside: List[Node] = []
        for n, e in enumerate(_all(el, "e")):
            if n and between:
                mark = sign("∣" if between == "|" else between)
                inside.append(Sym(mark.text, "rel" if mark.kind == "ord" else mark.kind))
            inside += self.row(e).items
        left, right = ("‖" if ch == "∥" else "|" if ch in "∣│" and ch else ch for ch in (left, right))
        outside = [[sign(ch)] if ch and ch not in _BRACKETS else [] for ch in (left, right)]
        left, right = (ch if ch and ch in _BRACKETS else "" for ch in (left, right))
        body: Node = row(inside)
        if left or right:
            only = body.items[0] if len(body.items) == 1 else None
            alone = isinstance(only, Grid) or isinstance(only, Frac) and not only.bar
            body = Fence(left, right, only if only and alone else body)
        return Row((*outside[0], body, *outside[1]))

    def matrix(self, el: ET.Element, name: int) -> Node:
        align = ""
        for column in el.findall(f"{M}mPr/{M}mcs/{M}mc"):
            count = _value(column, "count") or ""
            how = {"left": "l", "right": "r"}.get(_value(column, "mcJc") or "", "c")
            align += how * (int(count) if re.fullmatch("[0-9]{1,2}", count) else 1)
        rows = [[self.row(e) for e in _all(line, "e")] for line in _all(el, "mr")]
        align = align[:max(map(len, rows), default=0)]
        return _grid(rows, align if set(align) - {"c"} else "c")

    def array(self, el: ET.Element, name: int) -> Node:
        rows: List[List[Row]] = []
        for line in _all(el, "e"):
            cells: List[List[Node]] = [[]]
            for item in self.items(line, array=True):
                if item is _COLUMN:
                    cells.append([])
                else:
                    cells[-1].append(item)
            rows.append([_row(c) for c in cells])
        if len(rows) == 1:
            return row(rows[0])
        if max(map(len, rows), default=0) == 2 and all(not r[0].items for r in rows):       # the mark stands before everything
            rows = [r[1:] for r in rows]
        return _grid(rows, "rl" if any(len(r) > 1 for r in rows) else "l")

    def accent(self, el: ET.Element, name: int) -> Node:
        ch = _value(el, "chr")
        return _accented(self.part(el, "e"), "\u0302" if ch is None else ch, True)

    def bar(self, el: ET.Element, name: int) -> Node:
        return Mark("bar" if _value(el, "pos") == "top" else "under", self.part(el, "e"))

    def box(self, el: ET.Element, name: int) -> Node:
        return self.part(el, "e", name)

    def border(self, el: ET.Element, name: int) -> Node:
        inside: Node = self.part(el, "e")
        if any(_on(el, f"strike{how}") for how in ("BLTR", "TLBR", "H", "V")):
            inside = Mark("cancel", inside)
        sides = [side for side in ("Top", "Bot", "Left", "Right") if not _on(el, f"hide{side}")]
        if len(sides) > 1:
            return Mark("box", inside)
        return Mark({"Top": "bar", "Bot": "under"}[sides[0]], inside) if sides and sides[0] in ("Top", "Bot") else inside

    def group(self, el: ET.Element, name: int) -> Node:
        inside = self.part(el, "e")
        ch = _value(el, "chr")
        ch = "⏟" if ch is None else ch.translate(_ALIKE)[:1]
        top = _value(el, "pos") == "top"
        if not ch or ch in "⏞⏟":
            return Mark("overbrace" if top or ch == "⏞" else "underbrace", inside) if ch else inside
        on_line = _value(el, "vertJc") or ("top" if top else "bot")     # what stands on the line of the formula
        if on_line == ("top" if top else "bot"):
            return _stacked(sign(ch), inside, None) if top else _stacked(sign(ch), None, inside)
        return _accented(inside, ch, top)

    def phantom(self, el: ET.Element, name: int) -> Node:
        return self.part(el, "e", name) if _value(el, "show") is None or _on(el, "show") else Row()


_STRUCTURES: Dict[str, Callable[[_Reader, ET.Element, int], Node]] = {M + tag: read for tag, read in {
    "f": _Reader.fraction, "sSup": _Reader.scripts, "sSub": _Reader.scripts, "sSubSup": _Reader.scripts, "sPre": _Reader.before,
    "rad": _Reader.root, "nary": _Reader.operator, "func": _Reader.function, "limLow": _Reader.limit, "limUpp": _Reader.limit,
    "d": _Reader.fence, "m": _Reader.matrix, "eqArr": _Reader.array, "acc": _Reader.accent, "bar": _Reader.bar, "box": _Reader.box,
    "borderBox": _Reader.border, "groupChr": _Reader.group, "phant": _Reader.phantom}.items()}


def _all(el: ET.Element, tag: str) -> List[ET.Element]:
    return [child for child in children(el) if child.tag == M + tag]


def _value(el: ET.Element, tag: str) -> Optional[str]:
    """A property of a structure; None if there is none, "" if it is there but empty."""
    found = el.find(f"{el.tag}Pr/{M}{tag}")
    return None if found is None else found.get(f"{M}val", "")


def _on(el: ET.Element, tag: str) -> bool:
    return _value(el, tag) not in (None, "0", "false", "off")


def _some(part: Row) -> Optional[Row]:
    return part if part.items else None


def _row(items: Sequence[Node]) -> Row:
    """A row whose signs bring their own room, so that a typed space next to them is none."""
    out: List[Node] = []
    items = decimal_commas(list(items))
    for i, item in enumerate(items):
        last = out[-1] if out else None
        if isinstance(item, Gap) and item.width < 1:
            following = items[i + 1] if i + 1 < len(items) else None
            if last is None or following is None or isinstance(last, (Gap, Big)) or isinstance(following, Gap) \
                    or isinstance(last, Sym) and last.kind in ("rel", "bin", "punct", "open", "func") \
                    or isinstance(following, Sym) and following.kind in ("rel", "bin", "punct", "close"):
                continue
        if isinstance(item, Sym) and isinstance(last, Sym) and item.kind == last.kind == "text":
            out[-1] = Sym(last.text + item.text, "text")
        else:
            out.append(item)
    return row(out)


def _grouped(part: Row) -> Row:
    """In brackets if it would fall apart next to a slash."""
    loose = any(isinstance(item, Big) or isinstance(item, Sym) and item.kind in ("bin", "rel", "punct") for item in part.items)
    return Row((Fence("(", ")", part),)) if loose else part


def _scripted(base: Node, sub: Optional[Node], sup: Optional[Node]) -> Node:
    if isinstance(base, Big) and not (base.sub and sub or base.sup and sup):
        return Big(base.sign, base.sub or sub, base.sup or sup, False if sub or sup else base.limits)
    if sub is None and sup is None:
        return base
    if isinstance(base, Sym) and base.kind == "func" and base.text in LIMIT_FUNCTIONS:
        return Stack(base, sub, sup)
    if sub is None and sup in (Row((Sym("∘", "bin"),)), Row((Sym("°"),))):
        return Row((base, Sym("°")))
    return Script(base, sub, sup)


def _stacked(base: Node, below: Optional[Node], above: Optional[Node]) -> Node:
    if below is None and above is None:
        return base
    if isinstance(base, Sym) and base.text in ("→", "←", "⇒", "⇄"):
        return Arrow(base.text, below, above)
    if isinstance(base, Big) and not (base.sub and below or base.sup and above):
        return Big(base.sign, base.sub or below, base.sup or above, True)
    if isinstance(base, (Stack, Arrow)) and not (base.below and below or base.above and above):
        below, above = base.below or below, base.above or above
        return Stack(base.base, below, above) if isinstance(base, Stack) else Arrow(base.sign, below, above)
    return Stack(base, below, above)


def _accented(body: Row, ch: str, top: bool) -> Node:
    ch = ch[:1]
    kind = {"\u033f": "bar", "\u0333": "under", "\u0332": "under"}.get(ch) or ACCENTS.get(ch)
    if not ch:
        return body
    if ch in "⏞⏟":
        return Mark("overbrace" if ch == "⏞" else "underbrace", body)
    if kind == "bar" and not top:
        kind = "under"
    if kind and (top or kind == "under"):
        return Mark(kind, body)
    small = Row((Sym(_ABOVE.get(ch, ch)),))
    return Stack(body, None, small) if top else Stack(body, small, None)


def _grid(rows: Sequence[Sequence[Row]], align: str) -> Node:
    width = max((len(r) for r in rows), default=0)
    if not width:
        return Row()
    if width * len(rows) > _MAX_CELLS:
        return Lost("matrix")
    return Grid(tuple((*r, *[Row()] * (width - len(r))) for r in rows), align)


# -- characters ------------------------------------------------------------------------------ #
def _run(el: ET.Element, name: int, array: bool) -> List[Node]:
    text = _upright(_text(el))
    style = _value(el, "sty")
    if _value(el, "scr") == "double-struck":
        text = text.translate(_BLACKBOARD)
    letters = "".join(ch for ch in text if not ch.isspace() and ch not in _HIDDEN)
    if letters in FUNCTIONS | LIMIT_FUNCTIONS and (name or style == "p") or name == _ANY and len(letters) > 1 and letters.isalpha():
        return [Sym(letters, "func")]
    if _on(el, "nor"):
        said = re.sub(r"\s+", " ", "".join(ch for ch in text if ch not in _HIDDEN))
        return [Sym(said, "text") if said.strip() else Gap(0.5)] if said else []
    return _signs(text.translate(_ALIKE), array)


def _text(el: ET.Element) -> str:
    out = ""
    for child in children(el):
        if child.tag in (f"{M}t", f"{W}t"):
            out += child.text or ""
        elif child.tag == f"{W}sym":
            out += symbol(child.get(f"{W}font", ""), child.get(f"{W}char", ""))
        elif child.tag in (f"{W}tab", f"{W}br", f"{W}cr"):
            out += " "
        elif child.tag == f"{W}noBreakHyphen":
            out += "-"
        elif not is_properties(child):
            out += _text(child)
    return out


def _upright(text: str) -> str:
    """Letters of other alphabets of mathematics are the same letters, written by hand."""
    return "".join(unicodedata.normalize("NFKC", ch) if "\U0001d400" <= ch <= "\U0001d7ff" or "\u03d0" <= ch <= "\u03f5"
                   or "\u2100" <= ch <= "\u214f" and ch not in _AS_THEY_ARE else ch for ch in text)


def _signs(text: str, array: bool) -> List[Node]:
    out: List[Node] = []
    for ch in text:
        if ch in _HIDDEN:
            continue
        if unicodedata.combining(ch):
            _combine(out, ch)
        elif array and ch in "&#":
            out.append(_COLUMN if ch == "&" else Gap(_WIDE))
        elif ch.isspace():
            out.append(Gap(_SPACES.get(ch, 0.5)))
        elif ch in BIG_SIGNS:
            out.append(Big(ch))
        else:
            out.append(Sym("...") if ch == "…" else sign(ch))
    return out


def _combine(out: List[Node], ch: str) -> None:
    """A mark typed after its letter."""
    last = out[-1] if out else None
    if not isinstance(last, Sym):
        out.append(Sym(ch))
        return
    one = unicodedata.normalize("NFC", last.text + ch)
    if ch in ACCENTS and not (len(one) == 1 and "Ѐ" <= one <= "ӿ"):
        out[-1] = Mark(ACCENTS[ch], Row((last,)))
    elif len(one) == 1:
        out[-1] = sign(one)
    elif ch in "\u0337\u0338":
        out[-1] = Mark("cancel", Row((last,)))
    else:
        out.append(Sym(ch))


# fonts whose letters are signs, by the codes Word keeps in U+F000..F0FF; "\0" is none
_SYMBOL = {0x20: " !∀#∃%&∋()∗+,−./0123456789:;<=>?≅ΑΒΧΔΕΦΓΗΙϑΚΛΜΝΟΠΘΡΣΤΥςΩΞΨΖ[∴]⊥_‾αβχδεφγηιϕκλμνοπθρστυϖωξψζ{|}∼",
           0xA0: "€ϒ′≤/∞ƒ♣♦♥♠↔←↑→↓°±″≥×∝∂•÷≠≡≈…⏐⎯↵ℵℑℜ℘⊗⊕∅∩∪⊃⊇⊄⊂⊆∈∉∠∇®©™∏√⋅¬∧∨⇔⇐⇑⇒⇓◊⟨®©™∑⎛⎜⎝⎡⎢⎣⎧⎨⎩⎪\0⟩∫⌠⎮⌡⎞⎟⎠⎤⎥⎦⎫⎬⎭"}
_WINGDINGS = {0x20: " ", 0x4A: "☺", 0x4C: "☹", 0x6C: "●", 0x6E: "■", 0x6F: "□", 0x71: "□", 0x72: "□", 0x75: "◆", 0x76: "❖", 0x77: "◆",
              0x9E: "·", 0x9F: "•", 0xA1: "○", 0xA7: "▪", 0xA8: "☐", 0xAB: "★", 0xD8: "➢", 0xDF: "←", 0xE0: "→", 0xE1: "↑", 0xE2: "↓",
              0xE7: "←", 0xE8: "→", 0xE9: "↑", 0xEA: "↓", 0xEF: "⇐", 0xF0: "⇒", 0xF3: "⇔", 0xFB: "✗", 0xFC: "✓", 0xFD: "☒", 0xFE: "☑"}
_FONTS: Dict[str, Dict[int, str]] = {
    "symbol": {start + i: ch for start, line in _SYMBOL.items() for i, ch in enumerate(line) if ch != "\0"},
    "wingdings": _WINGDINGS,
    "wingdings 2": {0x20: " ", 0x4F: "✗", 0x50: "✓", 0x51: "☒", 0x52: "☑", 0x97: "●", 0xA3: "☐"},
    "wingdings 3": {0x20: " "},
    "webdings": {0x20: " ", 0x61: "✓", 0x72: "✗"}}
UNKNOWN = "\ufffd"


def symbol(font: str, char: str) -> str:
    """The sign of a w:sym; one that nobody knows is reported as a letter no font has."""
    code = int(char, 16) if re.fullmatch(r"[0-9A-Fa-f]{1,6}", char) else 0
    signs = _FONTS.get(font.strip().lower())
    if signs is not None:
        return signs.get(code & 0xFF, UNKNOWN) if code < 0x100 or 0xF000 <= code <= 0xF0FF else UNKNOWN
    return chr(code) if 0x20 <= code < 0xD800 or 0xF900 <= code < 0xFFFE else UNKNOWN
