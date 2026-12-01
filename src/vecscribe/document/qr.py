"""QR codes (ISO/IEC 18004, model 2) and the strokes a pen fills them with."""

from __future__ import annotations

import math
import re
from typing import Dict, List, NamedTuple, Optional, Tuple

import numpy as np

from .model import DocumentError

Stroke = List[Tuple[float, float]]

LEVELS = "LMQH"                 # 7, 15, 25 and 30 % may be damaged
WIDTH = 30.0                    # mm, with the quiet zone
QUIET = 4                       # modules that stay free on every side
PEN = 0.45                      # mm, the line of a pen: the rows that blacken a module are no further apart
LEAST_MODULE = 0.7              # mm; smaller ones run into each other
RETRACE = 6.0                   # mm drawn a second time rather than lifting the pen
MAX_TEXT = 7089                 # figures in the largest code
# per version 1..40: codewords of error correction in a block, and how many blocks there are
_CORRECTION: Dict[str, Tuple[int, ...]] = {
    "L": (7, 10, 15, 20, 26, 18, 20, 24, 30, 18, 20, 24, 26, 30, 22, 24, 28, 30, 28, 28,
          28, 28, 30, 30, 26, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30),
    "M": (10, 16, 26, 18, 24, 16, 18, 22, 22, 26, 30, 22, 22, 24, 24, 28, 28, 26, 26, 26,
          26, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28, 28),
    "Q": (13, 22, 18, 26, 18, 24, 18, 22, 20, 24, 28, 26, 24, 20, 30, 24, 28, 28, 26, 30,
          28, 30, 30, 30, 30, 28, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30),
    "H": (17, 28, 22, 16, 22, 28, 26, 26, 24, 28, 24, 28, 22, 24, 24, 30, 28, 28, 26, 28,
          30, 24, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30, 30)}
_BLOCKS: Dict[str, Tuple[int, ...]] = {
    "L": (1, 1, 1, 1, 1, 2, 2, 2, 2, 4, 4, 4, 4, 4, 6, 6, 6, 6, 7, 8,
          8, 9, 9, 10, 12, 12, 12, 13, 14, 15, 16, 17, 18, 19, 19, 20, 21, 22, 24, 25),
    "M": (1, 1, 1, 2, 2, 4, 4, 4, 5, 5, 5, 8, 9, 9, 10, 10, 11, 13, 14, 16,
          17, 17, 18, 20, 21, 23, 25, 26, 28, 29, 31, 33, 35, 37, 38, 40, 43, 45, 47, 49),
    "Q": (1, 1, 2, 2, 4, 4, 6, 6, 8, 8, 8, 10, 12, 16, 12, 17, 16, 18, 21, 20,
          23, 23, 25, 27, 29, 34, 34, 35, 38, 40, 43, 45, 48, 51, 53, 56, 59, 62, 65, 68),
    "H": (1, 1, 2, 4, 4, 4, 5, 6, 8, 8, 11, 11, 16, 16, 18, 16, 19, 21, 25, 25,
          25, 34, 30, 32, 35, 37, 40, 42, 45, 48, 51, 54, 57, 60, 63, 66, 70, 74, 77, 81)}
_FORMAT = {"L": 1, "M": 0, "Q": 3, "H": 2}
_ALPHANUMERIC = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:"


class QrText(NamedTuple):
    text: str
    width: Optional[float]      # mm
    level: Optional[str]


def read_qr(data: bytes) -> QrText:
    """The options are the first or the last lines, what stands between them is the content."""
    return read_qr_with_align(data)[0]


def read_qr_with_align(data: bytes) -> Tuple[QrText, str]:
    """Also the side of the sheet it stands at."""
    if len(data) > 4 * MAX_TEXT:
        raise _too_long(len(data), "L")
    lines = [line.strip() for line in data.decode("utf-8", "replace").split("\n")]
    options: List[Tuple[str, str]] = []
    for end in (0, -1):
        while lines and (not lines[end] or _option(lines[end])):
            options += [found] if (found := _option(lines.pop(end))) else []
    width = level = None
    align = "center"
    for key, value in options:
        if key == "align":
            align = value.lower()
            continue
        if key == "level" and len(value) == 1 and value.upper() in LEVELS:
            level = value.upper()
        elif key == "width" and re.fullmatch(r"\d{1,4}([.,]\d{1,6})?\s*(mm|мм)?", value):
            width = float(re.match(r"[\d.,]+", value).group().replace(",", "."))
        else:
            raise DocumentError(f"QR code: unknown setting: {key} = {value[:40]}", "qr_setting", what=f"{key} = {value[:40]}")
    return QrText("\n".join(lines), width, level), align


