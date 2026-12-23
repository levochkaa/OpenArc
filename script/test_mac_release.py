"""Exercise what splits the Mac release by architecture, without a real app: cutting a universal bundle down to one
architecture (script/bundle_engines.sh) and joining the appcasts of both (script/merge_appcasts.py)."""

from pathlib import Path
import subprocess
import sys
import tempfile
import unittest

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
from merge_appcasts import AppcastError, merge  # noqa: E402

ARM64_ONLY = "<sparkle:hardwareRequirements>arm64</sparkle:hardwareRequirements>"


def appcast(name, requirement=""):
    return f"<rss>\n  <channel>\n    <item>\n      {requirement}<enclosure url=\"{name}\"/>\n    </item>\n  </channel>\n</rss>\n"


class MergeAppcasts(unittest.TestCase):
    def test_apple_silicon_comes_first(self):
        merged = merge([appcast("arm64", ARM64_ONLY), appcast("x64")])
        self.assertLess(merged.index('"arm64"'), merged.index('"x64"'))
        self.assertEqual((merged.count("<item>"), merged.count("</item>")), (2, 2))
        self.assertTrue(merged.startswith("<rss>\n  <channel>\n    <item>\n"))
        self.assertTrue(merged.endswith("    </item>\n  </channel>\n</rss>\n"))

    def test_one_architecture_stays_as_it_is(self):
        self.assertEqual(merge([appcast("arm64", ARM64_ONLY)]), appcast("arm64", ARM64_ONLY))

    def test_an_order_that_hides_a_build_stops(self):
        for appcasts in ([appcast("x64"), appcast("arm64", ARM64_ONLY)], [appcast("arm64"), appcast("x64")],
                         [appcast("arm64", ARM64_ONLY), "<rss><channel></channel></rss>"]):
            with self.subTest(appcasts), self.assertRaises(AppcastError):
                merge(appcasts)


@unittest.skipUnless(sys.platform == "darwin", "needs lipo")
class ThinBundle(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.app = Path(folder.name) / "Test Browser.app"
        self.resources = self.app / "Contents/Frameworks/Engine.framework/Resources"
        self.resources.mkdir(parents=True)
        for arch in ("arm64", "x86_64"):
            (self.resources / f"snapshot_blob.{arch}.bin").touch()
        (self.app / "Contents/MacOS").mkdir()
        self.binary = self.compile("Contents/MacOS/Test Browser", "arm64", "x86_64")

    def compile(self, path, *archs):
        slices = [argument for arch in archs for argument in ("-arch", arch)]
        source = self.app.parent / "main.c"
        source.write_text("int main(void) { return 0; }\n")
        subprocess.run(["clang", source, *slices, "-o", self.app / path], check=True)
        return self.app / path

    def thin(self, arch):
        return subprocess.run(
            ["/bin/bash", "-euo", "pipefail", "-c", 'source "$0"; openarc_thin_bundle "$1" "$2"',
             SCRIPTS / "bundle_engines.sh", self.app, arch], text=True, capture_output=True)

    def test_one_architecture_is_left(self):
        result = self.thin("x86_64")
        self.assertEqual(result.returncode, 0, result.stderr)
        archs = subprocess.run(["lipo", "-archs", self.binary], check=True, text=True, capture_output=True).stdout
        self.assertEqual(archs.strip(), "x86_64")
        self.assertTrue(self.binary.stat().st_mode & 0o100)
        self.assertEqual([path.name for path in self.resources.iterdir()], ["snapshot_blob.x86_64.bin"])

    def test_a_file_without_the_architecture_stops(self):
        self.compile("Contents/MacOS/tool", "arm64")
        result = self.thin("x86_64")
        self.assertNotEqual(result.returncode, 0)
        self.assertIn("Contents/MacOS/tool has no x86_64", result.stderr)


if __name__ == "__main__":
    unittest.main()
