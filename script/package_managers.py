#!/usr/bin/env python3
"""OpenArc in package managers (docs/releasing.md, "Package managers"): Homebrew, the AUR, Nix and Flatpak. Their
files are in Packaging, and each names one stable release by version, build and SHA-256.

  package_managers.py update [TAG]     fill the files in from a release on GitHub, by default the newest stable one
  package_managers.py check            check that the files name one release and .SRCINFO is the PKGBUILD's
  package_managers.py flatpak          build the signed Flatpak repository on the Linux build host, into
                                       .build/releases/flatpak
  package_managers.py publish [NAME…]  publish homebrew, aur and flatpak (by default all) from the committed files

Nix reads the files from the repository: pushing main publishes them.

OPENARC_DESKTOP_HOST is the Linux build host (wsl) and OPENARC_RELEASE_ROOT its folder (openarc-release);
script/release_linux/flatpak_repo.sh names the settings it reads there. OPENARC_REPO_HOST is the server's SSH
destination, OPENARC_REPO_SSH_KEY its key, if any, and OPENARC_REPO_PATH the folder served as /linux, as for
release_linux.sh.
"""

import argparse
import json
import os
from pathlib import Path
import re
import shlex
import shutil
import subprocess
import sys
import tempfile

ROOT = Path(__file__).resolve().parent.parent
REPOSITORY = "levochkaa/OpenArc"
TAP = "levochkaa/homebrew-tap"
AUR = "ssh://aur@aur.archlinux.org/openarc-browser-bin.git"

CASK = "Packaging/homebrew/openarc.rb"
PKGBUILD = "Packaging/arch/PKGBUILD"
SRCINFO = "Packaging/arch/.SRCINFO"
NIX = "Packaging/nix/release.json"
FLATPAK = "Packaging/flatpak/su.openarc.OpenArc.yml"

# What script/release_linux/flatpak_repo.sh reads on the build host.
FLATPAK_SETTINGS = [
    "OPENARC_REPO_GNUPGHOME", "OPENARC_FLATPAK_KEY", "OPENARC_FLATPAK_CACHE", "OPENARC_FLATPAK_RUN_ARGS",
]

# makepkg's order of the fields.
SRCINFO_FIELDS = [
    "pkgdesc", "pkgver", "pkgrel", "epoch", "url", "install", "arch", "license", "makedepends", "depends", "optdepends",
    "provides", "conflicts", "replaces", "noextract", "options", "source", "sha256sums",
]


class PackagingError(Exception):
    pass


def run(*command, **options):
    return subprocess.run([str(part) for part in command], check=True, text=True, **options)


def replace(text, pattern, value):
    """`text` with the one match of `pattern`'s group replaced: a file that changed shape stops the update."""
    matches = list(re.finditer(pattern, text, re.MULTILINE))
    if len(matches) != 1:
        raise PackagingError(f"{len(matches)} matches of {pattern!r}, not 1")
    start, end = matches[0].span(1)
    return text[:start] + value + text[end:]


# ---- A release's facts


def release_facts(release):
    """What the files need of a release, as `gh release view --json` gives it."""
    tag = release["tagName"]
    match = re.fullmatch(r"v(\d+(?:\.\d+)+)-(\d+)", tag)
    if not match:
        raise PackagingError(f"{tag} is not a release's tag, v<version>-<build>")
    if release["isPrerelease"] or release["isDraft"]:
        raise PackagingError(f"{tag} is a pre-release or a draft; package managers get stable releases only")
    version, build = match.groups()
    assets = {asset["name"]: asset for asset in release["assets"]}

    def asset(name):
        digest = (assets.get(name) or {}).get("digest") or ""
        if not re.fullmatch(r"sha256:[0-9a-f]{64}", digest):
            raise PackagingError(f"{tag} has no {name} with a SHA-256")
        return digest.removeprefix("sha256:"), assets[name]["size"]

    arm64_sha256, _ = asset(f"OpenArc-Chrome-{version}-{build}-arm64.dmg")
    x64_sha256, _ = asset(f"OpenArc-Chrome-{version}-{build}-x64.dmg")
    deb_sha256, deb_size = asset(f"openarc_{version}.{build}-1_amd64.deb")
    return {
        "version": version,
        "build": build,
        "date": release["publishedAt"][:10],
        "arm64_sha256": arm64_sha256,
        "x64_sha256": x64_sha256,
        "deb_sha256": deb_sha256,
        "deb_size": str(deb_size),
    }


