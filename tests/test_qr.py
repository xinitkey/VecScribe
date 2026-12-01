"""QR codes: the code itself, read back by a small reader, and the strokes that fill it."""

import hashlib
import math
import random

import numpy as np
import pytest

from vecscribe.document import DocumentError, qr
from vecscribe.document.qr import LEAST_MODULE, PEN, QUIET, draw_qr, encode, fill_modules, read_qr

# matrices that CoreImage of macOS reads: size, first figures of the sha256 of the packed modules
KNOWN = [
    ("1", "M", 21, "6cbeb2d8f72eef86"),
    ("01234567", "M", 21, "491543a4827ad14f"),
    ("HELLO WORLD", "Q", 21, "664143bf6c04f434"),
    ("https://example.org", "M", 25, "f157719e542a2c4d"),
    ("Привет, мир!", "L", 25, "c1a68d4f21d44a82"),
    ("Съешь ещё этих мягких французских булок", "H", 49, "dbd05d6fe775658a"),
    ("8" * 400, "Q", 61, "9ad9f0b781844054"),
    ("ABC-123 " * 20, "M", 45, "e9062db231bb1978"),
    ("line one\nline two", "H", 29, "4c1d2515ccb6db3d"),
    ("emoji 🙂", "Q", 21, "a0b1f5072dbbe2d4"),
    ("x" * 300, "M", 69, "640006a3de983154"),
    ("こんにちは世界", "M", 25, "ded404ccfe748a0f"),
    ("y = sin(x)" * 60, "L", 85, "4d8cbfabe21964e3"),
    ("z" * 2953, "L", 177, "da85dfee653a8fec"),
]


def digest(dark):
    return hashlib.sha256(np.packbits(dark).tobytes()).hexdigest()[:16]


@pytest.mark.parametrize("text, level, size, known", KNOWN)
def test_known_codes(text, level, size, known):
    dark = encode(text, level)
    assert dark.shape == (size, size) and digest(dark) == known


