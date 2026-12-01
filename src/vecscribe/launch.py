"""Starting VecScribe a second time, and starting it from a macOS app bundle.

A double click on VecScribe.app has no terminal: the program starts the server
detached and exits at once, so that Finder regards the app as finished and
another double click opens the page again.
"""

from __future__ import annotations

import json
import subprocess
import sys
import urllib.error
import urllib.request
import webbrowser
from pathlib import Path
from typing import Optional, Sequence

from .profile import home_dir
from .update import child_env, running_program

PORT = 8765
BUNDLE = ".app/Contents/MacOS/"


def answers(port: int = PORT, timeout: float = 1.0) -> bool:
    """A VecScribe answers on this port (anything else on it does not count)."""
    try:
        with urllib.request.urlopen(f"http://127.0.0.1:{port}/api/status", timeout=timeout) as r:
            return "job" in json.loads(r.read(1 << 20))
    except (OSError, ValueError, urllib.error.URLError):
        return False


def in_bundle(program: Optional[Path] = None) -> bool:
    """The program is the one inside a macOS application."""
    program = program or running_program()
    return bool(program) and BUNDLE in program.as_posix()


def detach(program: Path) -> None:
    """Start the server as a program of its own, with its output in ``log.txt``."""
    home = home_dir()
    home.mkdir(parents=True, exist_ok=True)
    with (home / "log.txt").open("ab") as log:
        subprocess.Popen([str(program), "serve"], env=child_env(), stdin=subprocess.DEVNULL,
                         stdout=log, stderr=log, start_new_session=True, close_fds=True)


def attach(arguments: Sequence[str], port: int = PORT) -> bool:
    """For a start without arguments: True when there is nothing left to do here."""
    if arguments:
        return False
    if answers(port):
        webbrowser.open(f"http://localhost:{port}")
        return True
    program = running_program()
    if program and in_bundle(program):
        detach(program)
        return True
    return False
