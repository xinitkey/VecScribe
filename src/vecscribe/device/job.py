"""A drawing in progress: pause, cancel, emergency stop, and a safe end.

A pause finishes the stroke, lifts the pen and leaves the controller idle, so
everything can be adjusted before the rest is drawn.  The rest may then be a
new program (other pen heights, speeds or axes): a job is a chain of parts.

A program that fits into the controller as a whole, like the outline, can only
be held where it is; the controller takes no commands then.
"""

from __future__ import annotations

import threading
import time
from bisect import bisect_right
from contextlib import nullcontext
from dataclasses import asdict, dataclass
from typing import Any, Callable, ContextManager, Dict, List, Optional, Sequence

from .grbl import ControllerError, GrblController, StreamResult

IDLE_TIMEOUT = 60.0     # the planner still holds a few moves when the last line is taken
HOLD_BUDGET = 24        # bytes in the controller of a job held on the spot: it takes none back


@dataclass
class JobStatus:
    # idle running pausing paused held cancelling finishing done cancelled stopped failed
    state: str = "idle"
    sent: int = 0
    total: int = 0
    label: str = ""
    estimate: Optional[int] = None      # seconds
    elapsed: float = 0.0                # without the pauses
    error: Optional[str] = None
    warning: Optional[str] = None
    id: int = 0
    drawn: int = 0                      # strokes on the paper
    strokes: int = 0

    @property
    def running(self) -> bool:
        return self.state in ("running", "pausing", "paused", "held", "cancelling", "finishing")

    def to_dict(self) -> Dict[str, Any]:
        return {**asdict(self), "running": self.running}


@dataclass(frozen=True)
class JobPart:
    """One program and where it may be interrupted."""
    gcode: str
    pen_up: Sequence[bool] = ()         # after each line: is the pen up and settled?
    ink_ends: Sequence[int] = ()        # the last line of each stroke, 1-based
    seconds: int = 0

    def stop_after(self, sent: int) -> int:
        """How many lines to run, at least ``sent``, so that the pen ends up raised."""
        for n in range(max(sent, 1), len(self.pen_up) + 1):
            if self.pen_up[n - 1]:
                return n
        return len(self.pen_up)

    def strokes_after(self, lines: int) -> int:
        return bisect_right(self.ink_ends, lines)


@dataclass
class JobSpec:
    part: JobPart
    finish: Callable[[], List[str]]     # lifts the pen and goes home after a cancel or failure
    label: str = ""
    id: int = 0
    hold: bool = False                  # pause on the spot instead of after the stroke
    before: Optional[Callable[[], None]] = None     # around every part
    after: Optional[Callable[[], None]] = None
    awake: Callable[[], ContextManager[None]] = nullcontext     # around the whole job, in its thread
    drawn: int = 0                      # strokes on the paper before it begins
    progress: Optional[Callable[[int], None]] = None            # strokes on the paper now
    ended: Optional[Callable[[str], None]] = None               # with the last state


