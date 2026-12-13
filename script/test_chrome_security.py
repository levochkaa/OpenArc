"""A Chromium version alone cannot identify every Mac page API in a staged framework."""

from pathlib import Path
import subprocess
import unittest


BUNDLE = Path(__file__).with_name("bundle_engines.sh")


class ChromeSecurity(unittest.TestCase):
    def check(self, arches, arm64="", x64=""):
        # Match otool's verbose __objc_methname records, including a similarly named selector.
        script = r'''
set -euo pipefail
source "$1"
xcrun() {
  case "$1" in
    lipo) echo "$arches" ;;
    otool)
      if [[ "$3" == arm64 ]]; then names="$arm64"; else names="$x64"; fi
      [[ "$names" != unreadable ]] || return 1
      echo 'Contents of (__TEXT,__objc_methname) section'
      for name in securityLevel: certificateChain $names; do echo "000000000e92cb98  $name"; done ;;
    *) return 1 ;;
  esac
}
openarc_check_chrome_security "/export/OpenArc Framework.framework"
'''
        result = subprocess.run(["bash", "-c", script, "test", BUNDLE], check=True, text=True,
                                env=dict(PATH="/usr/bin:/bin", arches=arches, arm64=arm64, x64=x64),
                                capture_output=True)
        return result.stdout

    def test_old_thin_framework_warns_without_blocking(self):
        output = self.check("arm64")
        self.assertIn("warning:", output)
        self.assertIn("arm64", output)
        self.assertIn("securityLevel", output)
        self.assertIn("OPENARC_CHROME_ENGINE_EXPORT", output)

    def test_universal_framework_checks_both_slices(self):
        for legacy in ("arm64", "x86_64"):
            output = self.check("x86_64 arm64", "" if legacy == "arm64" else "securityLevel",
                                "" if legacy == "x86_64" else "securityLevel")
            self.assertEqual(output.count("warning:"), 1)
            self.assertIn(legacy, output)
        self.assertEqual(self.check("arm64 x86_64", "securityLevel", "securityLevel"), "")

    def test_unknown_metadata_does_not_claim_a_missing_method(self):
        for output in (self.check("arm64", "unreadable"), self.check("")):
            self.assertIn("note:", output)
            self.assertNotIn("warning:", output)


if __name__ == "__main__":
    unittest.main()
