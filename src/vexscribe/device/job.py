"""A drawing in progress: pause, cancel, emergency stop, and a safe end."""

from __future__ import annotations

import threading
import time
from dataclasses import asdict, dataclass
from typing import Any, Callable, Dict, List, Optional

from .grbl import ControllerError, GrblController, StreamResult


@dataclass
class JobStatus:
    state: str = "idle"     # idle running paused cancelling finishing done cancelled stopped failed
    sent: int = 0
    total: int = 0
    label: str = ""
    estimate: Optional[int] = None      # seconds
    elapsed: float = 0.0
    error: Optional[str] = None
    warning: Optional[str] = None

    @property
    def running(self) -> bool:
        return self.state in ("running", "paused", "cancelling", "finishing")

    def to_dict(self) -> Dict[str, Any]:
        return {**asdict(self), "running": self.running}


@dataclass
class JobSpec:
    gcode: str
    finish: List[str]                   # lifts the pen and goes home after a cancel or failure
    label: str = ""
    estimate: Optional[int] = None
    before: Optional[Callable[[], None]] = None
    after: Optional[Callable[[], None]] = None


class Job:
    """One program running in its own thread, independent of any browser."""

    def __init__(self, controller: GrblController, spec: JobSpec) -> None:
        self._c = controller
        self._spec = spec
        self._lock = threading.Lock()
        self._cancelled = threading.Event()
        self._stopped = threading.Event()
        self._status = JobStatus("running", label=spec.label, estimate=spec.estimate)
        self._started = time.monotonic()
        self._ended: Optional[float] = None
        self._thread = threading.Thread(target=self._work, name="plotter-job", daemon=True)

    def start(self) -> "Job":
        self._thread.start()
        return self

    def join(self, timeout: Optional[float] = None) -> None:
        self._thread.join(timeout)

    @property
    def running(self) -> bool:
        return self._status.running

    def status(self) -> JobStatus:
        with self._lock:
            s = JobStatus(**asdict(self._status))
        s.elapsed = round((self._ended or time.monotonic()) - self._started, 1)
        return s

    def _set(self, **kw: Any) -> None:
        with self._lock:
            for k, v in kw.items():
                setattr(self._status, k, v)

    # -- control ------------------------------------------------------------- #
    def pause(self) -> None:
        if self._status.state == "running":
            self._c.hold()
            self._set(state="paused")

    def resume(self) -> None:
        if self._status.state == "paused":
            self._c.resume()
            self._set(state="running")

    def cancel(self) -> None:
        """Stop feeding lines, then lift the pen and go home."""
        if self._status.state in ("running", "paused"):
            self._set(state="cancelling")
            self._cancelled.set()

    def stop(self) -> None:
        """Emergency: reset the controller.  Nothing moves afterwards.

        The flag goes first: whatever the worker does next, it must not send
        the finishing moves of an ordinary cancel.
        """
        self._stopped.set()
        self._c.emergency_stop()
        self._cancelled.set()

    # -- worker --------------------------------------------------------------- #
    def _work(self) -> None:
        result: Optional[StreamResult] = None
        error: Optional[str] = None
        try:
            if self._spec.before:
                self._spec.before()
            result = self._c.stream(self._spec.gcode,
                                    on_progress=lambda s, t: self._set(sent=s, total=t),
                                    should_cancel=self._cancelled.is_set)
            error = result.error
        except Exception as e:          # the pen must still be lifted
            error = f"{type(e).__name__}: {e}"
        try:
            if (error or (result and result.cancelled)) and not self._stopped.is_set():
                self._make_safe()
            if self._spec.after and not self._stopped.is_set():
                self._spec.after()
        except Exception as e:
            self._set(warning=self._status.warning or str(e))
        finally:
            self._end(result, error)

    def _make_safe(self) -> None:
        self._set(state="finishing")
        for line in self._spec.finish:
            if self._stopped.is_set():
                return
            try:
                self._c.run(line, timeout=30.0)
            except ControllerError as e:
                if not self._stopped.is_set():
                    self._set(warning=f"the pen may still be down: {line} failed ({e})")
                return

    def _end(self, result: Optional[StreamResult], error: Optional[str]) -> None:
        self._ended = time.monotonic()
        if result:
            self._set(sent=result.sent, total=result.total)
        if self._stopped.is_set():
            self._set(state="stopped", error=None)
        elif error:
            self._set(state="failed", error=error)
        else:
            self._set(state="cancelled" if result and result.cancelled else "done")