class Job:
    """One drawing running in its own thread, independent of any browser."""

    def __init__(self, controller: GrblController, spec: JobSpec) -> None:
        self._c = controller
        self._spec = spec
        self._lock = threading.Lock()
        self._cancelled = threading.Event()
        self._stopped = threading.Event()
        self._pause = threading.Event()
        self._resumed = threading.Event()
        self._part = spec.part
        self._lines, self._drawn = 0, spec.drawn        # done in earlier parts
        self._status = JobStatus("running", label=spec.label, id=spec.id, estimate=spec.part.seconds,
                                 drawn=spec.drawn, strokes=spec.drawn + len(spec.part.ink_ends))
        self._started = time.monotonic()
        self._ended: Optional[float] = None
        self._paused_at: Optional[float] = None
        self._thread = threading.Thread(target=self._work, name="plotter-job", daemon=True)

    def start(self) -> "Job":
        self._thread.start()
        return self

    def join(self, timeout: Optional[float] = None) -> None:
        self._thread.join(timeout)

    @property
    def running(self) -> bool:
        return self._status.running

    @property
    def paused(self) -> bool:
        """Idle with the pen up: the plotter may be used for something else."""
        return self._status.state == "paused"

    @property
    def position(self) -> "JobPosition":
        """Where a paused job stands."""
        return JobPosition(self._part, self._status.sent - self._lines, self._status.drawn)

    def status(self) -> JobStatus:
        with self._lock:
            s = JobStatus(**asdict(self._status))
        s.elapsed = round(self._elapsed(), 1)
        return s

    def _elapsed(self) -> float:
        return (self._ended or self._paused_at or time.monotonic()) - self._started

    def _set(self, **kw: Any) -> None:
        with self._lock:
            for k, v in kw.items():
                setattr(self._status, k, v)

    # -- control ------------------------------------------------------------- #
    def pause(self) -> None:
        with self._lock:
            if self._status.state != "running":
                return
            if self._spec.hold:
                self._c.hold()
                self._status.state = "held"
                return
            self._status.state = "pausing"
            self._pause.set()

    def let_go(self) -> None:
        """Go on from a hold."""
        with self._lock:
            if self._status.state == "held":
                self._c.resume()
                self._status.state = "running"

    def resume(self, rest: JobPart) -> None:
        with self._lock:
            if self._status.state != "paused":
                return
            self._status.state = "running"
            self._part = rest
            self._pause.clear()
            self._resumed.set()

    def cancel(self) -> None:
        """Stop feeding lines, then lift the pen and go home."""
        with self._lock:
            if self._status.state in ("running", "pausing", "paused", "held"):
                self._status.state = "cancelling"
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
        with self._spec.awake():
            self._run()

    def _run(self) -> None:
        result: Optional[StreamResult] = None
        error: Optional[str] = None
        try:
            result = self._draw(self._part)
            while result.paused and not result.error:
                rest = self._wait_for_resume()
                if rest is None:
                    result = StreamResult(0, 0, cancelled=True)
                    break
                result = self._draw(rest)
            error = result.error
        except Exception as e:          # the pen must still be lifted
            error = str(e) if isinstance(e, ControllerError) else f"{type(e).__name__}: {e}"
        try:
            if (error or (result and result.cancelled)) and not self._stopped.is_set():
                self._make_safe()
            self._after()
        except Exception as e:
            self._set(warning=self._status.warning or str(e))
        finally:
            self._end(result, error)

    def _draw(self, part: JobPart) -> StreamResult:
        if self._spec.before:
            self._spec.before()
        result = self._c.stream(part.gcode, on_progress=self._progress,
                                should_cancel=self._cancelled.is_set,
                                should_pause=self._pause.is_set, stop_after=part.stop_after,
                                budget=HOLD_BUDGET if self._spec.hold else None)
        self._progress(result.sent, result.total)
        return result

    def _progress(self, sent: int, total: int) -> None:
        drawn = self._drawn + self._part.strokes_after(sent)
        self._set(sent=self._lines + sent, total=self._lines + total, drawn=drawn)
        if self._spec.progress:
            self._spec.progress(drawn)

    def _wait_for_resume(self) -> Optional[JobPart]:
        """Let the last moves run out, then wait; None when cancelled."""
        deadline = time.monotonic() + IDLE_TIMEOUT
        while not self._c.wait_idle(2.0):
            if self._cancelled.is_set():
                return None
            if time.monotonic() > deadline or not self._c.connected:
                raise ControllerError("the plotter did not come to rest")
        self._after()
        with self._lock:
            if self._status.state == "pausing":
                self._status.state = "paused"
        self._paused_at = time.monotonic()
        while not self._resumed.wait(0.2):
            if self._cancelled.is_set():
                return None
            if not self._c.connected:
                raise ControllerError("the connection was lost during the pause")
        self._resumed.clear()
        self._started += time.monotonic() - self._paused_at
        self._paused_at = None
        self._lines, self._drawn = self._status.sent, self._status.drawn
        self._set(estimate=round(self._elapsed()) + self._part.seconds,
                  strokes=self._drawn + len(self._part.ink_ends))
        return self._part

    def _after(self) -> None:
        if self._spec.after and not self._stopped.is_set():
            self._spec.after()

    def _make_safe(self) -> None:
        self._set(state="finishing")
        lines = self._spec.finish()
        if not lines:
            self._set(warning="its height is no longer known")
        for line in lines:
            if self._stopped.is_set():
                return
            try:
                self._c.run(line, timeout=30.0)
            except ControllerError as e:
                if not self._stopped.is_set():
                    self._set(warning=f"the pen may still be down: {line} failed ({e})")
                return

    def _end(self, result: Optional[StreamResult], error: Optional[str]) -> None:
        self._ended = self._paused_at or time.monotonic()
        state = ("stopped" if self._stopped.is_set() else "failed" if error else
                 "cancelled" if result and result.cancelled else "done")
        if self._spec.ended:
            self._spec.ended(state)
        self._set(state=state, error=error if state == "failed" else None)


@dataclass(frozen=True)
class JobPosition:
    part: JobPart
    lines: int          # of this part
    drawn: int          # strokes of the whole job
