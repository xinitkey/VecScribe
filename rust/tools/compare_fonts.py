"""Every shape of every font, and how near the letters stand: Python and Rust to the last bit.

    python compare_fonts.py VECSCRIBE_REPOSITORY SHAPES_PROGRAM
"""

import json
import subprocess
import sys
from pathlib import Path

ROOT = Path(sys.argv[1]).resolve()
sys.path.insert(0, str(ROOT / "src"))
from vecscribe.fonts import FontLibrary                              # noqa: E402
from vecscribe.layout import typeface as t                           # noqa: E402

library = FontLibrary(Path("no such folder"))
letters = set(t._SYMBOLS) | set(t._ALIASES) | set(t.EXPANSIONS) | set("語🙂 \n№")
for f in library.list():
    letters |= set(library.get(f.id).glyphs)
assert all(len(c) == 1 for c in letters)
text = "".join(sorted(letters))
got = json.loads(subprocess.run([sys.argv[2]], input=text.encode(), capture_output=True, check=True).stdout)
shapes = pairs = wrong = 0
for f in library.list():
    face = t.Typeface(library.chain(f.id))
    rust = got.pop(f.id)
    found = [(c, face.glyph(c)) for c in text]
    for c, g in found:
        want = None if g is None else [g.width, [[v for p in s for v in p] for s in g.strokes]]
        shapes += 1
        wrong += rust["shapes"][c] != want
    drawn = [g for _, g in found if g is not None]
    kerns = [[t.kern(a, b) for b in drawn] for a in drawn]
    pairs += sum(map(len, kerns))
    wrong += sum(x != y for p, q in zip(kerns, rust["kerns"]) for x, y in zip(p, q)) + (len(kerns) != len(rust["kerns"]))
    wrong += rust["missing"] != "".join(sorted(face.missing)) or rust["info"] != [f.name, f.glyphs, f.russian, f.license, f.source]
print(f"{len(text)} letters, {shapes} shapes and {pairs} pairs compared, {wrong} different, fonts only in Rust: {sorted(got)}")
sys.exit(bool(wrong or got))
