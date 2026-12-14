"""Exercise the Mac key monitor with window and event doubles in a separate process."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


@unittest.skipUnless(sys.platform == "darwin", "macOS event monitor")
class PageEscapeTests(unittest.TestCase):
    def test_escape_is_scoped_to_the_page_and_released_with_the_window(self):
        here = Path(__file__).resolve().parent
        shim = here.parents[1] / "Desktop/openarc-native/shim/openarc_native_mac.m"
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "page-escape"
            subprocess.run(["xcrun", "--sdk", "macosx", "clang", "-fobjc-arc", "-Werror",
                            here / "fixtures/page_escape.m", shim, "-Wl,-dead_strip", "-framework", "Cocoa",
                            "-framework", "Quartz", "-framework", "QuartzCore", "-framework", "QuickLookThumbnailing",
                            "-framework", "SecurityInterface", "-framework", "UniformTypeIdentifiers",
                            "-framework", "ImageIO", "-framework", "Security", "-o", binary], check=True)
            subprocess.run([binary], check=True)


if __name__ == "__main__":
    unittest.main()
