// BrowserChromeModel+SidebarItems.swift

import AppKit

// MARK: - Sidebar items

/// Keyboard navigation over the sidebar: Go to Sidebar Item 1–8, Go to
/// last Sidebar Item and Next/Previous Tab. Favorites count first, then the
/// rows of the current Space.
extension BrowserChromeModel {
    /// Tabs in the order the sidebar shows them: app tiles, the visible pinned
    /// rows, then temporary tabs. A Split View is one item, as it is one row.
    var sidebarItemTabIDs: [String] {
        let snapshot = sidebarSnapshot
        var pinnedIDs = [String]()
        if let spaceID = activeSpace?.id, !(supportsSpaces && snapshot.isPinnedSectionCollapsed(in: spaceID)) {
            pinnedIDs = snapshot.visiblePinnedRows(
                in: spaceID,
                revealedTabIDsByFolderID: sidebarRevealedPinnedTabIDsByFolderID,
            )
            .compactMap { row in
                if case .tab(let tabRow) = row {
                    tabRow.tab.id
                } else {
                    nil
                }
            }
        }
        var shownSplits = Set<[String]>()
        return (appTabs.map(\.id) + pinnedIDs + temporaryTabs.map(\.id)).filter { id in
            guard let members = snapshot.splitMembers(ofTabID: id) else { return true }
            return shownSplits.insert(members).inserted
        }
    }

    /// Go to Sidebar Item N, counted from 0.
    @discardableResult func selectSidebarItem(at index: Int) -> Bool {
        let ids = sidebarItemTabIDs
        guard ids.indices.contains(index) else { return false }
        return selectSidebarItem(tabID: ids[index])
    }

    /// Go to last Sidebar Item.
    @discardableResult func selectLastSidebarItem() -> Bool {
        guard let id = sidebarItemTabIDs.last else { return false }
        return selectSidebarItem(tabID: id)
    }

    /// Next/Previous Tab: moves one sidebar item and wraps around. Without
    /// a selected item it starts at the first or last one.
    @discardableResult func selectAdjacentSidebarItem(offset: Int) -> Bool {
        let ids = sidebarItemTabIDs
        guard !ids.isEmpty else { return false }
        let current = selectedTabID.flatMap { selected in
            ids.firstIndex { splitPaneTabIDs(forTabID: $0).contains(selected) }
        }
        guard let index = coreWrappedIndex(
            index: current.map(UInt32.init),
            offset: Int64(offset),
            count: UInt32(ids.count),
        ) else { return false }
        return selectSidebarItem(tabID: ids[Int(index)])
    }

    /// A split item returns to its last focused pane, like a click on its row.
    /// Returns true when the item exists, even if it is already selected.
    private func selectSidebarItem(tabID: String) -> Bool {
        let panes = splitPaneTabIDs(forTabID: tabID)
        if let selectedTabID, panes.contains(selectedTabID) {
            return true
        }
        let focused = splitGroup(containingTabID: tabID)?.focusedTabSyncID.flatMap { syncID in
            tabs.first { $0.syncID == syncID }?.id
        }
        selectTab(id: focused.flatMap { panes.contains($0) ? $0 : nil } ?? tabID)
        return true
    }

    /// Reveal Current Tab: the selected row comes into view, with a
    /// collapsed pinned section opened and a hidden sidebar shown over the page.
    /// A tab in a collapsed folder already has its own row.
    @discardableResult func revealSelectedTabInSidebar() -> Bool {
        guard canRevealSelectedTab, let tab = tabs.first(where: { $0.id == selectedTabID }) else { return false }
        if tab.placement == .spacePinned, supportsSpaces, isActiveSpacePinnedSectionCollapsed {
            toggleActiveSpacePinnedSectionCollapsed()
        }
        onRevealSidebar?()
        sidebarRevealRequestID &+= 1
        return true
    }

    var canRevealSelectedTab: Bool { selectedTabID != nil && !isWebApp }

    /// Open Extensions: the site control center with its extension list.
    var canOpenExtensions: Bool { selectedTabID != nil && onOpenExtensions != nil }

    /// Open Extensions: the control center; with Command held from the ⌘E before, the next pinned extension's popup,
    /// wrapping around (`core_extension_cycle_next`).
    @discardableResult func openExtensionsControlCenter() -> Bool {
        guard canOpenExtensions else { return false }
        let now = ProcessInfo.processInfo.systemUptime
        let held = NSEvent.modifierFlags.contains(.command)
        let cycling = held && coreExtensionCycleContinues(
            sincePrevious: extensionCycle.map { now - $0.at },
            commandReleasedSince: extensionCycleReleased,
        )
        let pinned = pinnedExtensionIDs.filter { id in browserExtensions.contains { $0.id == id && $0.isEnabled } }
        let next = coreExtensionCycleNext(pinned: pinned, current: extensionCycle?.id, cycling: cycling)
        extensionCycle = held ? (now, next) : nil
        extensionCycleReleased = false
        if let next, let onOpenPinnedExtension {
            onOpenPinnedExtension(next)
        } else {
            onOpenExtensions?()
        }
        return true
    }

    /// View Downloads: opens or closes the downloads list of this window.
    @discardableResult func toggleDownloads() -> Bool {
        guard let onToggleDownloads else { return false }
        onToggleDownloads()
        return true
    }

    /// View menu and command bar title for the site toolbar toggle.
    var siteToolbarToggleTitle: String {
        userPreferencesStore.siteURLToolbarEnabled ? BrowserStrings.menuHideToolbar : BrowserStrings.menuShowToolbar
    }
}
