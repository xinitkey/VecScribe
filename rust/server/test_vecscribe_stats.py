"""python3 -m unittest, in this folder."""

import contextlib
import datetime
import http.client
import io
import json
import pathlib
import socket
import sqlite3
import tempfile
import threading
import unittest

import vecscribe_stats as stats

# as `Usage::next` in crates/app/src/stats.rs makes it
REPORT = {
    "app": "vecscribe", "v": 1, "version": "0.3.12", "os": "macos", "arch": "aarch64", "language": "ru", "country": "DE",
    "month": True, "sheets": {"photo": 1, "text": 4},
}  # fmt: skip


def body(**changed):
    return json.dumps({**REPORT, **changed}).encode()


class Reports(unittest.TestCase):
    def test_a_report_is_taken_apart(self):
        added = stats.counters(body())
        self.assertIn(("starts by country", "DE", 1), added)
        self.assertIn(("programs by system", "macos aarch64", 1), added)
        self.assertEqual([a for a in added if a[0] == "sheets"], [("sheets", "text", 4), ("sheets", "photo", 1)])
        self.assertFalse([a for a in stats.counters(body(month=False)) if a[0].startswith("programs")])

    def test_what_is_not_known_is_not_kept(self):
        strange = {
            "version": "<script>", "os": "my computer", "arch": "x", "language": "Иван", "country": "Germany",
            "name": "Иван", "sheets": {"text": -1, "photo": True, "drawing": "7", "document": 10**9, "diary": 5},
        }  # fmt: skip
        added = stats.counters(body(**strange))
        self.assertEqual({value for _, value, _ in added}, {"other", "other other", "document"})
        self.assertEqual([n for kind, _, n in added if kind == "sheets"], [stats.MOST_SHEETS])
        self.assertIn(("starts by country", "unknown", 1), stats.counters(body(country=None)))

    def test_other_things_are_refused(self):
        for bad in (b"", b"{", b"[]", b"7", b"{}", b"\xff\xfe", b"[" * 4000, body(app="other"), body(v=2), body(os=[]), body(os={})):
            try:
                added = stats.counters(bad)
            except stats.Refused:
                continue
            self.assertTrue(all(isinstance(value, str) for _, value, _ in added), bad)


class Kept(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = str(pathlib.Path(folder.name) / "stats.sqlite3")
        self.counters = stats.Counters(self.path)
        self.addCleanup(self.counters.db.close)
        self.day = datetime.date(2027, 3, 14)

    def test_the_file_has_days_and_counters_and_nothing_else(self):
        for _ in range(3):
            self.assertTrue(self.counters.add(stats.counters(body()), self.day))
        with contextlib.closing(sqlite3.connect(self.path)) as db:
            self.assertEqual([row[0] for row in db.execute("SELECT name FROM sqlite_master WHERE type = 'table'")], ["counters"])
            self.assertEqual([row[1] for row in db.execute("PRAGMA table_info(counters)")], ["day", "kind", "value", "n"])
        month = stats.months(self.path)["2027-03"]
        self.assertEqual((month["programs by country"], month["sheets"]), ({"DE": 3}, {"text": 12, "photo": 3}))

    def test_a_year_is_kept(self):
        self.counters.add(stats.counters(body()), self.day)
        self.counters.add(stats.counters(body()), self.day + datetime.timedelta(days=stats.KEPT_DAYS))
        self.assertEqual(list(stats.months(self.path)), ["2028-03", "2027-03"])
        self.counters.add(stats.counters(body()), self.day + datetime.timedelta(days=stats.KEPT_DAYS + 1))
        self.assertEqual(list(stats.months(self.path)), ["2028-03"])

    def test_made_up_reports_do_not_fill_the_disk(self):
        for n in range(stats.MOST_VALUES + 50):
            self.counters.add(stats.counters(body(version=f"9.{n // 100}.{n % 100}")), self.day)
        versions = stats.months(self.path)["2027-03"]["starts by version"]
        self.assertEqual((len(versions), versions["other"]), (stats.MOST_VALUES + 1, 50))
        self.counters.db.execute("UPDATE counters SET n = ? WHERE kind = 'starts by system'", (stats.MOST_A_DAY,))
        self.assertFalse(self.counters.add(stats.counters(body()), self.day))
        self.assertTrue(self.counters.add(stats.counters(body()), self.day + datetime.timedelta(days=1)), "only that day")

    def test_it_is_shown(self):
        said = io.StringIO()
        with contextlib.redirect_stdout(said):
            stats.main(["show", "--data", self.path])
            self.counters.add(stats.counters(body()), self.day)
            stats.main(["show", "--data", self.path])
            stats.main(["show", "--data", self.path, "--json"])
        for part in ("Пока ничего", "2027-03: программ 1, дней с программой 1, листов 5", "Страны: DE 1", "текст 4, фото 1", '"DE": 1'):
            self.assertIn(part, said.getvalue())


class Listening(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.path = str(pathlib.Path(folder.name) / "stats.sqlite3")
        counted = stats.Counters(self.path)
        self.addCleanup(counted.db.close)
        self.server = stats.Server(("127.0.0.1", 0), counted)
        self.addCleanup(self.server.server_close)
        threading.Thread(target=self.server.serve_forever, daemon=True).start()
        self.addCleanup(self.server.shutdown)

    def ask(self, method="POST", path=stats.PATH, sent=None, **headers):
        with contextlib.closing(http.client.HTTPConnection("127.0.0.1", self.server.server_port, timeout=5)) as connection:
            connection.request(method, path, sent, headers)
            return connection.getresponse().status

    def test_reports_are_counted_and_the_rest_is_turned_away(self):
        said = io.StringIO()
        with contextlib.redirect_stderr(said), contextlib.redirect_stdout(said):
            self.assertEqual(self.ask(sent=body(), **{"X-Forwarded-For": "203.0.113.7"}), 204)
            self.assertEqual(self.ask(sent=b"{}"), 400)
            self.assertEqual(self.ask(sent=b" " * (stats.LONGEST + 1)), 413)
            self.assertEqual(self.ask(path="/", sent=body()), 404)
            self.assertIn(self.ask("GET"), (404, 501))
        self.assertEqual(said.getvalue(), "", "nothing is said of anybody")
        self.assertEqual(stats.months(self.path)[stats.today().isoformat()[:7]]["starts by country"], {"DE": 1})
        self.assertNotIn(b"203.0.113.7", pathlib.Path(self.path).read_bytes())

    def test_many_at_once_are_all_counted(self):
        answers = []
        threads = [threading.Thread(target=lambda: answers.append(self.ask(sent=body()))) for _ in range(40)]
        for thread in threads:
            thread.start()
        for thread in threads:
            thread.join()
        counted = stats.months(self.path)[stats.today().isoformat()[:7]]["starts by country"]["DE"]
        self.assertEqual((answers, counted), ([204] * 40, 40))

    def test_a_refusal_arrives_too(self):
        for _ in range(30):
            self.assertEqual(self.ask(sent=b" " * stats.MOST_READ), 413)
            self.assertEqual(self.ask(path="/", sent=body()), 404)

    def test_who_hangs_up_is_not_told_of(self):
        said = io.StringIO()
        with contextlib.redirect_stderr(said):
            with socket.create_connection(("127.0.0.1", self.server.server_port)) as half:
                half.sendall(b"POST /v1 HTTP/1.1\r\nContent-Length: 100\r\n\r\n{")
            self.assertEqual(self.ask(sent=body()), 204)
        self.assertEqual(said.getvalue(), "")


if __name__ == "__main__":
    unittest.main()