def read_release(tag):
    fields = "tagName,isPrerelease,isDraft,publishedAt,assets"
    # Without a tag, gh gives the release GitHub calls the latest, never a pre-release.
    command = ["gh", "release", "view", *([tag] if tag else []), "--repo", REPOSITORY, "--json", fields]
    return json.loads(run(*command, stdout=subprocess.PIPE).stdout)


# ---- The files


def update_cask(text, facts):
    """The cask's head, from its first stanza to `name`, written anew: a disk image for each Mac processor."""
    return replace(text, r'^cask "openarc" do\n((?:.*\n)*?)  name "', f'''\
  arch arm: "arm64", intel: "x64"

  version "{facts['version']},{facts['build']}"
  sha256 arm:   "{facts['arm64_sha256']}",
         intel: "{facts['x64_sha256']}"

  url "https://github.com/{REPOSITORY}/releases/download/v#{{version.csv.first}}-#{{version.csv.second}}/'''
        '''OpenArc-Chrome-#{version.csv.first}-#{version.csv.second}-#{arch}.dmg"
''')


def update_pkgbuild(text, facts):
    pkgver = f"{facts['version']}.{facts['build']}"
    if f"\npkgver={pkgver}\n" not in text:
        text = replace(text, r"^pkgrel=(\S+)$", "1")
    text = replace(text, r"^pkgver=(\S+)$", pkgver)
    return replace(text, r"^sha256sums=\('([^']+)'\)$", facts["deb_sha256"])


def update_nix(_, facts):
    return json.dumps(
        {"version": facts["version"], "build": facts["build"], "sha256": facts["deb_sha256"]}, indent=2) + "\n"


def update_flatpak(text, facts):
    version, build = facts["version"], facts["build"]
    text = replace(
        text, r"^        url: (\S+)$",
        f"https://github.com/{REPOSITORY}/releases/download/v{version}-{build}/openarc_{version}.{build}-1_amd64.deb")
    text = replace(text, r"^        sha256: (\S+)$", facts["deb_sha256"])
    text = replace(text, r"^        size: (\S+)$", facts["deb_size"])
    text = replace(text, r"s/@VERSION@/([^/]+)/", version)
    return replace(text, r"s/@DATE@/([^/]+)/", facts["date"])


def srcinfo(pkgbuild):
    """`makepkg --printsrcinfo` for a PKGBUILD of one package, without makepkg, which only Arch has."""
    script = 'source "$1"; for name in pkgname ' + " ".join(SRCINFO_FIELDS) + (
        '; do eval "values=(\\"\\${$name[@]}\\")"; for value in "${values[@]}"; do '
        '[[ -z "$value" ]] || printf \'%s\\t%s\\n\' "$name" "$value"; done; done')
    # A clean environment: a variable of the shell's own must not stand in for a missing field.
    output = subprocess.run(
        ["/bin/bash", "--noprofile", "--norc", "-c", script, "srcinfo", str(pkgbuild)],
        check=True, text=True, stdout=subprocess.PIPE, env={"PATH": "/usr/bin:/bin"}).stdout
    (_, name), *fields = [line.split("\t", 1) for line in output.splitlines()]
    lines = [f"pkgbase = {name}", *(f"\t{field} = {value}" for field, value in fields), "", f"pkgname = {name}"]
    return "\n".join(lines) + "\n"


