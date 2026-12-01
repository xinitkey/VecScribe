"""Grbl controller: acknowledgements, status and character-counting streaming.

Two facts shape this class.  Grbl answers every line strictly in order with
"ok" or "error:N", so a queue of unanswered lines always tells which line a
reply belongs to.  And it treats CR and LF as separate line ends, answering
CRLF with two "ok", so lines must end with a single LF.
"""

from __future__ import annotations

import re
import threading
import time
from collections import deque
from dataclasses import dataclass
from typing import Any, Callable, Deque, Dict, List, Optional

from ..gcode.check import clean_lines
from .grbl_codes import explain
from .link import Link
from .transport import is_network_url

_SETTING = re.compile(r"^\$(\d+)=([-\d.]+)")
_VECTOR = re.compile(r"^\[(G5[4-9]|G28|G30|G92):([-\d.,]+)\]")
_BRIDGE = re.compile(r"^\[VECSCRIBE:bridge v=\d+ rx=(\d+)\]")
_WAITING = {"Hold", "Door", "Home"}     # states in which nothing is acknowledged

Progress = Callable[[int, int], None]


class ControllerError(RuntimeError):
    """The controller did not answer, or refused."""

    def __init__(self, message: str = "", code: Optional[str] = None) -> None:
        super().__init__(message)
        self.code = code


@dataclass
class StreamResult:
    sent: int
    total: int
    cancelled: bool = False
    paused: bool = False
    error: Optional[str] = None


class _Pending:
    """A line on the wire that has not been acknowledged yet."""

    __slots__ = ("text", "done", "error")

    def __init__(self, text: str) -> None:
        self.text = text
        self.done = False
        self.error: Optional[str] = None

    @property
    def cost(self) -> int:
        return len(self.text) + 1


