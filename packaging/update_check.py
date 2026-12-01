"""Let a real build replace itself: update_check.py OLD NEW [FOLDER, such as VecScribe.app/Contents/MacOS]

OLD comes from old_version.py, NEW is the program about to be released.
"""

import hashlib
import io
import json
import os
import platform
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

PORT = 8797
WINDOWS = sys.platform == "win32"
old, new = (Path(a).resolve() for a in sys.argv[1:3])
home = Path(tempfile.mkdtemp())
folder = home / (sys.argv[3] if len(sys.argv) > 3 else "Plot Scribe (1)")
folder.mkdir(parents=True)
program = folder / ("VecScribe-windows-x64.exe" if WINDOWS else "VecScribe")
shutil.copy(old, program)
version = subprocess.run([new, "--version"], capture_output=True, text=True, check=True).stdout.split()[-1]

# -- what GitHub would answer
arm = platform.machine().lower() in ("arm64", "aarch64")
if WINDOWS:
    name, data = "VecScribe-windows-x64.exe", new.read_bytes()
else:
    system = "macos" if sys.platform == "darwin" else "linux"
    name, buffer = f"VecScribe-{system}-{'arm64' if arm else 'x64'}.tar.gz", io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz", compresslevel=1) as tar:
        tar.add(new, "VecScribe")
    data = buffer.getvalue()


class GitHub(BaseHTTPRequestHandler):
    def do_GET(self):
        body = data
        if self.path == "/latest":
            page = "https://github.com/xinitkey/VecScribe/releases/tag/v" + version
            body = json.dumps({"tag_name": "v" + version, "html_url": page, "assets": [{
                "name": name, "size": len(data), "digest": "sha256:" + hashlib.sha256(data).hexdigest(),
                "browser_download_url": f"{feed}/{name}"}]}).encode()
        self.send_response(200)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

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


def until(what, limit=180):
    deadline, last = time.monotonic() + limit, None
    while time.monotonic() < deadline:
        try:
            last = call("GET", "update")
            if what(last):
                return last
            assert last["state"] != "failed", last
        except OSError as e:
            last = e
        time.sleep(0.3)
    raise AssertionError(f"timed out: {last}")


env = {**os.environ, "VECSCRIBE_HOME": str(home / "data"), "VECSCRIBE_TEST_FEED": feed + "/latest"}
process = subprocess.Popen([program, "serve", "--no-browser", "--port", str(PORT)], env=env)
try:
    until(lambda u: u["current"] == "0.0.1")
    assert call("POST", "update/check")["can_install"]
    call("POST", "connect", {"port": "mock"})       # an idle plotter must not be in the way
    began = time.monotonic()
    assert call("POST", "update/install", {})["state"] == "downloading"
    until(lambda u: u["current"] == version)
    print(f"0.0.1 became {version} in {time.monotonic() - began:.1f} s on the same port")
    assert call("GET", "status")["connected"] is False
    assert program.read_bytes() == new.read_bytes()
    assert call("GET", "fonts")                     # files packed into the new program
    for _ in range(60):
        rest = [p.name for p in folder.iterdir() if p != program]
        if not rest:
            break
        time.sleep(1)
    assert not rest, rest
finally:
    if WINDOWS:
        subprocess.run(["taskkill", "/F", "/T", "/IM", program.name], capture_output=True)
    else:
        process.terminate()
        process.wait(30)
print("update check passed")
