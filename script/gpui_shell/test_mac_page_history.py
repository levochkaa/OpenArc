"""Run the Mac page adapters' shared navigation checks without opening a window or loading Chromium."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


@unittest.skipUnless(sys.platform == "darwin", "macOS page adapter")
class MacPageHistoryTests(unittest.TestCase):
    def test_toolbar_and_page_menu_skip_initial_blank(self):
        here = Path(__file__).resolve().parent
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "page-history"
            subprocess.run(["xcrun", "--sdk", "macosx", "clang++", "-std=c++20", "-fobjc-arc", "-Werror",
                            "-I", here.parents[1] / "Sources", here / "fixtures/page_history.mm",
                            "-framework", "Foundation", "-o", binary], check=True)
            subprocess.run([binary], check=True)


if __name__ == "__main__":
    unittest.main()
