"""The application, its HTTP API and its command line (simulator only)."""

import io
import json
import socket
import threading
import time
import urllib.error
import urllib.request
from pathlib import Path

import pytest

from vecscribe import __version__, cli, update
from vecscribe.device.grbl import ControllerError
from vecscribe.device.guard import NotReadyError
from vecscribe.geometry import OutOfBoundsError
from vecscribe.profile import ProfileStore, _own_home
from vecscribe.studio import Studio, StudioError


@pytest.fixture
def studio(tmp_path):
    s = Studio(profiles=ProfileStore(tmp_path / "p.json"))
    yield s
    s.job_control("cancel")
    if s._job:
        s._job.join(20)
    s.disconnect()


def finish(studio, timeout=30):
    studio._job.join(timeout)
    return studio.job_status()


def test_note_to_paper_on_the_simulator(studio):
    note = studio.note_text("# Тема\n\nТекст лекции.", sheet="spiral-a4")
    p = studio.program(note.sheets[0], note.spec.width, note.spec.height)
    studio.connect("mock")
    with pytest.raises(NotReadyError):
        studio.draw(p.gcode)
    studio.command("zero")
    studio.draw(p.gcode, "sheet 1")
    st = finish(studio)
    assert st.state == "done" and st.label == "sheet 1" and st.estimate > 0
    # the simulator's pen went exactly over the laid-out ink
    z_down = studio.profiles.get().pen.z_down
    down = [(x, y) for x, y, z, _ in studio.controller.link.transport.trace if z == z_down]
    xs = [x for s in note.sheets[0] for x, _ in s]
    assert min(x for x, _ in down) == pytest.approx(min(xs), abs=0.06)
    assert max(x for x, _ in down) == pytest.approx(max(xs), abs=0.06)


def test_program_matches_the_sheet_for_every_wiring(studio):
    for corner, x_dir, y_dir in [("top-left", "right", "down"), ("bottom-left", "right", "up"),
                                 ("top-right", "down", "left"), ("bottom-right", "up", "right")]:
        studio.update_profile({"axes": {"corner": corner, "x_dir": x_dir, "y_dir": y_dir}})
        from vecscribe.plotting import program_to_sheet
        p = studio.program([[(10, 20), (40, 20), (40, 60)]], 165, 205)
        strokes = program_to_sheet(p.gcode, 165, 205, studio.profiles.get())
        assert sorted(tuple(round(c, 2) for c in q) for s in strokes for q in s.points) == [
            (10, 20), (40, 20), (40, 60)]


def test_ink_follows_the_program_line_by_line(studio):
    p = studio.program([[(10, 10), (20, 10), (20, 20)], [(50, 50)]], 165, 205)
    lines = p.gcode.splitlines()
    first, dot = studio.ink(p.gcode, 165, 205)
    assert first[2:] == [10, 10, 20, 10, 20, 20] and dot[2:] == [50, 50]
    assert lines[first[0] - 1].startswith("G1Z2") and lines[first[1] - 1] == "X20Y20"
    assert first[1] < dot[0]


def test_notebook_on_a_small_plotter(studio):
    """145x190 mm of travel, a 165x205 mm notebook."""
    studio.update_profile({"travel_x": 143, "travel_y": 188})
    note = studio.note_text("# Тема\n\n" + "Слово за словом на листе. " * 80)
    assert note.reach == (0, 0, 143, 188) and len(note.sheets) > 1
    for sheet in note.sheets:
        studio.program(sheet, 165, 205)      # nothing is out of reach
    with pytest.raises(OutOfBoundsError):
        studio.program([[(10, 10), (150, 10)]], 165, 205)
    studio.connect("mock")
    studio.command("zero")
    studio.trace_outline(165, 205)
    assert finish(studio).state == "done"
    trace = studio.controller.link.transport.trace
    assert max(x for x, *_ in trace) == 143 and max(y for _, y, *_ in trace) == 188


