#!/usr/bin/env python3
"""The App Store's versions of OpenArc for the website's release notes page, as JSON on stdout.

The public App Store page tells which versions are out and since when; App Store Connect adds each one's build and its
notes in every language. Reads the same OPENARC_ASC_* key as asc_api.py.
"""

from __future__ import annotations

import json
import re
import sys
import urllib.request
from concurrent.futures import ThreadPoolExecutor
from datetime import datetime, timezone
from pathlib import Path

sys.path.insert(0, str(Path(__file__).resolve().parent))
from asc_api import get_all, request  # noqa: E402

APP_ID = "6832347016"
STORE_PAGE = f"https://apps.apple.com/us/app/id{APP_ID}"
LANGUAGES = Path(__file__).resolve().parent.parent / "Website/strings"
# The store asks for no notes with an app's first version.
FIRST_NOTES = "The first OpenArc for iPhone and iPad."


def versions_out(page: str) -> dict[str, str]:
    """When each version came out, from the version history in the store page's data."""
    found = re.findall(r'"primarySubtitle":"(\d+(?:\.\d+)+)","secondarySubtitle":"\w{3} (\w{3} \d\d \d{4} [\d:]{8}) GMT\+0000', page)
    return {
        version: datetime.strptime(date, "%b %d %Y %H:%M:%S").replace(tzinfo=timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ")
        for version, date in found
    }


def site_language(locale: str, languages: set[str]) -> str | None:
    """The site's code for a language of App Store Connect: `de-DE` is `de`, `pt-BR` stays."""
    if locale == "en-US":
        return "en"
    if locale == "no":
        return "nb"
    base = locale.split("-")[0]
    return next((code for code in (locale, base) if code in languages), None)


def notes_by_language(localizations: list[dict], languages: set[str]) -> dict[str, str]:
    notes = {}
    for item in localizations:
        language = site_language(item["attributes"]["locale"], languages)
        text = (item["attributes"].get("whatsNew") or "").strip()
        # Regional English is the site's English page.
        if language and text and not language.startswith("en-"):
            notes[language] = text
    return notes


def main() -> None:
    page_request = urllib.request.Request(STORE_PAGE, headers={"User-Agent": "Mozilla/5.0 (Macintosh) Safari/605.1.15"})
    with urllib.request.urlopen(page_request, timeout=60) as response:
        out = versions_out(response.read().decode())
    if not out:
        sys.exit(f"error: no version history on {STORE_PAGE}; did the page change?")
    languages = {file.stem for file in LANGUAGES.glob("*.json")}

    def release(item: dict) -> dict:
        version = item["attributes"]["versionString"]
        path = f"/v1/appStoreVersions/{item['id']}"
        build = request("GET", f"{path}/build")["data"]["attributes"]["version"]
        notes = notes_by_language(get_all(f"{path}/appStoreVersionLocalizations", {"limit": 50}), languages)
        return {
            "version": version,
            "build": build,
            "publishedAt": out[version],
            "notes": notes.pop("en", FIRST_NOTES),
            "translations": notes,
        }

    versions = get_all(f"/v1/apps/{APP_ID}/appStoreVersions", {"filter[platform]": "IOS", "limit": 50})
    with ThreadPoolExecutor(8) as pool:
        releases = list(pool.map(release, [item for item in versions if item["attributes"]["versionString"] in out]))
    missing = set(out) - {item["version"] for item in releases}
    if missing:
        sys.exit(f"error: App Store Connect lacks {', '.join(sorted(missing))}")
    json.dump(sorted(releases, key=lambda item: item["publishedAt"], reverse=True), sys.stdout, ensure_ascii=False)


if __name__ == "__main__":
    main()
