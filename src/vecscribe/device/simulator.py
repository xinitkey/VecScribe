"""A Grbl_ESP32 controller simulated in software, for use without hardware."""

from __future__ import annotations

import math
import re
import threading
import time
from collections import deque
from typing import Callable, Deque, Dict, List, Optional, Tuple

_WORD = re.compile(r"([A-Z])([-+]?(?:\d+\.?\d*|\.\d+))")

# $$ of a real Grbl_ESP32 plotter
SETTINGS: Dict[int, str] = {
    0: "3", 1: "25", 2: "0", 3: "7", 4: "0", 5: "1", 6: "1", 10: "1", 11: "0.010",
    12: "0.002", 13: "0", 20: "0", 21: "0", 22: "0", 23: "7", 24: "200.000",
    25: "2000.000", 26: "250", 27: "1.000", 30: "25", 31: "0", 32: "0",
    100: "80.000", 101: "80.000", 102: "100.000", 110: "5000.000", 111: "5000.000",
    112: "8000.000", 120: "3000.000", 121: "3000.000", 122: "8000.000",
    130: "300.000", 131: "300.000", 132: "300.000",
}


class _Block:
    """One planned motion."""

    def __init__(self, axis_target: List[float], seconds: float) -> None:
        self.target = axis_target
        self.seconds = seconds
        self.left = seconds


