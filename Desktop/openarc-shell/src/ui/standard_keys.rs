//! Windows' and Linux's browser keys. There the shell reads the Mac's ⌘ as Ctrl, and a command takes the key people
//! know from other browsers where the Mac's key reads differently there (Ctrl+H for History, Ctrl+J for Downloads,
//! Ctrl+Shift+I for Developer Tools). The sidebar keeps the Mac's key, Ctrl+S, and Save Page As its Ctrl+Shift+S.
//! Many commands also answer to further standard keys (F5, Alt+Left, Ctrl+PageDown).
//!
//! Each key is kept from pages or left to them first, as other browsers do: the keys that open, close and switch
//! tabs and windows and the sidebar's never reach a page; the rest (Ctrl+P, F3, F12) go to the page, and the shell
//! acts only when the page leaves them alone, so a web app keeps its own Ctrl+P.

use gpui::{Action, KeyBinding, Keystroke};
use openarc_core::shortcuts::CoreShortcut;

use super::settings::shortcut_catalog::COMMANDS;

const COMMAND: u64 = 1 << 20;
const SHIFT: u64 = 1 << 17;
const OPTION: u64 = 1 << 19;
const CONTROL: u64 = 1 << 18;

/// AppKit's key equivalents for the keys below.
pub(crate) const F3: &str = "\u{f706}";
pub(crate) const F4: &str = "\u{f707}";
pub(crate) const F5: &str = "\u{f708}";
pub(crate) const F6: &str = "\u{f709}";
pub(crate) const F9: &str = "\u{f70c}";
pub(crate) const F11: &str = "\u{f70e}";
pub(crate) const F12: &str = "\u{f70f}";
pub(crate) const HOME: &str = "\u{f729}";
pub(crate) const PAGE_UP: &str = "\u{f72c}";
pub(crate) const PAGE_DOWN: &str = "\u{f72d}";
pub(crate) const ESCAPE: &str = "\u{1b}";

/// Whether a page sees a key before the shell.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Keep {
    /// The shell takes it; the page never sees it.
    Reserved,
    /// The page takes it first; the shell acts when the page leaves it alone.
    Unhandled,
    /// Only from a page that leaves it alone: Escape, which the shell's own views take for themselves.
    PageOnly,
}

/// The commands whose default key on Windows and Linux is not the Mac's read with Ctrl: a key equivalent as AppKit
/// writes it and `NSEvent.ModifierFlags` bits, with ⌘ as Ctrl (an empty key: none), and whether pages keep it.
const DEFAULTS: &[(&str, &str, u64, Keep)] = &[
    ("openHistory", "h", COMMAND, Keep::Unhandled),
    ("highlightSelection", "h", COMMAND | SHIFT, Keep::Unhandled),
    ("viewDownloads", "j", COMMAND, Keep::Unhandled),
    ("joinMeeting", "j", COMMAND | OPTION, Keep::Unhandled),
    ("jumpToSelection", "", 0, Keep::Unhandled),
    ("viewSource", "u", COMMAND, Keep::Unhandled),
    ("developerTools", "i", COMMAND | SHIFT, Keep::Unhandled),
    ("javaScriptConsole", "j", COMMAND | SHIFT, Keep::Unhandled),
    ("inspectElements", "c", COMMAND | SHIFT, Keep::Unhandled),
    ("copyLink", "c", OPTION | SHIFT, Keep::Reserved),
    ("copyLinkAsQuote", "", 0, Keep::Unhandled),
    ("toggleReader", F9, 0, Keep::Unhandled),
    ("addSplitView", "=", OPTION | SHIFT, Keep::Unhandled),
    ("closeSplitPane", "-", OPTION | SHIFT, Keep::Unhandled),
    // Their Mac keys read as Ctrl+Shift+N, Ctrl+Alt+N, Ctrl+N and Ctrl+D, which other commands have here.
    ("newNote", "", 0, Keep::Unhandled),
    ("newNoteInSplitView", "", 0, Keep::Unhandled),
    ("blankWindow", "", 0, Keep::Unhandled),
    ("toggleDeveloperMode", "", 0, Keep::Unhandled),
];

