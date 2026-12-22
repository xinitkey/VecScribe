"""The programs about to be given to people, tried the way people meet them: smoke.py WINDOW CLI BRIDGE

WINDOW and CLI are one program but on Windows, where that of the window has no console. Nothing beside them may be
needed, so they are copied to an empty folder first; only the standard library of Python is used here.
"""

import ctypes
import os
import shutil
import struct
import subprocess
import sys
import tempfile
import time
import zlib
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8", errors="replace")     # the console of Windows may know no Russian
home = Path(tempfile.mkdtemp(prefix="VecScribe проба "))     # spaces and letters, as in the folders of people
programs = home / "programs"
programs.mkdir()
window, cli, bridge = (Path(shutil.copy(Path(a).resolve(), programs)) for a in sys.argv[1:4])
env = {k: v for k, v in os.environ.items() if not k.startswith("VECSCRIBE_")} | {"VECSCRIBE_HOME": str(home / "kept")}


def run(program: Path, *args: str, fails: int = 0) -> str:
    r = subprocess.run([program, *args], env=env, cwd=home, capture_output=True, stdin=subprocess.DEVNULL,
                       text=True, encoding="utf-8", errors="replace", timeout=180)
    assert r.returncode == fails, (program.name, args, r.returncode, r.stdout, r.stderr)
    return r.stdout + r.stderr


def spent(process: subprocess.Popen) -> float:
    """Seconds of the processor a running program has used."""
    if sys.platform == "win32":
        times = [ctypes.c_uint64() for _ in range(4)]
        kernel = ctypes.WinDLL("kernel32", use_last_error=True)
        if not kernel.GetProcessTimes(ctypes.c_void_p(int(process._handle)), *map(ctypes.byref, times)):
            raise ctypes.WinError(ctypes.get_last_error())
        return (times[2].value + times[3].value) / 1e7
    said = subprocess.run(["ps", "-o", "time=", "-p", str(process.pid)], capture_output=True, text=True, check=True).stdout
    total = 0.0
    for part in said.strip().replace("-", ":").split(":"):
        total = total * 60 + float(part)        # no days: it runs for half a minute
    return total


def png(width: int, height: int, grey) -> bytes:
    rows = b"".join(b"\0" + bytes(grey(x, y) for x in range(width)) for y in range(height))

    def chunk(kind: bytes, data: bytes) -> bytes:
        return struct.pack(">I", len(data)) + kind + data + struct.pack(">I", zlib.crc32(kind + data))
    return (b"\x89PNG\r\n\x1a\n" + chunk(b"IHDR", struct.pack(">IIBBBBB", width, height, 8, 0, 0, 0, 0))
            + chunk(b"IDAT", zlib.compress(rows)) + chunk(b"IEND", b""))


def size(picture: Path) -> tuple[int, int]:
    data = picture.read_bytes()
    assert data.startswith(b"\x89PNG"), picture
    return struct.unpack(">II", data[16:24])


# A failed replacement must keep the previous preview and program together.
def check_export_pair() -> None:
    folder = home / "Повторная запись"
    folder.mkdir()
    program = folder / "note-1.gcode"
    preview = folder / "note-1.png"
    args = ("write", "--text", "Другой лист", "--dry-run", "--out", folder.name)
    program.write_bytes(b"previous program")
    preview.mkdir()
    run(cli, *args, fails=1)
    assert program.read_bytes() == b"previous program" and preview.is_dir()
    preview.rmdir()
    preview.write_bytes(b"previous preview")
    if sys.platform == "win32":
        # An open handle permits writing but prevents the last rename on Windows.
        with program.open("rb") as held:
            run(cli, *args, fails=1)
            assert held.read() == b"previous program" and preview.read_bytes() == b"previous preview"
    run(cli, *args)
    assert program.read_text("ascii").count("\n") > 20 and min(size(preview)) > 500
    assert set(folder.iterdir()) == {program, preview}
    print("export: an unavailable target keeps the old files, a retry replaces both")


