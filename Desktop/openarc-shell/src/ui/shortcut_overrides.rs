//! The shortcuts the person recorded in Settings ▸ Shortcuts, applied to the shell's keys as the Mac app's
//! `BrowserShortcutStore` applies them to its menus: a command given another shortcut leaves its default keys and
//! takes the new ones, a command whose shortcut was removed takes none. The overrides are the ones both interfaces
//! store (`browser.settings.shortcutOverrides`); a command the shell does not do yet keeps no keys here.

use gpui::{Action, App, KeyBinding, NoAction};
use openarc_core::shortcuts::CoreShortcut;

use super::{settings, small_window, window};

const COMMAND: u64 = 1 << 20;
const SHIFT: u64 = 1 << 17;
const OPTION: u64 = 1 << 19;
const CONTROL: u64 = 1 << 18;

/// The shell's action for a command of `BrowserCommandID`, where it does that command.
pub(crate) fn action(command: &str) -> Option<Box<dyn Action>> {
    use window::*;
    if let Some(action) = FocusSplitPane::for_command(command) {
        return Some(Box::new(action));
    }
    Some(match command {
        "reportIssue" => Box::new(menu_commands::ReportIssue),
        "supportOpenArc" => Box::new(menu_commands::SupportOpenArc),
        "toggleStayOnTop" => Box::new(menu_commands::ToggleStayOnTop),
        "restoreData" => Box::new(menu_commands::RestoreData),
        "openSettings" => Box::new(settings::OpenSettings),
        "newTab" => Box::new(NewTab),
        "openLocation" => Box::new(OpenLocation),
        "stopLoading" => Box::new(StopLoading),
        "exit" => Box::new(Exit),
        "manageSpaces" => Box::new(ManageSpaces),
        "blankWindow" => Box::new(windows::NewBlankWindow),
        "viewMedia" => Box::new(ViewMedia),
        "editBoost" => Box::new(EditBoost),
        "viewBoosts" => Box::new(ViewBoosts),
        "newEasel" => Box::new(NewEasel),
        "viewEasels" => Box::new(ViewEasels),
        "newNote" => Box::new(NewNote),
        "newNoteInSplitView" => Box::new(NewNoteInSplitView),
        "editSpaceTheme" => Box::new(EditSpaceTheme),
        "newWindow" => Box::new(windows::NewWindow),
        "newIncognitoWindow" => Box::new(windows::NewIncognitoWindow),
        "newLittleWindow" => Box::new(small_window::NewSmallWindow),
        "copyLink" => Box::new(CopyUrl),
        "copyLinkAsMarkdown" => Box::new(CopyUrlAsMarkdown),
        "describeBoost" => Box::new(DescribeBoost),
        "watchPage" => Box::new(WatchPage),
        "highlightSelection" => Box::new(HighlightSelection),
        "backToSearchResults" => Box::new(BackToSearchResults),
        "toggleSiteDarkMode" => Box::new(ToggleSiteDarkMode),
        "toggleVideoViewer" => Box::new(ToggleVideoViewer),
        "hideDistractingItems" => Box::new(HideDistractingItems),
        "summarizePage" => Box::new(SummarizePage),
        "toggleReader" => Box::new(ToggleReader),
        "findInPage" => Box::new(FindInPage),
        "clearTemporaryTabs" => Box::new(ClearToday),
        "tidyTodayTabs" => Box::new(window::TidyTodayTabs),
        "togglePinTab" => Box::new(menu_commands::TogglePinTab),
        "duplicateTab" => Box::new(DuplicateTab),
        "pasteURLAsNewTab" => Box::new(menu_commands::PasteUrlAsNewTab),
        "renameTab" => Box::new(RenameTab),
        "revealCurrentTab" => Box::new(RevealCurrentTab),
        "resetTabToPinnedURL" => Box::new(ResetTab),
        "collapseAllFolders" => Box::new(CollapseAllFolders),
        "expandAllFolders" => Box::new(ExpandAllFolders),
        "newFolder" => Box::new(NewFolder),
        "newSpace" => Box::new(NewSpace),
        "captureArea" => Box::new(CaptureArea),
        "capturePortrait" => Box::new(crate::ui::window::CaptureInPortraitMode),
        "viewDownloads" => Box::new(ViewDownloads),
        "viewLibrary" => Box::new(ViewLibrary),
        "selectNextTab" | "selectNextTabAlternate" => Box::new(NextTab),
        "selectPreviousTab" | "selectPreviousTabAlternate" => Box::new(PreviousTab),
        "selectNextSpace" => Box::new(NextSpace),
        "selectPreviousSpace" => Box::new(PreviousSpace),
        "openExtensions" => Box::new(OpenExtensions),
        "goBack" => Box::new(GoBack),
        "goForward" => Box::new(GoForward),
        "reload" => Box::new(Reload),
        "addSplitView" => Box::new(AddSplitView),
        "closeSplitPane" => Box::new(CloseSplitPane),
        "separateTabFromSplit" => Box::new(SeparateFromSplit),
        "separateSplitView" => Box::new(SeparateSplit),
        "toggleSplitOrientation" => Box::new(ToggleSplitOrientation),
        "expandCurrentSplit" => Box::new(ExpandCurrentSplit),
        "toggleSidebar" => Box::new(ToggleSidebar),
        "toggleSidebarRail" => Box::new(super::window::sidebar_width::ToggleSidebarRail),
        "toggleSidebarPosition" => Box::new(super::app_menu::ToggleSidebarPosition),
        "setAsDefaultBrowser" => Box::new(menu_commands::SetAsDefaultBrowser),
        "restoreLastClosedTab" => Box::new(menu_commands::RestoreLastClosedTab),
        "developerTools" => Box::new(menu_commands::ShowDeveloperTools),
        "shareTab" => Box::new(menu_commands::ShareTab),
        "networkInspector" => Box::new(menu_commands::ShowNetworkInspector),
        "toggleDeveloperMode" => Box::new(menu_commands::ToggleDeveloperMode),
        "exportNotes" => Box::new(menu_commands::ExportNotes),
        "whatsNew" => Box::new(menu_commands::WhatsNew),
        "importNotes" => Box::new(menu_commands::ImportNotes),
        "togglePictureInPicture" => Box::new(menu_commands::TogglePictureInPicture),
        "joinMeeting" => Box::new(JoinMeeting),
        "javaScriptConsole" => Box::new(menu_commands::ShowJavaScriptConsole),
        "inspectElements" => Box::new(menu_commands::InspectElements),
        "viewSource" => Box::new(menu_commands::ViewSource),
        "openHistory" => Box::new(menu_commands::ViewHistory),
        "toggleBookmark" => Box::new(ToggleBookmark),
        "viewArchive" => Box::new(menu_commands::ViewArchive),
        "clearArchive" => Box::new(menu_commands::ClearArchive),
        "savePage" => Box::new(menu_commands::SavePageAs),
        "printPage" => Box::new(menu_commands::PrintPage),
        "copyLinkAsQuote" => Box::new(menu_commands::CopyUrlAsQuote),
        "findNext" => Box::new(menu_commands::FindNext),
        "findPrevious" => Box::new(menu_commands::FindPrevious),
        "jumpToSelection" => Box::new(menu_commands::JumpToSelection),
        "resetSpaceTabs" => Box::new(menu_commands::ResetSpaceTabs),
        "captureFullPage" => Box::new(menu_commands::CaptureFullPage),
        "forceReload" => Box::new(menu_commands::ForceReload),
        "clearCacheAndRefresh" => Box::new(menu_commands::ClearCacheAndRefresh),
        "clearCookiesAndRefresh" => Box::new(menu_commands::ClearCookiesAndRefresh),
        "toggleBookmarksBar" => Box::new(ToggleBookmarksBar),
        "toggleSiteToolbar" => Box::new(ToggleSiteToolbar),
        "customizeToolbar" => Box::new(CustomizeToolbar),
        "zoomIn" => Box::new(super::zoom::ZoomIn),
        "zoomOut" => Box::new(super::zoom::ZoomOut),
        "resetZoom" => Box::new(super::zoom::ZoomToActualSize),
        "goToLastSidebarItem" => Box::new(GoToSidebarItem(None)),
        "archiveTab" => Box::new(CloseTab),
        "translatePage" => Box::new(TranslatePage),
        "muteAllTabs" => Box::new(MuteAllTabs),
        "unmuteAllTabs" => Box::new(UnmuteAllTabs),
        "showMobileTabs" => Box::new(ShowMobileTabs),
        "addTopSplit" => Box::new(AddTopSplit),
        "addBottomSplit" => Box::new(AddBottomSplit),
        "addLeftSplit" => Box::new(AddLeftSplit),
        "addRightSplit" => Box::new(AddRightSplit),
        "newChat" => Box::new(super::chat::NewChat),
        "toggleChat" => Box::new(super::chat::ToggleChat),
        command => {
            let index =
                command.strip_prefix("goToSidebarItem")?.parse::<usize>().ok().filter(|n| (1..=8).contains(n))?;
            Box::new(GoToSidebarItem(Some(index - 1)))
        }
    })
}

