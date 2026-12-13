"""Check the native Peek animation before its first presentation."""
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


@unittest.skipUnless(sys.platform == "darwin", "macOS compositor")
class PeekLayerTests(unittest.TestCase):
    def test_opening_layers_start_together_at_commit(self):
        here = Path(__file__).resolve().parent
        shim = here.parents[1] / "Desktop/openarc-native/shim/openarc_native_pip_mac.m"
        with tempfile.TemporaryDirectory() as directory:
            binary = Path(directory) / "peek-opening"
            subprocess.run(["xcrun", "--sdk", "macosx", "clang", "-fobjc-arc", "-Werror",
                            here / "fixtures/peek_opening.m", shim, "-framework", "Cocoa",
                            "-framework", "QuartzCore", "-o", binary], check=True)
            subprocess.run([binary], check=True)


if __name__ == "__main__":
    unittest.main()
