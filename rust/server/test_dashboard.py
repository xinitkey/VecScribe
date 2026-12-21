"""Uses a disposable signing key. No Cloudflare request or live database."""

import base64
import contextlib
import datetime
import hashlib
import hmac
import http.client
import io
import json
import pathlib
import tempfile
import threading
import time
import unittest
from unittest.mock import Mock

import jwt
from cryptography.hazmat.primitives import serialization
from cryptography.hazmat.primitives.asymmetric import rsa

import dashboard
import vecscribe_stats as stats


class DashboardTest(unittest.TestCase):
    @classmethod
    def setUpClass(cls):
        cls.private = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        cls.config = dict(team="example-team", audience="a" * 64, email="owner@example.org")
        cls.public = jwt.PyJWK.from_dict({
            **json.loads(jwt.algorithms.RSAAlgorithm.to_jwk(cls.private.public_key())),
            "kid": "current", "alg": "RS256", "use": "sig",
        })

    def setUp(self):
        self.access = dashboard.Access(self.config)
        self.access.client.get_signing_keys = Mock(return_value=[self.public])

    def token(self, **changes):
        now = int(time.time())
        claims = dict(iss=self.access.issuer, aud=[self.config["audience"]], exp=now + 60, iat=now,
                      type="app", email=self.config["email"])
        claims.update(changes)
        return jwt.encode(claims, self.private, algorithm="RS256", headers={"kid": "current"})

    def test_configuration(self):
        for change in (dict(team=""), dict(team="x/y"), dict(audience=""), dict(email="*")):
            with self.assertRaises(ValueError):
                dashboard.Access({**self.config, **change})

    def test_only_this_application_and_owner(self):
        self.assertTrue(self.access.accepts(self.token()))
        self.assertTrue(self.access.accepts(self.token(email="OWNER@example.org")))
        for change in (dict(email="other@example.org"), dict(iss="https://other.cloudflareaccess.com"),
                       dict(aud=["b" * 64]), dict(exp=1), dict(type="org"), dict(email=None)):
            with self.subTest(change=change):
                self.assertFalse(self.access.accepts(self.token(**change)))
        self.access.client.get_signing_keys.assert_called_once_with()

    def test_forged_tokens(self):
        """Only the listed key counts, whatever the header of a token says."""
        now = int(time.time())
        claims = dict(iss=self.access.issuer, aud=[self.config["audience"]], exp=now + 60, iat=now, type="app",
                      email=self.config["email"])
        stranger = rsa.generate_private_key(public_exponent=65537, key_size=2048)
        own = json.loads(jwt.algorithms.RSAAlgorithm.to_jwk(stranger.public_key()))

        def part(value):
            return base64.urlsafe_b64encode(json.dumps(value).encode()).rstrip(b"=").decode()

        def by_stranger(**header):
            return jwt.encode(claims, stranger, algorithm="RS256", headers={"kid": "current", **header})

        # the public key is known to all: it must not pass for a shared secret
        shared = self.public.key.public_bytes(serialization.Encoding.PEM, serialization.PublicFormat.SubjectPublicKeyInfo)
        header, _, signature = self.token().split(".")
        forged = {"unsigned": f"{part(dict(alg='none', kid='current'))}.{part(claims)}.", "changed":
                  f"{header}.{part({**claims, 'exp': now + 9999})}.{signature}", "stranger": by_stranger(),
                  "own key": by_stranger(jwk=own), "own address": by_stranger(jku="https://example.org/certs"),
                  "unknown key": by_stranger(kid="other"), "junk": "a.b.c", "long": "a" * 16385}
        for alg in ("HS256", "RS256"):
            told = f"{part(dict(alg=alg, kid='current'))}.{part(claims)}"
            digest = hmac.new(shared, told.encode(), hashlib.sha256).digest()
            forged[f"shared secret as {alg}"] = f"{told}.{base64.urlsafe_b64encode(digest).rstrip(b'=').decode()}"
        for name, token in forged.items():
            with self.subTest(name):
                self.assertFalse(self.access.accepts(token))
        for missing in claims:
            token = jwt.encode({k: v for k, v in claims.items() if k != missing}, self.private, algorithm="RS256",
                               headers={"kid": "current"})
            with self.subTest(missing=missing):
                self.assertFalse(self.access.accepts(token))

    def test_clocks_may_differ_a_little(self):
        now = int(time.time())
        self.assertTrue(self.access.accepts(self.token(iat=now + 5, nbf=now + 5)))
        self.assertTrue(self.access.accepts(self.token(exp=now - 5)))
        self.assertFalse(self.access.accepts(self.token(iat=now + 120)))
        self.assertFalse(self.access.accepts(self.token(exp=now - 120)))

    def test_unavailable_or_rotated_keys(self):
        token = self.token()
        self.assertTrue(self.access.accepts(token))
        self.access.refresh_at = 0
        self.access.client.get_signing_keys.side_effect = jwt.PyJWKClientError("offline")
        self.assertFalse(self.access.accepts(token))
        self.assertFalse(self.access.accepts(token))
        self.assertEqual(self.access.client.get_signing_keys.call_count, 2)
        self.access.refresh_at = 0
        self.access.client.get_signing_keys.side_effect = None
        self.access.client.get_signing_keys.return_value = []
        self.assertFalse(self.access.accepts(token))

    def test_render(self):
        self.assertIn("Пока нет", dashboard.render({}, None, "test").decode())
        data = {"2026-12": {"programs by version": {"<x>": 1}}, "2026-11": {"sheets": {"photo": 201}}}
        newest = dashboard.render(data, None, "test").decode()
        self.assertIn("<h1>Декабрь 2026", newest)
        self.assertIn("&lt;x&gt;", newest)
        self.assertNotIn("<x>", newest)
        self.assertIn("Фотографии", dashboard.render(data, "2026-11", "test").decode())

    def test_http_reads_only_after_access_check(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        path = pathlib.Path(folder.name) / "stats.sqlite3"
        server = dashboard.Dashboard(path, self.access, port=0)
        self.addCleanup(server.server_close)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.shutdown)
        token = self.token()

        def ask(status, *tokens, route="/", method="GET"):
            with contextlib.closing(http.client.HTTPConnection("127.0.0.1", server.server_port, timeout=4)) as conn:
                conn.putrequest(method, route)
                for item in tokens:
                    conn.putheader(dashboard.ASSERTION, item)
                conn.endheaders()
                response = conn.getresponse()
                self.assertEqual(response.status, status)
                self.assertIn("no-store", response.getheader("Cache-Control"))
                self.assertIn("default-src 'none'", response.getheader("Content-Security-Policy"))
                result = response.read().decode()
                self.assertEqual(bool(result), status == 200)
                return result

        log = io.StringIO()
        with contextlib.redirect_stderr(log):
            ask(403)
            ask(403, token, token)
            ask(403, self.token(email="other@example.org"))
            ask(503, token)
            self.assertFalse(path.exists())
            counted = stats.Counters(path)
            self.addCleanup(counted.db.close)
            counted.add(stats.counters(b'{"app":"vecscribe","v":1,"month":true,"sheets":{"text":27}}'),
                        datetime.date(2026, 11, 1))
            original = path.read_bytes()
            self.assertIn("<strong>27</strong>", ask(200, token, route="/?month=2026-11"))
            ask(404, token, route="/?month=2026-01")
            ask(404, token, route="/v1")
            ask(501, token, method="POST")
            self.assertEqual(original, path.read_bytes())
        self.assertEqual(log.getvalue(), "")
