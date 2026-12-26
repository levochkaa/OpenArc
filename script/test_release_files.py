"""Exercise script/release_files.py against a local bucket and a stand-in for gh."""

import contextlib
import hashlib
import io
import os
import sys
import tempfile
import threading
import unittest
from datetime import datetime, timezone
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from pathlib import Path
from unittest import mock
from urllib.parse import parse_qs, urlsplit

sys.path.insert(0, str(Path(__file__).resolve().parent))
import release_files  # noqa: E402

TAG = "v0.6.6-52"


class Bucket(BaseHTTPRequestHandler):
    """Two files a listing page, in the order they were stored."""

    files: dict[str, bytes] = {}
    headers_of: dict[str, dict[str, str]] = {}
    failures = 0

    def log_message(self, *_):
        pass

    def answer(self, status, body=b"", **headers):
        self.send_response(status)
        for name, value in headers.items():
            self.send_header(name, value)
        self.send_header("Content-Length", str(len(body)))
        self.end_headers()
        self.wfile.write(body)

    def do_PUT(self):
        body = self.rfile.read(int(self.headers["Content-Length"]))
        if Bucket.failures:
            Bucket.failures -= 1
            return self.answer(503)
        name = self.path.removeprefix("/releases/")
        Bucket.files[name] = body
        Bucket.headers_of[name] = {key.lower(): value for key, value in self.headers.items()}
        return self.answer(200, ETag=f'"{hashlib.md5(body).hexdigest()}"')

    def do_DELETE(self):
        del Bucket.files[self.path.removeprefix("/releases/")]
        self.answer(204)

    def do_GET(self):
        query = parse_qs(urlsplit(self.path).query)
        start = int(query.get("continuation-token", ["0"])[0])
        names = [name for name in Bucket.files if name.startswith(query.get("prefix", [""])[0])]
        page = "".join(f"<Contents><Key>{name}</Key><Size>{len(Bucket.files[name])}</Size></Contents>"
                       for name in names[start:start + 2])
        more = start + 2 < len(names)
        token = f"<NextContinuationToken>{start + 2}</NextContinuationToken>" if more else ""
        self.answer(200, f'<ListBucketResult xmlns="http://s3.amazonaws.com/doc/2006-03-01/"><IsTruncated>'
                         f'{str(more).lower()}</IsTruncated>{token}{page}</ListBucketResult>'.encode())


