"""Self-update: what is offered, what is refused, and the swap itself.  No network."""

import hashlib
import io
import os
import subprocess
import sys
import tarfile
import time

import pytest

from vecscribe import update
from vecscribe.preferences import Preferences
from vecscribe.studio import Studio, StudioError
from vecscribe.update import Asset, Release, UpdateError, Updater

POSIX = pytest.mark.skipif(sys.platform == "win32", reason="the fake program is a shell script")


def script(version):
    return f"#!/bin/sh\necho vecscribe {version}\n".encode()


def archive(content, name="VecScribe"):
    buffer = io.BytesIO()
    with tarfile.open(fileobj=buffer, mode="w:gz") as tar:
        for n, data in (("VecScribe-bridge", b"bridge"), (name, content)):
            info = tarfile.TarInfo(n)
            info.size = len(data)
            tar.addfile(info, io.BytesIO(data))
    return buffer.getvalue()


def feed(version="9.9.9", **changes):
    asset = {"name": update.build_name(), "size": 5, "digest": "sha256:" + "a" * 64,
             "browser_download_url": update.PROJECT + "releases/download/x"}
    return {"tag_name": "v" + version, "html_url": update.PROJECT + "releases/tag/v" + version,
            "assets": [{**asset, **changes}]}


@pytest.fixture
def github(monkeypatch):
    """Serve bytes instead of the network; returns the table of answers."""
    answers = {}

    def fake_open(url):
        update.check_url(url)
        if url not in answers:
            raise UpdateError("cannot reach GitHub", "update_offline")
        return io.BytesIO(answers[url])
    monkeypatch.setattr(update, "_open", fake_open)
    return answers


def publish(github, monkeypatch, data, version="9.9.9", sha=None, name="VecScribe-x.tar.gz", size=None):
    url = update.PROJECT + "releases/download/" + name
    github[url] = data
    asset = Asset(name, url, len(data) if size is None else size, sha or hashlib.sha256(data).hexdigest())
    monkeypatch.setattr(update, "fetch_release", lambda wanted: Release(version, update.PROJECT, asset))


@pytest.fixture
def updater(tmp_path):
    folder = tmp_path / "Plot Scribe [1]"
    folder.mkdir()
    program = folder / "VecScribe"
    program.write_bytes(script("0.0.1"))
    program.chmod(0o755)
    up = Updater(program, "0.0.1")
    up.stopped = []
    up.stop_server = lambda: up.stopped.append(True)
    return up


def wait(up):
    deadline = time.monotonic() + 20
    while up.status()["state"] in ("downloading", "checking"):
        assert time.monotonic() < deadline
        time.sleep(0.01)
    return up.status()


def leftovers(up):
    return [p.name for p in up.program.parent.iterdir() if p != up.program]


# ---- what is offered ------------------------------------------------------------------- #
@pytest.mark.parametrize("candidate, current, newer", [
    ("0.1.1", "0.1.0", True), ("0.10.0", "0.9.9", True), ("1.0.0", "0.9.9", True),
    ("0.1.0", "0.1.0", False), ("0.0.9", "0.1.0", False), ("0.2.0rc1", "0.1.0", False),
    ("latest", "0.1.0", False), ("", "0.1.0", False)])
def test_only_a_higher_release_is_offered(candidate, current, newer):
    assert update.is_newer(candidate, current) is newer


@pytest.mark.parametrize("system, machine, name", [
    ("win32", "AMD64", "VecScribe-windows-x64.exe"), ("darwin", "arm64", "VecScribe-macos-arm64.tar.gz"),
    ("darwin", "x86_64", "VecScribe-macos-x64.tar.gz"), ("linux", "x86_64", "VecScribe-linux-x64.tar.gz"),
    ("linux", "aarch64", "VecScribe-linux-arm64.tar.gz"), ("freebsd14", "amd64", None)])
def test_the_file_for_each_system(monkeypatch, system, machine, name):
    monkeypatch.setattr(sys, "platform", system)
    monkeypatch.setattr(update.platform, "machine", lambda: machine)
    assert update.build_name() == name


