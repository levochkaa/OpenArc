// BrowserChromeModel+SplitGroups.swift

import Foundation

// MARK: - Split View

/// Split View. A group is a local sidebar item whose members
/// keep their own rows in the shared tab tree, so order, drag and sync use the
/// existing paths. Members share one Space, section and folder; the group is
/// shown at its first member. Selecting a member focuses its pane. Closing or
/// moving a member elsewhere removes it, and a group left with one member
/// dissolves. Favorites cannot join a split.
extension BrowserChromeModel {
    /// Where a new pane joins a split relative to its anchor pane.
    typealias SplitInsertion = CoreSplitInsertion

    struct PendingSplit: Equatable {
        let anchorID: String?
        let insertion: SplitInsertion
        let orientation: BrowserTabSplitOrientation
        let otherPane: SplitInsertion?
        var pairIndex: Int?
    }

    var pendingSplitAnchorTabID: String? { pendingSplit?.anchorID }
    var pendingSplitInsertion: SplitInsertion { pendingSplit?.insertion ?? .end }
    var pendingSplitOrientation: BrowserTabSplitOrientation { pendingSplit?.orientation ?? .horizontal }

    static let maximumSplitPaneCount = BrowserTabSplitGroupSessionSnapshot.maximumTabCount

    var selectedSplitGroup: SplitGroup? {
        selectedTabID.flatMap { splitGroup(containingTabID: $0) }
    }

    /// The validated group that contains a runtime tab ID.
    func splitGroup(containingTabID tabID: String) -> SplitGroup? {
        guard !splitGroups.isEmpty, let syncID = tabs.first(where: { $0.id == tabID })?.syncID else { return nil }
        return validatedSplitGroups().first { $0.tabSyncIDs.contains(syncID) }
    }

    /// Runtime IDs of a group's panes in pane order.
    func splitPaneTabIDs(of group: SplitGroup) -> [String] {
        let runtimeIDs = Dictionary(tabs.map { ($0.syncID, $0.id) }, uniquingKeysWith: { first, _ in first })
        return group.tabSyncIDs.compactMap { runtimeIDs[$0] }
    }

    /// Every pane shown together with a tab, or the tab alone outside a split.
    func splitPaneTabIDs(forTabID tabID: String) -> [String] {
        splitGroup(containingTabID: tabID).map { splitPaneTabIDs(of: $0) } ?? [tabID]
    }

    /// Duplicate the row into Today. Pane order can differ from the order of the sidebar slots.
    @discardableResult func duplicateSplit(containingTabID tabID: String) -> Bool {
        guard let group = splitGroup(containingTabID: tabID) else { return false }
        let panes = splitPaneTabIDs(of: group)
        guard panes.count == group.tabSyncIDs.count, panes.allSatisfy({ canDuplicateTab(id: $0) }) else { return false }
        let today = temporaryTabs
        let index = today.lastIndex { panes.contains($0.id) }.map { $0 + 1 } ?? 0
        let next = today.dropFirst(index).first.map { BrowserSidebarItemID.tab($0.id) }
        var copies = [Tab]()
        changingTabRowsTogether {
            for id in panes {
                guard let source = tabs.first(where: { $0.id == id }),
                      let copyID = openTabCopy(of: source, makeActive: false),
                      let copy = tabs.first(where: { $0.id == copyID })
                else {
                    // A plugin may have stopped a later pane. Never leave half a split.
                    for tab in copies {
                        closeTab(id: tab.id, forceClose: true, registersUndo: false, reason: .structuralRemoval)
                    }
                    copies.removeAll()
                    return
                }
                copies.append(copy)
            }
            if let first = copies.first {
                commitSidebarDrop(
                    payload: .init(primary: .tab(first.id), tabIDs: Set(copies.map(\.id))),
                    destination: .init(container: .temporary(first.spaceID), beforeItem: next),
                )
            }
            let focused = group.focusedTabSyncID.flatMap { group.tabSyncIDs.firstIndex(of: $0) } ?? 0
            splitGroups.append(SplitGroup(
                id: UUID().uuidString, tabSyncIDs: copies.map(\.syncID),
                orientation: group.orientation, fractions: group.fractions, focusedTabSyncID: copies[focused].syncID,
                title: group.title, systemImageName: group.systemImageName,
            ))
            selectTab(id: copies[focused].id)
            persistSplitGroupChange()
        }
        return !copies.isEmpty
    }

