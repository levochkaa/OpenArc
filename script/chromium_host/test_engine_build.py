"""Exercise the host build script on a temporary checkout with no real GN, compiler or key."""

import os
from pathlib import Path
import subprocess
import sys
import tempfile
import unittest


class EngineBuild(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.src = self.root / "chromium/src"
        self.src.mkdir(parents=True)
        (self.root / "openarc/repo/Sources").mkdir(parents=True)
        if not Path("/usr/bin/sha256sum").exists():
            checksum = self.root / "sha256sum"
            checksum.write_text('#!/bin/sh\nexec shasum -a 256 "$@"\n')
            checksum.chmod(0o700)
        (self.src / ".openarc-engine-base").write_text("test")
        self.key = self.root / ".config/openarc-release/google-api-key"
        self.key.parent.mkdir(parents=True)
        for name in ("flock", "gn", "autoninja", "ionice", "nice", "openarc/repo/Chromium/engine/apply.sh",
                     "chrome-engine-tools/win-toolchain/env.sh"):
            stub = self.root / name
            stub.parent.mkdir(parents=True, exist_ok=True)
            stub.write_text("#!/bin/sh\ntrue\n")
            stub.chmod(0o700)

    def invoke(self, command, target="linux", success=True, **options):
        env = dict(HOME=str(self.root), PATH=f"{self.root}:/usr/bin:/bin", CHROMIUM_TAG="test", NINJA_JOBS="1",
                   CHROME_ENGINE_ROOT=str(self.root), CHROME_ENGINE_LINUX_ROOT=str(self.root),
                   CHROME_ENGINE_MAC_ROOT=str(self.root), CHROME_ENGINE_TARGET=target, **options)
        if command == "gen":
            env["EXTRA_GN_ARGS"] = "custom_option = true"
        result = subprocess.run(["bash", "-x", Path(__file__).with_name("engine_build.sh"), command],
                                env=env, capture_output=True)
        self.assertEqual(result.returncode == 0, success)
        self.assertFalse(b"test_marker" in result.stdout + result.stderr)

    def test_mac_snapshot_generator_uses_target_return_address_format(self):
        arm = self.src / "build/config/arm.gni"
        arm.parent.mkdir(parents=True)
        original = 'if ((is_android || is_linux) && target_cpu == "arm64") {'
        arm.write_text(original)
        for platform in ("win", "mac", "mac"):
            subprocess.run([sys.executable, Path(__file__).with_name("crossfix.py"), self.src, platform],
                           check=True, capture_output=True)
            expected = original if platform == "win" else original.replace(
                "is_linux", '(is_linux && target_os != "mac")')
            self.assertEqual(arm.read_text(), expected)

    def test_incremental_mac_build_rejects_mixed_snapshot_abi(self):
        version = self.root / "chrome-engine-tools/xcode_binaries/Contents/version.plist"
        version.parent.mkdir(parents=True)
        version.touch()
        self.invoke("gen", "mac")
        out = self.src / "out/OpenArc_arm64"
        host = out / "clang_x64_v8_arm64/obj/v8/v8_base_without_compiler.ninja"
        target = out / "obj/v8/v8_base_without_compiler.ninja"
        defines = "defines = -DV8_TARGET_ARCH_ARM64"
        for file in (host, target):
            file.parent.mkdir(parents=True)
            file.write_text(defines)
        host.write_text(defines + " -DV8_ENABLE_CONTROL_FLOW_INTEGRITY")
        self.invoke("build", "mac", success=False)
        self.assertFalse((out / ".openarc-layer").exists())
        host.write_text(defines)
        self.invoke("build", "mac")
        self.assertTrue((out / ".openarc-layer").is_file())

    def test_generation(self):
        self.key.write_text("test_marker-1\n")
        self.key.chmod(0o600)
        for target, out in (("mac", "OpenArc_arm64"), ("mac-x64", "OpenArc_x64"), ("linux", "OpenArc_x64"),
                            ("win", "OpenArc_win_x64"), ("win-arm64", "OpenArc_win_arm64")):
            with self.subTest(target=target):
                self.invoke("gen", target)
                args = self.src / "out" / out / "args.gn"
                self.assertEqual(args.stat().st_mode & 0o777, 0o600)
                self.assertTrue(args.read_text().splitlines().count('google_api_key = "test_marker-1"') == 1)
                cpu = "arm64" if target in ("mac", "win-arm64") else "x64"
                self.assertIn(f'target_cpu = "{cpu}"', args.read_text().splitlines())
                modified = args.stat().st_mtime_ns
                self.invoke("gen", target)
                self.assertEqual(args.stat().st_mtime_ns, modified)

    def test_layer_hash_ignores_directory_markers_but_tracks_sources(self):
        self.invoke("gen")
        repo = self.root / "openarc/repo"
        layer = self.src / "out/OpenArc_x64/.openarc-layer"

        def build_hash():
            self.invoke("build")
            return layer.read_text().strip()

        original = build_hash()
        self.assertRegex(original, r"^[0-9a-f]{16}$")
        (repo / "Chromium/.gitkeep").touch()
        self.assertEqual(build_hash(), original)
        (repo / "Sources/page.h").write_text("void page();\n")
        self.assertNotEqual(build_hash(), original)

    def test_incremental_build_preserves_settings(self):
        self.invoke("gen")
        args = self.src / "out/OpenArc_x64/args.gn"
        initial = args.read_bytes()
        self.assertFalse(b"google_api_key" in initial)
        for version in ("1", "2"):
            self.key.write_text(f"test_marker-{version}")
            self.key.chmod(0o600)
            self.invoke("build")
            self.assertRegex((args.parent / ".openarc-layer").read_text().strip(), r"^[0-9a-f]{16}$")
            self.assertTrue(args.read_bytes() == initial + f'google_api_key = "test_marker-{version}"\n'.encode())
        self.key.unlink()
        self.invoke("build")
        self.assertTrue(args.read_bytes() == initial)

    def test_invalid_input_leaves_configuration_intact(self):
        self.invoke("gen")
        args = self.src / "out/OpenArc_x64/args.gn"
        initial = args.read_bytes()
        self.invoke("gen", success=False, OPENARC_GOOGLE_API_KEY_FILE=str(self.key))
        for value, mode in (("", 0o600), ("test_marker\nsecond", 0o600), ('test_marker"', 0o600),
                            ("test_marker", 0o644)):
            self.key.write_text(value)
            self.key.chmod(mode)
            self.invoke("gen", success=False)
            self.assertTrue(args.read_bytes() == initial)


if __name__ == "__main__":
    unittest.main()
