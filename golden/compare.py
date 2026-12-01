"""How near one answer is to another.  Knows nothing of the program, so it can judge any other one.

exact   the same bytes
close   the same commands, numbers apart by no more than a step of the plotter
same    the same ink within a tenth of a millimetre, strokes in another order or direction
alike   the same tones: as much ink in every square of 3 mm (photos that are shaded)
"""

from __future__ import annotations

import json
import math
import re
from typing import Any, Dict, List, NamedTuple, Optional, Set, Tuple

import numpy as np

LEVELS = ("exact", "close", "same", "alike", "different")
STEP = 0.0101           # mm, the last figure of a coordinate
TOTALS = ("mm", "draw_mm", "travel_mm", "seconds")      # sums of many rounded numbers
INK = 0.1               # mm, ink that counts as the same
SQUARE = 3.0            # mm
_WORD = re.compile(r"([A-Z])(-?[\d.]+)")
Strokes = List[np.ndarray]


class Verdict(NamedTuple):
    level: str
    why: str = ""


def worst(*verdicts: Verdict) -> Verdict:
    return max(verdicts, key=lambda v: LEVELS.index(v.level), default=Verdict("exact"))


# ---- programs ------------------------------------------------------------------------------------ #
def programs(want: str, got: str) -> Verdict:
    if want == got:
        return Verdict("exact")
    a, b = want.splitlines(), got.splitlines()
    where = next((n for n, (x, y) in enumerate(zip(a, b), 1) if not _near(x, y)), min(len(a), len(b)) + 1)
    if len(a) == len(b) == where - 1:
        return Verdict("close", f"{sum(x != y for x, y in zip(a, b))} of {len(a)} lines apart by a step")
    first = f"line {where}: {_line(a, where)} / {_line(b, where)}"
    other = manners(a) ^ manners(b)
    if other:
        return Verdict("different", f"other commands or another order of them: {sorted(other)[:3]}; {first}")
    verdict = ink(drawn(want), drawn(got))
    return Verdict(verdict.level, f"{verdict.why}; {first}")


def manners(lines: List[str]) -> Set[Tuple[str, str]]:
    """What follows on what, wherever it is drawn: the pen is up before it travels, the speeds, the dwells, the end."""
    drawing: Set[Tuple[str, str]] = set()
    out, pen, up = ["begin"], "", ""
    for line in lines:
        if re.match(r"G1Z|M3S", line):
            pen, up = line, up or line
        shape = line if line == "G0X0Y0" else re.sub(r"[XY]-?[\d.]+", "", line)
        if pen != up and re.match(r"(G[01])?X", line):
            drawing.add(("drawing", shape))
        else:
            out.append(shape)
    return drawing | set(zip(out, out[1:] + ["end"]))


def _line(lines: List[str], number: int) -> str:
    return lines[number - 1] if number <= len(lines) else "(end)"


def _near(a: str, b: str) -> bool:
    if a == b:
        return True
    x, y = _WORD.findall(a), _WORD.findall(b)
    return [w[0] for w in x] == [w[0] for w in y] and all(abs(float(p[1]) - float(q[1])) <= STEP for p, q in zip(x, y))


def drawn(gcode: str) -> Strokes:
    """The strokes: what is moved over while the pen is not where it was put first."""
    pen = up = None
    at: Tuple[float, float] = (0.0, 0.0)
    out: List[List[Tuple[float, float]]] = []
    for line in gcode.splitlines():
        if re.match(r"G1Z|M3S", line):
            pen = line.split("F")[0]
            up = up or pen
            if pen != up:
                out.append([at])
        elif re.match(r"(G[01])?X", line):
            v = dict(_WORD.findall(line))
            at = (float(v["X"]), float(v["Y"]))
            if pen != up:
                out[-1].append(at)
    return [np.array(s) for s in out]


# ---- ink ------------------------------------------------------------------------------------------ #
def ink(a: Strokes, b: Strokes) -> Verdict:
    if not a or not b:
        return Verdict("exact" if len(a) == len(b) else "different", f"{len(a)} / {len(b)} strokes")
    la, lb = _length(a), _length(b)
    longer = abs(la - lb) / max(la, lb, 1.0)
    p, q = _samples(a), _samples(b)
    apart = max(_farthest(p, q), _farthest(q, p))
    said = f"{len(a)} / {len(b)} strokes, {la:.0f} / {lb:.0f} mm, ink up to {apart:.2f} mm away"
    if apart <= INK and longer <= 0.005:
        return Verdict("same", said)
    grey = _grey(p, q)
    said += f", tones {100 * grey:.1f} % apart"
    return Verdict("alike" if grey <= 0.05 and longer <= 0.02 else "different", said)


def _length(strokes: Strokes) -> float:
    return float(sum(np.hypot(*np.diff(s, axis=0).T).sum() for s in strokes))


def _samples(strokes: Strokes, every: float = 0.1) -> np.ndarray:
    """Points along the ink."""
    out = []
    for s in strokes:
        out.append(s[:1])
        for p, q in zip(s, s[1:]):
            n = max(1, math.ceil(math.dist(p, q) / every))
            out.append(p + (q - p) * (np.arange(1, n + 1) / n)[:, None])
    return np.concatenate(out)


