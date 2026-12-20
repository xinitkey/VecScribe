"""The installer for Windows, tried the way people meet it: try_setup.py SETUP PROGRAM

PROGRAM is the one SETUP should install. It is installed for whoever runs this, over an older one, beside an open one,
and removed again; a computer that has VecScribe installed is left alone. Only the standard library of Python is used.
"""

import ctypes
import os
import subprocess
import sys
import tempfile
import time
import winreg
from ctypes import wintypes
from pathlib import Path

sys.stdout.reconfigure(encoding="utf-8", errors="replace")
SETUP, PROGRAM = (Path(a).resolve() for a in sys.argv[1:3])
WANTED = PROGRAM.read_bytes()
SCRIPT = (Path(__file__).resolve().parent.parent / "packaging" / "windows" / "vecscribe.iss").read_text("utf-8-sig")
KEY = SCRIPT.split("AppId={", 1)[1].split("\n", 1)[0].strip() + "_is1"
FOLDER = Path(os.environ["LOCALAPPDATA"]) / "Programs" / "VecScribe"
INSTALLED, REMOVER = FOLDER / "VecScribe.exe", FOLDER / "unins000.exe"
PREPARING_FAILED = 7        # the exit code of Inno Setup
work = Path(tempfile.mkdtemp(prefix="VecScribe проба "))


def value(path: str, name: str):
    try:
        with winreg.OpenKey(winreg.HKEY_CURRENT_USER, path) as key:
            return winreg.QueryValueEx(key, name)[0]
    except FileNotFoundError:
        return None


def told(name: str):
    """What "Apps" in the settings of Windows shows."""
    return value(rf"Software\Microsoft\Windows\CurrentVersion\Uninstall\{KEY}", name)


shell = r"Software\Microsoft\Windows\CurrentVersion\Explorer\Shell Folders"
LINKS = [Path(value(shell, name)) / "VecScribe.lnk" for name in ("Programs", "Desktop")]


def silent(program: Path, *args: str, code: int | None = 0) -> int:
    log = work / "log.txt"
    log.unlink(missing_ok=True)
    r = subprocess.run([program, "/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART", f"/LOG={log}", *args], timeout=300)
    if code is not None and r.returncode != code:
        print(log.read_text("utf-8", "replace") if log.is_file() else "no log")
        raise SystemExit(f"{program.name} {args}: ended with {r.returncode}, not {code}")
    return r.returncode


def until(what, seconds: int = 60) -> bool:
    end = time.monotonic() + seconds
    while not what():
        if time.monotonic() > end:
            return False
        time.sleep(0.2)
    return True


user32 = ctypes.WinDLL("user32")
Each = ctypes.WINFUNCTYPE(wintypes.BOOL, wintypes.HWND, wintypes.LPARAM)
user32.SendMessageTimeoutW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, ctypes.c_void_p, wintypes.UINT,
                                       wintypes.UINT, ctypes.c_void_p]
user32.EnumWindows.argtypes = [Each, wintypes.LPARAM]
user32.EnumChildWindows.argtypes = [wintypes.HWND, Each, wintypes.LPARAM]
user32.PostMessageW.argtypes = [wintypes.HWND, wintypes.UINT, wintypes.WPARAM, wintypes.LPARAM]


def words(window) -> str:
    text = ctypes.create_unicode_buffer(2000)
    user32.SendMessageTimeoutW(window, 0x0D, len(text), text, 2, 2000, None)       # WM_GETTEXT
    return text.value


def windows(of=None) -> list[tuple[int, str]]:
    """The windows that are seen, or the parts of one."""
    found = []

    @Each
    def each(window, _):
        if user32.IsWindowVisible(wintypes.HWND(window)):
            found.append((window, words(window)))
        return True
    user32.EnumWindows(each, 0) if of is None else user32.EnumChildWindows(of, each, 0)
    return found


def look_through(language: str, title: str, button: str, expected: list[str]) -> None:
    """Opens the installer as a person does and reads its pages up to the last one before anything is installed."""
    process = subprocess.Popen([SETUP, f"/LANG={language}"])
    try:
        wizard = lambda: next((w for w, text in windows() if text.startswith(title) and "VecScribe" in text), None)
        assert until(lambda: wizard() is not None), ("no window", [t for _, t in windows() if t])
        time.sleep(1)
        seen = ""
        for page in range(6):
            parts = [(w, text) for w, text in windows(wizard()) if text.strip()]
            print(f"  {language}, page {page + 1}:", " | ".join(" ".join(text.split()) for _, text in parts))
            seen += "\n".join(text for _, text in parts) + "\n"
            go_on = next((w for w, text in parts if text.replace("&", "").startswith(button)), None)
            if go_on is None:
                break
            user32.PostMessageW(go_on, 0xF5, 0, 0)      # BM_CLICK
            time.sleep(1)
        missing = [e for e in expected if e not in seen.replace("&", "")]
        assert not missing, missing
    finally:
        subprocess.run(["taskkill", "/T", "/F", "/PID", str(process.pid)], capture_output=True)
        time.sleep(1)


assert not FOLDER.exists() and told("DisplayName") is None, "VecScribe is installed here: not touched"
mine = Path.home() / ".vecscribe" / "проба установщика.txt"
mine.parent.mkdir(exist_ok=True)
mine.write_text("конспект", "utf-8")

look_through("ru", "Установка", "Далее", ["Установить", "Создать значок на Рабочем столе"])
look_through("en", "Setup", "Next", ["Install", "Create a desktop shortcut"])
assert not FOLDER.exists(), "nothing is installed before the last button"

silent(SETUP, "/LANG=ru")
assert INSTALLED.read_bytes() == WANTED
assert all(link.is_file() for link in LINKS), LINKS
print("installed:", *sorted(f.name for f in FOLDER.iterdir()))
version = subprocess.run([INSTALLED, "--version"], capture_output=True, text=True, timeout=60).stdout.split()[-1]
assert (told("DisplayName"), told("DisplayVersion")) == ("VecScribe", version), (told("DisplayName"), told("DisplayVersion"))

INSTALLED.write_bytes(b"an older version")
silent(SETUP)
assert INSTALLED.read_bytes() == WANTED
print("installed over an older one")

running = subprocess.Popen([INSTALLED], env=os.environ | {"VECSCRIBE_HOME": str(work / "home"), "ICED_BACKEND": "tiny-skia"})
try:
    time.sleep(5)
    assert running.poll() is None, "the program does not stay open"
    silent(SETUP, code=PREPARING_FAILED)
    assert silent(REMOVER, code=None) != 0
    time.sleep(3)
    assert running.poll() is None and INSTALLED.read_bytes() == WANTED
    print("an open program is neither closed nor replaced nor removed")
finally:
    running.kill()
    running.wait()

silent(REMOVER)
assert until(lambda: not FOLDER.exists()), list(FOLDER.iterdir())
assert until(lambda: told("DisplayName") is None) and not any(link.exists() for link in LINKS), LINKS
assert mine.read_text("utf-8") == "конспект", "the notes are kept"
mine.unlink()
print("removed; the notes are kept")
print("the installer works")
