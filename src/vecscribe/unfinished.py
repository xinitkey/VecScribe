"""A sheet that was begun and not ended, so that it can be gone on with.

It outlives the program: the strokes are written once when the job begins, how
many of them are on the paper every second after that.
"""

from __future__ import annotations

import json
import os
import threading
import time
from dataclasses import dataclass
from pathlib import Path
from typing import List, Optional

from .geometry import Stroke

EVERY = 1.0         # seconds between two notes of the progress


@dataclass(frozen=True)
class SheetPlan:
    """What a job puts on the paper, independent of pen, speeds and axes."""
    strokes: List[Stroke]
    width: float
    height: float
    label: str = ""


class Unfinished:
    def __init__(self, folder: Path) -> None:
        self._sheet, self._count = folder / "unfinished.json", folder / "unfinished.count"
        self._lock = threading.Lock()
        self._noted = 0.0
        self._writing = False           # the file belongs to the running job
        self.drawn = 0
        self.plan: Optional[SheetPlan] = None
        self._load()

    def _load(self) -> None:
        try:
            kept = json.loads(self._sheet.read_text("utf-8"))
            strokes = [list(zip(map(float, s[::2]), map(float, s[1::2]))) for s in kept["strokes"]]
            plan = SheetPlan([s for s in strokes if s], float(kept["width"]), float(kept["height"]), str(kept["label"]))
            drawn = int(self._count.read_text("ascii"))
        except (OSError, ValueError, KeyError, TypeError):
            return
        if 0 <= drawn < len(plan.strokes):
            self.plan, self.drawn = plan, drawn

    def begin(self, plan: SheetPlan, drawn: int = 0, keep: bool = True) -> None:
        """keep: also after the program has ended; not worth it for the simulator."""
        with self._lock:
            self.plan, self.drawn, self._writing = plan, drawn, keep
            if keep:
                text = json.dumps({"label": plan.label, "width": plan.width, "height": plan.height,
                                   "strokes": [[round(v, 3) for p in s for v in p] for s in plan.strokes]})
                self._write(self._sheet, text)
                self._write(self._count, str(drawn))
                self._noted = time.monotonic()

    def progress(self, drawn: int) -> None:
        with self._lock:
            if drawn == self.drawn:
                return
            self.drawn = drawn
            if self._writing and time.monotonic() - self._noted > EVERY:
                self._noted = time.monotonic()
                self._write(self._count, str(drawn))

    def end(self, done: bool) -> None:
        """The job is over; what is left of it stays here unless there is nothing."""
        with self._lock:
            if done or (self.plan and self.drawn >= len(self.plan.strokes)):
                self._forget()
            elif self._writing:
                self._write(self._count, str(self.drawn))

    def forget(self) -> None:
        with self._lock:
            self._forget()

    def _forget(self) -> None:
        self.plan, self.drawn = None, 0
        if self._writing or self._sheet.exists():
            for path in (self._sheet, self._count):
                try:
                    path.unlink()
                except OSError:
                    pass
        self._writing = False

    @staticmethod
    def _write(path: Path, text: str) -> None:
        """A full disk must not stop a drawing."""
        try:
            path.parent.mkdir(parents=True, exist_ok=True)
            part = path.with_name(path.name + ".part")
            part.write_text(text, "utf-8")
            os.replace(part, path)
        except OSError:
            pass