# ---- a reader -------------------------------------------------------------------------------- #
def read(dark):
    """(level, text), and every block has to be without an error."""
    size = len(dark)
    version = (size - 17) // 4
    bits = [dark[i, 8] for i in range(6)] + [dark[7, 8], dark[8, 8], dark[8, 7]] + [dark[8, 5 - i] for i in range(6)]
    second = [dark[8, size - 1 - i] for i in range(8)] + [dark[size - 7 + i, 8] for i in range(7)]
    assert bits == second and dark[size - 8, 8]
    value = sum(int(b) << i for i, b in enumerate(bits)) ^ 0x5412
    level, mask = {1: "L", 0: "M", 3: "Q", 2: "H"}[value >> 13], value >> 10 & 7
    assert value == qr._checked(value >> 10, 10, 0x537)
    # what is not data
    fixed = np.zeros((size, size), bool)
    fixed[6] = fixed[:, 6] = fixed[:9, :9] = fixed[:9, size - 8:] = fixed[size - 8:, :9] = True
    marks = qr._alignment(version)
    for y in marks:
        for x in marks:
            if (x, y) not in ((6, 6), (6, size - 7), (size - 7, 6)):
                fixed[y - 2:y + 3, x - 2:x + 3] = True
                assert dark[y, x] and not dark[y - 1, x - 1:x + 2].any() and dark[y - 2, x - 2:x + 3].all()
    if version > 6:
        fixed[:6, size - 11:size - 8] = fixed[size - 11:size - 8, :6] = True
        number = sum(int(dark[i // 3, size - 11 + i % 3]) << i for i in range(18))
        assert number == qr._checked(version, 12, 0x1F25)
    stream = []
    up, x = True, size - 1
    while x > 0:
        x -= x == 6
        for y in (range(size - 1, -1, -1) if up else range(size)):
            for c in (x, x - 1):
                if not fixed[y, c]:
                    flip = [(c + y) % 2, y % 2, c % 3, (c + y) % 3, (c // 3 + y // 2) % 2, c * y % 2 + c * y % 3,
                            (c * y % 2 + c * y % 3) % 2, ((c + y) % 2 + c * y % 3) % 2][mask] == 0
                    stream.append(int(dark[y, c]) ^ int(flip))
        up, x = not up, x - 2
    words = [int("".join(map(str, stream[i:i + 8])), 2) for i in range(0, len(stream) - 7, 8)]
    blocks, degree = qr._BLOCKS[level][version - 1], qr._CORRECTION[level][version - 1]
    short = len(words) // blocks - degree
    sizes = [short + (i >= blocks - len(words) % blocks) for i in range(blocks)]
    data = [[] for _ in sizes]
    it = iter(words)
    for i in range(short + 1):
        for block, n in zip(data, sizes):
            if i < n:
                block.append(next(it))
    check = [[] for _ in sizes]
    for _ in range(degree):
        for block in check:
            block.append(next(it))
    for d, c in zip(data, check):
        for root in range(degree):
            value = 0
            for word in d + c:
                value = qr._times(value, qr._POWER[root]) ^ word
            assert value == 0
    bits = "".join(f"{w:08b}" for d in data for w in d)
    mode, at = int(bits[:4], 2), 4

    def take(n):
        nonlocal at
        at += n
        return int(bits[at - n:at], 2)
    count = take({1: (10, 12, 14), 2: (9, 11, 13), 4: (8, 16, 16)}[mode][(version > 9) + (version > 26)])
    if mode == 4:
        return level, bytes(take(8) for _ in range(count)).decode("utf-8")
    if mode == 1:
        parts = [f"{take(3 * n + 1):0{n}d}" for n in [3] * (count // 3) + [count % 3] * (count % 3 > 0)]
        return level, "".join(parts)
    chars = "0123456789ABCDEFGHIJKLMNOPQRSTUVWXYZ $%*+-./:"
    pairs = [divmod(take(11), 45) for _ in range(count // 2)]
    return level, "".join(chars[a] + chars[b] for a, b in pairs) + (chars[take(6)] if count % 2 else "")


TEXTS = ["1", "0123456789", "000", "8" * 41, "HELLO WORLD", "A", "a", "https://example.org/?q=1&r=%20", "Привет, мир!", "Ёж — «иней»", "こんにちは",
         "مرحبا", "שלום", "🙂🚀", "a\nb\n\nc", "WIFI:T:WPA;S:Сеть;P:pa\\;ss;;", "x" * 100, "Я" * 150, "0" * 200, "ABC-123 " * 20, "x" * 500]


@pytest.mark.parametrize("level", "LMQH")
def test_what_is_encoded_is_read_back(level):
    for text in TEXTS:
        assert read(encode(text, level)) == (level, text)


@pytest.mark.parametrize("level", "LMQH")
def test_every_version_is_read_back_when_it_is_full(level):
    rnd = random.Random(7)
    for version in (*range(1, 12), 14, 15, 20, 21, 26, 27, 32, 33, 39, 40):
        most = qr._capacity(version, level) - (2 if version < 10 else 3)
        text = "".join(rnd.choice("abcdefg hijklm,.") for _ in range(most - 1)) + "z"
        dark = encode(text, level)
        assert len(dark) == 17 + 4 * version and read(dark) == (level, text)
        if version < 40:
            assert len(encode(text + "zzz", level)) > len(dark)


def test_the_example_of_the_standard():
    """ISO/IEC 18004, annex I: 01234567 as 1-M."""
    words = [0x10, 0x20, 0x0C, 0x56, 0x61, 0x80] + [0xEC, 0x11] * 5
    assert qr._with_correction(words, 1, "M")[16:] == [0xA5, 0x24, 0xD4, 0xC1, 0xED, 0x36, 0xC7, 0x87, 0x2C, 0x55]
    assert f"{qr._checked(0b00101, 10, 0x537) ^ 0x5412:015b}" == "100000011001110"
    assert f"{qr._checked(0b01000, 10, 0x537) ^ 0x5412:015b}" == "111011111000100"
    assert f"{qr._checked(7, 12, 0x1F25):018b}" == "000111110010010100"
    assert [qr._capacity(40, lv) - 3 for lv in "LMQH"] == [2953, 2331, 1663, 1273]
    assert qr._alignment(2) == [6, 18] and qr._alignment(7) == [6, 22, 38] and qr._alignment(32) == [6, 34, 60, 86, 112, 138]
    assert qr._alignment(40) == [6, 30, 58, 86, 114, 142, 170]


def test_the_largest_codes():
    assert len(encode("9" * 7089, "L")) == len(encode("A" * 4296, "L")) == len(encode("a" * 2953, "L")) == 177
    for text in ("9" * 7090, "A" * 4297, "a" * 2954, "я" * 1477, "x" * 100_000):
        with pytest.raises(DocumentError) as e:
            encode(text, "L")
        assert e.value.code == "qr_long" and e.value.values["most"] == 2953 and e.value.values["size"] == len(text.encode())
    with pytest.raises(DocumentError) as e:
        encode("")
    assert e.value.code == "qr_empty"


def test_a_better_level_is_taken_if_the_code_gets_no_larger():
    for text in TEXTS:
        plain, better = encode(text, "M"), encode(text, "M", better=True)
        assert len(plain) == len(better) and read(better)[1] == text and "MQH".index(read(better)[0]) >= 0
    assert read(encode("1", "M", better=True))[0] == "H" and read(encode("1", "M"))[0] == "M"


# ---- the block --------------------------------------------------------------------------------- #
@pytest.mark.parametrize("source, text, width, level", [
    ("https://example.org", "https://example.org", None, None), ("https://example.org\nwidth = 30", "https://example.org", 30, None),
    ("WIDTH=40 mm\nlevel=h\na\n\nb", "a\n\nb", 40, "H"), ("a\nwidth = 30\nb\nlevel = Q\n\n", "a\nwidth = 30\nb", None, "Q"),
    ("a = b\nwidth=30,5 мм", "a = b", 30.5, None), ("https://example.org/?width=3", "https://example.org/?width=3", None, None),
    ("  spaced  \r\n", "spaced", None, None), ("", "", None, None),
])
def test_the_content_and_the_settings(source, text, width, level):
    assert read_qr(source.encode()) == (text, width, level)


@pytest.mark.parametrize("line", ["level = X", "level =", "width = wide", "width = -3", "width = nan", "width = 1e9"])
def test_a_wrong_setting_is_refused(line):
    with pytest.raises(DocumentError) as e:
        read_qr(f"a\n{line}".encode())
    assert e.value.code == "qr_setting" and e.value.values["what"].split()[0] in ("level", "width")


def refused(text, width=140.0, height=180.0):
    with pytest.raises(DocumentError) as e:
        draw_qr(text.encode(), width, height)
    return e.value.code, e.value.values


def test_the_size():
    assert draw_qr(b"https://example.org", 140, 180)[1] == 30 == draw_qr(b"https://example.org\nwidth = 30", 140, 180)[1]
    assert draw_qr(b"https://example.org\nwidth = 50", 140, 180)[1] == 50
    assert draw_qr(b"https://example.org\nwidth = 50", 45, 40)[1] == 40
    assert refused("a\nwidth = 20") == ("qr_small", {"least": 21}) and draw_qr(b"a\nwidth = 21", 140, 180)[1] == 21
    code, values = refused("x" * 100 + "\nwidth = 30")
    assert code == "qr_small" and values == {"least": 35} and draw_qr(b"x" * 100 + b"\nwidth = 35", 140, 180)[1] == 35
    assert draw_qr(b"x" * 100, 140, 180)[1] == 35                   # nobody asked for 30
    assert refused("x" * 100, 30, 180) == ("qr_small", {"least": 35})
    assert refused("x" * 3000)[0] == "qr_long" and refused("я" * 100_000)[0] == "qr_long" and refused("\n\nwidth = 30")[0] == "qr_empty"


# ---- the ink -------------------------------------------------------------------------------------- #
def ink(strokes, side, pen=PEN, px=20):
    """What the pen leaves, as it would be seen: a disc along every stroke."""
    size = round(side * px)
    paper = np.zeros((size, size), bool)
    r = pen / 2 * px
    ys, xs = np.mgrid[-math.ceil(r):math.ceil(r) + 1, -math.ceil(r):math.ceil(r) + 1]
    ys, xs = ys[xs ** 2 + ys ** 2 <= r * r], xs[xs ** 2 + ys ** 2 <= r * r]
    for stroke in strokes:
        for (x0, y0), (x1, y1) in zip(stroke, stroke[1:]):
            for t in np.linspace(0, 1, max(2, math.ceil(math.hypot(x1 - x0, y1 - y0) * px / 2))):
                cx, cy = round((x0 + (x1 - x0) * t) * px), round((y0 + (y1 - y0) * t) * px)
                paper[np.clip(cy + ys, 0, size - 1), np.clip(cx + xs, 0, size - 1)] = True
    return paper


@pytest.mark.parametrize("text, width", [("https://example.org", 30), ("1", 21), ("Привет", 50), ("x" * 100, 35)])
def test_the_pen_blackens_the_dark_modules_and_no_others(text, width):
    strokes, side = draw_qr(f"{text}\nlevel = M\nwidth = {width}".encode(), 140, 180)
    dark = encode(text, "M")
    modules = len(dark) + 2 * QUIET
    module, px = side / modules, 20
    paper = ink(strokes, side)
    seen = np.zeros((modules, modules), bool)
    for y in range(modules):
        for x in range(modules):
            a, b = (np.s_[round((v + 0.25) * module * px):round((v + 0.75) * module * px)] for v in (y, x))
            share = paper[a, b].mean()
            assert share > 0.97 or share < 0.03, (x, y, share)
            seen[y, x] = share > 0.5
    assert (seen[QUIET:-QUIET, QUIET:-QUIET] == dark).all() and seen.sum() == dark.sum()
    quiet = round((QUIET * module - PEN / 2) * px)      # nothing is drawn around it
    assert not paper[:quiet].any() and not paper[:, :quiet].any() and not paper[-quiet:].any() and not paper[:, -quiet:].any()


def test_the_lines_are_even_and_the_pen_is_seldom_lifted():
    for text, module in (("https://example.org", 0.9), ("x" * 300, LEAST_MODULE), ("1", 2.0)):
        dark = encode(text)
        strokes = fill_modules(dark, module)
        rows = sorted({round(y, 6) for s in strokes for _, y in s})
        steps = {round(b - a, 4) for a, b in zip(rows, rows[1:])}
        assert max(steps) <= PEN + 1e-6 and len(steps) == 1
        runs = int((np.diff(np.pad(dark.astype(int), ((0, 0), (1, 1)))) == 1).sum())
        assert len(strokes) < 0.55 * runs
        for s in strokes:       # only along and across
            assert len(s) > 1 and all(a != b and (a[0] == b[0] or a[1] == b[1]) for a, b in zip(s, s[1:]))


def test_the_same_every_time():
    assert draw_qr("Привет".encode(), 140, 180) == draw_qr("Привет".encode(), 140, 180)