def _farthest(p: np.ndarray, q: np.ndarray, cell: float = 0.5) -> float:
    """How far a point of p may be from the nearest one of q; no more than is worth knowing."""
    def keys(points: np.ndarray, dx: int = 0, dy: int = 0) -> np.ndarray:
        k = np.floor(points / cell).astype(np.int64) + (dx, dy)
        return k[:, 0] * 1_000_003 + k[:, 1]
    of_q = keys(q)
    order = np.argsort(of_q, kind="stable")
    of_q, q = of_q[order], q[order]
    best = np.full(len(p), 9.99)
    for dx in (-1, 0, 1):
        for dy in (-1, 0, 1):
            k = keys(p, dx, dy)
            lo, hi = np.searchsorted(of_q, k, "left"), np.searchsorted(of_q, k, "right")
            for n in range(int((hi - lo).max(initial=0))):
                some = np.flatnonzero(lo + n < hi)
                best[some] = np.minimum(best[some], np.hypot(*(p[some] - q[lo[some] + n]).T))
    return float(best.max(initial=0.0))


def _grey(p: np.ndarray, q: np.ndarray) -> float:
    lo = np.minimum(p.min(0), q.min(0))
    shape = np.ceil((np.maximum(p.max(0), q.max(0)) - lo) / SQUARE).astype(int) + 1
    a, b = (np.histogram2d(*((x - lo) / SQUARE).T, bins=shape, range=[(0, shape[0]), (0, shape[1])])[0] for x in (p, q))
    return float(np.abs(a - b).sum() / max(a.sum(), b.sum()))


# ---- everything else -------------------------------------------------------------------------------- #
def values(want: Any, got: Any, where: str = "", exact: bool = False) -> Verdict:
    """JSON; the text of a refusal is not compared, its code is."""
    if isinstance(want, bool) or isinstance(got, bool) or not isinstance(want, (int, float)) or not isinstance(got, (int, float)):
        if isinstance(want, dict) and isinstance(got, dict):
            said = {"message"} if "code" in want else {"why"} if where.endswith(".values") else set()    # words of other packages
            keys = {*want, *got} - said
            return worst(*(values(want.get(k), got.get(k), f"{where}.{k}") for k in sorted(keys)))
        if isinstance(want, list) and isinstance(got, list) and len(want) == len(got):
            return worst(*(values(x, y, f"{where}[{n}]") for n, (x, y) in enumerate(zip(want, got))))
        return Verdict("exact") if want == got and type(want) is type(got) else Verdict("different", f"{where}: {_short(want)} / {_short(got)}")
    if want == got:
        return Verdict("exact")
    summed = where.rpartition(".")[2] in TOTALS
    near = abs(want - got) <= (0.02 + 5e-4 * abs(want) if summed else max(STEP, 1e-9 * abs(want))) and not isinstance(want, int)
    return Verdict("close" if near else "different", f"{where}: {want} / {got}")


def _short(value: Any) -> str:
    text = json.dumps(value, ensure_ascii=False)
    return text if len(text) < 120 else text[:120] + "..."


def typefaces(want: str, got: str) -> Verdict:
    """Fonts of strokes, letter by letter; a unit is a thousandth of the letters' size."""
    if want == got:
        return Verdict("exact")
    a, b = json.loads(want), json.loads(got)
    heads = values({k: v for k, v in a.items() if k != "glyphs"}, {k: v for k, v in b.items() if k != "glyphs"})
    letters = values(sorted(a["glyphs"]), sorted(b["glyphs"]), "letters")
    out = [heads, letters]
    for ch in sorted(set(a["glyphs"]) & set(b["glyphs"])):
        p, q = ([np.array(s, float).reshape(-1, 2) for s in f["glyphs"][ch]] for f in (a, b))
        if len(p) == len(q) and all(x.shape == y.shape and np.abs(x - y).max() <= 1.01 for x, y in zip(p, q)):
            out.append(Verdict("exact" if all((x == y).all() for x, y in zip(p, q)) else "close", ch))
        else:
            v = ink([s / 100 for s in p], [s / 100 for s in q])         # as if they were 10 mm high
            out.append(Verdict(v.level, f"{ch}: {v.why}"))
    return worst(*out)


def files(want: Dict[str, str], got: Dict[str, str]) -> Verdict:
    """All the files of a case."""
    if set(want) != set(got):
        return Verdict("different", f"other files: {sorted(set(want) ^ set(got))[:4]}")
    out = []
    for name in want:
        a, b = want[name], got[name]
        v = Verdict("exact") if a == b else (
            programs(a, b) if name.endswith(".gcode") else typefaces(a, b) if name.endswith(".strokefont")
            else values([json.loads(x) for x in a.splitlines()], [json.loads(x) for x in b.splitlines()]) if name.endswith(".jsonl")
            else values(json.loads(a)["answer"], json.loads(b)["answer"]))
        out.append(Verdict(v.level, f"{name}: {v.why}" if v.why else ""))
    # what follows from the programs is as near as they are
    ink_level = worst(*(v for v, name in zip(out, want) if name.endswith((".gcode", ".strokefont"))))
    found = worst(*out)
    if found.level == "different" and ink_level.level in ("same", "alike") and _only_counts(want, got):
        return ink_level
    return found


def _only_counts(want: Dict[str, str], got: Dict[str, str]) -> bool:
    """Nothing differs but how long and how many the strokes of the sheets, and of what is left of them, are."""
    for name in want:
        if name.endswith(".json"):
            a, b = json.loads(want[name])["answer"], json.loads(got[name])["answer"]
            counts = {k: 0 for k in ("sheets", "rest") if k in a}
            if any(len(a[k]) != len(b.get(k, ())) for k in counts):
                return False
            if values({**a, **counts}, {**b, **counts}).level == "different":
                return False
        elif not name.endswith((".gcode", ".strokefont")) and files({name: want[name]}, {name: got[name]}).level == "different":
            return False
    return True


def rank(level: str, allowed: Optional[str]) -> bool:
    return LEVELS.index(level) <= LEVELS.index(allowed or "exact")
