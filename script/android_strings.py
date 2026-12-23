#!/usr/bin/env python3
"""Writes the Android app's string resources from the iOS and Mac string tables (docs/android-app.md, Strings).

A key's English text makes its resource name: "Close Other Tabs" is R.string.close_other_tabs, and "Realm: %@" is
realm_arg. Only names the Kotlin code and manifests use are written. Android's own strings are in
Android/strings/android.json: {"English text": {"ru": "…"}}, translated to every language of the tables.

  android_strings.py [--out DIR]     write res/values*/strings.xml (default Android/ui/build/generated/openarcStrings)
  android_strings.py find TEXT       resource names whose English contains TEXT
  android_strings.py check           fail on a missing translation of Android's own strings
"""

import argparse
import json
from pathlib import Path
import re
import sys
from xml.sax.saxutils import escape

ROOT = Path(__file__).resolve().parent.parent
TABLES = [
    (ROOT / "Sources/BrowseriOS/Resources", "Mobile.strings"),
    (ROOT / "Sources/Browser/Resources", "Localizable.strings"),
    (ROOT / "Sources/OpenArcWidgets", "Localizable.strings"),
    (ROOT / "Sources/BrowseriOS/Resources", "InfoPlist.strings"),
]
OWN = ROOT / "Android/strings/android.json"
DEFAULT_OUT = ROOT / "Android/ui/build/generated/openarcStrings"
PAIR = re.compile(r'^\s*(?:"((?:[^"\\]|\\.)*)"|(\w+))\s*=\s*"((?:[^"\\]|\\.)*)"\s*;', re.M | re.S)
COMMENT = re.compile(r"/\*.*?\*/", re.S)
ARGUMENT = re.compile(r"%(?:(\d+)\$)?(@|(?:l|ll)?[du]|\.\d+f|f|s)")
USE = re.compile(r"R\.string\.(\w+)|@string/(\w+)")
# Resource folders for languages whose code Android changed, and for scripts, whose own folders (b+zh+Hans) Chromium's
# build cannot name.
FOLDERS = {"he": "iw", "id": "in", "zh-Hans": "zh-rCN", "zh-Hant": "zh-rTW"}


def unescape(text):
    escapes = {"n": "\n", "t": "\t", '"': '"', "\\": "\\", "'": "'"}
    text = re.sub(r"\\U([0-9a-fA-F]{4})", lambda match: chr(int(match[1], 16)), text)
    return re.sub(r"\\(.)", lambda match: escapes.get(match[1], match[1]), text, flags=re.S)


def read_table(path):
    if not path.exists():
        return {}
    data = path.read_bytes()
    text = data.decode("utf-16" if data[:2] in (b"\xff\xfe", b"\xfe\xff") else "utf-8")
    pairs = PAIR.findall(COMMENT.sub("", text))
    return {unescape(quoted or bare): unescape(value) for quoted, bare, value in pairs}


def languages():
    return sorted(path.stem for path in TABLES[0][0].glob("*.lproj"))


def slug(key):
    words = ARGUMENT.sub(lambda match: " arg " if match[2] in "@s" else " num ", key).replace("%%", " percent ")
    name = re.sub(r"[^a-z0-9]+", "_", words.lower().replace("’", "").replace("'", "")).strip("_")[:72].strip("_")
    return name if name and not name[0].isdigit() else f"n_{name}"


def tables():
    """name -> (English key, {language: text}); the first table with a key wins.

    Every name starts with oa_: the APK has Chrome's strings too, and many would share a name with other words.
    """
    found = {}
    names = {}
    everything = languages()
    own = json.loads(OWN.read_text()) if OWN.exists() else {}
    sources = [{language: read_table(folder / f"{language}.lproj" / name) for language in everything}
               for folder, name in TABLES]
    for source in sources:
        for key in source["en"]:
            if key in found:
                continue
            found[key] = {language: source[language][key] for language in everything if key in source[language]}
    for key, texts in own.items():
        found.setdefault(key, {"en": key, **texts})
    for key in found:
        name = "oa_" + slug(key)
        base, number = name, 2
        while name in names:
            name, number = f"{base}_{number}", number + 1
        names[name] = (key, found[key])
    return names


