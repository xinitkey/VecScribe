"""The licences of everything that goes into the programs, in one file which they carry and show.

    licences.py            write packaging/THIRD-PARTY-LICENSES.txt
    licences.py --check    only see that it is up to date (the release workflow does)

To be run by a Python that has pypdfium2, ezdxf, pillow, numpy, svgelements and fonttools, in the versions the golden
files come from: the PDF library is the one pypdfium2 ships, and parts of the others are ported. The crates are those
of all systems, so that the file is the same wherever it is written.
"""

import json
import re
import subprocess
import sys
from importlib.metadata import distribution
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
OUT = ROOT / "packaging" / "THIRD-PARTY-LICENSES.txt"
PROGRAMS = ("vecscribe-app", "vecscribe-cli", "vecscribe-bridge")
# where a crate leaves the choice: the shortest to comply with first
CHOICE = ("MIT", "Zlib", "ISC", "BSD-2-Clause", "BSD-3-Clause", "0BSD", "Unlicense", "CC0-1.0", "BSL-1.0", "Apache-2.0")
PERMISSIVE = {*CHOICE, "Unicode-3.0", "Apache-2.0 WITH LLVM-exception"}
RULE = "=" * 100

MIT = """MIT License

Copyright (c) {who}

Permission is hereby granted, free of charge, to any person obtaining a copy of this software and associated
documentation files (the "Software"), to deal in the Software without restriction, including without limitation the
rights to use, copy, modify, merge, publish, distribute, sublicense, and/or sell copies of the Software, and to permit
persons to whom the Software is furnished to do so, subject to the following conditions:

The above copyright notice and this permission notice shall be included in all copies or substantial portions of the
Software.

THE SOFTWARE IS PROVIDED "AS IS", WITHOUT WARRANTY OF ANY KIND, EXPRESS OR IMPLIED, INCLUDING BUT NOT LIMITED TO THE
WARRANTIES OF MERCHANTABILITY, FITNESS FOR A PARTICULAR PURPOSE AND NONINFRINGEMENT. IN NO EVENT SHALL THE AUTHORS OR
COPYRIGHT HOLDERS BE LIABLE FOR ANY CLAIM, DAMAGES OR OTHER LIABILITY, WHETHER IN AN ACTION OF CONTRACT, TORT OR
OTHERWISE, ARISING FROM, OUT OF OR IN CONNECTION WITH THE SOFTWARE OR THE USE OR OTHER DEALINGS IN THE SOFTWARE.
"""


def crates() -> list[dict]:
    """The crates the programs are linked from, without those that only build or test them."""
    out = subprocess.run(["cargo", "metadata", "--format-version", "1", "--locked"], cwd=ROOT, check=True,
                         capture_output=True, text=True, encoding="utf-8").stdout
    data = json.loads(out)
    packages = {p["id"]: p for p in data["packages"]}
    nodes = {n["id"]: n for n in data["resolve"]["nodes"]}
    todo = [p["id"] for p in data["packages"] if p["name"] in PROGRAMS]
    assert len(todo) == len(PROGRAMS)
    seen = set(todo)
    while todo:
        for dep in nodes[todo.pop()]["deps"]:
            if dep["pkg"] not in seen and any(k["kind"] is None for k in dep["dep_kinds"]):
                seen.add(dep["pkg"])
                todo.append(dep["pkg"])
    return sorted((packages[i] for i in seen if packages[i]["source"]), key=lambda p: (p["name"], p["version"]))


def chosen(expression: str) -> list[str]:
    """The licences to comply with: all of an AND, the first of `CHOICE` of an OR."""
    names = []
    for part in re.split(r"\s+AND\s+", expression):
        options = [o.strip() for o in re.split(r"\s+OR\s+|/", part.strip("() "))]
        allowed = [c for c in CHOICE if c in options] or [o for o in options if o in PERMISSIVE]
        if not allowed:
            sys.exit(f"a licence nobody has looked at: {expression}")
        names.append(allowed[0])
    return names


def own_texts(crate: dict, licences: list[str]) -> list[str]:
    """The licence files of a crate: those of the chosen licences where the names tell, else all of them."""
    folder = Path(crate["manifest_path"]).parent
    files = sorted(f for f in folder.iterdir() if f.is_file()
                   and re.match(r"(un)?licen[cs]e|copying|copyright|notice", f.name, re.I) and f.suffix not in (".rs", ".json"))
    marks = {"MIT": "mit", "Apache-2.0": "apache", "Zlib": "zlib", "Unlicense": "unlicense", "Unicode-3.0": "unicode",
             "0BSD": "0bsd", "BSL-1.0": "boost", "BSD-3-Clause": "bsd", "BSD-2-Clause": "bsd"}
    told = [f for f in files if any(marks.get(name, name).lower() in f.name.lower() for name in licences)]
    if len(told) < len(licences):
        told = files
    return [f.read_text("utf-8", "replace") for f in told]


