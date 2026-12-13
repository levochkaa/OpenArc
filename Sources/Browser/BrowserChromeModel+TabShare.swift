// BrowserChromeModel+TabShare.swift

import Foundation

// MARK: - BrowserChromeModel + tab share

/// While a page shares a tab through getDisplayMedia (a call sharing a tab), the window's other tabs offer Share This
/// Tab Instead on their sidebar rows, which shares that tab in its place without asking the page again.
extension BrowserChromeModel {
    private var onlySharingTab: Tab? {
        let owners = tabs.filter { tabSharesByCapturerID[$0.id] != nil }
        // A row cannot name the recipient when two calls are sharing.
        return owners.count == 1 ? owners.first : nil
    }

    var shareTabInsteadTabIDs: Set<String> {
        guard !tabSharesByCapturerID.isEmpty, let owner = onlySharingTab else { return [] }
        let profile = owner.placement == .app
            ? profileDirectories?.windowProfile
            : profileDirectory(forSpaceID: owner.spaceID)
        return Set(tabs.filter { tab in
            tab.placement != .app && profileDirectory(forSpaceID: tab.spaceID) == profile
                && canShareTabInEngine(tab) && coreOffersShareTabInstead(
                    candidateUrl: tab.urlString,
                    candidateIsShared: tabSharesByCapturerID[owner.id] == tab.id,
                    candidateIsCapturer: owner.id == tab.id,
                )
        }
        .map(\.id))
    }

    func handleTabShareChange(capturerTabID: String, sharedTabID: String?) {
        if let sharedTabID {
            tabSharesByCapturerID[capturerTabID] = sharedTabID
        } else {
            tabSharesByCapturerID.removeValue(forKey: capturerTabID)
        }
    }

    /// Share This Tab Instead on a row: the tab is shared in place of the one shared now.
    func shareTabInstead(tabID: String) {
        guard shareTabInsteadTabIDs.contains(tabID), let capturer = onlySharingTab else { return }
        shareTabInEngine(withID: tabID, insteadForTabWithID: capturer.id)
    }
}