    /// Applies the membership rules to the raw groups without mutating them.
    func validatedSplitGroups() -> [SplitGroup] {
        guard !splitGroups.isEmpty else { return [] }
        if let validatedSplitGroupsCache {
            return validatedSplitGroupsCache
        }
        let result = computeValidatedSplitGroups()
        validatedSplitGroupsCache = result
        return result
    }

    /// The Rust core (`split_view`) applies the rules; only the groups' tabs cross over.
    private func computeValidatedSplitGroups() -> [SplitGroup] {
        Self.merging(splitGroups, coreSplitValidatedGroups(groups: splitGroups.map(\.core), tabs: splitMemberTabs()))
    }

    /// The groups the core kept, matched in order to the ones they came from: the core drops groups but
    /// never reorders them.
    private static func merging(_ groups: [SplitGroup], _ kept: [CoreTabSplitGroup]) -> [SplitGroup] {
        var remaining = groups[...]
        return kept.compactMap { core in
            guard let index = remaining.firstIndex(where: { $0.id == core.id }) else { return nil }
            let group = remaining[index].updated(from: core)
            remaining = remaining[(index + 1)...]
            return group
        }
    }

    /// The tabs a group names, in session order.
    private func splitMemberTabs() -> [CoreSplitTab] {
        var named = Set<String>()
        for group in splitGroups {
            named.formUnion(group.tabSyncIDs)
            if let focused = group.focusedTabSyncID {
                named.insert(focused)
            }
        }
        return tabs.filter { named.contains($0.syncID) }.map(\.splitCore)
    }

    func pruneSplitGroupsIfNeeded() {
        let valid = validatedSplitGroups()
        if valid != splitGroups {
            splitGroups = valid
        }
    }

    func splitGroupSessionSnapshots() -> [BrowserTabSplitGroupSessionSnapshot] {
        validatedSplitGroups().map { group in
            BrowserTabSplitGroupSessionSnapshot(
                id: group.id,
                tabIDs: group.tabSyncIDs,
                orientation: group.orientation,
                fractions: group.fractions,
                focusedTabID: group.focusedTabSyncID,
                title: group.title,
                systemImageName: group.systemImageName,
            )
        }
    }

    func restoredSplitGroups(from snapshot: BrowserTabSessionSnapshot) -> [SplitGroup] {
        (snapshot.splitGroups ?? []).map { group in
            SplitGroup(
                id: group.id,
                tabSyncIDs: group.tabIDs,
                orientation: group.orientation,
                fractions: group.fractions,
                focusedTabSyncID: group.focusedTabID,
                title: group.title,
                systemImageName: group.systemImageName,
            )
        }
    }

    /// Rename… on a split row; an empty title restores the pane chips.
    @discardableResult func setSplitTitle(_ title: String?, groupID: String) -> Bool {
        withArrangementUndo(BrowserStrings.undoRenameAction) {
            guard let index = splitGroups.firstIndex(where: { $0.id == groupID }) else { return false }
            let trimmed = title?.trimmingCharacters(in: .whitespacesAndNewlines)
            let value = trimmed?.isEmpty == false ? String(trimmed!.prefix(80)) : nil
            guard splitGroups[index].title != value else { return false }
            splitGroups[index].title = value
            persistSplitGroupChange()
            return true
        }
    }

    /// Change Icon… on a split row.
    @discardableResult func setSplitIcon(_ systemImageName: String?, groupID: String) -> Bool {
        guard let index = splitGroups.firstIndex(where: { $0.id == groupID }),
              splitGroups[index].systemImageName != systemImageName
        else { return false }
        splitGroups[index].systemImageName = systemImageName
        persistSplitGroupChange()
        return true
    }

    /// Remembers the focused pane so returning to the split restores it.
    func recordSplitFocus(tabID: String?) {
        guard !splitGroups.isEmpty, let tabID,
              let syncID = tabs.first(where: { $0.id == tabID })?.syncID,
              let index = splitGroups.firstIndex(where: { $0.tabSyncIDs.contains(syncID) }),
              splitGroups[index].focusedTabSyncID != syncID
        else { return }
        splitGroups[index].focusedTabSyncID = syncID
    }

