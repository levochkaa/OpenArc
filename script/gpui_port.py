#!/usr/bin/env -S python3 -I
"""Ports OpenArc's GPUI patches (ThirdParty/gpui/patches) to a newer GPUI, in a scratch git repository.

The patches are plain diffs against one GPUI commit. Here each becomes a commit on the old GPUI, and the commits
are cherry-picked onto the new one, so git merges each patch three ways (renames followed) and leaves only the
real conflicts. See docs/gpui-updates.md and the gpui-update skill.

  start DIR [--old REV] [--new REV]
            DIR/port: branch `old` is the old GPUI with one commit a patch (subject: the patch's name, body: its
            header); branch `work` starts at the new GPUI. REV defaults: old is main's ThirdParty/gpui/GPUI_COMMIT,
            new is this checkout's.
  next DIR  cherry-pick the patches not yet on `work`, in order, until one conflicts. Resolve it in DIR/port
            (`git add -A && git -c core.editor=true cherry-pick --continue`), then run `next` again. A patch the
            new GPUI already holds is dropped and named.
  sync DIR  copy DIR/port's tree to ThirdParty/gpui, to build and test the port before the patches are written.
  fixup DIR NAME
            commit DIR/port's changes as a fixup of the patch NAME (a build fix found after its commit).
  squash DIR
            fold the fixups into their patches and put the patches in name order, the order they are applied in.
  export DIR
            write ThirdParty/gpui/patches from `work`'s commits; `script/gpui_vendor.sh` then rebuilds
            ThirdParty/gpui from them, which must give DIR/port's tree.

Standard library only; run with python3 -I.
"""

from __future__ import annotations

import argparse
import os
import shutil
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
GPUI = ROOT / "ThirdParty/gpui"
PATCHES = GPUI / "patches"
COMMIT_FILE = "ThirdParty/gpui/GPUI_COMMIT"
# What ThirdParty/gpui holds beside the crates.
KEPT = {"patches", "README.md", "GPUI_COMMIT"}


def run(cmd, *, cwd=None, check=True, env=None, input=None):
    result = subprocess.run(cmd, cwd=cwd, env=env, input=input, stdout=subprocess.PIPE, stderr=subprocess.PIPE)
    if check and result.returncode != 0:
        raise SystemExit(f"error: {' '.join(map(str, cmd))} exited {result.returncode}\n{result.stderr.decode(errors='replace')[-3000:]}")
    return result


def git(port: Path, *args, check=True, input=None, env=None):
    return run(["git", "-C", str(port), *args], check=check, input=input, env=env)


def out(port: Path, *args) -> str:
    return git(port, *args).stdout.decode()


def patch_names() -> list[str]:
    return sorted(path.name.removesuffix(".patch") for path in PATCHES.glob("*.patch"))


def split_patch(text: str) -> tuple[str, str]:
    """A patch file's header (what it is for) and its diff."""
    lines = text.splitlines(keepends=True)
    for index, line in enumerate(lines):
        if line.startswith(("diff --git ", "--- a/")):
            return "".join(lines[:index]).strip("\n"), "".join(lines[index:])
    raise SystemExit("error: a patch without a diff")


def vendor(rev: str, destination: Path) -> None:
    print(f"Vendoring GPUI {rev[:10]} without the patches", file=sys.stderr)
    run([str(ROOT / "script/gpui_vendor.sh"), "--pristine"], env={**os.environ, "GPUI_REV": rev, "GPUI_VENDOR_OUT": str(destination)})


def replace_tree(port: Path, source: Path) -> None:
    for entry in port.iterdir():
        if entry.name == ".git":
            continue
        shutil.rmtree(entry) if entry.is_dir() else entry.unlink()
    for entry in source.iterdir():
        if entry.name in KEPT:
            continue
        shutil.copytree(entry, port / entry.name) if entry.is_dir() else shutil.copy2(entry, port / entry.name)


def commit(port: Path, subject: str, body: str = "", *extra: str) -> None:
    git(port, "add", "-A")
    message = subject + ("\n\n" + body if body else "") + "\n"
    git(port, "commit", "--quiet", "--allow-empty", "--cleanup=verbatim", *extra, "-F", "-", input=message.encode())


def patch_commits(port: Path, branch: str = "work") -> list[tuple[str, str]]:
    """(sha, subject) of the patch commits on `branch`, oldest first."""
    base = "new-pristine" if branch == "work" else "old-pristine"
    lines = out(port, "log", "--reverse", "--format=%H %s", f"{base}..{branch}").splitlines()
    return [tuple(line.split(" ", 1)) for line in lines]


