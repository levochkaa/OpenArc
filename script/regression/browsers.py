"""The other browsers a journey imports from: a home with made-up data in each one's own layout.

`write(home, site)` fills the home a check starts OpenArc with (`OPENARC_IMPORT_HOME`), so no import reads the person's
browsers. The most recent comes first in the import: Chrome (one profile: three bookmarks and a folder on its bar, six
sites of history), Brave (two profiles, each with a pinned tab), Zen (a Firefox profile with a Space), Vivaldi (a pinned
tab and a workspace), on the Mac Cra (Spaces, a folder and Favorites of its own) and, on the Mac and Windows, the browser
of `Core/openarc-core/tests/fixtures/arc-profile`, given a second profile, three Spaces in the first and one in the
second, and a theme for each.
"""

from __future__ import annotations

import json
import os
import shutil
import sqlite3
import struct
import sys
import time
from pathlib import Path

FIXTURES = Path(__file__).resolve().parents[2] / "Core/openarc-core/tests/fixtures/arc-profile"
HOUR = 3600.0
# Often visited, the first most: the import offers them as Favorites, then as pinned tabs.
SITES = ("mail", "news", "calendar", "maps", "music", "photos", "recipes", "weather", "library", "chess", "trains",
         "garden", "forum", "radio")
SPACES = (("Work", (0.9, 0.3, 0.2)), ("Home", (0.2, 0.6, 0.4)), ("Trips", (0.2, 0.4, 0.9)))


def support_folder(home: Path) -> Path:
    if sys.platform == "darwin":
        return home / "Library/Application Support"
    return home / ("AppData/Local" if sys.platform == "win32" else ".config")


def write(home: Path, site: str) -> None:
    support = support_folder(home)
    mac, windows = sys.platform == "darwin", sys.platform == "win32"
    data = "User Data" if windows else ""
    pages = lambda *names: [bookmark(name.capitalize(), f"{site}/{name}.html") for name in names]  # noqa: E731

    chrome = support / ("Google/Chrome" if mac or windows else "google-chrome") / data
    chromium(chrome, {"Default": "Person 1"}, 0)
    bookmarks(chrome / "Default", [*pages("red", "blue", "green"), folder("Papers", pages("article", "teal"))])
    history(chrome / "Default", [(f"https://{name}.example/", name.capitalize(), 60 - index * 4)
                                 for index, name in enumerate(SITES)], 0)

    brave = support / "BraveSoftware/Brave-Browser" / data
    chromium(brave, {"Default": "Home", "Profile 1": "Studio"}, 1 * HOUR)
    bookmarks(brave / "Default", pages("violet"))
    bookmarks(brave / "Profile 1", pages("orange"))
    windows_left_open(brave / "Default", [("lemon", True, None), ("grape", False, None)])
    windows_left_open(brave / "Profile 1", [("olive", True, None)])
    aged(brave, 1 * HOUR)

    zen = home / ".zen" if not mac and not windows else (home / "AppData/Roaming" if windows else support) / "zen"
    write_zen(zen, site, 2 * HOUR)
    vivaldi = support / "Vivaldi" / data if mac or windows else support / "vivaldi"
    chromium(vivaldi, {"Default": "Person 1"}, 2.5 * HOUR)
    workspaces = {"list": [{"id": 1798479791250, "name": "Errands", "emoji": "\U0001f4bc"}]}
    (vivaldi / "Default/Preferences").write_text(json.dumps({"vivaldi": {"workspaces": workspaces}}))
    in_workspace = {"workspaceId": 1798479791250}
    windows_left_open(vivaldi / "Default", [
        ("peach", True, None), ("plum", False, in_workspace),
        ("melon", False, {**in_workspace, "group": "g", "fixedGroupTitle": "Fruit"})])
    aged(vivaldi, 2.5 * HOUR)
    if mac:
        write_cra(support / "Cra", site, 3 * HOUR)
    if mac or windows:
        write_two_profiles(home, support, 4 * HOUR)


def bookmark(name: str, url: str) -> dict:
    return {"type": "url", "name": name, "url": url}


def folder(name: str, children: list[dict]) -> dict:
    return {"type": "folder", "name": name, "children": children}


def aged(root: Path, age: float) -> None:
    """An import tells when a browser was used by its files too."""
    stamp = time.time() - age
    for file in root.rglob("*"):
        if file.is_file():
            os.utime(file, (stamp, stamp))


