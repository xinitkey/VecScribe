"""Command line."""

from __future__ import annotations

import argparse
import json
import socket
import sys
import time
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional, Sequence

from . import __version__
from .layout.sheets import SHEETS, HandStyle, make_sheet
from .server import REFUSALS
from .studio import Studio, StudioError

EXPECTED = (*REFUSALS, OSError)


def build_parser() -> argparse.ArgumentParser:
    parser = argparse.ArgumentParser(prog="vecscribe", description="Hand-written notes on a pen plotter.")
    parser.add_argument("--version", action="version", version=f"vecscribe {__version__}")
    sub = parser.add_subparsers(dest="command")

    p = sub.add_parser("serve", help="open the web interface (default)")
    p.add_argument("--host", default="127.0.0.1", help="address to listen on; the plotter has no "
                   "password, so anything but 127.0.0.1 lets others on the network drive it")
    p.add_argument("--port", type=int, default=8765)
    p.add_argument("--allow-host", action="append", default=[], metavar="NAME",
                   help="extra host name the page may be opened under")
    p.add_argument("--no-browser", action="store_true")
    # how an older version starts the one that replaces it: never remove or rename
    p.add_argument("--after-update", action="store_true", help=argparse.SUPPRESS)
    p.set_defaults(func=cmd_serve)

    p = sub.add_parser("write", help="write a note (or --dry-run)")
    src = p.add_mutually_exclusive_group(required=True)
    src.add_argument("file", nargs="?", help=".txt, .md, .docx, .pdf, .xlsx, .ods, .csv, a photo, .dxf or .svg")
    src.add_argument("--text", help="text to write (Markdown)")
    p.add_argument("--font", help="font id, see 'vecscribe fonts'")
    p.add_argument("--sheet", default="notebook", choices=sorted(SHEETS))
    p.add_argument("--set", dest="values", action="append", default=[], metavar="NAME=VALUE",
                   help="sheet or style value, e.g. --set line_step=5 --set x_height=2.2")
    p.add_argument("--pages", default="", help="PDF pages or sheets of a book to read, e.g. 1,3-5")
    p.add_argument("--trace", action="store_true", help="copy the look of a PDF page")
    p.add_argument("--photo", dest="photo", action="append", default=[], metavar="NAME=VALUE",
                   help="for a photo: mode=auto|pen|contours|lines|waves|hatch|shade, detail=coarse|normal|fine, dark=-50..50, "
                        "size=10..100, rotate=0|90|180|270, fit=whole|fill|stretch")
    p.add_argument("--drawing", action="append", metavar="NAME=VALUE",
                   help="for a drawing (DXF, SVG; with this option also PDF): scale=0.5 (0: fit the sheet), "
                        "rotate=0|90|180|270, thick=true|false, lettering=technical|chosen")
    p.add_argument("--only", type=int, help="write only this sheet (1-based)")
    p.add_argument("--dry-run", action="store_true",
                   help="no device: save the g-code and a picture of what it draws")
    p.add_argument("--out", default="vecscribe-out", help="directory for --dry-run files")
    p.add_argument("--port", help="COM3, /dev/cu.*, socket://host:7000, demo (default: the last used)")
    p.set_defaults(func=cmd_write)

    p = sub.add_parser("query", help="read the plotter's status and settings; moves nothing")
    p.add_argument("--port")
    p.set_defaults(func=cmd_query)

    p = sub.add_parser("profile", help="show or change the machine profile")
    p.add_argument("--set", dest="values", action="append", default=[], metavar="PATH=VALUE",
                   help="e.g. --set pen.z_down=3.5")
    p.set_defaults(func=cmd_profile)

    p = sub.add_parser("fonts", help="list fonts, or convert a TTF/OTF")
    p.add_argument("--add", metavar="FILE", help="TTF/OTF to convert")
    p.add_argument("--name", default="")
    p.set_defaults(func=cmd_fonts)
    return parser


def main(argv: Optional[Sequence[str]] = None) -> int:
    for stream in (sys.stdout, sys.stderr):
        if hasattr(stream, "reconfigure"):      # a console that cannot show a letter must not crash us
            stream.reconfigure(errors="replace")
    args = build_parser().parse_args(argv)
    if not args.command:
        from .launch import attach
        if attach(sys.argv[1:] if argv is None else argv):
            return 0
        args = build_parser().parse_args(["serve"])
    try:
        return int(args.func(args) or 0)
    except EXPECTED as e:
        print(f"error: {e}", file=sys.stderr)
        return 1


