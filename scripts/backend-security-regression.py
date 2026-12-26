#!/usr/bin/env python3
"""Security/SMTP regressions for the disposable backend-integration.sh instance.

Uses only the Python standard library. Never run against a production instance.
No real email is delivered: the SMTP server binds to a random loopback port.
"""
import base64
import collections
import hashlib
import hmac
import http.cookiejar
import json
import os
from pathlib import Path
import socketserver
import shlex
import subprocess
import sys
import threading
import time
import urllib.error
import urllib.parse
import urllib.request
import uuid

CLIENT = "nehex-vuetify-admin"
TEST_SECRET = b"integration-admin-secret-0123456789abcdef"


def require(condition, message):
    if not condition:
        raise AssertionError(message)


class Api:
    def __init__(self, base, token=""):
        self.base = base
        self.token = token
        self.opener = urllib.request.build_opener(urllib.request.ProxyHandler({}))

    def request(self, path, method="GET", payload=None, expected=200, headers=None):
        request_headers = {"X-NeHex-Admin-Client": CLIENT, "Origin": self.base}
        if self.token:
            request_headers["Cookie"] = f"nehex_admin_token={self.token}"
        request_headers.update(headers or {})
        data = None
        if payload is not None:
            request_headers["Content-Type"] = "application/json"
            data = json.dumps(payload).encode()
        request = urllib.request.Request(
            self.base + path, data=data, headers=request_headers, method=method
        )
        try:
            response = self.opener.open(request, timeout=15)
        except urllib.error.HTTPError as error:
            response = error
        with response:
            raw = response.read()
            require(response.status == expected,
                    f"{method} {path}: expected {expected}, got {response.status}")
            return json.loads(raw) if raw else None


def decoded(token):
    payload = token.split(".")[0]
    return json.loads(base64.urlsafe_b64decode(payload + "=" * (-len(payload) % 4)))


def signed(claims):
    payload = base64.urlsafe_b64encode(json.dumps(claims).encode()).rstrip(b"=")
    signature = hmac.new(TEST_SECRET, payload, hashlib.sha256).digest()
    return (payload + b"." + base64.urlsafe_b64encode(signature).rstrip(b"=")).decode()


def set_settings(api, values):
    api.request("/admin-api/settings", "PUT", {
        "items": [
            {"setting_key": key,
             "setting_type": "boolean" if isinstance(value, bool) else
                             "int" if isinstance(value, int) else "string",
             "setting_content": value}
            for key, value in values.items()
        ]
    })


def wait_jobs(api, comment_id, count):
    deadline = time.monotonic() + 20
    prefix = f"comment-mail:{int(comment_id)}:"
    command = shlex.split(os.environ.get("PSQL_CMD", "psql"))
    database_url = os.environ["PSQL_DATABASE_URL"]
    require("test" in database_url, "Mail-job queries require a test database")
    while time.monotonic() < deadline:
        # Dedupe keys are deliberately not exposed by the management API.
        query = ("SELECT COALESCE(json_agg(t), '[]'::json) FROM "
                 "(SELECT id, dedupe_key FROM background_job WHERE dedupe_key LIKE "
                 f"'{prefix}%') t")
        result = subprocess.run(command + [database_url, "-qAt", "-c", query],
                                capture_output=True, text=True, timeout=10, check=False)
        require(result.returncode == 0, "Test database mail-job lookup failed")
        references = json.loads(result.stdout)
        jobs = {}
        for row in references:
            jobs[row["dedupe_key"].removeprefix(prefix)] = api.request(
                f"/admin-api/jobs/{row['id']}")["data"]
        if len(jobs) == count and all(
                row["status"] in ("succeeded", "failed", "cancelled") for row in jobs.values()):
            return jobs
        time.sleep(0.1)
    raise AssertionError(f"comment {comment_id}: expected {count} terminal mail jobs")


class SmtpServer(socketserver.ThreadingTCPServer):
    allow_reuse_address = True
    daemon_threads = True

    def __init__(self):
        self.lock = threading.Lock()
        self.attempts = collections.Counter()
        self.accepted = collections.Counter()
        self.messages = []
        super().__init__(("127.0.0.1", 0), SmtpHandler)