/// A key equivalent with `NSEvent.ModifierFlags` bits as GPUI's keystroke, such as `cmd-shift-t`; none for a
/// shortcut without a key or one GPUI cannot name.
pub(crate) fn keystroke(shortcut: &CoreShortcut) -> Option<String> {
    let key = match shortcut.key_equivalent.as_str() {
        "" => return None,
        "\u{f700}" => "up".to_owned(),
        "\u{f701}" => "down".to_owned(),
        "\u{f702}" => "left".to_owned(),
        "\u{f703}" => "right".to_owned(),
        " " => "space".to_owned(),
        "\r" => "enter".to_owned(),
        "\t" => "tab".to_owned(),
        "\u{1b}" => "escape".to_owned(),
        "\u{f729}" => "home".to_owned(),
        "\u{f72b}" => "end".to_owned(),
        "\u{f72c}" => "pageup".to_owned(),
        "\u{f72d}" => "pagedown".to_owned(),
        key if key.chars().count() == 1 && key.is_ascii() => key.to_lowercase(),
        key => format!("f{}", super::shortcut_text::function_key(key)?),
    };
    let mut parts = Vec::new();
    for (bit, name) in [(CONTROL, "ctrl"), (OPTION, "alt"), (SHIFT, "shift"), (COMMAND, super::primary_modifier())] {
        if shortcut.modifiers & bit != 0 {
            parts.push(name);
        }
    }
    parts.push(&key);
    Some(parts.join("-"))
}