def used_names():
    names = set()
    for module in (ROOT / "Android").iterdir():
        source = module / "src"
        if not source.is_dir():
            continue
        for path in source.rglob("*"):
            if path.suffix in (".kt", ".xml", ".java"):
                for match in USE.finditer(path.read_text()):
                    names.add(match[1] or match[2])
    return names


def android_text(text):
    count = 0

    def argument(match):
        nonlocal count
        count += 1
        position = match[1] or count
        kind = match[2]
        return f"%{position}$" + ("s" if kind in "@s" else kind.lstrip("l").replace("u", "d"))

    has_arguments = ARGUMENT.search(text) is not None
    if has_arguments:
        text = ARGUMENT.sub(argument, text)
    text = escape(text.replace("\\", "\\\\")).replace("'", "\\'").replace('"', '\\"').replace("\n", "\\n")
    if text[:1] in "@?":
        text = "\\" + text
    if text != text.strip() or "  " in text:
        text = f'"{text}"'
    return text, not has_arguments and "%" in text


def write(out):
    known = tables()
    used = used_names()
    # Names the app declares itself, in res/values.
    declared = set()
    for path in (ROOT / "Android").glob("*/src/*/res/values/*.xml"):
        declared.update(re.findall(r'<string name="(\w+)"', path.read_text()))
    missing = sorted(used - known.keys() - declared)
    if missing:
        sys.exit("error: no such string: " + ", ".join(missing) + "\n(find one with script/android_strings.py find TEXT, "
                 "or add it to Android/strings/android.json)")
    written = set()
    for language in languages():
        folder = "values" if language == "en" else "values-" + FOLDERS.get(
            language, re.sub(r"^(\w+)-(\w\w)$", r"\1-r\2", language))
        lines = ['<?xml version="1.0" encoding="utf-8"?>', "<!-- Written by script/android_strings.py. -->", "<resources>"]
        for name in sorted((used & known.keys()) - declared):
            text = known[name][1].get(language)
            if text is None:
                continue
            body, unformatted = android_text(text)
            lines.append(f'    <string name="{name}"' + (' formatted="false"' if unformatted else "") + f">{body}</string>")
        lines.append("</resources>\n")
        path = out / folder / "strings.xml"
        path.parent.mkdir(parents=True, exist_ok=True)
        contents = "\n".join(lines)
        if not path.exists() or path.read_text() != contents:
            path.write_text(contents)
        written.add(path)
    for old in set(out.glob("values*/strings.xml")) - written:
        old.unlink()
        old.parent.rmdir()


def check():
    own = json.loads(OWN.read_text()) if OWN.exists() else {}
    problems = []
    for key, texts in own.items():
        lost = [language for language in languages() if language != "en" and language not in texts]
        if lost:
            problems.append(f"{key!r}: no {', '.join(lost)}")
        for language, text in texts.items():
            if len(ARGUMENT.findall(text)) != len(ARGUMENT.findall(key)):
                problems.append(f"{key!r}: {language} has other arguments")
    if problems:
        sys.exit("\n".join(problems))
    print(f"{len(own)} Android strings in {len(languages())} languages")


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    parser.add_argument("command", nargs="?", choices=["write", "find", "check"], default="write")
    parser.add_argument("text", nargs="?", default="")
    parser.add_argument("--out", type=Path, default=DEFAULT_OUT)
    options = parser.parse_args()
    if options.command == "find":
        for name, (key, texts) in sorted(tables().items()):
            if options.text.lower() in key.lower() or options.text.lower() in texts["en"].lower():
                print(f"{name}\t{texts['en']!r}")
    elif options.command == "check":
        check()
    else:
        write(options.out)


if __name__ == "__main__":
    main()
