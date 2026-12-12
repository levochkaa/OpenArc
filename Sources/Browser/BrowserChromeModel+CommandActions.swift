// BrowserChromeModel+CommandActions.swift

import Foundation

extension BrowserChromeModel {
    /// The shown tab, or its whole Split View, goes to the top of `container`.
    func moveSelectedTab(to container: BrowserSidebarDropContainer) {
        guard supportsSpaces, let tab = currentTab, tab.placement != .app,
              container.section != .app, let spaceID = container.spaceID,
              spaces.contains(where: { $0.id == spaceID }) else { return }
        let id = tab.id
        let tabIDs = Set(splitPaneTabIDs(forTabID: id))
        confirmingProfileMove(tabIDs: tabIDs, toSpaceID: spaceID) { [weak self] in
            guard let self, selectedTabID == id, Set(splitPaneTabIDs(forTabID: id)) == tabIDs else {
                return false
            }
            return withArrangementUndo(BrowserStrings.undoMoveAction) {
                let first = BrowserSidebarTabTree(snapshot: self.sidebarSnapshot)
                    .items(in: container)
                    .first { item in
                        guard case .tab(let tabID) = item else { return true }
                        return !tabIDs.contains(tabID)
                    }
                return self.commitSidebarDrop(
                    payload: .init(primary: .tab(id), tabIDs: tabIDs),
                    destination: .init(container: container, beforeItem: first),
                )
            }
        }
    }

    /// Open Folder: its Space comes up with the folder and the folders around it open, and the sidebar shows.
    func openPinnedFolder(id folderID: String) {
        guard supportsSpaces, let folder = pinnedTabFolders.first(where: { $0.id == folderID }),
              spaces.contains(where: { $0.id == folder.spaceID }) else { return }
        if selectedSpaceID != folder.spaceID {
            selectSpace(id: folder.spaceID)
        }
        if isActiveSpacePinnedSectionCollapsed {
            toggleActiveSpacePinnedSectionCollapsed()
        }
        var visited = Set<String>()
        var next: String? = folderID
        while let id = next, visited.insert(id).inserted,
              let ancestor = pinnedTabFolders.first(where: { $0.id == id && $0.spaceID == folder.spaceID })
        {
            if !ancestor.isExpanded {
                togglePinnedTabFolderExpanded(id: id)
            }
            next = ancestor.parentFolderID
        }
        onRevealSidebar?()
    }
}
