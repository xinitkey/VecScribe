"""Golden files: what VecScribe answers, kept so that every later version, in any language, can be held against it.

    python golden/golden.py check [NAME ...]             does this version still answer the same?
    python golden/golden.py check --from DIR [NAME ...]  do the answers of another program?
    python golden/golden.py make [NAME ...]              write the answers anew (after a change that was meant)
    python golden/golden.py list [NAME ...]

NAME is a case or the beginning of one: photo, markdown/bold.  --allow close|same|alike: the worst that passes.
--elsewhere: on another computer than the one the files were made on, photos may be drawn a little differently.
"""

from __future__ import annotations

import argparse
import dataclasses
import hashlib
import json
import os
import re
import shutil
import sys
import tempfile
import time
from concurrent.futures import ProcessPoolExecutor
from enum import Enum
from pathlib import Path
from typing import Any, Dict, List, Optional, Sequence

HERE = Path(__file__).resolve().parent
INPUTS, EXPECTED = HERE / "inputs", HERE / "expected"
sys.path[:0] = [str(HERE), str(HERE.parent / "src")]

from cases import every                                                                   # noqa: E402
from compare import LEVELS, Verdict, files, rank                                            # noqa: E402

PARSED = ("plain", "markdown", "formula", "table", "picture", "qr", "graph", "document")      # groups whose blocks are kept
# what another processor, or another version of Pillow, numpy or ezdxf, may change; nothing else may change at all
ELSEWHERE = {"drawing/part-pdf": "alike", "drawing/turned-pdf": "alike",        # their font is not in the file: pdfium takes one of the system
             "photo": "alike", "picture": "alike", "document": "alike", "drawing": "same",
             "machine/drawing": "same", "rest/drawing": "same", "rest/photo": "alike", "typeface": "same"}
Answer = Dict[str, Any]
_home: Optional[tempfile.TemporaryDirectory] = None


# ---- the answers of this program --------------------------------------------------------------------- #
def prepare() -> None:
    """A home of our own: no test may touch the user's settings, and nothing of theirs may come in."""
    global _home
    if _home is None:
        _home = tempfile.TemporaryDirectory(ignore_cleanup_errors=True)
        os.environ["VECSCRIBE_HOME"] = _home.name
        shutil.copytree(INPUTS, Path(_home.name) / "pictures")


def answer(case: Dict[str, Any]) -> Dict[str, str]:
    """The files of a case by name: ID.json, ID.1.gcode, ..., ID.blocks.jsonl, ID.strokefont."""
    import random

    prepare()
    from vecscribe.server import REFUSALS
    random.seed(0)          # ezdxf moves the lines of a hatch by a chance of less than a thousandth of a unit
    name, more = case["id"], {}
    try:
        kind = next((k for k in ("part", "gcode", "font_file") if k in case), "source")
        found = {"part": _part, "gcode": _checked, "font_file": _typeface, "source": _note}[kind](case, more)
    except REFUSALS as e:
        more.clear()
        found = {"refused": {"code": getattr(e, "code", None) or type(e).__name__, "values": getattr(e, "values", {}),
                             "message": re.sub(r" at 0x[0-9a-f]+", "", str(e))}}
    question = {k: v for k, v in case.items() if k != "id"}
    return {f"{name}.json": _dumped({"case": question, "answer": _plain(found)}), **{f"{name}.{k}": v for k, v in more.items()}}


def _dumped(value: Any) -> str:
    return json.dumps(value, ensure_ascii=False, indent=1, sort_keys=True) + "\n"


def _plain(value: Any, figures: int = 6) -> Any:
    """Dataclasses, enums, numpy and endless numbers -> JSON."""
    if dataclasses.is_dataclass(value):
        kept = {f.name: _plain(getattr(value, f.name)) for f in dataclasses.fields(value)
                if getattr(value, f.name) != (f.default if f.default is not dataclasses.MISSING else None)}
        return {"is": type(value).__name__, **kept}
    if isinstance(value, Enum):
        return value.value
    if isinstance(value, dict):
        return {str(k): _plain(v) for k, v in value.items()}
    if isinstance(value, (list, tuple)):
        return [_plain(v) for v in value]
    if isinstance(value, bytes):
        return {"sha256": hashlib.sha256(value).hexdigest(), "size": len(value)}
    if isinstance(value, float):
        return round(value, figures) + 0.0 if abs(value) < float("inf") else str(value)
    return value.item() if hasattr(value, "item") else value


