#!/usr/bin/env python3
"""Writes the GPUI shell's command catalog (Desktop/openarc-shell/src/ui/settings/shortcut_catalog.rs) from the Mac
app's: every `BrowserCommandID` in order, with its menu title's string key and its default shortcut
(`BrowserCommands` in BrowserKeyboardShortcuts.swift). Settings ▸ Shortcuts lists them in both interfaces.

  script/gpui_shell/shortcut_catalog.py           write the file
  script/gpui_shell/shortcut_catalog.py --check   fail when the file differs from what it would write
"""

import re
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parents[2]
SWIFT = ROOT / "Sources" / "Browser"
OUT = ROOT / "Desktop" / "openarc-shell" / "src" / "ui" / "settings" / "shortcut_catalog.rs"
MODIFIERS = {"command": 1 << 20, "shift": 1 << 17, "option": 1 << 19, "control": 1 << 18}
ARROWS = {"upArrow": "\\u{f700}", "downArrow": "\\u{f701}", "leftArrow": "\\u{f702}", "rightArrow": "\\u{f703}"}


def strings() -> dict:
    keys = {}
    for path in SWIFT.rglob("*.swift"):
        text = path.read_text()
        for name, key in re.findall(r'static (?:let|var) (\w+)\s*=\s*NSLocalizedString\(\s*"([^"]+)"', text):
            keys[name] = key
        for match in re.finditer(r"static func (\w+)\(", text):
            key = re.search(r'NSLocalizedString\(\s*"([^"]+)"', text[match.end():match.end() + 800])
            if key:
                keys.setdefault(match.group(1), key.group(1))
    return keys


def shortcut(text: str) -> tuple[str, int]:
    text = text.strip()
    if text.endswith(".unassigned"):
        return "", 0
    arrow = re.fullmatch(r"(?:BrowserKeyboardShortcut)?\.(\w+Arrow)", text)
    if arrow:
        return ARROWS[arrow.group(1)], MODIFIERS["command"]
    match = re.fullmatch(r'BrowserKeyboardShortcut\(\s*(?:"((?:[^"\\]|\\.)*)"|\.(\w+Arrow)|BrowserKeyboardShortcut\.(\w+Arrow))'
                         r'(?:\s*,\s*modifiers:\s*\[([^\]]*)\])?\s*,?\s*\)', text, re.S)
    if not match:
        raise SystemExit(f"cannot read the shortcut {text!r}")
    key = match.group(1) if match.group(1) is not None else ARROWS[match.group(2) or match.group(3)]
    names = re.findall(r"\.(\w+)", match.group(4)) if match.group(4) is not None else ["command"]
    return key, sum(MODIFIERS[name] for name in names)


def main() -> None:
    keys = strings()
    swift = (SWIFT / "BrowserKeyboardShortcuts.swift").read_text()
    body = swift[swift.index("enum BrowserCommands {"):]
    descriptors = {}
    for match in re.finditer(r"static let (\w+) = BrowserCommandDescriptor\((.*?)\n    \)", body, re.S):
        fields = match.group(2)
        menu = re.search(r"menuTitle:\s*BrowserStrings\.(\w+)(?:\(([^)]*)\))?", fields)
        short = re.search(r"shortcut:\s*(.*?),?\s*$", fields, re.S).group(1)
        descriptors[match.group(1)] = ((keys[menu.group(1)], (menu.group(2) or "").strip()), shortcut(short))
    preferences = (SWIFT / "BrowserUserPreferences.swift").read_text()
    cases_text = preferences[preferences.index("enum BrowserCommandID"):]
    cases_text = cases_text[:cases_text.index("// MARK: Internal")]
    commands = re.findall(r"case (\w+)", cases_text)
    defaults = dict(re.findall(r"case \.(\w+):\s*BrowserCommands\.(\w+)", preferences))
    # `BrowserCommands.goToSidebarItem(index)`: ⌘1 to ⌘8 for the first eight items.
    item = re.search(r"static func goToSidebarItem.*?menuTitle:\s*BrowserStrings\.(\w+)", body, re.S).group(1)
    for index in range(8):
        descriptors[f"goToSidebarItem{index + 1}"] = ((keys[item], str(index + 1)), (str(index + 1), MODIFIERS["command"]))
        defaults[f"goToSidebarItem{index + 1}"] = f"goToSidebarItem{index + 1}"
    lines = [
        "//! The commands Settings ▸ Shortcuts lists, in the Mac app's order (`BrowserCommandID`), with the string key",
        "//! of each one's menu title and its default shortcut (`BrowserCommands`): a key equivalent as AppKit's menus",
        "//! take it and `NSEvent.ModifierFlags` bits. Written by `script/gpui_shell/shortcut_catalog.py`; run it after",
        "//! the Mac app's commands change.",
        "",
        "/// A command: its ID, its title's string key and the number the title takes (or none), and its default key",
        "/// equivalent and modifier bits.",
        "pub const COMMANDS: &[(&str, &str, &str, &str, u64)] = &[",
    ]
    for command in commands:
        (title, argument), (key, modifiers) = descriptors[defaults[command]]
        escaped = key.replace("\\", "\\\\").replace('"', '\\"') if not key.startswith("\\u{") else key
        lines.append(f'    ("{command}", "{title}", "{argument}", "{escaped}", {modifiers}),')
    lines.append("];")
    text = "\n".join(lines) + "\n"
    if "--check" in sys.argv:
        if OUT.read_text() != text:
            raise SystemExit(f"{OUT} is stale: run script/gpui_shell/shortcut_catalog.py")
        return
    OUT.write_text(text)
    print(f"wrote {len(commands)} commands to {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
