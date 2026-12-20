// BrowserStrings+CommandActions.swift

import Foundation

/// The command bar's actions on things by name; `%@` is the thing's name.
extension BrowserStrings {
    static var whatsNewMenu: String { BrowserAppLanguage.localized(
        "browser.menu.whats_new",
        comment: "Help menu item and command: open the release notes page in a new tab.",
    ) }
}
