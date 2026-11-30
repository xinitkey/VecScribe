"""Updates of the stand-alone builds, from the project's GitHub releases.

A new version is only ever installed when the person asks for it.  It is
downloaded next to the running program, its SHA-256 is compared with the one
GitHub publishes, it must start and report the right version, and only then it
takes the place of the old file.  The last step happens after the server has
stopped: a one-file build reads its own modules from that file while it runs.

Other installations (pip, a source checkout) are told about the new version and
keep being updated the way they were installed.
"""

from __future__ import annotations

import glob
import hashlib
import json
import os
import platform
import re
import shutil
import ssl
import subprocess
import sys
import tarfile
import tempfile
import threading
import time
import urllib.error
import urllib.request
from dataclasses import dataclass
from pathlib import Path
from typing import Any, Callable, Dict, List, Optional, Sequence, Tuple
from urllib.parse import urlsplit

from . import __version__

# by number: it survives another renaming of the repository
FEED = "https://api.github.com/repositories/1477244313/releases/latest"
PROJECT = "https://github.com/xinitkey/VexScribe/"
PAGES = re.compile(r"https://github\.com/xinitkey/[\w.-]+/releases/")
MAX_FEED = 1024 * 1024
MAX_DOWNLOAD = 400 * 1024 * 1024
TIMEOUT = 30.0
CHECK_EVERY = 6 * 3600.0
RETRY_AFTER = 15 * 60.0
START_TIMEOUT = 180.0           # the first start of a new file is scanned by the antivirus
PREFIX = ".vexscribe-update-"
OLD = ".old"


class UpdateError(RuntimeError):
    """``code`` is stable, for clients that translate it."""

    def __init__(self, message: str, code: str = "update_failed") -> None:
        super().__init__(message)
        self.code = code


# -- what is there ------------------------------------------------------------------- #
@dataclass(frozen=True)
class Asset:
    name: str
    url: str
    size: int
    sha256: str


@dataclass(frozen=True)
class Release:
    version: str
    page: str
    asset: Optional[Asset]      # the build for this system


def parse_version(text: str) -> Optional[Tuple[int, ...]]:
    m = re.fullmatch(r"v?(\d{1,6})\.(\d{1,6})\.(\d{1,6})", text.strip())
    return tuple(int(n) for n in m.groups()) if m else None


def is_newer(candidate: str, current: str) -> bool:
    a, b = parse_version(candidate), parse_version(current)
    return bool(a and b and a > b)


def build_name() -> Optional[str]:
    """The release file for this system, as packed by release.yml."""
    arm = platform.machine().lower() in ("arm64", "aarch64")
    if sys.platform == "win32":
        return "VexScribe-windows-x64.exe"         # Windows on ARM runs it too
    if sys.platform == "darwin":
        return f"VexScribe-macos-{'arm64' if arm else 'x64'}.tar.gz"
    if sys.platform.startswith("linux"):
        return f"VexScribe-linux-{'arm64' if arm else 'x64'}.tar.gz"
    return None


def parse_release(data: Dict[str, Any], wanted: Optional[str]) -> Release:
    try:
        version = data["tag_name"].lstrip("v")
        page = data["html_url"]
        if parse_version(version) is None or not PAGES.match(page):
            raise ValueError("unexpected release")
        asset = None
        for a in data["assets"]:
            m = re.fullmatch(r"sha256:([0-9a-f]{64})", a.get("digest") or "")
            if a["name"] == wanted and m:
                asset = Asset(a["name"], a["browser_download_url"], int(a["size"]), m.group(1))
        return Release(version, page, asset)
    except (KeyError, TypeError, ValueError, AttributeError) as e:
        raise UpdateError(f"GitHub sent something unexpected: {e!r}") from None


# -- network ------------------------------------------------------------------------- #
def check_url(url: str) -> None:
    parts = urlsplit(url)
    host = parts.hostname or ""
    if parts.scheme != "https" or not (host in ("github.com", "api.github.com")
                                       or host.endswith(".githubusercontent.com")):
        raise UpdateError(f"refused to download from {url}")


class _Redirects(urllib.request.HTTPRedirectHandler):
    def redirect_request(self, req, fp, code, msg, headers, newurl):
        check_url(newurl)
        return super().redirect_request(req, fp, code, msg, headers, newurl)


def _open(url: str):
    check_url(url)
    context = ssl.create_default_context()      # the system's certificates, and
    try:                                        # ours where Python cannot find them
        import certifi
        context.load_verify_locations(certifi.where())
    except (ImportError, OSError):
        pass
    opener = urllib.request.build_opener(urllib.request.HTTPSHandler(context=context), _Redirects)
    request = urllib.request.Request(url, headers={"User-Agent": "VexScribe"})
    try:
        return opener.open(request, timeout=TIMEOUT)
    except urllib.error.HTTPError as e:
        raise UpdateError(f"GitHub answered {e.code}", "update_offline") from None
    except OSError as e:        # URLError is one
        raise UpdateError(f"cannot reach GitHub: {e}", "update_offline") from None


