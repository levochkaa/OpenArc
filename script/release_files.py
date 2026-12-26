#!/usr/bin/env python3
"""The files of OpenArc's releases: every one goes to the bucket the CDN serves, and the default edition's installers to
the GitHub release too (docs/releasing.md, "Where the files are").

  release_files.py upload TAG FILE… [--repo OWNER/REPO]  put files into the bucket, then GitHub's into its release
  release_files.py list TAG                              the names of a release's files in the bucket
  release_files.py prune [--delete] [--repo OWNER/REPO]  updates no feed offers any more; --delete removes them

`upload` replaces a file of the same name. The bucket's settings are OPENARC_RELEASES_S3_ENDPOINT, _BUCKET, _KEY_ID and
_SECRET. Listing takes no key.
"""

from __future__ import annotations

import argparse
import hashlib
import hmac
import http.client
import json
import os
import re
import subprocess
import sys
import time
import xml.etree.ElementTree as ElementTree
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path
from typing import NamedTuple
from urllib.parse import quote, urlsplit

REPOSITORY = "levochkaa/OpenArc"
ENDPOINT = "https://fra1.digitaloceanspaces.com"
BUCKET = "openarc-releases"
JOBS = 4
ATTEMPTS = 3

# What a person downloads from the GitHub release: the default edition's installers, the APK and the checksums.
GITHUB_FILES = re.compile(
    r"OpenArc-Chrome-[0-9].*\.dmg|OpenArc-Windows-Chrome-.*\.exe|OpenArc-Linux-Chrome-.*\.AppImage"
    r"|openarc_[0-9].*\.deb|openarc-[0-9].*\.rpm|OpenArc-Android-.*\.apk|OpenArc-.*-SHA256SUMS")
# The feeds, which lead to the other files, so they go up last.
FEEDS = re.compile(r"appcast(-[a-z]+)?\.xml|desktop-[a-z]+\.json")
# What only updates read. An installer stays for whoever wants that version.
UPDATE_FILES = re.compile(r".*\.(delta|zip|zsync)|OpenArc-.*\.md")
CONTENT_TYPES = {
    ".dmg": "application/x-apple-diskimage", ".zip": "application/zip", ".xml": "application/xml",
    ".json": "application/json", ".deb": "application/vnd.debian.binary-package", ".rpm": "application/x-rpm",
    ".apk": "application/vnd.android.package-archive", ".md": "text/markdown; charset=utf-8",
}


class Settings(NamedTuple):
    endpoint: str
    bucket: str
    key_id: str
    secret: str

    @property
    def region(self) -> str:
        return urlsplit(self.endpoint).hostname.split(".")[0]


def settings(signed: bool = True) -> Settings:
    names = ("ENDPOINT", "BUCKET", "KEY_ID", "SECRET")
    values = [os.environ.get(f"OPENARC_RELEASES_S3_{name}", "") for name in names]
    found = Settings(values[0] or ENDPOINT, values[1] or BUCKET, values[2], values[3])
    if signed and not (found.key_id and found.secret):
        raise SystemExit("error: set OPENARC_RELEASES_S3_KEY_ID and OPENARC_RELEASES_S3_SECRET")
    return found


def signature(to: Settings, method: str, path: str, headers: dict[str, str], now: datetime) -> dict[str, str]:
    """The headers of an AWS Signature Version 4 request without a query (service `s3`)."""
    stamp = now.strftime("%Y%m%dT%H%M%SZ")
    signed = {name.lower(): value for name, value in headers.items()} | {"x-amz-date": stamp}
    names = ";".join(sorted(signed))
    lines = "".join(f"{name}:{signed[name]}\n" for name in sorted(signed))
    request = f"{method}\n{path}\n\n{lines}\n{names}\n{signed['x-amz-content-sha256']}"
    scope = f"{stamp[:8]}/{to.region}/s3/aws4_request"
    text = f"AWS4-HMAC-SHA256\n{stamp}\n{scope}\n{hashlib.sha256(request.encode()).hexdigest()}"
    key = f"AWS4{to.secret}".encode()
    for part in (*scope.split("/"), text):
        key = hmac.new(key, part.encode(), hashlib.sha256).digest()
    signed["authorization"] = (
        f"AWS4-HMAC-SHA256 Credential={to.key_id}/{scope}, SignedHeaders={names}, Signature={key.hex()}")
    return signed


def request(to: Settings, method: str, target: str, headers: dict[str, str] | None = None, body=None,
            signed: bool = True) -> tuple[int, dict[str, str], bytes]:
    """`target` is a path in the bucket, with a query only for a request that is not signed."""
    address = urlsplit(to.endpoint)
    path = f"/{to.bucket}/{target}"
    headers = dict(headers or {})
    if signed:
        headers |= {"host": address.netloc, "x-amz-content-sha256": "UNSIGNED-PAYLOAD"}
        headers = signature(to, method, path, headers, datetime.now(timezone.utc))
    connection_type = http.client.HTTPSConnection if address.scheme == "https" else http.client.HTTPConnection
    connection = connection_type(address.netloc, timeout=120)
    try:
        connection.request(method, path, body=body, headers=headers)
        answer = connection.getresponse()
        return answer.status, {name.lower(): value for name, value in answer.getheaders()}, answer.read()
    finally:
        connection.close()


def key(tag: str, name: str) -> str:
    return f"{quote(tag, safe='')}/{quote(name, safe='')}"


