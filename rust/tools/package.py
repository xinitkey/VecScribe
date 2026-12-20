"""Build the programs for this system and pack them as they are given to people: package.py [OUT]

To be run by a Python that has pypdfium2: the PDF library it ships goes into the programs. In OUT (packaging/out) are
then, under the names the Python versions look for when they update themselves:

    Windows   VecScribe-windows-x64.exe, VecScribe-cli-windows-x64.exe, VecScribe-bridge-windows-x64.exe,
              and with Inno Setup 6 also VecScribe-setup-windows-x64.exe, which installs the first one
    macOS     VecScribe-macos-arm64.app.zip and VecScribe-macos-arm64.tar.gz with VecScribe and VecScribe-bridge
    Linux     VecScribe-linux-x64.tar.gz with the same two

Each program is one file that needs nothing beside it. Nothing is published. With packaging/stats.json the program asks
whether it may send statistics there; without it there are none.
"""

import json
import os
import platform
import plistlib
import shutil
import struct
import subprocess
import sys
import tarfile
import tempfile
from importlib.metadata import version as version_of
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
PACKAGING = ROOT / "packaging"
# the one the golden files come from: another may put the points of a PDF elsewhere
PYPDFIUM2 = "5.15.2"
OLDEST_MACOS = "11.0"
SYSTEM = {"darwin": "macos", "win32": "windows"}.get(sys.platform, "linux")
ARCH = "arm64" if platform.machine().lower() in ("arm64", "aarch64") else "x64"


def run(*command, **kwargs) -> subprocess.CompletedProcess:
    print("+", *(str(c) for c in command), flush=True)
    return subprocess.run([str(c) for c in command], check=True, **kwargs)


def pdfium() -> Path:
    import pypdfium2_raw
    assert version_of("pypdfium2") == PYPDFIUM2, f"pypdfium2 {PYPDFIUM2} is needed, not {version_of('pypdfium2')}"
    name = {"macos": "libpdfium.dylib", "windows": "pdfium.dll", "linux": "libpdfium.so"}[SYSTEM]
    library = Path(pypdfium2_raw.__file__).parent / name
    assert library.is_file(), library
    return library


def imports(library: bytes) -> list[str]:
    """The DLLs a program or a library of Windows asks for at its start."""
    pe = struct.unpack_from("<I", library, 0x3C)[0]
    assert library[:2] == b"MZ" and library[pe:pe + 4] == b"PE\0\0"
    sections, optional = struct.unpack_from("<H", library, pe + 6)[0], struct.unpack_from("<H", library, pe + 20)[0]
    wide = struct.unpack_from("<H", library, pe + 24)[0] == 0x20B

    def place(address: int) -> int:
        for n in range(sections):
            size, start, raw_size, raw = struct.unpack_from("<IIII", library, pe + 24 + optional + 40 * n + 8)
            if start <= address < start + max(size, raw_size):
                return address - start + raw
        raise ValueError(hex(address))
    entry = place(struct.unpack_from("<I", library, pe + 24 + (112 if wide else 96) + 8)[0])
    names = []
    while (name := struct.unpack_from("<I", library, entry + 12)[0]) != 0:
        at = place(name)
        names.append(library[at:library.index(b"\0", at)].decode("ascii"))
        entry += 20
    return names


def build() -> dict[str, Path]:
    env = {**os.environ, "VECSCRIBE_EMBED_PDFIUM": str(pdfium()), "MACOSX_DEPLOYMENT_TARGET": OLDEST_MACOS}
    stats = PACKAGING / "stats.json"
    if stats.is_file():
        told = json.loads(stats.read_text(encoding="utf-8"))
        env |= {f"VECSCRIBE_STATS_{part.upper()}": told[part] for part in ("url", "operator_ru", "operator_en")}
    # the messages of a crash name the files of the code: without the folders of whoever builds it
    cargo_home = Path(os.environ.get("CARGO_HOME", Path.home() / ".cargo"))
    flags = [f"--remap-path-prefix={folder}={name}" for folder, name in ((cargo_home, "cargo"), (ROOT, "vecscribe"))]
    if SYSTEM == "windows":         # without the runtime of Visual C++, which a computer may not have
        flags.append("-Ctarget-feature=+crt-static")
    env["CARGO_ENCODED_RUSTFLAGS"] = "\x1f".join(filter(None, [env.get("CARGO_ENCODED_RUSTFLAGS"), *flags]))
    run("cargo", "build", "--locked", "--profile", "dist", "--bins", "-p", "vecscribe-app", "-p", "vecscribe-cli",
        "-p", "vecscribe-bridge", cwd=ROOT, env=env)
    target = Path(os.environ.get("CARGO_TARGET_DIR", ROOT / "target")) / "dist"
    exe = ".exe" if SYSTEM == "windows" else ""
    made = {"VecScribe": target / f"vecscribe{exe}", "VecScribe-bridge": target / f"vecscribe-bridge{exe}"}
    if SYSTEM == "windows":
        made["VecScribe-cli"] = target / f"vecscribe-cli{exe}"
    folder = Path(tempfile.mkdtemp())
    programs = {}
    for name, program in made.items():
        programs[name] = Path(shutil.copy2(program, folder / f"{name}{exe}"))
        if SYSTEM != "windows":         # there the names of the functions are in a file of their own
            run("strip", programs[name])
        if SYSTEM == "macos":
            run("codesign", "--force", "--sign", "-", programs[name])
        # pdfium inside names the folders of whoever built it, on GitHub the same as here
        ours = programs[name].read_bytes().replace(pdfium().read_bytes(), b"")
        assert str(Path.home()).encode() not in ours, f"{name} names the home folder"
    for name, file in ({**programs, "pdfium": pdfium()} if SYSTEM == "windows" else {}).items():
        wanted = imports(file.read_bytes())
        print(f"{name} asks Windows for", *wanted)
        foreign = [d for d in wanted if d.lower().startswith(("vcruntime", "msvcp", "concrt"))]
        assert wanted and not foreign, f"{name} needs {foreign}, which Windows does not have by itself"
    return programs