/// Commands that keep the Mac's key read with Ctrl, which the shell binds on Windows and Linux too (the Mac binds
/// them in its menus), and whether pages keep it.
const SAME_AS_MAC: &[(&str, Keep)] = &[
    ("restoreLastClosedTab", Keep::Reserved),
    ("newWindow", Keep::Reserved),
    ("newIncognitoWindow", Keep::Reserved),
    // Ctrl+Alt can be AltGr. Give page text input and the IME priority over the launcher.
    ("newLittleWindow", Keep::Unhandled),
    ("savePage", Keep::Unhandled),
    ("printPage", Keep::Unhandled),
    ("findNext", Keep::Unhandled),
    ("findPrevious", Keep::Unhandled),
    ("forceReload", Keep::Unhandled),
];

/// The further keys a command answers to on Windows and Linux; `None` for Enter Full Screen, outside the list of
/// commands. Settings ▸ Shortcuts shows them under the command's own.
const EXTRA: &[(Option<&str>, &str, u64, Keep)] = &[
    (Some("reload"), F5, 0, Keep::Reserved),
    (Some("forceReload"), F5, COMMAND, Keep::Unhandled),
    (Some("forceReload"), F5, SHIFT, Keep::Unhandled),
    (Some("developerTools"), F12, 0, Keep::Unhandled),
    (Some("findNext"), F3, 0, Keep::Unhandled),
    (Some("findPrevious"), F3, SHIFT, Keep::Unhandled),
    (Some("archiveTab"), F4, COMMAND, Keep::Reserved),
    (Some("selectNextTab"), PAGE_DOWN, COMMAND, Keep::Reserved),
    (Some("selectPreviousTab"), PAGE_UP, COMMAND, Keep::Reserved),
    (Some("goBack"), "\u{f702}", OPTION, Keep::Reserved),
    (Some("goForward"), "\u{f703}", OPTION, Keep::Reserved),
    (Some("openLocation"), "d", OPTION, Keep::Reserved),
    (Some("openLocation"), F6, 0, Keep::Reserved),
    (Some("newTab"), HOME, OPTION, Keep::Unhandled),
    (Some("zoomIn"), "=", COMMAND | SHIFT, Keep::Reserved),
    (Some("zoomOut"), "-", COMMAND | SHIFT, Keep::Reserved),
    (Some("stopLoading"), ESCAPE, 0, Keep::PageOnly),
    (None, F11, 0, Keep::Unhandled),
];

fn shortcut(key: &str, modifiers: u64) -> CoreShortcut {
    CoreShortcut { key_equivalent: key.to_owned(), modifiers }
}

/// Whether this build uses these keys: Windows and Linux.
pub(crate) fn applies() -> bool {
    !cfg!(target_os = "macos")
}

/// A command's default shortcut on this platform, from its Mac default (`key`, `modifiers`).
pub(crate) fn default_shortcut(command: &str, key: &str, modifiers: u64) -> CoreShortcut {
    // Ctrl+Shift+2 captures an area and Ctrl+Shift+[ / ] switch tabs. Keep the six pane keys together.
    if applies() && super::window::FocusSplitPane::for_command(command).is_some() {
        return shortcut(key, OPTION | SHIFT);
    }
    if applies()
        && let Some((_, key, modifiers, _)) = DEFAULTS.iter().find(|(name, ..)| *name == command)
    {
        return shortcut(key, *modifiers);
    }
    CoreShortcut { key_equivalent: key.to_owned(), modifiers }
}

/// The further keys `command` answers to here, after its own (none on the Mac).
pub(crate) fn extra_shortcuts(command: &str) -> Vec<CoreShortcut> {
    if !applies() {
        return Vec::new();
    }
    EXTRA
        .iter()
        .filter(|(name, ..)| *name == Some(command))
        .map(|(_, key, modifiers, _)| shortcut(key, *modifiers))
        .collect()
}

/// Enter Full Screen's key here: F11 on Windows and Linux.
pub(crate) fn full_screen_shortcut() -> Option<CoreShortcut> {
    applies().then(|| shortcut(F11, 0))
}