def _studio(case: Dict[str, Any]):
    from vecscribe.profile import ProfileStore
    from vecscribe.studio import Studio
    path = Path(os.environ["VECSCRIBE_HOME"]) / f"profile-{os.getpid()}.json"
    path.unlink(missing_ok=True)
    studio = Studio(profiles=ProfileStore(path))
    if case.get("profile"):
        studio.update_profile(case["profile"])
    return studio


def _note(case: Dict[str, Any], more: Dict[str, str]) -> Answer:
    from vecscribe.document import parse_text
    from vecscribe.document.drawing import is_drawing
    from vecscribe.document.photo import is_photo
    studio, source = _studio(case), case["source"]
    asked = {k: case.get(k) for k in ("font", "overrides", "style")} | {"sheet": case.get("sheet", "notebook")}
    found: Answer = {}
    blocks = None
    if "text" in source:
        note = studio.note_text(source["text"], source["format"], **asked)
        blocks = parse_text(source["text"], source["format"])
    else:
        name = source.get("file") or source["name"]
        data = (INPUTS / name).read_bytes() if "file" in source else source["bytes"].encode()
        note = studio.note_file(data, name, **asked, pages=case.get("pages", ""), trace=case.get("trace", False), photo=case.get("photo"),
                                drawing=case.get("drawing"), draw_pictures=case.get("draw_pictures", True))
        if not (is_drawing(name, "drawing" in case) or is_photo(name) or case.get("trace")):
            from vecscribe.document import file_as_text, load_document
            from vecscribe.notes import parse_page_list
            pages = parse_page_list(case.get("pages", ""))
            blocks = load_document(data, name, pages)
            found["text"] = file_as_text(data, name, pages, lambda p: p.name)[0].split("\n")
    if blocks is not None and case["id"].split("/")[0] in PARSED:
        more["blocks.jsonl"] = "".join(json.dumps(_block(b), ensure_ascii=False, sort_keys=True) + "\n" for b in blocks)
    s = note.spec
    found.update({"missing": note.missing, "left_out": note.left_out, "scale": note.scale, "mode": note.mode, "reach": note.reach,
                  "problems": [{k: v for k, v in p.items()} for p in note.problems], "sheets": []})
    for number, strokes in enumerate(note.sheets, 1):
        program = studio.program(strokes, s.width, s.height, case.get("optimize", True))
        laid = {"strokes": len(strokes), "points": sum(map(len, strokes)), "mm": round(_ink_length(strokes), 3)}
        found["sheets"].append({"laid_out": laid, "program": _report(program.report)})
        more[f"{number}.gcode"] = program.gcode
        if "rest" in case:
            more[f"{number}.rest.gcode"] = _rest(case, studio, program.gcode, s, found)
    return found


def _block(block: Any) -> Any:
    """A picture by what can be seen on it: files are written differently by every program."""
    picture = block.picture
    if picture and picture.data and not picture.name.endswith((".qr", ".graph")):
        from vecscribe.document.photo import is_photo, open_photo
        seen: Any = picture.data
        if is_photo(picture.name):
            image = open_photo(picture.data)
            seen = {"width": image.width, "height": image.height, "grey_sha256": hashlib.sha256(image.tobytes()).hexdigest()}
        return {**_plain(dataclasses.replace(block, picture=dataclasses.replace(picture, data=b""))), "seen": _plain(seen)}
    if picture and picture.data:
        return {**_plain(block), "fenced": picture.data.decode()}
    return _plain(block)


def _rest(case: Dict[str, Any], studio: Any, gcode: str, spec: Any, found: Answer) -> str:
    """As after the program was closed: the strokes are kept with three figures."""
    from vecscribe.plotting import program_to_sheet, rest_of_sheet
    kept = [[(round(x, 3), round(y, 3)) for x, y in s.points] for s in program_to_sheet(gcode, spec.width, spec.height, studio.profiles.get())]
    if case["rest"].get("profile"):
        studio.update_profile(case["rest"]["profile"])
    program = rest_of_sheet(kept[case["rest"]["after"]:], spec.width, spec.height, studio.profiles.get())
    found.setdefault("rest", []).append(_report(program.report))
    return program.gcode


def _ink_length(strokes: Sequence[Sequence[Any]]) -> float:
    import math
    return sum(math.dist(p, q) for s in strokes for p, q in zip(s, s[1:]))