def mac_app(program: Path, version: str, archive: Path) -> None:
    app = program.parent / "VecScribe.app"
    (app / "Contents" / "MacOS").mkdir(parents=True)
    (app / "Contents" / "Resources").mkdir()
    shutil.copy2(program, app / "Contents" / "MacOS" / "VecScribe")
    shutil.copy2(PACKAGING / "vecscribe.icns", app / "Contents" / "Resources")
    for text in ("LICENSE", "THIRD-PARTY-LICENSES.txt"):
        shutil.copy2(PACKAGING / text, app / "Contents" / "Resources")
    with (app / "Contents" / "Info.plist").open("wb") as f:
        plistlib.dump({
            "CFBundleIdentifier": "io.github.xinitkey.vecscribe",
            "CFBundleName": "VecScribe",
            "CFBundleDisplayName": "VecScribe",
            "CFBundleExecutable": "VecScribe",
            "CFBundleIconFile": "vecscribe",
            "CFBundlePackageType": "APPL",
            "CFBundleShortVersionString": version,
            "CFBundleVersion": version,
            "CFBundleDevelopmentRegion": "en",
            "CFBundleLocalizations": ["en", "ru"],
            "LSApplicationCategoryType": "public.app-category.education",
            "LSMinimumSystemVersion": OLDEST_MACOS,
            "NSHighResolutionCapable": True,
            "NSSupportsAutomaticGraphicsSwitching": True,
        }, f)
    run("codesign", "--force", "--sign", "-", app)
    run("codesign", "--verify", "--strict", "--deep", app)
    run("ditto", "-c", "-k", "--keepParent", app, archive)


def inno_setup() -> Path | None:
    """The compiler of Inno Setup 6.6 or newer, if it is installed."""
    places = [Path(os.environ.get(v, "C:/")) / "Inno Setup 6" / "ISCC.exe" for v in ("ProgramFiles(x86)", "ProgramFiles")]
    return next(filter(Path.is_file, places), None)


def installer(compiler: Path, program: Path, version: str, out: Path) -> Path:
    made = out / f"VecScribe-setup-{SYSTEM}-{ARCH}.exe"
    made.unlink(missing_ok=True)
    run(compiler, f"/DVersion={version}", f"/DProgramFile={program}", f"/O{out}", f"/F{made.stem}",
        PACKAGING / "windows" / "vecscribe.iss")
    assert made.is_file(), made
    return made


def tar(programs: dict[str, Path], archive: Path) -> None:
    def plain(info: tarfile.TarInfo) -> tarfile.TarInfo:
        info.uid = info.gid = 0
        info.uname = info.gname = ""            # not who built it
        return info
    with tarfile.open(archive, "w:gz") as out:
        for name, program in programs.items():
            program.chmod(0o755)
            out.add(program, name, filter=plain)
        for text in ("LICENSE", "THIRD-PARTY-LICENSES.txt"):
            out.add(PACKAGING / text, text, filter=plain)


def main() -> None:
    out = Path(sys.argv[1] if len(sys.argv) > 1 else PACKAGING / "out").resolve()
    out.mkdir(parents=True, exist_ok=True)
    programs = build()
    window = programs["VecScribe"]
    run(sys.executable, ROOT / "tools" / "smoke.py", window, programs.get("VecScribe-cli", window), programs["VecScribe-bridge"])
    version = run(window, "--version", capture_output=True, text=True).stdout.split()[-1]
    made = []
    if SYSTEM == "windows":
        for name, program in programs.items():
            made.append(Path(shutil.copy2(program, out / f"{name}-{SYSTEM}-{ARCH}.exe")))
        if compiler := inno_setup():
            made.append(installer(compiler, window, version, out))
        else:
            print("the installer is left out: there is no Inno Setup 6 here")
    else:
        made.append(out / f"VecScribe-{SYSTEM}-{ARCH}.tar.gz")
        made[-1].unlink(missing_ok=True)
        tar(programs, made[-1])
    if SYSTEM == "macos":
        made.append(out / f"VecScribe-{SYSTEM}-{ARCH}.app.zip")
        made[-1].unlink(missing_ok=True)
        mac_app(window, version, made[-1])
    shutil.rmtree(window.parent)
    for file in made:
        print(f"{file}: {file.stat().st_size / 1e6:.1f} MB, version {version}")


if __name__ == "__main__":
    main()