def check_pdf_export() -> None:
    # Send nothing to a device. Reopen the exported sheet with the reader in the same package.
    run(cli, "write", "--text", "# Опыт $x$\nТекст конспекта.", "--pens", "heading=2,formula=3",
        "--dry-run", "--pdf", "--out", "sheets")
    program = (home / "sheets" / "note-1.gcode").read_text("ascii")
    assert [line for line in program.splitlines() if line.startswith("M0")] == ["M0 (pen 2)", "M0 (pen 3)"]
    saved = Path("sheets") / "note-sheets.pdf"
    data = (home / saved).read_bytes()
    assert data.startswith(b"%PDF-") and data.rstrip().endswith(b"%%EOF")
    run(cli, "write", str(saved), "--drawing", "scale=0.5", "--dry-run", "--out", "reopened")
    code = home / "reopened" / "note-sheets-1.gcode"
    assert code.read_text("ascii").count("\n") > 20 and min(size(code.with_suffix(".png"))) > 500
    print("pdf: a sheet with three pens was exported and reopened as strokes")


def pdf() -> bytes:
    page = b"BT /F1 24 Tf 72 700 Td (The current is proportional) Tj ET 72 600 m 300 600 l S"
    objects = [b"<</Type/Catalog/Pages 2 0 R>>", b"<</Type/Pages/Kids[3 0 R]/Count 1>>",
               b"<</Type/Page/Parent 2 0 R/MediaBox[0 0 595 842]/Contents 4 0 R/Resources<</Font<</F1 5 0 R>>>>>>",
               b"<</Length %d>>stream\n%s\nendstream" % (len(page), page), b"<</Type/Font/Subtype/Type1/BaseFont/Helvetica>>"]
    out, places = b"%PDF-1.4\n", []
    for number, body in enumerate(objects, 1):
        places.append(len(out))
        out += b"%d 0 obj%s\nendobj\n" % (number, body)
    start = len(out)
    out += b"xref\n0 6\n0000000000 65535 f \n" + b"".join(b"%010d 00000 n \n" % p for p in places)
    return out + b"trailer<</Size 6/Root 1 0 R>>\nstartxref\n%d\n%%%%EOF\n" % start


DXF = "\n".join(map(str, [0, "SECTION", 2, "ENTITIES", 0, "LINE", 8, 0, 10, 0, 20, 0, 11, 90, 21, 60, 0, "CIRCLE", 8, 0, 10, 45,
                          20, 30, 40, 20, 0, "TEXT", 8, 0, 10, 5, 20, 50, 40, 5, 1, "M8", 0, "ENDSEC", 0, "EOF", ""]))
NOTE = """Корень $\\sqrt{\\frac{a}{b}}$

$$\\sum_{i=1}^n i$$

![Тон](tones.png){width=60 mode=hatch}

```qr
https://example.org
```

```graph
y = sin(x)
```
"""

version = run(window, "--version").split()
assert version == run(cli, "--version").split() and version[0] == "vecscribe", version
print(*version)
fonts = run(cli, "fonts")
assert all(name in fonts for name in ("caveat", "propis", "playpen", "yomogi", "klee", "vibes")), fonts
assert "1.3a" in run(cli, "query", "--port", "demo") and "licence" in run(cli, "licenses").lower()
assert "--listen" in run(bridge, "--help")
assert "usage" in run(cli, "--help")
run(cli, "fonts", "--nonsense", fails=2)

(home / "part.dxf").write_text(DXF, "ascii")
(home / "plan.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg" width="90mm" height="60mm" viewBox="0 0 90 60">'
                               '<circle cx="45" cy="30" r="25" fill="none" stroke="black"/></svg>', "utf-8")