    /// The window shows every pane of the selected tab's split, or only the
    /// selected tab. Identical layouts are not resent to the engine.
    func syncSplitLayout() {
        if vacantSplit != nil, selectedSplitGroup != nil {
            vacantSplit = nil
            return
        }
        if let layout = splitPlaceholderLayout {
            applySplitLayout(layout)
            return
        }
        if expandedSplitPaneTabID != nil, expandedSplitPaneTabID != selectedTabID || selectedSplitGroup == nil {
            // Expansion lasts until focus moves; resetting it syncs again.
            expandedSplitPaneTabID = nil
            return
        }
        let layout = expandedSplitPaneTabID == nil
            ? selectedSplitGroup.map { group in
                BrowserTabVisibleLayout(
                    tabIDs: splitPaneTabIDs(of: group),
                    orientation: group.orientation,
                    fractions: group.fractions,
                )
            }
            : nil
        applySplitLayout(layout)
    }

    /// Both the page host and the bars use this set, even when focus moves to another pane.
    private func applySplitLayout(_ proposed: BrowserTabVisibleLayout?) {
        var layout = proposed
        if let proposed, pageFullscreenTabID == nil {
            layout?.developerTabIDs = Set(proposed.tabIDs.filter { id in
                guard let tab = tabs.first(where: { $0.id == id }) else { return false }
                return developerModeHost(forTabURLString: tab.urlString) != nil
            })
        }
        guard layout != appliedSplitLayout else { return }
        appliedSplitLayout = layout
        sendVisibleTabLayout(layout)
    }

    /// Switch to Split View N: focuses the pane at a position, counted from 0.
    @discardableResult func focusSplitPane(at index: Int) -> Bool {
        guard let group = selectedSplitGroup else { return false }
        let panes = splitPaneTabIDs(of: group)
        guard panes.indices.contains(index), panes[index] != selectedTabID else { return false }
        selectTab(id: panes[index])
        return true
    }

    /// Switch to next/previous Split View: moves focus by one pane and wraps.
    @discardableResult func focusAdjacentSplitPane(offset: Int) -> Bool {
        guard let group = selectedSplitGroup, let selectedTabID else { return false }
        let panes = splitPaneTabIDs(of: group)
        guard panes.count > 1, let index = panes.firstIndex(of: selectedTabID) else { return false }
        selectTab(id: panes[(index + offset % panes.count + panes.count) % panes.count])
        return true
    }

    func handleSplitPaneLayout(tabIDs: [String], frames: [CGRect]) {
        guard tabIDs != splitPaneLayoutTabIDs || frames != splitPaneLayoutFrames else { return }
        if splitPaneLayoutTabIDs.isEmpty != tabIDs.isEmpty {
            // The window toolbar yields to the pane bars only when the host shows them.
            objectWillChange.send()
        }
        splitPaneLayoutTabIDs = tabIDs
        splitPaneLayoutFrames = frames
        onSplitPaneLayoutChange?()
    }

    /// A pane bar acts on its own pane: an unfocused pane is focused first, so
    /// the active-tab engine commands reach it.
    func focusSplitPaneForBarAction(tabID: String) {
        if selectedTabID != tabID, splitPaneTabIDs(forTabID: tabID).count > 1 {
            selectTab(id: tabID)
        }
    }

    /// A divider drag ended in the engine. The sizes apply only while the
    /// visible panes are still exactly the selected split's panes.
    func handleSplitResize(tabIDs: [String], fractions: [Double]) {
        guard let group = selectedSplitGroup, splitPaneTabIDs(of: group) == tabIDs else { return }
        setSplitFractions(fractions, groupID: group.id)
    }

    /// A click in another visible pane focuses that pane's tab.
    func handleSplitPaneFocused(_ tabID: String) {
        guard tabID != selectedTabID,
              let group = selectedSplitGroup,
              splitPaneTabIDs(of: group).contains(tabID)
        else { return }
        selectTab(id: tabID)
    }

