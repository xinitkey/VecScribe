"""Check a stand-alone build the way a user would meet it."""

import os
import subprocess
import sys
import tempfile
import time
import urllib.request
from pathlib import Path

exe = str(Path(sys.argv[1]).resolve())
home = tempfile.mkdtemp()
env = {**os.environ, "PLOTSCRIBE_HOME": home}


def run(*args: str) -> str:
    r = subprocess.run([exe, *args], env=env, cwd=home, capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=180)
    assert r.returncode == 0, (args, r.stdout, r.stderr)
    return r.stdout


print(run("--version").strip())
assert "bad-script" in run("fonts")
assert "1.3a" in run("query", "--port", "mock")
run("write", "--text", "# Тема\\n\\nПривет, $x^2$ и 漢", "--dry-run", "--out", "out")
assert (Path(home) / "out" / "note-1.png").stat().st_size > 5000

server = subprocess.Popen([exe, "serve", "--no-browser", "--port", "8799"], env=env, cwd=home)
try:
    for _ in range(120):
        try:
            page = urllib.request.urlopen("http://127.0.0.1:8799/", timeout=2).read()
            break
        except OSError:
            time.sleep(0.5)
    assert b"PlotScribe" in page
    for path in ("app.js", "wizard.js", "tutorial.js", "style.css", "wordmark.svg", "api/presets", "api/fonts", "api/ports"):
        assert urllib.request.urlopen(f"http://127.0.0.1:8799/{path}", timeout=20).status == 200, path
finally:
    server.terminate()
print("smoke test passed")