def _option(line: str) -> Optional[Tuple[str, str]]:
    key, sign, value = line[:80].partition("=")
    key, value = key.strip().lower(), value.strip()
    known = key in ("width", "level") or key == "align" and value.lower() in ("left", "center", "right")
    return (key, value) if sign and known else None


def _too_long(size: int, level: str) -> DocumentError:
    most = (8 * _capacity(40, level) - 20) // 8
    return DocumentError(f"too much text for a QR code: {size} bytes, {most} fit", "qr_long", size=size, most=most)


def draw_qr(data: bytes, width: float, height: float, side: Optional[float] = None) -> Tuple[List[Stroke], float]:
    """Strokes in mm from the corner of the quiet zone, and the side of the square; within the room."""
    return draw_qr_with_least(data, width, height, side)[:2]


def draw_qr_with_least(data: bytes, width: float, height: float, side: Optional[float] = None) -> Tuple[List[Stroke], float, float]:
    """Also the least side a pen can draw."""
    text, asked, level = read_qr(data)
    dark = encode(text, level or "M", level is None)
    modules = len(dark) + 2 * QUIET
    least = math.ceil(modules * LEAST_MODULE - 1e-6)
    side = min(width, height, side or asked or max(WIDTH, least))
    if side < modules * LEAST_MODULE - 1e-6:
        raise DocumentError(f"the squares of this QR code would be too small for a pen: it has to be at least {least} mm wide",
                            "qr_small", least=least)
    return fill_modules(dark, side / modules), side, float(least)


# ---- strokes ------------------------------------------------------------------------------- #
def fill_modules(dark: np.ndarray, module: float) -> List[Stroke]:
    """Rows of dark modules filled line by line; the pen goes on into the row below where it can."""
    lines = max(1, math.ceil(module / PEN - 1e-9))
    inset = min(PEN, 0.8 * module) / 2
    runs: List[List[Tuple[float, float]]] = []
    for row in dark:
        edges = np.flatnonzero(np.diff(np.concatenate(([0], row.astype(np.int8), [0]))))
        runs.append([((a + QUIET) * module + inset, (b + QUIET) * module - inset) for a, b in zip(edges[::2], edges[1::2])])
    left = [list(r) for r in runs]
    out: List[Stroke] = []

    def level(row: int, line: int) -> float:
        return (row + QUIET + (line + 0.5) / lines) * module

    for first in range(len(runs)):
        while left[first]:
            row, run = first, left[first].pop(0)
            x, path = run[0], []            # type: ignore[var-annotated]
            while True:
                for line in range(lines):
                    y, other = level(row, line), run[1] if x == run[0] else run[0]
                    path += [(x, y), (other, y)]
                    x = other
                below = [(abs(x - start), start, r) for r in (left[row + 1] if row + 1 < len(runs) else [])
                         if r[0] <= run[1] and r[1] >= run[0] for start in r]
                if not below or min(below)[0] > RETRACE:
                    break
                _, start, following = min(below)
                across = min(max(start, run[0]), run[1])        # where the pen may go down and stay on black
                path += [(across, level(row, lines - 1)), (across, level(row + 1, 0))]
                left[row + 1].remove(following)
                row, run, x = row + 1, following, start
            out.append([p for i, p in enumerate(path) if not i or p != path[i - 1]])
    return out