def chromium(root: Path, profiles: dict[str, str], age: float) -> None:
    """A Chromium browser's data folder: `Local State`, and each profile's folder."""
    used = time.time() - age
    for index, directory in enumerate(profiles):
        (root / directory).mkdir(parents=True, exist_ok=True)
        (root / directory / "Preferences").write_text("{}")
    (root / "Local State").write_text(json.dumps({"profile": {"info_cache": {
        directory: {"name": name, "active_time": used - index} for index, (directory, name)
        in enumerate(profiles.items())}}}))


def windows_left_open(profile: Path, tabs: list[tuple[str, bool, dict | None]]) -> None:
    """The session file of one window: each tab's page, whether it is pinned, and what Vivaldi keeps about it."""
    def text(value: str, encoding: str = "utf-8") -> bytes:
        data = value.encode(encoding)
        size = len(data) // (2 if encoding == "utf-16-le" else 1)
        return struct.pack("<i", size) + data + bytes(-len(data) % 4)

    def command(number: int, body: bytes, sized: bool = False) -> bytes:
        body = (struct.pack("<i", len(body)) if sized else b"") + body
        return struct.pack("<HB", len(body) + 1, number) + body

    commands = []
    for index, (name, pinned, extra) in enumerate(tabs):
        tab = index + 1
        page = struct.pack("<ii", tab, 0) + text(f"https://{name}.example/") + text(name.capitalize(), "utf-16-le")
        commands += [command(0, struct.pack("<ii", 1, tab)), command(2, struct.pack("<ii", tab, index)),
                     command(6, page, sized=True), command(7, struct.pack("<ii", tab, 0))]
        if pinned:
            commands.append(command(12, struct.pack("<ii", tab, 1)))
        if extra:
            commands.append(command(21, struct.pack("<i", tab) + text(json.dumps(extra)), sized=True))
    (profile / "Sessions").mkdir()
    (profile / "Sessions/Session_13442000000000001").write_bytes(
        b"SNSS" + struct.pack("<i", 3) + b"".join(commands) + command(255, b""))


def bookmarks(profile: Path, bar: list[dict]) -> None:
    roots = {"bookmark_bar": folder("Bookmarks Bar", bar), "other": folder("Other Bookmarks", [])}
    (profile / "Bookmarks").write_text(json.dumps({"roots": roots, "version": 1}))


def history(profile: Path, visited: list[tuple[str, str, int]], age: float) -> None:
    # Chromium's clock: microseconds since 1601.
    last = int((time.time() - age + 11_644_473_600) * 1_000_000)
    db = sqlite3.connect(profile / "History")
    db.execute("CREATE TABLE urls (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, "
               "typed_count INTEGER, last_visit_time INTEGER, hidden INTEGER)")
    db.executemany("INSERT INTO urls (url, title, visit_count, typed_count, last_visit_time, hidden) "
                   "VALUES (?, ?, ?, 0, ?, 0)",
                   [(url, title, visits, last - index) for index, (url, title, visits) in enumerate(visited)])
    db.commit()
    db.close()


def write_zen(root: Path, site: str, age: float) -> None:
    profile = root / "Profiles/abcd1234.Default (release)"
    profile.mkdir(parents=True)
    (root / "profiles.ini").write_text("[Profile0]\nName=Default (release)\nIsRelative=1\n"
                                       "Path=Profiles/abcd1234.Default (release)\nDefault=1\n")
    db = sqlite3.connect(profile / "places.sqlite")
    db.executescript(
        "CREATE TABLE moz_places (id INTEGER PRIMARY KEY, url TEXT, title TEXT, visit_count INTEGER, "
        "hidden INTEGER DEFAULT 0, last_visit_date INTEGER);"
        "CREATE TABLE moz_historyvisits (id INTEGER PRIMARY KEY, place_id INTEGER, visit_type INTEGER);"
        "CREATE TABLE moz_bookmarks (id INTEGER PRIMARY KEY, type INTEGER, fk INTEGER, parent INTEGER, "
        "position INTEGER, title TEXT, guid TEXT);")
    db.execute("INSERT INTO moz_places VALUES (1, ?, 'Violet', 2, 0, ?)",
               (f"{site}/violet.html", int((time.time() - age) * 1_000_000)))
    db.execute("INSERT INTO moz_historyvisits (place_id, visit_type) VALUES (1, 1)")
    db.executemany("INSERT INTO moz_bookmarks VALUES (?, ?, ?, ?, ?, ?, ?)", [
        (1, 2, None, 0, 0, "", "root________"),
        (2, 2, None, 1, 0, "toolbar", "toolbar_____"),
        (3, 1, 1, 2, 0, "Violet", "zenbookmark1")])
    db.commit()
    db.close()
    aged(root, age)