def test_changing_the_corner_clears_the_zero(studio):
    studio.connect("mock")
    studio.command("zero")
    studio.update_profile({"motion": {"draw_feed": 1500}})
    assert studio.status()["readiness"]["origin"]
    studio.update_profile({"axes": {"corner": "bottom-left"}})
    assert not studio.status()["readiness"]["origin"]


def test_commands_are_refused_while_drawing(studio):
    studio.connect("demo")
    studio.command("zero")
    note = studio.note_text("Текст " * 50)
    studio.draw(studio.program(note.sheets[0], 165, 205).gcode)
    for call in (lambda: studio.command("jog", dx=1), lambda: studio.draw("G21"),
                 lambda: studio.update_profile({}), studio.disconnect, lambda: studio.connect("mock")):
        with pytest.raises(StudioError) as e:
            call()
        assert e.value.code == "busy"
    studio.job_control("cancel")
    assert finish(studio).state == "cancelled"


def test_stop_works_with_and_without_a_job(studio):
    studio.connect("demo")
    studio.command("zero")
    note = studio.note_text("Текст " * 50)
    studio.draw(studio.program(note.sheets[0], 165, 205).gcode)
    time.sleep(0.8)
    studio.command("stop")
    assert finish(studio).state == "stopped"
    st = studio.status()
    assert st["stopped"] and not st["readiness"]["origin"]
    studio.command("unlock")
    assert not studio.status()["stopped"]
    studio.command("stop")
    assert studio.status()["stopped"]


# ---- changes during a pause ---------------------------------------------------------- #
PAUSE_STROKES = [[(x, y), (x + 4, y), (x + 4, y + 4)] for y in range(20, 60, 10) for x in range(20, 80, 8)]


def paused_sheet(studio, drawn=5):
    studio.connect("demo")
    studio.command("zero")
    p = studio.program(PAUSE_STROKES, 140, 180, optimize=False)
    studio.draw(p.gcode, "sheet 1", 140, 180)
    wait_until(lambda: studio.job_status().drawn >= drawn)
    studio.job_control("pause")
    wait_until(lambda: studio.job_status().state == "paused")
    return studio.controller.link.transport


def wait_until(cond, timeout=20):
    deadline = time.monotonic() + timeout
    while not cond():
        assert time.monotonic() < deadline
        time.sleep(0.02)


def pen_path(trace, down):
    points = [(x, y) for x, y, z, _ in trace if z == down]
    return [p for n, p in enumerate(points) if not n or points[n - 1] != p]


def test_pen_and_speeds_can_be_changed_during_a_pause(studio):
    sim = paused_sheet(studio)
    drawn, before = studio.job_status().drawn, len(sim.trace)
    assert 0 < drawn < len(PAUSE_STROKES)
    n = len(sim.received_lines)
    studio.update_profile({"pen": {"z_down": 3.5, "delay_down": 0.07}, "motion": {"draw_feed": 1234}})
    studio.job_control("resume")
    st = finish(studio, 60)
    assert st.state == "done" and st.drawn == st.strokes == len(PAUSE_STROKES) and st.sent == st.total
    flat = [tuple(float(v) for v in p) for s in PAUSE_STROKES for p in s]
    assert pen_path(sim.trace[:before], 2.0) + pen_path(sim.trace[before:], 3.5) == flat
    rest = sim.received_lines[n:]
    assert any("F1234" in line for line in rest) and not any("F2000" in line for line in rest)
    assert "G4P0.07" in rest and "G1Z2F500" not in rest


def test_axes_can_be_changed_during_a_pause_but_need_a_new_zero(studio):
    sim = paused_sheet(studio)
    drawn = studio.job_status().drawn
    studio.update_profile({"axes": {"x_dir": "left", "y_dir": "down"}})
    with pytest.raises(NotReadyError) as e:
        studio.job_control("resume")
    assert e.value.code == "origin" and studio.job_status().state == "paused"
    studio.command("zero")
    before = len(sim.trace)
    studio.job_control("resume")
    assert finish(studio, 60).state == "done"
    assert pen_path(sim.trace[before:], 2.0) == [(-float(x), float(y)) for s in PAUSE_STROKES[drawn:] for x, y in s]