/// The shortcut a Mac shortcut stands for here: the command's own key where the Mac's key reads differently (⇧⌘J,
/// Downloads, is Ctrl+J), else the same. Takes and gives `NSEvent.ModifierFlags` bits.
pub(crate) fn for_mac_shortcut(key: &str, modifiers: u64) -> CoreShortcut {
    let same = CoreShortcut { key_equivalent: key.to_owned(), modifiers };
    if !applies() {
        return same;
    }
    let lower = key.to_lowercase();
    if lower == "f" && modifiers == COMMAND | CONTROL {
        return shortcut(F11, 0);
    }
    COMMANDS
        .iter()
        .find(|(command, _, _, mac_key, mac_modifiers)| {
            *mac_key == lower && *mac_modifiers == modifiers && DEFAULTS.iter().any(|(name, ..)| name == command)
        })
        .map(|(command, _, _, mac_key, mac_modifiers)| default_shortcut(command, mac_key, *mac_modifiers))
        .unwrap_or(same)
}

/// One of the keys below: the action, its keystroke, and how pages see it.
pub(crate) struct StandardKey {
    pub binding: KeyBinding,
    pub keep: Keep,
}

/// The keys of Windows' and Linux's commands above, as GPUI binds them: each command's own key where it differs
/// from the Mac's or the Mac binds it only in its menus, then its further keys; Ctrl++ (Ctrl+Shift+= on a US
/// keyboard) zooms in too. Commands the person gave another shortcut in Settings ▸ Shortcuts leave theirs out:
/// the overrides bind their keys.
pub(crate) fn bindings(overridden: &[String], cx: &gpui::App) -> Vec<StandardKey> {
    specs(overridden)
        .into_iter()
        .filter_map(|(keystroke, action, keep)| {
            let binding = KeyBinding::load(&keystroke, action, None, false, None, cx).ok()?;
            Some(StandardKey { binding, keep })
        })
        .collect()
}

/// Win32 reports a shifted digit or punctuation key as the character it produces (Alt+! for
/// Alt+Shift+1 on a US keyboard). Static GPUI bindings bypass the layout mapper. Resolve them
/// here, after copying the physical keys for native pages. Apply the same rule to NoAction so
/// reassigning a shortcut also removes its old shell binding.
pub(super) fn bind_shell_keys(cx: &mut gpui::App, mut bindings: Vec<KeyBinding>) {
    if cfg!(target_os = "windows") {
        for binding in &mut bindings {
            let [stroke] = binding.keystrokes() else { continue };
            if !shifted_symbol_shortcut(stroke.inner()) {
                continue;
            }
            let keys = stroke.inner().unparse(cx.platform_info().os);
            if let Ok(mapped) = KeyBinding::load(
                &keys,
                binding.action().boxed_clone(),
                binding.predicate(),
                false,
                binding.action_input(),
                cx,
            ) {
                *binding = mapped;
            }
        }
    }
    cx.bind_keys(bindings);
}

fn shifted_symbol_shortcut(key: &Keystroke) -> bool {
    let modifiers = key.modifiers;
    modifiers.shift
        && (modifiers.control || modifiers.alt)
        && matches!(key.key.as_bytes(), [key] if key.is_ascii_digit() || key.is_ascii_punctuation())
}

/// Native pages get Escape first. A reassigned command must also lose its fallback here.
fn page_escape(exit: bool, stop: bool) -> Option<Box<dyn Action>> {
    use super::window::{Exit, ExitOrStop, StopLoading};
    match (exit, stop) {
        (true, true) => Some(Box::new(ExitOrStop)),
        (true, false) => Some(Box::new(Exit)),
        (false, true) => Some(Box::new(StopLoading)),
        (false, false) => None,
    }
}

