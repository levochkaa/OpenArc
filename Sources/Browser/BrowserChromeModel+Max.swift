// BrowserChromeModel+Max.swift

import Foundation

// MARK: - BrowserChromeModel + Max

extension BrowserChromeModel {
    /// Tab changes that come from a restore or another Mac, which Max leaves alone.
    var isMaxTabChangeExternal: Bool {
        isRestoringSession || isApplyingRemoteSync || isReconcilingRemoteProjection
    }

    /// The title of the page on screen, as context for a download's name.
    var selectedPageTitle: String? {
        guard let selectedTabID else { return nil }
        return tabs.first { $0.id == selectedTabID }?.pageTitle
    }

    /// The address of the page on screen.
    var selectedPageURL: URL? {
        guard let selectedTabID else { return nil }
        return tabs.first { $0.id == selectedTabID }?.pageURL
    }

    /// Tidy Tabs for the shown Space, from the command bar or the keyboard.
    @discardableResult func tidySelectedSpaceTabs() -> Bool {
        guard let selectedSpaceID, maxFeatures.canTidyTabs(inSpaceID: selectedSpaceID) else { return false }
        maxFeatures.tidyTabs(inSpaceID: selectedSpaceID)
        return true
    }

    /// Tidy Tab Titles: the short title, as a rename the person can undo.
    func applyTidyTitle(_ title: String, toTabID tabID: String) {
        setUserTitleOverride(title, forTabID: tabID)
    }
}