def test_a_pause_lets_the_carriage_be_moved_and_zeroed(studio):
    sim = paused_sheet(studio)
    drawn = studio.job_status().drawn
    studio.command("pen_down")
    studio.command("pen_up")
    studio.command("jog_page", direction="right", value=3)
    studio.position()
    studio.command("zero")                          # the sheet has slipped
    before = len(sim.trace)
    studio.job_control("resume")
    assert finish(studio, 60).state == "done"
    assert pen_path(sim.trace[before:], 2.0) == [tuple(map(float, p)) for s in PAUSE_STROKES[drawn:] for p in s]


def test_a_rest_that_no_longer_fits_stays_paused(studio):
    paused_sheet(studio)
    studio.update_profile({"travel_x": 40})
    with pytest.raises(OutOfBoundsError):
        studio.job_control("resume")
    assert studio.job_status().state == "paused"
    studio.update_profile({"travel_x": 140})
    studio.job_control("resume")
    assert finish(studio, 60).state == "done"


def test_a_paused_sheet_is_still_a_job(studio):
    paused_sheet(studio)
    program = studio.program([[(1, 1), (5, 5)]], 140, 180)
    for refused in (lambda: studio.draw(program.gcode), lambda: studio.trace_outline(140, 180),
                    lambda: studio.connect("mock"), studio.disconnect, studio.release):
        with pytest.raises(StudioError) as e:
            refused()
        assert e.value.code == "busy"
    ink = studio.job_ink()
    assert ink["id"] == studio.job_status().id and len(ink["strokes"]) == len(PAUSE_STROKES)
    assert ink["strokes"][0] == [20, 20, 24, 20, 24, 24]


def test_nothing_is_changed_while_the_plotter_writes(studio):
    paused_sheet(studio)
    studio.job_control("resume")
    for refused in (lambda: studio.update_profile({"pen": {"z_down": 3}}), lambda: studio.command("pen_up"),
                    lambda: studio.command("jog", dx=1), studio.position):
        with pytest.raises(StudioError) as e:
            refused()
        assert e.value.code == "busy"


def test_a_stop_during_a_pause(studio):
    sim = paused_sheet(studio)
    studio.command("stop")
    assert finish(studio).state == "stopped"
    lines = len(sim.received_lines)
    studio.job_control("resume")
    time.sleep(0.3)
    assert len(sim.received_lines) == lines


def test_cancel_after_the_axes_were_changed_does_not_drive_home(studio):
    sim = paused_sheet(studio)
    where = sim.mpos[:2]
    studio.update_profile({"axes": {"x_dir": "left"}})
    studio.job_control("cancel")
    assert finish(studio).state == "cancelled" and sim.mpos[:2] == where


def test_an_outline_is_held_where_it_is_and_cannot_be_changed(studio):
    studio.connect("demo")
    studio.command("zero")
    studio.trace_outline(140, 180)
    wait_until(lambda: studio.controller.link.transport.mpos[0] > 5)
    studio.job_control("pause")
    assert studio.job_status().state == "held"
    for refused in (lambda: studio.update_profile({"travel_x": 50}), lambda: studio.command("pen_up")):
        with pytest.raises(StudioError):
            refused()
    studio.job_control("resume")
    assert finish(studio, 60).state == "done"
    assert studio.controller.link.transport.mpos[:2] == [0.0, 0.0]


def test_only_real_ports_are_remembered(studio):
    studio.connect("mock")
    assert studio.profiles.get().link.port == "" and studio.profiles.get().original_g54 is None


class _PortInfo:
    def __init__(self, device, description="n/a", vid=None):
        self.device, self.description, self.vid = device, description, vid


def _plugged(monkeypatch, *infos):
    monkeypatch.setattr("serial.tools.list_ports.comports", lambda: list(infos))


