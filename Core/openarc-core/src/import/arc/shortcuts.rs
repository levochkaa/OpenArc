//! Arc's own keyboard shortcuts, from `StorableKeyBindings.json`: the keys the person set or cleared for its
//! commands, each named by an action identifier. Those with an OpenArc command come over as that command's
//! shortcut; the rest are listed by name.

use serde_json::Value;

use crate::import::foundation::{self as f};
use crate::shortcuts::{CoreCommandShortcut, CoreShortcut};

/// The browser's action identifiers and the OpenArc commands (`BrowserCommandID`) that do the same.
pub const COMMANDS: &[(&str, &str)] = &[
    ("addSplitView", "addSplitView"),
    ("addressBar", "openLocation"),
    ("archiveTab", "archiveTab"),
    ("captureFullPage", "captureFullPage"),
    ("capturePage", "captureArea"),
    ("capturePrettyScreenshot", "capturePortrait"),
    ("clearArchive", "clearArchive"),
    ("clearCookies", "clearCookiesAndRefresh"),
    ("clearExplore", "clearTemporaryTabs"),
    ("clearUnpinnedTabs", "clearTemporaryTabs"),
    ("collapseAllFolders", "collapseAllFolders"),
    ("copyCurrentURL", "copyLink"),
    ("copyCurrentURLAsQuote", "copyLinkAsQuote"),
    ("copyCurrentURLMarkdown", "copyLinkAsMarkdown"),
    ("copyCurrentURLAsMarkdown", "copyLinkAsMarkdown"),
    ("cycleTabBackward", "selectPreviousTabAlternate"),
    ("cycleTabForward", "selectNextTabAlternate"),
    ("developerTools", "developerTools"),
    ("duplicate", "duplicateTab"),
    ("editBoost", "editBoost"),
    ("expandAllFolders", "expandAllFolders"),
    ("find", "findInPage"),
    ("findAndReplace", "findAndReplace"),
    ("findNext", "findNext"),
    ("findPrevious", "findPrevious"),
    ("focusNextSpace", "selectNextSpace"),
    ("focusPreviousSpace", "selectPreviousSpace"),
    ("focusSidebar", "revealCurrentTab"),
    ("forceReloadPage", "forceReload"),
    ("goBack", "goBack"),
    ("goForward", "goForward"),
    ("gptMessage", "newChat"),
    ("inspectElements", "inspectElements"),
    ("javaScriptConsole", "javaScriptConsole"),
    ("jumpToSelection", "jumpToSelection"),
    ("networkInspector", "networkInspector"),
    ("newBlankWindow", "blankWindow"),
    ("newEasel", "newEasel"),
    ("newFolder", "newFolder"),
    ("newIncognitoWindow", "newIncognitoWindow"),
    ("newNote", "newNote"),
    ("newNoteInSplitView", "newNoteInSplitView"),
    ("newSpace", "newSpace"),
    ("newTab", "newTab"),
    ("newWindow", "newWindow"),
    ("openSpaceManager", "manageSpaces"),
    ("pinTab", "togglePinTab"),
    ("printPage", "printPage"),
    ("reloadPage", "reload"),
    ("removeSplitView", "closeSplitPane"),
    ("rename", "renameTab"),
    ("reopenLastClosedTab", "restoreLastClosedTab"),
    ("resetSpace", "resetSpaceTabs"),
    ("resetTab", "resetTabToPinnedURL"),
    ("resetZoom", "resetZoom"),
    ("revealTabInSidebar", "revealCurrentTab"),
    ("savePageAs", "savePage"),
    ("selectNextTab", "selectNextTab"),
    ("selectPreviousTab", "selectPreviousTab"),
    ("separateTabFromSplitView", "separateTabFromSplit"),
    ("share", "shareTab"),
    ("showLittleArc", "newLittleWindow"),
    ("showSidebar", "toggleSidebar"),
    ("stopLoading", "stopLoading"),
    ("toggleDeveloperMode", "toggleDeveloperMode"),
    ("toggleToolbar", "toggleSiteToolbar"),
    ("viewArchive", "viewArchive"),
    ("viewDownloads", "viewDownloads"),
    ("viewHistory", "openHistory"),
    ("viewLibrary", "viewLibrary"),
    ("viewPreferences", "openSettings"),
    ("viewSource", "viewSource"),
    ("zoomIn", "zoomIn"),
    ("zoomOut", "zoomOut"),
];

/// Shortcuts read from the browser: those OpenArc has a command for, and the names of the rest.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreImportedShortcuts {
    /// A cleared shortcut has an empty key.
    pub shortcuts: Vec<CoreCommandShortcut>,
    /// The commands OpenArc has no equivalent for, by the names the browser gave them.
    pub unmapped: Vec<String>,
}

