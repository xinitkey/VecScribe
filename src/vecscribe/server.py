"""Local web interface."""

from __future__ import annotations

import json
import signal
import sys
import threading
import time
from importlib import resources
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional, Sequence
from urllib.parse import urlsplit

from fastapi import FastAPI, File, Form, Request, UploadFile
from fastapi.responses import HTMLResponse, JSONResponse
from fastapi.staticfiles import StaticFiles
from pydantic import BaseModel, Field
from starlette.concurrency import run_in_threadpool

from . import __version__
from .device.grbl import ControllerError
from .device.guard import NotReadyError
from .document import DocumentError
from .fonts import FontError
from .gcode.check import UnsafeProgramError
from .geometry import OutOfBoundsError
from .layout.sheets import SheetError
from .layout.typeface import TypefaceError
from .notebook import NoteError
from .notes import Note
from .preferences import PreferencesError
from .profile import ProfileError
from .studio import Studio, StudioError, report_dict
from .update import UpdateError, Updater, running_program, tidy_in_background

MAX_UPLOAD = 64 * 1024 * 1024
ABANDONED = 600.0       # seconds without a page; hidden ones still ask once a minute
LOCAL_HOSTS = ("localhost", "127.0.0.1", "[::1]")

# expected refusals: the message is for the person, the code for the interface
REFUSALS = (ControllerError, DocumentError, FontError, NoteError, NotReadyError, OutOfBoundsError,
            PreferencesError, ProfileError, SheetError, StudioError, TypefaceError,
            UnsafeProgramError, UpdateError)


class NoteRequest(BaseModel):
    text: str
    format: str = "markdown"
    font: Optional[str] = None
    sheet: str = "notebook"
    overrides: Dict[str, Any] = {}
    style: Dict[str, Any] = {}


class DraftRequest(BaseModel):
    text: str
    format: str = "markdown"
    note: Optional[str] = None          # the note it is kept in, "" for none


class SavedNote(BaseModel):
    title: Optional[str] = None         # None keeps it, "" is the first words
    text: str
    format: str = "markdown"
    snapshot: bool = False              # keep this text as a version too
    rev: Optional[int] = None           # what the writer saw; if it is behind, what is overwritten is kept


class RenamedNote(BaseModel):
    title: str


class CopiedNote(BaseModel):
    title: Optional[str] = None


class ProgramRequest(BaseModel):
    strokes: List[List[float]]          # x, y, x, y, ... in millimetres
    width: float = Field(gt=0, le=1000)
    height: float = Field(gt=0, le=1000)
    optimize: bool = True


class ConnectRequest(BaseModel):
    port: str
    baudrate: int = 115200


class CommandRequest(BaseModel):
    action: str
    dx: float = 0.0
    dy: float = 0.0
    dz: float = 0.0
    mechanism: str = "z"
    direction: str = ""
    value: float = 0.0


class DrawRequest(BaseModel):
    gcode: str
    label: str = ""
    width: Optional[float] = Field(default=None, gt=0, le=1000)     # of the sheet, to allow
    height: Optional[float] = Field(default=None, gt=0, le=1000)    # changes during a pause


class ResetRequest(BaseModel):
    part: str               # pen, axes or speed


class ContinueRequest(BaseModel):
    first: int = Field(ge=0)


class OutlineRequest(BaseModel):
    width: float = Field(gt=0, le=1000)
    height: float = Field(gt=0, le=1000)


class PictureTextRequest(BaseModel):
    name: str
    rotate: int = 0


def _turns(rotate: int) -> int:
    if rotate not in (0, 90, 180, 270):
        raise StudioError("rotate by 0, 90, 180 or 270 degrees")
    return rotate


def note_dict(note: Note) -> Dict[str, Any]:
    s = note.spec
    return {"sheets": [[[round(v, 3) for p in stroke for v in p] for stroke in sheet]
                       for sheet in note.sheets],
            "missing": note.missing, "left_out": note.left_out, "problems": note.problems, "mode": note.mode, "scale": note.scale, "width": s.width, "height": s.height, "reach": note.reach,
            "grid": {"cell": s.cell, "x": s.grid_x, "y": s.grid_y},
            "elements": [{**{k: round(v, 3) if isinstance(v, float) else v for k, v in vars(e).items()},
                          "columns": [round(w, 3) for w in e.columns], "lines": note.places.get(e.block)} for e in note.elements],
            "words": [[w.sheet, w.block, round(w.x, 1), round(w.y, 1), round(w.width, 1), w.text] for w in note.words],
            "places": {str(n): lines for n, lines in note.places.items()}}


