"""Let the Python program people have put the new one in its place: update_check.py OUT OLD [--source] [--no-window]

OUT holds the files rust/tools/package.py has packed; a server on this computer hands them out as GitHub does. OLD is the
one-file build of old_version.py, or the VecScribe.app that mac_app.py makes of it. With --source the sources beside this
script do the work, and OLD is only the file that is replaced: this needs the packages of pyproject.toml, but no PyInstaller.
--no-window ends where the new program would open its window (not on Windows).
"""

import argparse
import hashlib
import json
import os
import re
import shutil
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import urllib.request
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

HERE = Path(__file__).resolve().parent
sys.path.insert(0, str(HERE.parent / "src"))
from vecscribe.update import build_name  # noqa: E402

PORT = 8797
WINDOWS, MACOS = sys.platform == "win32", sys.platform == "darwin"
PEN_DOWN = 3.25

sys.stdout.reconfigure(encoding="utf-8", errors="replace")     # the console of Windows may know no Russian
parser = argparse.ArgumentParser()
parser.add_argument("out", type=Path)
parser.add_argument("old", type=Path)
parser.add_argument("--source", action="store_true")
parser.add_argument("--no-window", action="store_true")
asked = parser.parse_args()
assert not (WINDOWS and asked.no_window), "on Windows the new program is always started"

home = Path(tempfile.mkdtemp()).resolve()
data = home / "data"
folder = home / "Plot Scribe (1)"
folder.mkdir()
bundled = asked.old.suffix == ".app"
if bundled:
    shutil.copytree(asked.old, folder / "VecScribe.app", symlinks=True)
    program = folder / "VecScribe.app" / "Contents" / "MacOS" / "VecScribe"
else:
    program = folder / ("VecScribe-windows-x64.exe" if WINDOWS else "VecScribe")
    shutil.copy(asked.old, program)
beside = sorted(p.name for p in program.parent.iterdir())

# -- what GitHub would answer: every file of the release, the one for this system among them
files = {f.name: f.read_bytes() for f in asked.out.resolve().iterdir() if f.is_file()}
wanted = build_name()
assert wanted in files, f"{wanted} is what the Python versions look for; there are {sorted(files)}"
if wanted.endswith(".tar.gz"):
    with tarfile.open(asked.out / wanted) as tar:
        member = tar.getmember("VecScribe")
        assert member.isfile() and member.mode & 0o111 == 0o111, "VecScribe in the archive cannot be started"
        new = tar.extractfile(member).read()
else:
    new = files[wanted]
fresh = home / ("new.exe" if WINDOWS else "new")
fresh.write_bytes(new)
fresh.chmod(0o755)


def run(started: Path, *args: str) -> str:
    r = subprocess.run([started, *args], env=env, capture_output=True, text=True, encoding="utf-8", errors="replace",
                       stdin=subprocess.DEVNULL, timeout=180)
    assert r.returncode == 0, (args, r.returncode, r.stdout, r.stderr)
    return r.stdout


env = {**os.environ, "VECSCRIBE_HOME": str(data)}
version = run(fresh, "--version").split()[-1]
assert re.fullmatch(r"\d+\.\d+\.\d+", version), f"the Python versions do not understand {version!r}"


class GitHub(BaseHTTPRequestHandler):
    def do_GET(self):
        body = files.get(self.path[1:])
        if self.path == "/latest":
            page = "https://github.com/xinitkey/VecScribe/releases/tag/v" + version
            body = json.dumps({"tag_name": "v" + version, "html_url": page, "assets": [{
                "name": name, "size": len(held), "digest": "sha256:" + hashlib.sha256(held).hexdigest(),
                "browser_download_url": f"{feed}/{name}"} for name, held in files.items()]}).encode()
        self.send_response(200 if body else 404)
        self.send_header("Content-Length", str(len(body or b"")))
        self.end_headers()
        self.wfile.write(body or b"")

    def log_message(self, *args):
        pass


github = HTTPServer(("127.0.0.1", 0), GitHub)
feed = f"http://127.0.0.1:{github.server_port}"
threading.Thread(target=github.serve_forever, daemon=True).start()


def call(method, path, body=None):
    request = urllib.request.Request(f"http://127.0.0.1:{PORT}/api/{path}", method=method,
                                     data=None if body is None else json.dumps(body).encode(),
                                     headers={"Content-Type": "application/json"})
    with urllib.request.urlopen(request, timeout=20) as r:
        return json.load(r)


def until(what, limit: float = 180):
    """What `what` gives, as soon as it is something; a server that does not answer yet, or no longer, is waited for."""
    deadline, last = time.monotonic() + limit, None
    while time.monotonic() < deadline:
        try:
            last = what()
            if last:
                return last
        except OSError as e:
            last = e
        time.sleep(0.3)
    raise AssertionError(f"timed out: {last}")


def running() -> list[int]:
    """The processes of the program, on macOS and Linux."""
    said = subprocess.run(["ps", "-axo", "pid=,args="], capture_output=True, text=True, check=True).stdout
    lines = (line.strip().split(" ", 1) for line in said.splitlines())
    return [int(pid) for pid, *command in lines if command and command[0].strip().startswith(str(program))]