def standard_text(crate: dict, licence: str, apache: str) -> str:
    """For a crate that names its licence but ships no text of it."""
    who = ", ".join(re.sub(r"\s*<[^>]*>", "", a) for a in crate["authors"]) or f"the {crate['name']} contributors"
    if licence == "MIT":
        return MIT.format(who=who)
    if licence == "Apache-2.0":
        return apache
    links = {"BSL-1.0": "https://www.boost.org/LICENSE_1_0.txt", "CC0-1.0": "https://creativecommons.org/publicdomain/zero/1.0/"}
    return f"{licence}: {links[licence]}\n"


def of_python(name: str, pattern: str, until: str = "") -> str:
    """A licence file of a Python package; `until` is where the notices of what its wheel bundles begin."""
    found = sorted(f for f in distribution(name).files or [] if re.search(pattern, str(f)))
    assert found, name
    text = "\n".join(Path(f.locate()).read_text("utf-8", "replace") for f in found)
    return text.split(until)[0] if until else text


def tidy(text: str) -> str:
    lines = [line.rstrip() for line in text.replace("\r\n", "\n").replace("\f", "\n").expandtabs().split("\n")]
    return re.sub(r"\n{3,}", "\n\n", "\n".join(lines)).strip("\n")


def make() -> str:
    parts: list[tuple[str, str]] = []
    pdfium = [f for f in distribution("pypdfium2").files or [] if "BUILD_LICENSES/" in f.as_posix()
              and not re.search(r"/(android|cibw_musl|pbin_musl|v8_xfa)/", f.as_posix())]
    assert pdfium
    for f in sorted(pdfium, key=lambda f: (f.name != "pdfium.txt", f.as_posix())):
        parts.append((f"PDFium, the PDF library: {f.name}", Path(f.locate()).read_text("utf-8", "replace")))

    for f in sorted((ROOT / "crates" / "fonts" / "data").glob("*.OFL.txt")):
        parts.append((f"The font {f.name.split('.')[0]}", f.read_text("utf-8")))

    for name, what, pattern, until in (
            ("ezdxf", "the reading and drawing of DXF", r"licenses/LICENSE|/LICENSE", ""),
            ("svgelements", "the reading of SVG", r"LICENSE", ""),
            ("pillow", "the filters and the lines of pictures", r"licenses/LICENSE$|/LICENSE$", "\n===="),
            ("numpy", "percentiles and sums", r"licenses/LICENSE\.txt$", "\n----"),
            ("fonttools", "the reading of fonts", r"licenses/LICENSE$|/LICENSE$", "")):
        parts.append((f"{name}, parts of which are ported: {what}", of_python(name, pattern, until)))

    found = crates()
    apache = next(t for c in found for t in own_texts(c, ["Apache-2.0"]) if "TERMS AND CONDITIONS" in t and "END OF TERMS" in t)
    by_text: dict[str, tuple[str, list[str]]] = {}
    for crate in found:
        licences = chosen(crate["license"])
        texts = own_texts(crate, licences) or [standard_text(crate, name, apache) for name in licences]
        if crate["name"] == "turbojpeg-sys":
            library = Path(crate["manifest_path"]).parent / "libjpeg-turbo"
            texts += [(library / name).read_text("utf-8", "replace") for name in ("LICENSE.md", "README.ijg")]
        for text in map(tidy, texts):
            # the same words, however they are broken into lines
            by_text.setdefault(" ".join(text.split()), (text, []))[1].append(f"{crate['name']} {crate['version']}")
    parts.append(("The standard library of Rust", MIT.format(who="The Rust Project Contributors")))
    for text, names in sorted(by_text.values(), key=lambda v: v[1]):
        parts.append((", ".join(dict.fromkeys(names)), text))

    head = tidy(f"""VecScribe
{(ROOT / 'packaging' / 'LICENSE').read_text('utf-8')}
VecScribe is made with the work of others, under the licences below. This software is based in part on the work of the
Independent JPEG Group. The crates of Rust named here are those of the programs for all systems; each is to be found at
https://crates.io/crates/NAME.""")
    wrapped = []
    for title, text in parts:
        lines, line = [], ""
        for word in title.split(" "):
            if len(line) + len(word) > 98:
                lines.append(line)
                line = ""
            line += (" " if line else "") + word
        wrapped.append("\n".join([RULE, *lines, line, RULE, "", tidy(text), ""]))
    return head + "\n\n" + "\n".join(wrapped)


text = make()
if "--check" in sys.argv[1:]:
    if not OUT.is_file() or OUT.read_text("utf-8") != text:
        sys.exit(f"{OUT.relative_to(ROOT)} is out of date: run tools/licences.py")
    print(f"{OUT.relative_to(ROOT)} is up to date")
else:
    OUT.write_text(text, "utf-8", newline="\n")
    print(f"{OUT.relative_to(ROOT)}: {len(text) // 1024} KB")