def create_app(studio: Optional[Studio] = None, hosts: Sequence[str] = LOCAL_HOSTS,
               updater: Optional[Updater] = None) -> FastAPI:
    """hosts: names the interface may be opened under; empty allows any."""
    st = studio or Studio()
    up = updater or Updater(running_program())
    app = FastAPI(title="VecScribe", docs_url="/api/docs", openapi_url="/api/openapi.json",
                  redoc_url=None)
    app.state.studio = st
    app.state.seen = time.monotonic()       # when a page was last heard of

    @app.middleware("http")
    async def same_site_only(request: Request, call_next):
        """A web page open in the same browser must not drive the plotter.

        Checking the Host header defeats DNS rebinding, checking Origin defeats
        forms and scripts of other sites.
        """
        host = request.headers.get("host", "")
        if hosts and (urlsplit("//" + host).hostname or "") not in {h.strip("[]") for h in hosts}:
            return JSONResponse({"error": f"unexpected host {host!r}", "code": "host"}, 403)
        origin = request.headers.get("origin")
        if origin and request.method not in ("GET", "HEAD") and urlsplit(origin).netloc != host:
            return JSONResponse({"error": "cross-site request refused", "code": "origin"}, 403)
        response = await call_next(request)
        # or after an update the browser may mix the new page with the old script
        response.headers["Cache-Control"] = "no-cache"
        return response

    async def refuse(request: Request, exc: Exception) -> JSONResponse:
        code = getattr(exc, "code", None) or type(exc).__name__
        values = getattr(exc, "values", None)
        return JSONResponse({"error": str(exc), "code": code, **({"values": values} if values else {})}, 400)

    for kind in REFUSALS:
        app.add_exception_handler(kind, refuse)

    async def upload(file: UploadFile) -> bytes:
        data = await file.read(MAX_UPLOAD + 1)
        if len(data) > MAX_UPLOAD:
            raise StudioError("the file is too large")
        return data

    # -- notes ------------------------------------------------------------------ #
    @app.get("/api/presets")
    def presets():
        return st.presets()

    @app.get("/api/preferences")
    def preferences():
        return st.preferences.get()

    @app.patch("/api/preferences")
    def update_preferences(patch: Dict[str, Any]):
        return st.preferences.update(patch)

    @app.get("/api/draft")
    def draft():
        return st.draft.get()

    @app.put("/api/draft")
    def keep_draft(r: DraftRequest):
        st.draft.update(r.model_dump(exclude_none=True))
        return {"ok": True}

    @app.get("/api/notes")
    def notes(deleted: bool = False):
        return {"notes": st.notes.list(deleted)}

    @app.post("/api/notes")
    def create_note(r: SavedNote):
        return st.notes.save(None, r.title, r.text, r.format, r.snapshot)

    @app.get("/api/notes/{note_id}")
    def get_note(note_id: str):
        return st.notes.get(note_id)

    @app.put("/api/notes/{note_id}")
    def save_note(note_id: str, r: SavedNote):
        return st.notes.save(note_id, r.title, r.text, r.format, r.snapshot, r.rev)

    @app.patch("/api/notes/{note_id}")
    def rename_note(note_id: str, r: RenamedNote):
        return st.notes.rename(note_id, r.title)

    @app.delete("/api/notes/{note_id}")
    def delete_note(note_id: str):
        st.notes.remove(note_id)
        return {"ok": True}

    @app.post("/api/notes/{note_id}/copy")
    def copy_note(note_id: str, r: CopiedNote = CopiedNote()):
        return st.notes.duplicate(note_id, r.title)

    @app.post("/api/notes/{note_id}/restore")
    def restore_note(note_id: str):
        return st.notes.restore(note_id)

    @app.get("/api/notes/{note_id}/versions")
    def note_versions(note_id: str):
        return {"versions": st.notes.versions(note_id)}

    @app.get("/api/notes/{note_id}/versions/{n}")
    def note_version(note_id: str, n: int):
        return st.notes.get_version(note_id, n)

    @app.post("/api/note")
    def note(r: NoteRequest):
        return note_dict(st.note_text(r.text, r.format, r.font, r.sheet, r.overrides, r.style))

    @app.post("/api/note/file")
    async def note_file(file: UploadFile = File(...), options: str = Form("{}")):
        try:
            o = json.loads(options)
            if not isinstance(o, dict) or not all(isinstance(o.get(k) or {}, dict) for k in ("photo", "drawing")):
                raise ValueError("expected an object")
        except ValueError as e:
            raise StudioError(f"bad options: {e}") from None
        data = await upload(file)
        # tracing a PDF page takes seconds; keep the event loop free
        return note_dict(await run_in_threadpool(
            st.note_file, data, file.filename or "", o.get("font"), o.get("sheet", "notebook"),
            o.get("overrides"), o.get("style"), str(o.get("pages", "")), bool(o.get("trace")),
            o.get("photo") or {}, o.get("drawing"), None, o.get("pictures", True) is not False))

    @app.post("/api/file/text")
    async def file_text(file: UploadFile = File(...), pages: str = Form(""), pictures: bool = Form(True)):
        data = await upload(file)
        text, fmt = await run_in_threadpool(st.file_text, data, file.filename or "", pages, pictures)
        return {"text": text, "format": fmt}

    @app.post("/api/pictures")
    async def add_picture(file: UploadFile = File(...)):
        data = await upload(file)
        return {"name": await run_in_threadpool(st.add_picture, data, file.filename or "")}

    @app.post("/api/pictures/text")
    async def picture_text(r: PictureTextRequest):
        return {"text": await run_in_threadpool(st.picture_text, r.name, _turns(r.rotate))}

    @app.post("/api/photo/text")
    async def photo_text(file: UploadFile = File(...), rotate: int = Form(0)):
        rotate = _turns(rotate)
        data = await upload(file)
        return {"text": await run_in_threadpool(st.photo_text, data, rotate)}

    @app.post("/api/program")
    def program(r: ProgramRequest):
        if any(len(s) % 2 or not s for s in r.strokes):
            raise StudioError("a stroke must hold x, y pairs")
        strokes = [list(zip(s[::2], s[1::2])) for s in r.strokes]
        p = st.program(strokes, r.width, r.height, r.optimize)
        return {"gcode": p.gcode, "report": report_dict(p.report),
                "ink": st.ink(p.gcode, r.width, r.height)}

    # -- fonts ------------------------------------------------------------------- #
    @app.get("/api/fonts")
    def fonts():
        return [vars(f) for f in st.fonts.list()]

    @app.get("/api/fonts/samples")
    def font_samples(text: str = ""):
        return st.font_samples(text)

    @app.post("/api/fonts")
    async def add_font(file: UploadFile = File(...), name: str = Form(""), chars: str = Form("")):
        data = await upload(file)
        return vars(await run_in_threadpool(st.fonts.add_ttf, data, file.filename or "", name, chars))

    @app.delete("/api/fonts/{font_id}")
    def remove_font(font_id: str):
        st.fonts.remove(font_id)
        return {"ok": True}

    # -- plotter ------------------------------------------------------------------ #
    @app.get("/api/profile")
    def profile():
        return st.profiles.get().to_dict()

    @app.patch("/api/profile")
    def update_profile(patch: Dict[str, Any]):
        return st.update_profile(patch)

    @app.post("/api/profile/reset")
    def reset_profile(r: ResetRequest):
        return st.reset_profile(r.part)

    @app.get("/api/ports")
    def ports():
        return st.ports()

    @app.get("/api/status")
    def status():
        app.state.seen = time.monotonic()
        return {**st.status(), "job": st.job_status().to_dict(), "unfinished": st.unfinished_sheet()}

    @app.post("/api/connect")
    def connect(r: ConnectRequest):
        return st.connect(r.port, r.baudrate)

    @app.post("/api/disconnect")
    def disconnect():
        return st.disconnect()

    @app.post("/api/command")
    def command(r: CommandRequest):
        st.command(**r.model_dump())
        return {"ok": True}

    @app.post("/api/position")
    def position():
        return st.position()

    @app.post("/api/draw")
    def draw(r: DrawRequest):
        return st.draw(r.gcode, r.label, r.width, r.height).to_dict()

    @app.post("/api/outline")
    def outline(r: OutlineRequest):
        return st.trace_outline(r.width, r.height).to_dict()

    @app.get("/api/unfinished")
    def unfinished():
        return st.unfinished_ink()

    @app.post("/api/unfinished")
    def go_on(r: ContinueRequest):
        return st.continue_sheet(r.first).to_dict()

    @app.delete("/api/unfinished")
    def forget_unfinished():
        st.forget_unfinished()
        return {"ok": True}

    @app.get("/api/job/ink")
    def job_ink():
        return st.job_ink()

    @app.post("/api/job/{action}")
    def job(action: str):
        if action not in ("pause", "resume", "cancel"):
            raise StudioError(f"unknown action: {action}")
        return st.job_control(action).to_dict()

    # -- the end -------------------------------------------------------------------- #
    @app.post("/api/quit")
    def leave():
        if st.drawing:
            raise StudioError("the plotter is drawing", code="busy")
        st.release()
        threading.Timer(0.5, up.stop_server).start()        # after this answer
        return st.status()

    # -- updates ------------------------------------------------------------------ #
    @app.get("/api/update")
    def update():
        if st.preferences.get().get("checkUpdates", True):
            up.check_in_background()
        return up.status()

    @app.post("/api/update/check")
    def check_for_update():
        return up.check()

    @app.post("/api/update/install")
    def install_update():
        if st.drawing:
            raise StudioError("the plotter is drawing", code="busy")
        return up.install(st.release)

    web = Path(str(resources.files("vecscribe") / "web"))
    # 0.1.0 let browsers keep its files: a new version asks for them by a new name
    page = (web / "index.html").read_text("utf-8").replace("?v=dev", "?v=" + __version__)

    @app.get("/", include_in_schema=False)
    def index():
        return HTMLResponse(page)

    app.mount("/", StaticFiles(directory=web, html=True), name="web")
    return app