def fetch_release(wanted: Optional[str]) -> Release:
    with _open(FEED) as r:
        try:
            data = json.loads(r.read(MAX_FEED))
        except (OSError, ValueError) as e:
            raise UpdateError(f"cannot read the answer of GitHub: {e}", "update_offline") from None
    return parse_release(data, wanted)


def download(asset: Asset, target: Path, progress: Callable[[int], None]) -> None:
    if asset.size > MAX_DOWNLOAD:
        raise UpdateError("the new version is suspiciously large")
    digest, done = hashlib.sha256(), 0
    with _open(asset.url) as r, target.open("wb") as out:
        while True:
            try:
                chunk = r.read(256 * 1024)
            except OSError as e:
                raise UpdateError(f"the download broke off: {e}", "update_offline") from None
            if not chunk:
                break
            done += len(chunk)
            if done > asset.size:
                break
            digest.update(chunk)
            out.write(chunk)
            progress(done)
    if done < asset.size:
        raise UpdateError("the download broke off", "update_offline")
    if done != asset.size or digest.hexdigest() != asset.sha256:
        raise UpdateError("the download does not match its checksum", "update_checksum")


# -- files and processes --------------------------------------------------------------- #
def unpack(archive: Path, target: Path) -> None:
    """Take the one program out of a release archive; nothing else is written."""
    with tarfile.open(archive, "r:gz") as tar:
        for member in tar:
            if member.isfile() and member.name in ("VexScribe", "./VexScribe"):
                source = tar.extractfile(member)
                assert source is not None
                with source, target.open("wb") as out:
                    shutil.copyfileobj(source, out)
                return
    raise UpdateError("the archive does not contain VexScribe")


def child_env() -> Dict[str, str]:
    """Environment for another copy of a one-file build started from this one."""
    env = dict(os.environ)
    env["PYINSTALLER_RESET_ENVIRONMENT"] = "1"      # or it would reuse our unpacked files
    for name in ("LD_LIBRARY_PATH", "DYLD_LIBRARY_PATH"):
        if sys.platform != "win32" and getattr(sys, "frozen", False):
            original = env.pop(name + "_ORIG", None)
            env.pop(name, None)
            if original is not None:
                env[name] = original
    return env


def probe(program: Path, version: str) -> None:
    """The new file must start and be the version it claims to be."""
    try:
        r = subprocess.run([str(program), "--version"], env=child_env(), stdin=subprocess.DEVNULL,
                           capture_output=True, text=True, errors="replace", timeout=START_TIMEOUT)
    except (OSError, subprocess.TimeoutExpired) as e:
        raise UpdateError(f"the new version does not start: {e}", "update_broken") from None
    if r.returncode or r.stdout.split()[-1:] != [version]:
        raise UpdateError(f"the new version does not start: {(r.stderr or r.stdout).strip()[-300:]}",
                          "update_broken")


def swap(program: Path, new: Path) -> None:
    """Put ``new`` in the place of the program that is running."""
    if sys.platform != "win32":
        os.replace(new, program)
        return
    # Windows does not delete a running program, but lets it be renamed
    old = program.with_name(f"{program.name}.{time.time_ns()}{OLD}")
    os.rename(program, old)
    for attempt in range(20):
        try:
            os.rename(new, program)
            return
        except OSError:             # an antivirus still reads the new file
            time.sleep(0.5)
    os.rename(old, program)
    raise OSError(f"cannot replace {program}")


def tidy(program: Path) -> bool:
    """Remove what earlier updates left behind; False if something is still in use."""
    clean = True
    for path in program.parent.glob(PREFIX + "*"):
        shutil.rmtree(path, ignore_errors=True)
        clean = clean and not path.exists()
    for path in program.parent.glob(f"{glob.escape(program.name)}.*{OLD}"):
        try:
            path.unlink()
        except OSError:
            clean = False
    return clean


def running_program() -> Optional[Path]:
    """The file of a stand-alone build; None when Python runs the package."""
    return Path(sys.executable).resolve() if getattr(sys, "frozen", False) else None


