"""Exercise the Windows release's layout and signing order on a local, disposable host."""
from pathlib import Path
import shutil
import struct
import subprocess
import tempfile
import unittest


RELEASE = Path(__file__).with_name("release_windows.sh")
# Run the actual layout and signing steps, stopping before the version resources and installer.
PREPARE = RELEASE.read_text().split("build_installer() {", 1)[1].split("  # About's version", 1)[0]


class WindowsReleaseTools(unittest.TestCase):
    @unittest.skipUnless(shutil.which("makensis"), "needs NSIS")
    def test_installer_requires_both_signatures(self):
        source = (RELEASE.parent / "windows/installer.nsi").read_text()
        hooks = [line for line in source.splitlines() if line.strip().startswith(("!finalize ", "!uninstfinalize "))]
        for fail_at in (1, 2, 0):
            with self.subTest(fail_at=fail_at), tempfile.TemporaryDirectory() as directory:
                root = Path(directory)
                signer = root / "sign"
                signer.write_text(f'''#!/bin/sh
set -eu
test -s "$1"
echo signed >> hits
test "$(wc -l < hits)" -ne {fail_at}
''')
                signer.chmod(0o700)
                (root / "test.nsi").write_text("\n".join([
                    f'!define SIGN_COMMAND "{signer}"', *hooks, 'OutFile "test setup.exe"',
                    'Section', r'WriteUninstaller "$INSTDIR\uninstall.exe"', 'SectionEnd',
                    'Section "Uninstall"', 'DetailPrint "uninstall"', 'SectionEnd',
                ]))
                result = subprocess.run(["makensis", "-V2", "test.nsi"], cwd=root, capture_output=True, text=True)
                self.assertEqual(result.returncode == 0, fail_at == 0, result.stderr)
                self.assertEqual(len((root / "hits").read_text().splitlines()), fail_at or 2)

    def prepare(self, arch, signing, cached, invalid=None):
        with tempfile.TemporaryDirectory() as temp:
            root = Path(temp)
            tools = root / "openarc-desktop/tools/root/usr/bin"
            tools.mkdir(parents=True)
            (root / "script").mkdir()

            def stub(name, script):
                path = root / name
                path.write_text("#!/bin/bash\nset -eu\n" + script + "\n")
                path.chmod(0o700)

            # Synthetic PE headers are enough for the preflight. The signature stub treats these as signed.
            payload = root / "payload"
            (payload / "chrome-engine").mkdir(parents=True)
            for file in ("openarc.exe", "chrome-engine/chrome.exe", "chrome-engine/chrome.dll",
                         "chrome-engine/chrome_elf.dll", "chrome-engine/openarc_chrome_shell.dll"):
                image = bytearray(512)
                struct.pack_into("<2s58xI", image, 0, b"MZ", 128)
                code = 0xaa64 if arch == "arm64" else 0x8664
                struct.pack_into("<4sH14xH2xH", image, 128, b"PE", code, 240, 0x20b)
                if invalid and file == invalid[0]:
                    if invalid[1] == "missing":
                        continue
                    if invalid[1] == "truncated":
                        image = image[:150]
                    elif invalid[1] == "pe32":
                        struct.pack_into("<H", image, 152, 0x10b)
                    else:
                        struct.pack_into("<H", image, 132, 0x8664 if arch == "arm64" else 0xaa64)
                (payload / file).write_bytes(image)
            stub("script/gpui_shell.sh", 'mkdir -p "$2"; cp -R "$HOME/payload/." "$2"; touch "$2/app.dll"')
            stub("apt-get", 'echo install >> "$HOME/log"; touch tools.deb')
            stub("dpkg", "exit 0" if cached == "incomplete" else
                 'touch "$TOOLS/makensis"; chmod +x "$TOOLS/makensis"; cp "$HOME/check" "$TOOLS/osslsigncode"')
            stub("check", """
if [[ $1 == verify ]]; then [[ $3 != */app.dll ]]; exit; fi
echo "signed ${!#}" >> "$HOME/log"
touch "${!#}"
""")
            stub("custom", 'echo "custom $1" >> "$HOME/log"')
            if cached:
                stub(tools / "makensis", "exit 0")
            if cached == "both":
                stub(tools / "osslsigncode", (root / "check").read_text())
            env = dict(HOME=temp, TOOLS=str(tools), PATH=f"{temp}:/usr/bin:/bin")
            if signing == "pfx":
                env.update(OPENARC_WINDOWS_SIGN_PKCS12="fixture", OPENARC_WINDOWS_SIGN_PASSWORD="fixture")
            elif signing == "custom":
                env.update(OPENARC_WINDOWS_SIGN_COMMAND="custom")
            elif signing == "certum":
                env.update(certum_thumbprint="A" * 40, OPENARC_WINDOWS_TIMESTAMP_URL="https://tsa.test/path?a=1&b=2")
                (root / "script/windows").mkdir()
                stub("script/windows/sign_certum.sh", 'echo "$# $1 $2 $3" >> "$HOME/log"')
            prefix = """
set -euo pipefail
ROOT_DIR=$HOME host_home=$HOME HOST=fixture app_id=App app_name=App version=1.0.0 build=1
ssh() { bash -c "$2"; }
scp() {
  echo transfer >> "$HOME/log"
  if [[ $2 == */sign_certum.sh ]]; then cp "$2" "$HOME/${3#*:}"; fi
}
build_installer() {
"""
            result = subprocess.run(["bash", "-c", prefix + PREPARE + "\n}\nbuild_installer " + arch],
                                    env=env, cwd=temp, text=True, capture_output=True)
            if invalid:
                self.assertNotEqual(result.returncode, 0)
                self.assertIn(invalid[0], result.stderr)
            elif cached == "incomplete":
                self.assertNotEqual(result.returncode, 0)
            else:
                self.assertEqual(result.returncode, 0, result.stderr)
            log = root / "log"
            return log.read_text().splitlines() if log.exists() else []

    def test_signing_prepares_verifier_before_first_use_and_keeps_signed_files(self):
        for arch in ("arm64", "x64"):
            for cached in ("", "nsis", "both"):
                setup = [] if cached == "both" else ["install"]
                with self.subTest(arch=arch, cached=cached, signer="pfx"):
                    self.assertEqual(self.prepare(arch, "pfx", cached), setup + ["transfer", "signed ./app.dll.signed"])
                with self.subTest(arch=arch, cached=cached, signer="custom"):
                    self.assertEqual(self.prepare(arch, "custom", cached), setup + ["custom ./app.dll"])

    def test_rejects_wrong_payload_before_certificate_transfer(self):
        for arch in ("arm64", "x64"):
            for file in ("openarc.exe", "chrome-engine/chrome.exe", "chrome-engine/chrome.dll",
                         "chrome-engine/chrome_elf.dll", "chrome-engine/openarc_chrome_shell.dll"):
                with self.subTest(arch=arch, file=file):
                    self.assertEqual(self.prepare(arch, "pfx", "both", (file, "wrong CPU")), [])
            for reason in ("missing", "truncated", "pe32"):
                with self.subTest(arch=arch, reason=reason):
                    self.assertEqual(self.prepare(arch, "pfx", "both", ("chrome-engine/chrome.dll", reason)), [])

    def test_certum_pins_one_certificate_and_passes_the_timestamp_and_file(self):
        for arch in ("x64", "arm64"):
            self.assertEqual(self.prepare(arch, "certum", "both"),
                             ["transfer", f"3 {'A' * 40} https://tsa.test/path?a=1&b=2 ./app.dll"])

    def test_no_certificate_transfer_if_verifier_is_still_missing(self):
        self.assertEqual(self.prepare("arm64", "pfx", "incomplete"), ["install"])

    def test_unsigned_with_nsis_needs_no_download(self):
        self.assertEqual(self.prepare("arm64", "", "nsis"), [])


if __name__ == "__main__":
    unittest.main()