    /// "Open in Split View": the anchor (by default the selected tab)
    /// keeps its pane and sidebar position, `tabID` becomes the next pane and is
    /// focused. Its own row joins the group, moving into the anchor's Space,
    /// section and folder.
    /// `orientation` applies when this creates a split; an existing split keeps its own.
    @discardableResult func openInSplitView(
        tabID: String,
        anchorTabID: String? = nil,
        insertion: SplitInsertion = .end,
        orientation: BrowserTabSplitOrientation = .horizontal,
    ) -> Bool {
        withArrangementUndo(BrowserStrings.splitViewButtonTitle) {
            guard let anchorID = anchorTabID ?? selectedTabID,
                  let anchor = tabs.first(where: { $0.id == anchorID }),
                  let added = tabs.first(where: { $0.id == tabID })
            else { return false }
            guard canOpenInSplitView(tabID: tabID, anchorTabID: anchorID) else {
                if !splitPaneTabIDs(forTabID: anchorID).contains(tabID) { noteSplitLimit(forTabID: anchorID) }
                return false
            }
            // A Favorite keeps its tile: a copy of its page joins the split.
            if anchor.placement == .app || added.placement == .app {
                guard let anchorCopy = anchor.placement == .app ? duplicateTab(id: anchorID) : anchorID,
                      let addedCopy = added.placement == .app ? duplicateTab(id: tabID) : tabID
                else { return false }
                return openInSplitView(
                    tabID: addedCopy,
                    anchorTabID: anchorCopy,
                    insertion: insertion,
                    orientation: orientation,
                )
            }
            let existing = splitGroup(containingTabID: anchorID)
            let paneIDs = existing.map { splitPaneTabIDs(of: $0) } ?? [anchorID]
            guard !paneIDs.contains(tabID), paneIDs.count < Self.maximumSplitPaneCount,
                  let lastPaneID = paneIDs.last
            else { return false }
            removeFromSplitGroups(syncID: added.syncID)
            guard placeTab(tabID, after: lastPaneID) else { return false }
            // An unloaded pinned tab moved among temporary tabs loads with a new ID.
            let tabID = runtimeTabID(syncID: added.syncID) ?? tabID
            if let existing, let index = splitGroups.firstIndex(where: { $0.id == existing.id }) {
                var members = existing.tabSyncIDs
                let anchorIndex = members.firstIndex(of: anchor.syncID) ?? members.count - 1
                switch insertion {
                case .end: members.append(added.syncID)
                case .before: members.insert(added.syncID, at: anchorIndex)
                case .after: members.insert(added.syncID, at: anchorIndex + 1)
                }
                splitGroups[index].tabSyncIDs = members
                splitGroups[index].fractions = nil
                splitGroups[index].focusedTabSyncID = added.syncID
            } else {
                splitGroups.append(SplitGroup(
                    id: UUID().uuidString,
                    tabSyncIDs: insertion == .before ? [added.syncID, anchor.syncID] : [anchor.syncID, added.syncID],
                    orientation: orientation,
                    focusedTabSyncID: added.syncID,
                ))
            }
            let wasSelected = selectedTabID == tabID
            selectTab(id: tabID)
            if wasSelected || selectedTabID != tabID {
                persistSplitGroupChange()
            }
            return true
        }
    }

    /// Whether `openInSplitView(tabID:anchorTabID:)` would accept the pair.
    func canOpenInSplitView(tabID: String, anchorTabID: String) -> Bool {
        guard anchorTabID != tabID,
              tabs.contains(where: { $0.id == anchorTabID }),
              tabs.contains(where: { $0.id == tabID })
        else { return false }
        let panes = splitPaneTabIDs(forTabID: anchorTabID)
        return !panes.contains(tabID) && panes.count < Self.maximumSplitPaneCount
    }

