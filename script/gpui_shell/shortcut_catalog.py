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
# Commands the GPUI shell also makes available without a macOS menu bar.
SHELL_COMMANDS = [
    ("toggleStayOnTop", "browser.menu.stay_on_top", ["stay on top", "always on top", "float window"], "pin"),
    ("restoreData", "browser.menu.restore_data", ["restore data", "restore session", "backup", "snapshots"], "clock.arrow.circlepath"),
    ("supportOpenArc", "browser.menu.support_openarc", ["support", "donate", "donation", "tip", "sponsor", "ko-fi"], "heart"),
]
MODIFIERS = {"command": 1 << 20, "shift": 1 << 17, "option": 1 << 19, "control": 1 << 18}
ARROWS = {"upArrow": "\\u{f700}", "downArrow": "\\u{f701}", "leftArrow": "\\u{f702}", "rightArrow": "\\u{f703}"}


def strings() -> dict:
    keys = {}
    for path in SWIFT.rglob("*.swift"):
        text = path.read_text()
        for name, key in re.findall(r'static var (\w+): String\s*\{\s*BrowserAppLanguage\.localized\(\s*"([^"]+)"', text):
            keys[name] = key
        for match in re.finditer(r"static func (\w+)\(", text):
            key = re.search(r'BrowserAppLanguage\.localized\(\s*"([^"]+)"', text[match.end():match.end() + 800])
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


def switch_cases(text: str, start: str) -> dict:
    """The `case .a, .b: value` arms of the switch after `start`, by case name."""
    body = text[text.index(start):]
    body = body[body.index("switch self {") + len("switch self {"):]
    depth, end = 1, 0
    for index, character in enumerate(body):
        if character == "{":
            depth += 1
        elif character == "}":
            depth -= 1
            if depth == 0:
                end = index
                break
    body = body[:end]
    arms = {}
    for match in re.finditer(r"case ((?:\.\w+,?\s*)+):(.*?)(?=\n\s*case |\n\s*default:|\Z)", body, re.S):
        for name in re.findall(r"\.(\w+)", match.group(1)):
            arms[name] = match.group(2).strip()
    return arms


def help_titles(body: str, keys: dict, defaults: dict, commands: list) -> dict:
    """Each command's help title's string key and argument, as its menu title's."""
    titles = {}
    for match in re.finditer(r"static let (\w+) = BrowserCommandDescriptor\((.*?)\n    \)", body, re.S):
        help_title = re.search(r"helpTitle:\s*BrowserStrings\.(\w+)(?:\(([^)]*)\))?", match.group(2))
        if help_title:
            titles[match.group(1)] = (keys[help_title.group(1)], (help_title.group(2) or "").strip())
    item = re.search(r"static func goToSidebarItem.*?helpTitle:\s*BrowserStrings\.(\w+)", body, re.S)
    for index in range(8):
        titles[f"goToSidebarItem{index + 1}"] = (keys[item.group(1)], str(index + 1)) if item else ("", "")
    return {command: titles.get(defaults[command], ("", "")) for command in commands}


def command_bar_lines(commands: list, helps: dict) -> list:
    """`COMMAND_BAR`: each command's help title, the words the command bar also finds it by and its symbol
    (`commandBarSearchAliases`, `commandBarSystemImageName`)."""
    model = (SWIFT / "BrowserCommandBarWords.swift").read_text()
    aliases = switch_cases(model, "var commandBarSearchAliases: [String] {")
    symbols = switch_cases(model, "var commandBarSystemImageName: String {")
    note_symbol = re.search(r'static let symbolName = "([^"]+)"', (SWIFT / "BrowserNotes.swift").read_text())
    lines = [
        "",
        "/// What the command bar finds each command by and shows it with, in `COMMANDS`' order: its help title's string",
        "/// key and argument, the other words it is found by, and its symbol (`commandBarSearchAliases`,",
        "/// `commandBarSystemImageName`).",
        "#[rustfmt::skip]",
        "pub const COMMAND_BAR: &[(&str, &str, &str, &[&str], &str)] = &[",
    ]
    for command in commands:
        number = re.search(r"(\d+)$", command)

        def interpolated(text: str) -> str:
            # `\(sidebarItemIndex + 1)` is the command's own number, as goToSidebarItem3's "tab 3".
            if not number:
                return text
            text = re.sub(r"\\\(\w+ \+ 1\)", number.group(1), text)
            return re.sub(r"\\\(\w+\)", str(int(number.group(1)) - 1), text)

        words = [interpolated(word) for word in re.findall(r'"((?:[^"\\]|\\.)*)"', aliases.get(command, "[]"))]
        symbol_text = interpolated(symbols.get(command, '"command"'))
        symbol = re.search(r'"([^"]+)"', symbol_text)
        name = symbol.group(1) if symbol else (note_symbol.group(1) if note_symbol and "BrowserNoteURL" in symbol_text else "command")
        help_key, help_argument = helps[command]
        quoted = ", ".join(f'"{word}"' for word in words)
        lines.append(f'    ("{command}", "{help_key}", "{help_argument}", &[{quoted}], "{name}"),')
    for command, title, words, name in SHELL_COMMANDS:
        quoted = ", ".join(f'"{word}"' for word in words)
        lines.append(f'    ("{command}", "{title}", "", &[{quoted}], "{name}"),')
    lines.append("];")
    return lines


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
    for command, title, _, _ in SHELL_COMMANDS:
        lines.append(f'    ("{command}", "{title}", "", "", 0),')
    lines.append("];")
    lines += command_bar_lines(commands, help_titles(body, keys, defaults, commands))
    text = "\n".join(lines) + "\n"
    if "--check" in sys.argv:
        if OUT.read_text() != text:
            raise SystemExit(f"{OUT} is stale: run script/gpui_shell/shortcut_catalog.py")
        return
    OUT.write_text(text)
    print(f"wrote {len(commands) + len(SHELL_COMMANDS)} commands to {OUT.relative_to(ROOT)}")


if __name__ == "__main__":
    main()
