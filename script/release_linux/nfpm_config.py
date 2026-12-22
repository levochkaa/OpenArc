#!/usr/bin/env python3
"""Writes nfpm's configuration for an edition's .deb or .rpm: the staged app in /opt/openarc, the command on the PATH, the
desktop file, icons and metadata where desktops find them, Chrome's sandbox helper setuid root, the package
repository's key, and the scripts that install the AppArmor profile Chrome's sandbox needs on Ubuntu 23.10+ and the
repository's apt or dnf file."""

import argparse
import json
import os

# Each edition's package (docs/releasing.md#editions) and what its engines are. They install the same files, so only one
# of them can be there.
PACKAGES = {
    "openarc": "This package runs pages on the Chrome engine.",
    "openarc-full": "This package has the Chrome engine and Ladybird.",
    "openarc-ladybird": "This package runs pages on Ladybird, without the Chrome engine.",
    "openarc-webkitgtk": "This package runs pages on the system's WebKitGTK, without the Chrome engine.",
}


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", required=True)
    parser.add_argument("--name", choices=list(PACKAGES), required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--assets", required=True)
    parser.add_argument("--depends", required=True)
    parser.add_argument("--format", choices=["deb", "rpm"], required=True)
    # The key the repository's metadata is signed with: a binary keyring for apt's signed-by, armored for dnf.
    parser.add_argument("--repository-key", required=True)
    args = parser.parse_args()

    app = os.path.join(args.root, "openarc")
    contents = [
        {"src": app, "dst": "/opt/openarc", "type": "tree"},
        {"src": "/opt/openarc/openarc", "dst": "/usr/bin/openarc", "type": "symlink"},
        {"src": os.path.join(app, "share/applications/openarc.desktop"),
         "dst": "/usr/share/applications/openarc.desktop"},
        {"src": os.path.join(app, "share/metainfo/su.openarc.OpenArc.metainfo.xml"),
         "dst": "/usr/share/metainfo/su.openarc.OpenArc.metainfo.xml"},
        {"src": os.path.join(args.assets, "apparmor-openarc"), "dst": "/opt/openarc/apparmor-openarc"},
    ]
    icons = os.path.join(app, "share/icons/hicolor")
    for size in sorted(os.listdir(icons)):
        contents.append({"src": os.path.join(icons, size, "apps/openarc.png"),
                         "dst": f"/usr/share/icons/hicolor/{size}/apps/openarc.png"})
    sandbox = os.path.join(args.root, "chrome-sandbox")
    if os.path.exists(sandbox):
        # Chrome's setuid sandbox, for systems without unprivileged user namespaces (kept out of the tree above).
        contents.append({"src": sandbox, "dst": "/opt/openarc/chrome-engine/chrome-sandbox",
                         "file_info": {"mode": 0o4755, "owner": "root", "group": "root"}})

    contents.append({"src": args.repository_key,
                     "dst": ("/usr/share/keyrings/openarc.gpg" if args.format == "deb"
                             else "/etc/pki/rpm-gpg/RPM-GPG-KEY-openarc"),
                     "file_info": {"mode": 0o644}})

    depends = [entry for entry in args.depends.split(",") if entry]
    webkit = "libwebkit2gtk-4.1-0" if args.format == "deb" else "webkit2gtk4.1"
    # The edition with no other engine cannot do without it.
    webkit_only = args.name == "openarc-webkitgtk"
    if webkit_only and webkit not in depends:
        depends.append(webkit)
    others = [name for name in PACKAGES if name != args.name]
    config = {
        "name": args.name,
        "arch": "amd64",
        "platform": "linux",
        "version": args.version,
        "version_schema": "none",
        "release": "1",
        "section": "web",
        "priority": "optional",
        "maintainer": "OpenArc <support@openarcbrowser.app>",
        "description": f"A web browser with a sidebar of Spaces and tabs.\n{PACKAGES[args.name]}",
        "vendor": "OpenArc",
        "homepage": "https://openarcbrowser.app",
        "license": "Proprietary",
        "provides": ["www-browser"] if args.format == "deb" else ["webclient"],
        "depends": depends,
        "conflicts": others,
        # dpkg swaps one edition for another in one step. An rpm's Obsoletes would make dnf move people between
        # editions on its own: there the person asks for it (`dnf install --allowerasing`).
        **({"replaces": others} if args.format == "deb" else {}),
        # GTK draws Chrome's print and file dialogs; WebKitGTK is the system web view engine, loaded when present.
        # and Mesa's EGL and drivers give GPUI's window a renderer where the GPU's own driver has none. Mesa's
        # software Vulkan device draws where its software GL cannot hand frames to the X server (MIT-SHM refused).
        # libcurl handles updates and shell HTTP requests. Web pages use the engine’s own network stack.
        # The capture sound and dictation load libpulse-simple.so.0 at runtime.
        "recommends": (["xdg-utils", "libcurl4 | libcurl4t64", "libpulse0", "libgtk-3-0 | libgtk-3-0t64", "libegl-mesa0", "libgl1-mesa-dri",
                        "mesa-vulkan-drivers"]
                       if args.format == "deb" else ["xdg-utils", "libcurl", "pulseaudio-libs", "gtk3", "mesa-libEGL",
                                                     "mesa-dri-drivers", "mesa-vulkan-drivers"]),
        "suggests": [] if webkit_only else [webkit],
        "contents": contents,
        "scripts": {
            "postinstall": os.path.join(args.assets, "postinst"),
            "postremove": os.path.join(args.assets, "postrm"),
        },
        "rpm": {"compression": "zstd", "group": "Applications/Internet"},
        # Fedora ships an unrelated `openarc` (the ARC mail milter, 0:1.3.2 in Fedora 45), which dnf would otherwise
        # take for a newer build of this package and install over it. Epochs only ever go up.
        **({"epoch": "1"} if args.format == "rpm" else {}),
        "deb": {"compression": "zstd"},
    }
    print(json.dumps(config, indent=2))


if __name__ == "__main__":
    main()
