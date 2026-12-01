"""The unfinished text is kept by the program: /api/draft, its file and its limits."""

import json
import socket
import threading
import time
import urllib.error
import urllib.request

import pytest

from vecscribe.preferences import MAX_DRAFT, Preferences, PreferencesError
from vecscribe.profile import ProfileStore, home_dir
from vecscribe.server import create_app
from vecscribe.studio import Studio


@pytest.fixture
def serve(tmp_path):
    import uvicorn
    servers = []

    def start():
        studio = Studio(profiles=ProfileStore(tmp_path / "p.json"))
        with socket.socket() as s:
            s.bind(("127.0.0.1", 0))
            port = s.getsockname()[1]
        srv = uvicorn.Server(uvicorn.Config(create_app(studio), host="127.0.0.1", port=port, log_level="error"))
        thread = threading.Thread(target=srv.run, daemon=True)
        thread.start()
        while not srv.started:
            time.sleep(0.01)
        servers.append((srv, thread))

        def call(method, path, body=None):
            data = json.dumps(body).encode() if body is not None else None
            req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data=data, method=method,
                                         headers={"Content-Type": "application/json"})
            try:
                with urllib.request.urlopen(req, timeout=30) as r:
                    return r.status, json.loads(r.read())
            except urllib.error.HTTPError as e:
                return e.code, json.loads(e.read())
        return call

    yield start
    for srv, thread in servers:
        srv.should_exit = True
        thread.join(5)


def test_there_is_no_draft_at_first(serve):
    assert serve()("GET", "/api/draft") == (200, {})


def test_a_draft_is_kept_and_replaced(serve):
    call = serve()
    assert call("PUT", "/api/draft", {"text": "Привет\n\nмир", "format": "plain"}) == (200, {"ok": True})
    assert call("GET", "/api/draft") == (200, {"text": "Привет\n\nмир", "format": "plain"})
    call("PUT", "/api/draft", {"text": ""})
    assert call("GET", "/api/draft") == (200, {"text": "", "format": "markdown"})


def test_a_draft_outlives_the_program(serve):
    serve()("PUT", "/api/draft", {"text": "# Письмо", "format": "markdown"})
    assert serve()("GET", "/api/draft") == (200, {"text": "# Письмо", "format": "markdown"})


def test_a_draft_is_asked_in_the_right_shape(serve):
    call = serve()
    assert call("PUT", "/api/draft", {"format": "plain"})[0] == 422
    assert call("PUT", "/api/draft", {"text": 5})[0] == 422
    assert call("GET", "/api/draft") == (200, {})


@pytest.mark.parametrize("junk", [b"\xff\xfe\x00 not utf-8 \x80", b"{\"text\": \"cut off", b"", b"[1, 2]", b"\"text\""])
def test_a_damaged_draft_is_an_empty_one(serve, junk):
    path = home_dir() / "draft.json"
    path.parent.mkdir(parents=True, exist_ok=True)
    path.write_bytes(junk)
    call = serve()
    assert call("GET", "/api/draft") == (200, {})
    assert call("PUT", "/api/draft", {"text": "again"})[0] == 200       # and it can be written over
    assert call("GET", "/api/draft")[1]["text"] == "again"


def test_a_too_long_text_is_refused_and_the_old_one_stays(serve):
    call = serve()
    call("PUT", "/api/draft", {"text": "kept"})
    status, body = call("PUT", "/api/draft", {"text": "я" * MAX_DRAFT})          # two bytes each
    assert status == 400 and body["error"]
    assert call("GET", "/api/draft")[1]["text"] == "kept"
    assert call("PUT", "/api/draft", {"text": "a" * (MAX_DRAFT // 2)})[0] == 200


def test_the_limit_counts_bytes_not_letters(tmp_path):
    draft = Preferences(tmp_path / "preferences.json").draft
    with pytest.raises(PreferencesError):
        draft.update({"text": "я" * (MAX_DRAFT // 2 + 1)})
    assert draft.get() == {}


def test_preferences_and_draft_do_not_mix(serve):
    call = serve()
    call("PUT", "/api/draft", {"text": "words", "format": "plain"})
    call("PATCH", "/api/preferences", {"font": "caveat", "lang": "ru"})
    assert call("GET", "/api/preferences") == (200, {"font": "caveat", "lang": "ru"})
    assert call("GET", "/api/draft") == (200, {"text": "words", "format": "plain"})
    assert (home_dir() / "draft.json").is_file() and (home_dir() / "preferences.json").is_file()


def test_a_draft_does_not_squeeze_the_preferences(serve):
    call = serve()
    call("PUT", "/api/draft", {"text": "x" * 200_000})          # far above the 64 KiB of preferences
    assert call("PATCH", "/api/preferences", {"font": "caveat"})[0] == 200