class GrblSimulator:
    """Grbl_ESP32 as seen through its serial port.

    Reproduces what matters for a sender: the 127-byte receive buffer (bytes
    beyond it are lost, as on the board), a 15-block planner, one "ok" per line
    terminator (so CRLF earns two), real-time bytes, alarms and soft reset.

    speed: None runs motion instantly; N runs it N times faster than real time.
    """

    RX_SIZE = 127
    PLANNER_BLOCKS = 15
    BANNER = "Grbl 1.3a ['$' for help]"

    def __init__(self, speed: Optional[float] = None,
                 clock: Callable[[], float] = time.monotonic) -> None:
        self.is_open = True
        self.speed = speed
        self._clock = clock
        self._lock = threading.RLock()
        self._wake = threading.Condition(self._lock)
        self._out = bytearray()
        self._rx = bytearray()
        self._buffer = ""                   # of the line; a shorter one leaves the end of the one before
        self._planner: Deque[_Block] = deque()
        self._last_tick = clock()
        self._held = False
        self._dwell_until: Optional[float] = None
        self._alarm = False
        self._jogging = False
        # observations for tests
        self.received_lines: List[str] = []
        self.lost_bytes = 0
        self.max_rx_used = 0
        self.trace: List[Tuple[float, float, float, int]] = []  # x, y, z, s after each line
        self.fail_on: Dict[str, str] = {}   # line -> reply instead of executing it
        self.silent = False                 # stop answering, like a pulled cable
        self.settings = dict(SETTINGS)
        self.motors_on = False
        self._reset_state()
        self.mpos = [0.0, 0.0, 0.0]
        self.g54 = [0.0, -397.3, 0.0]

    # -- serial API -------------------------------------------------------- #
    def write(self, data: bytes) -> int:
        with self._lock:
            for byte in data:
                self._receive(bytes((byte,)))
            self._wake.notify_all()
            return len(data)

    def read(self, size: int = 4096) -> bytes:
        with self._lock:
            self._tick()
            self._run_buffer()
            out = b"" if self.silent else bytes(self._out[:size])
            del self._out[:size]
            if not out:
                # wake on new input; with simulated time, also to advance it
                self._wake.wait(0.005 if self.speed else 0.05)
            return out

    def close(self) -> None:
        self.is_open = False

    # -- receiving --------------------------------------------------------- #
    def _receive(self, b: bytes) -> None:
        if b == b"?":
            self._tick()
            self._reply(self._status())
        elif b == b"!":
            self._tick()
            self._held = not self._alarm     # Grbl 1.1 holds even when idle
        elif b == b"~":
            self._tick()
            self._held = False
        elif b == b"\x18":
            self._soft_reset()
        elif len(self._rx) >= self.RX_SIZE:
            self.lost_bytes += 1
        else:
            self._rx.extend(b)
            self.max_rx_used = max(self.max_rx_used, len(self._rx))

    def _run_buffer(self) -> None:
        """Parse buffered lines until something has to wait."""
        while self._dwell_until is None and not self._held:
            cut = min((i for i in (self._rx.find(b"\n"), self._rx.find(b"\r")) if i >= 0),
                      default=-1)
            if cut < 0 or len(self._planner) >= self.PLANNER_BLOCKS:
                return
            raw = self._rx[:cut].decode("ascii", "replace")
            line = re.sub(r"\s+", "", re.sub(r"\([^)]*\)|;.*$", "", raw)).upper()
            if not raw.startswith("$"):
                line = line.replace(")", "")        # a bracket that closes nothing is skipped
            if line.startswith("G4") and self._planner:
                return                       # a dwell first drains the planner
            del self._rx[:cut + 1]
            self._buffer = raw + "\0" + self._buffer[len(raw) + 1:]
            if line.startswith("$") and not raw.startswith("$"):
                # taken for a jog, whose words are looked for after "$J=": in what an earlier line left there
                left = (line + "\0" + self._buffer[len(line) + 1:])[3:].split("\0")[0]
                line = "$J=" + left
            if line:
                self.received_lines.append(line)
            self._execute(line)

    # -- executing --------------------------------------------------------- #
    def _execute(self, line: str) -> None:
        if line in self.fail_on:
            reply = self.fail_on[line]
            if reply.startswith("ALARM"):
                self._alarm = True
                self._planner.clear()
            return self._reply(reply)
        if not line:
            return self._reply("ok")
        if line.startswith("$"):
            return self._system(line)
        if self._alarm or self._jogging:
            return self._reply("error:9")
        words = _WORD.findall(line)
        if "".join(a + b for a, b in words) != line:
            return self._reply("error:2")
        gs = [float(n) for a, n in words if a == "G"]
        ms = [float(n) for a, n in words if a == "M"]
        v = {a: float(n) for a, n in words if a not in "GM"}
        if any(g not in (0, 1, 4, 10, 17, 21, 54, 90, 91, 92, 92.1, 94) for g in gs):
            return self._reply("error:20")
        self._modal(gs, ms, v)
        if 4 in gs:
            if self.speed is not None:
                self._dwell_until = self._clock() + v.get("P", 0.0) / self.speed
                return
            return self._reply("ok")
        if 10 in gs:
            return self._offsets(v)
        if 92.1 in gs:
            self.g92 = [0.0, 0.0, 0.0]
        elif 92 in gs:
            for i, a in enumerate("XYZ"):
                if a in v:
                    self.g92[i] = self._planned()[i] - self.g54[i] - v[a]
        elif set(v) & set("XYZ"):
            self._move(v)
        self._reply("ok")

    def _modal(self, gs: List[float], ms: List[float], v: Dict[str, float]) -> None:
        for g in gs:
            if g in (0, 1):
                self.motion = int(g)
            elif g in (90, 91):
                self.absolute = g == 90
        self.feed = v.get("F", self.feed)
        self.s = int(v.get("S", self.s))
        for m in ms:
            if m in (3, 5):
                self.spindle = m == 3

    def _planned(self) -> List[float]:
        return list(self._planner[-1].target if self._planner else self.mpos)

    def _move(self, v: Dict[str, float]) -> None:
        start = self._planned()
        target = list(start)
        for i, a in enumerate("XYZ"):
            if a in v:
                offset = self.g54[i] + self.g92[i]
                target[i] = v[a] + offset if self.absolute else start[i] + v[a]
        feed = self.feed if self.motion == 1 else 5000.0
        seconds = math.dist(start, target) / max(feed, 1.0) * 60.0
        work = [t - self.g54[i] - self.g92[i] for i, t in enumerate(target)]
        self.motors_on = True
        self.trace.append((work[0], work[1], work[2], self.s if self.spindle else 0))
        if self.speed is None:
            self.mpos = target
            self._come_to_rest()
        else:
            self._planner.append(_Block(target, seconds))

    def _offsets(self, v: Dict[str, float]) -> None:
        for i, a in enumerate("XYZ"):
            if a in v:
                self.g54[i] = v[a] if v.get("L") == 2 else self._planned()[i] - v[a] - self.g92[i]
        self._reply("ok")

    def _system(self, line: str) -> None:
        if line.startswith("$J="):
            if self._alarm:
                return self._reply("error:9")
            if "".join(a + b for a, b in _WORD.findall(line[3:])) != line[3:]:
                return self._reply("error:2")
            words = dict(_WORD.findall(line[3:].replace("G21", "").replace("G91", "")))
            if not set(words) & set("XYZ"):
                return self._reply("error:16")
            absolute, feed = self.absolute, self.feed
            motion, self.motion = self.motion, 1
            self.absolute, self.feed = False, float(words.get("F", 1000))
            self._move({a: float(n) for a, n in words.items() if a in "XYZ"})
            self.absolute, self.feed, self.motion = absolute, feed, motion
            self._jogging = bool(self._planner)
        elif re.fullmatch(r"\$\d+=[-\d.]+", line):
            if self._planner or self._held:
                return self._reply("error:8")
            number, _, value = line[1:].partition("=")
            self.settings[int(number)] = value
        elif line == "$$":
            for k, value in self.settings.items():
                self._reply(f"${k}={value}")
        elif line == "$#":
            def vec(p: List[float]) -> str:
                return ",".join(f"{c:.3f}" for c in p)
            self._reply(f"[G54:{vec(self.g54)}]")
            self._reply(f"[G92:{vec(self.g92)}]")
        elif line == "$G":
            self._reply(f"[GC:G{self.motion} G54 G17 G21 G{90 if self.absolute else 91} "
                        f"G94 M{3 if self.spindle else 5} M9 T0 F{self.feed:g} S{self.s}]")
        elif line == "$I":
            self._reply("[VER:1.3a.20221114:]")
            self._reply("[OPT:MPHB]")
        elif line == "$X":
            self._alarm = False
            self._reply("[MSG:Caution: Unlocked]")
        elif line == "$H":
            return self._reply("error:5")
        self._reply("ok")

    def _come_to_rest(self) -> None:
        """Only here the board looks at $1; a new value does nothing by itself."""
        if not self._planner and self.settings[1] != "255":
            self.motors_on = False

    def _soft_reset(self) -> None:
        self._tick()
        moving = bool(self._planner) and not self._held
        self._rx.clear()
        self._planner.clear()
        self._come_to_rest()
        self._dwell_until = None
        self._held = self._jogging = False
        self._reset_state()
        self._reply("")
        self._reply(self.BANNER)
        if moving:
            self._alarm = True
            self._reply("ALARM:3")

    def _reset_state(self) -> None:
        self.motion, self.absolute, self.feed = 0, True, 0.0
        self.s, self.spindle = 0, False
        self.g92 = [0.0, 0.0, 0.0]

    # -- time -------------------------------------------------------------- #
    def _tick(self) -> None:
        now = self._clock()
        elapsed = (now - self._last_tick) * (self.speed or 0.0)
        self._last_tick = now
        if self._held:
            if self._dwell_until is not None and self.speed:
                self._dwell_until += elapsed / self.speed
            return
        if self._dwell_until is not None and now >= self._dwell_until:
            self._dwell_until = None
            self._reply("ok")
        ran = bool(self._planner)
        while self._planner and elapsed > 0:
            block = self._planner[0]
            used = min(elapsed, block.left)
            fraction = used / block.left if block.left > 0 else 1.0
            self.mpos = [p + (t - p) * fraction for p, t in zip(self.mpos, block.target)]
            block.left -= used
            elapsed -= used
            if block.left <= 1e-9:
                self.mpos = list(block.target)
                self._planner.popleft()
            else:
                break
        self._jogging = self._jogging and bool(self._planner)
        if ran and not self._planner:
            self._come_to_rest()

    # -- replies ----------------------------------------------------------- #
    def _status(self) -> str:
        state = ("Alarm" if self._alarm else "Hold:0" if self._held else
                 "Jog" if self._jogging else
                 "Run" if self._planner or self._dwell_until is not None else "Idle")
        pos = ",".join(f"{p:.3f}" for p in self.mpos)
        wco = ",".join(f"{a + b:.3f}" for a, b in zip(self.g54, self.g92))
        return f"<{state}|MPos:{pos}|FS:0,0|Pn:XY|WCO:{wco}>"

    def _reply(self, text: str) -> None:
        self._out.extend((text + "\r\n").encode())

    def power_cycle(self) -> None:
        """Lose the position, keep G54 (it lives in flash)."""
        with self._lock:
            self._soft_reset()
            self._alarm = False
            self.mpos = [0.0, 0.0, 0.0]