def put(to: Settings, tag: str, path: Path) -> None:
    """Uploads a file and checks what the bucket has against it."""
    digest = hashlib.md5(usedforsecurity=False)
    with path.open("rb") as file:
        while chunk := file.read(1 << 20):
            digest.update(chunk)
    kind = CONTENT_TYPES.get(path.suffix, "application/octet-stream")
    headers = {
        "content-type": kind, "content-length": str(path.stat().st_size), "x-amz-acl": "public-read",
        # A file replaced before its release goes public must not stay old at the CDN's edges.
        "cache-control": "public, max-age=60" if FEEDS.fullmatch(path.name) else "public, max-age=3600",
    }
    if not FEEDS.fullmatch(path.name):
        headers["content-disposition"] = f'attachment; filename="{path.name}"'
    for attempt in range(1, ATTEMPTS + 1):
        try:
            with path.open("rb") as file:
                status, answer, body = request(to, "PUT", key(tag, path.name), headers, file)
            if status == 200 and answer.get("etag", "").strip('"') == digest.hexdigest():
                print(f"stored {tag}/{path.name}", flush=True)
                return
            problem = f"HTTP {status} {body[:300].decode(errors='replace')}"
            if status in (400, 403, 404):
                break
        except (OSError, http.client.HTTPException) as error:
            problem = str(error)
        time.sleep(attempt * 2)
    raise SystemExit(f"error: {path.name} did not reach the bucket: {problem}")


def stored(to: Settings, prefix: str = "") -> dict[str, dict[str, int]]:
    """The bucket's files with their sizes, by release tag."""
    files: dict[str, dict[str, int]] = {}
    token = ""
    while True:
        query = f"?list-type=2&prefix={quote(prefix, safe='')}"
        if token:
            query += f"&continuation-token={quote(token, safe='')}"
        status, _, body = request(to, "GET", query, signed=False)
        if status != 200:
            raise SystemExit(f"error: listing the bucket answered HTTP {status}")
        page = ElementTree.fromstring(body)
        space = page.tag.removesuffix("ListBucketResult")
        for entry in page.iter(f"{space}Contents"):
            tag, _, name = entry.findtext(f"{space}Key", "").partition("/")
            if name:
                files.setdefault(tag, {})[name] = int(entry.findtext(f"{space}Size", "0"))
        token = page.findtext(f"{space}NextContinuationToken") or ""
        if page.findtext(f"{space}IsTruncated") != "true" or not token:
            return files


def upload(tag: str, paths: list[Path], repository: str) -> None:
    for path in paths:
        if not path.is_file():
            raise SystemExit(f"error: no file {path}")
    to = settings()
    last = [path for path in paths if FEEDS.fullmatch(path.name)]
    for batch in ([path for path in paths if path not in last], last):
        with ThreadPoolExecutor(JOBS) as jobs:
            list(jobs.map(lambda path: put(to, tag, path), batch))
    installers = [str(path) for path in paths if GITHUB_FILES.fullmatch(path.name)]
    if installers:
        subprocess.run(["gh", "release", "upload", tag, *installers, "--repo", repository, "--clobber"], check=True)


def unused_updates(releases: list[dict], files: dict[str, dict[str, int]]) -> list[tuple[str, str]]:
    """The update files and feeds of releases whose feeds no channel reads. `releases` are GitHub's, newest first."""
    published = [release for release in releases if not release["draft"]]
    feeds = {name for names in files.values() for name in names if FEEDS.fullmatch(name)}
    serving = set()
    for channel in (published, [release for release in published if not release["prerelease"]]):
        for feed in feeds:
            serving.add(next((r["tag_name"] for r in channel if feed in files.get(r["tag_name"], {})), None))
    # A draft, or a release GitHub does not list, may still be on its way.
    return [(release["tag_name"], name) for release in published if release["tag_name"] not in serving
            for name in sorted(files.get(release["tag_name"], {}))
            if UPDATE_FILES.fullmatch(name) or FEEDS.fullmatch(name)]


def prune(repository: str, delete: bool) -> None:
    answer = subprocess.run(["gh", "api", f"repos/{repository}/releases?per_page=100"], check=True,
                            capture_output=True, text=True).stdout
    releases = sorted(json.loads(answer), key=lambda r: r["published_at"] or r["created_at"], reverse=True)
    to = settings(signed=delete)
    files = stored(to)
    unused = unused_updates(releases, files)
    for tag, name in unused:
        print(f"{'removing' if delete else 'unused'} {tag}/{name}")
        if delete and (status := request(to, "DELETE", key(tag, name))[0]) not in (200, 204):
            raise SystemExit(f"error: removing {name} answered HTTP {status}")
    print(f"{len(unused)} files, {sum(files[tag][name] for tag, name in unused) / 1e9:.1f} GB")


def main() -> None:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    command = commands.add_parser("upload")
    command.add_argument("tag")
    command.add_argument("files", nargs="+", type=Path)
    command.add_argument("--repo", default=REPOSITORY)
    commands.add_parser("list").add_argument("tag")
    command = commands.add_parser("prune")
    command.add_argument("--delete", action="store_true")
    command.add_argument("--repo", default=REPOSITORY)
    arguments = parser.parse_args()
    if arguments.command == "upload":
        upload(arguments.tag, arguments.files, arguments.repo)
    elif arguments.command == "list":
        print("\n".join(sorted(stored(settings(signed=False), f"{arguments.tag}/").get(arguments.tag, {}))))
    else:
        prune(arguments.repo, arguments.delete)


if __name__ == "__main__":
    sys.exit(main())