UPDATES = {CASK: update_cask, PKGBUILD: update_pkgbuild, NIX: update_nix, FLATPAK: update_flatpak}


def update(root, facts):
    texts = {path: change((root / path).read_text(), facts) for path, change in UPDATES.items()}
    for path, text in texts.items():
        (root / path).write_text(text)
    (root / SRCINFO).write_text(srcinfo(root / PKGBUILD))


def check(root):
    """The release every file names, as `<version>-<build>`."""
    def find(path, pattern):
        match = re.search(pattern, (root / path).read_text(), re.MULTILINE)
        if not match:
            raise PackagingError(f"{path}: nothing matches {pattern!r}")
        return match.groups()

    nix = json.loads((root / NIX).read_text())
    release = (nix["version"], nix["build"])
    pkgver, = find(PKGBUILD, r"^pkgver=(\S+)$")
    named = {
        CASK: find(CASK, r'^  version "([^,"]+),(\d+)"$'),
        PKGBUILD: tuple(pkgver.rsplit(".", 1)),
        FLATPAK: find(FLATPAK, r"/releases/download/v([^/-]+)-(\d+)/openarc_"),
    }
    for path, value in named.items():
        if value != release:
            raise PackagingError(f"{path} names {'-'.join(value)}, {NIX} {'-'.join(release)}")
    checksums = {
        PKGBUILD: find(PKGBUILD, r"^sha256sums=\('([^']+)'\)$"),
        FLATPAK: find(FLATPAK, r"^        sha256: (\S+)$"),
    }
    for path, value in checksums.items():
        if value != (nix["sha256"],):
            raise PackagingError(f"{path} and {NIX} have different checksums of the .deb")
    if (root / SRCINFO).read_text() != srcinfo(root / PKGBUILD):
        raise PackagingError(f"{SRCINFO} is not the PKGBUILD's; run `script/package_managers.py update`")
    return "-".join(release)


# ---- Publishing


def publish_files(remote, branch, files, message):
    """Commits `files` (path in the remote repository to local path or text) to `branch` of `remote`."""
    with tempfile.TemporaryDirectory() as folder:
        clone = Path(folder) / "clone"
        run("git", "clone", "--quiet", remote, clone)
        for name, source in files.items():
            target = clone / name
            target.parent.mkdir(parents=True, exist_ok=True)
            if isinstance(source, Path):
                shutil.copyfile(source, target)
            elif not target.exists():
                target.write_text(source)
        git = ["git", "-C", clone]
        run(*git, "add", "--", *files)
        if subprocess.run([*git, "diff", "--cached", "--quiet"]).returncode == 0:
            print(f"{remote} is up to date")
            return
        run(*git, "commit", "--quiet", "-m", message)
        run(*git, "push", "--quiet", "origin", f"HEAD:{branch}")
        print(f"pushed to {remote}: {message}")


TAP_README = """# OpenArc's Homebrew tap

```bash
brew install levochkaa/tap/openarc
```

The cask is written in [OpenArc's repository](https://github.com/levochkaa/OpenArc) (`Packaging/homebrew`).
"""


def publish_homebrew(release):
    if subprocess.run(["gh", "repo", "view", TAP], capture_output=True).returncode != 0:
        run("gh", "repo", "create", TAP, "--public", "--description", "OpenArc's Homebrew tap")
    publish_files(f"https://github.com/{TAP}.git", "main",
                  {"Casks/openarc.rb": ROOT / CASK, "README.md": TAP_README}, f"openarc {release}")


def publish_aur(release):
    # The AUR takes only the master branch.
    publish_files(AUR, "master", {"PKGBUILD": ROOT / PKGBUILD, ".SRCINFO": ROOT / SRCINFO}, f"openarc {release}")


