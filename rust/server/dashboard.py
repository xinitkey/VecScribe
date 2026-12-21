#!/usr/bin/env python3
"""An owner's read-only view of aggregate counters, separate from the public receiver."""

import argparse
import json
import os
import re
import secrets
import sqlite3
import sys
import time
from html import escape
from http.server import BaseHTTPRequestHandler, HTTPServer
from pathlib import Path

import jwt

if __name__ == "__main__":
    # The service uses python -I. Import only from the installed, root-owned directory.
    sys.path.insert(0, str(Path(__file__).resolve().parent))
from vecscribe_stats import months

MONTH = re.compile(r"[0-9]{4}-(?:0[1-9]|1[0-2])")
TEAM = re.compile(r"[a-z0-9](?:[a-z0-9-]{0,61}[a-z0-9])?")
ASSERTION = "Cf-Access-Jwt-Assertion"
CLOCKS = 30  # seconds the clock of this computer may differ from the one of Cloudflare
METRICS = (("programs by system", "Активные программы"), ("starts by system", "Дни работы"), ("sheets", "Листы"))
GROUPS = (("country", "Страны"), ("version", "Версии"), ("system", "Системы"), ("language", "Языки"))
LABELS = {"text": "Текст", "document": "Документы", "photo": "Фотографии", "drawing": "Чертежи",
          "unknown": "Не указано", "other": "Другое"}
NAMES = "Январь Февраль Март Апрель Май Июнь Июль Август Сентябрь Октябрь Ноябрь Декабрь".split()


class Access:
    """Trust only the configured Access application. One server thread owns the key cache."""

    def __init__(self, config):
        self.audience = config["audience"]
        self.email = config["email"].lower()
        team = config["team"]
        if not (TEAM.fullmatch(team) and re.fullmatch(r"[0-9a-f]{64}", self.audience)
                and re.fullmatch(r"[^@\s]+@[^@\s]+", self.email)):
            raise ValueError("invalid access configuration")
        self.issuer = f"https://{team}.cloudflareaccess.com"
        self.client = jwt.PyJWKClient(self.issuer + "/cdn-cgi/access/certs", timeout=4, cache_jwk_set=False)
        self.keys = {}
        self.refresh_at = 0

    def accepts(self, token):
        if not token or len(token) > 16384:
            return False
        try:
            header = jwt.get_unverified_header(token)
            if header.get("alg") != "RS256" or not isinstance(header.get("kid"), str):
                return False
            # Only a local selection by kid. Never let a request choose the key URL
            # or trigger an unlimited series of key fetches. Fail closed on expiry.
            now = time.monotonic()
            if now >= self.refresh_at:
                self.keys = {}
                self.refresh_at = now + 15
                self.keys = {k.key_id: k.key for k in self.client.get_signing_keys() if k.algorithm_name == "RS256"}
                self.refresh_at = now + 300
            key = self.keys.get(header["kid"])
            if key is None:
                return False
            claims = jwt.decode(token, key, algorithms=["RS256"], issuer=self.issuer, audience=self.audience,
                                leeway=CLOCKS, options={"require": ["exp", "iat", "iss", "aud", "email", "type"]})
            return (claims["type"] == "app" and isinstance(claims["email"], str)
                    and claims["email"].lower() == self.email)
        except (jwt.PyJWTError, ValueError, TypeError, OverflowError, RecursionError, OSError):
            return False


def number(n):
    return f"{n:,}".replace(",", " ")


def caption(month):
    return f"{NAMES[int(month[5:]) - 1]} {month[:4]}"


def card(data, selected, key, title):
    values = [sum(data[m].get(key, {}).values()) for m in data]
    high = max(1, *values)
    bars = []
    for i, (month, value) in enumerate(zip(data, values)):
        height = round(48 * value / high)
        colour = "#066853" if month == selected else "#b9d8cc"
        bars.append(f'<rect x="{i * 22}" y="{50 - height}" width="17" height="{height}" fill="{colour}" rx="2">'
                    f'<title>{caption(month)} · {number(value)}</title></rect>')
    return (f'<section><h2>{title}</h2><strong>{number(sum(data[selected].get(key, {}).values()))}</strong>'
            f'<svg viewBox="0 0 286 52" role="img" aria-label="{title} по месяцам">{"".join(bars)}</svg></section>')


def breakdown(title, values):
    total = sum(values.values())
    rows = []
    for key, value in sorted(values.items(), key=lambda pair: (-pair[1], pair[0])):
        label = escape(LABELS.get(key, key))
        share = round(100 * value / total) if total else 0
        rows.append(f'<tr><th scope="row">{label}</th><td><meter min="0" max="{total}" value="{value}">'
                    f'{share}%</meter></td><td>{number(value)}</td></tr>')
    return (f'<section><h2>{title}</h2><table>{"".join(rows)}</table></section>' if rows else
            f'<section><h2>{title}</h2><p>Нет данных</p></section>')


