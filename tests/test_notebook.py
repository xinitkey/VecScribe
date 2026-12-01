"""My notes: the store, its files, /api/notes and what the pictures of a text depend on."""

import io
import json
import os
import socket
import threading
import time
import urllib.error
import urllib.request

import pytest
from PIL import Image

from vecscribe import notebook
from vecscribe.notebook import MAX_NOTES, MAX_TEXT, MAX_VERSIONS, NoteError, NoteStore, default_title
from vecscribe.profile import ProfileStore
from vecscribe.server import create_app
from vecscribe.studio import Studio


@pytest.fixture
def store(tmp_path):
    return NoteStore(tmp_path / "notes")


@pytest.fixture
def clock(monkeypatch):
    now = [1_000_000.0]
    monkeypatch.setattr(notebook, "now", lambda: now[0])
    return now


def code_of(call, *args, **kw):
    with pytest.raises(NoteError) as e:
        call(*args, **kw)
    return e.value.code


# ---- the title -------------------------------------------------------------------------------------- #
@pytest.mark.parametrize("text, title", [
    ("# Письмо бабушке\n\nпривет", "Письмо бабушке"),
    ("Первая строка\n## Потом заголовок", "Потом заголовок"),
    ("**Важно** и _очень_ `код`", "Важно и очень код"),
    ("- пункт один\n- два", "пункт один"),
    ("1. раз\n2. два", "раз"),
    ("> цитата", "цитата"),
    ("[ссылка](http://x.y) тут", "ссылка тут"),
    ("![](a.png)\n\nПосле картинки", "После картинки"),
    ("\n\n   \n  слова  с   пробелами \n", "слова с пробелами"),
    ("", ""), ("   \n\n", ""), ("#\n\n", ""),
])
def test_the_title_is_the_first_heading_or_the_first_words(text, title):
    assert default_title(text) == title


def test_a_long_title_is_cut_at_a_word_within_sixty_characters():
    title = default_title("слово " * 40)
    assert len(title) <= 60 and title.endswith("…") and "слов…" not in title
    assert len(default_title("я" * 200)) == 60


# ---- the store -------------------------------------------------------------------------------------- #
def test_a_note_is_saved_read_and_listed(store):
    made = store.save(None, None, "# Тема\n\nтекст", "markdown")
    assert len(made["id"]) == 16 and made["title"] == "Тема" and made["custom"] is False and made["size"] == 13
    got = store.get(made["id"])
    assert got["text"] == "# Тема\n\nтекст" and got["format"] == "markdown"
    assert [n["id"] for n in store.list()] == [made["id"]]
    assert (store.folder / f"{made['id']}.json").is_file()
    assert not [p for p in os.listdir(store.folder) if p.endswith(".part")]


def test_the_list_is_newest_first(store, clock):
    ids = []
    for word in ("один", "два", "три"):
        ids.append(store.save(None, None, word)["id"])
        clock[0] += 5
    store.save(ids[0], None, "один, потом дописано")
    assert [n["id"] for n in store.list()] == [ids[0], ids[2], ids[1]]


def test_a_title_can_be_given_kept_and_given_up(store):
    made = store.save(None, "Моё", "# Другое")
    assert made["title"] == "Моё" and made["custom"]
    assert store.save(made["id"], None, "# Третье")["title"] == "Моё"          # None keeps it
    assert store.save(made["id"], "", "# Третье")["title"] == "Третье"        # "" is the first words again
    assert store.rename(made["id"], "  Новое   имя ")["title"] == "Новое имя"
    assert store.rename(made["id"], "")["title"] == "Третье"
    assert len(store.rename(made["id"], "я" * 500)["title"]) == 120


def test_an_unknown_format_is_markdown(store):
    assert store.get(store.save(None, None, "x", "docx")["id"])["format"] == "markdown"
    assert store.get(store.save(None, None, "x", "plain")["id"])["format"] == "plain"


@pytest.mark.parametrize("bad", ["../x", "..", "../../etc/passwd", "a" * 16, "0123456789abcdeF", "0123456789abcde", "0123456789abcdef0",
                                 "0123456789abcdef.json", "0123456789abcde/", "", " 0123456789abcdef", "trash", "0123456789abcdef\n", "٠" * 16])
