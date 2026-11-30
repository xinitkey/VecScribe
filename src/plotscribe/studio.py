"""The application: notes, programs, the plotter.  The web API and the command
line are thin layers over this class, so the rules live in one place."""

from __future__ import annotations

import dataclasses
import threading
from typing import Any, Callable, Dict, List, Optional, Sequence

from .device.grbl import GrblController
from .device.guard import PlotterGuard
from .device.job import Job, JobSpec, JobStatus
from .device.transport import is_simulator
from .fonts import FontLibrary
from .gcode.check import ProgramReport
from .geometry import Stroke
from .layout.sheets import SHEETS, HandStyle, SheetSpec
from .notes import Note, NoteOptions, note_from_file, note_from_text, parse_page_list
from .plotting import Program, make_program, program_to_sheet
from .preferences import Preferences
from .preview import render_sheet
from .profile import ProfileStore


class StudioError(Exception):
    """A refused request; ``code`` is stable, for clients that translate it."""

    def __init__(self, message: str, code: str = "request") -> None:
        super().__init__(message)
        self.code = code


def _busy() -> StudioError:
    return StudioError("the plotter is drawing", code="busy")


def _restarting() -> StudioError:
    return StudioError("PlotScribe is restarting", code="restarting")


def _port_name(info: Any) -> str:
    """What the system calls the adapter: "USB-SERIAL CH340 (COM3)" -> "USB-SERIAL CH340"."""
    name = (info.description or "").replace(f"({info.device})", "").strip()
    return "" if name in ("n/a", info.device) else name


def report_dict(r: ProgramReport) -> Dict[str, Any]:
    return {"lines": r.lines, "strokes": r.strokes, "bounds": r.bounds,
            "draw_mm": round(r.draw_mm, 1), "travel_mm": round(r.travel_mm, 1),
            "seconds": round(r.seconds)}