def render(found, selected, nonce):
    content = "<p>Пока нет отчётов.</p>"
    if found:
        data = {m: found[m] for m in sorted(found) if MONTH.fullmatch(m)}
        if not data or selected is not None and selected not in data:
            raise KeyError
        selected = selected or max(data)
        current = data[selected]
        cards = "".join(card(data, selected, *metric) for metric in METRICS)
        details = "".join(breakdown(title, current.get("programs by " + group, {})) for group, title in GROUPS)
        sheets = breakdown("Откуда взяты листы", current.get("sheets", {}))
        rows = []
        for month in reversed(data):
            active = ' aria-current="date"' if month == selected else ""
            cols = "".join(f"<td>{number(sum(data[month].get(key, {}).values()))}</td>" for key, _ in METRICS)
            rows.append(f'<tr{active}><th scope="row"><a href="/?month={month}">{caption(month)}</a></th>{cols}</tr>')
        content = f"""
<h1>{caption(selected)}</h1>
<div class="cards">{cards}</div>
<p>Столбцы идут от старых месяцев к новым. Показаны месяцы с отчётами.</p>
<div class="panels">
<section><h2>Выберите месяц</h2>
<table><thead><tr><th>Месяц</th><th>Прогр.</th><th>Дни</th><th>Листы</th></tr></thead>
<tbody>{''.join(rows)}</tbody></table></section>
{sheets}{details}</div>
<p>Программа учитывается один раз в месяц и не чаще одного раза в день в сумме дней работы.
Страна и язык указаны по настройкам системы. Данные добровольные и приблизительные.</p>"""
    return f"""<!doctype html>
<html lang="ru"><head><meta charset="utf-8"><meta name="viewport" content="width=device-width, initial-scale=1">
<title>VecScribe · Статистика</title>
<style nonce="{nonce}">
*{{box-sizing:border-box}}body{{margin:0 auto;padding:4vw 16px;max-width:1040px;background:#f3f6f5;color:#16312c;
font:16px/1.5 system-ui,sans-serif;font-variant-numeric:tabular-nums}}header,a{{color:#066853}}header{{font-weight:700}}
h1{{font-size:clamp(28px,4vw,42px);margin:12px 0 20px;letter-spacing:-.04em}}h2{{font-size:16px;margin:0 0 10px}}
strong{{font-size:36px}}svg{{display:block;width:100%;max-height:56px;margin-top:12px}}
.cards,.panels{{display:grid;gap:14px;grid-template-columns:repeat(3,1fr)}}.panels{{grid-template-columns:1fr 1fr;align-items:start}}
section{{background:white;border:1px solid #d8e4df;border-radius:14px;padding:20px;min-width:0;overflow:auto}}
p{{font-size:14px;color:#48665f;margin:14px 0 24px}}table{{width:100%;border-collapse:collapse;font-size:14px}}
th,td{{text-align:right;padding:7px 4px;border-top:1px solid #e6eeeb}}th:first-child{{text-align:left;font-weight:500}}
meter{{width:100%;accent-color:#066853}}tr[aria-current]{{background:#e1f4ed}}
@media(max-width:720px){{.cards,.panels{{grid-template-columns:1fr}}section{{padding:14px}}svg{{max-width:300px}}}}
</style></head><body><header>VecScribe / Статистика</header>{content}</body></html>""".encode()


class View(BaseHTTPRequestHandler):
    timeout = 6

    def do_GET(self):
        tokens = self.headers.get_all(ASSERTION, [])
        if len(tokens) != 1 or not self.server.access.accepts(tokens[0]):
            return self.reply(403)
        route = re.fullmatch(r"/(?:\?month=([0-9]{4}-[0-9]{2}))?", self.path)
        if not route:
            return self.reply(404)
        nonce = secrets.token_urlsafe(24)
        try:
            page = render(months(self.server.database), route[1], nonce)
        except KeyError:
            return self.reply(404)
        except (sqlite3.Error, OSError):
            return self.reply(503)
        self.reply(200, page, nonce)

    def reply(self, status, body=b"", nonce=None):
        self.close_connection = True
        self.send_response_only(status)
        self.send_header("Content-Type", "text/html; charset=utf-8")
        self.send_header("Content-Length", str(len(body)))
        self.send_header("Cache-Control", "private, no-store")
        self.send_header("X-Content-Type-Options", "nosniff")
        self.send_header("Referrer-Policy", "no-referrer")
        self.send_header("X-Frame-Options", "DENY")
        policy = "default-src 'none'; frame-ancestors 'none'; base-uri 'none'; form-action 'none'"
        if nonce:
            policy += f"; style-src 'nonce-{nonce}'"
        self.send_header("Content-Security-Policy", policy)
        self.send_header("Connection", "close")
        self.end_headers()
        if body:
            self.wfile.write(body)

    def send_error(self, code, message=None, explain=None):
        self.reply(code)

    def log_message(self, format, *args):
        pass


class Dashboard(HTTPServer):
    def __init__(self, database, access, port=8788):
        self.database = database
        self.access = access
        super().__init__(("127.0.0.1", port), View)

    def handle_error(self, request, client_address):
        # No URLs, headers, tokens or exception messages in the journal.
        if not issubclass(sys.exc_info()[0], (ConnectionError, TimeoutError)):
            print("Could not show statistics", file=sys.stderr, flush=True)


def main():
    parser = argparse.ArgumentParser()
    parser.add_argument("--data", required=True)
    parser.add_argument("--config", required=True, type=Path)
    args = parser.parse_args()
    try:
        access = Access(json.loads(args.config.read_text(encoding="utf-8")))
    except (OSError, ValueError, TypeError, KeyError, AttributeError):
        sys.exit("Invalid or missing Cloudflare Access settings")
    if not os.statvfs(args.data).f_flag & os.ST_RDONLY:
        sys.exit("Statistics directory must be mounted read-only")
    with Dashboard(args.data, access) as server:
        server.serve_forever()


if __name__ == "__main__":
    main()
