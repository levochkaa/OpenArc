#!/usr/bin/env python3
"""Check app string tables, App Store copy and screenshot captions together.

Every language holds the keys of `en` with the same format places (`%@`, `%d`, `%1$@`): in the same order, or, when
every place carries its position, in any order, since both `String(format:)` and the GPUI shell fill those by number.

The GPUI shell (`Desktop/openarc-shell/src`) reads the same tables through `t`, `tf` and `ts`
(`ui/settings/strings.rs`). Two checks keep its interface translated:

- a key written out in a `t("…")`, `tf("…")` or `ts("…")` call exists in `en`, or has a `.windows` / `.linux` text;
- under `src/ui`, no call or field that takes the text a person reads (`.child(…)`, `.aria_label(…)`,
  `TooltipContent::new(…)`, `MenuItem::new(…)`, `TextInput::new(…)`, `title: …`, `label: …` and the like, see
  `SHELL_TEXT`) is given a string literal with words in it. Add the string to `Localizable.strings` and read it with
  `t`. A literal that is the same in every language (a product name, a key cap, a file extension) goes into
  `SHELL_UNTRANSLATED`; identifiers such as `browser.site.back` and `chevron.left` pass by their shape. Test modules
  are not read.
"""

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
SHELL = ROOT / "Desktop/openarc-shell/src"
STRING = r'"(?:[^"\\]|\\.)*"'
# What the shell's interface hands the text a person reads: the calls, then the fields.
SHELL_TEXT = re.compile(
    r"(?:\.child|\.aria_label|\.aria_description|TooltipContent::new|TextInput::new|SharedString::from"
    r"|Menu::new|MenuItem::(?:new|action|os_action|os_submenu|header)|PromptButton::(?:ok|cancel|new))"
    rf"\(\s*&?(?:format!\(\s*)?({STRING})"
    r"|\b(?:title|label|message|detail|confirm|cancel|suppression|placeholder|caption)\s*:\s*(?:Some\(\s*)?&?"
    rf"(?:format!\(\s*)?({STRING})"
)
SHELL_KEY = re.compile(rf"\b(?:t|tf|ts)\(\s*&?({STRING})")
# An element's identifier, a symbol's name, an address: lower-case words joined by punctuation.
SHELL_IDENTIFIER = re.compile(r"[._:/-]*[a-z0-9]+(?:[._:/-]+[a-z0-9]*)*")
# Texts every language writes the same way: product names, key caps, samples of letters.
SHELL_UNTRANSLATED = {"OpenArc", "JavaScript", "CSS", "GitHub", "Tab", "ESC", "Aa", "AA", "aa"}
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


def same_places(tokens, expected):
    if all("$" in token for token in tokens + expected):
        return sorted(tokens) == sorted(expected)
    return tokens == expected


def rust_code(text):
    """A Rust file without its comments and test modules, line numbers kept."""
    out, i, depth, skip = [], 0, 0, None
    while i < len(text):
        if text.startswith("//", i):
            i = text.find("\n", i) if "\n" in text[i:] else len(text)
            continue
        if text[i] == '"' and (i == 0 or text[i - 1] != "'"):
            end = i + 1
            while end < len(text) and text[end] != '"':
                end += 2 if text[end] == "\\" else 1
            literal = text[i : end + 1]
            out.append(literal if skip is None else "\n" * literal.count("\n"))
            i = end + 1
            continue
        if skip is None and (match := re.compile(r"#\[cfg\(test\)\]\s*(?:pub(?:\([^)]*\))?\s+)?mod\s+\w+\s*\{").match(text, i)):
            skip, depth = depth, depth + 1
            out.append("\n" * match.group().count("\n"))
            i = match.end()
            continue
        depth += (text[i] == "{") - (text[i] == "}")
        if skip is not None and depth == skip:
            skip = None
        elif skip is None or text[i] == "\n":
            out.append(text[i])
        i += 1
    return "".join(out)


def shell_strings(keys):
    """The shell reads keys that exist, and writes no words of its own into the interface."""
    problems = []
    for path in sorted(SHELL.rglob("*.rs")):
        code = rust_code(path.read_text())
        where = lambda match: f"{path.relative_to(ROOT)}:{code.count(chr(10), 0, match.start()) + 1}"
        for match in SHELL_KEY.finditer(code):
            key = json.loads(match.group(1))
            if key.startswith("browser.") and not {key, f"{key}.windows", f"{key}.linux"} & keys:
                problems.append(f"{where(match)}: no string for {key}")
        if SHELL / "ui" not in path.parents:
            continue
        for match in SHELL_TEXT.finditer(code):
            text = re.sub(r"\{[^}]*\}", "", json.loads(match.group(1) or match.group(2)))
            words = re.search(r"[^\W\d_]{2}", text)
            if words and not SHELL_IDENTIFIER.fullmatch(text) and text.strip() not in SHELL_UNTRANSLATED:
                problems.append(f"{where(match)}: untranslated {text!r}")
    check(not problems, "GPUI shell:\n" + "\n".join(problems))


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
                check(same_places(tokens, expected[key]), f"{path}: format differs for {key}")
        if (directory, table) == TABLES[0]:
            shell_strings(expected.keys())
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