/// The overrides of a `StorableKeyBindings.json`.
pub fn read(data: &[u8]) -> Option<CoreImportedShortcuts> {
    let root = f::parse_json(data)?;
    let mut imported = CoreImportedShortcuts::default();
    for binding in f::list(root.get("userOverrides")).iter().filter_map(Value::as_object) {
        let action = f::object(binding.get("action"));
        let Some(identifier) = action.and_then(|action| f::string(action.get("identifier"))).and_then(f::trimmed)
        else {
            continue;
        };
        let Some(shortcut) = shortcut(binding.get("state")) else { continue };
        match COMMANDS.iter().find(|(arc, _)| *arc == identifier) {
            Some((_, command)) => {
                // Two of the browser's actions can share a command; the first one keeps it.
                if !imported.shortcuts.iter().any(|known| known.command == *command) {
                    imported.shortcuts.push(CoreCommandShortcut { command: (*command).to_owned(), shortcut });
                }
            }
            None => {
                let name = action.and_then(|action| f::string(action.get("name"))).and_then(f::trimmed);
                let name = name.unwrap_or(identifier);
                if !imported.unmapped.contains(&name) {
                    imported.unmapped.push(name);
                }
            }
        }
    }
    Some(imported)
}

/// `{"valid": {"_0": shortcut}}`, `{"conflict": {"shortcut": shortcut, …}}` or `{"unset": {}}`; an unset one is
/// an empty key.
fn shortcut(state: Option<&Value>) -> Option<CoreShortcut> {
    let state = f::object(state)?;
    if state.contains_key("unset") {
        return Some(CoreShortcut { key_equivalent: String::new(), modifiers: 0 });
    }
    let valid = f::object(state.get("valid")).and_then(|valid| f::object(valid.get("_0")));
    let conflict = f::object(state.get("conflict")).and_then(|conflict| f::object(conflict.get("shortcut")));
    let shortcut = valid.or(conflict)?;
    let key_equivalent = f::string(shortcut.get("keyEquivalent"))?.to_owned();
    if key_equivalent.is_empty() {
        return None;
    }
    let flags = shortcut.get("deviceIndependentModifierFlags");
    let modifiers = f::int(flags).or_else(|| f::int(f::object(flags).and_then(|flags| flags.get("rawValue"))))?;
    Some(CoreShortcut { key_equivalent, modifiers: u64::try_from(modifiers).ok()? & 0xFFFF_0000 })
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::*;

    fn binding(identifier: &str, name: &str, state: Value) -> Value {
        json!({"action": {"identifier": identifier, "name": name}, "state": state, "source": "userDefined",
               "priority": "low"})
    }

    #[test]
    fn known_commands_take_their_keys_and_the_rest_are_named() {
        let file = json!({"version": 1, "userOverrides": [
            binding("newTab", "New Tab…", json!({"valid": {"_0": {"keyEquivalent": "k", "deviceIndependentModifierFlags": 1_048_576}}})),
            binding("archiveTab", "Archive Tab", json!({"unset": {}})),
            binding("focusSidebar", "Reveal Current Tab", json!({"conflict": {"shortcut": {"keyEquivalent": "r", "deviceIndependentModifierFlags": {"rawValue": 1_179_648}}, "conflictingActions": []}})),
            binding("revealTabInSidebar", "Reveal Tab in Sidebar", json!({"valid": {"_0": {"keyEquivalent": "y", "deviceIndependentModifierFlags": 1_048_576}}})),
            binding("joinLiveMeeting", "Join Meeting", json!({"valid": {"_0": {"keyEquivalent": "j", "deviceIndependentModifierFlags": 1_310_720}}})),
            binding("cast", "", json!({"unset": {}})),
        ]});
        let imported = read(file.to_string().as_bytes()).expect("shortcuts");
        let command = |command: &str, key: &str, modifiers: u64| CoreCommandShortcut {
            command: command.to_owned(),
            shortcut: CoreShortcut { key_equivalent: key.to_owned(), modifiers },
        };
        assert_eq!(
            imported.shortcuts,
            vec![
                command("newTab", "k", 1_048_576),
                command("archiveTab", "", 0),
                command("revealCurrentTab", "r", 1_179_648)
            ]
        );
        assert_eq!(imported.unmapped, vec!["Join Meeting", "cast"]);
    }

    #[test]
    fn every_command_named_is_one_of_openarcs() {
        let catalog = include_str!("../../../../../Desktop/openarc-shell/src/ui/settings/shortcut_catalog.rs");
        for (_, command) in COMMANDS {
            assert!(catalog.contains(&format!("(\"{command}\", ")), "{command} is not a command");
        }
    }
}