    /// A sidebar tab dropped in the middle of a pane takes that pane's place and
    /// size and is focused; the replaced tab leaves the split and its row
    /// follows the group, as with Separate Tab from Split. A tab already in the
    /// split moves to that pane's position instead.
    @discardableResult func replaceSplitPane(anchorTabID: String, with tabID: String) -> Bool {
        withArrangementUndo(BrowserStrings.splitViewButtonTitle) {
            guard canReplaceSplitPane(anchorTabID: anchorTabID, with: tabID),
                  let group = splitGroup(containingTabID: anchorTabID),
                  let anchor = tabs.first(where: { $0.id == anchorTabID }),
                  let added = tabs.first(where: { $0.id == tabID }),
                  let index = group.tabSyncIDs.firstIndex(of: anchor.syncID)
            else { return false }
            if group.tabSyncIDs.contains(added.syncID) {
                return moveSplitPane(tabID: tabID, to: index)
            }
            removeFromSplitGroups(syncID: added.syncID)
            guard placeTab(tabID, after: anchorTabID),
                  let groupIndex = splitGroups.firstIndex(where: { $0.id == group.id })
            else { return false }
            // An unloaded pinned tab moved among temporary tabs loads with a new ID.
            let tabID = runtimeTabID(syncID: added.syncID) ?? tabID
            var members = group.tabSyncIDs
            members[index] = added.syncID
            splitGroups[groupIndex].tabSyncIDs = members
            splitGroups[groupIndex].fractions = group.fractions
            splitGroups[groupIndex].focusedTabSyncID = added.syncID
            if let last = splitPaneTabIDs(of: splitGroups[groupIndex]).last {
                _ = placeTab(anchorTabID, after: last)
            }
            selectTab(id: tabID)
            persistSplitGroupChange()
            return true
        }
    }

    func canReplaceSplitPane(anchorTabID: String, with tabID: String) -> Bool {
        guard anchorTabID != tabID, splitGroup(containingTabID: anchorTabID) != nil,
              let added = tabs.first(where: { $0.id == tabID })
        else { return false }
        return added.placement != .app
    }

    var canAddSplitView: Bool { splitPrompt(.end) != nil }

    /// Without a selected page only a direction can start a split, and only in a Space.
    func splitPrompt(_ insertion: SplitInsertion) -> CoreSplitPrompt? {
        guard canCreateTab else { return nil }
        let ids = selectedTabID.map { splitPaneTabIDs(forTabID: $0) } ?? []
        return coreSplitPrompt(
            paneCount: UInt32(ids.count),
            focusedIndex: UInt32(selectedTabID.flatMap { ids.firstIndex(of: $0) } ?? 0),
            insertion: insertion,
            emptySpace: selectedTabID == nil && supportsSpaces && activeSpace != nil && spaceCreationDraft == nil,
        )
    }

    func presentSplitViewCommandBar(
        insertion: SplitInsertion = .end,
        orientation: BrowserTabSplitOrientation = .horizontal,
    ) {
        guard let prompt = splitPrompt(insertion) else {
            noteSplitLimit(forTabID: selectedTabID)
            return
        }
        let pair = vacantSplit != nil || prompt.otherPane != nil
        vacantSplit = nil
        presentCommandBar()
        pendingSplit = PendingSplit(
            anchorID: selectedTabID, insertion: insertion, orientation: orientation, otherPane: prompt.otherPane,
            pairIndex: pair ? Int(prompt.placeholderIndex) : nil,
        )
    }

    /// Both empty panes are layout IDs only. The command bar targets the requested side first.
    var splitPlaceholderLayout: BrowserTabVisibleLayout? {
        guard let split = pendingSplit ?? vacantSplit, split.anchorID == selectedTabID,
              let prompt = splitPrompt(split.insertion) else { return nil }
        let empty = BrowserSplitPaneLayout.emptyAnchorTabID
        var tabIDs = selectedTabID.map { splitPaneTabIDs(forTabID: $0) } ?? [empty]
        tabIDs.insert(
            pendingSplit == nil ? empty : BrowserSplitPaneLayout.placeholderTabID,
            at: Int(prompt.placeholderIndex),
        )
        return BrowserTabVisibleLayout(
            tabIDs: tabIDs, orientation: selectedSplitGroup?.orientation ?? split.orientation, fractions: nil,
        )
    }

    func keepOtherSplitPane(after split: PendingSplit) {
        guard let insertion = split.otherPane, let selectedTabID, selectedSplitGroup == nil else { return }
        vacantSplit = PendingSplit(
            anchorID: selectedTabID,
            insertion: insertion,
            orientation: split.orientation,
            otherPane: nil,
        )
    }

