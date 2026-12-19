"""Files of notes, preferences, the draft and an unfinished sheet: what Python writes Rust reads, and the other way round.

    python both_ways.py VECSCRIBE_REPOSITORY BOTH_WAYS_PROGRAM FOLDER
"""

import json
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(sys.argv[1]).resolve() / "src"))
from vecscribe.notebook import NoteStore             # noqa: E402
from vecscribe.preferences import Preferences        # noqa: E402
from vecscribe.unfinished import SheetPlan, Unfinished  # noqa: E402

PROGRAM, FOLDER = sys.argv[2], Path(sys.argv[3])


def seen(folder):
    notes = NoteStore(folder / "notes")
    short = lambda n: [n["id"], n["title"], n["custom"], n["size"], n["rev"], n["format"], n["versions"]]   # noqa: E731
    full = [[n["id"], notes.get(n["id"])["text"], [[v["n"], v["at"], v["size"], v["start"], v["format"]] for v in notes.versions(n["id"])]]
            for n in notes.list()]
    left = Unfinished(folder)
    unfinished = None if left.plan is None else [left.plan.label, left.plan.width, left.plan.height,
                                                 [[v for p in s for v in p] for s in left.plan.strokes], left.drawn]
    return {"notes": [short(n) for n in notes.list()], "trash": [short(n) for n in notes.list(deleted=True)], "full": full,
            "pictures": notes.pictures(), "preferences": Preferences(folder / "preferences.json").get(),
            "draft": Preferences(folder / "preferences.json").draft.get(), "unfinished": unfinished}


def same(name, folder):
    python = json.loads(json.dumps(seen(folder)))
    rust = json.loads(subprocess.run([PROGRAM, str(folder), "read"], capture_output=True, check=True).stdout)
    for part in python:
        if isinstance(python[part], list) and part != "unfinished":
            python[part].sort(key=json.dumps)
            rust[part].sort(key=json.dumps)
        if part == "pictures":
            python[part], rust[part] = sorted(python[part].split("\n")), sorted(rust[part].split("\n"))
    bad = [p for p in python if python[p] != rust[p]]
    print(f"{name}: {len(python['notes'])} notes, {len(python['trash'])} in the trash, unfinished {bool(python['unfinished'])}: "
          + ("the same" if not bad else f"DIFFERENT {bad}: {json.dumps({p: [python[p], rust[p]] for p in bad}, ensure_ascii=False)[:800]}"))
    return not bad


python_side, rust_side = FOLDER / "from-python", FOLDER / "from-rust"
notes = NoteStore(python_side / "notes")
a = notes.save(None, "Заголовок", "# Тема\n\n![](p.png){width=3}", "markdown")
notes.save(a["id"], None, "новый текст", "plain", snapshot=True)
b = notes.save(None, None, "удалённое")
notes.remove(b["id"])
Preferences(python_side / "preferences.json").update({"font": "caveat", "lang": "ru"})
Preferences(python_side / "preferences.json").draft.update({"text": "черновик", "format": "markdown"})
Unfinished(python_side).begin(SheetPlan([[(1.0, 2.0), (3.5, 4.25)], [(5.0, 6.0)]], 165.0, 205.0, "Python"), 1)
subprocess.run([PROGRAM, str(rust_side), "write"], check=True)
ok = same("written by Python", python_side) & same("written by Rust", rust_side)
NoteStore(rust_side / "notes").save(NoteStore(rust_side / "notes").list()[0]["id"], None, "Python changed it")
ok &= same("written by Rust, changed by Python", rust_side)
sys.exit(not ok)
