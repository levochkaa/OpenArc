"""Exercise the GPUI update's tools without the network: the watcher's choice of an update and its state, the port
tool on a small stand-in for GPUI, and the vendor script with a stand-in for cargo."""

import argparse
import contextlib
import io
import os
from pathlib import Path
import shutil
import subprocess
import sys
import tempfile
import unittest
from unittest import mock

SCRIPTS = Path(__file__).resolve().parent
sys.path.insert(0, str(SCRIPTS))
import gpui_port  # noqa: E402
import gpui_watch  # noqa: E402

common = gpui_watch.common
OLD = "1" * 40
NEW = "2" * 40
NEWER = "3" * 40
MANIFEST = '''
[workspace.dependencies]
gpui_tokio = {{ path = "crates/gpui_tokio" }}
gpui = {{ git = "https://github.com/zed-industries/gpui", rev = "{rev}", default-features = false, features = ["image"] }}
gpui_macros = {{ package = "gpui-macros", git = "https://github.com/zed-industries/gpui", rev = "{other}" }}
'''


def quiet(function, *args):
    """Runs a command of a tool; returns its exit code and what it printed."""
    printed = io.StringIO()
    with contextlib.redirect_stdout(printed), contextlib.redirect_stderr(printed):
        code = function(*args)
    return code, printed.getvalue()


def git(directory: Path, *args: str) -> str:
    return subprocess.run(["git", "-C", str(directory), *args], check=True, capture_output=True, text=True).stdout