# -- helpers ----------------------------------------------------------------------- #
def _parse(text: str) -> Any:
    try:
        return json.loads(text)
    except json.JSONDecodeError:
        return text


def _pairs(items: List[str]) -> Dict[str, Any]:
    out: Dict[str, Any] = {}
    for item in items:
        name, eq, value = item.partition("=")
        if not eq:
            raise StudioError(f"expected NAME=VALUE, got {item!r}")
        out[name.strip()] = _parse(value.strip())
    return out


def _confirm(question: str) -> None:
    if not sys.stdin.isatty():
        raise StudioError("confirmation needed: run this in a terminal")
    if input(f"{question} [y/N] ").strip().lower() not in ("y", "yes", "д", "да"):
        raise StudioError("stopped")


def _clock(seconds: float) -> str:
    m, s = divmod(int(seconds), 60)
    h, m = divmod(m, 60)
    return f"{h}:{m:02d}:{s:02d}" if h else f"{m}:{s:02d}"


def _free_port(host: str, port: int, tries: int = 20) -> int:
    """The wanted port, or the next one nobody listens on."""
    for candidate in range(port, port + tries):
        with socket.socket() as s:
            if sys.platform != "win32":
                s.setsockopt(socket.SOL_SOCKET, socket.SO_REUSEADDR, 1)
            try:
                s.bind((host, candidate))
                return candidate
            except OSError:
                continue
    raise StudioError(f"ports {port} to {port + tries - 1} are all in use")


def _wait_for_port(host: str, port: int, limit: float = 30.0) -> None:
    """The version this one replaces may still be closing."""
    deadline = time.monotonic() + limit
    while time.monotonic() < deadline:
        try:
            _free_port(host, port, tries=1)
            return
        except StudioError:
            time.sleep(0.3)


def _connect(studio: Studio, port: Optional[str], hold: bool = True) -> None:
    link = studio.profiles.get().link
    if not (port or link.port):
        raise StudioError("no port: use --port")
    studio.connect(port or link.port, link.baudrate, hold)


# -- commands ----------------------------------------------------------------------- #
def cmd_serve(args: argparse.Namespace) -> int:
    from .server import serve
    wanted = args.port
    if args.after_update:
        _wait_for_port(args.host, wanted)
    args.port = _free_port(args.host, wanted)
    url = f"http://localhost:{args.port}"
    print(f"VecScribe is at {url}  (Ctrl+C to quit)")
    if args.host not in ("127.0.0.1", "localhost", "::1"):
        print("warning: anyone who can reach this address can drive the plotter", file=sys.stderr)
    # after an update the page is open already, unless the port had to change
    if not (args.no_browser or args.after_update and args.port == wanted):
        import threading
        import webbrowser
        threading.Timer(1.0, webbrowser.open, (url,)).start()
    updater = serve(args.host, args.port, args.allow_host)
    if not updater.ready:
        return 0
    again = ["serve", "--host", args.host, "--port", str(args.port), "--after-update"]
    for name in args.allow_host:
        again += ["--allow-host", name]
    return updater.restart(again + ["--no-browser"] * args.no_browser)


def cmd_write(args: argparse.Namespace) -> int:
    studio = Studio()
    values = _pairs(args.values)
    style = {k: v for k, v in values.items() if k in vars(HandStyle())}
    overrides = {k: v for k, v in values.items() if k not in style}
    if args.file:
        note = studio.note_file(Path(args.file).read_bytes(), args.file, args.font, args.sheet,
                                overrides, style, args.pages, args.trace, _pairs(args.photo),
                                None if args.drawing is None else _pairs(args.drawing), _beside(Path(args.file)))
    else:
        note = studio.note_text(args.text.replace("\\n", "\n"), "markdown", args.font, args.sheet,
                                overrides, style)
    if note.missing:
        print(f"no letters for: {' '.join(note.missing)}", file=sys.stderr)
    for what, n in note.left_out.items():
        print(f"not drawn: {n} {what}{'s' if n > 1 else ''}", file=sys.stderr)
    for problem in note.problems:
        print(f"not drawn: {problem['message']}", file=sys.stderr)
    count = len(note.sheets)
    if args.only and not 1 <= args.only <= count:
        raise StudioError(f"the note has {count} sheets")
    programs = {}
    for n in [args.only] if args.only else range(1, count + 1):
        p = studio.program(note.sheets[n - 1], note.spec.width, note.spec.height)
        programs[n] = p.gcode
        print(f"sheet {n}/{count}: {p.report.strokes} strokes, {p.report.lines} lines, "
              f"about {_clock(p.report.seconds)}")
    if args.dry_run:
        return _dry_run(studio, args, programs, make_sheet(args.sheet, overrides))
    return _draw(studio, args.port, programs)