def cmd_start(args) -> int:
    directory = Path(args.directory).resolve()
    port = directory / "port"
    if port.exists():
        raise SystemExit(f"error: {port} exists; choose a new directory")
    here = (GPUI / "GPUI_COMMIT").read_text().strip()
    on_main = run(["git", "-C", str(ROOT), "show", f"main:{COMMIT_FILE}"], check=False)
    old = args.old or (on_main.stdout.decode().strip() if on_main.returncode == 0 else here)
    new = args.new or here
    if old == new and not args.same:
        raise SystemExit(f"error: old and new are both {old[:10]}; pass --new REV")
    directory.mkdir(parents=True, exist_ok=True)
    vendor(old, directory / "old")
    vendor(new, directory / "new")

    port.mkdir()
    git(port, "init", "--quiet", "-b", "old")
    for key, value in (("user.name", "gpui-port"), ("user.email", "gpui-port@localhost"), ("core.autocrlf", "false"),
                       ("commit.gpgsign", "false"), ("merge.conflictStyle", "zdiff3"), ("merge.renameLimit", "5000"),
                       ("diff.renameLimit", "5000")):
        git(port, "config", key, value)
    replace_tree(port, directory / "old")
    commit(port, f"GPUI {old}")
    git(port, "tag", "old-pristine")
    for name in patch_names():
        header, diff = split_patch((PATCHES / f"{name}.patch").read_text())
        applied = run(["patch", "-p1", "--quiet", "--no-backup-if-mismatch", "--force"], cwd=port, input=diff.encode(), check=False)
        if applied.returncode != 0:
            raise SystemExit(f"error: {name} does not apply to GPUI {old[:10]}: the patches are not this commit's\n{applied.stdout.decode()[-2000:]}")
        commit(port, name, header)

    git(port, "checkout", "--quiet", "--orphan", "work")
    replace_tree(port, directory / "new")
    commit(port, f"GPUI {new}")
    git(port, "tag", "new-pristine")
    print(f"{port}: {len(patch_names())} patches on GPUI {old[:10]} (branch old); branch work is GPUI {new[:10]}")
    print(f"next: script/gpui_port.py next {args.directory}")
    return 0


def conflicts(port: Path) -> list[str]:
    status = out(port, "status", "--porcelain").splitlines()
    return [line[3:] for line in status if line[:2] in ("UU", "AA", "DU", "UD", "AU", "UA", "DD")]


def cmd_next(args) -> int:
    port = Path(args.directory).resolve() / "port"
    if (port / ".git/CHERRY_PICK_HEAD").exists():
        raise SystemExit("error: a patch is still being resolved; finish it with `git cherry-pick --continue`")
    done = {subject for _, subject in patch_commits(port)}
    dropped = set((port / ".git/gpui-port-dropped").read_text().split()) if (port / ".git/gpui-port-dropped").exists() else set()
    for sha, name in patch_commits(port, "old"):
        if name in done or name in dropped:
            continue
        picked = git(port, "cherry-pick", "--empty=drop", sha, check=False)
        if picked.returncode == 0:
            if out(port, "log", "-1", "--format=%s").strip() == name:
                print(f"ok        {name}")
            else:
                dropped.add(name)
                (port / ".git/gpui-port-dropped").write_text("\n".join(sorted(dropped)) + "\n")
                print(f"UPSTREAM  {name}: the new GPUI already holds it; dropped (find the upstream change and say so)")
            continue
        files = conflicts(port)
        if not files:
            raise SystemExit(f"error: cherry-pick of {name} failed without conflicts:\n{picked.stderr.decode()[-2000:]}")
        print(f"CONFLICT  {name}")
        for path in files:
            target = port / path
            count = target.read_text(errors="replace").count("\n<<<<<<< ") if target.is_file() else 0
            print(f"    {path}" + (f" ({count} conflicts)" if count else " (deleted or moved upstream: find where its code went)"))
        print(f"resolve in {port}, then: git add -A && git -c core.editor=true cherry-pick --continue; then `next` again")
        print("drop it instead (upstream does the same): git cherry-pick --skip, and note the upstream change")
        return 1
    print("every patch is on `work`; build and test (`sync`), then `squash` and `export`")
    return 0


def cmd_sync(args) -> int:
    port = Path(args.directory).resolve() / "port"
    for entry in GPUI.iterdir():
        if entry.name not in KEPT and entry.is_dir():
            shutil.rmtree(entry)
    for entry in port.iterdir():
        if entry.name != ".git":
            shutil.copytree(entry, GPUI / entry.name)
    print(f"ThirdParty/gpui is {port}'s tree")
    return 0