class ReleaseFilesTests(unittest.TestCase):
    def setUp(self):
        Bucket.files, Bucket.headers_of, Bucket.failures = {}, {}, 0
        server = ThreadingHTTPServer(("127.0.0.1", 0), Bucket)
        threading.Thread(target=server.serve_forever, daemon=True).start()
        self.addCleanup(server.server_close)
        self.addCleanup(server.shutdown)
        environment = {
            "OPENARC_RELEASES_S3_ENDPOINT": f"http://127.0.0.1:{server.server_port}",
            "OPENARC_RELEASES_S3_BUCKET": "releases",
            "OPENARC_RELEASES_S3_KEY_ID": "id",
            "OPENARC_RELEASES_S3_SECRET": "secret",
        }
        for patch in (mock.patch.dict(os.environ, environment), mock.patch.object(release_files.time, "sleep"),
                      contextlib.redirect_stdout(io.StringIO())):
            patch.__enter__()
            self.addCleanup(patch.__exit__, None, None, None)
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.folder = Path(folder.name)

    def files(self, *names):
        for name in names:
            (self.folder / name).write_bytes(name.encode())
        return [self.folder / name for name in names]

    def test_signature_matches_awss_example(self):
        # GET Object of the Signature Version 4 documentation for S3.
        to = release_files.Settings("https://us-east-1.example", "", "AKIAIOSFODNN7EXAMPLE",
                                    "wJalrXUtnFEMI/K7MDENG/bPxRfiCYEXAMPLEKEY")
        headers = {"host": "examplebucket.s3.amazonaws.com", "range": "bytes=0-9",
                   "x-amz-content-sha256": hashlib.sha256(b"").hexdigest()}
        signed = release_files.signature(to, "GET", "/test.txt", headers,
                                         datetime(2013, 5, 24, tzinfo=timezone.utc))
        self.assertTrue(signed["authorization"].endswith(
            "Signature=f0e8bdb87c964420e857bd35b5d6ed310bd44f0170aba48dd91039c6036bdb41"))

    def test_github_gets_the_default_editions_installers_alone(self):
        installers = [
            "OpenArc-Chrome-0.6.6-52-arm64.dmg", "OpenArc-Chrome-0.6.6-52.dmg",
            "OpenArc-Windows-Chrome-0.6.6-52-x64-setup.exe", "OpenArc-Linux-Chrome-0.6.6-52-x86_64.AppImage",
            "openarc_0.6.6.52-1_amd64.deb", "openarc-0.6.6.52-1.x86_64.rpm", "OpenArc-Android-0.6.6-52-arm64.apk",
            "OpenArc-Linux-0.6.6-52-SHA256SUMS"]
        others = [
            "OpenArc-Chrome-0.6.6-52-arm64.zip", "OpenArc-Chrome-arm64-52-51.delta", "OpenArc-Chrome-0.6.6-52.md",
            "OpenArc-Full-0.6.6-52-arm64.dmg", "OpenArc-Windows-Full-0.6.6-52-x64-setup.exe",
            "OpenArc-Linux-Chrome-0.6.6-52-x86_64.AppImage.zsync", "openarc-full_0.6.6.52-1_amd64.deb",
            "openarc-webkitgtk-0.6.6.52-1.x86_64.rpm", "appcast.xml", "appcast-chrome.xml", "desktop-linux.json"]
        with mock.patch.object(release_files.subprocess, "run") as run:
            release_files.upload(TAG, self.files(*others, *installers), "owner/app")
        command = run.call_args.args[0]
        self.assertEqual(command[:4], ["gh", "release", "upload", TAG])
        self.assertEqual([Path(path).name for path in command[4:-3]], installers)
        self.assertEqual(set(Bucket.files), {f"{TAG}/{name}" for name in installers + others})
        # The feeds go up when all they lead to is there.
        self.assertEqual({name.split("/")[1] for name in list(Bucket.files)[-3:]},
                         {"appcast.xml", "appcast-chrome.xml", "desktop-linux.json"})
        self.assertEqual(Bucket.headers_of[f"{TAG}/OpenArc-Full-0.6.6-52-arm64.dmg"]["x-amz-acl"], "public-read")

    def test_a_failed_upload_is_tried_again_and_a_lasting_failure_stops(self):
        Bucket.failures = 2
        release_files.upload(TAG, self.files("OpenArc-Full-arm64-52-51.delta"), "owner/app")
        self.assertEqual(len(Bucket.files), 1)
        Bucket.failures = 3
        with self.assertRaises(SystemExit):
            release_files.upload(TAG, self.files("OpenArc-Full-arm64-52-50.delta"), "owner/app")

    def test_only_updates_no_channel_reads_are_unused(self):
        def release(tag, prerelease=False, draft=False):
            return {"tag_name": tag, "prerelease": prerelease, "draft": draft}

        updates = {"appcast-full.xml": 1, "OpenArc-Full-arm64-2-1.delta": 1, "OpenArc-Full-1-1-arm64.zip": 1,
                   "OpenArc-Full-1-1-arm64.dmg": 1}
        files = {tag: dict(updates) for tag in ("v5", "v4", "v3", "v2", "v1")}
        files["v1"]["desktop-linux.json"] = 1
        releases = [release("v5", draft=True), release("v4", prerelease=True), release("v3"), release("v2"),
                    release("v1")]
        unused = release_files.unused_updates(releases, files)
        # The Beta reads v4, Stable v3, and Linux still v1.
        self.assertEqual(unused, [("v2", name) for name in sorted(updates) if not name.endswith(".dmg")])

    def test_listing_reads_every_page(self):
        with mock.patch.object(release_files.subprocess, "run"):
            release_files.upload(TAG, self.files(*(f"OpenArc-Full-arm64-52-{old}.delta" for old in range(5))), "o/a")
        self.assertEqual(len(release_files.stored(release_files.settings(signed=False))[TAG]), 5)


if __name__ == "__main__":
    unittest.main()
