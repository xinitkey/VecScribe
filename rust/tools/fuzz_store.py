"""The titles Python and Rust make of random texts.

    python fuzz_store.py VECSCRIBE_REPOSITORY TITLES_PROGRAM [COUNT [SEED]]
"""

import json
import random
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(sys.argv[1]).resolve() / "src"))
from vecscribe.notebook import default_title  # noqa: E402

COUNT, SEED = int(sys.argv[3]) if len(sys.argv) > 3 else 5000, int(sys.argv[4]) if len(sys.argv) > 4 else 1
rnd = random.Random(SEED)
PIECES = ["# ", "## ", "####### ", "#", "> ", ">>", "- ", "* ", "+", "1. ", "12) ", "1.5 ", "٣. ", "١٢) ", "Ⅻ. ", "²) ", "![", "](", ")", "{w=5}", "[", "]", "(", "{", "}",
          "**", "_", "`", "~", "$", "|", "\\", " ", "  ", "\t", "\n", "\r\n", "\r", "\x0b", "\x1c", "\x1e", "\x1f", " ", "　", "\xa0", "слово", "Письмо", "word", "a.png",
          "…", ",", ".", ";", ":", "-", "я" * 70, "слово " * 15, "x" * 31 + " y", "🙂", "é"]


def text():
    return "".join(rnd.choice(PIECES) for _ in range(rnd.randint(0, 30)))


texts = [text() for _ in range(COUNT)]
ran = subprocess.run([sys.argv[2]], input="".join(json.dumps(t) + "\n" for t in texts).encode(), capture_output=True, check=True)
got = [json.loads(line) for line in ran.stdout.decode().splitlines()]
wrong = [(t, default_title(t), g) for t, g in zip(texts, got) if default_title(t) != g]
for t, a, b in wrong[:6]:
    print("DIFFERENT", json.dumps(t, ensure_ascii=False)[:300], "\n  python", json.dumps(a, ensure_ascii=False), "\n  rust  ", json.dumps(b, ensure_ascii=False))
print(f"{COUNT} texts, {len(wrong)} different titles")
sys.exit(bool(wrong) or len(got) != COUNT)