class Watcher(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        patched = mock.patch.dict(os.environ, {
            "OPENARC_AUTOMATION_STATE_DIR": str(self.root / "state"), "OPENARC_AUTOMATION_NO_NOTIFY": "1",
        })
        patched.start()
        self.addCleanup(patched.stop)
        self.started = []
        self.messages = []

    def test_newest_stable_tag_skips_previews(self):
        listing = "".join(f"{'a' * 40}\trefs/tags/{tag}\n" for tag in
                          ("v1.9.5", "v1.33.0", "v1.34.0-pre", "v0.200.1", "collab-v1.99.0", "nightly"))
        with mock.patch.object(common, "run", return_value=mock.Mock(stdout=listing.encode())):
            self.assertEqual(gpui_watch.newest_stable_tag(), "v1.33.0")
        with mock.patch.object(common, "run", return_value=mock.Mock(stdout=b"")):
            self.assertIsNone(gpui_watch.newest_stable_tag())

    def test_pin_is_the_rev_of_gpui_itself(self):
        def manifest(text):
            return mock.patch.object(common, "http_get", return_value=contextlib.closing(io.BytesIO(text.encode())))

        with manifest(MANIFEST.format(rev=NEW, other=OLD)):
            self.assertEqual(gpui_watch.gpui_pin("v1.34.0"), NEW)
        # A release from before GPUI had its own repository names no commit.
        with manifest('gpui = { path = "crates/gpui", default-features = false }\n'):
            self.assertIsNone(gpui_watch.gpui_pin("v1.30.0"))

    def pick(self, pin, status, ahead=7):
        with mock.patch.object(gpui_watch, "newest_stable_tag", return_value="v1.34.0"), \
                mock.patch.object(gpui_watch, "gpui_pin", return_value=pin), \
                mock.patch.object(gpui_watch, "relation", return_value={"status": status, "ahead_by": ahead, "behind_by": 0}):
            return gpui_watch.pick_target(OLD)

    def test_only_a_gpui_ahead_of_main_is_new(self):
        self.assertEqual(self.pick(NEW, "ahead")[0], {"tag": "v1.34.0", "commit": NEW, "commits": 7})
        self.assertEqual(self.pick(NEW, "diverged")[0]["commit"], NEW)
        # main moved by hand to a preview's GPUI: the stable release is behind it.
        target, why = self.pick(NEW, "behind")
        self.assertIsNone(target)
        self.assertIn("up to date", why)
        self.assertIsNone(self.pick(OLD, "identical")[0])
        self.assertIsNone(self.pick(None, "ahead")[0])

    def tick(self, commit, tag="v1.34.0", *, force=False, dry_run=False, fail=False):
        def start(checkout, **options):
            if fail:
                raise RuntimeError("t3 is not running")
            self.started.append(options)
            return None if options["dry_run"] else {"threadId": "thread-1", "link": "t3://thread-1"}

        target = {"tag": tag, "commit": commit, "commits": 7}
        prepared = {"report": "applies            0001-attached-macos.patch", "commit": "c" * 40}
        with mock.patch.object(common, "primary_checkout", return_value=self.root), \
                mock.patch.object(gpui_watch, "baseline", return_value=OLD), \
                mock.patch.object(gpui_watch, "pick_target", return_value=(target, "newer")), \
                mock.patch.object(gpui_watch, "prepare", return_value=prepared), \
                mock.patch.object(common, "start_agent_thread", side_effect=start), \
                mock.patch.object(common, "notify", side_effect=lambda text: self.messages.append(text) or True):
            return quiet(gpui_watch.cmd_check, argparse.Namespace(dry_run=dry_run, force=force))[0]

    def test_one_update_at_a_time_and_one_a_week(self):
        self.assertEqual(self.tick(NEW), 0)
        self.assertEqual(len(self.started), 1)
        thread = self.started[0]
        self.assertEqual((thread["branch"], thread["base"]), ("tech/gpui-zed-v1.34.0", "c" * 40))
        self.assertIn("0001-attached-macos.patch", thread["prompt"])
        self.assertIn("gpui-update skill", thread["prompt"])
        state = gpui_watch.load_state()
        self.assertTrue(state["current"]["hold"])
        self.assertEqual(state["current"]["vendored"], "c" * 40)
        self.assertEqual(len(self.messages), 1)
        self.assertIn("t3://thread-1", self.messages[0])

        # The same release again, and a newer one while the update is open: nothing starts.
        self.tick(NEW)
        self.tick(NEWER, "v1.35.0")
        self.assertEqual(len(self.started), 1)

        code, printed = quiet(gpui_watch.cmd_done, argparse.Namespace(result="ready", note="48 patches"))
        self.assertEqual(code, 0)
        state = gpui_watch.load_state()
        self.assertFalse(state["current"]["hold"])
        self.assertEqual(state["attempts"][NEW]["result"], "ready")

        # Done, but the week is not over: the newer release waits, unless forced.
        self.tick(NEWER, "v1.35.0")
        self.assertEqual(len(self.started), 1)
        self.tick(NEWER, "v1.35.0", force=True)
        self.assertEqual(len(self.started), 2)
        self.assertEqual(gpui_watch.load_state()["current"]["commit"], NEWER)

    def test_the_week_ends(self):
        self.tick(NEW)
        quiet(gpui_watch.cmd_done, argparse.Namespace(result="landed", note=None))
        state = gpui_watch.load_state()
        state["current"]["started_at"] = "2026-01-01T00:00:00+00:00"
        gpui_watch.save_state(state)
        self.tick(NEWER, "v1.35.0")
        self.assertEqual([thread["branch"] for thread in self.started], ["tech/gpui-zed-v1.34.0", "tech/gpui-zed-v1.35.0"])

    def test_retry_starts_the_same_commit_again(self):
        self.tick(NEW)
        quiet(gpui_watch.cmd_done, argparse.Namespace(result="abandoned", note="too large"))
        self.tick(NEW)
        self.assertEqual(len(self.started), 1)
        quiet(gpui_watch.cmd_retry, argparse.Namespace(commit=None))
        self.tick(NEW)
        self.assertEqual(len(self.started), 2)

    def test_dry_run_changes_nothing(self):
        self.assertEqual(self.tick(NEW, dry_run=True), 0)
        self.assertTrue(self.started[0]["dry_run"])
        self.assertFalse(gpui_watch.state_file().exists())
        self.assertEqual(self.messages, [])

    def test_a_start_that_fails_three_times_tells_the_owner_once(self):
        for count in range(1, 5):
            self.assertEqual(self.tick(NEW, fail=True), 1)
            self.assertEqual(len(self.messages), 1 if count >= 3 else 0)
        state = gpui_watch.load_state()
        self.assertNotIn("current", state)
        self.assertEqual(state.get("attempts"), {})

    def test_prepare_commits_the_new_gpui_and_reports_the_patches(self):
        checkout = self.root / "checkout"
        (checkout / "script").mkdir(parents=True)
        (checkout / "ThirdParty/gpui/gpui").mkdir(parents=True)
        (checkout / "ThirdParty/gpui/patches").mkdir()
        (checkout / "ThirdParty/gpui/patches/0001-one.patch").write_text("a patch\n")
        (checkout / "ThirdParty/gpui/GPUI_COMMIT").write_text(OLD + "\n")
        (checkout / "ThirdParty/gpui/gpui/old.rs").write_text("old\n")
        vendor = checkout / "script/gpui_vendor.sh"
        vendor.write_text('''#!/bin/sh
set -eu
case "$1" in
  --check) echo "FAILS              0001-one.patch"; echo "1 of 1 patches fail on GPUI $GPUI_REV"; exit 1 ;;
  --pristine)
    rm -rf ThirdParty/gpui/gpui && mkdir ThirdParty/gpui/gpui
    echo new > ThirdParty/gpui/gpui/new.rs
    echo "$GPUI_REV" > ThirdParty/gpui/GPUI_COMMIT ;;
esac
''')
        vendor.chmod(0o755)
        git(checkout, "init", "--quiet", "-b", "main")
        for key, value in (("user.name", "test"), ("user.email", "test@localhost"), ("commit.gpgsign", "false")):
            git(checkout, "config", key, value)
        git(checkout, "add", "-A")
        git(checkout, "commit", "--quiet", "-m", "base")

        prepared = quiet(lambda: gpui_watch.prepare(checkout, {"tag": "v1.34.0", "commit": NEW, "commits": 7}, False))[0]
        self.assertIn("FAILS              0001-one.patch", prepared["report"])
        commit = prepared["commit"]
        self.assertEqual(git(checkout, "rev-parse", "refs/openarc/gpui-update/v1.34.0").strip(), commit)
        self.assertEqual(git(checkout, "rev-parse", f"{commit}^").strip(), git(checkout, "rev-parse", "main").strip())
        self.assertEqual(git(checkout, "show", f"{commit}:ThirdParty/gpui/GPUI_COMMIT").strip(), NEW)
        changed = git(checkout, "show", "--name-status", "--format=", commit).split()
        self.assertEqual(changed, ["M", "ThirdParty/gpui/GPUI_COMMIT", "A", "ThirdParty/gpui/gpui/new.rs",
                                   "D", "ThirdParty/gpui/gpui/old.rs"])
        self.assertIn("without openarc's patches", git(checkout, "log", "-1", "--format=%s", commit))
        # The checkout itself and its branch are as they were; the temporary worktree is gone.
        self.assertEqual(git(checkout, "status", "--porcelain"), "")
        self.assertEqual(len(git(checkout, "worktree", "list").splitlines()), 1)

        # `done` drops the ref: the thread's branch holds the commit by then.
        gpui_watch.save_state({"current": {"tag": "v1.34.0", "commit": NEW, "hold": True}})
        with mock.patch.object(common, "primary_checkout", return_value=checkout):
            quiet(gpui_watch.cmd_done, argparse.Namespace(result="ready", note=None))
        self.assertNotIn("refs/openarc", git(checkout, "for-each-ref"))


LIBRARY = "".join(f"fn line_{index}() {{}}\n" for index in range(1, 31))
PLATFORM = "".join(f"const VALUE_{index}: u32 = {index};\n" for index in range(1, 31))


def patch_text(header: str, path: str, before: str, after: str) -> str:
    """A patch file as ThirdParty/gpui/patches holds one: what it is for, then the diff."""
    with tempfile.TemporaryDirectory() as temp:
        for side, text in (("a", before), ("b", after)):
            target = Path(temp) / side / path
            target.parent.mkdir(parents=True)
            target.write_text(text)
        diff = subprocess.run(["diff", "-u", f"a/{path}", f"b/{path}"], cwd=temp, capture_output=True, text=True).stdout
    lines = diff.splitlines(keepends=True)
    return f"{header}\n\n--- a/{path}\n+++ b/{path}\n" + "".join(lines[2:])


class Port(unittest.TestCase):
    """Four patches move to a GPUI that changed a line one of them changes, took another's change itself and renamed
    the crate a third one changes."""

    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        self.gpui = self.root / "ThirdParty/gpui"
        patches = self.gpui / "patches"
        patches.mkdir(parents=True)
        (self.gpui / "GPUI_COMMIT").write_text(NEW + "\n")
        (self.gpui / "README.md").write_text("kept\n")

        old = {"gpui/src/lib.rs": LIBRARY, "gpui_windows/src/platform.rs": PLATFORM}
        upstream_fix = LIBRARY.replace("fn line_20() {}", "fn line_20() { fixed() }")
        new = {
            "gpui/src/lib.rs": upstream_fix.replace("fn line_10() {}", "fn line_10() { upstream() }"),
            "gpui_platform_windows/src/platform.rs": PLATFORM.replace("VALUE_30: u32 = 30", "VALUE_30: u32 = 31"),
        }
        self.trees = {OLD: old, NEW: new}
        patches.joinpath("0001-clean.patch").write_text(patch_text(
            "Line 2 calls OpenArc.", "gpui/src/lib.rs", LIBRARY, LIBRARY.replace("fn line_2() {}", "fn line_2() { openarc() }")))
        patches.joinpath("0002-conflict.patch").write_text(patch_text(
            "Line 10 calls OpenArc.\nOver two lines.", "gpui/src/lib.rs", LIBRARY,
            LIBRARY.replace("fn line_10() {}", "fn line_10() { openarc() }")))
        patches.joinpath("0003-upstream.patch").write_text(patch_text(
            "Line 20 is fixed.", "gpui/src/lib.rs", LIBRARY, upstream_fix))
        patches.joinpath("0004-renamed.patch").write_text(patch_text(
            "The first value is OpenArc's.", "gpui_windows/src/platform.rs", PLATFORM,
            PLATFORM.replace("VALUE_1: u32 = 1;", "VALUE_1: u32 = 100;")))

        def vendor(rev, destination):
            for path, text in self.trees[rev].items():
                (destination / path).parent.mkdir(parents=True, exist_ok=True)
                (destination / path).write_text(text)

        for name, value in (("ROOT", self.root), ("GPUI", self.gpui), ("PATCHES", patches), ("vendor", vendor)):
            patcher = mock.patch.object(gpui_port, name, value)
            patcher.start()
            self.addCleanup(patcher.stop)
        self.work = self.root / "work"
        self.port = self.work / "port"

    def command(self, function, **options):
        return quiet(function, argparse.Namespace(directory=str(self.work), **options))

    def test_a_port_from_start_to_patches(self):
        code, printed = self.command(gpui_port.cmd_start, old=OLD, new=None, same=False)
        self.assertEqual(code, 0, printed)
        self.assertEqual(git(self.port, "log", "--format=%s", "old-pristine..old").split(),
                         ["0004-renamed", "0003-upstream", "0002-conflict", "0001-clean"])

        code, printed = self.command(gpui_port.cmd_next)
        self.assertEqual(code, 1)
        self.assertIn("ok        0001-clean", printed)
        self.assertIn("CONFLICT  0002-conflict", printed)
        self.assertIn("gpui/src/lib.rs (1 conflicts)", printed)
        # A patch half resolved is not skipped over.
        with self.assertRaises(SystemExit):
            self.command(gpui_port.cmd_next)

        library = self.port / "gpui/src/lib.rs"
        text = library.read_text()
        resolved = text[:text.index("<<<<<<<")] + "fn line_10() { upstream(); openarc() }\n" + text[text.index(">>>>>>>"):].split("\n", 1)[1]
        library.write_text(resolved)
        git(self.port, "add", "-A")
        git(self.port, "-c", "core.editor=true", "cherry-pick", "--continue")

        code, printed = self.command(gpui_port.cmd_next)
        self.assertEqual(code, 0, printed)
        self.assertIn("UPSTREAM  0003-upstream", printed)
        # Git followed the crate's new name.
        self.assertIn("ok        0004-renamed", printed)
        self.assertIn("VALUE_1: u32 = 100;", (self.port / "gpui_platform_windows/src/platform.rs").read_text())
        self.assertFalse((self.port / "gpui_windows").exists())

        # A build fix found later goes into the patch it belongs to; a new change is a patch of its own.
        library.write_text(library.read_text().replace("fn line_2() { openarc() }", "fn line_2() { openarc_fixed() }"))
        self.assertEqual(self.command(gpui_port.cmd_fixup, name="0001-clean")[0], 0)
        with self.assertRaises(SystemExit):
            self.command(gpui_port.cmd_fixup, name="0009-missing")
        library.write_text(library.read_text().replace("fn line_30() {}", "fn line_30() { added() }"))
        git(self.port, "add", "-A")
        git(self.port, "commit", "--quiet", "-m", "0005-added\n\nLine 30 is OpenArc's too.")
        with self.assertRaises(SystemExit):
            self.command(gpui_port.cmd_export)

        code, printed = self.command(gpui_port.cmd_squash)
        self.assertEqual(code, 0, printed)
        self.assertEqual(git(self.port, "log", "--reverse", "--format=%s", "new-pristine..work").split(),
                         ["0001-clean", "0002-conflict", "0004-renamed", "0005-added"])

        code, printed = self.command(gpui_port.cmd_export)
        self.assertEqual(code, 0, printed)
        written = sorted(path.name for path in gpui_port.PATCHES.glob("*.patch"))
        self.assertEqual(written, ["0001-clean.patch", "0002-conflict.patch", "0004-renamed.patch", "0005-added.patch"])
        conflict = (gpui_port.PATCHES / "0002-conflict.patch").read_text()
        self.assertTrue(conflict.startswith("Line 10 calls OpenArc.\nOver two lines.\n\ndiff --git a/gpui/src/lib.rs"))
        self.assertIn("+fn line_10() { upstream(); openarc() }", conflict)
        self.assertIn("openarc_fixed", (gpui_port.PATCHES / "0001-clean.patch").read_text())
        self.assertIn("a/gpui_platform_windows/src/platform.rs", (gpui_port.PATCHES / "0004-renamed.patch").read_text())

        # The patches, applied in name order to the new GPUI as the vendor script applies them, give the port's tree.
        applied = self.root / "applied"
        gpui_port.vendor(NEW, applied)
        for name in written:
            with open(gpui_port.PATCHES / name, "rb") as patch:
                subprocess.run(["patch", "-d", str(applied), "-p1", "--quiet", "--no-backup-if-mismatch"],
                               stdin=patch, check=True, capture_output=True)
        different = subprocess.run(["diff", "-r", "-x", ".git", str(applied), str(self.port)], capture_output=True, text=True)
        self.assertEqual(different.stdout, "")

        # `sync` puts the port's tree where the shell builds it, beside what the folder keeps.
        (self.gpui / "gpui_windows").mkdir()
        self.assertEqual(self.command(gpui_port.cmd_sync)[0], 0)
        self.assertEqual(sorted(path.name for path in self.gpui.iterdir()),
                         ["GPUI_COMMIT", "README.md", "gpui", "gpui_platform_windows", "patches"])

    def test_the_patches_must_be_the_old_commits(self):
        with self.assertRaises(SystemExit) as failure:
            self.command(gpui_port.cmd_start, old=NEW, new=OLD, same=False)
        self.assertIn("does not apply", str(failure.exception))
        with self.assertRaises(SystemExit):
            self.command(gpui_port.cmd_start, old=NEW, new=None, same=False)


VENDOR = SCRIPTS / "gpui_vendor.sh"
CARGO = '''#!/bin/sh
# Stands in for `cargo vendor --versioned-dirs DIR`: one small crate for each name asked for.
set -eu
[ "$1" = vendor ] || exit 2
grep -q "rev = \\"$EXPECTED_REV\\"" Cargo.toml || { echo "the probe names another commit" >&2; exit 1; }
dependency="${STUB_PATH_DEPENDENCY:-gpui_util}"
for crate in $STUB_CRATES; do
  mkdir -p "$3/$crate-0.3.0/src" "$3/$crate-0.3.0/examples"
  printf 'one\\ntwo\\nthree\\n' > "$3/$crate-0.3.0/src/lib.rs"
  echo 'fn main() {}' > "$3/$crate-0.3.0/examples/demo.rs"
  echo '{}' > "$3/$crate-0.3.0/.cargo-checksum.json"
  printf '[package]\\nname = "%s"\\n\\n[[example]]\\nname = "demo"\\npath = "examples/demo.rs"\\n\\n[dependencies.%s]\\npath = "../%s"\\n' \\
    "$crate" "$dependency" "$dependency" > "$3/$crate-0.3.0/Cargo.toml"
done
'''


@unittest.skipUnless(shutil.which("bash") and shutil.which("patch"), "needs bash and patch")
class Vendor(unittest.TestCase):
    def setUp(self):
        temp = tempfile.TemporaryDirectory()
        self.addCleanup(temp.cleanup)
        self.root = Path(temp.name)
        (self.root / "script").mkdir()
        shutil.copy(VENDOR, self.root / "script/gpui_vendor.sh")
        self.gpui = self.root / "ThirdParty/gpui"
        (self.gpui / "patches").mkdir(parents=True)
        (self.gpui / "GPUI_COMMIT").write_text(OLD + "\n")
        (self.root / "bin").mkdir()
        cargo = self.root / "bin/cargo"
        cargo.write_text(CARGO)
        cargo.chmod(0o755)
        listed = VENDOR.read_text().split("\nCRATES=(", 1)[1].split(")", 1)[0].split()
        self.directories = sorted({entry.split(":")[-1].split("/")[0] for entry in listed})
        self.crates = [entry.split(":")[0] for entry in listed]

    def patch(self, name, before, after, path="gpui/src/lib.rs"):
        (self.gpui / "patches" / name).write_text(patch_text("What it is for.", path, before, after))

    def vendor(self, *args, rev=None, **env):
        environment = {
            **os.environ, "PATH": f"{self.root / 'bin'}:{os.environ['PATH']}", "STUB_CRATES": " ".join(self.crates),
            "EXPECTED_REV": rev or OLD, **env,
        }
        environment.pop("GPUI_REV", None)
        if rev:
            environment["GPUI_REV"] = rev
        return subprocess.run(["bash", str(self.root / "script/gpui_vendor.sh"), *args], env=environment,
                              capture_output=True, text=True)

    def test_vendor_applies_the_patches_in_name_order(self):
        self.patch("0001-first.patch", "one\ntwo\nthree\n", "one\ntwo\nthree\nfour\n")
        self.patch("0002-second.patch", "one\ntwo\nthree\nfour\n", "one\ntwo\nthree\nfour\nfive\n")
        (self.gpui / "gpui_dropped_upstream").mkdir()
        result = self.vendor(rev=NEW)
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((self.gpui / "gpui/src/lib.rs").read_text(), "one\ntwo\nthree\nfour\nfive\n")
        self.assertEqual((self.gpui / "GPUI_COMMIT").read_text().strip(), NEW)
        # Every crate the script names, under GPUI's directory names; a crate of the GPUI before is gone.
        self.assertEqual(sorted(path.name for path in self.gpui.iterdir() if path.is_dir()), sorted([*self.directories, "patches"]))
        self.assertTrue((self.gpui / "refineable/derive_refineable/src/lib.rs").exists())
        manifest = (self.gpui / "gpui/Cargo.toml").read_text()
        self.assertNotIn("[[example]]", manifest)
        self.assertIn('[dependencies.gpui_util]\npath = "../gpui_util"', manifest)
        self.assertFalse((self.gpui / "gpui/examples").exists())
        self.assertFalse((self.gpui / "gpui/.cargo-checksum.json").exists())

    def test_check_names_the_patches_that_fail_and_leaves_the_tree(self):
        self.patch("0001-applies.patch", "one\ntwo\nthree\n", "one\ntwo\nthree\nfour\n")
        self.patch("0002-fails.patch", "one\nTWO\nthree\n", "one\n2\nthree\n")
        self.patch("0003-moved.patch", "one\n", "two\n", path="gpui_windows/src/lib.rs")
        self.patch("0004-on-the-first.patch", "one\ntwo\nthree\nfour\n", "one\ntwo\nthree\nfour\nfive\n")
        before = sorted(path.name for path in self.gpui.iterdir())
        result = self.vendor("--check")
        self.assertEqual(result.returncode, 1, result.stderr)
        report = result.stdout.splitlines()
        self.assertIn("applies            0001-applies.patch", report)
        self.assertIn("FAILS              0002-fails.patch", report)
        self.assertIn("FAILS              0003-moved.patch", report)
        self.assertIn("applies            0004-on-the-first.patch", report)
        self.assertEqual(report[-1], f"2 of 4 patches fail on GPUI {OLD}")
        self.assertEqual(sorted(path.name for path in self.gpui.iterdir()), before)

        for name in ("0002-fails.patch", "0003-moved.patch"):
            (self.gpui / "patches" / name).unlink()
        result = self.vendor("--check")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual(result.stdout.splitlines()[-1], f"0 of 2 patches fail on GPUI {OLD}")

    def test_pristine_and_diff_write_a_patch(self):
        self.patch("0001-first.patch", "one\ntwo\nthree\n", "one\ntwo\nthree\nfour\n")
        out = self.root / "out"
        result = self.vendor("--pristine", GPUI_VENDOR_OUT=str(out))
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertEqual((out / "gpui/src/lib.rs").read_text(), "one\ntwo\nthree\n")
        self.assertFalse((self.gpui / "gpui").exists())

        self.assertEqual(self.vendor().returncode, 0)
        result = self.vendor("--diff")
        self.assertEqual(result.returncode, 0, result.stderr)
        self.assertIn("--- a/gpui/src/lib.rs\n+++ b/gpui/src/lib.rs\n", result.stdout)
        self.assertIn("\n+four\n", result.stdout)
        self.assertEqual(result.stdout.count("--- a/"), 1)

    def test_a_crate_gpui_dropped_or_added_stops_the_run(self):
        self.crates.remove("gpui_scheduler")
        result = self.vendor()
        self.assertEqual(result.returncode, 1)
        self.assertIn("has no crate gpui_scheduler", result.stderr)
        # A crate GPUI's crates name by path that the script does not list yet.
        self.crates.append("gpui_scheduler")
        result = self.vendor(STUB_PATH_DEPENDENCY="gpui_new_crate")
        self.assertEqual(result.returncode, 1)
        self.assertIn("add these crates to CRATES: gpui_new_crate", result.stderr)
        self.assertEqual((self.gpui / "GPUI_COMMIT").read_text().strip(), OLD)


if __name__ == "__main__":
    unittest.main()
