"""Exercise the Mac build coordinator without Xcode, signing identities or a real app."""

import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest


ROOT = Path(__file__).resolve().parent.parent


@unittest.skipUnless(sys.platform == "darwin", "build.sh uses macOS lockf")
class LocalRelease(unittest.TestCase):
    def setUp(self):
        directory = tempfile.TemporaryDirectory()
        self.addCleanup(directory.cleanup)
        self.root = Path(directory.name)
        self.output = self.root / ".build/local-release/OpenArc.app"
        shutil.copy(ROOT / "build.sh", self.root)
        (self.root / "script").mkdir()
        shutil.copy(ROOT / "script/build_slot.sh", self.root / "script")
        self.stub("uname", "echo arm64")
        self.stub("script/xcode_env.sh", "true")
        self.stub("script/sparkle_tools.sh", """
SPARKLE_TOOLS_DIR=mock
sparkle_tools_ready() { return 0; }
ensure_sparkle_tools() { return 0; }
""")
        self.stub("script/package_graph_cache.sh", "echo packages")
        self.stub("script/generate_xcodeproj.sh", "mkdir generated")
        self.stub("script/gpui_shell.sh", """
[[ $OPENARC_MAC_ARCHS == arm64 && $OPENARC_GPUI_BUILD_HOST == local ]]
if [[ "${2:-}" == --release ]]; then touch gpui-release; else touch gpui-debug; fi
""")
        # Each build waits for its peer. Serial builds will time out.
        self.stub("xcodebuild", """
if [[ $1 == -version ]]; then echo 'Build version mock'; exit; fi
[[ " $* " == *" ARCHS=arm64 ONLY_ACTIVE_ARCH=YES "* ]]
while [[ $# -gt 1 ]]; do
  case "$1" in
    -configuration) config=$2 ;;
    -derivedDataPath) derived=$2 ;;
  esac
  shift
done
echo "$derived" > "$config-$1"
if [[ "$1" == build ]]; then
  until [[ -f Debug-build && -f Release-build ]]; do
    (( SECONDS < 5 )) || exit 1
    sleep .02
  done
else
  [[ "$config" == Debug && -f Debug-passed ]]
fi
[[ "$config-$1" != "$FAIL" ]] || exit 1
touch "$config-passed"
""")
        self.stub("script/prepare_local_release.sh", """
[[ -f Debug-test && -f Release-passed && -f gpui-release && -f gpui-debug ]]
mkdir "$1/OpenArc.app"
""")

    def stub(self, path, body):
        file = self.root / path
        file.write_text("#!/bin/bash\nset -eu\n" + body + "\n")
        file.chmod(0o755)

    def build(self, fail=""):
        return subprocess.run(
            ["./build.sh", "local-release"], cwd=self.root, text=True, capture_output=True, timeout=10,
            env=dict(os.environ, CONFIGURATION="Debug", FAIL=fail, OPENARC_BUILD_SLOT="0",
                     PATH=f"{self.root}:{os.environ['PATH']}"),
        )

    def test_parallel_builds_use_distinct_outputs(self):
        result = self.build()
        self.assertEqual(result.returncode, 0, result.stdout + result.stderr)
        self.assertTrue(self.output.is_dir())
        self.assertNotEqual((self.root / "Debug-build").read_text(), (self.root / "Release-build").read_text())

    def test_local_release_reuses_the_arm_slice_without_changing_the_default(self):
        def library(archs):
            path = subprocess.check_output(
                [ROOT / "script/gpui_shell.sh", "library", "--release"], text=True,
                env=dict(os.environ, OPENARC_MAC_ARCHS=archs, OPENARC_GPUI_BUILD_HOST="local"),
            )
            return Path(path.strip()).parent

        target = ROOT / "Desktop/target"
        self.assertEqual(library("arm64"), target / "aarch64-apple-darwin/release")
        self.assertEqual(library(""), target / "universal/release")

    def test_failed_tests_cannot_leave_a_stale_install(self):
        self.output.mkdir(parents=True)
        self.assertNotEqual(self.build("Debug-test").returncode, 0)
        self.assertTrue((self.root / "Release-passed").exists())
        self.assertFalse(self.output.exists())

    def test_debug_failure_prevents_tests_and_signing(self):
        self.assertNotEqual(self.build("Debug-build").returncode, 0)
        self.assertFalse((self.root / "Debug-test").exists())
        self.assertFalse(self.output.exists())

    def test_release_failure_prevents_signing(self):
        self.assertNotEqual(self.build("Release-build").returncode, 0)
        self.assertTrue((self.root / "Debug-test").exists())
        self.assertFalse(self.output.exists())


if __name__ == "__main__":
    unittest.main()
