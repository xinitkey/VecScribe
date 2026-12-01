"""The computer must not fall asleep under a drawing plotter (bridge.keep_awake)."""

import os
import socket
import stat
import subprocess
import sys
import threading
import time
from contextlib import contextmanager

import pytest

from vecscribe import bridge, studio as studio_module
from vecscribe.profile import ProfileStore
from vecscribe.studio import Studio


def wait_for(cond, timeout=5.0):
    deadline = time.monotonic() + timeout
    while time.monotonic() < deadline:
        if cond():
            return True
        time.sleep(0.02)
    return False


def alive(pid):
    try:
        os.kill(pid, 0)
    except OSError:
        return False
    return True


def helpers(monkeypatch):
    """The programs the context starts, to look at them afterwards."""
    started = []
    real = subprocess.Popen

    def spy(*a, **k):
        p = real(*a, **k)
        started.append(p)
        return p
    monkeypatch.setattr(bridge.subprocess, "Popen", spy)
    return started


def assertions():
    return subprocess.run(["pmset", "-g", "assertions"], capture_output=True, text=True).stdout


@pytest.mark.skipif(sys.platform != "darwin", reason="macOS only")
def test_mac_holds_a_caffeinate_assertion_only_inside():
    def mine():
        return [line for line in assertions().splitlines() if "caffeinate" in line and "PreventUserIdleSystemSleep" in line]
    before = len(mine())
    with bridge.keep_awake():
        assert wait_for(lambda: len(mine()) == before + 1)
    assert wait_for(lambda: len(mine()) == before)


@pytest.mark.skipif(sys.platform != "win32", reason="Windows only")
def test_windows_asks_for_the_state_and_gives_it_back():
    import ctypes
    ask = ctypes.windll.kernel32.SetThreadExecutionState
    ask.argtypes, ask.restype = [ctypes.c_uint], ctypes.c_uint
    with bridge.keep_awake():
        assert ask(0x80000000) == 0x80000001        # our own request was in force; this puts it back to plain
    # the context's exit only clears what it set
    ask(0x80000000)


@pytest.mark.skipif(sys.platform in ("win32", "darwin"), reason="Linux only")
def test_linux_runs_systemd_inhibit(tmp_path, monkeypatch):
    log = tmp_path / "log"
    fake = tmp_path / "bin" / "systemd-inhibit"
    fake.parent.mkdir()
    fake.write_text(f"#!/bin/sh\necho \"$@\" > {log}\nexec sleep 60\n")
    fake.chmod(fake.stat().st_mode | stat.S_IEXEC)
    monkeypatch.setenv("PATH", f"{fake.parent}{os.pathsep}{os.environ['PATH']}")
    started = helpers(monkeypatch)
    with bridge.keep_awake():
        assert wait_for(log.exists)
        assert "--what=sleep:idle" in log.read_text() and alive(started[0].pid)
    assert wait_for(lambda: started[0].poll() is not None)


@pytest.mark.skipif(sys.platform == "win32", reason="no helper program there")
def test_a_missing_helper_does_not_break_the_context(monkeypatch):
    def missing(*a, **k):
        raise FileNotFoundError("no such program")
    monkeypatch.setattr(bridge.subprocess, "Popen", missing)
    ran = []
    with bridge.keep_awake():
        ran.append(1)
    assert ran == [1]


@pytest.mark.skipif(sys.platform == "win32", reason="no helper program there")
def test_an_error_inside_passes_through_and_the_helper_is_gone(monkeypatch):
    started = []

    def sleeper(*a, **k):
        p = subprocess.Popen(["sleep", "60"], start_new_session=True)
        started.append(p)
        return p
    monkeypatch.setattr(bridge, "_inhibitor", lambda: sleeper())
    with pytest.raises(RuntimeError, match="boom"):
        with bridge.keep_awake():
            assert alive(started[0].pid)
            raise RuntimeError("boom")
    assert wait_for(lambda: started[0].poll() is not None)


def counting(monkeypatch, module):
    calls = []

    @contextmanager
    def fake():
        calls.append("in")
        try:
            yield
        finally:
            calls.append("out")
    monkeypatch.setattr(module, "keep_awake", fake)
    return calls


@pytest.fixture
def studio(tmp_path):
    s = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    yield s
    s.job_control("cancel")
    if s._job:
        s._job.join(20)
    s.disconnect()


def draw_something(s):
    s.connect("demo")
    s.command("zero")
    note = s.note_text("Текст")
    s.draw(s.program(note.sheets[0], 165, 205).gcode)
    s._job.join(60)
    return s.job_status()


def test_the_simulator_job_does_not_keep_the_computer_awake(studio, monkeypatch):
    calls = counting(monkeypatch, studio_module)
    assert draw_something(studio).state == "done"
    assert calls == []


def test_a_job_on_a_real_port_does(studio, monkeypatch):
    calls = counting(monkeypatch, studio_module)
    studio.connect("demo")
    studio.command("zero")
    monkeypatch.setattr(studio_module, "is_simulator", lambda port: False)
    note = studio.note_text("Текст")
    studio.draw(studio.program(note.sheets[0], 165, 205).gcode)
    studio._job.join(60)
    assert studio.job_status().state == "done"
    assert calls == ["in", "out"]


def test_a_connected_bridge_client_keeps_it_awake(monkeypatch):
    calls = counting(monkeypatch, bridge)

    class Serial:
        in_waiting = 0

        def write(self, data):
            pass
    server = bridge.BridgeServer(Serial(), "127.0.0.1", 0)
    with socket.socket() as listener:
        listener.bind(("127.0.0.1", 0))
        listener.listen(1)
        mine = socket.create_connection(listener.getsockname())
        theirs, _ = listener.accept()
    thread = threading.Thread(target=server._serve, args=(theirs, ("peer", 1)), daemon=True)
    thread.start()
    assert wait_for(lambda: calls == ["in"])
    mine.close()                                    # the client goes away
    thread.join(10)
    assert not thread.is_alive() and calls == ["in", "out"]
