// BrowserStrings+CommandActions.swift

import Foundation

/// The command bar's actions on things by name; `%@` is the thing's name.
extension BrowserStrings {
    static var commandBarGoToSpace: String { BrowserAppLanguage.localized(
        "browser.command_bar.action.go_to_space",
        comment: "Command bar row that switches to the named Space; the Space's name shows in a chip after it.",
    ) }
    static var commandBarMoveToToday: String { BrowserAppLanguage.localized(
        "browser.command_bar.action.move_to_today",
        comment: "Command bar row that moves the shown tab to the temporary tabs (Today) of the named Space.",
    ) }
    static var commandBarMoveToPinned: String { BrowserAppLanguage.localized(
        "browser.command_bar.action.move_to_pinned",
        comment: "Command bar row that pins the shown tab in the named Space.",
    ) }
    static var commandBarPinToFolder: String { BrowserAppLanguage.localized(
        "browser.command_bar.action.pin_to_folder",
        comment: "Command bar row that pins the shown tab into the named folder.",
    ) }
    static var commandBarOpenFolder: String { BrowserAppLanguage.localized(
        "browser.command_bar.action.open_folder",
        comment: "Command bar row that opens the named folder in the sidebar.",
    ) }
    static var commandBarRunExtension: String { BrowserAppLanguage.localized(
        "browser.command_bar.action.run_extension",
        comment: "Command bar row that runs the named extension's toolbar action.",
    ) }
    static var commandBarUndo: String { BrowserAppLanguage.localized(
        "browser.command_bar.action.undo",
        comment: "Command bar row that undoes the named step.",
    ) }
    static var commandBarRedo: String { BrowserAppLanguage.localized(
        "browser.command_bar.action.redo",
        comment: "Command bar row that redoes the named step.",
    ) }
    static var commandBarOpenSettingsPane: String { BrowserAppLanguage.localized(
        "browser.command_bar.action.open_settings_pane",
        comment: "Command bar row that opens the named pane of Settings.",
    ) }

    /// The words the core puts the names in.
    static var commandBarNamedActionTitles: CoreNamedActionTitles {
        let core = { (format: String) in format.replacingOccurrences(of: "%@", with: "{}") }
        return CoreNamedActionTitles(
            goToSpace: core(commandBarGoToSpace),
            moveToToday: core(commandBarMoveToToday),
            moveToPinned: core(commandBarMoveToPinned),
            pinToFolder: core(commandBarPinToFolder),
            openFolder: core(commandBarOpenFolder),
            runExtension: core(commandBarRunExtension),
            undo: core(commandBarUndo),
            redo: core(commandBarRedo),
            openSettingsPane: core(commandBarOpenSettingsPane),
        )
    }

    static var whatsNewMenu: String { BrowserAppLanguage.localized(
        "browser.menu.whats_new",
        comment: "Help menu item and command: open the release notes page in a new tab.",
    ) }
}