/// What the overrides change: each overridden command's default keys turned off, then its own keys.
pub(crate) fn bindings(cx: &App) -> Vec<KeyBinding> {
    let mut disabled = Vec::new();
    let mut added = Vec::new();
    for (command, default, shortcut) in settings::shortcuts::overridden() {
        let Some(action) = action(&command) else { continue };
        // Exit's default Escape is no key binding but the window's own watch (`window/exit.rs`): the elements that
        // take Escape keep it.
        if command == "exit" && shortcut.key_equivalent == "\u{1b}" && shortcut.modifiers == 0 {
            continue;
        }
        if let Some(keys) = keystroke(&default).filter(|_| command != "exit") {
            disabled.push(KeyBinding::new(super::keys(keys), NoAction, None));
        }
        if let Some(keys) = keystroke(&shortcut) {
            added.push(KeyBinding::load(&keys, action, None, false, None, cx));
        }
    }
    // A Space can take the previous shortcut of a command the user moved, so bind it after NoAction too.
    for (id, shortcut) in settings::shortcuts::space_shortcuts() {
        if let Some(keys) = keystroke(&shortcut) {
            added.push(KeyBinding::load(&keys, Box::new(window::SelectSpace(id)), None, false, None, cx));
        }
    }
    // A key another override takes from its command reaches the new one: the new bindings come after.
    disabled.into_iter().chain(added.into_iter().filter_map(Result::ok)).collect()
}

