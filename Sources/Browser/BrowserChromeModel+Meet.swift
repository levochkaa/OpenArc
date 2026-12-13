// BrowserChromeModel+Meet.swift

import Foundation

// MARK: - BrowserChromeModel + Meet

extension BrowserChromeModel {
    /// A Meet link from another app opens in the current Space (`Core/openarc-core/src/meet.rs`): its tab of the same
    /// meeting is selected, else its Meet tab in no call loads the link, else the link opens as a new tab. False for
    /// other links and a window that cannot take a tab.
    @discardableResult func openMeetLinkInCurrentSpace(_ url: URL) -> Bool {
        guard canCreateTab, coreIsMeetLink(url: url.absoluteString) else { return false }
        let spaceTabs = supportsSpaces ? activeSpaceTabs.filter { $0.placement != .app } : tabs
        let described = spaceTabs.map {
            CoreMeetTab(
                url: $0.urlString,
                inCall: capturingTabIDs.contains($0.id) || tabSharesByCapturerID[$0.id] != nil,
            )
        }
        switch coreMeetLinkTarget(url: url.absoluteString, tabs: described) {
        case nil:
            return false
        case .select(let index):
            selectTab(id: spaceTabs[Int(index)].id)
        case .load(let index):
            let id = spaceTabs[Int(index)].id
            selectTab(id: id)
            // Selecting an unloaded tab gives it a fresh engine id.
            guard let selectedTabID,
                  tabs.first(where: { $0.id == selectedTabID })?.syncID == spaceTabs[Int(index)].syncID
            else { return false }
            navigateTab(id: selectedTabID, toURLString: url.absoluteString)
        case .newTab:
            openURLInNewTab(url)
        }
        return true
    }
}