def test_release_files_are_the_ones_the_workflow_packs():
    path = os.path.join(os.path.dirname(__file__), "..", ".github", "workflows", "release.yml")
    with open(path, encoding="utf-8") as f:
        text = f.read()
    for name in ("windows-x64", "macos-arm64", "macos-x64", "linux-x64", "linux-arm64"):
        assert f"name: {name}," in text
    assert "out/VecScribe-${{ matrix.name }}.tar.gz" in text
    assert "out/VecScribe-${{ matrix.name }}.exe" in text


def test_a_release_is_read():
    r = update.parse_release(feed(), update.build_name())
    assert r.version == "9.9.9" and r.asset.sha256 == "a" * 64


@pytest.mark.parametrize("changes", [{"digest": None}, {"digest": "md5:1"}, {"name": "other.exe"}])
def test_a_file_without_a_checksum_is_not_installed(changes):
    assert update.parse_release(feed(**changes), update.build_name()).asset is None


@pytest.mark.parametrize("data", [
    {}, [], {"tag_name": "nightly", "html_url": update.PROJECT, "assets": []},
    {"tag_name": "v9.9.9", "html_url": "javascript:alert(1)", "assets": []},
    {"tag_name": "v9.9.9", "html_url": "https://example.com/", "assets": []},
    {"tag_name": "v9.9.9", "html_url": "https://github.com/someone/VecScribe/releases/x", "assets": []}])
def test_strange_answers_are_refused(data):
    with pytest.raises(UpdateError):
        update.parse_release(data, "x")


@pytest.mark.parametrize("url, ok", [
    ("https://github.com/x", True), ("https://release-assets.githubusercontent.com/x", True),
    ("http://github.com/x", False), ("https://github.com.evil.example/x", False),
    ("https://evilgithubusercontent.com/x", False), ("file:///etc/passwd", False)])
def test_nothing_is_fetched_from_elsewhere(url, ok):
    if ok:
        update.check_url(url)
    else:
        with pytest.raises(UpdateError):
            update.check_url(url)


# ---- installing ---------------------------------------------------------------------------- #
@POSIX
def test_a_new_version_is_prepared_then_swapped(updater, github, monkeypatch):
    publish(github, monkeypatch, archive(script("9.9.9")))
    assert updater.check()["can_install"]
    released = []
    updater.install(lambda: released.append(True))
    st = wait(updater)
    assert st["state"] == "restarting" and released and updater.stopped and updater.ready
    assert updater.program.read_bytes() == script("0.0.1")      # not before the server stopped
    started = []
    monkeypatch.setattr(os, "execve", lambda path, args, env: started.append((path, args, env)) or sys.exit(0))
    with pytest.raises(SystemExit):
        updater.restart(["serve", "--after-update"])
    path, args, env = started[0]
    assert path == str(updater.program) and args == [path, "serve", "--after-update"]
    assert env["PYINSTALLER_RESET_ENVIRONMENT"] == "1"
    assert subprocess.run([path], capture_output=True, text=True).stdout == "vecscribe 9.9.9\n"
    assert leftovers(updater) == []


@POSIX
@pytest.mark.parametrize("data, changes, code", [
    (archive(script("9.9.9")), {"sha": "b" * 64}, "update_checksum"),
    (archive(script("9.9.9")), {"size": 10}, "update_checksum"),
    (archive(script("9.9.9")), {"size": 10**6}, "update_offline"),
    (archive(script("9.9.9")), {"size": 10**12}, "update_failed"),
    (archive(script("0.0.1")), {}, "update_broken"),
    (archive(b"#!/bin/sh\nexit 3\n"), {}, "update_broken"),
    (archive(b"not a program"), {}, "update_broken"),
    (archive(script("9.9.9"), name="../VecScribe"), {}, "update_failed"),
    (b"not an archive", {}, "update_failed")])
def test_a_bad_download_changes_nothing(updater, github, monkeypatch, data, changes, code):
    publish(github, monkeypatch, data, **changes)
    updater.check()
    updater.install(lambda: pytest.fail("the plotter was released"))
    st = wait(updater)
    assert (st["state"], st["code"]) == ("failed", code)
    assert updater.program.read_bytes() == script("0.0.1") and leftovers(updater) == []
    assert not updater.stopped and not updater.ready
    publish(github, monkeypatch, archive(script("9.9.9")))      # and it can be tried again
    updater.check()
    updater.install(lambda: None)
    assert wait(updater)["state"] == "restarting"