/// Binds the keys again after the overrides changed, and lists the new keys in the menus.
pub(crate) fn apply(cx: &mut App) {
    cx.defer(|cx| {
        cx.clear_key_bindings();
        super::bind_keys(cx);
        if let Some(keys) = cx.try_global::<super::page_shortcuts::PageShortcuts>()
            && let Some((engine, _)) = window::windows::engine(cx)
        {
            keys.install(engine.as_ref());
        }
        super::app_menu::refresh(cx);
    });
}

#[cfg(test)]
mod tests {
    use super::*;

    fn shortcut(key: &str, modifiers: u64) -> CoreShortcut {
        CoreShortcut { key_equivalent: key.to_owned(), modifiers }
    }

    #[test]
    fn keystrokes_name_modifiers_and_special_keys() {
        let primary = crate::ui::primary_modifier();
        assert_eq!(keystroke(&shortcut("t", COMMAND)), Some(format!("{primary}-t")));
        assert_eq!(keystroke(&shortcut("T", COMMAND | SHIFT)), Some(format!("shift-{primary}-t")));
        assert_eq!(keystroke(&shortcut("\u{f703}", COMMAND | OPTION)), Some(format!("alt-{primary}-right")));
        assert_eq!(keystroke(&shortcut(" ", CONTROL)), Some("ctrl-space".to_owned()));
        assert_eq!(keystroke(&shortcut("\u{1b}", COMMAND | SHIFT)), Some(format!("shift-{primary}-escape")));
        assert_eq!(keystroke(&shortcut("\u{f708}", 0)), Some("f5".to_owned()));
        assert_eq!(keystroke(&shortcut("\u{f72d}", COMMAND)), Some(format!("{primary}-pagedown")));
        assert_eq!(keystroke(&shortcut("\u{1b}", 0)), Some("escape".to_owned()));
        assert_eq!(keystroke(&shortcut("", 0)), None);
        assert_eq!(keystroke(&shortcut("é", COMMAND)), None);
    }

    #[test]
    fn every_enabled_command_has_a_handler() {
        for &(id, ..) in super::settings::shortcut_catalog::COMMANDS {
            // The reserved Find and Replace entry has always been disabled.
            assert_eq!(action(id).is_some(), id != "findAndReplace", "{id}");
        }
    }

    #[test]
    fn commands_the_shell_does_have_actions() {
        for command in ["newTab", "toggleSidebar", "toggleSidebarPosition", "selectNextTabAlternate", "openSettings"] {
            assert!(action(command).is_some(), "{command}");
        }
        assert!(action("printPage").is_some());
        assert!(action("translatePage").is_some());
        assert!(action("copyLinkToHighlight").is_none());
    }

    #[test]
    fn join_meeting_has_the_key_listed_in_settings() {
        let (_, _, _, key, modifiers) =
            settings::shortcut_catalog::COMMANDS.iter().copied().find(|entry| entry.0 == "joinMeeting").unwrap();
        let shortcut = settings::shortcuts::command_default("joinMeeting", key, modifiers);
        let expected = if cfg!(target_os = "macos") { "ctrl-cmd-j" } else { "ctrl-alt-j" };
        let stroke = gpui::Keystroke::parse(expected).unwrap();
        let keys = keystroke(&shortcut).unwrap();
        assert_eq!(gpui::Keystroke::parse(super::super::keys(keys)).unwrap(), stroke);
        assert!(action("joinMeeting").unwrap().as_any().is::<window::JoinMeeting>());
    }
}
