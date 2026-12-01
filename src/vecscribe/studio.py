"""The application: notes, programs, the plotter.  The web API and the command
line are thin layers over this class, so the rules live in one place."""

from __future__ import annotations

import dataclasses
import threading
import time
from contextlib import nullcontext
from typing import Any, Callable, Dict, List, Optional, Sequence, Tuple

from .bridge import keep_awake
from .device.grbl import GrblController
from .device.guard import PlotterGuard
from .device.job import Job, JobPart, JobSpec, JobStatus
from .device.transport import is_simulator
from .document.drawing import DrawingOptions, is_drawing
from .document import file_as_text, parse_text, to_markdown
from .document.photo import PhotoOptions
from .document.picture import PictureStore
from .document.scan import read_photo
from .fonts import TECHNICAL_FONT, FontLibrary
from .gcode.check import ProgramReport
from .geometry import Stroke
from .layout.sheets import SHEETS, HandStyle, SheetSpec
from .notebook import NoteStore
from .notes import Note, NoteOptions, note_from_file, note_from_text, parse_page_list
from .plotting import Program, job_part, make_program, program_to_sheet, rest_of_sheet
from .preferences import Preferences
from .preview import render_sheet
from .profile import MachineProfile, ProfileStore
from .unfinished import SheetPlan, Unfinished


class StudioError(Exception):
    """A refused request; ``code`` is stable, for clients that translate it."""

    def __init__(self, message: str, code: str = "request") -> None:
        super().__init__(message)
        self.code = code


def _busy() -> StudioError:
    return StudioError("the plotter is drawing", code="busy")


