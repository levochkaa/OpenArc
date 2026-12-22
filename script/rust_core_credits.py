#!/usr/bin/env python3
"""Writes the Rust crates that OpenArc links, with their licenses, into Credits.html.

`script/rust_core.sh credits` runs it after a crate update of the core (the rust-core-credits section);
`--gpui-shell` writes the crates the GPUI shell (Desktop/) adds, on macOS, Windows and Linux (the
gpui-shell-credits section). Crates whose license texts are identical share one block.
"""

import base64
import html
import json
import pathlib
import re
import subprocess
import sys
import urllib.request

ROOT = pathlib.Path(__file__).resolve().parent.parent
CREDITS = ROOT / "Sources/Browser/Resources/Credits.html"
APACHE_URL = "https://www.apache.org/licenses/LICENSE-2.0.txt"
CORE = {
    "workspace": ROOT / "Core",
    # The core library, its Android build, the openarc tool and the plugin host: what the apps ship.
    "packages": ["openarc-core", "openarc-core-android", "openarc-agent-cli", "openarc-plugin-host"],
    "targets": ["aarch64-apple-darwin", "x86_64-apple-darwin", "aarch64-linux-android"],
    "marker": "rust-core-credits",
    "heading": "Rust crates",
    "intro": "The Rust core of OpenArc links these crates from",
    "skip": set(),
}
GPUI_SHELL = {
    "workspace": ROOT / "Desktop",
    "packages": ["openarc-desktop"],
    "targets": ["aarch64-apple-darwin", "x86_64-apple-darwin", "x86_64-pc-windows-msvc", "aarch64-pc-windows-msvc", "x86_64-unknown-linux-gnu"],
    "marker": "gpui-shell-credits",
    "heading": "Rust crates of the GPUI shell",
    "intro": "The GPUI shell (macOS, Windows and Linux) links these crates beyond the core's, from",
    "skip": None,  # The core's crates, filled in when the section is made.
}
# UniFFI's crates ship without a license file; the text is the repository's.
MISSING = []
# Crates without license files whose repository is not on GitHub.
CRATE_LICENSES = {"seahash": "https://gitlab.redox-os.org/redox-os/seahash/-/raw/master/LICENSE"}
LICENSE_FALLBACKS = {"MPL-2.0": "https://raw.githubusercontent.com/mozilla/uniffi-rs/main/LICENSE"}
# Crates published without a license file: their repository's.
RQUICKJS_LICENSE = "https://raw.githubusercontent.com/DelSkayn/rquickjs/master/LICENSE"
PACKAGE_LICENSE_FALLBACKS = {"rquickjs": RQUICKJS_LICENSE, "rquickjs-core": RQUICKJS_LICENSE, "rquickjs-sys": RQUICKJS_LICENSE}
# Files inside a crate whose code it builds in, credited after the crate's own license.
BUNDLED_LICENSES = {"rquickjs-sys": ["quickjs/LICENSE"]}


def cargo(workspace, *arguments):
    return subprocess.run(["cargo", *arguments], cwd=workspace, check=True, capture_output=True, text=True).stdout


def linked_packages(config):
    """Name and version of every crate linked into the packages, proc macros, build tools and the repository's
    own crates (local paths) left out."""
    packages = set()
    for package in config["packages"]:
        for target in config["targets"]:
            tree = cargo(
                config["workspace"], "tree", "--locked", "-p", package, "-e", "normal,no-proc-macro",
                "--target", target, "--prefix", "none", "--format", "{p}",
            )
            for line in tree.splitlines():
                match = re.match(r"(\S+) v(\S+)", line)
                if match and "(/" not in line:
                    packages.add((match.group(1), match.group(2)))
    return packages