# ---- the code ------------------------------------------------------------------------------- #
def encode(text: str, level: str = "M", better: bool = False) -> np.ndarray:
    """The modules, True is dark.  better: a higher level if the code gets no larger by it."""
    if not text:
        raise DocumentError("the QR code has nothing to say", "qr_empty")
    mode, count, bits = _bits(text[:MAX_TEXT + 1])
    version = next((v for v in range(1, 41) if _length(mode, count, len(bits), v) <= 8 * _capacity(v, level)), 0)
    if not version or len(text) > MAX_TEXT:
        raise _too_long(len(text.encode("utf-8", "replace")), level)
    if better:
        level = [lv for lv in LEVELS[LEVELS.index(level):] if _length(mode, count, len(bits), version) <= 8 * _capacity(version, lv)][-1]
    room = 8 * _capacity(version, level)
    stream = f"{mode:04b}{count:0{_count_bits(mode, version)}b}{bits}"
    stream += "0" * min(4, room - len(stream))
    stream += "0" * (-len(stream) % 8)
    words = [int(stream[i:i + 8], 2) for i in range(0, len(stream), 8)]
    words += [(0xEC, 0x11)[i % 2] for i in range(room // 8 - len(words))]
    return _matrix(_with_correction(words, version, level), version, level)


def _bits(text: str) -> Tuple[int, int, str]:
    """(mode, number of characters, what stands after them)"""
    if re.fullmatch(r"[0-9]+", text):
        parts = [text[i:i + 3] for i in range(0, len(text), 3)]
        return 1, len(text), "".join(f"{int(p):0{3 * len(p) + 1}b}" for p in parts)
    if all(c in _ALPHANUMERIC for c in text):
        at = [_ALPHANUMERIC.index(c) for c in text]
        pairs = "".join(f"{a * 45 + b:011b}" for a, b in zip(at[::2], at[1::2]))
        return 2, len(text), pairs + (f"{at[-1]:06b}" if len(at) % 2 else "")
    data = text.encode("utf-8", "replace")
    return 4, len(data), "".join(f"{b:08b}" for b in data)


def _count_bits(mode: int, version: int) -> int:
    return {1: (10, 12, 14), 2: (9, 11, 13), 4: (8, 16, 16)}[mode][(version > 9) + (version > 26)]


def _length(mode: int, count: int, bits: int, version: int) -> float:
    width = _count_bits(mode, version)
    return 4 + width + bits if count < 1 << width else math.inf


def _raw_modules(version: int) -> int:
    """Modules that carry data and their correction."""
    n = (16 * version + 128) * version + 64
    if version > 1:
        marks = version // 7 + 2
        n -= (25 * marks - 10) * marks - 55 + (36 if version > 6 else 0)
    return n


def _capacity(version: int, level: str) -> int:
    """Codewords of data."""
    return _raw_modules(version) // 8 - _CORRECTION[level][version - 1] * _BLOCKS[level][version - 1]


def _field() -> Tuple[List[int], List[int]]:
    """Powers of 2 modulo x^8 + x^4 + x^3 + x^2 + 1, and the logarithms."""
    power, log, value = [0] * 512, [0] * 256, 1
    for i in range(255):
        power[i] = power[i + 255] = value
        log[value] = i
        value = value << 1 ^ (0x11D if value & 0x80 else 0)
    return power, log


_POWER, _LOG = _field()


def _times(a: int, b: int) -> int:
    return _POWER[_LOG[a] + _LOG[b]] if a and b else 0


def _divisor(degree: int) -> List[int]:
    """(x - 1)(x - 2)(x - 4)... without its highest term, highest first."""
    out = [0] * (degree - 1) + [1]
    for i in range(degree):
        out = [_times(c, _POWER[i]) ^ (out[j + 1] if j + 1 < degree else 0) for j, c in enumerate(out)]
    return out


def _remainder(data: List[int], divisor: List[int]) -> List[int]:
    out = [0] * len(divisor)
    logs = [_LOG[d] for d in divisor]
    for b in data:
        factor = b ^ out.pop(0)
        out.append(0)
        if factor:
            lead = _LOG[factor]
            out = [c ^ _POWER[lead + g] for c, g in zip(out, logs)]
    return out


def _with_correction(words: List[int], version: int, level: str) -> List[int]:
    """The codewords of all blocks, interleaved."""
    blocks, degree = _BLOCKS[level][version - 1], _CORRECTION[level][version - 1]
    raw = _raw_modules(version) // 8
    short, few = raw // blocks - degree, blocks - raw % blocks      # length of the short blocks, and how many are short
    divisor = _divisor(degree)
    data: List[List[int]] = []
    at = 0
    for i in range(blocks):
        size = short + (i >= few)
        data.append(words[at:at + size])
        at += size
    correction = [_remainder(block, divisor) for block in data]
    out = [block[i] for i in range(short + 1) for block in data if i < len(block)]
    return out + [block[i] for i in range(degree) for block in correction]


def _alignment(version: int) -> List[int]:
    if version == 1:
        return []
    n, size = version // 7 + 2, 17 + 4 * version
    step = 26 if version == 32 else (version * 8 + n * 3 + 5) // (n * 4 - 4) * 2
    return [6] + [size - 7 - i * step for i in range(n - 2, -1, -1)]


def _checked(value: int, bits: int, polynomial: int) -> int:
    """The value followed by its check bits (BCH)."""
    rest = value
    for _ in range(bits):
        rest = rest << 1 ^ (rest >> (bits - 1)) * polynomial
    return value << bits | rest


def _matrix(words: List[int], version: int, level: str) -> np.ndarray:
    size = 17 + 4 * version
    dark = np.zeros((size, size), bool)
    fixed = np.zeros((size, size), bool)

    def square(x: int, y: int, reach: int, rings: Tuple[int, ...]) -> None:
        for dy in range(-reach, reach + 1):
            for dx in range(-reach, reach + 1):
                if 0 <= x + dx < size and 0 <= y + dy < size:
                    dark[y + dy, x + dx] = max(abs(dx), abs(dy)) in rings
                    fixed[y + dy, x + dx] = True

    dark[6], dark[:, 6] = np.arange(size) % 2 == 0, np.arange(size) % 2 == 0
    fixed[6] = fixed[:, 6] = True
    for x, y in ((3, 3), (size - 4, 3), (3, size - 4)):
        square(x, y, 4, (0, 1, 3))
    marks = _alignment(version)
    for y in marks:
        for x in marks:
            if (x, y) not in ((6, 6), (6, size - 7), (size - 7, 6)):
                square(x, y, 2, (0, 2))
    fixed[:9, 8] = fixed[8, :9] = fixed[8, size - 8:] = fixed[size - 8:, 8] = True
    if version > 6:
        number = _checked(version, 12, 0x1F25)
        for i in range(18):
            a, b = size - 11 + i % 3, i // 3
            dark[a, b] = dark[b, a] = number >> i & 1
            fixed[a, b] = fixed[b, a] = True
    stream = [w >> i & 1 for w in words for i in range(7, -1, -1)]
    at = 0
    for right in range(size - 1, 0, -2):
        right -= right <= 6
        up = (right + 1) & 2 == 0
        for step in range(size):
            y = size - 1 - step if up else step
            for x in (right, right - 1):
                if not fixed[y, x] and at < len(stream):
                    dark[y, x] = stream[at]
                    at += 1
    best: Optional[Tuple[int, np.ndarray]] = None
    for number, mask in enumerate(_masks(size)):
        masked = dark ^ (mask & ~fixed)
        _write_format(masked, _checked(_FORMAT[level] << 3 | number, 10, 0x537) ^ 0x5412)
        worse = _penalty(masked)
        if best is None or worse < best[0]:
            best = worse, masked
    assert best
    return best[1]


def _masks(size: int) -> List[np.ndarray]:
    y, x = np.mgrid[:size, :size]
    product = x * y
    return [m == 0 for m in ((x + y) % 2, y % 2, x % 3, (x + y) % 3, (x // 3 + y // 2) % 2, product % 2 + product % 3,
                             (product % 2 + product % 3) % 2, ((x + y) % 2 + product % 3) % 2)]


def _write_format(dark: np.ndarray, bits: int) -> None:
    size = len(dark)
    b = [bool(bits >> i & 1) for i in range(15)]
    for i in range(6):
        dark[i, 8], dark[8, i] = b[i], b[14 - i]
    dark[7, 8], dark[8, 8], dark[8, 7] = b[6], b[7], b[8]
    for i in range(8):
        dark[8, size - 1 - i] = b[i]
    for i in range(8, 15):
        dark[size - 15 + i, 8] = b[i]
    dark[size - 8, 8] = True


def _penalty(dark: np.ndarray) -> int:
    """How hard the code is to read."""
    score, size = 0, len(dark)
    finder = np.array([1, 0, 1, 1, 1, 0, 1, 0, 0, 0, 0], bool)
    for grid in (dark, dark.T):
        # rows end to end, parted by what is neither dark nor light
        flat = np.concatenate([grid.astype(np.int8), np.full((size, 1), 2, np.int8)], axis=1).ravel()
        ends = np.flatnonzero(np.diff(flat)) + 1
        lengths = np.diff(np.concatenate(([0], ends, [len(flat)])))
        score += int((lengths[lengths >= 5] - 2).sum())
        windows = np.lib.stride_tricks.sliding_window_view(grid, len(finder), axis=1)
        score += 40 * int((windows == finder).all(axis=2).sum() + (windows == finder[::-1]).all(axis=2).sum())
    same = (dark[:-1, :-1] == dark[1:, :-1]) & (dark[:-1, :-1] == dark[:-1, 1:]) & (dark[:-1, :-1] == dark[1:, 1:])
    return score + 3 * int(same.sum()) + 10 * int(abs(int(dark.sum()) * 20 - size * size * 10) // (size * size))