(home / "tones.png").write_bytes(png(300, 200, lambda x, y: y * 255 // 199))
(home / "Заметка.md").write_text(NOTE, "utf-8")
(home / "page.pdf").write_bytes(pdf())
for stem, args in {
    "note": ["--text", "# Тема\\n\\nПривет, $x^2$ и 漢"],
    "part": ["part.dxf", "--drawing", "scale=1"],
    "plan": ["plan.svg", "--drawing", "scale=1"],
    "Заметка": ["Заметка.md"],
    "tones": ["tones.png", "--photo", "mode=shade"],
    "page": ["page.pdf"],
}.items():
    said = run(cli, "write", *args, "--dry-run", "--out", "out")
    code, picture = (home / "out" / f"{stem}-1.{kind}" for kind in ("gcode", "png"))
    assert code.read_text("ascii").count("\n") > 20 and min(size(picture)) > 500, (stem, said)
    print(f"{stem}: {said.splitlines()[0]}")
check_export_pair()
check_pdf_export()
run(cli, "write", "page.pdf", "--trace", "--dry-run", "--out", "traced")
run(cli, "write", "page.pdf", "--drawing", "thick=true", "--dry-run", "--out", "drawn")
print("pdf: read, traced and drawn with", *(f.name for f in (home / "kept" / "lib").glob("*pdfium*")))

# the window, with a file in it; it takes its own picture and closes
run(window, "page.pdf", "--picture", str(home / "window.png"))
assert min(size(home / "window.png")) >= 600
print("the window:", *size(home / "window.png"))
if sys.platform == "win32" and env.pop("ICED_BACKEND", None):
    # as people start it: it looks for a graphics card itself, and draws without one when there is none
    run(window, "page.pdf", "--picture", str(home / "own.png"))
    assert size(home / "own.png") == size(home / "window.png")
    print("the window with a graphics card of its own choice:", *size(home / "own.png"))
shutil.copy(home / "window.png", sys.argv[4]) if len(sys.argv) > 4 else None



# What following the pen costs while a sheet is written on the simulated plotter.
def measure_writing(label: str, settings: dict[str, str]) -> tuple[str, float]:
    trial = home / label
    trial.mkdir()
    (trial / "preferences.json").write_text('{"stats":false,"checkUpdates":false}', "utf-8")
    (trial / "лист.txt").write_text("Перо идёт по листу, а за ним кружок.\n\n" * 12, "utf-8")
    profile = settings | {"VECSCRIBE_HOME": str(trial), "VECSCRIBE_TEST_GRAPHICS": "1"}
    with (trial / "render.log").open("wb") as log:
        writing = subprocess.Popen([window, "--plot", "demo", "лист.txt"], env=profile, cwd=trial, stderr=log)
        try:
            time.sleep(8)
            before = spent(writing)
            started = time.monotonic()
            time.sleep(20)
            share = (spent(writing) - before) / (time.monotonic() - started)
            assert writing.poll() is None, "the window does not stay open while it writes"
        finally:
            if writing.poll() is None:
                writing.kill()
            writing.wait(timeout=15)
    lines = (trial / "render.log").read_text("utf-8", errors="replace").splitlines()
    for line in lines:
        if line.startswith("graphics adapter: "):
            print(line)
    renderer = next((s.removeprefix("moving pen: ") for s in lines if s.startswith("moving pen: ")), None)
    assert renderer in ("wgpu", "tiny-skia"), f"no moving pen in {label}"
    print(f"while it writes: {share:.0%} of one processor core, drawn by {renderer} ({label})", flush=True)
    return renderer, share


renderer, load = measure_writing("writing", env)
if sys.platform == "win32":
    # The old default tried wgpu even on a software adapter. Compare in the same job, on the same document.
    if renderer == "tiny-skia":
        other, cost = measure_writing("wgpu-first", env | {"ICED_BACKEND": "wgpu,tiny-skia"})
    else:
        other, cost = measure_writing("software", env | {"ICED_BACKEND": "tiny-skia"})
        assert other == "tiny-skia"
    if load > 0:
        print(f"CPU time, second run / first: {cost/load:.2f}")

shutil.rmtree(home, ignore_errors=True)
print("smoke test passed")
