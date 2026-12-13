"""Check the universal framework merger on synthetic Ladybird resources."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


MERGER = Path(__file__).resolve().with_name("universal_merge.py")
LICENSES = Path("Versions/A/Resources/ladybird/LICENSES.txt.br")


class LadybirdLicenses(unittest.TestCase):
    def merge(self, arm, intel, *, resource=LICENSES, error=None, hide_brotli=False):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            sources = [root / "arm64", root / "x86_64"]
            output = root / "universal"
            for source, contents in zip(sources, (arm, intel)):
                path = source / resource
                path.parent.mkdir(parents=True)
                path.write_bytes(subprocess.check_output(["brotli", "-q", "1", "-c"], input=contents))

            result = subprocess.run([sys.executable, "-I", MERGER, *sources, output], text=True, capture_output=True,
                                    env=dict(os.environ, PATH="") if hide_brotli else None)
            if error:
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(error, result.stderr)
                self.assertFalse(output.exists())
            else:
                self.assertEqual(result.returncode, 0, result.stderr)
                return (output / resource).read_bytes(), [(source / resource).read_bytes() for source in sources]

    def test_keeps_the_original_bundle_covering_both_architectures(self):
        common = b"first\nnotice\nnotice\nlast\n"
        full = b"core_detect\nfirst\nnotice\ncurve25519-dalek-derive\nnotice\nlast\n"
        for index, pair in enumerate(((full, common), (common, full))):
            with self.subTest(larger=index):
                merged, inputs = self.merge(*pair)
                self.assertEqual(merged, inputs[index])

    def test_rejects_incomplete_bundles(self):
        cases = {
            "reordered": (b"a\nb\nc\n", b"a\nc\nb\n"),
            "missing": (b"a\nb\nc\n", b"a\nx\ny\nc\n"),
            "missing repeat": (b"a\nb\nb\nc\n", b"a\nx\nb\ny\nc\n"),
            "empty": (b"", b"a\n"),
            "disjoint": (b"a\nb\n", b"x\ny\n"),
        }
        for name, pair in cases.items():
            with self.subTest(name=name):
                self.merge(*pair, error="neither Ladybird license bundle covers both architectures")

    def test_no_exception_for_other_resources(self):
        for resource in (LICENSES.with_name("other.br"), Path("Resources/other/LICENSES.txt.br")):
            with self.subTest(resource=resource):
                self.merge(b"a\n", b"a\nb\n", resource=resource, error="differ and are not Mach-O files")

    def test_brotli_is_only_needed_for_different_bundles(self):
        merged, inputs = self.merge(b"a\n", b"a\n", hide_brotli=True)
        self.assertEqual(merged, inputs[0])
        self.merge(b"a\n", b"a\nb\n", hide_brotli=True, error="install brotli")


if __name__ == "__main__":
    unittest.main()
