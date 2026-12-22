#!/usr/bin/env python3
"""The Microsoft Store's listings (script/msstore/listings) as the files Partner Center and compose.swift read.

Usage: listings.py captions FILE            the screenshots' captions, for script/appstore/compose.swift
       listings.py import EXPORT IMAGES     listings.csv in IMAGES, for Import listings

EXPORT is the CSV Partner Center's Export listings gives; its fields and IDs stay. IMAGES is the folder compose.swift
wrote (LOCALE/windows-01-….png), with the shared art (poster.png, box.png, hero.png) beside the languages' folders.
"""
import csv
import json
import sys
from pathlib import Path

LISTINGS = Path(__file__).parent / "listings"
ART = {"StoreLogo720x1080": "poster.png", "StoreLogo1080x1080": "box.png", "PromoImage1920x1080": "hero.png"}
# The same in every language.
SHARED = {"Title": "OpenArc", "DevStudio": "Lev Poznyakov", "CopyrightTrademarkInformation": "© 2026 Lev Poznyakov",
          "OverrideLogosForWin10": "False"}


def listings():
    return {path.stem: json.loads(path.read_text()) for path in sorted(LISTINGS.glob("*.json"))}


def fields(locale, listing, images):
    """The values of a language's column by the export's field names."""
    values = dict(SHARED)
    values["Description"] = listing["description"]
    values["ShortDescription"] = listing["shortDescription"]
    values["AdditionalLicenseTerms"] = listing["licenseTerms"]
    values |= {f"Feature{i}": text for i, text in enumerate(listing["features"], 1)}
    values |= {f"SearchTerm{i}": text for i, text in enumerate(listing["keywords"], 1)}
    paths = dict(ART)
    paths |= {f"DesktopScreenshot{i}": f"{locale}/windows-0{i}-{shot['file']}.png"
              for i, shot in enumerate(listing["screenshots"], 1)}
    values |= {f"DesktopScreenshotCaption{i}": f"{shot['title']}. {shot['detail']}"
               for i, shot in enumerate(listing["screenshots"], 1)}
    for path in paths.values():
        if not (images / path).is_file():
            sys.exit(f"error: no {images / path}")
    # Partner Center wants the uploaded folder's name in front.
    return values | {field: f"{images.name}/{path}" for field, path in paths.items()}


def write_import(export, images):
    with export.open(encoding="utf-8-sig", newline="") as file:
        rows = list(csv.reader(file))
    columns = {locale: fields(locale, listing, images) for locale, listing in listings().items()}
    known = {row[0] for row in rows}
    for locale, values in columns.items():
        if missing := set(values) - known:
            sys.exit(f"error: the export has no {sorted(missing)}")
    with (images / "listings.csv").open("w", encoding="utf-8-sig", newline="") as file:
        writer = csv.writer(file)
        writer.writerow(rows[0][:4] + [locale.lower() for locale in columns])
        for row in rows[1:]:
            if row and row[0]:
                writer.writerow((row + [""] * 4)[:4] + [values.get(row[0], "") for values in columns.values()])
    print(f"{images / 'listings.csv'}: {len(columns)} languages")


def main():
    match sys.argv[1:]:
        case ["captions", file]:
            captions = {locale: {"windows": listing["screenshots"]} for locale, listing in listings().items()}
            Path(file).write_text(json.dumps(captions, ensure_ascii=False, indent=2) + "\n")
        case ["import", export, images]:
            write_import(Path(export), Path(images))
        case _:
            sys.exit(__doc__)


if __name__ == "__main__":
    main()