    func activateVacantSplitPane() {
        guard let vacantSplit, vacantSplit.anchorID == selectedTabID else { return }
        presentSplitViewCommandBar(insertion: vacantSplit.insertion, orientation: vacantSplit.orientation)
    }

    func takePendingSplitAnchor() -> PendingSplit? {
        defer { pendingSplit = nil }
        guard let pendingSplit, pendingSplit.anchorID == selectedTabID else { return nil }
        return pendingSplit
    }

    /// Move Left/Right in the Split View Menu: the focused pane trades
    /// places, and sizes, with its neighbor.
    @discardableResult func moveSelectedSplitPane(by offset: Int) -> Bool {
        guard let group = selectedSplitGroup, let selectedTabID,
              let index = splitPaneTabIDs(of: group).firstIndex(of: selectedTabID)
        else { return false }
        return moveSplitPane(tabID: selectedTabID, to: index + offset)
    }

    /// Pane drag: a pane moves to another position, keeps its size and
    /// takes focus. The other panes keep their order.
    @discardableResult func moveSplitPane(tabID: String, to destination: Int) -> Bool {
        withArrangementUndo(BrowserStrings.splitViewButtonTitle) {
            guard let group = splitGroup(containingTabID: tabID),
                  let syncID = tabs.first(where: { $0.id == tabID })?.syncID,
                  let index = group.tabSyncIDs.firstIndex(of: syncID),
                  group.tabSyncIDs.indices.contains(destination), destination != index,
                  let groupIndex = splitGroups.firstIndex(where: { $0.id == group.id }),
                  let moved = coreSplitMovingPane(group: group.core, from: UInt32(index), to: UInt32(destination))
            else { return false }
            splitGroups[groupIndex].tabSyncIDs = moved.tabIds
            splitGroups[groupIndex].fractions = moved.fractions
            persistSplitGroupChange()
            if selectedTabID != tabID {
                selectTab(id: tabID)
            }
            return true
        }
    }

    func canMoveSelectedSplitPane(by offset: Int) -> Bool {
        guard let group = selectedSplitGroup, let selectedTabID,
              let index = splitPaneTabIDs(of: group).firstIndex(of: selectedTabID)
        else { return false }
        return group.tabSyncIDs.indices.contains(index + offset)
    }

    /// Expand Current Split: the focused pane fills the window until
    /// focus moves or the command runs again.
    @discardableResult func toggleExpandedSplitPane() -> Bool {
        guard selectedSplitGroup != nil, let selectedTabID else { return false }
        expandedSplitPaneTabID = expandedSplitPaneTabID == selectedTabID ? nil : selectedTabID
        return true
    }

    var isSelectedSplitPaneExpanded: Bool { expandedSplitPaneTabID != nil && expandedSplitPaneTabID == selectedTabID }

    /// "Close this Split Pane": the focused pane leaves the split, the
    /// next pane (or the previous one at the end) takes focus, and the pane's
    /// tab closes like Close Tab: a temporary tab archives, a pinned tab with a
    /// pinned URL unloads and keeps its row.
    @discardableResult func closeFocusedSplitPane() -> Bool {
        guard !isShuttingDown, let closingID = selectedTabID, let group = selectedSplitGroup,
              let closing = tabs.first(where: { $0.id == closingID })
        else { return false }
        let panes = splitPaneTabIDs(of: group)
        guard let index = panes.firstIndex(of: closingID) else { return false }
        let siblingID = panes.indices.contains(index + 1) ? panes[index + 1] : panes[index - 1]
        removeFromSplitGroups(syncID: closing.syncID)
        selectTab(id: siblingID)
        persistSplitGroupChange()
        // Without a pinned URL this declines, and the pinned row is removed
        // like Close Tab does.
        if closing.placement == .spacePinned, closePinnedTabProcessOrReset(id: closingID) {
            return true
        }
        return closeTab(id: closingID)
    }

    @discardableResult func separateSelectedTabFromSplit() -> Bool {
        guard let selectedTabID else { return false }
        return separateTabFromSplit(tabID: selectedTabID)
    }

    @discardableResult func separateSelectedSplitGroup() -> Bool {
        guard let group = selectedSplitGroup else { return false }
        return separateSplitGroup(id: group.id)
    }

