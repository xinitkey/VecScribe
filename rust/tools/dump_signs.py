"""The signs Typeface draws itself, what stands in for what, and what is written out: crates/fonts/data/signs.json.

    python dump_signs.py VECSCRIBE_REPOSITORY FILE

The numbers are those of the Python version to the last bit, so that arcs are the same on every computer.
"""

import json
import sys
from pathlib import Path

sys.path.insert(0, str(Path(sys.argv[1]).resolve() / "src"))
from vecscribe.layout import typeface as t  # noqa: E402

signs = {ch: [[float(v) for p in s for v in p] for s in strokes] for ch, strokes in t._SYMBOLS.items()}
data = {"signs": signs, "instead": t._ALIASES, "written_out": t.EXPANSIONS, "superscripts": t.SUPERSCRIPTS, "subscripts": t.SUBSCRIPTS}
lines = [f" {json.dumps(part)}: {{\n" + ",\n".join(f"  {json.dumps(k, ensure_ascii=True)}: {json.dumps(v, separators=(',', ':'))}" for k, v in of.items()) + "\n }"
         for part, of in data.items()]
Path(sys.argv[2]).write_text("{\n" + ",\n".join(lines) + "\n}\n", "utf-8")
print({k: len(v) for k, v in data.items()})