class SmtpHandler(socketserver.StreamRequestHandler):
    def handle(self):
        self.connection.settimeout(5)
        self.wfile.write(b"220 localhost regression SMTP\r\n")
        recipient = ""
        while True:
            line = self.rfile.readline()
            if not line:
                return
            command = line.decode().strip()
            upper = command.upper()
            if upper.startswith(("EHLO ", "HELO ")):
                self.wfile.write(b"250-localhost\r\n250 8BITMIME\r\n")
            elif upper.startswith("MAIL FROM:"):
                self.wfile.write(b"250 sender ok\r\n")
            elif upper.startswith("RCPT TO:"):
                recipient = command.split("<", 1)[1].split(">", 1)[0].lower()
                with self.server.lock:
                    self.server.attempts[recipient] += 1
                    attempt = self.server.attempts[recipient]
                if recipient.startswith("permanent-"):
                    self.wfile.write(b"550 recipient rejected\r\n")
                elif recipient.startswith("always-") or (
                        recipient.startswith("flaky-") and attempt == 1):
                    self.wfile.write(b"451 temporary failure\r\n")
                else:
                    self.wfile.write(b"250 recipient ok\r\n")
            elif upper == "DATA":
                self.wfile.write(b"354 send data\r\n")
                message = []
                while True:
                    line = self.rfile.readline()
                    if not line or line == b".\r\n":
                        break
                    message.append(line)
                with self.server.lock:
                    self.server.accepted[recipient] += 1
                    self.server.messages.append(b"".join(message))
                self.wfile.write(b"250 accepted\r\n")
            elif upper == "QUIT":
                self.wfile.write(b"221 bye\r\n")
                return
            elif upper in ("RSET", "NOOP"):
                self.wfile.write(b"250 ok\r\n")
            else:
                self.wfile.write(b"500 unsupported\r\n")


