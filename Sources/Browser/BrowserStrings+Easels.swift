// BrowserStrings+Easels.swift

import Foundation

// MARK: - BrowserStrings + Easels

extension BrowserStrings {
    static var menuNewEasel: String { BrowserAppLanguage.localized(
        "browser.menu.new_easel",
        comment: "Command and menu: create an Easel, a drawing canvas pinned in the sidebar.",
    ) }

    static var menuViewEasels: String { BrowserAppLanguage.localized(
        "browser.menu.view_easels",
        comment: "Command and menu: open the Library's Easels.",
    ) }
}