def cmd_fixup(args) -> int:
    port = Path(args.directory).resolve() / "port"
    shas = [sha for sha, subject in patch_commits(port) if subject == args.name]
    if not shas:
        raise SystemExit(f"error: no patch named {args.name} on `work`")
    git(port, "add", "-A")
    git(port, "commit", "--quiet", f"--fixup={shas[-1]}")
    print(f"fixup for {args.name}")
    return 0


def cmd_squash(args) -> int:
    port = Path(args.directory).resolve() / "port"
    editor = (
        "import sys\n"
        "path = sys.argv[1]\n"
        "mains, fixups = {}, {}\n"
        "for line in open(path):\n"
        "    parts = line.split(None, 2)\n"
        "    if len(parts) < 3 or parts[0] != 'pick':\n"
        "        continue\n"
        "    subject = parts[2].strip().removeprefix('# ')\n"
        "    if subject.startswith('fixup! '):\n"
        "        fixups.setdefault(subject.removeprefix('fixup! '), []).append(parts[1])\n"
        "    else:\n"
        "        mains[subject] = parts[1]\n"
        "missing = [name for name in fixups if name not in mains]\n"
        "assert not missing, missing\n"
        "with open(path, 'w') as todo:\n"
        "    for subject in sorted(mains):\n"
        "        todo.write(f'pick {mains[subject]} {subject}\\n')\n"
        "        for sha in fixups.get(subject, []):\n"
        "            todo.write(f'fixup {sha}\\n')\n"
    )
    script = port / ".git/gpui-port-todo.py"
    script.write_text(editor)
    before = out(port, "rev-parse", "work^{tree}").strip()
    env = {**os.environ, "GIT_SEQUENCE_EDITOR": f"{sys.executable} -I {script}", "GIT_EDITOR": "true"}
    rebased = git(port, "rebase", "-i", "new-pristine", check=False, env=env)
    if rebased.returncode != 0:
        print(rebased.stdout.decode()[-1500:], rebased.stderr.decode()[-1500:], sep="\n")
        print("a fixup does not fit its patch where the series puts it: resolve, `git add -A`, `git rebase --continue`,")
        print(f"then compare with the tree before: git diff {before} work, and `fixup` what is missing")
        return 1
    after = out(port, "rev-parse", "work^{tree}").strip()
    if before != after:
        print(f"warning: the tree changed ({before[:10]} -> {after[:10]}); git diff {before[:10]} work shows what a fixup lost")
        return 1
    print(f"{len(patch_commits(port))} patches in name order, the tree unchanged")
    return 0


def cmd_export(args) -> int:
    port = Path(args.directory).resolve() / "port"
    commits = patch_commits(port)
    names = [subject for _, subject in commits]
    if any(name.startswith("fixup! ") for name in names) or names != sorted(names):
        raise SystemExit("error: run `squash` first: the patches are applied in name order")
    for path in PATCHES.glob("*.patch"):
        path.unlink()
    for sha, name in commits:
        header = out(port, "log", "-1", "--format=%b", sha).strip("\n")
        if not header:
            raise SystemExit(f"error: {name} has no header; say what it is for in its commit message's body")
        diff = out(port, "diff", "--no-renames", "--no-color", "--src-prefix=a/", "--dst-prefix=b/", f"{sha}^", sha)
        if "GIT binary patch" in diff or "\nBinary files " in diff:
            raise SystemExit(f"error: {name} changes a binary file, which a patch cannot carry")
        (PATCHES / f"{name}.patch").write_text(header + "\n\n" + diff)
    print(f"wrote {len(commits)} patches to {PATCHES.relative_to(ROOT)}; now: script/gpui_vendor.sh")
    return 0


def main() -> int:
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    sub = parser.add_subparsers(dest="command", required=True)
    p = sub.add_parser("start")
    p.add_argument("directory")
    p.add_argument("--old")
    p.add_argument("--new")
    p.add_argument("--same", action="store_true", help="allow old and new to be one commit, to rewrite the patches only")
    p.set_defaults(func=cmd_start)
    for name, func in (("next", cmd_next), ("sync", cmd_sync), ("squash", cmd_squash), ("export", cmd_export)):
        p = sub.add_parser(name)
        p.add_argument("directory")
        p.set_defaults(func=func)
    p = sub.add_parser("fixup")
    p.add_argument("directory")
    p.add_argument("name")
    p.set_defaults(func=cmd_fixup)
    args = parser.parse_args()
    return args.func(args) or 0


if __name__ == "__main__":
    sys.exit(main())
