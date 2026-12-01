"""Check a stand-alone build the way a user would meet it."""

import io
import json
import os
import subprocess
import sys
import tempfile
import time
import urllib.error
import urllib.request
from pathlib import Path

import ezdxf
from PIL import Image, ImageDraw, ImageFont

exe = str(Path(sys.argv[1]).resolve())
home = tempfile.mkdtemp()
env = {**os.environ, "VECSCRIBE_HOME": home}


def run(*args: str) -> str:
    r = subprocess.run([exe, *args], env=env, cwd=home, capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=180)
    assert r.returncode == 0, (args, r.stdout, r.stderr)
    return r.stdout


print(run("--version").strip())
fonts = run("fonts")
assert all(name in fonts for name in ("caveat", "propis", "playpen", "yomogi", "klee", "vibes")), fonts
assert "1.3a" in run("query", "--port", "mock")
run("write", "--text", "# Тема\\n\\nПривет, $x^2$ и 漢", "--dry-run", "--out", "out")
assert (Path(home) / "out" / "note-1.png").stat().st_size > 5000

# drawings: a DXF with lettering, a dimension and a hatch, and an SVG
doc = ezdxf.new("R2010", setup=True)
doc.units = 4
space = doc.modelspace()
space.add_lwpolyline([(0, 0), (90, 0), (90, 60), (0, 60)], close=True)
space.add_text("Втулка %%c30", height=5).set_placement((10, 45))
space.add_linear_dim(base=(0, -10), p1=(0, 0), p2=(90, 0)).render()
hatch = space.add_hatch()
hatch.set_pattern_fill("ANSI31")
hatch.paths.add_polyline_path([(10, 5), (30, 5), (30, 20), (10, 20)], is_closed=True)
doc.saveas(Path(home) / "part.dxf")
(Path(home) / "plan.svg").write_text('<svg xmlns="http://www.w3.org/2000/svg" width="90mm" height="60mm" viewBox="0 0 90 60">'
                                     '<circle cx="45" cy="30" r="25" fill="none" stroke="black"/></svg>', "utf-8")
for name in ("part.dxf", "plan.svg"):
    print(name, run("write", name, "--dry-run", "--drawing", "scale=1", "--out", "out").strip())

# a formula and a picture in a text, and a shaded photo
picture = Image.linear_gradient("L").resize((300, 200))
picture.save(Path(home) / "tones.png")
(Path(home) / "note.md").write_text("Корень $\\sqrt{\\frac{a}{b}}$\n\n$$\\sum_{i=1}^n i$$\n\n![Тон](tones.png){width=60 mode=hatch}\n\n```qr\nhttps://example.org\n```\n\n```graph\ny = sin(x)\n```\n", "utf-8")
print("note.md", run("write", "note.md", "--dry-run", "--out", "out").strip())
print("tones.png", run("write", "tones.png", "--dry-run", "--photo", "mode=shade", "--out", "out").strip())
print("pen", run("write", "tones.png", "--dry-run", "--out", "out").strip().split("\n")[0])


def photo_text():
    """The text recognition of this system, or why it is not there."""
    image = Image.new("RGB", (1200, 200), "white")
    ImageDraw.Draw(image).text((60, 60), "The current is proportional", (20, 20, 20), ImageFont.load_default(48))
    data = io.BytesIO()
    image.save(data, "PNG")
    body = (b'--x\r\nContent-Disposition: form-data; name="file"; filename="a.png"\r\nContent-Type: image/png\r\n\r\n'
            + data.getvalue() + b"\r\n--x--\r\n")
    request = urllib.request.Request("http://127.0.0.1:8799/api/photo/text", body,
                                     {"Content-Type": "multipart/form-data; boundary=x"})
    try:
        return json.loads(urllib.request.urlopen(request, timeout=180).read())
    except urllib.error.HTTPError as e:
        return json.loads(e.read())


server = subprocess.Popen([exe, "serve", "--no-browser", "--port", "8799"], env=env, cwd=home)
try:
    for _ in range(120):
        try:
            page = urllib.request.urlopen("http://127.0.0.1:8799/", timeout=2).read()
            break
        except OSError:
            time.sleep(0.5)
    assert b"VecScribe" in page
    for path in ("app.js", "wizard.js", "tutorial.js", "table.js", "picture.js", "rest.js", "stretch.js", "view.js", "notify.js", "fonts.js", "notes.js", "tools.js", "style.css", "wordmark.svg", "api/presets", "api/fonts", "api/ports"):
        assert urllib.request.urlopen(f"http://127.0.0.1:8799/{path}", timeout=20).status == 200, path
    answer = photo_text()
    print("text of a photo:", answer)
    if sys.platform == "linux":
        assert answer.get("code") == "text_tesseract" or "current" in answer["text"], answer
    else:
        assert "proportional" in answer.get("text", "") or answer.get("code") == "text_language", answer
finally:
    server.terminate()
print("smoke test passed")