def serve(host: str = "127.0.0.1", port: int = 8765, allowed: Sequence[str] = ()) -> Updater:
    """Serve until stopped; the updater tells whether a new version waits to start."""
    import uvicorn
    hosts: List[str] = [*LOCAL_HOSTS, *allowed]
    if host not in hosts and host not in ("0.0.0.0", "::"):
        hosts.append(host)
    updater = Updater(running_program())
    if updater.program:
        tidy_in_background(updater.program)
    studio = Studio()
    app = create_app(studio, hosts, updater)
    server = uvicorn.Server(uvicorn.Config(
        app, host=host, port=port, log_level="warning", timeout_graceful_shutdown=3))

    def stop() -> None:
        server.should_exit = True
    updater.stop_server = stop
    _when_told_to_end(stop)
    kept = _when_the_window_closes(lambda: studio.close(patience=0))
    threading.Thread(target=watch, args=(app, studio), name="abandoned", daemon=True).start()
    try:
        server.run()
    except KeyboardInterrupt:
        pass
    finally:
        studio.close()      # motors off
        del kept
    return updater


def watch(app: FastAPI, studio: Studio, every: float = 15.0) -> None:
    """Let the plotter go when every page was closed: nobody needs warm motors then."""
    while not studio.closed:
        time.sleep(every)
        if time.monotonic() - app.state.seen > ABANDONED:
            studio.abandon()


def _when_told_to_end(stop: Callable[[], None]) -> None:
    """Closing a terminal sends SIGHUP.  uvicorn takes SIGTERM while it runs and passes it on afterwards."""
    for name in ("SIGTERM", "SIGHUP"):
        if hasattr(signal, name) and threading.current_thread() is threading.main_thread():
            signal.signal(getattr(signal, name), lambda *_: stop())


def _when_the_window_closes(action: Callable[[], None]) -> Any:
    """Windows ends a program about five seconds after its window is closed, with no signal."""
    if sys.platform != "win32":
        return None
    import ctypes

    @ctypes.WINFUNCTYPE(ctypes.c_int, ctypes.c_uint)
    def handler(event: int) -> int:
        if event not in (2, 5, 6):      # window closed, logging off, shutting down
            return 0
        action()
        return 1
    ctypes.windll.kernel32.SetConsoleCtrlHandler(handler, 1)
    return handler                      # alive for as long as Windows may call it
