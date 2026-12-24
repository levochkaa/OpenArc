//! Shortcuts as the platform writes them. The Mac keeps AppKit's glyphs (⌃⌥⇧⌘ then the key: "⇧⌘O"); Windows and
//! Linux name the modifiers before the key, joined with "+" ("Ctrl+Shift+O"), as their apps write them. The Mac's ⌘
//! and ⌃ are both Ctrl there: the shell binds ⌘'s shortcuts to Ctrl and keeps ⌃'s on Ctrl.

use gpui::SharedString;
use openarc_native::modifiers::{COMMAND, CONTROL, OPTION, SHIFT};

/// A shortcut from its key equivalent (as AppKit's menus take it) and `openarc_native::modifiers` bits, for the menus
/// the shell draws itself: Windows' and Linux's, and on the Mac those an agent opens.
pub fn from_flags(key: &str, flags: u32) -> String {
    if cfg!(target_os = "macos") { mac_glyphs(key, flags) } else { own_shortcut(key, flags).join("+") }
}

/// The shortcut as AppKit's menus write it.
fn mac_glyphs(key: &str, flags: u32) -> String {
    const GLYPHS: [(u32, char); 4] = [(CONTROL, '⌃'), (OPTION, '⌥'), (SHIFT, '⇧'), (COMMAND, '⌘')];
    if key.is_empty() {
        return String::new();
    }
    let mut text: String = GLYPHS.iter().filter(|(bit, _)| flags & bit != 0).map(|(_, glyph)| glyph).collect();
    match key {
        "\r" | "\n" => text.push('↩'),
        "\t" => text.push('⇥'),
        "\u{1b}" => text.push('⎋'),
        " " => text.push('␣'),
        "\u{8}" | "\u{7f}" => text.push('⌫'),
        "\u{f728}" => text.push('⌦'),
        "\u{f700}" => text.push('↑'),
        "\u{f701}" => text.push('↓'),
        "\u{f702}" => text.push('←'),
        "\u{f703}" => text.push('→'),
        "\u{f729}" => text.push('↖'),
        "\u{f72b}" => text.push('↘'),
        "\u{f72c}" => text.push('⇞'),
        "\u{f72d}" => text.push('⇟'),
        other => match other.chars().next().map(u32::from) {
            Some(code @ 0xf704..=0xf70f) => text.push_str(&format!("F{}", code - 0xf703)),
            _ => text.push_str(&other.to_uppercase()),
        },
    }
    text
}

/// One that is the platform's already.
pub fn from_own_flags(key: &str, flags: u32) -> String {
    if cfg!(target_os = "macos") { mac_glyphs(key, flags) } else { named(key, flags).join("+") }
}

/// A shortcut written with the Mac's glyphs ("⇧⌘O", "⌘↩", "⇧⌘" for modifiers alone) as the platform writes it.
pub fn from_mac(text: &str) -> String {
    if cfg!(target_os = "macos") { text.to_owned() } else { names_of_mac(text).join("+") }
}

/// Settings already resolved this shortcut, including any user override. Do not translate it a second time.
pub(crate) fn resolved(text: &str) -> String {
    if cfg!(target_os = "macos") {
        return text.to_owned();
    }
    let (key, flags) = mac_parts(text);
    named(&key, flags).join("+")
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
        "\u{f72c}" | "⇞" => "PageUp".to_owned(),
        "\u{f72d}" | "⇟" => "PageDown".to_owned(),
        key if function_key(key).is_some() => format!("F{}", function_key(key).unwrap_or_default()),
        key => key.to_uppercase(),
    };
    parts.push(name);
    parts
}

/// F1 to F24's number, from AppKit's key equivalent (U+F704 is F1).
pub(crate) fn function_key(key: &str) -> Option<u32> {
    let mut chars = key.chars();
    let (Some(character), None) = (chars.next(), chars.next()) else { return None };
    (0xf704..=0xf71b).contains(&(character as u32)).then(|| character as u32 - 0xf704 + 1)
}

/// The Windows and Linux parts of a shortcut written with the Mac's glyphs: the modifier glyphs in any order, the rest
/// the key.
fn names_of_mac(text: &str) -> Vec<String> {
    let (key, flags) = mac_parts(text);
    own_shortcut(&key, flags)
}

fn mac_parts(text: &str) -> (String, u32) {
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
    (key, flags)
}

/// The parts of the shortcut a Mac shortcut stands for here: a command whose key is not the Mac's read with Ctrl
/// shows its own (⇧⌘J, Downloads, is Ctrl+J), and none for a command without one.
fn own_shortcut(key: &str, flags: u32) -> Vec<String> {
    const NS: [(u32, u64); 4] = [(COMMAND, 1 << 20), (SHIFT, 1 << 17), (OPTION, 1 << 19), (CONTROL, 1 << 18)];
    if key.is_empty() {
        return named(key, flags);
    }
    let ns = NS.iter().filter(|(bit, _)| flags & bit != 0).fold(0, |ns, (_, bit)| ns | bit);
    let own = super::standard_keys::for_mac_shortcut(key, ns);
    if own.key_equivalent.is_empty() {
        return Vec::new();
    }
    let flags = NS.iter().filter(|(_, bit)| own.modifiers & bit != 0).fold(0, |flags, (bit, _)| flags | bit);
    named(&own.key_equivalent, flags)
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
            // Add Split View's key here.
            assert_eq!(from_mac("⌃⇧="), "Alt+Shift+=");
            assert_eq!(from_mac("⇧⌘J"), "Ctrl+J");
            assert_eq!(from_mac("⌃⌘J"), "Ctrl+Alt+J");
            assert_eq!(from_mac("⌘S"), "Ctrl+S");
            assert_eq!(from_mac("⌘↩"), "Ctrl+Enter");
            assert_eq!(from_mac("⇧⌘"), "Ctrl+Shift");
            assert_eq!(caps_from_mac(&caps), ["Alt", "Shift", "C"].map(SharedString::from));
            assert_eq!(resolved("⌘S"), "Ctrl+S");
            assert_eq!(resolved("⇧⌘S"), "Ctrl+Shift+S");
            assert_eq!(resolved("⌘J"), "Ctrl+J");
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn names_shortcuts_from_their_bits() {
        assert_eq!(from_flags("c", COMMAND | SHIFT), "Alt+Shift+C");
        assert_eq!(from_flags("\u{f701}", COMMAND | OPTION), "Ctrl+Alt+Down");
        assert_eq!(from_flags("\r", COMMAND), "Ctrl+Enter");
        assert_eq!(from_flags("n", COMMAND | CONTROL), "");
        assert_eq!(from_flags("\u{f708}", SHIFT), "Shift+F5");
        assert_eq!(from_flags("\u{f72d}", COMMAND), "Ctrl+PageDown");
    }

    #[test]
    fn writes_bits_as_the_mac_does() {
        assert_eq!(mac_glyphs("c", COMMAND | SHIFT), "⇧⌘C");
        assert_eq!(mac_glyphs("\u{f701}", COMMAND | OPTION), "⌥⌘↓");
        assert_eq!(mac_glyphs("\u{f708}", CONTROL), "⌃F5");
        assert_eq!(mac_glyphs("", COMMAND), "");
    }

    #[test]
    fn names_the_macs_glyphs_in_any_order() {
        assert_eq!(names_of_mac("⌘⌃E"), ["Ctrl", "E"]);
        assert_eq!(names_of_mac("⌥⇧⌘↓"), ["Ctrl", "Alt", "Shift", "Down"]);
    }
}
