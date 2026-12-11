#!/usr/bin/env python3
"""Writes nfpm's configuration for the .deb and the .rpm: the staged app in /opt/openarc, the command on the PATH, the
desktop file, icons and metadata where desktops find them, Chrome's sandbox helper setuid root, and the scripts that
install the AppArmor profile Chrome's sandbox needs on Ubuntu 23.10+."""

import argparse
import json
import os


def main() -> None:
    parser = argparse.ArgumentParser()
    parser.add_argument("--root", required=True)
    parser.add_argument("--version", required=True)
    parser.add_argument("--assets", required=True)
    parser.add_argument("--depends", required=True)
    parser.add_argument("--format", choices=["deb", "rpm"], required=True)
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

    depends = [entry for entry in args.depends.split(",") if entry]
    config = {
        "name": "openarc",
        "arch": "amd64",
        "platform": "linux",
        "version": args.version,
        "version_schema": "none",
        "release": "1",
        "section": "web",
        "priority": "optional",
        "maintainer": "OpenArc <support@openarc.su>",
        "description": "A web browser with a sidebar of Spaces and tabs.",
        "vendor": "OpenArc",
        "homepage": "https://openarc.su",
        "license": "Proprietary",
        "provides": ["www-browser"] if args.format == "deb" else ["webclient"],
        "depends": depends,
        # GTK draws Chrome's print and file dialogs; WebKitGTK is the system web view engine, loaded when present.
        # and Mesa's EGL and drivers give GPUI's window a renderer where the GPU's own driver has none. Mesa's
        # software Vulkan device draws where its software GL cannot hand frames to the X server (MIT-SHM refused).
        "recommends": (["xdg-utils", "libgtk-3-0 | libgtk-3-0t64", "libegl-mesa0", "libgl1-mesa-dri",
                        "mesa-vulkan-drivers"]
                       if args.format == "deb" else ["xdg-utils", "gtk3", "mesa-libEGL", "mesa-dri-drivers",
                                                     "mesa-vulkan-drivers"]),
        "suggests": ["libwebkit2gtk-4.1-0"] if args.format == "deb" else ["webkit2gtk4.1"],
        "contents": contents,
        "scripts": {
            "postinstall": os.path.join(args.assets, "postinst"),
            "postremove": os.path.join(args.assets, "postrm"),
        },
        "rpm": {"compression": "zstd", "group": "Applications/Internet"},
        "deb": {"compression": "zstd"},
    }
    print(json.dumps(config, indent=2))


if __name__ == "__main__":
    main()
