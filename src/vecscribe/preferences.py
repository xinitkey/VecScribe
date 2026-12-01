"""What the interface remembers: font, sheet, style, the text being written.  Opaque to the server."""

from __future__ import annotations

import json
import os
import threading
from pathlib import Path
from typing import Any, Dict, Optional

from .profile import home_dir

MAX_BYTES = 64 * 1024
MAX_DRAFT = 8 * 1024 * 1024


class PreferencesError(ValueError):
    pass


class Preferences:
    def __init__(self, path: Optional[Path] = None, limit: int = MAX_BYTES) -> None:
        self.path = path or home_dir() / "preferences.json"
        self.limit = limit
        self._lock = threading.Lock()

    @property
    def draft(self) -> "Preferences":
        """The unfinished text, in a file of its own: it may be long and is written often."""
        return Preferences(self.path.with_name("draft.json"), MAX_DRAFT)

    def get(self) -> Dict[str, Any]:
        with self._lock:
            return self._read()

    def update(self, patch: Dict[str, Any]) -> Dict[str, Any]:
        with self._lock:
            data = {**self._read(), **patch}
            text = json.dumps(data, ensure_ascii=False, indent=2)
            if len(text.encode()) > self.limit:
                raise PreferencesError("too much to remember")
            self.path.parent.mkdir(parents=True, exist_ok=True)
            part = self.path.with_suffix(".part")
            part.write_text(text + "\n", "utf-8")
            os.replace(part, self.path)
            return data

    def _read(self) -> Dict[str, Any]:
        try:
            data = json.loads(self.path.read_text("utf-8"))
        except (FileNotFoundError, ValueError):
            return {}       # losing preferences must never block printing
        return data if isinstance(data, dict) else {}
