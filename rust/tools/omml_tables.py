"""Unicode tables the OMML reader needs, as Python's unicodedata has them."""
import sys, unicodedata as u

def ranges(pred):
    out, start = [], None
    for cp in range(0x110000):
        ok = pred(cp)
        if ok and start is None:
            start = cp
        if not ok and start is not None:
            out.append((start, cp - 1)); start = None
    if start is not None:
        out.append((start, 0x10FFFF))
    return out

combining = ranges(lambda cp: u.combining(chr(cp)) != 0)

# NFC(c + m) is one character: c begins as some composed character does, m is any mark
marks = [chr(cp) for cp in range(0x110000) if u.combining(chr(cp))]
starts = set()
for cp in range(0x110000):
    if 0xD800 <= cp <= 0xDFFF:
        continue
    d = u.normalize("NFD", chr(cp))
    if len(d) > 1:
        starts.add(d[0])
bases = [chr(cp) for cp in range(0x110000) if not 0xD800 <= cp <= 0xDFFF and u.normalize("NFD", chr(cp))[:1] in starts]
compose = set()
for c in bases:
    for m in marks:
        one = u.normalize("NFC", c + m)
        if len(one) == 1:
            compose.add((ord(c), ord(m), ord(one)))
upright = []
for cp in list(range(0x1D400, 0x1D800)) + list(range(0x3D0, 0x3F6)) + list(range(0x2100, 0x2150)):
    ch = chr(cp)
    if ch in "ℂℕℚℝℤℏℓℵ№™℠℗℡" and 0x2100 <= cp <= 0x214F:
        continue
    k = u.normalize("NFKC", ch)
    if k != ch:
        upright.append((cp, k))

def rs(s):
    return "".join(c if 0x20 <= ord(c) < 0x7f and c not in '"\\' else f"\\u{{{ord(c):x}}}" for c in s)

print(f"//! Made by tools/omml_tables.py from the unicodedata of Python {sys.version.split()[0]} (Unicode {u.unidata_version}).")
print()
print("/// Characters of a combining class other than 0: `unicodedata.combining`, first and last of every run.")
print("#[rustfmt::skip]")
print("pub(crate) static COMBINING: &[(u32, u32)] = &[")
print("    " + " ".join(f"(0x{a:x}, 0x{b:x})," for a, b in combining))
print("];")
print()
print("/// A character and a mark that NFC makes one character of, and that character; sorted.")
print("#[rustfmt::skip]")
print("pub(crate) static COMPOSED: &[(u32, u32, u32)] = &[")
print("    " + " ".join(f"(0x{c:x}, 0x{m:x}, 0x{x:x})," for c, m, x in sorted(compose)))
print("];")
print()
print("/// What NFKC makes of the letters of mathematics and the letterlike signs `_upright` changes; sorted.")
print("#[rustfmt::skip]")
print("pub(crate) static UPRIGHT: &[(u32, &str)] = &[")
print("    " + " ".join(f'(0x{c:x}, "{rs(k)}"),' for c, k in sorted(upright)))
print("];")
print(len(combining), len(compose), len(upright), file=sys.stderr)