/// The keys [`bindings`] binds: each one's keystroke as GPUI writes it, its action and how pages see it.
fn specs(overridden: &[String]) -> Vec<(String, Box<dyn Action>, Keep)> {
    if !applies() {
        return Vec::new();
    }
    let mut keys = Vec::new();
    let add = |keys: &mut Vec<(String, Box<dyn Action>, Keep)>, shortcut: &CoreShortcut, action, keep| {
        if let Some(keystroke) = super::shortcut_overrides::keystroke(shortcut) {
            keys.push((keystroke, action, keep));
        }
    };
    let mac_default = |command: &str| {
        COMMANDS.iter().find(|(name, ..)| *name == command).map(|(_, _, _, key, modifiers)| (*key, *modifiers))
    };
    let kept = |command: &str| !overridden.iter().any(|name| name == command);
    for (command, _, _, keep) in DEFAULTS {
        let Some((key, modifiers)) = mac_default(command) else { continue };
        if let Some(action) = super::shortcut_overrides::action(command).filter(|_| kept(command)) {
            add(&mut keys, &default_shortcut(command, key, modifiers), action, *keep);
        }
    }
    for (command, keep) in SAME_AS_MAC {
        let Some((key, modifiers)) = mac_default(command) else { continue };
        if let Some(action) = super::shortcut_overrides::action(command).filter(|_| kept(command)) {
            add(&mut keys, &shortcut(key, modifiers), action, *keep);
        }
    }
    for (command, key, modifiers, keep) in EXTRA {
        let action: Box<dyn Action> = match command {
            Some("stopLoading") if *key == ESCAPE => {
                let Some(action) = page_escape(kept("exit"), kept("stopLoading")) else { continue };
                action
            }
            Some(command) => match super::shortcut_overrides::action(command).filter(|_| kept(command)) {
                Some(action) => action,
                None => continue,
            },
            None => Box::new(super::window::EnterFullScreen),
        };
        add(&mut keys, &shortcut(key, *modifiers), action, *keep);
    }
    if kept("zoomIn") {
        keys.push(("ctrl-+".to_owned(), Box::new(super::zoom::ZoomIn), Keep::Reserved));
    }
    keys
}

/// Whether the shell's other keys leave `binding` out here: one of the keys above takes its keystroke, or it is the
/// Mac's key of a command that has another here (Ctrl+Y, History's on the Mac, is Ctrl+H).
pub(crate) fn replaces(binding: &KeyBinding, keys: &[StandardKey]) -> bool {
    if !applies() || binding.predicate().is_some() {
        return false;
    }
    let [keystroke] = binding.keystrokes() else { return false };
    let keystroke = keystroke.inner();
    let taken = keys.iter().any(|key| match key.binding.keystrokes() {
        [own] => same_keystroke(own.inner(), keystroke),
        _ => false,
    });
    taken
        || DEFAULTS.iter().any(|(command, ..)| {
            let Some((_, _, _, key, modifiers)) = COMMANDS.iter().find(|(name, ..)| name == command) else {
                return false;
            };
            let mac = CoreShortcut { key_equivalent: (*key).to_owned(), modifiers: *modifiers };
            super::shortcut_overrides::action(command).is_some_and(|action| action.partial_eq(binding.action()))
                && super::shortcut_overrides::keystroke(&mac)
                    .and_then(|text| Keystroke::parse(super::keys(text)).ok())
                    .is_some_and(|mac| same_keystroke(&mac, keystroke))
        })
}

