"""Deliberate faults, one at a time: does a test catch each?  The file is put back after every one."""
from pathlib import Path
import os
import subprocess
import sys

ROOT = Path(__file__).resolve().parents[2]
CRATE = str(ROOT / "crates/text")
ENV = dict(os.environ, CARGO_TARGET_DIR=str(ROOT / "target/agent-text"))

FAULTS = [
    ("chars.rs", "c.is_whitespace() || ('\\x1c'..='\\x1f').contains(&c)", "c.is_whitespace()", "\\x1c-\\x1f are no spaces"),
    ("inline.rs", "at > begin && is_word(chars[at - 1]))", "at > begin && is_space(chars[at - 1]))", "_ inside a word opens italics"),
    ("markdown.rs", "skip_upto(without_margin(line), 6, |c| c == '#')", "skip_upto(without_margin(line), 7, |c| c == '#')", "7 # make a heading"),
    ("formula.rs", "const MOST_FENCES: usize = 30;", "const MOST_FENCES: usize = 29;", "29 fences one in the other"),
    ("latex.rs", "const MAX_DEPTH: usize = 40;", "const MAX_DEPTH: usize = 41;", "41 rows one in the other"),
    ("tables.rs", "(false, true) => Align::Right,", "(false, true) => Align::Left,", "--: is not right"),
    ("writer.rs", "'\\\\' | '`' | '*' | '_' | '[' | ']' | '~' | '$'", "'\\\\' | '`' | '*' | '_' | '[' | ']' | '~'", "$ is not escaped"),
    ("plain.rs", "let last = inside.char_indices().next_back()?.0;", "let last = inside.char_indices().next()?.0;", "the first space, not the last"),
    ("qr.rs", "skip_upto(value, 4, is_decimal);", "skip_upto(value, 5, is_decimal);", "5 figures of a width"),
    ("picture.rs", "const SETTING_LENGTH: usize = 80;", "const SETTING_LENGTH: usize = 81;", "81 letters of a setting"),
    ("formula.rs", "SymKind::Punct | SymKind::Func => (\"\", \" \"),", "SymKind::Punct | SymKind::Func => (\"\", \"\"),", "no space after a comma"),
    ("markdown.rs", "const MAX_FORMULA: usize = 60;", "const MAX_FORMULA: usize = 61;", "61 lines of a formula"),
    ("latex.rs", "is_figure(self.peek()) && before", "!self.peek().is_empty() && before", "a comma before any token is decimal"),
    ("golden.rs", "format!(\"{value:.6}\")", "format!(\"{value:.5}\")", "5 decimals in the golden form"),
    ("markdown.rs", "Kind::Blank => true,", "Kind::Blank => false,", "two blank blocks one after the other"),
]


def main() -> int:
    caught = 0
    for name, before, after, what in FAULTS:
        path = os.path.join(CRATE, "src", name)
        original = open(path, encoding="utf-8").read()
        assert original.count(before) == 1, (name, before)
        open(path, "w", encoding="utf-8").write(original.replace(before, after))
        try:
            run = subprocess.run(["cargo", "test", "--no-fail-fast", "-p", "vecscribe-text"], cwd=CRATE, env=ENV, capture_output=True, text=True)
        finally:
            open(path, "w", encoding="utf-8").write(original)
        failed = [line.split()[1] for line in run.stdout.splitlines() if line.startswith("test ") and line.endswith("FAILED")]
        if "error[E" in run.stderr:
            failed = ["(does not compile: a wrong fault)"]
            caught -= 1
        caught += bool(failed)
        print(f"{'CAUGHT' if failed else 'MISSED'}  {name}: {what}  -> {', '.join(failed[:4]) or run.stderr[-200:]}", flush=True)
    print(f"{caught} of {len(FAULTS)} caught")
    return caught != len(FAULTS)


if __name__ == "__main__":
    sys.exit(main())
