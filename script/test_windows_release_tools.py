"""Exercise the Windows release's layout and signing order on a local, disposable host."""
from pathlib import Path
import shutil
import struct
import subprocess
import sys
import tempfile
import unittest


RELEASE = Path(__file__).with_name("release_windows.sh")
# Run the actual layout and signing steps, stopping before the version resources and installer.
# From the edition helpers to the signatures; the harness closes the function there.
PREPARE = "edition_title() {" + RELEASE.read_text(encoding="utf-8").split(
    "edition_title() {", 1)[1].split("  # About's version", 1)[0]


def payload_files(arch):
    yield from ("openarc.exe", "openarc-plugin-host.exe", "chrome-engine/chrome.exe", "chrome-engine/chrome.dll",
                "chrome-engine/chrome_elf.dll", "chrome-engine/chrome_renderer.dll",
                "chrome-engine/openarc_chrome_shell.dll")
    if arch == "x64":
        yield from ("ladybird/bin/openarc-ladybird.exe", "ladybird/bin/msvcp140.dll",
                    "ladybird/bin/vcruntime140.dll", "ladybird/bin/vcruntime140_1.dll")
    for prefix in ("", "chrome-engine/"):
        yield prefix + "vcruntime140.dll"
        if arch == "x64":
            yield prefix + "vcruntime140_1.dll"


def build_relaunch_check(root):
    """Run the installer's own argument reader and final command assembly without installing anything."""
    source = (RELEASE.parent / "windows/installer.nsi").read_text(encoding="utf-8")
    functions = source[source.index("Function ReadRelaunch"):source.index("Function StartAppAgain")]
    prefix = r'"C:\Program Files\OpenArc\openarc.exe" --after-update '
    switches = r'--runtime-suffix=test "--openarc-shell-log-file=C:\Тест обновления 東京.log"'
    # NSIS stores 1024 UTF-16 units including the final NUL. A non-BMP character takes two.
    longest = "東" * (1023 - len(prefix) - 2) + "😀"
    cases = [
        (None, ""), (b"", ""), (b"--no-activate", "--no-activate"),
        (switches.encode(), switches), ("😀".encode(), "😀"),
        (b"--bad-utf8=\xff", ""), (b"x" * 1024, ""), (b"x" * 4096, ""),
        (b"--runtime-suffix=test\0unexpected", ""), (b"x" * 990, ""),
        (b"--no-activate\r\n", "--no-activate"), ("東".encode() * 800, "東" * 800),
        (longest.encode(), longest), ((longest + "x").encode(), ""),
    ]
    code = ["Unicode true", "Target amd64-unicode", "RequestExecutionLevel user", "SilentInstall silent",
            'OutFile "check.exe"', "!include LogicLib.nsh", "!include TextFunc.nsh", functions, "Section",
            'SetOutPath "$EXEDIR"']
    for index, (data, _) in enumerate(cases):
        code.append(r'Delete "$EXEDIR\relaunch.txt"')
        if data is not None:
            (root / f"case{index}.bin").write_bytes(data)
            code.append(f"File /oname=relaunch.txt case{index}.bin")
        code.extend(["Call ReadRelaunch", f"StrCpy $R0 '{prefix}'", "Call BuildLaunchCommand",
                     fr'FileOpen $0 "$EXEDIR\case{index}.log" w', 'FileWriteUTF16LE $0 "$R0"', "FileClose $0"])
    code.extend([r'Delete "$EXEDIR\relaunch.txt"', "SectionEnd"])
    (root / "check.nsi").write_text("\n".join(code), encoding="utf-8")
    subprocess.run(["makensis", "-V2", "check.nsi"], cwd=root, check=True)
    return [prefix + expected for _, expected in cases]