def test_usb_ports_come_before_the_mainboard_port(studio, monkeypatch):
    _plugged(monkeypatch, _PortInfo("COM1", "Communications Port (COM1)"),
             _PortInfo("COM3", "USB-SERIAL CH340 (COM3)", 0x1A86))
    assert studio.ports() == [{"port": "COM3", "name": "USB-SERIAL CH340"},
                              {"port": "COM1", "name": "Communications Port"},
                              {"port": "demo", "name": ""}]


def test_the_saved_port_comes_first_even_unplugged(studio, monkeypatch):
    studio.profiles.update({"link": {"port": "COM1"}})
    _plugged(monkeypatch, _PortInfo("COM3", "COM3", 0x1A86), _PortInfo("COM1"))
    assert [p["port"] for p in studio.ports()] == ["COM1", "COM3", "demo"]
    studio.profiles.update({"link": {"port": "socket://host:7000"}})
    assert [p["port"] for p in studio.ports()] == ["socket://host:7000", "COM3", "COM1", "demo"]


@pytest.mark.parametrize("reason, code", [
    ("could not open port 'COM3': PermissionError(13, 'Отказано в доступе.', None, 5)", "port_busy"),
    ("could not open port 'COM3': FileNotFoundError(2, 'Не удается найти файл', None, 2)", "port_missing"),
    ("could not open port 'COM3': OSError(22, 'wrong baud rate')", None)])
def test_why_a_port_does_not_open(studio, monkeypatch, reason, code):
    import serial

    def refuse(self):
        raise serial.SerialException(reason)
    monkeypatch.setattr(serial.Serial, "open", refuse)
    with pytest.raises(ControllerError, match="COM3") as e:
        studio.connect("COM3")
    assert e.value.code == code


def test_unknown_actions_are_refused(studio):
    with pytest.raises(StudioError) as e:
        studio.command("jog")
    assert e.value.code == "no_device"
    studio.connect("mock")
    with pytest.raises(StudioError):
        studio.command("format_disk")


# ---- command line ------------------------------------------------------------------- #
def test_dry_run_writes_gcode_and_preview_without_a_port(tmp_path, monkeypatch, capsys):
    src = tmp_path / "lecture.md"
    src.write_text("# Тема\n\n" + "Слово за словом. " * 60, "utf-8")
    monkeypatch.setattr(Studio, "connect", lambda *a, **k: pytest.fail("dry run touched the port"))
    assert cli.main(["write", str(src), "--dry-run", "--out", str(tmp_path / "o"),
                     "--set", "line_step=5", "--set", "x_height=2"]) == 0
    assert (tmp_path / "o" / "lecture-1.gcode").read_text().startswith("G21\nG90\n")
    assert (tmp_path / "o" / "lecture-1.png").read_bytes().startswith(b"\x89PNG")
    assert "strokes" in capsys.readouterr().out


@pytest.mark.parametrize("argv", [
    ["write", "--text", "т", "--set", "nonsense=1", "--dry-run"],
    ["write", "--text", "т", "--set", "width=2", "--dry-run"],
    ["write", "--text", "т", "--font", "../x", "--dry-run"],
    ["write", "/no/such/file.md", "--dry-run"],
    ["write", "--text", "т"],                      # no port configured
    ["write", "--text", "т", "--port", "mock"],    # nobody to confirm
    ["profile", "--set", "pen.z_down=99"],
    ["query", "--port", "/dev/does-not-exist"],
])
def test_errors_are_reported_plainly(tmp_path, monkeypatch, capsys, argv):
    monkeypatch.chdir(tmp_path)
    assert cli.main(argv) == 1
    assert capsys.readouterr().err.startswith("error: ")


def test_a_busy_port_is_skipped():
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        s.listen()
        taken = s.getsockname()[1]
        assert cli._free_port("127.0.0.1", taken) == taken + 1 or cli._free_port("127.0.0.1", taken) > taken


