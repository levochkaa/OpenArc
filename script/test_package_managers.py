"""Exercise script/package_managers.py without the network: a release's facts, the files filled in from them, .SRCINFO,
and publishing to local stand-ins for the tap, the AUR and the server."""

import contextlib
import io
from pathlib import Path
import re
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
import package_managers as packaging  # noqa: E402

ARM64 = "a" * 64
X64 = "c" * 64
DEB = "b" * 64


def release(**changes):
    return {
        "tagName": "v1.2.3-45",
        "isPrerelease": False,
        "isDraft": False,
        "publishedAt": "2027-01-02T03:04:05Z",
        "assets": [
            {"name": "OpenArc-Chrome-1.2.3-45-arm64.dmg", "digest": f"sha256:{ARM64}", "size": 10},
            {"name": "OpenArc-Chrome-1.2.3-45-x64.dmg", "digest": f"sha256:{X64}", "size": 11},
            {"name": "openarc_1.2.3.45-1_amd64.deb", "digest": f"sha256:{DEB}", "size": 20},
        ],
    } | changes


def git(*arguments):
    return subprocess.run(["git", *map(str, arguments)], check=True, text=True, stdout=subprocess.PIPE).stdout


class PackagingTests(unittest.TestCase):
    def setUp(self):
        folder = tempfile.TemporaryDirectory()
        self.addCleanup(folder.cleanup)
        self.root = Path(folder.name)
        shutil.copytree(packaging.ROOT / "Packaging", self.root / "Packaging")

    def text(self, path):
        return (self.root / path).read_text()

    def test_the_repositorys_files_agree(self):
        packaging.check(packaging.ROOT)

    def test_a_release_fills_every_file(self):
        packaging.update(self.root, packaging.release_facts(release()))
        self.assertEqual(packaging.check(self.root), "1.2.3-45")
        cask = self.text(packaging.CASK)
        self.assertIn(f'version "1.2.3,45"\n  sha256 arm:   "{ARM64}",\n         intel: "{X64}"\n', cask)
        self.assertIn("-#{arch}.dmg\"\n  name \"OpenArc\"\n", cask)
        # A second release finds the shape the first one wrote.
        self.assertEqual(packaging.update_cask(cask, packaging.release_facts(release())), cask)
        self.assertIn(f"sha256sums=('{DEB}')", self.text(packaging.PKGBUILD))
        info = self.text(packaging.SRCINFO)
        self.assertIn("\tpkgver = 1.2.3.45\n", info)
        self.assertIn("/releases/download/v1.2.3-45/openarc_1.2.3.45-1_amd64.deb\n", info)
        self.assertIn(f"\tsha256sums = {DEB}\n", info)
        flatpak = self.text(packaging.FLATPAK)
        self.assertIn("/releases/download/v1.2.3-45/openarc_1.2.3.45-1_amd64.deb\n", flatpak)
        self.assertIn("        size: 20\n", flatpak)
        self.assertIn("-e 's/@VERSION@/1.2.3/' -e 's/@DATE@/2027-01-02/'", flatpak)

    def test_the_package_release_restarts_with_a_new_version_only(self):
        pkgbuild = self.root / packaging.PKGBUILD
        facts = packaging.release_facts(release())
        packaging.update(self.root, facts)
        pkgbuild.write_text(pkgbuild.read_text().replace("pkgrel=1", "pkgrel=3"))
        packaging.update(self.root, facts)
        self.assertIn("\npkgrel=3\n", pkgbuild.read_text())
        packaging.update(self.root, facts | {"build": "46"})
        self.assertIn("\npkgrel=1\n", pkgbuild.read_text())

    def test_only_a_complete_stable_release_counts(self):
        without_digest = [{**asset, "digest": None} for asset in release()["assets"]]
        for changes in ({"isPrerelease": True}, {"isDraft": True}, {"tagName": "v1.2.3"}, {"assets": []},
                        {"assets": without_digest}):
            with self.subTest(changes), self.assertRaises(packaging.PackagingError):
                packaging.release_facts(release(**changes))

    def test_check_finds_a_file_left_behind(self):
        for path, old, new in [
            (packaging.CASK, 'version "', 'version "9'),
            (packaging.PKGBUILD, "  'cairo'\n", ""),
            (packaging.FLATPAK, "        sha256: ", "        sha256: 0"),
        ]:
            with self.subTest(path):
                original = self.text(path)
                self.assertIn(old, original)
                (self.root / path).write_text(original.replace(old, new, 1))
                with self.assertRaises(packaging.PackagingError):
                    packaging.check(self.root)
                (self.root / path).write_text(original)

    def test_the_flatpak_opens_every_browsers_folder_the_import_reads(self):
        source = (packaging.ROOT / "Core/openarc-core/src/import/sources.rs").read_text()
        function = source.split("fn linux_data_folders", 1)[1].split("\n    }\n", 1)[0]
        # A browser's own folder, its Flatpaks' (`~/.var/app/<id>`) and its snap's.
        read = [f"xdg-config/{path}" for path in re.findall(r'(?:config\.join|chromium)\(\s*"([^"]+)"', function)]
        read += [f"~/{path}" for path in re.findall(r'home\.join\("(\.[^"]+/[^"]+)"\)', function) if path != ".var/app"]
        read += [f"~/snap/{path}" for path in re.findall(r'snap\("([^"]+)"\)', function)]
        for listed in re.findall(r"&\[([^\]]*)\]\)", function):
            read += [f"~/.var/app/{app}" for app in re.findall(r'"([^"]+)"', listed)]
        for old, new, app in re.findall(r'firefox\("([^"]+)", "([^"]+)", "([^"]+)"\)', function):
            read += [f"~/{old}", f"xdg-config/{new}", f"~/.var/app/{app}"]
        read += [f"~/.var/app/{app}" for app in re.findall(r'app\("([^"]+)"\)', function)]
        for path in ("xdg-config/google-chrome", "~/.zen", "~/snap/firefox/common/.mozilla/firefox",
                     "~/.var/app/com.brave.Browser", "~/.var/app/dev.ardia.Ardia"):
            self.assertIn(path, read)
        opened = re.findall(r"--filesystem=(\S+):ro$", self.text(packaging.FLATPAK), re.MULTILINE)
        for path in read:
            self.assertTrue(any(f"{path}/".startswith(f"{folder}/") for folder in opened), path)

    def test_publishing_commits_once(self):
        remote = self.root / "remote.git"
        git("init", "--quiet", "--bare", "--initial-branch=master", remote)
        files = {"Casks/openarc.rb": self.root / packaging.CASK, "README.md": "first\n"}
        identity = {"GIT_AUTHOR_NAME": "Test", "GIT_AUTHOR_EMAIL": "test@example.com",
                    "GIT_COMMITTER_NAME": "Test", "GIT_COMMITTER_EMAIL": "test@example.com"}
        with mock.patch.dict("os.environ", identity), contextlib.redirect_stdout(io.StringIO()):
            packaging.publish_files(str(remote), "master", files, "openarc 1")
            # The README is only a first text: later edits in the tap stay.
            packaging.publish_files(str(remote), "master", files | {"README.md": "second\n"}, "openarc 1 again")
        self.assertEqual(git("-C", remote, "log", "--format=%s", "master"), "openarc 1\n")
        self.assertEqual(git("-C", remote, "show", "master:README.md"), "first\n")
        self.assertEqual(git("-C", remote, "show", "master:Casks/openarc.rb"), self.text(packaging.CASK))

    @unittest.skipUnless(shutil.which("rsync"), "needs rsync")
    def test_an_upload_replaces_the_old_repository(self):
        output, server = self.root / "output", self.root / "server"
        for path in ["repo/objects/new", "repo/refs/heads/app", "repo/summary", "openarc.flatpakref"]:
            (output / path).parent.mkdir(parents=True, exist_ok=True)
            (output / path).write_text("new")
        (server / "repo/objects").mkdir(parents=True)
        (server / "repo/objects/old").write_text("old")
        (server / "repo/summary").write_text("old")
        packaging.upload_flatpak(output, str(server))
        found = {str(path.relative_to(server)): path.read_text() for path in server.rglob("*") if path.is_file()}
        self.assertEqual(found, {path: "new" for path in [
            "repo/objects/new", "repo/refs/heads/app", "repo/summary", "openarc.flatpakref"]})


if __name__ == "__main__":
    unittest.main()