class Studio:
    def __init__(self, profiles: Optional[ProfileStore] = None,
                 fonts: Optional[FontLibrary] = None,
                 preferences: Optional[Preferences] = None) -> None:
        self.profiles = profiles or ProfileStore()
        self.fonts = fonts or FontLibrary()
        self.preferences = preferences or Preferences()
        self.controller: Optional[GrblController] = None
        self.guard: Optional[PlotterGuard] = None
        self._port = ""
        self._device_lock = threading.RLock()
        self._job: Optional[Job] = None
        self._closing = False

    # -- notes --------------------------------------------------------------- #
    @staticmethod
    def presets() -> Dict[str, Any]:
        return {"sheets": [dataclasses.asdict(s) for s in SHEETS.values()],
                "style": dataclasses.asdict(HandStyle())}

    def _options(self, font: Optional[str], sheet: str, overrides: Optional[Dict[str, Any]],
                 style: Optional[Dict[str, Any]]) -> NoteOptions:
        return NoteOptions.build(sheet, overrides, style, self.fonts.chain(font), self.profiles.get())

    def note_text(self, text: str, fmt: str = "markdown", font: Optional[str] = None,
                  sheet: str = "notebook", overrides: Optional[Dict[str, Any]] = None,
                  style: Optional[Dict[str, Any]] = None) -> Note:
        return note_from_text(text, fmt, self._options(font, sheet, overrides, style))

    def note_file(self, data: bytes, filename: str, font: Optional[str] = None,
                  sheet: str = "notebook", overrides: Optional[Dict[str, Any]] = None,
                  style: Optional[Dict[str, Any]] = None, pages: str = "",
                  trace: bool = False) -> Note:
        return note_from_file(data, filename, self._options(font, sheet, overrides, style),
                              parse_page_list(pages), trace)

    def program(self, strokes: Sequence[Stroke], width: float, height: float,
                optimize: bool = True) -> Program:
        return make_program(strokes, width, height, self.profiles.get(), optimize)

    def preview(self, gcode: str, spec: SheetSpec) -> bytes:
        """PNG drawn from the program itself, so it shows what would be sent."""
        ink = program_to_sheet(gcode, spec.width, spec.height, self.profiles.get())
        return render_sheet([s.points for s in ink], spec)

    def ink(self, gcode: str, width: float, height: float) -> List[List[float]]:
        """Strokes in drawing order as [first line, last line, x, y, x, y, ...]."""
        return [[s.first, s.last, *(round(v, 2) for p in s.points for v in p)]
                for s in program_to_sheet(gcode, width, height, self.profiles.get())]

    # -- profile --------------------------------------------------------------- #
    def update_profile(self, patch: Dict[str, Any]) -> Dict[str, Any]:
        if self.drawing:
            raise _busy()
        before = self.profiles.get()
        after = self.profiles.update(patch)
        if self.guard and after.axes != before.axes:
            self.guard.forget_origin()      # the corner may be another one now
        return after.to_dict()

    # -- plotter ----------------------------------------------------------------- #
    @property
    def drawing(self) -> bool:
        return bool(self._job and self._job.running)

    def connect(self, port: str, baudrate: int = 115200) -> Dict[str, Any]:
        with self._device_lock:
            if self.drawing:
                raise _busy()
            if self._closing:
                raise _restarting()
            self._drop()
            controller = GrblController(self.profiles.get().link.rx_budget)
            controller.connect(port, baudrate)
            self.controller = controller
            self.guard = PlotterGuard(controller, self.profiles, simulated=is_simulator(port))
            self._port = port
            if not is_simulator(port):
                self.profiles.update({"link": {"port": port, "baudrate": baudrate}})
            return self.status()

    def disconnect(self) -> Dict[str, Any]:
        with self._device_lock:
            if self.drawing:
                raise _busy()
            self._drop()
            return self.status()

    def release(self) -> None:
        """Let go of the plotter for good, unless it is drawing."""
        with self._device_lock:
            self.disconnect()
            self._closing = True

    def _drop(self) -> None:
        if self.controller:
            self.controller.close()
        self.controller = self.guard = None

    def status(self) -> Dict[str, Any]:
        c, g = self.controller, self.guard
        if not (c and g and c.connected):
            return {"connected": False, "port": self._port,
                    "message": c.last_message if c else ""}
        return {"connected": True, "port": self._port, "machine": c.state,
                "message": c.last_message, **g.status()}

    def ports(self) -> List[Dict[str, str]]:
        """The saved port, what is plugged in (USB first: a plotter is never the
        COM1 on the mainboard), the simulator."""
        from serial.tools.list_ports import comports
        saved = self.profiles.get().link.port
        found = sorted(comports(), key=lambda p: (p.device != saved, p.vid is None, p.device))
        ports = [{"port": p.device, "name": _port_name(p)} for p in found]
        if saved and saved not in {p.device for p in found}:
            ports.insert(0, {"port": saved, "name": ""})
        return ports + [{"port": "demo", "name": ""}]

    def _ready(self) -> PlotterGuard:
        if not (self.controller and self.guard and self.controller.connected):
            raise StudioError("the plotter is not connected", code="no_device")
        return self.guard

    def command(self, action: str, dx: float = 0.0, dy: float = 0.0, dz: float = 0.0,
                mechanism: str = "z", direction: str = "", value: float = 0.0) -> None:
        g = self._ready()
        if action == "stop":            # works in any state, also mid-job
            return self.emergency_stop()
        if self.drawing:
            raise _busy()
        actions: Dict[str, Callable[[], None]] = {
            "jog": lambda: g.jog(dx, dy, dz),
            "jog_page": lambda: g.jog_page(direction, value),
            "axis_test": lambda: g.axis_test(dx, dy),
            "pen_up": lambda: g.pen(False), "pen_down": lambda: g.pen(True),
            "pen_probe": lambda: g.pen_probe(mechanism, value), "pen_off": g.pen_off,
            "zero": g.zero, "zero_z": g.zero_z, "pen_is_up": g.pen_is_up, "go_home": g.go_to_origin,
            "unlock": g.unlock, "keep_motors_on": g.keep_motors_on, "restore_g54": g.restore_g54,
        }
        if action not in actions:
            raise StudioError(f"unknown action: {action}")
        actions[action]()

    def position(self) -> Dict[str, float]:
        """Wait until the carriage stands still and tell where."""
        g = self._ready()
        if self.drawing:
            raise _busy()
        return g.position()

    def emergency_stop(self) -> None:
        self._ready()
        if self._job and self._job.running:
            self._job.stop()
        else:
            self.controller.emergency_stop()

    # -- drawing --------------------------------------------------------------- #
    def draw(self, gcode: str, label: str = "") -> JobStatus:
        """Start a job.  It lives here, not in a browser tab."""
        with self._device_lock:
            g = self._ready()
            if self.drawing:
                raise _busy()
            report = g.authorize(gcode)
            spec = JobSpec(gcode, g.finish_lines(), label, round(report.seconds),
                           before=lambda: g.arm_bridge(True), after=lambda: g.arm_bridge(False))
            self._job = Job(self.controller, spec).start()
            return self._job.status()

    def trace_outline(self, width: float, height: float) -> JobStatus:
        """Follow the sheet's reachable outline with the pen up."""
        return self.draw(self._ready().frame_program(width, height), "outline")

    def job_status(self) -> JobStatus:
        return self._job.status() if self._job else JobStatus()

    def job_control(self, action: str) -> JobStatus:
        if self._job:
            {"pause": self._job.pause, "resume": self._job.resume, "cancel": self._job.cancel}[action]()
        return self.job_status()