def write_cra(support: Path, site: str, age: float) -> None:
    chromium(support / "Chromium", {"Default": "Person 1"}, age)

    def tab(name: str, parent: str, page: str) -> dict:
        saved = {"savedURL": f"{site}/{page}.html", "savedTitle": page.capitalize()}
        return {"id": name, "parentID": parent, "children": [], "data": {"tab": {"_0": saved}}}

    def container(name: str, kind: str, space: str, children: list[str]) -> dict:
        return {"id": name, "children": children, "data": {"container": {"_0": {kind: {"spaceID": space}}}}}

    (support / "sidebar.json").write_text(json.dumps({
        "spaceOrder": ["READ"],
        "spaces": [{"id": "READ", "title": "Reading", "symbol": "book", "emoji": "", "pinnedContainerID": "P1",
                    "favoritesContainerID": "FAV", "theme": {"colors": ["#2E7D5B"], "intensity": 0.6}}],
        "items": [container("FAV", "favorites", "READ", ["F1"]), tab("F1", "FAV", "teal"),
                  container("P1", "pinned", "READ", ["T1", "D1"]), tab("T1", "P1", "violet"),
                  {"id": "D1", "parentID": "P1", "title": "Papers", "folderSymbol": "doc.text", "children": ["T2"],
                   "data": {"folder": {}}},
                  tab("T2", "D1", "orange")]}))


def write_two_profiles(home: Path, support: Path, age: float) -> None:
    """The committed fixture's browser with three Spaces in its first profile and one in a second, each with a theme."""
    if sys.platform == "win32":
        # A Microsoft Store package there, with the same files in its own folder.
        source = next(FIXTURES.glob("Library/Application Support/*/StorableSidebar.json")).parent
        package = support / f"Packages/TheBrowserCompany.{source.name}_ttt1ap7aakyb4/LocalCache/Local"
        root = package / source.name
        shutil.copytree(source, root, dirs_exist_ok=True)
    else:
        shutil.copytree(FIXTURES, home, dirs_exist_ok=True)
        root = next(support.glob("*/StorableSidebar.json")).parent
    chromium(root / "User Data", {"Default": "Person", "Profile 1": "Office"}, age)
    file = root / "StorableSidebar.json"
    sidebar = json.loads(file.read_text())
    container = next(item for item in sidebar["sidebar"]["containers"] if "spaces" in item)

    def themed(space: dict, color: tuple[float, float, float]) -> dict:
        red, green, blue = color
        flat = {"color": {"red": red, "green": green, "blue": blue, "alpha": 1.0},
                "modifiers": {"overlay": "grain", "intensityFactor": 0.5}}
        look = {"style": {"color": {"_0": {"blendedSingleColor": {"_0": flat}}}}}
        icon = (space.get("customInfo") or {}).get("iconType", {"icon": "star"})
        return {**space, "customInfo": {"iconType": icon, "windowTheme": {"background": {"single": {"_0": look}}}}}

    def added(space_id: str, title: str, profile: dict, color: tuple[float, float, float], page: str) -> None:
        items, tab = f"{space_id}-items", f"{space_id}-tab"
        container["spaces"] += [space_id, themed({
            "id": space_id, "title": title, "profile": profile,
            "containerIDs": ["pinned", items, "unpinned", f"{space_id}-open"]}, color)]
        container["items"] += [
            items, {"id": items, "parentID": None, "childrenIds": [tab], "title": None, "isUnread": False,
                    "data": {"itemContainer": {"containerType": {"spaceItems": {"_0": space_id}}}}},
            tab, {"id": tab, "parentID": items, "childrenIds": [], "title": None, "isUnread": False,
                  "data": {"tab": {"savedURL": f"https://{page}.example/", "savedTitle": page.capitalize()}}}]

    colors = dict(SPACES)
    container["spaces"] = [themed(space, colors[space["title"]]) if isinstance(space, dict) else space
                           for space in container["spaces"]]
    added("TRIPS", "Trips", {"default": True}, colors["Trips"], "trains")
    added("OFFICE", "Desk", {"custom": {"_0": {"directoryBasename": "Profile 1"}}}, (0.6, 0.3, 0.8), "forum")
    file.write_text(json.dumps(sidebar))


if __name__ == "__main__":
    write(Path(sys.argv[1]), sys.argv[2])