class GrblController:
    POLL_INTERVAL = 0.5
    CONNECT_TIMEOUT = 6.0     # an ESP32 that was reset by the open needs ~2 s
    LINK_TIMEOUT = 10.0       # silence while streaming: the link is dead
    STALL_TIMEOUT = 8.0       # idle but lines unacknowledged: bytes were lost
    STOP_PATIENCE = 0.25      # a write that takes longer hangs; a stop does not wait for it

    def __init__(self, rx_budget: int = 100) -> None:
        self._rx_budget = rx_budget
        self.link = Link(self._on_line, self._on_lost)
        self._cond = threading.Condition()          # guards _queue and _fault
        self._queue: Deque[_Pending] = deque()
        self._fault: Optional[str] = None           # alarm, reset or lost link
        self._sender = threading.RLock()            # one sender at a time
        self._status_seen = threading.Event()
        self._flushed = threading.Event()
        self._stop_polling = threading.Event()
        self._network = False
        self._busy = False
        self._needs_flush = False                   # the bridge dropped lines
        self._connected = False
        self.halted = False                         # emergency stop: send nothing until unlocked
        self._overtaken = False                     # a stop did not wait for the write before it
        self._hold_asked = False
        self._forget()

    def _forget(self) -> None:
        self.version = ""
        self.settings: Dict[int, float] = {}
        self.offsets: Dict[str, List[float]] = {}
        self.state: Dict[str, Any] = {}             # parsed status report
        self.bridge_rx: Optional[int] = None        # set by a buffering bridge
        self.reset_count = 0
        self.last_message = ""

    # -- connection -------------------------------------------------------- #
    @property
    def connected(self) -> bool:
        return self._connected and self.link.is_open

    def connect(self, url: str, baudrate: int = 115200) -> None:
        """Open the port and talk to the controller; reads only, moves nothing."""
        self._forget()
        self._network = is_network_url(url)
        self._busy = self._needs_flush = self.halted = self._hold_asked = self._overtaken = False
        with self._cond:
            self._queue.clear()
            self._fault = None
        try:
            self.link.open(url, baudrate)
        except OSError as e:
            raise ControllerError(str(e), getattr(e, "code", None)) from None
        try:
            self._introduce()
        except ControllerError:
            self.link.close()
            raise
        self._connected = True
        self._stop_polling = threading.Event()
        threading.Thread(target=self._poll, args=(self._stop_polling,), name="plotter-status",
                         daemon=True).start()

    def close(self) -> None:
        self._connected = False
        self._stop_polling.set()
        self.link.close()
        self._fail_all("disconnected")

    def _introduce(self) -> None:
        # A line another client left half-sent must not run: with a sign in it that no line
        # has, Grbl refuses the whole of it; the bracket ends a comment it may be in.  Not "$":
        # Grbl_ESP32 drops the bracket, takes a "$" that is left for a jog, and looks for its
        # words in what an earlier line left in the buffer - it would jog once more.
        self.link.write(b")@\n")
        self._await_status()
        self._await_quiet()
        self.reset_count = 0
        self.last_message = ""          # of that refusal
        if self._network:               # a plain comment for anything but our bridge
            self.run(";vecscribe:hello")
        for query in ("$I", "$$", "$#"):
            self.run(query)

    def _await_status(self) -> None:
        self._status_seen.clear()
        deadline = time.monotonic() + self.CONNECT_TIMEOUT
        while time.monotonic() < deadline and self.link.is_open and not self._busy:
            self.link.write(b"?")
            if self._status_seen.wait(0.5):
                return
        if self._busy:
            raise ControllerError("another client is connected to the bridge", "bridge_busy")
        if self._network:
            raise ControllerError("connected to the bridge, but the plotter does not answer: "
                                  "another client holds the bridge, other software holds the "
                                  "serial port, or the plotter is off", "bridge_silent")
        raise ControllerError("the plotter does not answer: is it the right port? Check the "
                              "power, the cable and the baud rate", "silent")

    def _await_quiet(self) -> None:
        """Let stray replies (boot log, another client's answers) run out."""
        quiet = 0.6 if self._network else 0.2   # longer than the link's round trip
        deadline = time.monotonic() + 4.0
        while time.monotonic() < deadline and time.monotonic() - self.link.last_rx < quiet:
            time.sleep(0.05)

    def _poll(self, stop: threading.Event) -> None:
        while not stop.wait(self.POLL_INTERVAL) and self.connected:
            self.link.write(b"?")       # a real-time byte: no line end, no "ok"

    # -- receiving --------------------------------------------------------- #
    def _on_line(self, line: str) -> None:
        low = line.lower()
        if line.startswith("<") and line.endswith(">"):
            self.state = self._parse_status(line)
            self._status_seen.set()
        elif low.startswith("ok"):
            self._acknowledge(None)
        elif low.startswith("error"):
            self._needs_flush = bool(self.bridge_rx)
            self.last_message = explain(line)
            self._acknowledge(self.last_message)
        elif low.startswith("alarm"):
            self._on_fault(explain(line))
        elif line.startswith("Grbl "):
            self.reset_count += 1
            if self._connected:
                self._on_fault("the controller was reset")
        elif line.startswith("["):
            self._on_bracket(line)
        else:
            m = _SETTING.match(line)
            if m:
                self.settings[int(m.group(1))] = float(m.group(2))

    def _on_bracket(self, line: str) -> None:
        bridge, vector = _BRIDGE.match(line), _VECTOR.match(line)
        if bridge:
            self.bridge_rx = int(bridge.group(1))
        elif line == "[VECSCRIBE:busy]":
            self._busy = True
        elif line == "[VECSCRIBE:flushed]":
            self._flushed.set()
        elif vector:
            self.offsets[vector.group(1)] = [float(v) for v in vector.group(2).split(",")]
        elif line.startswith("[VER:"):
            self.version = line[5:-1].rstrip(":")
        elif line.startswith("[MSG:"):
            self.last_message = line[5:-1]

    def _parse_status(self, line: str) -> Dict[str, Any]:
        """<Idle|MPos:1.0,2.0,0.0|WCO:...> -> state, mpos, wco, wpos."""
        name, *fields = line[1:-1].split("|")
        out: Dict[str, Any] = {"state": name.split(":")[0]}
        if "wco" in self.state:         # sent only every few reports
            out["wco"] = self.state["wco"]
        for f in fields:
            key, _, value = f.partition(":")
            if key in ("MPos", "WPos", "WCO"):
                try:
                    out[key.lower()] = [float(v) for v in value.split(",")]
                except ValueError:
                    continue
        if "mpos" in out and "wco" in out:
            out["wpos"] = [round(m - w, 3) for m, w in zip(out["mpos"], out["wco"])]
        return out

    def _on_lost(self, reason: str) -> None:
        self._connected = False
        self._on_fault(f"connection lost: {reason}")

    def _on_fault(self, reason: str) -> None:
        self._needs_flush = bool(self.bridge_rx)
        self.last_message = reason
        with self._cond:
            self._fault = self._fault or reason
            self._fail_all(reason)

    def _acknowledge(self, error: Optional[str]) -> None:
        with self._cond:
            if self._queue:
                item = self._queue.popleft()
                item.error, item.done = error, True
                self._cond.notify_all()

    def _fail_all(self, reason: str) -> None:
        with self._cond:
            while self._queue:
                item = self._queue.popleft()
                item.error, item.done = reason, True
            self._cond.notify_all()

    # -- sending ------------------------------------------------------------ #
    @property
    def rx_budget(self) -> int:
        return self.bridge_rx or self._rx_budget

    def _post(self, line: str) -> Optional[_Pending]:
        item = _Pending(line)
        data = line.encode("ascii") + b"\n"
        with self._cond:                # queue order must equal wire order
            if self.halted:
                return None
            self._queue.append(item)
            written = self.link.write(data)
            if self._overtaken:         # the end of this line may have come after the reset
                self._overtaken = False
                self.link.write(b"\x18")
                written = False
            if written:
                return item
            if item in self._queue:
                self._queue.remove(item)
            return None

    def run(self, line: str, timeout: float = 5.0) -> None:
        """Send one line and wait for its "ok"."""
        if not line.isascii():          # any other byte may be a real-time command
            raise ControllerError(f"not a command: {line}")
        with self._sender:
            self._resync()
            item = self._post(line)
            if item is None:
                raise ControllerError("stopped: unlock first" if self.halted
                                      else "the connection is closed")
            with self._cond:
                if not self._cond.wait_for(lambda: item.done, timeout):
                    raise ControllerError(f"no reply to {line}")
            if item.error:
                raise ControllerError(item.error)

    def _resync(self) -> None:
        """After an error the bridge dropped its queue; agree on what is left."""
        if not self._needs_flush:
            return
        self._flushed.clear()
        self.link.write(b";vecscribe:flush\n")
        if self._flushed.wait(10.0):
            self._needs_flush = False
            self._fail_all("flushed")

    def _drained(self, timeout: float) -> bool:
        with self._cond:
            return self._cond.wait_for(lambda: not self._queue, timeout)

    def drop_queue(self, timeout: float = 10.0) -> bool:
        """Forget lines that were sent but not executed, as far as possible.

        A buffering bridge drops its queue; lines already inside the controller
        still run, so wait for their acknowledgements.
        """
        if self.halted:                 # the reset dropped them
            return True
        # the last report may be older than the hold
        held = self._hold_asked or self.state.get("state") == "Hold"
        if not self.bridge_rx:
            if held:
                self.resume()           # a held controller acknowledges nothing
            return self._drained(timeout)
        self._flushed.clear()
        self.link.write(b";vecscribe:flush\n")
        if held:                        # after the flush, so the queue never runs
            self.resume()
        self._needs_flush = not self._flushed.wait(timeout)
        self._fail_all("flushed")
        return not self._needs_flush

    # -- streaming ------------------------------------------------------------ #
    def stream(self, gcode: str, on_progress: Optional[Progress] = None,
               should_cancel: Optional[Callable[[], bool]] = None,
               should_pause: Optional[Callable[[], bool]] = None,
               stop_after: Optional[Callable[[int], int]] = None,
               budget: Optional[int] = None) -> StreamResult:
        """Keep the receive buffer full, never over; with a small ``budget`` nearly empty.

        On ``should_pause`` the stream runs on to the line ``stop_after`` names
        for the number of lines that can no longer be taken back, and ends there.

        The first error, alarm, reset or silence ends the stream.  A lost or
        rejected line must not be skipped: it may be the one lifting the pen.
        """
        lines = clean_lines(gcode)
        too_long = next((ln for ln in lines if len(ln) + 1 > self.rx_budget), None)
        if too_long:
            return StreamResult(0, len(lines), error=f"line too long: {too_long[:40]}")
        if not all(map(str.isascii, lines)):
            return StreamResult(0, len(lines), error="not a plain g-code program")
        with self._sender:
            self._resync()
            if not self._drained(5.0):
                return StreamResult(0, len(lines), error="earlier commands were not acknowledged")
            with self._cond:
                self._fault = None
            return self._stream(lines, on_progress, should_cancel, should_pause, stop_after,
                                min(budget or self.rx_budget, self.rx_budget))

    def _take_back(self, window: Deque[_Pending]) -> int:
        """Drop what a buffering bridge still holds; how many lines of the window ran."""
        if not self.drop_queue():
            raise ControllerError("the bridge did not drop its queue")
        ran = 0
        for item in window:
            if item.error and item.error != "flushed":
                raise ControllerError(f"{item.error} ({item.text})")
            ran += item.done and not item.error
        window.clear()
        return ran

    def _stream(self, lines: List[str], on_progress: Optional[Progress],
                should_cancel: Optional[Callable[[], bool]],
                should_pause: Optional[Callable[[], bool]],
                stop_after: Optional[Callable[[int], int]], budget: int) -> StreamResult:
        total = limit = len(lines)
        pausing = False
        window: Deque[_Pending] = deque()
        sent = done = in_flight = 0
        last_progress = time.monotonic()
        while done < limit:
            if should_cancel and should_cancel():
                self.drop_queue()
                return StreamResult(done, total, cancelled=True)
            if should_pause and stop_after and not pausing and should_pause():
                pausing = True
                if self.bridge_rx and window:
                    try:
                        done += self._take_back(window)
                    except ControllerError as e:
                        return StreamResult(done, total, error=str(e))
                    sent, in_flight = done, 0
                limit = min(total, max(sent, stop_after(sent)))
                continue
            while sent < limit and (not window or
                                    in_flight + len(lines[sent]) + 1 <= budget):
                item = self._post(lines[sent])
                if item is None:
                    return StreamResult(done, total, error=self._fault or "the connection is closed")
                window.append(item)
                in_flight += item.cost
                sent += 1
            with self._cond:
                self._cond.wait_for(lambda: window[0].done or self._fault, 0.1)
                fault = self._fault
            if fault:
                return StreamResult(done, total, error=fault)
            before = done
            while window and window[0].done:
                item = window.popleft()
                if item.error:
                    self.drop_queue()
                    return StreamResult(done, total, error=f"{item.error} (line {done + 1}: {item.text})")
                in_flight -= item.cost
                done += 1
            if done != before:
                last_progress = time.monotonic()
                if on_progress:
                    on_progress(done, total)
            stalled = self._stalled(last_progress)
            if stalled:
                self.drop_queue(1.0)
                return StreamResult(done, total, error=stalled)
        return StreamResult(done, total, paused=pausing and done < total)

    def _stalled(self, last_progress: float) -> Optional[str]:
        now = time.monotonic()
        if now - self.link.last_rx > self.LINK_TIMEOUT:
            return f"no data from the plotter for {self.LINK_TIMEOUT:.0f} s"
        state = self.state.get("state", "")
        if state in _WAITING:
            return None
        if state == "Alarm":
            return "the controller is in alarm"
        if state == "Idle" and now - last_progress > self.STALL_TIMEOUT:
            return "the controller is idle but did not acknowledge the last lines"
        return None

    def wait_idle(self, timeout: float = 15.0) -> bool:
        """Wait until a fresh status report says the machine stands still."""
        deadline = time.monotonic() + timeout
        while time.monotonic() < deadline and self.connected:
            self._status_seen.clear()
            self.link.write(b"?")
            if self._status_seen.wait(1.0) and self.state.get("state") == "Idle":
                return True
            time.sleep(0.05)
        return False

    def refresh(self, timeout: float = 1.0) -> bool:
        """Ask for the state now; the last report may be half a second old."""
        self._status_seen.clear()
        self.link.write(b"?")
        return self._status_seen.wait(timeout)

    # -- real-time control ----------------------------------------------------- #
    def hold(self) -> None:
        self._hold_asked = True
        self.link.write(b"!")

    def resume(self) -> None:
        self._hold_asked = False
        self.link.write(b"~")

    def emergency_stop(self) -> None:
        """Reset the controller; nothing is sent after it until ``unlock``.

        Lines are written under the same lock, so each one is either on the
        wire before the reset, which discards it, or refused.  A write that hangs
        is overtaken; what is left of its line is discarded by another reset.
        """
        self.halted = True              # at once: from here on every line is refused
        mine = self._cond.acquire(timeout=self.STOP_PATIENCE)
        if not mine:
            self._overtaken = True
            self.link.unblock()
            mine = self._cond.acquire(timeout=self.STOP_PATIENCE)
        try:
            self._hold_asked = False
            self.link.write_now(b"!")   # decelerate first: it loses fewer steps
            self.link.write_now(b"\x18")
            if mine:
                self._fail_all("stopped")       # nobody will acknowledge them
        finally:
            if mine:
                self._cond.release()

    def power_down(self, setting: str) -> None:
        """Store a setting and restart the controller: the last thing before ``close``.

        Works in any state, also after an emergency stop.  Nothing moves, and what
        still moves is stopped.  Grbl looks at $1 only when the motors come to rest,
        so without the restart a changed one would not switch them off.
        """
        self._stop_polling.set()        # its answers would keep the line from being quiet
        with self._sender:
            try:
                self.run(setting, timeout=2.0)
            except ControllerError:     # stopped, held or moving
                self._restart()
                self.run(setting, timeout=2.0)
            self._restart()

    def _restart(self) -> None:
        seen = self.reset_count
        with self._cond:
            self.halted = self._hold_asked = False
            self.link.write(b"\x18")
        deadline = time.monotonic() + 2.0
        while self.reset_count == seen and time.monotonic() < deadline and self.link.is_open:
            time.sleep(0.02)
        if self.reset_count == seen:
            raise ControllerError("the controller did not restart")
        self._await_quiet()
        with self._cond:
            self._fault = None

    def unlock(self) -> None:
        self._await_quiet()             # the reset banner and its alarm
        with self._cond:
            self.halted = False
            self._fault = None
        self.run("$X")
