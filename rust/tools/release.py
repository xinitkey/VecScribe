"""What a release needs beside the programs: release.py [TAG [FOLDER]]

TAG, such as v1.0.0, must name the version of the workspace; empty, it is taken from there, for a trial without a tag. The
notes of the release must be about that version too. FOLDER holds the files tools/package.py has made on every system: none
may be missing and none may be there that nobody expects. SHA256SUMS.txt is written beside them. Only the standard library
is used.
"""

import hashlib
import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
NOTES = ROOT.parent / "packaging" / "RELEASE_NOTES.md"
SUMS = "SHA256SUMS.txt"
# the names the Python versions look for when they update themselves, and those people know: never to be changed
FILES = {f"VecScribe-{part}windows-x64.exe" for part in ("", "cli-", "bridge-", "setup-")} | {
    f"VecScribe-macos-{arch}.{kind}" for arch in ("arm64", "x64") for kind in ("app.zip", "tar.gz")} | {
    f"VecScribe-linux-{arch}.tar.gz" for arch in ("arm64", "x64")}


def version_of(tag: str) -> str:
    import tomllib      # here, as tests/test_update.py reads FILES with Python 3.10 too
    version = tomllib.loads((ROOT / "Cargo.toml").read_text("utf-8"))["workspace"]["package"]["version"]
    # programs in use compare three plain numbers and take no other release for a newer one
    assert re.fullmatch(r"\d{1,6}\.\d{1,6}\.\d{1,6}", version), f"{version} is no version the programs in use understand"
    assert tag in ("", f"v{version}"), f"the tag is {tag}, but rust/Cargo.toml says {version}"
    notes = NOTES.read_text("utf-8")
    assert version in notes, f"{NOTES.name} does not speak of {version}"
    assert "TO CONFIRM" not in notes, f"{NOTES.name} names things that are still TO CONFIRM"
    return version


def sums(folder: Path) -> None:
    there = {f.name for f in folder.iterdir()} - {SUMS}
    assert there == FILES, f"missing: {sorted(FILES - there)}, not expected: {sorted(there - FILES)}"
    lines = [f"{hashlib.sha256((folder / name).read_bytes()).hexdigest()}  {name}\n" for name in sorted(FILES)]
    (folder / SUMS).write_text("".join(lines), "utf-8", newline="\n")
    print("".join(lines), end="")


def main() -> None:
    print("version", version_of(sys.argv[1] if len(sys.argv) > 1 else ""))
    if len(sys.argv) > 2:
        sums(Path(sys.argv[2]))


if __name__ == "__main__":
    main()