def _report(r: Any) -> Answer:
    return {"lines": r.lines, "strokes": r.strokes, "draw_mm": round(r.draw_mm, 3), "travel_mm": round(r.travel_mm, 3), "seconds": round(r.seconds, 2),
            "bounds": r.bounds}


def _checked(case: Dict[str, Any], more: Dict[str, str]) -> Answer:
    from vecscribe.gcode.check import check_program, clean_lines, pen_up_lines, trace_program
    from vecscribe.geometry import travel_envelope
    p = _studio(case).profiles.get()
    area = travel_envelope(p.axes, p.travel_x, p.travel_y)
    r = check_program(case["gcode"], p, area)
    return {"ok": r.ok, "violations": r.violations, "lines": clean_lines(case["gcode"]), "report": _report(r),
            "pen_up_after": pen_up_lines(case["gcode"], p, area), "ink": [[s.first, s.last, s.points] for s in trace_program(case["gcode"], p, area)]}


def _typeface(case: Dict[str, Any], more: Dict[str, str]) -> Answer:
    from vecscribe.fonts.convert import convert_ttf
    font = convert_ttf((INPUTS / case["font_file"]).read_bytes(), chars=case.get("chars"), source=case["font_file"])
    path = Path(os.environ["VECSCRIBE_HOME"]) / f"{os.getpid()}.strokefont"
    font.save(path)
    more["strokefont"] = path.read_text("utf-8")
    return {"name": font.name, "letters": "".join(sorted(font.glyphs))}


def _part(case: Dict[str, Any], more: Dict[str, str]) -> Answer:
    import random

    import numpy as np
    kind = case["part"]
    if kind == "random":
        rnd = random.Random(case["seed"])
        return {"random": [repr(rnd.random()) for _ in range(8)], "uniform_-0.25_0.5": [repr(rnd.uniform(-0.25, 0.5)) for _ in range(8)]}
    if kind == "numpy_random":
        rng = np.random.default_rng(case["seed"])
        return {"random": [f"{v:.12g}" for v in rng.random(8)], "uniform_-0.2_0.2": [f"{v:.12g}" for v in rng.uniform(-0.2, 0.2, 8)]}
    if kind == "hyphens":
        from vecscribe.layout.hyphenation import break_points
        return {w: break_points(w) for w in case["words"]}
    if kind == "numbers":
        from vecscribe.document.spreadsheet import format_number
        return {"shown": [format_number(value, fmt) for value, fmt in case["values"]]}
    if kind == "latex":
        from vecscribe.document.formula import latex
        from vecscribe.document.latex import parse_latex
        return {"read": [{"text": f.text, "again": latex(f.tree), "tree": f.tree} for f in (parse_latex(s) for s in case["sources"])]}
    if kind == "expressions":
        return {"read": [_expression(s, np.array(case["at"])) for s in case["sources"]]}
    if kind == "qr":
        from vecscribe.document.qr import encode
        return {"rows": [["".join("#" if v else "." for v in row) for row in encode(text, level)] for text, level in case["texts"]]}
    if kind == "pen_words":
        from vecscribe.gcode.pen import fmt
        return {"shown": [fmt(v) for v in case["values"]]}
    if kind == "strokes":
        from vecscribe.geometry.strokes import join_strokes, order_strokes, simplify
        rnd = random.Random(case["seed"])
        raw = [[(rnd.uniform(0, 100), rnd.uniform(0, 100))] for _ in range(case["count"])]
        for s in raw:
            for _ in range(6):
                s.append((s[-1][0] + rnd.uniform(-3, 3), s[-1][1] + rnd.uniform(-3, 3)))
        simple = [simplify(s, case["simplify"]) for s in raw]
        ordered = order_strokes(simple)
        return {"raw": raw, "simplified": simple, "ordered": ordered, "joined": join_strokes(ordered, case["join"])}
    if kind == "read_text":
        from vecscribe.document.scan import Line, paragraphs
        return {"paragraphs": [paragraphs([Line(*line) for line in page]) for page in case["pages"]]}
    from vecscribe.fonts import FontLibrary
    from vecscribe.layout.typeface import Typeface
    library = FontLibrary()
    return {f.id: [[[round(v, 4) for p in s for v in p] for s in shape.strokes] if shape else None
                   for shape in (Typeface(library.chain(f.id)).glyph(ch) for ch in case["text"])] for f in library.list()}


