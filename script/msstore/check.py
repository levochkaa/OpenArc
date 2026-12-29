#!/usr/bin/env python3
"""Checks the Microsoft Store's listings against the English one: the same shape, the Store's limits, the same facts.

Usage: check.py [LOCALE...]
"""
import json
import sys
from pathlib import Path

LISTINGS = Path(__file__).parent / "listings"
LANGUAGES = Path(__file__).parents[2] / "Sources/Browser/Resources"
# What no translation changes.
KEPT = ["Ctrl+T", "Shift", "Escape", "CSS", "JavaScript", "MIT", "openarcbrowser.app", "Chromium", "OpenArc"]
# "Free" and "price" as the search terms' languages write them: the Store's policy 10.1.3 bars pricing terms there.
PRICING = ["free", "gratis", "gratuit", "gratuït", "grátis", "gratuito", "kostenlos", "zdarma", "zadarmo", "darmow",
           "ingyenes", "besplat", "brezplač", "ilmainen", "δωρεάν", "бесплатн", "безкоштовн", "ücretsiz", "bedava",
           "miễn phí", "percuma", "ฟรี", "مجان", "مفت", "חינם", "無料", "무료", "免费", "免費", "ফ্রি", "বিনামূল্য", "મફત",
           "मुफ़्त", "मुफ्त", "मोफत", "ಉಚಿತ", "സൗജന്യ", "ମାଗଣା", "ਮੁਫ਼ਤ", "இலவச", "ఉచిత", "price", "cheap"]


def load(locale):
    return json.loads((LISTINGS / f"{locale}.json").read_text())


def problems(locale, source):
    listing = load(locale)
    if list(listing) != list(source):
        return [f"has the keys {list(listing)}"]
    found = []
    if not 0 < len(listing["description"]) <= 10000:
        found.append("description is empty or over 10000 characters")
    if len(listing["description"].split("\n\n")) != len(source["description"].split("\n\n")):
        found.append("description has other paragraphs than the English one")
    found += [f"description lacks {word}" for word in KEPT if word not in listing["description"]]
    if not 0 < len(listing["shortDescription"]) <= 270:
        found.append(f"shortDescription has {len(listing['shortDescription'])} characters, 270 at most")
    if len(listing["features"]) != len(source["features"]):
        found.append("features differ in number")
    found += [f"feature is empty or over 200: {text}" for text in listing["features"] if not 0 < len(text) <= 200]
    keywords = listing["keywords"]
    if not 0 < len(keywords) <= 7 or len(set(keywords)) != len(keywords):
        found.append("keywords: 1 to 7 different ones")
    found += [f"keyword over 40: {text}" for text in keywords if len(text) > 40]
    found += [f"keyword about the price: {text}" for text in keywords if any(word in text.lower() for word in PRICING)]
    if sum(len(text.split()) for text in keywords) > 21:
        found.append("keywords have over 21 words")
    if "https://github.com/levochkaa/OpenArc/blob/main/LICENSE" not in listing["licenseTerms"]:
        found.append("licenseTerms lack the license's address")
    if [shot["file"] for shot in listing["screenshots"]] != [shot["file"] for shot in source["screenshots"]]:
        found.append("screenshots differ")
    for shot in listing["screenshots"]:
        if not 0 < len(shot["title"]) <= 44:
            found.append(f"title over 44: {shot['title']}")
        if not 0 < len(shot["detail"]) <= 90:
            found.append(f"detail over 90: {shot['detail']}")
    text = json.dumps(listing, ensure_ascii=False)
    found += [f"has {mark!r}" for mark in ("\u2014", "  ", "\ufffd") if mark in text]
    if not locale.startswith("en") and listing["description"][:60] == source["description"][:60]:
        found.append("is in English")
    return found


def main():
    source = load("en-US")
    # The app's interface languages, each with a listing. "en" is the Store's en-US.
    wanted = sorted({"en-US" if path.stem == "en" else path.stem for path in LANGUAGES.glob("*.lproj")})
    failed = False
    for locale in sys.argv[1:] or wanted:
        found = problems(locale, source) if (LISTINGS / f"{locale}.json").exists() else ["is missing"]
        failed = failed or bool(found)
        for problem in found:
            print(f"{locale}: {problem}")
    if not failed:
        print("ok")
    return failed


if __name__ == "__main__":
    sys.exit(main())
