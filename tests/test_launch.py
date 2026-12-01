"""A second start opens the running page; an app bundle starts the server detached.  No processes, no browser."""

import io
import json
from pathlib import Path

import pytest

from vecscribe import cli, launch

APP = Path("/Applications/VecScribe.app/Contents/MacOS/VecScribe")


@pytest.fixture
def seen(monkeypatch, tmp_path):
    """What the launch logic did: pages opened, programs started, servers run."""
    seen = {"pages": [], "started": [], "served": []}
    monkeypatch.setenv("VECSCRIBE_HOME", str(tmp_path))
    monkeypatch.setattr(launch.webbrowser, "open", seen["pages"].append)
    monkeypatch.setattr(launch.subprocess, "Popen", lambda *a, **k: seen["started"].append((a, k)))
    monkeypatch.setattr(cli, "cmd_serve", lambda args: seen["served"].append(args) or 0)
    monkeypatch.setattr(launch, "running_program", lambda: None)
    return seen


def running(monkeypatch, yes=True):
    monkeypatch.setattr(launch, "answers", lambda port=launch.PORT, timeout=1.0: yes)


def in_app(monkeypatch):
    monkeypatch.setattr(launch, "running_program", lambda: APP)


def test_a_running_copy_gets_its_page_opened(monkeypatch, seen):
    running(monkeypatch)
    assert cli.main([]) == 0
    assert seen["pages"] == [f"http://localhost:{launch.PORT}"]
    assert not seen["started"] and not seen["served"]


def test_nothing_running_serves_as_before(monkeypatch, seen):
    running(monkeypatch, False)
    assert cli.main([]) == 0
    assert not seen["pages"] and not seen["started"] and len(seen["served"]) == 1
    assert seen["served"][0].port == 8765


@pytest.mark.parametrize("argv", [["serve", "--port", "8765"], ["serve", "--host", "0.0.0.0"],
                                  ["serve", "--after-update"], ["serve"]])
def test_arguments_keep_todays_behaviour(monkeypatch, seen, argv):
    running(monkeypatch)
    assert cli.main(argv) == 0
    assert not seen["pages"] and not seen["started"] and len(seen["served"]) == 1


def test_the_app_starts_the_server_detached_and_leaves(monkeypatch, seen, tmp_path):
    running(monkeypatch, False)
    in_app(monkeypatch)
    assert cli.main([]) == 0
    (command, options), = seen["started"]
    assert command == ([str(APP), "serve"],)
    assert options["start_new_session"] and options["env"]["PYINSTALLER_RESET_ENVIRONMENT"] == "1"
    assert options["stdout"].name == str(tmp_path / "log.txt")
    assert not seen["pages"] and not seen["served"]


def test_the_app_opens_the_page_when_the_server_is_there(monkeypatch, seen):
    running(monkeypatch)
    in_app(monkeypatch)
    assert cli.main([]) == 0
    assert seen["pages"] == [f"http://localhost:{launch.PORT}"] and not seen["started"]


def test_the_app_with_arguments_is_a_plain_program(monkeypatch, seen):
    running(monkeypatch, False)
    in_app(monkeypatch)
    assert cli.main(["serve", "--no-browser"]) == 0
    assert not seen["started"] and len(seen["served"]) == 1


@pytest.mark.parametrize("path,yes", [(APP, True), (Path("/Users/me/Downloads/VecScribe"), False),
                                      (Path("/Users/me/VecScribe.app/Contents/Resources/x"), False)])
def test_the_bundle_is_told_by_its_path(path, yes):
    assert launch.in_bundle(path) is yes


@pytest.mark.parametrize("body,yes", [({"job": {}, "x": 1}, True), ({"other": 1}, False), ([], False)])
def test_only_a_vecscribe_counts_as_running(monkeypatch, body, yes):
    class Reply(io.BytesIO):
        def __enter__(self):
            return self

    monkeypatch.setattr(launch.urllib.request, "urlopen",
                        lambda url, timeout: Reply(json.dumps(body).encode()))
    assert launch.answers() is yes


def test_a_dead_port_is_not_running(monkeypatch):
    def refuse(url, timeout):
        raise ConnectionRefusedError

    monkeypatch.setattr(launch.urllib.request, "urlopen", refuse)
    assert launch.answers() is False
