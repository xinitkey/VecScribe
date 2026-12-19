"""Does the differential fuzzing see a fault?  Builds the answering example with one fault, runs a short fuzz, puts the file back."""
from pathlib import Path
import os
import subprocess

ROOT = Path(__file__).resolve().parents[2]
CRATE = str(ROOT / "crates/text")
ENV = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target/agent-text"))
HERE = os.path.dirname(os.path.abspath(__file__))
PY = os.path.join(HERE, "..", "v310", "bin", "python")

FAULTS = [
    ("writer.rs", "'\\\\' | '`' | '*' | '_' | '[' | ']' | '~' | '$'", "'\\\\' | '`' | '*' | '_' | '[' | ']' | '~'"),
    ("picture.rs", "const SETTING_LENGTH: usize = 80;", "const SETTING_LENGTH: usize = 81;"),
    ("markdown.rs", "const MAX_FORMULA: usize = 60;", "const MAX_FORMULA: usize = 61;"),
    ("inline.rs", "let own = (length - 1) / 2;", "let own = length / 2;"),
    ("tables.rs", "let header = usize::from(!options.contains(&\"noheader\"));", "let header = 1;"),
]

for name, before, after in FAULTS:
    path = os.path.join(CRATE, "src", name)
    original = open(path, encoding="utf-8").read()
    assert original.count(before) == 1, before
    open(path, "w", encoding="utf-8").write(original.replace(before, after))
    try:
        subprocess.run(["cargo", "build", "-q", "-p", "vecscribe-text", "--example", "text_lines"], cwd=CRATE, env=ENV, check=True)
    finally:
        open(path, "w", encoding="utf-8").write(original)
    run = subprocess.run([PY, os.path.join(HERE, "fuzz.py"), "21", "20000"], env=dict(os.environ, SHOW="0"), capture_output=True, text=True)
    print(name, after[:50], "->", run.stdout.strip().splitlines()[0][:110], flush=True)
subprocess.run(["cargo", "build", "-q", "-p", "vecscribe-text", "--example", "text_lines"], cwd=CRATE, env=ENV, check=True)
