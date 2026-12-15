import contextlib
import importlib.util
import io
import json
import os
from pathlib import Path
import subprocess
import sys
import tempfile
import threading
import unittest
from argparse import Namespace
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from unittest.mock import patch

SCRIPT = Path(__file__).resolve().parents[2] / "リリース" / "Qiita" / "自動配信" / "qiita_post.py"
spec = importlib.util.spec_from_file_location("veqsql_qiita_post", SCRIPT)
poster = importlib.util.module_from_spec(spec)
spec.loader.exec_module(poster)
TOKEN = "test-token-not-real"


class MockHandler(BaseHTTPRequestHandler):
    def log_message(self, *args):
        pass

    def reply(self, status, data, headers=None):
        self.send_response(status)
        for key, value in (headers or {}).items():
            self.send_header(key, value)
        self.end_headers()
        self.wfile.write(json.dumps(data).encode("utf-8"))

    def authorized(self):
        if self.headers.get("Authorization") != "Bearer " + TOKEN:
            self.reply(401, {"message": "unauthorized"})
            return False
        return True

    def do_GET(self):
        if not self.authorized():
            return
        if self.path.startswith("/redirect"):
            self.reply(302, {}, {"Location": "/items"})
        elif self.path.startswith("/authenticated_user/items"):
            self.reply(200, list(self.server.items.values()))
        elif self.path.startswith("/items/"):
            item = self.server.items.get(self.path.split("/")[-1])
            self.reply(200 if item else 404, item or {})
        else:
            self.reply(404, {})

    def do_POST(self):
        if not self.authorized():
            return
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.payloads.append(data)
        item = {**data, "id": str(len(self.server.items) + 1), "url": "https://qiita.com/test/items/id"}
        self.server.items[item["id"]] = item
        self.reply(201, item)

    def do_PATCH(self):
        if not self.authorized():
            return
        data = json.loads(self.rfile.read(int(self.headers["Content-Length"])))
        self.server.payloads.append(data)
        item = self.server.items[self.path.split("/")[-1]]
        item.update(data)
        self.reply(200, item)


class QiitaTests(unittest.TestCase):
    def setUp(self):
        self.tmp = tempfile.TemporaryDirectory()
        self.addCleanup(self.tmp.cleanup)
        self.base = Path(self.tmp.name)
        self.articles = self.base / "articles"
        self.articles.mkdir()
        self.state = self.base / "posted.json"
        self.server = ThreadingHTTPServer(("127.0.0.1", 0), MockHandler)
        self.server.items = {}
        self.server.payloads = []
        thread = threading.Thread(target=self.server.serve_forever, daemon=True)
        thread.start()
        self.addCleanup(self.server.server_close)
        self.addCleanup(self.server.shutdown)
        self.patchers = [
            patch.object(poster, "ARTICLES", self.articles),
            patch.object(poster, "STATE", self.state),
            patch.object(poster, "API_BASE", f"http://127.0.0.1:{self.server.server_port}"),
            patch.dict(os.environ, {"QIITA_TOKEN": TOKEN}),
        ]
        for item in self.patchers:
            item.start()
            self.addCleanup(item.stop)

    def article(self, body="本文", title="テスト【連載1：紹介】", name="2026-01-01.md"):
        path = self.articles / name
        path.write_text(f"---\ntitle: {title}\ntags: SQL Rust\n---\n\n{body}\n", encoding="utf-8")
        return path

    def post(self, number="1", **overrides):
        args = dict(files=[number], dry_run=False, yes=True, allow_public_update=False, force_new=False)
        args.update(overrides)
        out = io.StringIO()
        code = 0
        with contextlib.redirect_stdout(out):
            try:
                poster.cmd_post(Namespace(**args))
            except SystemExit as e:
                code = e.code
        self.assertNotIn(TOKEN, out.getvalue())
        return code, out.getvalue()

    def test_private_create_noop_and_update(self):
        self.article()
        self.assertEqual(self.post()[0], 0)
        self.assertTrue(self.server.payloads[-1]["private"])
        self.assertNotIn(TOKEN, self.state.read_text(encoding="utf-8"))
        self.assertEqual(self.post()[0], 0)
        self.assertEqual(len(self.server.payloads), 1)
        self.article(body="変更")
        self.assertEqual(self.post()[0], 0)
        self.assertEqual(len(self.server.payloads), 2)
        self.assertTrue(self.server.payloads[-1]["private"])

    def test_duplicate_title_and_bad_token_fail(self):
        self.article()
        self.server.items["existing"] = {"title": "テスト【連載1：紹介】", "private": True, "id": "existing"}
        self.assertEqual(self.post()[0], 1)
        self.assertEqual(self.server.payloads, [])
        self.server.items.clear()
        with patch.dict(os.environ, {"QIITA_TOKEN": "wrong"}):
            self.assertEqual(self.post()[0], 1)
        self.assertFalse(self.state.exists())

    def test_public_update_requires_explicit_flag_and_stays_public(self):
        self.article()
        self.assertEqual(self.post()[0], 0)
        self.server.items["1"]["private"] = False
        self.article(body="変更")
        self.assertEqual(self.post()[0], 1)
        self.assertEqual(len(self.server.payloads), 1)
        self.assertEqual(self.post(allow_public_update=True)[0], 0)
        self.assertFalse(self.server.payloads[-1]["private"])

    def test_invalid_and_ambiguous_and_dry_run_never_send(self):
        self.article(body="【未入力URL】")
        self.assertEqual(self.post()[0], 1)
        self.article()
        self.assertEqual(self.post(dry_run=True)[0], 0)
        self.assertEqual(self.server.payloads, [])
        self.article(name="another.md")
        self.assertEqual(self.post()[0], 1)
        self.assertEqual(self.server.payloads, [])

    def test_redirect_is_rejected(self):
        with self.assertRaises(poster.ApiError):
            poster.api("GET", "/redirect", TOKEN)

    def test_remote_api_override_rejected_without_sending(self):
        env = os.environ.copy()
        env["QIITA_API_BASE"] = "https://example.com/api"
        result = subprocess.run([sys.executable, str(SCRIPT), "plan"], env=env, capture_output=True)
        self.assertNotEqual(result.returncode, 0)
        self.assertNotIn(TOKEN.encode(), result.stdout + result.stderr)


if __name__ == "__main__":
    unittest.main()