def build_flatpak(release):
    """The signed repository and the .flatpakref, copied to .build/releases/flatpak/<release>."""
    host = os.environ.get("OPENARC_DESKTOP_HOST", "wsl")
    remote = os.environ.get("OPENARC_RELEASE_ROOT", "openarc-release") + "/flatpak"
    settings = "".join(f"{name}={shlex.quote(os.environ[name])} " for name in FLATPAK_SETTINGS if name in os.environ)
    output = ROOT / ".build/releases/flatpak" / release
    output.mkdir(parents=True, exist_ok=True)
    run("ssh", host, f"mkdir -p {remote}/src {remote}/out")
    run("rsync", "-aR", "--delete", "--exclude", "__pycache__", "Packaging/flatpak", "script/release_linux",
        "Sources/Browser/Assets.xcassets/AppIcon.appiconset", f"{host}:{remote}/src/", cwd=ROOT)
    run("ssh", host, f"{settings}{remote}/src/script/release_linux/flatpak_repo.sh {remote}/out")
    run("rsync", "-a", "--delete", f"{host}:{remote}/out/", f"{output}/")
    print(f"built {output}")
    return output


def upload_flatpak(output, destination, ssh="ssh"):
    """To the folder the server serves as /linux/flatpak. The new files go first and the old ones last, so whoever
    updates meanwhile finds everything the summary they read names."""
    rsync = ["rsync", "-rltc", "--chmod=D755,F644", "-e", ssh]
    run(*rsync, "--exclude", "/repo/summary*", "--exclude", "/repo/refs", f"{output}/", f"{destination}/")
    run(*rsync, "--delete-delay", "--delay-updates", f"{output}/", f"{destination}/")


def publish_flatpak(release):
    host = os.environ.get("OPENARC_REPO_HOST")
    if not host:
        raise PackagingError("OPENARC_REPO_HOST is the server's SSH destination")
    folder = os.environ.get("OPENARC_REPO_PATH", "/var/www/openarc-packages") + "/flatpak"
    key = os.environ.get("OPENARC_REPO_SSH_KEY")
    ssh = f"ssh -i {shlex.quote(key)}" if key else "ssh"
    output = build_flatpak(release)
    run(*shlex.split(ssh), host, f"mkdir -p {shlex.quote(folder)}")
    upload_flatpak(output, f"{host}:{folder}", ssh)
    print("published https://api.openarcbrowser.app/linux/flatpak/openarc.flatpakref")


PUBLISHERS = {"homebrew": publish_homebrew, "aur": publish_aur, "flatpak": publish_flatpak}


def main():
    parser = argparse.ArgumentParser(description=__doc__, formatter_class=argparse.RawDescriptionHelpFormatter)
    commands = parser.add_subparsers(dest="command", required=True)
    commands.add_parser("update").add_argument("tag", nargs="?")
    commands.add_parser("check")
    commands.add_parser("flatpak")
    commands.add_parser("publish").add_argument("names", nargs="*", metavar="NAME")
    arguments = parser.parse_args()
    try:
        if arguments.command == "update":
            update(ROOT, release_facts(read_release(arguments.tag)))
        release = check(ROOT)
        print(f"Packaging names OpenArc {release}")
        if arguments.command == "flatpak":
            build_flatpak(release)
        if arguments.command == "publish":
            names = arguments.names or list(PUBLISHERS)
            if unknown := set(names) - set(PUBLISHERS):
                raise PackagingError(f"{', '.join(sorted(unknown))}: not one of {', '.join(PUBLISHERS)}")
            paths = ["Packaging", "script/release_linux"]
            if run("git", "status", "--porcelain", "--", *paths, cwd=ROOT, stdout=subprocess.PIPE).stdout:
                raise PackagingError(f"commit the changes in {' and '.join(paths)} first")
            for name in names:
                PUBLISHERS[name](release)
    except (PackagingError, subprocess.CalledProcessError) as error:
        print(f"error: {error}", file=sys.stderr)
        return 1
    return 0


if __name__ == "__main__":
    sys.exit(main())