    /// Convert title for the selected split; outside a split, the
    /// horizontal default converts to vertical.
    var splitOrientationToggleTitle: String {
        if selectedSplitGroup?.orientation == .vertical {
            BrowserStrings.splitConvertToHorizontalAction
        } else {
            BrowserStrings.splitConvertToVerticalAction
        }
    }

    /// Converts the selected split between side by side and stacked panes.
    @discardableResult func toggleSelectedSplitOrientation() -> Bool {
        guard let group = selectedSplitGroup else { return false }
        return setSplitOrientation(group.orientation == .horizontal ? .vertical : .horizontal, groupID: group.id)
    }

    /// The pane that takes focus when `closingTab` leaves its split: the next
    /// pane, else the previous one. Nil outside a split.
    func splitSiblingTabID(afterClosing closingTab: Tab, excluding excludedTabIDs: Set<String>) -> String? {
        guard splitGroups.contains(where: { $0.tabSyncIDs.contains(closingTab.syncID) }) else { return nil }
        return coreSplitSiblingAfterClosing(
            groups: splitGroups.map(\.core),
            tabs: splitMemberTabs(),
            closing: closingTab.splitCore,
            excluded: Array(excludedTabIDs),
        )
    }

    /// "Separate All Tabs": members stay in pane order at the group's
    /// position and the focused tab stays selected.
    @discardableResult func separateSplitGroup(id: String) -> Bool {
        withArrangementUndo(BrowserStrings.splitSeparateAllTabsAction) {
            guard splitGroups.contains(where: { $0.id == id }) else { return false }
            splitGroups.removeAll { $0.id == id }
            persistSplitGroupChange()
            return true
        }
    }

    /// "Separate Tab from Split": the tab leaves the group and its row
    /// follows the remaining panes, so the group keeps its sidebar position.
    @discardableResult func separateTabFromSplit(tabID: String) -> Bool {
        withArrangementUndo(BrowserStrings.splitSeparateTabAction) {
            guard let group = splitGroup(containingTabID: tabID),
                  let syncID = tabs.first(where: { $0.id == tabID })?.syncID
            else { return false }
            let remaining = splitPaneTabIDs(of: group).filter { $0 != tabID }
            removeFromSplitGroups(syncID: syncID)
            if let last = remaining.last {
                _ = placeTab(tabID, after: last)
            }
            persistSplitGroupChange()
            return true
        }
    }

    @discardableResult func setSplitOrientation(_ orientation: BrowserTabSplitOrientation, groupID: String) -> Bool {
        withArrangementUndo(BrowserStrings.splitViewButtonTitle) {
            guard let index = splitGroups.firstIndex(where: { $0.id == groupID }),
                  splitGroups[index].orientation != orientation
            else { return false }
            splitGroups[index].orientation = orientation
            persistSplitGroupChange()
            return true
        }
    }

    /// Commit pane sizes once, for example when a divider drag ends.
    @discardableResult func setSplitFractions(_ fractions: [Double], groupID: String) -> Bool {
        guard let group = validatedSplitGroups().first(where: { $0.id == groupID }),
              let valid = BrowserTabSplitGroupSessionSnapshot.validFractions(fractions, count: group.tabSyncIDs.count),
              valid != group.fractions,
              let index = splitGroups.firstIndex(where: { $0.id == groupID })
        else { return false }
        splitGroups[index].tabSyncIDs = group.tabSyncIDs
        splitGroups[index].fractions = valid
        persistSplitGroupChange()
        return true
    }

    // MARK: Private

    private func runtimeTabID(syncID: String) -> String? {
        tabs.first { $0.syncID == syncID }?.id
    }

    private func removeFromSplitGroups(syncID: String) {
        guard splitGroups.contains(where: { $0.tabSyncIDs.contains(syncID) }) else { return }
        splitGroups = Self.merging(splitGroups, coreSplitRemoving(groups: splitGroups.map(\.core), syncId: syncID))
    }

