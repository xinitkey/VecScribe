"""Questions, Python's answers, and what Rust says to them."""
import json, os, random, struct, subprocess, sys, time
from pathlib import Path
HERE = Path(__file__).resolve().parent
ROOT = str(HERE.parent.parent)
ENV = {**os.environ, "CARGO_TARGET_DIR": ROOT + "/target/agent-parts"}
BIN = os.environ.get("ANSWER_LINES") or ROOT + "/target/release/examples/parts_lines"

def bits(v): return struct.pack(">d", float(v)).hex()
def unbits(s): return struct.unpack(">d", bytes.fromhex(s))[0]

def run(name, questions, timeout=600):
    q, a = HERE / f"{name}.q.jsonl", HERE / f"{name}.a.jsonl"
    with open(q, "w", encoding="utf-8") as f:
        for one in questions: f.write(json.dumps(one, ensure_ascii=False) + "\n")
    began = time.time()
    r = subprocess.run([BIN, str(q), str(a)], capture_output=True, text=True, timeout=timeout)
    if r.returncode: raise SystemExit(f"{name}: parts_lines failed: {r.stderr[-2000:]}")
    out = [json.loads(line) for line in open(a, encoding="utf-8")]
    assert len(out) == len(questions)
    return out

def compare(name, questions, wants, show=10, key=lambda q: q):
    gots = run(name, questions)
    bad = [(q, w, g) for q, w, g in zip(questions, wants, gots) if w != g]
    print(f"{name}: {len(questions)} questions, {len(bad)} differ")
    for q, w, g in bad[:show]:
        print("  Q", str(key(q))[:300]); print("    python", str(w)[:300]); print("    rust  ", str(g)[:300])
    return bad
