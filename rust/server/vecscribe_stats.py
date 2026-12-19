#!/usr/bin/env python3
"""Takes the voluntary statistics of VecScribe and keeps them as counters, never as reports.

    vecscribe_stats.py serve --data FILE [--port 8787]    listens on this computer alone, behind an HTTPS server
    vecscribe_stats.py show --data FILE [--json]          what was counted, month by month

A report is taken apart as it arrives: so many programs of this version, so many of this country, so many sheets from
photos on this day. Which of them came together is not kept, nor is the address they came from. A counter older than a
year is deleted. This is what `packaging/legal` promises, so a change here may need a new edition of the policy.

Python 3.9 or later, nothing to install.
"""

import argparse
import contextlib
import datetime
import json
import re
import sqlite3
import sys
import threading
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer

PATH = "/v1"
LONGEST = 4096
MOST_READ = 16 * LONGEST
KEPT_DAYS = 365
# reports of a day beyond this are not counted: it is far more than there are programs, so somebody is making them up
MOST_A_DAY = 100_000
# different values of one kind in a day; what comes after is counted as "other"
MOST_VALUES = 300
MOST_SHEETS = 1000
AT_ONCE = 16
SOURCES = ("text", "document", "photo", "drawing")
SYSTEMS = ("macos", "windows", "linux")
PROCESSORS = ("aarch64", "x86_64")


class Refused(ValueError):
    """Not a report of VecScribe."""


def today():
    return datetime.datetime.now(datetime.timezone.utc).date()


def counters(body):
    """The counters a report adds to, as (kind, value, how much)."""
    try:
        report = json.loads(body)
    except (ValueError, RecursionError) as error:
        raise Refused("not JSON") from error
    if not isinstance(report, dict) or report.get("app") != "vecscribe" or report.get("v") != 1:
        raise Refused("not a report of VecScribe")

    def word(key, pattern):
        value = report.get(key)
        if value is None:
            return "unknown"
        return value if isinstance(value, str) and re.fullmatch(pattern, value) else "other"

    def one_of(key, known):
        value = report.get(key)
        return value if value in known else "other"

    told = {
        "version": word("version", r"[0-9]{1,3}\.[0-9]{1,3}\.[0-9]{1,3}"),
        "system": f"{one_of('os', SYSTEMS)} {one_of('arch', PROCESSORS)}",
        "language": word("language", r"[a-z]{2,3}"),
        "country": word("country", r"[A-Z]{2}"),
    }
    # "starts": programs that were opened on a day. "programs": those opened for the first time in a month, so that
    # their sum over the month is how many programs there are
    added = [(f"starts by {kind}", value, 1) for kind, value in told.items()]
    if report.get("month") is True:
        added += [(f"programs by {kind}", value, 1) for kind, value in told.items()]
    sheets = report.get("sheets")
    if isinstance(sheets, dict):
        for source in SOURCES:
            count = sheets.get(source)
            if type(count) is int and count > 0:
                added.append(("sheets", source, min(count, MOST_SHEETS)))
    return added


class Counters:
    """A day, a kind, a value and how many: there is no more in the file."""

    def __init__(self, path):
        self.lock = threading.Lock()
        self.db = sqlite3.connect(path, check_same_thread=False, isolation_level=None)
        # what is deleted is overwritten in the file too
        self.db.execute("PRAGMA secure_delete = ON")
        self.db.execute(
            "CREATE TABLE IF NOT EXISTS counters (day TEXT, kind TEXT, value TEXT, n INTEGER NOT NULL,"
            " PRIMARY KEY (day, kind, value)) WITHOUT ROWID"
        )
        self.cleaned = None

    def add(self, added, day):
        """False when too much was counted on this day already."""
        with self.lock:
            self.forget_old(day)
            self.db.execute("BEGIN IMMEDIATE")
            try:
                counted = self.add_all(added, day.isoformat())
                self.db.execute("COMMIT")
            except BaseException:
                self.db.execute("ROLLBACK")
                raise
            return counted

    def add_all(self, added, day):
        one = "SELECT COALESCE(SUM(n), 0) FROM counters WHERE day = ? AND kind = 'starts by system'"
        if self.db.execute(one, (day,)).fetchone()[0] >= MOST_A_DAY:
            return False
        for kind, value, n in added:
            known = self.db.execute("SELECT 1 FROM counters WHERE day = ? AND kind = ? AND value = ?", (day, kind, value))
            if known.fetchone() is None:
                values = self.db.execute("SELECT COUNT(*) FROM counters WHERE day = ? AND kind = ?", (day, kind))
                if values.fetchone()[0] >= MOST_VALUES:
                    value = "other"
            self.db.execute(
                "INSERT INTO counters VALUES (?, ?, ?, ?) ON CONFLICT (day, kind, value) DO UPDATE SET n = n + excluded.n",
                (day, kind, value, n),
            )
        return True

    def forget_old(self, day):
        if self.cleaned != day:
            self.db.execute("DELETE FROM counters WHERE day < ?", ((day - datetime.timedelta(days=KEPT_DAYS)).isoformat(),))
            self.cleaned = day