def test_profile_query_and_fonts(capsys):
    assert cli.main(["profile", "--set", "pen.z_down=3.5", "--set", "axes.corner=bottom-left"]) == 0
    assert '"z_down": 3.5' in capsys.readouterr().out
    assert cli.main(["query", "--port", "mock"]) == 0
    out = capsys.readouterr().out
    assert "1.3a.20221114" in out and "$130=300" in out
    assert cli.main(["fonts"]) == 0 and "caveat" in capsys.readouterr().out


# ---- http ------------------------------------------------------------------------------ #
@pytest.fixture
def http():
    import uvicorn
    from vecscribe.server import create_app
    with socket.socket() as s:
        s.bind(("127.0.0.1", 0))
        port = s.getsockname()[1]
    srv = uvicorn.Server(uvicorn.Config(create_app(), host="127.0.0.1", port=port, log_level="error"))
    t = threading.Thread(target=srv.run, daemon=True)
    t.start()
    while not srv.started:
        time.sleep(0.01)

    def call(method, path, body=None, raw=None, **headers):
        data = raw if raw is not None else json.dumps(body).encode() if body is not None else None
        headers = {"Content-Type": "application/json", **{k.replace("_", "-"): v for k, v in headers.items()}}
        req = urllib.request.Request(f"http://127.0.0.1:{port}{path}", data=data, method=method, headers=headers)
        try:
            with urllib.request.urlopen(req, timeout=30) as r:
                payload = r.read()
                is_json = r.headers["Content-Type"].startswith("application/json")
                return r.status, json.loads(payload) if is_json else payload
        except urllib.error.HTTPError as e:
            return e.code, json.loads(e.read())
    call.port = port
    yield call
    srv.should_exit = True
    t.join(5)


def test_an_update_never_meets_a_cached_script(http):
    for path in ("/", "/app.js", "/api/status"):
        with urllib.request.urlopen(f"http://127.0.0.1:{http.port}{path}", timeout=30) as r:
            assert r.headers["Cache-Control"] == "no-cache"
    page = http("GET", "/")[1].decode()
    source = (Path(update.__file__).parent / "web" / "index.html").read_text("utf-8")
    assert page.count(f"?v={__version__}") == source.count("?v=dev") > 8 and "?v=dev" not in page


def test_updates_over_http(http, monkeypatch):
    monkeypatch.setattr(update, "fetch_release", lambda wanted: pytest.fail("asked GitHub"))
    http("PATCH", "/api/preferences", {"checkUpdates": False})
    status, u = http("GET", "/api/update")
    assert status == 200 and u["current"] == __version__ and not u["available"]
    release = update.Release("99.0.0", update.PROJECT, update.Asset("x", update.PROJECT, 1, "a" * 64))
    monkeypatch.setattr(update, "fetch_release", lambda wanted: release)
    status, u = http("POST", "/api/update/check")
    assert status == 200 and u["available"] and not u["can_install"]     # run by Python, not a build
    assert http("POST", "/api/update/install") == (400, {"error": "there is nothing to install", "code": "update_none"})
    assert http("POST", "/api/update/install", Origin="https://evil.example")[0] == 403


def test_the_former_settings_are_taken_over_once(tmp_path):
    former, home = tmp_path / ".plotscribe", tmp_path / ".vecscribe"
    (former / "fonts").mkdir(parents=True)
    (former / "fonts" / "mine.strokefont").write_text("{}")
    ProfileStore(former / "profile.json").update({"travel_x": 143, "pen": {"calibrated": True}})
    assert _own_home(tmp_path) == home
    assert ProfileStore(home / "profile.json").get().travel_x == 143 and (home / "fonts" / "mine.strokefont").exists()
    ProfileStore(home / "profile.json").update({"travel_x": 150})
    assert _own_home(tmp_path) == home and ProfileStore(home / "profile.json").get().travel_x == 150
    assert ProfileStore(former / "profile.json").get().travel_x == 143      # the old program still works
    assert sorted(p.name for p in tmp_path.iterdir()) == [".plotscribe", ".vecscribe"]


