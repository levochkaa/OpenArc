"""Exercise the download registry used by both Chrome bridges without building Chromium."""
from pathlib import Path
import shutil
import subprocess
import tempfile
import unittest


class ActiveDownloadTests(unittest.TestCase):
    @unittest.skipUnless(shutil.which("c++"), "needs a C++20 compiler")
    def test_cancel_only_the_transfer_selected_in_its_profile(self):
        here = Path(__file__).resolve().parent
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "active-downloads"
            subprocess.run([
                "c++", "-std=c++20", "-Wall", "-Wextra", "-Werror",
                "-I", here.parents[1] / "Chromium/engine",
                here / "fixtures/active_downloads.cc", "-o", binary,
            ], check=True)
            subprocess.run([binary], check=True)


if __name__ == "__main__":
    unittest.main()
