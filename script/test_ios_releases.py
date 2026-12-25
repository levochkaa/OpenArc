#!/usr/bin/env python3
import unittest

from ios_releases import notes_by_language, versions_out


class StoreReleases(unittest.TestCase):
    def test_reads_the_version_history_of_the_store_page(self):
        page = (
            '{"primarySubtitle":"0.6.0","secondarySubtitle":"Wed Dec 23 2026 07:38:08 GMT+0000 (Coordinated Universal Time)"},'
            '{"primarySubtitle":"Free","secondarySubtitle":"Open"}'
        )
        self.assertEqual(versions_out(page), {"0.6.0": "2026-12-23T07:38:08Z"})

    def test_names_languages_as_the_site_does(self):
        def item(locale, text):
            return {"attributes": {"locale": locale, "whatsNew": text}}

        items = [item("en-US", "a "), item("en-GB", "a"), item("de-DE", "b"), item("no", "c"), item("pt-BR", "d"), item("xx", "e"), item("ja", None)]
        self.assertEqual(notes_by_language(items, {"de", "nb", "pt-BR", "ja", "en-GB"}), {"en": "a", "de": "b", "nb": "c", "pt-BR": "d"})


if __name__ == "__main__":
    unittest.main()