def _restarting() -> StudioError:
    return StudioError("VecScribe is restarting", code="restarting")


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
        self.draft = self.preferences.draft
        self.pictures = PictureStore(self.preferences.path.with_name("pictures"))
        self.notes = NoteStore(self.preferences.path.with_name("notes"))
        self.controller: Optional[GrblController] = None
        self.guard: Optional[PlotterGuard] = None
        self._port = ""
        self.unfinished = Unfinished(self.preferences.path.parent)
        self._device_lock = threading.RLock()
        self._job: Optional[Job] = None
        self._plan: Optional[SheetPlan] = None      # of the job; None if it cannot be changed
        self._job_count = 0
        self._closing = False
        self._motors_left = False       # the last plotter was lost with its motors on

    # -- notes --------------------------------------------------------------- #
    @staticmethod
    def presets() -> Dict[str, Any]:
        return {"sheets": [dataclasses.asdict(s) for s in SHEETS.values()],
                "style": dataclasses.asdict(HandStyle())}

    def _options(self, font: Optional[str], sheet: str, overrides: Optional[Dict[str, Any]],
                 style: Optional[Dict[str, Any]], pictures: Optional[Callable[[str], Optional[bytes]]] = None) -> NoteOptions:
        return NoteOptions.build(sheet, overrides, style, self.fonts.chain(font), self.profiles.get(),
                                 self.fonts.chain(TECHNICAL_FONT), pictures or self.pictures.get)

    def note_text(self, text: str, fmt: str = "markdown", font: Optional[str] = None,
                  sheet: str = "notebook", overrides: Optional[Dict[str, Any]] = None,
                  style: Optional[Dict[str, Any]] = None) -> Note:
        return note_from_text(text, fmt, self._options(font, sheet, overrides, style))

    def note_file(self, data: bytes, filename: str, font: Optional[str] = None,
                  sheet: str = "notebook", overrides: Optional[Dict[str, Any]] = None,
                  style: Optional[Dict[str, Any]] = None, pages: str = "",
                  trace: bool = False, photo: Optional[Dict[str, Any]] = None,
                  drawing: Optional[Dict[str, Any]] = None,
                  pictures: Optional[Callable[[str], Optional[bytes]]] = None, draw_pictures: bool = True) -> Note:
        """pictures: where a Markdown file finds those it mentions; draw_pictures: those of any document."""
        lines = None
        if is_drawing(filename, drawing is not None):
            lines = DrawingOptions.build(drawing or {})
            font = TECHNICAL_FONT if lines.lettering == "technical" else font
        return note_from_file(data, filename, self._options(font, sheet, overrides, style, pictures),
                              parse_page_list(pages), trace, PhotoOptions.build(photo or {}), lines, draw_pictures)

    def file_text(self, data: bytes, filename: str, pages: str = "", pictures: bool = True) -> Tuple[str, str]:
        """A file as a text to be edited, and the format of that text."""
        return file_as_text(data, filename, parse_page_list(pages),
                            (lambda p: self.pictures.add(p.name, p.data)) if pictures else None)

    def add_picture(self, data: bytes, filename: str) -> str:
        """The name a text mentions it by."""
        self.pictures.tidy(str(self.draft.get().get("text", "")) + "\n" + self.notes.pictures())
        return self.pictures.add(filename, data)

    @staticmethod
    def photo_text(data: bytes, rotate: int = 0) -> str:
        """What is written on a photo, to be corrected before it is written again."""
        return read_photo(data, rotate)

    def picture_text(self, name: str, rotate: int = 0) -> str:
        """What is written on a picture of the text, as Markdown that may stand in its place."""
        data = self.pictures.get(name)
        if data is None:
            raise StudioError(f"no such picture: {name}", code="no_picture")
        return to_markdown(parse_text(read_photo(data, rotate), "plain"))

    def font_samples(self, text: str) -> List[Dict[str, Any]]:
        """The text in every font, for choosing one."""
        spec = SheetSpec("sample", 150.0, 26.0, 0.0, 10.0, left=3.0, right=3.0, top=2.0, bottom=2.0)
        style = HandStyle(x_height=3.0, indent=0.0, hyphenate=False)
        out = []
        for info in self.fonts.list():
            note = note_from_text(text[:200], "plain", NoteOptions(spec, style, self.fonts.chain(info.id)))
            out.append({"id": info.id, "name": info.name, "bundled": info.bundled, "width": spec.width, "height": spec.height,
                        "strokes": [[round(v, 2) for p in s for v in p] for s in note.sheets[0]]})
        return out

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
        """Also while a sheet is paused: the rest of it is drawn with the new values."""
        with self._device_lock:
            if self.moving:
                raise _busy()
            before = self.profiles.get()
            after = self.profiles.update(patch)
            if self.guard and after.axes != before.axes:
                self.guard.forget_origin()      # the corner may be another one now
            return after.to_dict()

    def reset_profile(self, part: str) -> Dict[str, Any]:
        """What was calibrated becomes unknown again, so it has to be calibrated before anything is drawn."""
        fresh = MachineProfile().to_dict()
        patches = {"pen": {"pen": fresh["pen"]}, "speed": {"motion": fresh["motion"]},
                   "axes": {k: fresh[k] for k in ("axes", "travel_x", "travel_y")}}
        if part not in patches:
            raise StudioError(f"unknown part: {part}")
        return self.update_profile(patches[part])

    # -- plotter ----------------------------------------------------------------- #
    @property
    def drawing(self) -> bool:
        """A job has begun and not ended; it may be paused."""
        return bool(self._job and self._job.running)

    @property
    def moving(self) -> bool:
        """The plotter belongs to the job; during a pause it does not."""
        return bool(self._job and self._job.running and not self._job.paused)

    def connect(self, port: str, baudrate: int = 115200, hold: bool = True) -> Dict[str, Any]:
        """hold: switch the motors on if that was chosen; without it nothing is written."""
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
            if hold:
                self.guard.hold_motors()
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

    @property
    def closed(self) -> bool:
        return self._closing

    def abandon(self) -> None:
        """Nobody looks at the plotter any more: disconnect it if its motors are held."""
        with self._device_lock:
            if self.guard and self.guard.holding and not self.drawing:
                self._drop()

    def close(self, patience: float = 10.0) -> None:
        """The program ends.  A job is cancelled, or stopped when there is no time for that."""
        job = self._job
        if job and job.running:
            job.cancel()
            deadline = time.monotonic() + patience
            while job.running and time.monotonic() < deadline:
                time.sleep(0.05)
            if job.running:
                job.stop()
        # a request may still hold the lock; motors that stay on are worse than a race
        locked = self._device_lock.acquire(timeout=2.0)
        try:
            self._closing = True
            self._drop()
        finally:
            if locked:
                self._device_lock.release()

    def _drop(self) -> None:
        c, g = self.controller, self.guard
        if c and g:
            self._motors_left = not g.let_go() if c.connected else g.holding
        if c:
            c.close()
        self.controller = self.guard = None

    def status(self) -> Dict[str, Any]:
        c, g = self.controller, self.guard
        if not (c and g and c.connected):
            return {"connected": False, "port": self._port, "message": c.last_message if c else "",
                    "motors_left_on": g.holding if g else self._motors_left}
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
        if action == "stop":            # works in any state, also mid-job, and waits for nobody
            return self.emergency_stop()
        with self._device_lock:         # a job must not begin or go on in the middle of it
            if self.moving:
                raise _busy()
            self._command(self._ready(), action, dx, dy, dz, mechanism, direction, value)

    @staticmethod
    def _command(g: PlotterGuard, action: str, dx: float, dy: float, dz: float,
                 mechanism: str, direction: str, value: float) -> None:
        actions: Dict[str, Callable[[], None]] = {
            "jog": lambda: g.jog(dx, dy, dz),
            "jog_page": lambda: g.jog_page(direction, value),
            "axis_test": lambda: g.axis_test(dx, dy),
            "pen_up": lambda: g.pen(False), "pen_down": lambda: g.pen(True),
            "pen_probe": lambda: g.pen_probe(mechanism, value), "pen_off": g.pen_off,
            "zero": g.zero, "zero_z": g.zero_z, "pen_is_up": g.pen_is_up, "go_home": g.go_to_origin,
            "unlock": g.unlock, "keep_motors_on": g.keep_motors_on,
            "free_motors": g.free_motors, "restore_g54": g.restore_g54,
        }
        if action not in actions:
            raise StudioError(f"unknown action: {action}")
        actions[action]()

    def position(self) -> Dict[str, float]:
        """Wait until the carriage stands still and tell where."""
        with self._device_lock:
            if self.moving:
                raise _busy()
            return self._ready().position()

    def emergency_stop(self) -> None:
        self._ready()
        if self._job and self._job.running:
            self._job.stop()
        else:
            self.controller.emergency_stop()

    # -- drawing --------------------------------------------------------------- #
    def draw(self, gcode: str, label: str = "", width: Optional[float] = None,
             height: Optional[float] = None) -> JobStatus:
        """Start a job.  It lives here, not in a browser tab.

        With the sheet size known, pen, speeds and axes can be changed while it is paused.
        """
        with self._device_lock:
            g = self._ready()
            if self.drawing:
                raise _busy()
            report = g.authorize(gcode)
            profile = self.profiles.get()
            plan = None
            if width and height:
                ink = program_to_sheet(gcode, width, height, profile)
                plan = SheetPlan([s.points for s in ink], width, height, label)
            return self._start(g, job_part(gcode, report, profile), label, plan)

    def _start(self, g: PlotterGuard, part: JobPart, label: str, plan: Optional[SheetPlan], drawn: int = 0) -> JobStatus:
        simulated = is_simulator(self._port)
        self._plan = plan
        self._job_count += 1
        if plan:
            self.unfinished.begin(plan, drawn, keep=not simulated)
        spec = JobSpec(part, g.give_up_lines, label, self._job_count, hold=plan is None,
                       before=lambda: g.arm_bridge(True), after=lambda: g.arm_bridge(False),
                       awake=nullcontext if simulated else keep_awake, drawn=drawn,
                       progress=self.unfinished.progress if plan else None,
                       ended=(lambda state: self.unfinished.end(state == "done")) if plan else None)
        self._job = Job(self.controller, spec).start()
        return self._job.status()

    # -- a sheet that was not finished ----------------------------------------------- #
    def unfinished_sheet(self) -> Optional[Dict[str, Any]]:
        left = self.unfinished
        if self.drawing or not left.plan:
            return None
        return {"label": left.plan.label, "drawn": left.drawn, "strokes": len(left.plan.strokes)}

    def unfinished_ink(self) -> Dict[str, Any]:
        plan = self.unfinished.plan
        if self.drawing or not plan:
            raise StudioError("there is no unfinished sheet", code="nothing_left")
        return {"width": plan.width, "height": plan.height, "drawn": self.unfinished.drawn, "label": plan.label,
                "strokes": [[round(v, 2) for p in s for v in p] for s in plan.strokes]}

    def continue_sheet(self, first: int) -> JobStatus:
        """Draw the strokes from ``first`` on, the way the profile says now."""
        with self._device_lock:
            g = self._ready()
            if self.drawing:
                raise _busy()
            plan = self.unfinished.plan
            if not plan or not 0 <= first < len(plan.strokes):
                raise StudioError("there is no unfinished sheet", code="nothing_left")
            profile = self.profiles.get()
            gcode = rest_of_sheet(plan.strokes[first:], plan.width, plan.height, profile).gcode
            return self._start(g, job_part(gcode, g.authorize(gcode), profile), plan.label, plan, first)

    def forget_unfinished(self) -> None:
        with self._device_lock:
            if self.drawing:
                raise _busy()
            self.unfinished.forget()

    def _resume(self) -> None:
        """Draw what is left, the way the profile says now."""
        with self._device_lock:
            job, plan = self._job, self._plan
            if job:
                job.let_go()
            if not (job and plan and job.paused):
                return
            g, profile = self._ready(), self.profiles.get()
            rest = plan.strokes[job.status().drawn:]
            gcode = rest_of_sheet(rest, plan.width, plan.height, profile).gcode
            job.resume(job_part(gcode, g.authorize(gcode), profile))

    def job_ink(self) -> Dict[str, Any]:
        """The strokes of the job in drawing order, on the sheet: [x, y, x, y, ...]."""
        strokes = self._plan.strokes if self._plan and self._job else []
        return {"id": self._job_count, "strokes": [[round(v, 2) for p in s for v in p] for s in strokes]}

    def trace_outline(self, width: float, height: float) -> JobStatus:
        """Follow the sheet's reachable outline with the pen up."""
        return self.draw(self._ready().frame_program(width, height), "outline")

    def job_status(self) -> JobStatus:
        return self._job.status() if self._job else JobStatus()

    def job_control(self, action: str) -> JobStatus:
        if self._job:
            {"pause": self._job.pause, "resume": self._resume, "cancel": self._job.cancel}[action]()
        return self.job_status()