def end() -> None:
    if WINDOWS:
        subprocess.run(["taskkill", "/F", "/T", "/IM", program.name], capture_output=True)
        return
    process.terminate()
    for pid in running():
        try:
            os.kill(pid, 15)
        except ProcessLookupError:
            pass
    process.wait(30)


def replaced() -> bool:
    """The old program has put the new one in its place; says why if it could not."""
    if program.is_file() and program.read_bytes() == new:
        return True
    try:
        told = call("GET", "update")
    except OSError:
        return False        # it is ending
    assert told["state"] != "failed", told
    return False


command = home / "command.json"
test = env | {"VECSCRIBE_TEST_FEED": feed + "/latest"}
if asked.source:
    test |= {"VECSCRIBE_TEST_PROGRAM": str(program), "PYTHONPATH": str(HERE.parent / "src")}
if asked.no_window:
    test["VECSCRIBE_TEST_COMMAND"] = str(command)
start = [sys.executable, HERE / "old_version.py"] if asked.source else [program]
process = subprocess.Popen([*start, "serve", "--no-browser", "--port", str(PORT)], env=test)
try:
    assert until(lambda: call("GET", "update"))["current"] == "0.0.1"

    # -- what a person has by then: a calibration, settings, a font, a note, a text that is being written
    call("PATCH", "preferences", {"checkUpdates": False, "stats": False})
    pen = call("PATCH", "profile", {"pen": {"z_down": PEN_DOWN}})["pen"]
    assert pen["z_down"] == PEN_DOWN, pen
    (data / "fonts").mkdir(exist_ok=True)
    shutil.copy(HERE.parent / "src" / "vecscribe" / "data" / "fonts" / "neucha.strokefont", data / "fonts" / "my-own-hand.strokefont")
    call("POST", "notes", {"title": "Лекция 1", "text": "# Лекция 1\n\nСохранённый конспект"})
    call("PUT", "draft", {"text": "Недописанный текст"})
    kept = {f.relative_to(data): f.read_bytes() for f in data.rglob("*") if f.is_file() and f.suffix != ".lock"}
    assert len(kept) >= 5, sorted(map(str, kept))

    # -- the button "Update"
    offered = call("POST", "update/check")
    assert offered["can_install"] and offered["latest"] == version, offered
    call("POST", "connect", {"port": "mock"})       # an idle plotter must not be in the way
    began = time.monotonic()
    assert call("POST", "update/install", {})["state"] == "downloading"
    until(replaced)
    print(f"0.0.1 became {version} out of {wanted} in {time.monotonic() - began:.1f} s")
    assert WINDOWS or os.access(program, os.X_OK)

    if asked.no_window:
        path, arguments = json.loads(until(lambda: command.is_file() and command.read_text("utf-8")))
        assert path == arguments[0] == str(program) and arguments[1] == "serve" and "--after-update" in arguments, arguments
        process.wait(30)
        print("it would be started with", *arguments[1:])
    else:
        # -- the window opens over the same folder, and takes a file from a second start as ever
        until(lambda: (data / "window.lock").is_file())
        time.sleep(5)
        assert json.loads((data / "draft.json").read_text("utf-8"))["text"] == "Недописанный текст"
        incoming = home / "ещё один конспект.txt"
        incoming.write_text("Второй запуск", "utf-8")
        subprocess.run([program, incoming], env=env, cwd=home, check=True, timeout=60)
        until(lambda: json.loads((data / "draft.json").read_text("utf-8")).get("text") == "Второй запуск", 30)
        print("its window is open and takes a file")
        if bundled:
            # the bundle is still the old one, whose Info.plist keeps a program of the terminal out of the Dock
            kinds = [subprocess.run(["lsappinfo", "info", "-only", "ApplicationType", str(pid)], capture_output=True,
                                    text=True).stdout for pid in running()]
            assert any('"Foreground"' in kind for kind in kinds), f"the window has no place in the Dock: {kinds}"
            print("it stands in the Dock")
    try:
        call("GET", "status")
        raise AssertionError("the old page is still answered")
    except OSError:
        print("the old page is not answered any more")

    # -- nothing is lost, and nothing is left behind
    for name, was in kept.items():
        if asked.no_window or name.name not in ("draft.json", "preferences.json"):      # these the window has written since
            now = (data / name).read_bytes()
            assert now == was or json.loads(now) == json.loads(was), f"{name} is not as it was left"
    preferences = json.loads((data / "preferences.json").read_text("utf-8"))
    assert preferences.items() >= {"checkUpdates": False, "stats": False}.items(), preferences
    assert str(PEN_DOWN) in run(program, "profile"), "the calibration is not read"
    assert "my-own-hand" in run(program, "fonts"), "the font is not read"
    print("the calibration, the font, the note and the text are there:", *sorted(str(n) for n in kept))
    until(lambda: sorted(p.name for p in program.parent.iterdir()) == beside, 90)
finally:
    end()
shutil.rmtree(home, ignore_errors=True)
print("update check passed")