@POSIX
def test_a_print_that_began_meanwhile_is_not_interrupted(updater, github, monkeypatch, tmp_path):
    publish(github, monkeypatch, archive(script("9.9.9")))
    studio = Studio(preferences=Preferences(tmp_path / "p.json"))
    studio.connect("mock")
    monkeypatch.setattr(Studio, "drawing", property(lambda self: True))
    updater.check()
    updater.install(studio.release)
    st = wait(updater)
    assert (st["state"], st["code"]) == ("failed", "busy")
    assert studio.status()["connected"] and not updater.stopped and leftovers(updater) == []


@POSIX
def test_a_folder_that_cannot_be_written(updater, github, monkeypatch):
    if os.geteuid() == 0:
        pytest.skip("root writes anywhere")
    publish(github, monkeypatch, archive(script("9.9.9")))
    updater.check()
    updater.program.parent.chmod(0o555)
    try:
        updater.install(lambda: None)
        assert wait(updater)["code"] == "update_readonly"
    finally:
        updater.program.parent.chmod(0o755)


def test_the_plotter_is_released_once_and_not_taken_again():
    studio = Studio()
    studio.connect("mock")
    studio.release()
    assert not studio.status()["connected"]
    with pytest.raises(StudioError) as e:
        studio.connect("mock")
    assert e.value.code == "restarting"


@pytest.mark.parametrize("version, program", [("0.0.1", True), ("0.0.0", True), ("9.9.9", False)])
def test_nothing_to_install(updater, github, monkeypatch, version, program):
    publish(github, monkeypatch, b"x", version=version)
    if not program:
        updater.program = None      # run by Python: told, not replaced
    assert not updater.check()["can_install"]
    with pytest.raises(UpdateError) as e:
        updater.install(lambda: None)
    assert e.value.code == "update_none" and updater.status()["state"] == "idle"


def test_being_offline_is_silent_in_the_background(updater, github):
    updater.check_in_background()
    deadline = time.monotonic() + 5
    while updater._checking and time.monotonic() < deadline:
        time.sleep(0.01)
    assert not updater.status()["available"] and not updater.status()["error"]
    with pytest.raises(UpdateError) as e:
        updater.check()
    assert e.value.code == "update_offline"


def test_the_background_check_is_rare(updater, monkeypatch):
    calls = []
    monkeypatch.setattr(update, "fetch_release", lambda wanted: calls.append(1) or Release("0.0.1", "", None))
    for _ in range(3):
        updater.check_in_background()
        while updater._checking:
            time.sleep(0.01)
    assert len(calls) == 1


# ---- files ----------------------------------------------------------------------------------- #
def test_leftovers_are_tidied_and_nothing_else(updater):
    folder = updater.program.parent
    (folder / (update.PREFIX + "abc")).mkdir()
    (folder / (update.PREFIX + "abc") / "half").write_bytes(b"x")
    (folder / f"{updater.program.name}.123{update.OLD}").write_bytes(b"x")
    (folder / "notes.old").write_bytes(b"mine")
    assert update.tidy(updater.program)
    assert leftovers(updater) == ["notes.old"] and updater.program.exists()


def test_windows_keeps_the_running_program_aside(updater, monkeypatch):
    new = updater.program.with_name("new")
    new.write_bytes(b"new")
    monkeypatch.setattr(sys, "platform", "win32")
    update.swap(updater.program, new)
    assert updater.program.read_bytes() == b"new"
    old = [p for p in updater.program.parent.iterdir() if p.name.endswith(update.OLD)]
    assert len(old) == 1 and old[0].read_bytes() == script("0.0.1")


def test_windows_puts_the_old_program_back(updater, monkeypatch):
    monkeypatch.setattr(sys, "platform", "win32")
    monkeypatch.setattr(update.time, "sleep", lambda s: None)
    with pytest.raises(OSError):
        update.swap(updater.program, updater.program.with_name("missing"))
    assert updater.program.read_bytes() == script("0.0.1") and leftovers(updater) == []