class WindowsReleaseTools(unittest.TestCase):
    @unittest.skipUnless(shutil.which("makensis"), "needs NSIS")
    def test_relaunch_keeps_utf8_switches_or_omits_the_whole_invalid_line(self):
        with tempfile.TemporaryDirectory() as directory:
            root = Path(directory)
            expected = build_relaunch_check(root)
            if sys.platform != "win32":
                self.skipTest("compiled the NSIS probe, execution needs Windows")
            subprocess.run([str(root / "check.exe")], cwd=root, check=True, timeout=30)
            for i, command in enumerate(expected):
                with self.subTest(case=i):
                    self.assertEqual((root / f"case{i}.log").read_bytes().decode("utf-16le"), command)

    @unittest.skipUnless(shutil.which("makensis"), "needs NSIS")
    def test_installer_requires_both_signatures(self):
        source = (RELEASE.parent / "windows/installer.nsi").read_text(encoding="utf-8")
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
            (root / "script/windows").mkdir(parents=True)
            shutil.copyfile(RELEASE.parent / "windows/runtime.py", root / "script/windows/runtime.py")

            def stub(name, script):
                path = root / name
                path.write_text("#!/bin/bash\nset -eu\n" + script + "\n")
                path.chmod(0o700)

            stub("flock", ":")  # The build host's; the Mac has none.

            # Synthetic PE headers are enough for the preflight. The signature stub treats these as signed.
            payload = root / "payload"
            (payload / "chrome-engine").mkdir(parents=True)
            tag = "160.0.8195.45"
            resources = {
                ".chromium-version": tag,
                f"{tag}.manifest": f'<assembly xmlns="urn:schemas-microsoft-com:asm.v1">'
                                   f'<assemblyIdentity name="{tag}" version="{tag}"/></assembly>',
                "resources.pak": "pak",
                "locales/en-US.pak": "locale",
                "icudtl.dat": "icu",
                "chrome_100_percent.pak": "1x",
                "chrome_200_percent.pak": "2x",
                "snapshot_blob.bin": "snapshot",
            }
            for name, data in resources.items():
                path = payload / "chrome-engine" / name
                if invalid and path == payload / invalid[0]:
                    if invalid[1] == "missing":
                        continue
                    data = data.replace(tag, "159.0.0.1") if invalid[1] == "stale" else ""
                path.parent.mkdir(exist_ok=True)
                path.write_text(data)
            for file in payload_files(arch):
                image = bytearray(512)
                struct.pack_into("<2s58xI", image, 0, b"MZ", 128)
                code = 0xaa64 if arch == "arm64" else 0x8664
                struct.pack_into("<4sH14xH2xH", image, 128, b"PE", code, 240, 0x20b)
                if invalid and file == invalid[0]:
                    if invalid[1] == "missing":
                        continue
                    if invalid[1] == "empty":
                        image = b""
                    elif invalid[1] == "truncated":
                        image = image[:154]
                    elif invalid[1] == "pe32":
                        struct.pack_into("<H", image, 152, 0x10b)
                    else:
                        struct.pack_into("<H", image, 132, 0x8664 if arch == "arm64" else 0xaa64)
                (payload / file).parent.mkdir(parents=True, exist_ok=True)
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
                stub("script/windows/sign_certum.sh", 'echo "$# $1 $2 $3" >> "$HOME/log"')
            prefix = """
set -euo pipefail
ROOT_DIR=$HOME host_home=$HOME HOST=fixture app_id=App app_name=App version=1.0.0 build=1
ssh() { bash -c "$2"; }
scp() {
  echo transfer >> "$HOME/log"
  if [[ $2 == */sign_certum.sh ]]; then cp "$2" "$HOME/${3#*:}"; fi
}
editions=(chrome full ladybird webkit) formats=exe
has_format() { [[ $1 == exe ]]; }
"""
            result = subprocess.run(["bash", "-c", prefix + PREPARE + "\n}\nbuild_installers " + arch],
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

    def test_stage_only_required_runtime_beside_each_host(self):
        for arch in ("x64", "arm64"):
            with self.subTest(arch=arch), tempfile.TemporaryDirectory() as temp:
                root = Path(temp)
                crt = (root / "chrome-engine-tools/win-toolchain/msvc/VC/Redist/MSVC/14.52.37025"
                       / arch / "Microsoft.VC145.CRT")
                crt.mkdir(parents=True)
                for name in ("vcruntime140.dll", "vcruntime140_1.dll", "msvcp140.dll"):
                    image = bytearray(512)
                    struct.pack_into("<2s58xI", image, 0, b"MZ", 128)
                    # The ARM64 toolset also contains an x64 vcruntime140_1.dll.
                    machine = 0xaa64 if arch == "arm64" and "_1" not in name else 0x8664
                    struct.pack_into("<4sH14xH2xH", image, 128, b"PE", machine, 240, 0x20b)
                    (crt / name).write_bytes(image)
                layout = root / "layout"
                layout.mkdir()
                stage = [sys.executable, str(RELEASE.parent / "windows/runtime.py"), "stage", arch, str(layout)]
                subprocess.run(stage, env={"HOME": temp}, check=True)
                expected = {"vcruntime140.dll"}
                if arch == "x64":
                    expected.add("vcruntime140_1.dll")
                self.assertEqual({f.name for f in layout.iterdir()}, expected)
                (layout / "chrome-engine").mkdir()
                (layout / "chrome-engine/chrome.exe").touch()
                if arch == "x64":
                    (layout / "ladybird/bin").mkdir(parents=True)
                    (layout / "ladybird/bin/openarc-ladybird.exe").touch()
                subprocess.run(stage, env={"HOME": temp}, check=True)
                self.assertEqual({f.name for f in (layout / "chrome-engine").glob("*.dll")}, expected)
                if arch == "x64":
                    self.assertEqual({f.name for f in (layout / "ladybird/bin").glob("*.dll")},
                                     expected | {"msvcp140.dll"})

    def test_signing_prepares_verifier_before_first_use_and_keeps_signed_files(self):
        for arch in ("arm64", "x64"):
            for cached in ("", "nsis", "both"):
                setup = [] if cached == "both" else ["install"]
                with self.subTest(arch=arch, cached=cached, signer="pfx"):
                    self.assertEqual(self.prepare(arch, "pfx", cached), setup + ["transfer", "signed ./app.dll.signed"])
                with self.subTest(arch=arch, cached=cached, signer="custom"):
                    self.assertEqual(self.prepare(arch, "custom", cached), setup + ["custom ./app.dll"])

    def test_each_processor_builds_its_editions_with_the_full_one_first(self):
        for arch, asked, expected in (
                ("x64", "chrome full ladybird webkit", "full chrome ladybird webkit"),
                ("arm64", "chrome full ladybird webkit", "chrome webkit"),
                ("x64", "webkit", "webkit"),
                ("arm64", "ladybird", "")):
            with self.subTest(arch=arch, asked=asked):
                result = subprocess.run(
                    ["bash", "-c", f"editions=({asked})\nhas_format() {{ :; }}\n{PREPARE}\n}}\narch_editions {arch}"],
                    text=True, capture_output=True, check=True)
                self.assertEqual(result.stdout.split(), expected.split())

    def test_rejects_wrong_payload_before_certificate_transfer(self):
        for arch in ("arm64", "x64"):
            for file in payload_files(arch):
                with self.subTest(arch=arch, file=file):
                    self.assertEqual(self.prepare(arch, "pfx", "both", (file, "wrong CPU")), [])
            for name in ("openarc-plugin-host.exe", "vcruntime140.dll", "chrome-engine/vcruntime140.dll"):
                with self.subTest(arch=arch, missing=name):
                    self.assertEqual(self.prepare(arch, "pfx", "both", (name, "missing")), [])
            self.assertEqual(self.prepare(arch, "pfx", "both", ("vcruntime140.dll", "truncated")), [])
            for reason in ("missing", "truncated", "pe32"):
                with self.subTest(arch=arch, reason=reason):
                    self.assertEqual(self.prepare(arch, "pfx", "both", ("chrome-engine/chrome.dll", reason)), [])

    def test_rejects_incomplete_chrome_before_certificate_transfer(self):
        for arch in ("x64", "arm64"):
            for name in ("chrome_renderer.dll", "resources.pak", "icudtl.dat", "locales/en-US.pak",
                         "chrome_100_percent.pak", "chrome_200_percent.pak", "snapshot_blob.bin",
                         ".chromium-version", "160.0.8195.45.manifest"):
                for reason in ("missing", "stale" if name.endswith(".manifest") else "empty"):
                    with self.subTest(arch=arch, name=name, reason=reason):
                        self.assertEqual(self.prepare(arch, "pfx", "both", ("chrome-engine/" + name, reason)), [])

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
