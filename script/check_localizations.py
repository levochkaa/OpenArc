#!/usr/bin/env python3
"""Check app string tables, App Store copy and screenshot captions together."""

import argparse
import json
import re
from pathlib import Path

ROOT = Path(__file__).resolve().parents[1]
TABLES = [
    ("Browser/Resources", "Localizable"),
    ("Browser/Permissions", "InfoPlist"),
    ("BrowseriOS/Resources", "Mobile"),
    ("BrowseriOS/Resources", "InfoPlist"),
    ("OpenArcWidgets", "Localizable"),
]
FORMAT = re.compile(r"%(?:\d+\$)?(?:ll|l)?[diusf@%]")
ENTRY = re.compile(r'^("(?:[^"\\]|\\.)*")\s*=\s*("(?:[^"\\]|\\.)*");$')


def language(locale):
    aliases = {"en-US": "en", "fr-FR": "fr", "es-ES": "es", "no": "nb"}
    if locale in aliases:
        return aliases[locale]
    if locale.startswith(("pt-", "zh-", "es-", "en-", "fr-")):
        return locale
    return locale.split("-")[0]


def check(condition, detail):
    if not condition:
        raise ValueError(detail)


def strings(path):
    # GPUI reads a quoted key and value per line. Keep its input compatible with Apple.
    result = {}
    for number, line in enumerate(path.read_text().splitlines(), 1):
        line = line.strip()
        if not line or line.startswith(("//", "/*", "*")):
            continue
        match = ENTRY.fullmatch(line)
        check(match, f"{path}:{number}: expected a quoted key and value")
        key, text = map(json.loads, match.groups())
        check(key not in result, f"{path}:{number}: duplicate key {key}")
        check(text.strip() and "◇" not in text, f"{path}:{number}: unfinished {key}")
        result[key] = FORMAT.findall(text)
    return result


def main():
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument("--keywords", action="store_true", help="also check the private keywords files")
    args = parser.parse_args()
    shots = json.loads((ROOT / "script/appstore/captions.json").read_text())
    locales = set(shots)
    languages = {language(locale) for locale in locales}
    metadata = ROOT / "fastlane/metadata"
    check({p.parent.name for p in metadata.glob("*/name.txt")} == locales, "Store locales differ")
    check(len(languages) == len(locales), "Duplicate language mapping")
    gpui = (ROOT / "Desktop/openarc-shell/src/ui/settings/strings.rs").read_text()
    check(set(re.findall(r'^    "([a-zA-Z-]+)" => "', gpui, re.M)) == languages, "GPUI languages differ")
    count = 0
    for directory, table in TABLES:
        base = ROOT / "Sources" / directory
        file = f"{table}.strings"
        check({p.parent.stem for p in base.glob(f"*.lproj/{file}")} == languages, f"{directory}/{file}: locales differ")
        expected = strings(base / "en.lproj" / file)
        count += len(expected)
        for code in sorted(languages):
            path = base / f"{code}.lproj" / file
            actual = strings(path)
            check(actual.keys() == expected.keys(), f"{path}: {actual.keys() ^ expected.keys()}")
            for key, tokens in actual.items():
                check(tokens == expected[key], f"{path}: format differs for {key}")
    limits = {"name": 30, "subtitle": 30, "promotional_text": 170, "description": 4000, "release_notes": 4000}
    if args.keywords:
        limits["keywords"] = 100
    for locale, sets in shots.items():
        for field, limit in limits.items():
            path = metadata / locale / f"{field}.txt"
            value = path.read_text().strip()
            check(0 < len(value) <= limit, f"{path}: {len(value)} characters")
        check(sets.keys() == {"iphone", "ipad", "duo"}, f"{locale}: missing device")
        for device, rows in sets.items():
            files = [row["file"] for row in rows]
            check(files == [row["file"] for row in shots["en-US"][device]], f"{locale}/{device}: order")
            check(len(set(files)) == len(files) == (8 if device == "iphone" else 5), f"{locale}/{device}: count")
            check(all(row["title"].strip() and row["detail"].strip() for row in rows), f"{locale}/{device}: copy")
    print(f"{len(locales)} locales, {count} app strings per locale, {len(locales) * 18} screenshot captions")


if __name__ == "__main__":
    main()