    /// Puts `tabID` directly after `anchorID` in the anchor's container through
    /// the normal drop path, which persists the order and records the sync move.
    private func placeTab(_ tabID: String, after anchorID: String) -> Bool {
        let tree = BrowserSidebarTabTree(snapshot: sidebarSnapshot)
        guard let container = tree.container(of: .tab(anchorID)) else { return false }
        let current = tree.items(in: container)
        if tree.container(of: .tab(tabID)) == container, let index = current.firstIndex(of: .tab(tabID)),
           index > 0, current[index - 1] == .tab(anchorID)
        {
            return true
        }
        let siblings = current.filter { $0 != .tab(tabID) }
        guard let anchorIndex = siblings.firstIndex(of: .tab(anchorID)) else { return false }
        let next = siblings.indices.contains(anchorIndex + 1) ? siblings[anchorIndex + 1] : nil
        return commitSidebarDrop(
            payload: .init(primary: .tab(tabID), tabIDs: [tabID]),
            destination: .init(container: container, beforeItem: next),
        )
    }
}

// MARK: - Core conversions

extension BrowserChromeModel.SplitGroup {
    /// The group as the core reads it; members are sync IDs.
    var core: CoreTabSplitGroup {
        CoreTabSplitGroup(
            id: id,
            tabIds: tabSyncIDs,
            orientation: orientation == .vertical ? .vertical : .horizontal,
            fractions: fractions,
            focusedTabId: focusedTabSyncID,
            title: title,
            systemImageName: systemImageName,
        )
    }

    init(_ core: CoreTabSplitGroup) {
        self.init(
            id: core.id,
            tabSyncIDs: core.tabIds,
            orientation: core.orientation == .vertical ? .vertical : .horizontal,
            fractions: core.fractions,
            focusedTabSyncID: core.focusedTabId,
            title: core.title,
            systemImageName: core.systemImageName,
        )
    }

    /// This group with the members, sizes and focus the core gave it.
    func updated(from core: CoreTabSplitGroup) -> Self {
        var group = self
        group.tabSyncIDs = core.tabIds
        group.fractions = core.fractions
        group.focusedTabSyncID = core.focusedTabId
        return group
    }
}

extension BrowserChromeModel.Tab {
    var splitCore: CoreSplitTab {
        CoreSplitTab(
            id: id,
            syncId: syncID,
            spaceId: spaceID,
            placement: placement.core,
            pinnedFolderId: pinnedFolderID,
        )
    }
}

extension BrowserChromeModel.Tab {
    /// What the core's tab list holds of a tab.
    var listedCore: CoreListedTab {
        CoreListedTab(
            tab: splitCore,
            ready: creationState == .ready,
            lastActivity: lastActivityAt.timeIntervalSinceReferenceDate,
            url: urlString,
            pinnedUrl: pinnedURLString,
        )
    }

    /// Whether the core's tab list holds the same for both tabs.
    func hasSameCore(as other: Self) -> Bool {
        id == other.id && syncID == other.syncID && spaceID == other.spaceID && placement == other.placement
            && pinnedFolderID == other.pinnedFolderID && creationState == other.creationState
            && lastActivityAt == other.lastActivityAt && urlString == other.urlString
            && pinnedURLString == other.pinnedURLString
    }
}

extension CoreTabList {
    /// A list holding `tabs`.
    convenience init(_ tabs: [BrowserChromeModel.Tab]) {
        self.init()
        replace(start: 0, end: 0, tabs: tabs.map(\.listedCore))
    }

    /// The list, holding `old`, sent the range between the ends `old` and `new` share.
    func update(from old: [BrowserChromeModel.Tab], to new: [BrowserChromeModel.Tab]) {
        let shared = min(old.count, new.count)
        var prefix = 0
        while prefix < shared, old[prefix].hasSameCore(as: new[prefix]) {
            prefix += 1
        }
        var suffix = 0
        while suffix < shared - prefix, old[old.count - 1 - suffix].hasSameCore(as: new[new.count - 1 - suffix]) {
            suffix += 1
        }
        guard prefix < old.count || prefix < new.count else { return }
        replace(
            start: UInt32(prefix),
            end: UInt32(old.count - suffix),
            tabs: new[prefix..<new.count - suffix].map(\.listedCore),
        )
    }
}

extension BrowserChromeModel.PinnedTabFolder {
    /// Where the core's folder rules see the folder.
    var placeCore: CoreFolderPlace {
        CoreFolderPlace(id: id, spaceId: spaceID, parentFolderId: parentFolderID)
    }
}
