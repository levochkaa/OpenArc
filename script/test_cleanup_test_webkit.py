import os
from pathlib import Path
import subprocess
import sys
from tempfile import TemporaryDirectory
import unittest
from unittest.mock import patch

import cleanup_test_webkit as cleanup


class TestWebKitStores(unittest.TestCase):
    def setUp(self):
        temp = TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name).resolve()
        self.smoke = self.root / (cleanup.PREFIX + "smoketest.r12181234abc")
        self.smoke.mkdir()
        self.old(self.smoke)

    @staticmethod
    def old(path):
        os.utime(path, (1, 1))

    @patch.object(cleanup, "in_use", return_value=set())
    def test_prunes_only_owned_test_names(self, _):
        for name in ("com.levochkaa.OpenArc", cleanup.PREFIX + "smoketest.personal",
                     cleanup.PREFIX + "scout-work", cleanup.PREFIX + "parity-gpui.dev"):
            store = self.root / name
            store.mkdir()
            self.old(store)
        cleanup.collect(self.root)
        self.assertTrue(self.smoke.exists())
        cleanup.collect(self.root, [p.name for p in self.root.iterdir()], apply=True)
        self.assertFalse(self.smoke.exists())
        self.assertEqual(len(list(self.root.iterdir())), 4)

    @patch.object(cleanup, "in_use", return_value=set())
    def test_fresh_descendant_defers_cleanup_until_finished(self, _):
        (self.smoke / "db").touch()
        self.old(self.smoke)
        cleanup.collect(self.root, apply=True)
        self.assertTrue(self.smoke.exists())
        cleanup.collect(self.root, [self.smoke.name], apply=True)
        self.assertFalse(self.smoke.exists())

    @patch.object(cleanup, "in_use", return_value=set())
    def test_no_symlinks(self, _):
        link = self.root / (cleanup.PREFIX + "parity-appkit")
        link.symlink_to(self.smoke)
        (self.smoke / "link").symlink_to(self.root)
        cleanup.collect(self.root, [self.smoke.name, link.name], apply=True)
        self.assertTrue(link.is_symlink())
        self.assertTrue(self.smoke.is_dir())

    @patch.object(subprocess, "check_output")
    def test_keeps_running_and_open_stores(self, command):
        other = self.root / (cleanup.PREFIX + "parity-gpui")
        other.mkdir()
        self.old(other)
        command.side_effect = [f'bundleID="{self.smoke.name}"'.encode(), f'n{other}/db'.encode()]
        cleanup.collect(self.root, apply=True)
        self.assertTrue(self.smoke.exists())
        self.assertTrue(other.exists())

    @patch.object(subprocess, "check_output", return_value=b"")
    def test_no_process_list(self, _):
        with self.assertRaises(OSError):
            cleanup.collect(self.root, apply=True)
        self.assertTrue(self.smoke.exists())

    @patch.object(subprocess, "check_output", side_effect=[b'bundleID="example"', b""])
    def test_no_open_file_list(self, _):
        with self.assertRaises(OSError):
            cleanup.collect(self.root, apply=True)
        self.assertTrue(self.smoke.exists())

    def test_replaced_during_scan(self):
        def replace(root):
            self.smoke.rename(root / "previous")
            self.smoke.mkdir()
            self.old(self.smoke)
            return set()

        with patch.object(cleanup, "in_use", side_effect=replace):
            cleanup.collect(self.root, apply=True)
        self.assertTrue(self.smoke.exists())

    @unittest.skipUnless(sys.platform == "darwin", "requires macOS application and file lists")
    def test_real_open_file_blocks_teardown(self):
        with (self.smoke / "db").open("wb"):
            cleanup.collect(self.root, [self.smoke.name], apply=True)
            self.assertTrue(self.smoke.exists())
        cleanup.collect(self.root, [self.smoke.name], apply=True)
        self.assertFalse(self.smoke.exists())

    @patch.object(cleanup, "in_use", return_value=set())
    def test_stale_leftover(self, _):
        cleanup.collect(self.root, apply=True)
        self.assertFalse(self.smoke.exists())
