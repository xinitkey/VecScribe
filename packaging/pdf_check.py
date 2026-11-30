"""The PDF library ships a native binary; make sure the build carries it."""

import os
import subprocess
import sys
import tempfile
from pathlib import Path

exe, pdf = str(Path(sys.argv[1]).resolve()), str(Path(sys.argv[2]).resolve())
home = tempfile.mkdtemp()
for way in ("--trace", "--drawing=thick=true"):
    r = subprocess.run([exe, "write", pdf, way, "--dry-run", "--out", "out"], cwd=home,
                       env={**os.environ, "VECSCRIBE_HOME": home}, capture_output=True, text=True,
                       encoding="utf-8", errors="replace", timeout=300)
    assert r.returncode == 0, (way, r.stdout, r.stderr)
print("pdf check passed")