def run(base, jar_path, article_id):
    # Python 3.9's MozillaCookieJar drops curl's #HttpOnly_ entries.
    # Read only the named session cookie, without logging any credential values.
    token = ""
    for line in Path(jar_path).read_text().splitlines():
        line = line.removeprefix("#HttpOnly_")
        fields = line.split("\t")
        if len(fields) == 7 and fields[5] == "nehex_admin_token":
            token = fields[6]
    require(bool(token), "Integration session cookie is missing")
    admin, public = Api(base, token), Api(base)
    admin.request("/admin-api/auth/me")
    require(decoded(token)["type"] == "admin_session", "login did not issue a typed session")
    marker = admin.request("/admin-api/auth/public-marker")["data"]["marker"]
    require(decoded(marker)["type"] == "admin_public_marker", "incorrect marker type")

    variants = [marker]
    for token_type in (None, "", "unknown"):
        claims = decoded(token)
        if token_type is None:
            claims.pop("type")
        else:
            claims["type"] = token_type
        variants.append(signed(claims))
    for candidate in variants:
        for headers in ({"Authorization": f"Bearer {candidate}"},
                        {"Cookie": f"nehex_admin_token={candidate}"}):
            for path in ("/admin-api/auth/me", "/admin-api/auth/public-marker"):
                public.request(path, expected=401, headers=headers)
    public.request("/admin-api/auth/me", headers={"Authorization": f"Bearer {token}"})
    public.request("/admin-api/auth/me", headers={"Authorization": f"Bearer {marker}"}, expected=401)
    print("PASS: token purposes, legacy sessions, Bearer and Cookie authentication")

    comments = []
    accounts = []
    original = {item["setting_key"]: item for item in admin.request("/admin-api/settings")["data"]}
    touched = set()

    def configure(values):
        touched.update(values)
        set_settings(admin, values)

    def comment(content, status=1, parent=0, email="reader@example.com", api=admin, headers=None):
        item = api.request("/admin-api/comments" if api is admin else "/comment", "POST", {
            "target_type": "article", "target_id": article_id, "parent_id": parent,
            "content": content, "nickname": "Security regression", "email": email,
            "website": "", "status": status,
        }, headers=headers)["data"]
        comments.append(item["id"])
        return item

    server = SmtpServer()
    thread = threading.Thread(target=server.serve_forever, daemon=True)
    thread.start()
    try:
        configure({"mail_notify_new_comment_enabled": False, "mail_notify_reply_enabled": False,
                   "ai_api_key": "regression-only-api-key"})
        # An intended public marker still labels comments, but a session in the
        # marker slot (or a marker in the session slot) must not gain identity.
        for index, (headers, is_admin) in enumerate([
            ({"X-NeHex-Admin-Marker": marker}, True),
            ({"X-NeHex-Admin-Marker": token}, False),
            ({"Cookie": f"nehex_admin_token={marker}"}, False),
            ({"Cookie": f"nehex_admin_token={token}"}, True),
        ]):
            item = comment(f"Marker identity regression {index}", api=public, headers=headers)
            require(item["is_admin"] is is_admin, "public identity used wrong token purpose")
            require(item["email"] is None and item["ip"] is None, "private fields in public POST")
            require(item["avatar_url"].startswith("https://cn.gravatar.com/avatar/"),
                    "public avatar missing")
            wait_jobs(admin, item["id"], 1)

        hidden = comment("Hidden regression comment", status=0)["id"]
        published = comment("Published regression comment")["id"]
        for prefix in ("", "/api/v1"):
            url = f"{prefix}/comment?target_type=article&target_id={article_id}"
            for suffix in ("", "&status=1", "&status=1"):
                rows = public.request(url + suffix)["data"]
                flattened = []
                def visit(items):
                    for item in items:
                        flattened.append(item)
                        visit(item.get("replies", []))
                visit(rows)
                require(all(item["status"] == 1 for item in flattened), "non-public status leaked")
                require(all(item["email"] is None and item["ip"] is None for item in flattened),
                        "private fields in public comment list")
                require(hidden not in [item["id"] for item in flattened], "hidden comment leaked")
                require(published in [item["id"] for item in flattened], "published comment missing")
            for status in (0, -1, 2):
                public.request(url + f"&status={status}", expected=422)
        print("PASS: legacy/v1 public comment filtering, including cached reads")

        current = comment("Edit after a like")
        path = f"/admin-api/comments/{current['id']}"
        liked = public.request(f"/comment/{current['id']}/like", "POST")["data"]
        require(liked["email"] is None and liked["ip"] is None, "private fields in like response")
        edit = {"expected_version": current["version"], "content": "Updated",
                "website": "https://example.com"}
        saved = admin.request(path, "PUT", edit)["data"]
        require(saved["like_count"] == 1 and saved["email"] == "reader@example.com",
                "editing lost a like or overwrote the omitted email")
        admin.request(path, "PUT", edit, expected=409)
        cleared = admin.request(path, "PUT", {
            "expected_version": saved["version"], "email": None, "website": None,
        })["data"]
        require(cleared["email"] is None and cleared["website"] is None, "contacts not cleared")
        friend = admin.request("/admin-api/friends", "POST", {
            "title": "Test", "category": "default", "url": "https://friends.example.com/",
            "status": "ok", "description": "test", "favicon": "https://example.com/test.png",
        })["data"]
        path = f"/admin-api/friends/{friend['id']}"
        try:
            saved = admin.request(path, "PUT", {"description": None})["data"]
            require(saved["description"] is None and saved["favicon"] == friend["favicon"],
                    "clearing description changed omitted favicon")
            saved = admin.request(path, "PUT", {"favicon": None})["data"]
            require(saved["favicon"] is None, "favicon not cleared")
        finally:
            admin.request(path, "DELETE")
        print("PASS: private comment fields, edit conflicts, and clearing optional fields")

        for role in ("viewer", "editor", "moderator", "media_manager", "operator"):
            name = "regression-" + uuid.uuid4().hex[:16]
            password = "Regression-Only-42!"
            account = admin.request("/admin-api/admin-accounts", "POST", {
                "account": name, "password": password, "role": role,
            })["data"]
            accounts.append(account["id"])
            login_jar = http.cookiejar.CookieJar()
            opener = urllib.request.build_opener(urllib.request.ProxyHandler({}),
                                                urllib.request.HTTPCookieProcessor(login_jar))
            request = urllib.request.Request(base + "/admin-api/auth/login", data=json.dumps({
                "account": name, "password": password,
            }).encode(), headers={"Content-Type": "application/json"})
            with opener.open(request, timeout=15) as response:
                require(response.status == 200, "role login failed")
            role_api = Api(base, next(c.value for c in login_jar if c.name == "nehex_admin_token"))
            for method in ("GET", "HEAD"):
                for path in ("/backups", "/backups/restore-jobs", "/mail-logs", "/audit-logs"):
                    role_api.request("/admin-api" + path, method,
                                     expected=200 if role == "operator" else 403)
                for path in ("/backups/nehex-backup-regression.tar.gz/download",
                             "/admin-accounts", "/privacy/export?email=reader@example.com",
                             "/developer/logs"):
                    role_api.request("/admin-api" + path, method, expected=403)
                role_api.request("/admin-api/articles", method)
            data = role_api.request("/admin-api/settings")["data"]
            require(not {"ai_api_key", "mail_smtp_password", "user_account_password"}.intersection(
                item["setting_key"] for item in data), "secret setting exposed")
            role_api.request("/admin-api/auth/logout", "POST")
        print("PASS: all five limited roles, sensitive GET/HEAD endpoints and settings redaction")

        # Ensure pending disabled jobs cannot pick up a subsequently enabled config.
        for comment_id in comments:
            wait_jobs(admin, comment_id, 1)
        configure({"mail_smtp_host": "127.0.0.1", "mail_smtp_port": server.server_address[1],
                   "mail_smtp_security": "none", "mail_smtp_username": "", "mail_smtp_password": "",
                   "mail_smtp_from_email": "sender@example.com", "mail_smtp_timeout_seconds": 3,
                   "mail_notify_admin_email": "admin@example.com"})
        # Parent created while notifications are disabled.
        parent_id = comment("Retry parent", email="flaky-reader@example.com")["id"]
        wait_jobs(admin, parent_id, 1)
        configure({"mail_notify_new_comment_enabled": True, "mail_notify_reply_enabled": True})
        reply_id = comment("Independent reply retry", parent=parent_id)["id"]
        jobs = wait_jobs(admin, reply_id, 2)
        for kind, attempt in (("new_comment", 1), ("reply", 2)):
            require(jobs[kind]["status"] == "succeeded", f"{kind} should succeed")
            require(jobs[kind]["attempt_count"] == attempt, f"{kind}: incorrect attempts")
            require(jobs[kind]["max_attempts"] == 3, "incorrect retry bound")
        require(server.accepted["admin@example.com"] == 1, "successful notice was resent")
        require(server.accepted["flaky-reader@example.com"] == 1, "reply delivery missing/duplicated")
        logs = admin.request("/admin-api/mail-logs?size=100")["data"]
        logs = [row for row in logs if row["trigger_comment_id"] == reply_id]
        require(collections.Counter(row["status"] for row in logs) == {"success": 2, "failed": 1},
                "mail logs do not reflect SMTP attempts")
        print("PASS: transient SMTP recovery, independent deliveries and accurate mail/job status")

        configure({"mail_notify_reply_enabled": False})
        for recipient, attempts in (("always-fail@example.com", 3), ("permanent-fail@example.com", 1)):
            configure({"mail_notify_admin_email": recipient})
            cid = comment("Retry limit for " + recipient)["id"]
            job = wait_jobs(admin, cid, 1)["new_comment"]
            require(job["status"] == "failed", "SMTP failure reported as job success")
            require(job["attempt_count"] == attempts, "SMTP failure retry policy is incorrect")
            require(server.attempts[recipient] == attempts, "unexpected SMTP attempts")
            require(server.accepted[recipient] == 0, "rejected mail was counted as delivered")
            logs = admin.request("/admin-api/mail-logs?status=failed&size=100")["data"]
            require(sum(row["trigger_comment_id"] == cid for row in logs) == attempts,
                    "failed SMTP attempts missing from mail log")
        configure({"mail_smtp_host": ""})
        cid = comment("Invalid SMTP configuration")["id"]
        job = wait_jobs(admin, cid, 1)["new_comment"]
        require(job["status"] == "failed" and job["attempt_count"] == 1,
                "configuration error should fail without retry")
        print("PASS: bounded SMTP retries, permanent/configuration failure and no false success")
    finally:
        # This fixture is invoked only in the disposable integration database.
        try:
            items = []
            for key in touched:
                item = original.get(key)
                items.append({"setting_key": key,
                              "setting_type": item["setting_type"] if item else "string",
                              "setting_content": item["setting_content"] if item else ""})
            if items:
                admin.request("/admin-api/settings", "PUT", {"items": items})
            for comment_id in reversed(comments):
                admin.request(f"/admin-api/comments/{comment_id}", "DELETE")
            for account_id in accounts:
                admin.request(f"/admin-api/admin-accounts/{account_id}", "DELETE")
        finally:
            server.shutdown()
            server.server_close()
            thread.join(timeout=5)
    print("Backend security and SMTP regression tests passed")


if __name__ == "__main__":
    require(os.environ.get("NEHEX_INTEGRATION_TEST") == "1",
            "Run through backend-integration.sh against disposable PostgreSQL/Redis only")
    base, jar_path, article_id = sys.argv[1:]
    require(urllib.parse.urlsplit(base).hostname in ("127.0.0.1", "localhost"),
            "Integration server must be on loopback")
    run(base, jar_path, int(article_id))