def _beside(text: Path) -> Callable[[str], Optional[bytes]]:
    """The pictures a Markdown file mentions: in its folder or below."""
    folder = text.resolve().parent

    def find(name: str) -> Optional[bytes]:
        path = (folder / name).resolve()
        return path.read_bytes() if path.is_relative_to(folder) and path.is_file() else None
    return find


def _dry_run(studio: Studio, args: argparse.Namespace, programs: Dict[int, str], spec) -> int:
    out = Path(args.out)
    out.mkdir(parents=True, exist_ok=True)
    stem = Path(args.file).stem if args.file else "note"
    for n, gcode in programs.items():
        (out / f"{stem}-{n}.gcode").write_text(gcode, "ascii")
        (out / f"{stem}-{n}.png").write_bytes(studio.preview(gcode, spec))
        print(f"  {out / stem}-{n}.gcode\n  {out / stem}-{n}.png")
    return 0


def _draw(studio: Studio, port: Optional[str], programs: Dict[int, str]) -> int:
    _connect(studio, port)
    try:
        _confirm("Is the carriage parked at the sheet corner with the pen UP?")
        studio.command("zero")
        for i, (n, gcode) in enumerate(programs.items()):
            if i:
                _confirm(f"Put in the next sheet. Write sheet {n}?")
            if not _draw_one(studio, gcode, f"sheet {n}"):
                return 1
        return 0
    finally:
        studio.close()


def _draw_one(studio: Studio, gcode: str, label: str) -> bool:
    status = studio.draw(gcode, label)
    try:
        while status.running:
            print(f"\r{label}: {status.sent}/{status.total}  {_clock(status.elapsed)}", end="", flush=True)
            time.sleep(0.3)
            status = studio.job_status()
    except KeyboardInterrupt:
        print("\nstopping: lifting the pen and returning home...")
        studio.job_control("cancel")
        while studio.drawing:
            time.sleep(0.2)
    status = studio.job_status()
    print(f"\r{label}: {status.state}, {status.sent}/{status.total} in {_clock(status.elapsed)}")
    for problem in (status.error, status.warning):
        if problem:
            print(f"problem: {problem}", file=sys.stderr)
    return status.state == "done"


def cmd_query(args: argparse.Namespace) -> int:
    studio = Studio()
    _connect(studio, args.port, hold=False)
    try:
        st, c = studio.status(), studio.controller
        print(f"firmware  {st['version']}\nbridge    {'buffering' if st['bridge'] else 'plain or none'}")
        print(f"state     {st['machine'].get('state')}\nposition  {st['machine'].get('mpos')}")
        print(f"G54       {c.offsets.get('G54')}")
        print("settings  " + " ".join(f"${k}={v:g}" for k, v in sorted(c.settings.items())))
        print("ready     " + ", ".join(f"{k}: {'yes' if v else 'no'}" for k, v in st["readiness"].items()))
    finally:
        studio.disconnect()
    return 0


def cmd_profile(args: argparse.Namespace) -> int:
    studio = Studio()
    patch: Dict[str, Any] = {}
    for path, value in _pairs(args.values).items():
        node = patch
        *parents, leaf = path.split(".")
        for name in parents:
            node = node.setdefault(name, {})
        node[leaf] = value
    if patch:
        studio.update_profile(patch)
    print(studio.profiles.path)
    print(json.dumps(studio.profiles.get().to_dict(), ensure_ascii=False, indent=2))
    return 0


def cmd_fonts(args: argparse.Namespace) -> int:
    library = Studio().fonts
    if args.add:
        info = library.add_ttf(Path(args.add).read_bytes(), args.add, args.name)
        print(f"added {info.id}: {info.glyphs} letters")
    for f in library.list():
        print(f"{f.id:20} {f.glyphs:4} letters  {f.name}{'' if f.bundled else '  (yours)'}")
    return 0


if __name__ == "__main__":
    sys.exit(main())