def test_a_new_user_has_nothing_to_take_over(tmp_path):
    assert _own_home(tmp_path) == tmp_path / ".vecscribe" and not list(tmp_path.iterdir())


def test_settings_that_cannot_be_copied_stay_in_use(tmp_path, monkeypatch):
    (tmp_path / ".plotscribe").mkdir()
    monkeypatch.setattr("vecscribe.profile.shutil.copytree", lambda *a: (_ for _ in ()).throw(OSError("disk full")))
    assert _own_home(tmp_path) == tmp_path / ".plotscribe"


def test_the_successor_waits_for_the_port():
    s = socket.socket()
    s.bind(("127.0.0.1", 0))
    s.listen()
    port = s.getsockname()[1]
    threading.Timer(0.7, s.close).start()
    began = time.monotonic()
    cli._wait_for_port("127.0.0.1", port)
    assert 0.4 < time.monotonic() - began < 10 and cli._free_port("127.0.0.1", port) == port


def multipart(filename, data, options):
    b = "x-boundary-x"
    body = (f'--{b}\r\nContent-Disposition: form-data; name="options"\r\n\r\n{json.dumps(options)}\r\n'
            f'--{b}\r\nContent-Disposition: form-data; name="file"; filename="{filename}"\r\n\r\n'
            ).encode() + data + f"\r\n--{b}--\r\n".encode()
    return {"raw": body, "Content_Type": f"multipart/form-data; boundary={b}"}


def test_http_note_to_program(http):
    status, page = http("GET", "/")
    assert status == 200 and b"VecScribe" in page
    assert {s["name"] for s in http("GET", "/api/presets")[1]["sheets"]} >= {"notebook", "a4"}
    status, note = http("POST", "/api/note", {"text": "Привет", "overrides": {"width": 170},
                                              "style": {"x_height": 3}})
    assert status == 200 and note["width"] == 170 and note["grid"]["cell"] == 5
    status, p = http("POST", "/api/program", {"strokes": note["sheets"][0], "width": 170, "height": 205})
    assert status == 200 and p["report"]["strokes"] > 3
    assert http("POST", "/api/program", {"strokes": [[1.0]], "width": 9, "height": 9})[0] == 400


def test_http_files_and_fonts(http):
    status, note = http("POST", "/api/note/file", **multipart("l.md", "# Тема\nтекст".encode(), {"sheet": "a5"}))
    assert status == 200 and note["width"] == 148 and note["sheets"][0]
    for name, options in (("l.exe", {}), ("l.md", {"trace": True}), ("l.md", {"sheet": "zzz"}),
                          ("l.md", {"pages": "a-b"}), ("l.pdf", {}), ("l.md", [])):
        status, err = http("POST", "/api/note/file", **multipart(name, b"text", options))
        assert status == 400 and err["error"], name
    assert http("POST", "/api/fonts", **multipart("x.ttf", b"nope", {}))[0] == 400
    assert http("DELETE", "/api/fonts/caveat")[0] == 400


SVG_PART = (b'<svg xmlns="http://www.w3.org/2000/svg" width="300mm" height="90mm" viewBox="0 0 300 90">'
            b'<rect x="0" y="0" width="300" height="90" fill="none" stroke="black"/></svg>')


def test_http_drawings(http):
    status, note = http("POST", "/api/note/file", **multipart("p.svg", SVG_PART, {"drawing": {"scale": 0.5, "thick": False}}))
    assert status == 200 and note["scale"] == 0.5 and note["sheets"][0] and not note["missing"]
    status, note = http("POST", "/api/note/file", **multipart("p.svg", SVG_PART, {}))
    assert status == 200 and 0.4 < note["scale"] < 0.7
    status, err = http("POST", "/api/note/file", **multipart("p.svg", SVG_PART, {"drawing": {"scale": 1}}))
    assert status == 400 and err["code"] == "drawing_large" and err["values"]["size"] == "300×90"
    for options in ({"drawing": [1]}, {"drawing": {"rotate": 1}}):
        assert http("POST", "/api/note/file", **multipart("p.svg", SVG_PART, options))[0] == 400
    assert http("POST", "/api/note", {"text": "x"})[1]["scale"] is None


