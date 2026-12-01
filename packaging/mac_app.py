"""Make VecScribe.app from the one-file build: mac_app.py dist/VecScribe out/VecScribe-macos-arm64.app.zip"""

import plistlib
import shutil
import subprocess
import sys
from pathlib import Path

sys.path.insert(0, str(Path(__file__).parent.parent / "src"))
from vecscribe import __version__  # noqa: E402

program, archive = Path(sys.argv[1]).resolve(), Path(sys.argv[2]).resolve()
app = program.parent / "VecScribe.app"
shutil.rmtree(app, ignore_errors=True)
(app / "Contents" / "MacOS").mkdir(parents=True)
(app / "Contents" / "Resources").mkdir()
shutil.copy2(program, app / "Contents" / "MacOS" / "VecScribe")
shutil.copy2(Path(__file__).parent / "vecscribe.icns", app / "Contents" / "Resources" / "vecscribe.icns")
with (app / "Contents" / "Info.plist").open("wb") as f:
    plistlib.dump({
        "CFBundleIdentifier": "io.github.xinitkey.vecscribe",
        "CFBundleName": "VecScribe",
        "CFBundleDisplayName": "VecScribe",
        "CFBundleExecutable": "VecScribe",
        "CFBundleIconFile": "vecscribe",
        "CFBundlePackageType": "APPL",
        "CFBundleShortVersionString": __version__,
        "CFBundleVersion": __version__,
        "LSMinimumSystemVersion": "11.0",
        "LSUIElement": True,
        "NSHighResolutionCapable": True,
    }, f)
subprocess.run(["codesign", "--force", "--sign", "-", str(app)], check=True)
archive.parent.mkdir(parents=True, exist_ok=True)
archive.unlink(missing_ok=True)
subprocess.run(["ditto", "-c", "-k", "--keepParent", str(app), str(archive)], check=True)
print(f"{archive}: {app.name} {__version__}")
