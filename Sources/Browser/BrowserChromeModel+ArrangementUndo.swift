// BrowserChromeModel+ArrangementUndo.swift

import Foundation

// MARK: - Arrangement Undo

/// Undo for edits that rearrange or rename what is already in the sidebar:
/// moving rows and Spaces, pinning, renaming, and Split View. An edit records
/// the arrangement before and after it. Undo and Redo touch only what that
/// edit changed and move rows through the ordinary drop path, so the session
/// and sync see plain moves.
extension BrowserChromeModel {
    struct SidebarArrangement: Equatable {
        enum Item: Hashable {
            case tab(syncID: String)
            case folder(String)
        }

        var children: [BrowserSidebarDropContainer: [Item]]
        var tabTitles: [String: String]
        var folderTitles: [String: String]
        var spaceTitles: [String: String]
        var spaceOrder: [String]
        var splitGroups: [SplitGroup]

        var containers: [Item: BrowserSidebarDropContainer] {
            var result = [Item: BrowserSidebarDropContainer]()
            for (container, items) in children {
                for item in items {
                    result[item] = container
                }
            }
            return result
        }
    }

    /// Runs a user edit and registers its Undo when it changed the arrangement.
    /// Nested edits belong to the outermost one. An edit made while Undo or
    /// Redo is still finishing registers nothing, so it keeps its other branch.
    @discardableResult func withArrangementUndo<T>(_ actionName: String, _ edit: () -> T) -> T {
        let records = arrangementUndoDepth == 0 && !isApplyingArrangementUndo && canRegisterTabUndo
            && undoManager.isUndoRegistrationEnabled && !undoManager.isTabTransitionPending
        let before = records ? sidebarArrangement() : nil
        arrangementUndoDepth += 1
        let result = edit()
        arrangementUndoDepth -= 1
        if let before {
            let after = sidebarArrangement()
            if after != before {
                undoManager.registerTabAction(arrangementAction(actionName, from: after, to: before))
            }
        }
        return result
    }

    func sidebarArrangement() -> SidebarArrangement {
        let tree = BrowserSidebarTabTree(snapshot: sidebarSnapshot)
        let syncIDs = Dictionary(tabs.map { ($0.id, $0.syncID) }, uniquingKeysWith: { first, _ in first })
        var children = [BrowserSidebarDropContainer: [SidebarArrangement.Item]]()
        for (container, items) in tree.children {
            children[container] = items.compactMap { item in
                switch item {
                case .tab(let id): syncIDs[id].map { .tab(syncID: $0) }
                case .folder(let id): .folder(id)
                }
            }
        }
        return SidebarArrangement(
            children: children,
            tabTitles: Dictionary(
                tabs.map { ($0.syncID, $0.userTitleOverride ?? "") },
                uniquingKeysWith: { first, _ in first },
            ),
            folderTitles: Dictionary(uniqueKeysWithValues: pinnedTabFolders.map { ($0.id, $0.title) }),
            spaceTitles: Dictionary(uniqueKeysWithValues: spaces.map { ($0.id, $0.title) }),
            spaceOrder: spaces.map(\.id),
            splitGroups: validatedSplitGroups(),
        )
    }

    /// Items an edit moved from `before` to `after`: those that changed
    /// container, plus the fewest whose order changed within one.
    nonisolated static func movedItems(
        from before: SidebarArrangement,
        to after: SidebarArrangement,
    ) -> Set<SidebarArrangement.Item> {
        Set(coreArrangementMovedItems(before: before.core, after: after.core).map(SidebarArrangement.Item.init))
    }

    /// Positions of the longest strictly increasing run of `values`.
    nonisolated static func longestIncreasingSubsequence(_ values: [Int]) -> Set<Int> {
        Set(coreArrangementLongestIncreasingSubsequence(values: values.map(Int64.init)).map(Int.init))
    }

    private func arrangementAction(
        _ actionName: String,
        from current: SidebarArrangement,
        to target: SidebarArrangement,
    ) -> BrowserTabUndoManager.Action {
        let selections = arrangementSelections()
        return .init(name: actionName) { [weak self] completion in
            guard let self else {
                completion(.cancelled)
                return
            }
            applySidebarArrangement(target, changedFrom: current, selections: selections)
            completion(.committed(inverse: arrangementAction(actionName, from: target, to: current)))
        }
    }

    /// A profile change can replace the page while keeping the tab's sync ID.
    private func arrangementSelections() -> [String: String] {
        guard !splitGroups.isEmpty else { return [:] }
        let ids = Dictionary(tabs.map { ($0.id, $0.syncID) }, uniquingKeysWith: { first, _ in first })
        var choices = [String: String]()
        for space in spaces {
            choices[space.id] = space.selectedTabID.flatMap { ids[$0] }
        }
        return choices
    }