fn same_keystroke(left: &Keystroke, right: &Keystroke) -> bool {
    left.key == right.key && left.modifiers == right.modifiers
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn split_shortcuts_need_the_windows_layout_but_text_and_letters_do_not() {
        for key in
            ["alt-shift-1", "alt-shift-2", "alt-shift-3", "alt-shift-4", "alt-shift-[", "alt-shift-]", "ctrl-shift-2"]
        {
            assert!(shifted_symbol_shortcut(&Keystroke::parse(key).unwrap()), "{key}");
        }
        for key in ["shift-1", "shift-[", "alt-!", "ctrl-2", "ctrl-shift-t", "alt-shift-left"] {
            assert!(!shifted_symbol_shortcut(&Keystroke::parse(key).unwrap()), "{key}");
        }
    }

    #[test]
    fn unhandled_page_escape_respects_both_shortcut_overrides() {
        use super::super::window::{Exit, ExitOrStop, StopLoading};
        assert!(page_escape(true, true).unwrap().as_any().is::<ExitOrStop>());
        assert!(page_escape(true, false).unwrap().as_any().is::<Exit>());
        assert!(page_escape(false, true).unwrap().as_any().is::<StopLoading>());
        assert!(page_escape(false, false).is_none());
    }

    #[test]
    fn every_command_named_is_in_the_list() {
        let known = |command: &str| COMMANDS.iter().any(|(name, ..)| *name == command);
        for (command, ..) in DEFAULTS {
            assert!(known(command), "{command}");
            assert!(super::super::shortcut_overrides::action(command).is_some(), "{command}");
        }
        for (command, _) in SAME_AS_MAC {
            assert!(known(command), "{command}");
            assert!(super::super::shortcut_overrides::action(command).is_some(), "{command}");
        }
        for (command, ..) in EXTRA {
            assert!(command.is_none_or(known), "{command:?}");
        }
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn windows_and_linux_take_the_keys_other_browsers_give() {
        assert_eq!(default_shortcut("openHistory", "y", COMMAND), shortcut("h", COMMAND));
        assert_eq!(default_shortcut("viewDownloads", "j", COMMAND | SHIFT), shortcut("j", COMMAND));
        assert_eq!(default_shortcut("newTab", "t", COMMAND), shortcut("t", COMMAND));
        assert_eq!(for_mac_shortcut("J", COMMAND | SHIFT), shortcut("j", COMMAND));
        assert_eq!(for_mac_shortcut("J", COMMAND | CONTROL), shortcut("j", COMMAND | OPTION));
        // The sidebar and Save Page As keep the Mac's keys.
        assert_eq!(for_mac_shortcut("s", COMMAND), shortcut("s", COMMAND));
        assert_eq!(default_shortcut("toggleSidebar", "s", COMMAND), shortcut("s", COMMAND));
        assert_eq!(default_shortcut("savePage", "s", COMMAND | SHIFT), shortcut("s", COMMAND | SHIFT));
        assert_eq!(for_mac_shortcut("f", COMMAND | CONTROL), shortcut(F11, 0));
        assert_eq!(for_mac_shortcut("[", COMMAND), shortcut("[", COMMAND));
        assert_eq!(extra_shortcuts("reload"), vec![shortcut(F5, 0)]);
        assert_eq!(extra_shortcuts("archiveTab"), vec![shortcut(F4, COMMAND)]);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn little_window_from_a_page_yields_to_text_input_and_custom_shortcuts() {
        use super::super::small_window::NewSmallWindow;

        let key = Keystroke::parse("ctrl-alt-n").unwrap();
        let launcher = |overrides: &[String]| {
            specs(overrides)
                .into_iter()
                .find(|(text, ..)| same_keystroke(&Keystroke::parse(super::super::keys(text.clone())).unwrap(), &key))
        };
        let (_, action, keep) = launcher(&[]).unwrap();
        assert!(action.as_any().is::<NewSmallWindow>());
        assert_eq!(keep, Keep::Unhandled);
        assert!(launcher(&["newLittleWindow".to_owned()]).is_none());
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn no_two_commands_share_a_key() {
        let keys = specs(&[]);
        let parsed: Vec<Keystroke> =
            keys.iter().map(|(text, ..)| Keystroke::parse(super::super::keys(text.clone())).unwrap()).collect();
        for (index, keystroke) in parsed.iter().enumerate() {
            for other in &parsed[index + 1..] {
                assert!(!same_keystroke(other, keystroke), "{keystroke:?}");
            }
        }
        // Overridden commands leave their keys to the overrides.
        assert_eq!(specs(&["reload".to_owned()]).len(), keys.len() - 1);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn the_mac_keeps_its_keys() {
        assert!(specs(&[]).is_empty());
        assert_eq!(default_shortcut("openHistory", "y", COMMAND), shortcut("y", COMMAND));
        assert!(extra_shortcuts("reload").is_empty());
        assert_eq!(for_mac_shortcut("j", COMMAND | SHIFT), shortcut("j", COMMAND | SHIFT));
    }
}