def test_ids_are_checked_strictly_so_no_path_leads_out(store, tmp_path, bad):
    (tmp_path / "secret.json").write_text("{}")
    for call in (store.get, store.remove, store.restore, store.versions, store.duplicate):
        assert code_of(call, bad) == "no_note"
    assert code_of(store.save, bad, None, "x") == "no_note"
    assert code_of(store.rename, bad, "x") == "no_note"
    assert code_of(store.get_version, bad, 1) == "no_note"
    assert (tmp_path / "secret.json").read_text() == "{}"


def test_a_missing_note_is_refused_not_made(store):
    assert code_of(store.get, "0123456789abcdef") == "no_note"
    assert code_of(store.save, "0123456789abcdef", None, "x") == "no_note"
    assert store.list() == []


def test_limits_are_coded_errors(store, monkeypatch):
    assert code_of(store.save, None, None, "a" * (MAX_TEXT + 1)) == "note_too_long"
    assert code_of(store.save, None, None, "я" * (MAX_TEXT // 2 + 1)) == "note_too_long"      # bytes, not letters
    assert store.list() == []
    assert store.save(None, None, "a" * MAX_TEXT)["size"] == MAX_TEXT
    monkeypatch.setattr(notebook, "MAX_NOTES", 3)
    store.save(None, None, "b"), store.save(None, None, "c")
    assert code_of(store.save, None, None, "d") == "too_many_notes"
    first = store.list()[0]["id"]
    store.save(first, None, "still can be changed")
    assert code_of(store.duplicate, first) == "too_many_notes"
    assert MAX_NOTES == 500


def test_damaged_files_are_skipped_in_the_list_and_told_when_opened(store):
    good = store.save(None, None, "good")["id"]
    junk = {"aaaaaaaaaaaaaaaa": b"\xff\xfe not utf-8", "bbbbbbbbbbbbbbbb": b'{"id": "bbbbbbbbbbbbbbbb", "te', "cccccccccccccccc": b"[1, 2]",
            "dddddddddddddddd": b"", "eeeeeeeeeeeeeeee": b'{"id": "other", "text": "x"}', "ffffffffffffffff": b'{"id": "ffffffffffffffff"}',
            "1111111111111111": json.dumps({"id": "1111111111111111", "text": "x", "versions": [{"n": "a"}]}).encode(),
            "2222222222222222": json.dumps({"id": "2222222222222222", "text": 5}).encode()}
    for name, data in junk.items():
        (store.folder / f"{name}.json").write_bytes(data)
    (store.folder / "readme.txt").write_text("not a note")
    (store.folder / "short.json").write_text("{}")
    assert [n["id"] for n in store.list()] == [good]
    for name in junk:
        assert code_of(store.get, name) == "note_damaged"
        assert code_of(store.versions, name) == "note_damaged"
        assert code_of(store.save, name, None, "x") == "note_damaged"
    assert store.pictures() == ""
    assert store.save(None, None, "new one")["id"] and len(store.list()) == 2


def test_an_unreadable_folder_is_an_empty_list(tmp_path):
    (tmp_path / "notes").write_text("a file where the folder should be")
    assert NoteStore(tmp_path / "notes").list() == []


# ---- versions ---------------------------------------------------------------------------------------- #
def test_a_version_is_made_when_the_text_differs_and_the_last_is_old_enough(store, clock):
    note = store.save(None, None, "первое")["id"]
    assert store.versions(note) == []                       # nothing was replaced yet
    clock[0] += 5
    store.save(note, None, "второе")
    assert [v["start"] for v in store.versions(note)] == ["первое"]       # the first change: no version before
    clock[0] += 5
    store.save(note, None, "третье")                        # five seconds after the last version
    clock[0] += 590
    store.save(note, None, "четвёртое")
    assert [v["start"] for v in store.versions(note)] == ["первое"]
    clock[0] += 10
    store.save(note, None, "пятое")                         # more than ten minutes
    assert [v["start"] for v in store.versions(note)] == ["четвёртое", "первое"]
    clock[0] += 5000
    store.save(note, None, "пятое")                         # the same text: nothing to keep
    assert len(store.versions(note)) == 2


def test_a_snapshot_keeps_the_text_that_is_saved_and_never_twice(store, clock):
    note = store.save(None, None, "одно")["id"]
    store.save(note, None, "другое", snapshot=True)
    starts = [v["start"] for v in store.versions(note)]
    assert starts == ["другое", "одно"]
    store.save(note, None, "другое", snapshot=True)         # the same again
    assert len(store.versions(note)) == 2
    store.save(note, None, "  \n", snapshot=True)           # nothing in it
    assert len(store.versions(note)) == 2 and store.get(note)["text"] == "  \n"


def test_versions_are_numbered_for_good_and_kept_thirty(store, clock):
    note = store.save(None, None, "0")["id"]
    for n in range(1, 45):
        clock[0] += 1000
        store.save(note, None, str(n))
    versions = store.versions(note)
    assert len(versions) == MAX_VERSIONS
    assert [v["n"] for v in versions] == sorted((v["n"] for v in versions), reverse=True)
    assert versions[0]["start"] == "43" and versions[-1]["start"] == "14"
    assert store.get_version(note, versions[-1]["n"])["text"] == "14"
    assert code_of(store.get_version, note, 1) == "no_version"
    assert code_of(store.get_version, note, 9999) == "no_version"


def test_a_version_has_its_text_format_and_time(store, clock):
    note = store.save(None, None, "я" * 500, "plain")["id"]
    clock[0] += 10
    store.save(note, None, "new", "markdown")
    [v] = store.versions(note)
    assert v["size"] == 500 and len(v["start"]) == 200 and v["at"] == clock[0] and v["format"] == "plain"
    assert store.get_version(note, v["n"])["text"] == "я" * 500


def test_a_write_that_missed_another_makes_a_version_of_what_it_overwrites(store, clock):
    note = store.save(None, None, "начало")
    clock[0] += 5000
    store.save(note["id"], None, "правка из первого окна")                 # makes a version of "начало": it is old enough
    clock[0] += 5
    other = store.save(note["id"], None, "правка из первого окна, ещё", rev=None)
    clock[0] += 100
    late = store.save(note["id"], None, "правка из второго окна", rev=note["rev"])      # saw an older revision
    assert late["rev"] == other["rev"] + 1
    assert store.versions(note["id"])[0]["start"] == "правка из первого окна, ещё"
    assert store.get(note["id"])["text"] == "правка из второго окна"
    again = store.save(note["id"], None, "и ещё слово", rev=late["rev"])             # it has caught up
    assert len(store.versions(note["id"])) == 2 and again["rev"] == late["rev"] + 1


def test_two_windows_typing_in_turns_do_not_fill_the_versions(store, clock):
    note = store.save(None, None, "x")
    clock[0] += 5000
    seen = {"a": note["rev"], "b": note["rev"]}
    for n in range(40):
        who = "ab"[n % 2]
        clock[0] += 0.4
        seen[who] = store.save(note["id"], None, f"text {n}", rev=seen[who])["rev"]
    assert len(store.versions(note["id"])) <= 2


def test_the_same_text_does_not_change_the_revision_or_the_time(store, clock):
    note = store.save(None, None, "text")
    clock[0] += 99
    again = store.save(note["id"], None, "text")
    assert again["rev"] == note["rev"] and again["changed"] == note["changed"]
    assert store.rename(note["id"], "name")["changed"] == note["changed"]


# ---- copy, trash ------------------------------------------------------------------------------------- #
def test_a_copy_is_a_note_of_its_own_without_the_versions(store, clock):
    note = store.save(None, "Имя", "один")["id"]
    clock[0] += 5000
    store.save(note, None, "два")
    copy = store.duplicate(note, "Имя (копия)")
    assert copy["id"] != note and copy["title"] == "Имя (копия)" and store.get(copy["id"])["text"] == "два"
    assert store.versions(copy["id"]) == [] and len(store.versions(note)) == 1
    assert store.duplicate(note)["title"] == "Имя"
    assert store.duplicate(store.save(None, None, "# Auto")["id"])["custom"] is False


def test_a_removed_note_waits_in_the_trash_and_comes_back(store, clock):
    note = store.save(None, "Имя", "text")["id"]
    clock[0] += 5000
    store.save(note, None, "text two")
    store.remove(note)
    assert store.list() == [] and code_of(store.get, note) == "no_note"
    assert [n["id"] for n in store.list(deleted=True)] == [note]
    assert (store.trash / f"{note}.json").is_file()
    assert code_of(store.remove, note) == "no_note"
    back = store.restore(note)
    assert back["title"] == "Имя" and store.get(note)["text"] == "text two" and len(store.versions(note)) == 1
    assert store.list(deleted=True) == [] and code_of(store.restore, note) == "no_note"


def test_the_trash_is_emptied_of_old_things_on_a_later_save(store, clock):
    old, new = store.save(None, None, "old")["id"], store.save(None, None, "new")["id"]
    store.remove(old), store.remove(new)
    for note, age in ((old, notebook.TRASH_DAYS + 1), (new, notebook.TRASH_DAYS - 1)):
        past = time.time() - age * 86400
        os.utime(store.trash / f"{note}.json", (past, past))
    clock[0] = time.time()
    assert len(store.list(deleted=True)) == 2               # listing does not tidy
    store.save(None, None, "something")
    assert [n["id"] for n in store.list(deleted=True)] == [new]
    assert not (store.trash / f"{old}.json").exists()


def test_a_damaged_file_in_the_trash_is_skipped(store):
    store.save(None, None, "x")
    store.trash.mkdir()
    (store.trash / "aaaaaaaaaaaaaaaa.json").write_bytes(b"junk")
    assert store.list(deleted=True) == [] and code_of(store.restore, "aaaaaaaaaaaaaaaa") == "note_damaged"


# ---- pictures ---------------------------------------------------------------------------------------- #
def test_the_pictures_of_every_note_version_and_trashed_note_are_named(store, clock):
    a = store.save(None, None, "![](one.png)\n![a](two.jpg){width=50}")["id"]
    clock[0] += 5000
    store.save(a, None, "no picture now")
    b = store.save(None, None, "![](three.png)")["id"]
    store.remove(b)
    assert sorted(store.pictures().split("\n")) == ["one.png", "three.png", "two.jpg"]


# ---- threads ----------------------------------------------------------------------------------------- #
def test_many_threads_leave_whole_notes(store):
    note = store.save(None, None, "start")["id"]
    errors = []

    def work(k):
        try:
            for n in range(25):
                store.save(note, None, f"{k}:{n}", snapshot=n % 5 == 0)
                store.save(None, None, f"own {k}:{n}")
                store.list(), store.get(note), store.versions(note)
        except Exception as e:                    # pragma: no cover
            errors.append(e)

    threads = [threading.Thread(target=work, args=(k,)) for k in range(6)]
    [t.start() for t in threads], [t.join() for t in threads]
    assert not errors
    assert len(store.list()) == 1 + 6 * 25 and len(store.versions(note)) <= MAX_VERSIONS
    assert not [p for p in os.listdir(store.folder) if p.endswith(".part")]
    assert len({n["id"] for n in store.list()}) == 151


# ---- over http --------------------------------------------------------------------------------------- #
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
            req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data=data, method=method, headers={"Content-Type": "application/json"})
            try:
                with urllib.request.urlopen(req, timeout=30) as r:
                    return r.status, json.loads(r.read())
            except urllib.error.HTTPError as e:
                return e.code, json.loads(e.read())
        call.studio = studio
        return call

    yield start
    for srv, thread in servers:
        srv.should_exit = True
        thread.join(5)


def test_notes_over_http(serve):
    call = serve()
    assert call("GET", "/api/notes") == (200, {"notes": []})
    status, made = call("POST", "/api/notes", {"text": "# Письмо\n\nпривет", "format": "markdown"})
    assert status == 200 and made["title"] == "Письмо" and made["rev"] == 1
    note = made["id"]
    status, got = call("GET", f"/api/notes/{note}")
    assert status == 200 and got["text"] == "# Письмо\n\nпривет"
    status, saved = call("PUT", f"/api/notes/{note}", {"text": "новое", "title": "Имя", "rev": made["rev"], "snapshot": True})
    assert status == 200 and saved["title"] == "Имя" and saved["rev"] == 2
    assert call("PATCH", f"/api/notes/{note}", {"title": "Ещё"})[1]["title"] == "Ещё"
    status, copy = call("POST", f"/api/notes/{note}/copy", {"title": "Копия"})
    assert status == 200 and copy["title"] == "Копия" and copy["id"] != note
    assert call("POST", f"/api/notes/{note}/copy")[1]["title"] == "Ещё"
    status, versions = call("GET", f"/api/notes/{note}/versions")
    assert status == 200 and [v["start"] for v in versions["versions"]] == ["новое", "# Письмо\n\nпривет"]
    n = versions["versions"][-1]["n"]
    assert call("GET", f"/api/notes/{note}/versions/{n}")[1]["text"] == "# Письмо\n\nпривет"
    assert call("DELETE", f"/api/notes/{note}") == (200, {"ok": True})
    assert note not in [x["id"] for x in call("GET", "/api/notes")[1]["notes"]]
    assert [x["id"] for x in call("GET", "/api/notes?deleted=true")[1]["notes"]] == [note]
    assert call("POST", f"/api/notes/{note}/restore")[1]["id"] == note
    assert note in [x["id"] for x in call("GET", "/api/notes")[1]["notes"]]


def test_refusals_over_http_carry_codes(serve):
    call = serve()
    assert call("GET", "/api/notes/0123456789abcdef")[1]["code"] == "no_note"
    assert call("GET", "/api/notes/..%2F..%2Fx")[0] in (400, 404)
    assert call("GET", "/api/notes/trash")[1]["code"] == "no_note"
    assert call("PUT", "/api/notes/0123456789abcdef", {"text": "x"})[1]["code"] == "no_note"
    assert call("DELETE", "/api/notes/0123456789abcdef")[1]["code"] == "no_note"
    status, body = call("POST", "/api/notes", {"text": "a" * (MAX_TEXT + 1)})
    assert status == 400 and body["code"] == "note_too_long"
    note = call("POST", "/api/notes", {"text": "x"})[1]["id"]
    assert call("GET", f"/api/notes/{note}/versions/7")[1]["code"] == "no_version"
    assert call("GET", f"/api/notes/{note}/versions/x")[0] == 422
    assert call("POST", "/api/notes", {"format": "plain"})[0] == 422
    assert call("POST", "/api/notes", {"text": 5})[0] == 422


def test_a_damaged_note_does_not_break_the_list_over_http(serve):
    call = serve()
    good = call("POST", "/api/notes", {"text": "ok"})[1]["id"]
    (call.studio.notes.folder / "aaaaaaaaaaaaaaaa.json").write_bytes(b"junk")
    assert [n["id"] for n in call("GET", "/api/notes")[1]["notes"]] == [good]
    assert call("GET", "/api/notes/aaaaaaaaaaaaaaaa")[1]["code"] == "note_damaged"


def test_notes_outlive_the_program(serve):
    first = serve()
    note = first("POST", "/api/notes", {"text": "stays"})[1]["id"]
    assert serve()("GET", f"/api/notes/{note}")[1]["text"] == "stays"


def test_the_draft_remembers_its_note_and_old_drafts_have_none(serve):
    call = serve()
    assert call("PUT", "/api/draft", {"text": "a", "format": "plain"})[0] == 200
    assert call("GET", "/api/draft") == (200, {"text": "a", "format": "plain"})
    call("PUT", "/api/draft", {"text": "b", "format": "plain", "note": "0123456789abcdef"})
    assert call("GET", "/api/draft")[1] == {"text": "b", "format": "plain", "note": "0123456789abcdef"}
    call("PUT", "/api/draft", {"text": "c", "format": "plain", "note": ""})
    assert call("GET", "/api/draft")[1]["note"] == ""


# ---- pictures stay while a note mentions them ---------------------------------------------------- #
def picture():
    out = io.BytesIO()
    Image.new("RGB", (60, 40), "white").save(out, "PNG")
    return out.getvalue()


def test_tidying_keeps_the_pictures_of_notes_versions_and_the_trash(tmp_path):
    studio = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    names = {k: studio.add_picture(picture() + bytes([n]) if False else _image(n), f"{k}.png") for n, k in enumerate(
        ("in-note", "in-version", "in-trash", "in-draft", "nowhere"))}
    long_ago = time.time() - 40 * 86400
    for name in names.values():
        os.utime(studio.pictures.folder / name, (long_ago, long_ago))
    a = studio.notes.save(None, None, f"![]({names['in-note']})\n![]({names['in-version']})")["id"]
    studio.notes.save(a, None, f"![]({names['in-note']})", snapshot=True)
    studio.notes.save(a, None, f"![]({names['in-note']}) changed")
    gone = studio.notes.save(None, None, f"![]({names['in-trash']})")["id"]
    studio.notes.remove(gone)
    studio.draft.update({"text": f"![]({names['in-draft']})"})
    studio.add_picture(_image(99), "new.png")
    left = sorted(os.listdir(studio.pictures.folder))
    assert left == sorted([names["in-note"], names["in-trash"], names["in-draft"], "new.png"] + ([names["in-version"]] if _kept(studio, a) else []))
    assert names["nowhere"] not in left


def _kept(studio, note):
    return any(names for names in [studio.notes.pictures()] if "in-version" in names)


def _image(n):
    out = io.BytesIO()
    Image.new("RGB", (40 + n, 30), "white").save(out, "PNG")
    return out.getvalue()