def license_text(package):
    """The MIT text of a dual-licensed crate, otherwise its only license."""
    directory = pathlib.Path(package["manifest_path"]).parent
    expression = package.get("license") or ""
    candidates = (
        ["LICENSE-MIT", "LICENSE-MIT.md", "LICENSE", "LICENSE.md", "LICENCE"]
        if "MIT" in expression
        else ["LICENSE", "LICENSE.md", "LICENCE", "LICENSE-APACHE"]
    )
    bundled = "".join(
        f"\n\n{relative.split('/')[0]}:\n{(directory / relative).read_text().strip()}"
        for relative in BUNDLED_LICENSES.get(package["name"], [])
    )
    for name in candidates:
        path = directory / name
        if path.is_file():
            return path.read_text().strip() + bundled
    # A crate published without its license files: its repository's, or Apache-2.0 where offered, whose text is
    # the same for every project.
    url = (
        PACKAGE_LICENSE_FALLBACKS.get(package["name"])
        or CRATE_LICENSES.get(package["name"])
        or LICENSE_FALLBACKS.get(expression)
    )
    if not url and "Apache-2.0" in expression:
        url = APACHE_URL
    if url:
        # Some hosts refuse Python's default user agent.
        with urllib.request.urlopen(urllib.request.Request(url, headers={"User-Agent": "curl/8"})) as response:
            return response.read().decode().strip() + bundled
    # Otherwise the license file of the crate's repository, as GitHub detects it.
    repository = re.match(r"https://github\.com/([^/]+)/([^/.]+)", package.get("repository") or "")
    if repository:
        text = repository_license(*repository.groups())
        if text:
            return text
    MISSING.append(f"{package['name']} {package['version']} ({expression})")
    return ""


def repository_license(owner, name):
    """The license file GitHub found in a repository, through the signed-in `gh` when there is one."""
    try:
        reply = subprocess.run(
            ["gh", "api", f"repos/{owner}/{name}/license"], check=True, capture_output=True, text=True
        ).stdout
    except (OSError, subprocess.CalledProcessError):
        try:
            with urllib.request.urlopen(f"https://api.github.com/repos/{owner}/{name}/license") as response:
                reply = response.read().decode()
        except OSError:
            return None
    content = json.loads(reply).get("content")
    return base64.b64decode(content).decode().strip() if content else None


def section(config):
    metadata = json.loads(cargo(config["workspace"], "metadata", "--locked", "--format-version", "1"))
    by_key = {(package["name"], package["version"]): package for package in metadata["packages"]}
    groups = {}
    for key in sorted(linked_packages(config) - config["skip"]):
        package = by_key[key]
        groups.setdefault(license_text(package), []).append(package)

    lines = [
        f"<!-- {config['marker']}:begin -->",
        f"  <h2>{config['heading']}</h2>",
        "  <p>",
        f"    {config['intro']}",
        '    <a href="https://crates.io">crates.io</a>. Each license below covers the crates listed above it.',
        "  </p>",
    ]
    for text, packages in sorted(groups.items(), key=lambda group: group[1][0]["name"]):
        names = []
        for package in packages:
            homepage = package.get("repository") or package.get("homepage") or f"https://crates.io/crates/{package['name']}"
            names.append(f'<a href="{html.escape(homepage)}">{html.escape(package["name"])}</a> {package["version"]}')
        licenses = sorted({package.get("license") or "" for package in packages})
        lines.append(f"  <p>{', '.join(names)}. License: {html.escape(' / '.join(licenses))}.</p>")
        lines.append(f"  <pre>{html.escape(text, quote=False)}</pre>")
    lines.append(f"<!-- {config['marker']}:end -->")
    return "\n".join(lines)


def main():
    config = CORE
    if "--gpui-shell" in sys.argv[1:]:
        config = dict(GPUI_SHELL, skip=linked_packages(CORE))
    begin = f"<!-- {config['marker']}:begin -->"
    end_marker = f"<!-- {config['marker']}:end -->"
    credits = CREDITS.read_text()
    if begin not in credits or end_marker not in credits:
        sys.exit(f"error: {CREDITS} has no {begin} … {end_marker} section")
    start = credits.index(begin)
    end = credits.index(end_marker) + len(end_marker)
    text = section(config)
    if MISSING:
        sys.exit("error: no license text for " + ", ".join(MISSING))
    CREDITS.write_text(credits[:start] + text + credits[end:])


if __name__ == "__main__":
    main()