class Updater:
    """Looks for a new version and prepares it; the state is polled by the page."""

    def __init__(self, program: Optional[Path] = None, current: str = __version__) -> None:
        self.program = program
        self.current = current
        self.stop_server: Callable[[], None] = lambda: None
        self._lock = threading.Lock()
        self._release: Optional[Release] = None
        self._checked = -RETRY_AFTER * 1e3
        self._checking = False
        self._reachable = True
        self._state, self._done = "idle", 0
        self._error: Optional[UpdateError] = None
        self._new: Optional[Path] = None

    # -- looking ------------------------------------------------------------- #
    def check(self) -> Dict[str, Any]:
        try:
            release = fetch_release(build_name())
            with self._lock:
                self._release, self._reachable = release, True
        except UpdateError:
            self._reachable = False
            raise
        finally:
            self._checked = time.monotonic()
            self._checking = False
        return self.status()

    def check_in_background(self) -> None:
        """At most every few hours; being offline is not worth a message."""
        with self._lock:
            pause = CHECK_EVERY if self._reachable else RETRY_AFTER
            if self._checking or self.busy or time.monotonic() - self._checked < pause:
                return
            self._checking = True

        def work() -> None:
            try:
                self.check()
            except UpdateError:
                pass
        threading.Thread(target=work, name="update-check", daemon=True).start()

    @property
    def busy(self) -> bool:
        return self._state in ("downloading", "checking", "restarting")

    @property
    def ready(self) -> bool:
        """The new version waits for the server to stop."""
        return self._state == "restarting"

    def status(self) -> Dict[str, Any]:
        r, e = self._release, self._error
        newer = bool(r and is_newer(r.version, self.current))
        return {"current": self.current, "latest": r.version if r else None, "available": newer,
                "page": r.page if r else PROJECT + "releases", "state": self._state,
                "can_install": bool(newer and r and r.asset and self.program),
                "done": self._done, "total": r.asset.size if r and r.asset else 0,
                "error": str(e) if e else "", "code": e.code if e else ""}

    # -- installing ------------------------------------------------------------ #
    def install(self, release_plotter: Callable[[], None]) -> Dict[str, Any]:
        """Download in the background, then stop the server.

        ``release_plotter`` runs just before the stop and raises to refuse it.
        """
        with self._lock:
            if self.busy:
                return self.status()
            release = self._release
            if not (release and release.asset and self.program
                    and is_newer(release.version, self.current)):
                raise UpdateError("there is nothing to install", "update_none")
            self._state, self._done, self._error = "downloading", 0, None
        threading.Thread(target=self._install, args=(release, release.asset, release_plotter),
                         name="update", daemon=True).start()
        return self.status()

    def _install(self, release: Release, asset: Asset, release_plotter: Callable[[], None]) -> None:
        folder: Optional[Path] = None
        try:
            folder, new = self._prepare(release, asset)
            release_plotter()
            self._new = new
            self._state = "restarting"
            self.stop_server()
        except Exception as e:
            if folder:
                shutil.rmtree(folder, ignore_errors=True)
            self._error = e if isinstance(e, UpdateError) else UpdateError(
                str(e) or repr(e), getattr(e, "code", None) or "update_failed")
            self._state = "failed"

    def _prepare(self, release: Release, asset: Asset) -> Tuple[Path, Path]:
        assert self.program is not None
        try:
            folder = Path(tempfile.mkdtemp(prefix=PREFIX, dir=self.program.parent))
        except OSError as e:
            raise UpdateError(f"cannot write to {self.program.parent}: {e}", "update_readonly") from None
        try:
            file = folder / asset.name
            download(asset, file, self._progress)
            self._state = "checking"
            new = file
            if asset.name.endswith(".tar.gz"):
                new = folder / "VexScribe"
                unpack(file, new)
                file.unlink()
                new.chmod(0o755)
            probe(new, release.version)
            return folder, new
        except BaseException:
            shutil.rmtree(folder, ignore_errors=True)
            raise

    def _progress(self, done: int) -> None:
        self._done = done

    def restart(self, arguments: Sequence[str]) -> int:
        """Swap the files and start the new program; call after the server stopped."""
        assert self.program is not None and self._new is not None
        command: List[str] = [str(self.program), *arguments]
        env, folder = child_env(), self._new.parent
        try:
            swap(self.program, self._new)
        except OSError as e:
            print(f"error: the update could not be installed: {e}", file=sys.stderr)
        try:
            os.rmdir(folder)
        except OSError:
            pass
        sys.stdout.flush()
        if sys.platform == "win32":
            subprocess.Popen(command, env=env, close_fds=True,
                             creationflags=subprocess.CREATE_NEW_CONSOLE)
            return 0
        os.execve(command[0], command, env)
        raise AssertionError("unreachable")


def tidy_in_background(program: Path) -> None:
    """The program that was replaced may still be closing."""
    def work() -> None:
        for _ in range(30):
            if tidy(program):
                return
            time.sleep(2)
    threading.Thread(target=work, name="update-tidy", daemon=True).start()