def _expression(source: str, at: Any) -> Answer:
    import numpy as np

    from vecscribe.document.expression import Expression, FormulaError
    try:
        e = Expression(source, "x")
        return {"varies": e.varies, "values": [f"{v:.10g}" for v in np.asarray(e(at), float)]}
    except FormulaError as error:
        return {"refused": error.reason, "what": error.what}


# ---- keeping and comparing ----------------------------------------------------------------------------- #
def read(folder: Path, name: str) -> Dict[str, str]:
    """The files of a case; a name may be the beginning of another."""
    path = folder / name
    found = sorted(path.parent.glob(path.name + ".*")) if path.parent.is_dir() else []
    mine = re.compile(re.escape(path.name) + r"\.(json|blocks\.jsonl|strokefont|\d+\.gcode|\d+\.rest\.gcode)")
    return {f"{name}{p.name[len(path.name):]}": p.read_bytes().decode("utf-8") for p in found if mine.fullmatch(p.name)}


def write(folder: Path, name: str, made: Dict[str, str]) -> bool:
    before = read(folder, name)
    for old in set(before) - set(made):
        (folder / old).unlink()
    for new, text in made.items():
        if before.get(new) != text:
            (folder / new).parent.mkdir(parents=True, exist_ok=True)
            (folder / new).write_bytes(text.encode("utf-8"))
    return before != made


def judged(case: Dict[str, Any], folder: Optional[Path] = None) -> Verdict:
    """folder: where the answers of another program are."""
    want = read(EXPECTED, case["id"])
    if not want:
        return Verdict("different", "there is no golden file: golden.py make")
    try:
        got = read(folder, case["id"]) if folder else answer(case)
    except Exception as e:      # no refusal, so a fault of the program
        return Verdict("different", f"crashed: {type(e).__name__}: {e}")
    question = json.loads(want[f"{case['id']}.json"])["case"]
    if question != json.loads(json.dumps({k: v for k, v in case.items() if k != "id"})):
        return Verdict("different", "the case was changed: golden.py make")
    return files(want, got)


def _timed(case: Dict[str, Any]) -> Any:
    began = time.perf_counter()
    made = answer(case)
    return made, time.perf_counter() - began


def selected(names: Sequence[str]) -> List[Dict[str, Any]]:
    cases = [c for c in every() if not names or any(c["id"] == n or c["id"].startswith(n) for n in names)]
    if not cases:
        raise SystemExit("no such case")
    return cases


def allowed(name: str) -> str:
    """The worst level of a case that passes on another computer."""
    return next((level for beginning, level in ELSEWHERE.items() if name.startswith(beginning)), "exact")


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("what", choices=("check", "make", "list"))
    parser.add_argument("names", nargs="*")
    parser.add_argument("--from", dest="folder", type=Path)
    parser.add_argument("--to", type=Path, default=EXPECTED, help="where make writes")
    parser.add_argument("--allow", choices=LEVELS[:-1], default="exact")
    parser.add_argument("--elsewhere", action="store_true")
    args = parser.parse_args()
    for stream in (sys.stdout, sys.stderr):
        stream.reconfigure(errors="replace")        # type: ignore[union-attr]
    cases = selected(args.names)
    if args.what == "list":
        print("\n".join(c["id"] for c in cases))
        return 0
    began, count = time.perf_counter(), dict.fromkeys(LEVELS, 0)
    with ProcessPoolExecutor() as pool:
        if args.what == "make":
            changed = size = 0
            slow = []
            for case, (made, seconds) in zip(cases, pool.map(_timed, cases)):
                changed += write(args.to, case["id"], made)
                size += sum(map(len, made.values()))
                slow.append((seconds, case["id"]))
            print(f"{len(cases)} cases, {changed} changed, {size / 1e6:.1f} MB, {time.perf_counter() - began:.0f} s")
            print("slowest:", ", ".join(f"{i} {s:.1f} s" for s, i in sorted(slow, reverse=True)[:5]))
            return 0
        failed = 0
        for case, verdict in zip(cases, pool.map(judged, cases, [args.folder] * len(cases))):
            count[verdict.level] += 1
            if verdict.level != "exact":
                print(f"{verdict.level:9} {case['id']}  {verdict.why[:300]}")
            failed += not rank(verdict.level, allowed(case["id"]) if args.elsewhere else args.allow)
    print(f"{len(cases)} cases in {time.perf_counter() - began:.0f} s: " + ", ".join(f"{n} {level}" for level, n in count.items() if n))
    return int(failed > 0)


if __name__ == "__main__":
    sys.exit(main())
