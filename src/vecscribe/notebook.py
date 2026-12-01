"""My notes: texts kept by name, each with its earlier versions.

One JSON file per note, so a damaged file loses one note and never the rest.  A
deleted note waits in a trash folder for a month.
"""

from __future__ import annotations

import json
import os
import re
import secrets
import threading
import time
from pathlib import Path
from typing import Any, Dict, Iterator, List, Optional

MAX_TEXT = 2 * 1024 * 1024      # bytes of one text
MAX_NOTES = 500
MAX_VERSIONS = 30
VERSION_EVERY = 600.0           # seconds: how seldom typing makes a version
CLASH_EVERY = 60.0              # two windows typing into one note must not make a version at each key
TRASH_DAYS = 30
TITLE_LENGTH = 60
FORMATS = ("markdown", "plain")
_ID = re.compile(r"[0-9a-f]{16}")
_PICTURE_NAME = re.compile(r"\]\(([^()\s]+)\)")


class NoteError(ValueError):
    """A refused request; ``code`` is stable, for the interface to translate."""

    def __init__(self, message: str, code: str = "note") -> None:
        super().__init__(message)
        self.code = code


def now() -> float:
    return time.time()


def default_title(text: str) -> str:
    """The first heading, else the first words, without Markdown marks; at most 60 characters."""
    lines = [_plain(line) for line in text.splitlines()]
    headings = [_plain(line) for line in text.splitlines() if line.lstrip().startswith("#")]
    title = next((h for h in headings if h), "") or next((line for line in lines if line), "")
    if len(title) > TITLE_LENGTH:
        cut = title[:TITLE_LENGTH - 1]
        title = (cut.rsplit(" ", 1)[0] if " " in cut[TITLE_LENGTH // 2:] else cut).rstrip(" ,.;:-") + "…"
    return title


def _plain(line: str) -> str:
    line = re.sub(r"!\[[^\]]*\]\([^)]*\)(\{[^}]*\})?", "", line)           # a picture is no words
    line = re.sub(r"\[([^\]]*)\]\([^)]*\)", r"\1", line)
    line = re.sub(r"^\s*(#{1,6}|>+|[-*+]|\d+[.)])(\s+|$)", "", line)
    line = re.sub(r"[*_`~$|\\]+", "", line)
    return " ".join(line.split())


class NoteStore:
    def __init__(self, folder: Path) -> None:
        self.folder = folder
        self.trash = folder / "trash"
        self._lock = threading.RLock()

    # -- reading ------------------------------------------------------------- #
    def list(self, deleted: bool = False) -> List[Dict[str, Any]]:
        """Newest first.  Damaged files are left out."""
        with self._lock:
            found = []
            for path in self._files(self.trash if deleted else self.folder):
                try:
                    found.append(self._summary(self._read(path), path.stat().st_mtime if deleted else None))
                except (NoteError, OSError):
                    continue
            return sorted(found, key=lambda s: s["changed"], reverse=True)

    def get(self, note_id: str) -> Dict[str, Any]:
        with self._lock:
            return self._full(self._read(self._path(note_id)))

    def versions(self, note_id: str) -> List[Dict[str, Any]]:
        """Newest first, a short start of each text for the list."""
        with self._lock:
            kept = self._read(self._path(note_id))["versions"]
        return [{"n": v["n"], "at": v["at"], "size": len(v["text"]), "start": v["text"][:200], "format": v["format"]}
                for v in reversed(kept)]

    def get_version(self, note_id: str, n: int) -> Dict[str, Any]:
        with self._lock:
            for v in self._read(self._path(note_id))["versions"]:
                if v["n"] == n:
                    return dict(v)
        raise NoteError("no such version", "no_version")

    def pictures(self) -> str:
        """The names of the pictures that any note, version or deleted note mentions, one to a line."""
        with self._lock:
            return "\n".join(m for text in self._texts() for m in _PICTURE_NAME.findall(text))

    def _texts(self) -> Iterator[str]:
        for folder in (self.folder, self.trash):
            for path in self._files(folder):
                try:
                    note = self._read(path)
                except (NoteError, OSError):
                    continue
                yield note["text"]
                for v in note["versions"]:
                    yield v["text"]

    # -- writing ------------------------------------------------------------- #
    def save(self, note_id: Optional[str], title: Optional[str], text: str, fmt: str = "markdown",
             snapshot: bool = False, rev: Optional[int] = None) -> Dict[str, Any]:
        """Create (no id) or replace the text.  title None keeps the title, "" gives the first words.

        snapshot: this text is also kept as a version.  rev: the revision the writer saw; if the
        note has moved on, the text that is overwritten is kept as a version first.
        """
        if len(text.encode()) > MAX_TEXT:
            raise NoteError("the note is too long", "note_too_long")
        fmt = fmt if fmt in FORMATS else "markdown"
        with self._lock:
            stamp = now()
            if note_id is None:
                if len(self._files(self.folder)) >= MAX_NOTES:
                    raise NoteError("too many notes", "too_many_notes")
                note = {"id": self._new_id(), "title": "", "text": "", "format": fmt, "created": stamp, "changed": stamp,
                        "rev": 0, "versions": [], "next": 1}
                fresh = True
            else:
                note, fresh = self._read(self._path(note_id)), False
            changes = text != note["text"]
            if changes and not fresh:
                since = stamp - note["versions"][-1]["at"] if note["versions"] else VERSION_EVERY + 1
                moved = rev is not None and rev != note["rev"]
                if since > VERSION_EVERY or (moved and since > CLASH_EVERY):
                    self._keep(note, note["text"], note["format"], stamp)
            note.update(text=text, format=fmt)
            if title is not None:
                note["title"] = _clean_title(title)
            if changes:
                note["rev"] += 1
                note["changed"] = stamp
            if snapshot:
                self._keep(note, text, fmt, stamp)
            self._write(self.folder / f"{note['id']}.json", note)
            self._empty_trash(stamp)
            return self._summary(note)

    def rename(self, note_id: str, title: str) -> Dict[str, Any]:
        with self._lock:
            note = self._read(self._path(note_id))
            note["title"] = _clean_title(title)
            self._write(self.folder / f"{note_id}.json", note)
            return self._summary(note)

    def duplicate(self, note_id: str, title: Optional[str] = None) -> Dict[str, Any]:
        """A note of its own with the same text; the versions stay with the first."""
        with self._lock:
            note = self._read(self._path(note_id))
            return self.save(None, note["title"] if title is None else title, note["text"], note["format"])

    def remove(self, note_id: str) -> None:
        """To the trash; restore() brings it back."""
        with self._lock:
            path = self._path(note_id)
            if not path.is_file():
                raise NoteError("no such note", "no_note")
            self.trash.mkdir(parents=True, exist_ok=True)
            target = self.trash / path.name
            os.replace(path, target)
            os.utime(target)

    def restore(self, note_id: str) -> Dict[str, Any]:
        with self._lock:
            path = self._path(note_id, trash=True)
            if not path.is_file():
                raise NoteError("no such note", "no_note")
            if len(self._files(self.folder)) >= MAX_NOTES:
                raise NoteError("too many notes", "too_many_notes")
            note = self._read(path)
            os.replace(path, self.folder / path.name)
            return self._summary(note)

    # -- the files ----------------------------------------------------------- #
    def _path(self, note_id: str, trash: bool = False) -> Path:
        if not isinstance(note_id, str) or not _ID.fullmatch(note_id):
            raise NoteError("no such note", "no_note")
        return (self.trash if trash else self.folder) / f"{note_id}.json"

    @staticmethod
    def _files(folder: Path) -> List[Path]:
        try:
            return [p for p in folder.glob("*.json") if _ID.fullmatch(p.stem)]
        except OSError:
            return []

    def _new_id(self) -> str:
        while True:
            note_id = secrets.token_hex(8)
            if not (self.folder / f"{note_id}.json").exists() and not (self.trash / f"{note_id}.json").exists():
                return note_id

    def _read(self, path: Path) -> Dict[str, Any]:
        try:
            data = json.loads(path.read_text("utf-8"))
        except FileNotFoundError:
            raise NoteError("no such note", "no_note") from None
        except (OSError, ValueError):
            raise NoteError(f"the note {path.stem} is damaged", "note_damaged") from None
        try:
            if not isinstance(data, dict) or data["id"] != path.stem:
                raise ValueError("wrong id")
            if not isinstance(data["text"], str) or not isinstance(data.get("versions", []), list):
                raise ValueError("wrong shape")
            versions = [{"n": int(v["n"]), "at": float(v["at"]), "text": str(v["text"]),
                         "format": v.get("format") if v.get("format") in FORMATS else "markdown"} for v in data.get("versions", [])]
            return {"id": data["id"], "title": str(data.get("title", "")), "text": str(data["text"]),
                    "format": data.get("format") if data.get("format") in FORMATS else "markdown",
                    "created": float(data.get("created", 0)), "changed": float(data.get("changed", 0)),
                    "rev": int(data.get("rev", 0)), "versions": versions,
                    "next": max([int(data.get("next", 1))] + [v["n"] + 1 for v in versions])}
        except (KeyError, TypeError, ValueError, AttributeError):
            raise NoteError(f"the note {path.stem} is damaged", "note_damaged") from None

    @staticmethod
    def _write(path: Path, note: Dict[str, Any]) -> None:
        path.parent.mkdir(parents=True, exist_ok=True)
        part = path.with_suffix(".part")
        part.write_text(json.dumps(note, ensure_ascii=False), "utf-8")
        os.replace(part, path)

    @staticmethod
    def _keep(note: Dict[str, Any], text: str, fmt: str, stamp: float) -> None:
        """A version, unless the same text is the last one or there is nothing in it."""
        if not text.strip() or (note["versions"] and note["versions"][-1]["text"] == text):
            return
        note["versions"].append({"n": note["next"], "at": stamp, "text": text, "format": fmt})
        note["next"] += 1
        del note["versions"][:-MAX_VERSIONS]

    def _empty_trash(self, stamp: float) -> None:
        for path in self._files(self.trash):
            try:
                if path.stat().st_mtime < stamp - TRASH_DAYS * 86400:
                    path.unlink()
            except OSError:
                pass

    @staticmethod
    def _summary(note: Dict[str, Any], deleted_at: Optional[float] = None) -> Dict[str, Any]:
        custom = bool(note["title"])
        out = {"id": note["id"], "title": note["title"] or default_title(note["text"]), "custom": custom,
               "changed": note["changed"], "size": len(note["text"]), "rev": note["rev"], "format": note["format"],
               "versions": len(note["versions"])}
        if deleted_at is not None:
            out["deleted"] = deleted_at
        return out

    def _full(self, note: Dict[str, Any]) -> Dict[str, Any]:
        return {**self._summary(note), "text": note["text"]}


def _clean_title(title: str) -> str:
    return " ".join(title.split())[:120]
