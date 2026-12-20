"""Switching engines needs a deterministic starter tab, even when it stays in the background."""
from contextlib import closing
from pathlib import Path
import sqlite3
import tempfile
import unittest

from checks import Driver


class EngineFixture(unittest.TestCase):
    def test_starter_url_changes_only_in_the_ephemeral_switch_profile(self):
        with tempfile.TemporaryDirectory() as folder:
            source = Path(folder)
            with closing(sqlite3.connect(source / "OpenArc.sqlite")) as db, db:
                db.execute("CREATE TABLE browser_tabs (id INTEGER, placement TEXT, url_string TEXT, page_title TEXT)")
                db.execute("INSERT INTO browser_tabs VALUES (7, 'temporary', 'https://www.google.com/', 'Google')")
                db.execute("INSERT INTO browser_tabs VALUES (8, 'app', 'https://www.google.com/', 'Google')")
                db.execute("INSERT INTO browser_tabs VALUES (9, 'temporary', 'https://example.test/', 'Google')")
            original = (source / "OpenArc.sqlite").read_bytes()
            driver = Driver()
            driver.site = "test.localhost:4573"
            with driver.session_fixture(source) as same:
                self.assertEqual(same, source)
            driver.switching_engines = True
            with driver.session_fixture(source) as fixture:
                with closing(sqlite3.connect(fixture / "OpenArc.sqlite")) as db:
                    self.assertEqual(db.execute("SELECT id, url_string FROM browser_tabs ORDER BY id").fetchall(), [
                        (7, "http://test.localhost:4573/engine-starter.html"),
                        (8, "https://www.google.com/"),
                        (9, "https://example.test/"),
                    ])
            self.assertFalse(fixture.exists())
            self.assertEqual((source / "OpenArc.sqlite").read_bytes(), original)