    /// Restores what differs between `changed` and `target`, leaving later,
    /// unrelated edits alone.
    private func applySidebarArrangement(
        _ target: SidebarArrangement, changedFrom changed: SidebarArrangement, selections: [String: String],
    ) {
        isApplyingArrangementUndo = true
        defer { isApplyingArrangementUndo = false }

        restoreSpaceOrder(target.spaceOrder, changedFrom: changed.spaceOrder)
        let moved = Self.movedItems(from: target, to: changed).union(Self.movedItems(from: changed, to: target))
        let before = arrangementSelections()
        restoreSidebarPositions(of: moved, to: target)

        for (syncID, title) in target.tabTitles where changed.tabTitles[syncID] != title {
            guard let id = tabs.first(where: { $0.syncID == syncID })?.id else { continue }
            setUserTitleOverride(title.isEmpty ? nil : title, forTabID: id)
        }
        for (id, title) in target.folderTitles where changed.folderTitles[id].map({ $0 != title }) == true {
            setTitle(title, forPinnedTabFolderID: id)
        }
        for (id, title) in target.spaceTitles where changed.spaceTitles[id].map({ $0 != title }) == true {
            setTitle(title, forSpaceID: id)
        }
        restoreSplitGroups(target.splitGroups, changedFrom: changed.splitGroups)
        pruneSplitGroupsIfNeeded()

        // Restoring one pane at a time can temporarily select its neighbour. Keep the pane that
        // was showing before Undo, unless the person chose a different row in the other Space.
        for (source, syncID) in before where moved.contains(.tab(syncID: syncID)) {
            guard let pane = tabs.first(where: { $0.syncID == syncID }),
                  pane.spaceID != source, !hasNoPage(pane.id),
                  let group = splitGroup(containingTabID: pane.id),
                  group.tabSyncIDs.allSatisfy({ moved.contains(.tab(syncID: $0)) })
            else { continue }
            let destination = pane.spaceID
            let laterChoice = before[destination].flatMap { id in
                tabs.first { $0.spaceID == destination && $0.syncID == id && id != selections[destination] }
            }
            restoreMovedSplitFocus(paneID: pane.id, inSpace: destination, laterSelection: laterChoice?.id)
        }
    }

    private func restoreSpaceOrder(_ target: [String], changedFrom changed: [String]) {
        guard target != changed else { return }
        let order = target.filter { id in spaces.contains { $0.id == id } }
        for (index, id) in order.enumerated() where spaces.firstIndex(where: { $0.id == id }) != index {
            moveSpace(id: id, toIndex: index)
        }
    }

    /// Moves each item back before the item that follows it in `target`,
    /// last first, so every anchor is already in place.
    private func restoreSidebarPositions(of items: Set<SidebarArrangement.Item>, to target: SidebarArrangement) {
        guard !items.isEmpty else { return }
        for (container, targetItems) in target.children {
            for (index, item) in targetItems.enumerated().reversed() where items.contains(item) {
                let tree = BrowserSidebarTabTree(snapshot: sidebarSnapshot)
                guard let current = runtimeItem(item), container.spaceID.map(spaceExists) != false,
                      container.folderID.map({ tree.folders[$0] != nil }) != false
                else { continue }
                let present = Set(tree.items(in: container))
                let anchor = targetItems[(index + 1)...]
                    .lazy
                    .compactMap { self.runtimeItem($0) }
                    .first { present.contains($0) && $0 != current }
                let siblings = tree.items(in: container)
                if let position = siblings.firstIndex(of: current) {
                    let next = siblings.indices.contains(position + 1) ? siblings[position + 1] : nil
                    if next == anchor { continue }
                }
                let payload: BrowserSidebarDragPayload
                switch current {
                case .tab(let id):
                    payload = .init(primary: current, tabIDs: [id])
                case .folder(let id):
                    guard let folder = tree.folders[id] else { continue }
                    payload = .init(
                        primary: current,
                        tabIDs: Set(tree.tabIDs(in: .pinned(folder.spaceID, folderID: id))),
                    )
                }
                commitSidebarDrop(payload: payload, destination: .init(container: container, beforeItem: anchor))
            }
        }
    }

    private func restoreSplitGroups(_ target: [SplitGroup], changedFrom changed: [SplitGroup]) {
        guard let restored = coreArrangementRestoredSplitGroups(
            target: target.map(\.core),
            changed: changed.map(\.core),
            current: splitGroups.map(\.core),
        ) else { return }
        let groups = restored.map(SplitGroup.init)
        guard groups != splitGroups else { return }
        splitGroups = groups
        persistSplitGroupChange()
    }

    private func runtimeItem(_ item: SidebarArrangement.Item) -> BrowserSidebarItemID? {
        switch item {
        case .tab(let syncID): tabs.first { $0.syncID == syncID }.map { .tab($0.id) }
        case .folder(let id): pinnedTabFolders.contains { $0.id == id } ? .folder(id) : nil
        }
    }

    private func spaceExists(_ id: String) -> Bool {
        spaces.contains { $0.id == id }
    }
}

// MARK: - Core conversions

extension BrowserChromeModel.SidebarArrangement {
    nonisolated var core: [CoreArrangedContainer] {
        children.map { CoreArrangedContainer(container: $0.key.core, items: $0.value.map(\.core)) }
    }
}

extension BrowserChromeModel.SidebarArrangement.Item {
    nonisolated init(_ core: CoreSidebarItem) {
        self =
            switch core {
            case .tab(let id): .tab(syncID: id)
            case .folder(let id): .folder(id)
            }
    }

    nonisolated var core: CoreSidebarItem {
        switch self {
        case .tab(let syncID): .tab(id: syncID)
        case .folder(let id): .folder(id: id)
        }
    }
}
