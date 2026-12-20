import mmap
import os
import sys
import tempfile
import unittest
from pathlib import Path
from types import SimpleNamespace

import smoke_test


@unittest.skipUnless(sys.platform == "darwin", "uses macOS lsof text mappings")
class SmokeEngineTests(unittest.TestCase):
    def test_only_a_mapped_engine_counts_as_loaded(self):
        smoke = object.__new__(smoke_test.SmokeTest)
        smoke.instance = SimpleNamespace(pid=os.getpid())
        with tempfile.TemporaryDirectory() as tmp:
            version = Path(tmp) / smoke_test.CHROME_ENGINE_FRAMEWORK / "Versions" / "160.0"
            version.mkdir(parents=True)
            fd = os.open(version, os.O_RDONLY)
            try:
                self.assertNotIn("OpenArc Framework", smoke.mapped_engines())
            finally:
                os.close(fd)

            binary = version / "OpenArc Framework"
            binary.write_bytes(b"test")
            with binary.open("rb") as file, mmap.mmap(file.fileno(), 0, access=mmap.ACCESS_READ) as mapping:
                self.assertEqual(mapping[:], b"test")
                self.assertIn("OpenArc Framework", smoke.mapped_engines())
