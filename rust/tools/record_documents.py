"""A pytest plugin: every file the tests of the Python version read, with what Python answered.

    RECORD_TO=FOLDER python -m pytest -p record_documents -q VECSCRIBE_REPOSITORY/tests/test_docx.py ...

writes FOLDER/NNNN.bin (the file, or the text of a table) and FOLDER/NNNN.json:
{"parser": "docx" | "xlsx" | "ods" | "csv" | "pdf", "pages": [...] | null, "tabs": bool, "test": its test,
 "answer": {"blocks": [...]} | {"refused": ...}}.
crates/text/tests/golden.rs and crates/drawings/tests/documents.rs (PDF) read them back when VECSCRIBE_RECORDED names
the folder.
"""

import itertools
import json
import os
import sys
from pathlib import Path

import vecscribe.document as document

OUT = Path(os.environ["RECORD_TO"])
OUT.mkdir(parents=True, exist_ok=True)
sys.path.insert(0, str(Path(document.__file__).resolve().parents[3] / "golden"))
import golden  # noqa: E402

_count = itertools.count(len(list(OUT.glob("*.json"))))
_test = {"name": ""}


def pytest_runtest_setup(item):
    _test["name"] = item.nodeid.split("::", 1)[-1]


def _recorded(parser, real):
    def read(data, *args, **kwargs):
        n = next(_count)
        pages = kwargs.get("pages", args[0] if args and parser != "csv" else None)
        tabs = kwargs.get("tabs", args[0] if args and parser == "csv" else False)
        (OUT / f"{n:05}.bin").write_bytes(data.encode() if isinstance(data, str) else data)
        case = {"parser": parser, "pages": list(pages) if pages else None, "tabs": bool(tabs), "test": _test["name"]}
        try:
            blocks = real(data, *args, **kwargs)
        except Exception as e:
            code = getattr(e, "code", None) or type(e).__name__
            case["answer"] = {"refused": {"code": code, "message": str(e), "python": type(e).__name__}}
            (OUT / f"{n:05}.json").write_text(json.dumps(case, ensure_ascii=False))
            raise
        case["answer"] = {"blocks": [golden._block(b) for b in blocks]}
        (OUT / f"{n:05}.json").write_text(json.dumps(case, ensure_ascii=False))
        return blocks
    return read


for _name, _parser in (("parse_docx", "docx"), ("parse_xlsx", "xlsx"), ("parse_ods", "ods"), ("parse_csv", "csv"),
                       ("parse_pdf", "pdf")):
    setattr(document, _name, _recorded(_parser, getattr(document, _name)))
