"""Exercise the host's package command with temporary Windows and Linux outputs."""

from pathlib import Path
import subprocess
import tempfile
import unittest


BUILD = Path(__file__).resolve().parent / "chromium_host/engine_build.sh"
TAG = "123.0.0.2"


class ChromiumManifest(unittest.TestCase):
    def package(self, target, cpu, manifest, renderer='current'):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            src = root / "chromium/src"
            out = src / "out" / f"OpenArc_{cpu}"
            credits = out / "gen/components/resources/about_credits.html"
            credits.parent.mkdir(parents=True)
            credits.write_text("credits")
            (src / ".openarc-engine-base").write_text(TAG)
            (out / "locales").mkdir()
            if target == "win-arm64":
                (out / "toolchain.ninja").write_text(
                    "  command = run.py ./clang_x64_v8_arm64/mksnapshot --startup_blob snapshot_blob.bin")
                for prefix in ["", "clang_x64_v8_arm64"]:
                    rules = out / prefix / "obj/v8/v8_base_without_compiler.ninja"
                    rules.parent.mkdir(parents=True)
                    rules.write_text("defines = -DV8_TARGET_ARCH_ARM64")
            for name in ("chrome.exe", "chrome.dll", "chrome", "resources.pak", "locales/en-US.pak", ".openarc-layer"):
                (out / name).write_text("fixture")
            if target != "linux" and renderer is not None:
                (out / "chrome_renderer.dll").write_text(renderer)
            stale = out / "123.0.0.1.manifest"
            stale.write_text("stale")
            current = out / f"{TAG}.manifest"
            if manifest == "symlink":
                (out / "source").write_text("current")
                current.symlink_to("source")
            elif manifest != "missing":
                current.write_text("" if manifest == "empty" else "current")

            dist = root / "artifacts/dist"
            dist.mkdir(parents=True)
            previous = dist / "previous"
            previous.write_text("previous package")
            # Each case owns its checkout. macOS ships no flock.
            lock = root / "flock"
            lock.write_text("#!/bin/sh\nexit 0\n")
            lock.chmod(0o700)
            env = dict(HOME=directory, PATH=f"{directory}:/usr/bin:/bin", CHROMIUM_TAG=TAG,
                       CHROME_ENGINE_TARGET=target, CHROME_ENGINE_ROOT=directory, CHROME_ENGINE_LINUX_ROOT=directory)
            result = subprocess.run(["bash", BUILD, "package"], env=env, capture_output=True, text=True)
            self.assertEqual(stale.read_text(), "stale")
            if target != "linux" and manifest in ("missing", "empty"):
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(current.name, result.stderr)
                self.assertEqual(previous.read_text(), "previous package")
                return

            if target != "linux" and not renderer:
                self.assertNotEqual(result.returncode, 0)
                self.assertIn("chrome_renderer.dll", result.stderr)
                self.assertEqual(previous.read_text(), "previous package")
                return

            self.assertEqual(result.returncode, 0, result.stderr)
            if target != "linux":
                self.assertEqual((dist / "chrome_renderer.dll").read_text(), renderer)
            self.assertEqual((dist / ".chromium-version").read_text().strip(), TAG)
            expected = [] if target == "linux" else [dist / current.name]
            self.assertEqual(list(dist.glob("*.manifest")), expected)
            for file in expected:
                self.assertFalse(file.is_symlink())
                self.assertEqual(file.read_text(), "current")

    def test_windows_requires_only_the_current_nonempty_manifest(self):
        for target, cpu in (("win", "win_x64"), ("win-arm64", "win_arm64")):
            for manifest in ("regular", "symlink", "missing", "empty"):
                with self.subTest(target=target, manifest=manifest):
                    self.package(target, cpu, manifest)

    def test_windows_requires_separate_renderer_before_replacing_dist(self):
        for target, cpu in (("win", "win_x64"), ("win-arm64", "win_arm64")):
            for renderer in (None, "", "current"):
                with self.subTest(target=target, renderer=renderer):
                    self.package(target, cpu, "regular", renderer)

    def test_linux_ignores_windows_manifests(self):
        self.package("linux", "x64", "missing")


if __name__ == "__main__":
    unittest.main()