class Handler(BaseHTTPRequestHandler):
    """One report a connection. Nothing is written about who sends it."""

    timeout = 10
    server_version = "VecScribe"
    sys_version = ""

    def do_POST(self):
        length = self.headers.get("Content-Length", "")
        if not re.fullmatch(r"[0-9]{1,9}", length):
            return self.answer(411)
        # read to the end before any answer: a connection closed over unread bytes is reset, and the answer lost
        body = self.rfile.read(min(int(length), MOST_READ))
        if len(body) < min(int(length), MOST_READ):
            return None
        if self.path != PATH:
            return self.answer(404)
        if int(length) > LONGEST:
            return self.answer(413)
        try:
            added = counters(body)
        except Refused:
            return self.answer(400)
        if not self.server.places.acquire(timeout=self.timeout):
            return self.answer(503)
        try:
            return self.answer(204 if self.server.counters.add(added, today()) else 429)
        finally:
            self.server.places.release()

    def answer(self, status):
        self.send_response_only(status)
        if status != 204:
            self.send_header("Content-Length", "0")
        self.send_header("Connection", "close")
        self.end_headers()

    def send_error(self, code, message=None, explain=None):
        self.close_connection = True
        self.answer(code)

    def log_message(self, format, *args):
        pass


class Server(ThreadingHTTPServer):
    daemon_threads = True
    request_queue_size = 64

    def __init__(self, address, counted):
        self.counters = counted
        self.places = threading.BoundedSemaphore(AT_ONCE)
        super().__init__(address, Handler)

    def handle_error(self, request, client_address):
        # the usual one names the address and shows what was being read
        kind = sys.exc_info()[0]
        if kind is not None and not issubclass(kind, (ConnectionError, TimeoutError)):
            print(f"error: {kind.__name__}", file=sys.stderr, flush=True)


def serve(path, port):
    counted = Counters(path)
    counted.forget_old(today())
    # no other computer reaches it: the HTTPS server in front of it runs on this one
    with Server(("127.0.0.1", port), counted) as server:
        print(f"counting on 127.0.0.1:{server.server_port}{PATH}", flush=True)
        with contextlib.suppress(KeyboardInterrupt):
            server.serve_forever()


def months(path):
    """{month: {kind: {value: n}}}, the newest month first."""
    with contextlib.closing(sqlite3.connect(f"file:{path}?mode=ro", uri=True)) as db:
        rows = db.execute(
            "SELECT substr(day, 1, 7), kind, value, SUM(n) FROM counters GROUP BY 1, 2, 3 ORDER BY 1 DESC, 2, 4 DESC, 3"
        )
        found = {}
        for month, kind, value, n in rows:
            found.setdefault(month, {}).setdefault(kind, {})[value] = n
        return found


def show(path, as_json):
    found = months(path)
    if as_json:
        print(json.dumps(found, ensure_ascii=False, indent=2))
        return
    if not found:
        print("Пока ничего не пришло")
    names = [("programs by version", "Версии"), ("programs by system", "Системы"), ("programs by language", "Языки"),
             ("programs by country", "Страны"), ("sheets", "Листы")]  # fmt: skip
    sources = {"text": "текст", "document": "документ", "photo": "фото", "drawing": "чертёж"}
    others = {"other": "другое", "unknown": "неизвестно"}
    for month, kinds in found.items():
        programs = sum(kinds.get("programs by system", {}).values())
        starts = sum(kinds.get("starts by system", {}).values())
        print(f"{month}: программ {programs}, дней с программой {starts}, листов {sum(kinds.get('sheets', {}).values())}")
        for kind, name in names:
            if kind in kinds:
                told = (f"{sources.get(v, others.get(v, v))} {n}" for v, n in kinds[kind].items())
                print(f"  {name}: {', '.join(told)}")


def main(args=None):
    parser = argparse.ArgumentParser(description="Voluntary statistics of VecScribe, kept as counters.")
    commands = parser.add_subparsers(dest="command", required=True)
    serving = commands.add_parser("serve", help="take reports on this computer")
    serving.add_argument("--port", type=int, default=8787)
    showing = commands.add_parser("show", help="print what was counted")
    showing.add_argument("--json", action="store_true")
    for command in (serving, showing):
        command.add_argument("--data", required=True, metavar="FILE")
    asked = parser.parse_args(args)
    if asked.command == "serve":
        serve(asked.data, asked.port)
    else:
        show(asked.data, asked.json)


if __name__ == "__main__":
    main()