def test_http_files_become_text(http):
    status, r = http("POST", "/api/file/text", **multipart("a.csv", "имя;цена\nболт;1,5\nгайка;2".encode(), {}))
    assert status == 200 and r["format"] == "markdown" and "| болт | 1,5 |" in r["text"]
    status, note = http("POST", "/api/note", {"text": r["text"], "format": r["format"]})
    assert status == 200 and len(note["sheets"][0]) > 20
    assert http("POST", "/api/file/text", **multipart("a.txt", "просто".encode(), {}))[1] == {"text": "просто", "format": "plain"}
    status, err = http("POST", "/api/file/text", **multipart("a.xls", b"x", {}))
    assert status == 400 and err["code"] == "file_old" and err["values"] == {"ext": ".xls"}


def test_http_reads_the_text_of_a_photo(http, monkeypatch):
    from vecscribe.document import scan
    monkeypatch.setattr(scan, "_recognise", lambda image: [scan.Line("Ток течёт", 10, 10, 90, 30)])
    assert http("POST", "/api/photo/text", **multipart("a.png", png(), {}))[1] == {"text": "Ток течёт"}
    monkeypatch.setattr(scan, "_recognise", lambda image: [])
    status, err = http("POST", "/api/photo/text", **multipart("a.png", png(), {}))
    assert status == 400 and err["code"] == "text_none"
    assert http("POST", "/api/photo/text", **multipart("a.png", b"no photo", {}))[1]["code"] == "photo_unreadable"


def png():
    from PIL import Image
    out = io.BytesIO()
    Image.new("L", (200, 100), 255).save(out, "PNG")
    return out.getvalue()


def test_http_preferences_are_kept_and_bounded(http):
    assert http("PATCH", "/api/preferences", {"font": "caveat"})[1]["font"] == "caveat"
    assert http("PATCH", "/api/preferences", {"lang": "ru"})[1] == {"font": "caveat", "lang": "ru"}
    assert http("PATCH", "/api/preferences", {"x": "y" * 70000})[0] == 400
    assert http("GET", "/api/preferences")[1] == {"font": "caveat", "lang": "ru"}


def test_http_refusals_carry_codes(http):
    assert http("POST", "/api/command", {"action": "pen_up"})[1]["code"] == "no_device"
    assert http("POST", "/api/connect", {"port": "mock"})[0] == 200
    status, err = http("POST", "/api/draw", {"gcode": "G21"})
    assert (status, err["code"]) == (400, "origin")
    assert http("POST", "/api/command", {"action": "zero"})[0] == 200
    status, err = http("POST", "/api/draw", {"gcode": "G21\nG90\nG1Z0F500\nG0X999Y0"})
    assert (status, err["code"]) == (400, "UnsafeProgramError")
    assert http("PATCH", "/api/profile", {"pen": {"z_down": 50}})[0] == 400
    assert http("PATCH", "/api/profile", {"pen": {"z_down": 4}})[1]["pen"]["z_down"] == 4
    assert http("POST", "/api/job/explode")[0] == 400
    assert http("GET", "/api/status")[1]["job"]["state"] == "idle"


def test_other_sites_cannot_drive_the_plotter(http):
    assert http("POST", "/api/job/cancel", Origin="https://evil.example")[0] == 403
    assert http("POST", "/api/connect", {"port": "mock"}, Origin="null")[0] == 403
    assert http("POST", "/api/job/cancel", Origin=f"http://127.0.0.1:{http.port + 1}")[0] == 403
    assert http("GET", "/api/status", Host="evil.example")[0] == 403       # DNS rebinding
    assert http("POST", "/api/job/cancel", Origin=f"http://127.0.0.1:{http.port}")[0] == 200
    assert http("GET", "/api/status", Host=f"localhost:{http.port}")[0] == 200
