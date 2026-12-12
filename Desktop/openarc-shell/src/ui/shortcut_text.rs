//! Shortcuts as the platform writes them. The Mac keeps AppKit's glyphs (⌃⌥⇧⌘ then the key: "⇧⌘O"); Windows and
//! Linux name the modifiers before the key, joined with "+" ("Ctrl+Shift+O"), as their apps write them. The Mac's ⌘
//! and ⌃ are both Ctrl there: the shell binds ⌘'s shortcuts to Ctrl and keeps ⌃'s on Ctrl.

use gpui::SharedString;
use openarc_native::modifiers::{COMMAND, CONTROL, OPTION, SHIFT};

/// A shortcut from its key equivalent (as AppKit's menus take it) and `openarc_native::modifiers` bits, for the menus
/// the shell draws itself on Windows and Linux (the Mac's are AppKit's).
#[cfg(not(target_os = "macos"))]
pub fn from_flags(key: &str, flags: u32) -> String {
    named(key, flags).join("+")
}

/// A shortcut written with the Mac's glyphs ("⇧⌘O", "⌘↩", "⇧⌘" for modifiers alone) as the platform writes it.
pub fn from_mac(text: &str) -> String {
    if cfg!(target_os = "macos") { text.to_owned() } else { names_of_mac(text).join("+") }
}

/// A tooltip's key caps, given as the Mac's (["⇧", "⌘", "C"]), as the platform shows them (["Ctrl", "Shift", "C"]).
pub fn caps_from_mac(caps: &[SharedString]) -> Vec<SharedString> {
    if cfg!(target_os = "macos") {
        return caps.to_vec();
    }
    names_of_mac(&caps.concat()).into_iter().map(SharedString::from).collect()
}

/// Windows' and Linux's parts: Ctrl, Alt, Shift, then the key by its name; an empty key leaves the modifiers alone.
fn named(key: &str, flags: u32) -> Vec<String> {
    let mut parts: Vec<String> = Vec::new();
    if flags & (COMMAND | CONTROL) != 0 {
        parts.push("Ctrl".into());
    }
    if flags & OPTION != 0 {
        parts.push("Alt".into());
    }
    if flags & SHIFT != 0 {
        parts.push("Shift".into());
    }
    let name = match key {
        "" => return parts,
        "\r" | "\n" | "↩" | "⏎" => "Enter".to_owned(),
        "\t" | "⇥" => "Tab".to_owned(),
        "\u{1b}" | "⎋" => "Esc".to_owned(),
        " " | "␣" => "Space".to_owned(),
        "\u{8}" | "\u{7f}" | "⌫" => "Backspace".to_owned(),
        "\u{f728}" | "⌦" => "Delete".to_owned(),
        "\u{f700}" | "↑" => "Up".to_owned(),
        "\u{f701}" | "↓" => "Down".to_owned(),
        "\u{f702}" | "←" => "Left".to_owned(),
        "\u{f703}" | "→" => "Right".to_owned(),
        "\u{f729}" | "↖" => "Home".to_owned(),
        "\u{f72b}" | "↘" => "End".to_owned(),
        key => key.to_uppercase(),
    };
    parts.push(name);
    parts
}

/// The Windows and Linux parts of a shortcut written with the Mac's glyphs: the modifier glyphs in any order, the rest
/// the key.
fn names_of_mac(text: &str) -> Vec<String> {
    let mut flags = 0;
    let mut key = String::new();
    for character in text.chars() {
        match character {
            '⌘' => flags |= COMMAND,
            '⌃' => flags |= CONTROL,
            '⌥' => flags |= OPTION,
            '⇧' => flags |= SHIFT,
            other => key.push(other),
        }
    }
    named(&key, flags)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_shortcuts_as_the_platform_does() {
        let caps: Vec<SharedString> = ["⇧", "⌘", "C"].into_iter().map(SharedString::from).collect();
        if cfg!(target_os = "macos") {
            assert_eq!(from_mac("⇧⌘O"), "⇧⌘O");
            assert_eq!(from_mac("⌘↩"), "⌘↩");
            assert_eq!(caps_from_mac(&caps), caps);
        } else {
            assert_eq!(from_mac("⌘O"), "Ctrl+O");
            assert_eq!(from_mac("⇧⌘O"), "Ctrl+Shift+O");
            assert_eq!(from_mac("⌃⇧="), "Ctrl+Shift+=");
            assert_eq!(from_mac("⌘↩"), "Ctrl+Enter");
            assert_eq!(from_mac("⇧⌘"), "Ctrl+Shift");
            assert_eq!(caps_from_mac(&caps), ["Ctrl", "Shift", "C"].map(SharedString::from));
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn names_shortcuts_from_their_bits() {
        assert_eq!(from_flags("c", COMMAND | SHIFT), "Ctrl+Shift+C");
        assert_eq!(from_flags("\u{f701}", COMMAND | OPTION), "Ctrl+Alt+Down");
        assert_eq!(from_flags("\r", COMMAND), "Ctrl+Enter");
        assert_eq!(from_flags("n", COMMAND | CONTROL), "Ctrl+N");
    }

    #[test]
    fn names_the_macs_glyphs_in_any_order() {
        assert_eq!(names_of_mac("⌘⌃N"), ["Ctrl", "N"]);
        assert_eq!(names_of_mac("⌥⇧⌘↓"), ["Ctrl", "Alt", "Shift", "Down"]);
    }
}
