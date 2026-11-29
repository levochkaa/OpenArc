// BrowserSidebarDropModel.swift

import Foundation

// MARK: - BrowserSidebarItemID

/// Drop addresses name siblings, never an index in an unrelated flattened list.
enum BrowserSidebarItemID: Hashable {
    case tab(String)
    case folder(String)

    // MARK: Internal

    var rawID: String { switch self { case .tab(let id),
             .folder(let id): id }
    }
}

// MARK: - BrowserSidebarDropContainer

struct BrowserSidebarDropContainer: Hashable {
    static let app = BrowserSidebarDropContainer(section: .app)

    let section: BrowserSidebarTabSection
    var spaceID: String?
    var folderID: String?

    static func pinned(_ spaceID: String, folderID: String? = nil) -> Self {
        Self(section: .spacePinned, spaceID: spaceID, folderID: folderID)
    }

    static func temporary(_ spaceID: String) -> Self { Self(section: .temporary, spaceID: spaceID) }
}

// MARK: - BrowserSidebarDropDestination

struct BrowserSidebarDropDestination: Hashable {
    let container: BrowserSidebarDropContainer
    /// nil means after the last sibling in this container.
    var beforeItem: BrowserSidebarItemID?
}

// MARK: - BrowserSidebarDragPayload

struct BrowserSidebarDragPayload: Equatable {
    let primary: BrowserSidebarItemID
    let tabIDs: Set<String>
}

// MARK: - BrowserSidebarTabTree

/// The same tree supplies visible rows and the order used to commit a drop.
/// In particular, a parent containing only nested folders still has a root
/// item. The Rust core (`sidebar`) builds and keeps the tree; this value copies
/// it before a change when another value shares it.
struct BrowserSidebarTabTree {
    // MARK: Internal

    let snapshot: BrowserSidebarSnapshot

    // MARK: Private

    private var core: CoreSidebarTree
    /// Folder titles and icons, which the core does not keep.
    private var folderDetails: [String: BrowserChromeModel.PinnedTabFolder]

    var children: [BrowserSidebarDropContainer: [BrowserSidebarItemID]] {
        get {
            Dictionary(
                core.children().map { (
                    BrowserSidebarDropContainer($0.container),
                    $0.items.map(BrowserSidebarItemID.init),
                ) },
                uniquingKeysWith: { first, _ in first },
            )
        }
        set {
            uniqueCore().setChildren(children: newValue.map {
                CoreSidebarContainerItems(container: $0.key.core, items: $0.value.map(\.core))
            })
        }
    }

    var folders: [String: BrowserChromeModel.PinnedTabFolder] {
        get {
            Dictionary(
                core.folders().compactMap { arrangement in
                    folderDetails[arrangement.id].map { (arrangement.id, $0.arranged(as: arrangement)) }
                },
                uniquingKeysWith: { first, _ in first },
            )
        }
        set {
            let tree = uniqueCore()
            for id in folderDetails.keys where newValue[id] == nil {
                tree.removeFolder(folderId: id)
            }
            for folder in newValue.values {
                tree.setFolder(folder: folder.sidebarCore)
            }
            folderDetails = newValue
        }
    }

    init(snapshot: BrowserSidebarSnapshot) {
        self.snapshot = snapshot
        self.folderDetails = Dictionary(
            snapshot.pinnedTabFolders.map { ($0.id, $0) },
            uniquingKeysWith: { first, _ in first },
        )
        self.core = CoreSidebarTree(layout: snapshot.sidebarLayout)
    }

    /// A Space's pinned root rows once `tabIDs` move into the new folder `folderID`: the folder takes the place of
    /// the first row holding one of them.
    func rootsWithNewFolder(spaceID: String, tabIDs: Set<String>, folderID: String) -> [BrowserSidebarItemID] {
        core.rootsWithNewFolder(spaceId: spaceID, tabIds: Array(tabIDs), folderId: folderID)
            .map(BrowserSidebarItemID.init)
    }

    mutating func assignPinnedRanks(
        to tabs: inout [BrowserChromeModel.Tab], preservingExistingRanks: Bool = false,
    ) {
        let ranked = uniqueCore().assignPinnedRanks(
            tabs: tabs.map(\.sidebarCore),
            preservingExisting: preservingExistingRanks,
        )
        for (index, tab) in ranked.enumerated() where index < tabs.count {
            tabs[index].pinnedSiblingRank = tab.pinnedSiblingRank
        }
    }

    /// A Space's pinned rows in order (`sidebar`, docs/rust-core.md).
    func pinnedRows(
        spaceID: String, pinnedTabIDs: [String], revealedTabIDsByFolderID: [String: Set<String>],
        selectedTab: BrowserChromeModel.Tab?,
    ) -> [CoreSidebarPinnedRow] {
        core.pinnedRows(
            spaceId: spaceID,
            pinnedTabIds: pinnedTabIDs,
            revealed: revealedTabIDsByFolderID
                .map { CoreSidebarRevealedTabs(folderId: $0.key, tabIds: Array($0.value)) },
            selected: selectedTab.map { CoreSidebarSelection(tabId: $0.id, pinnedFolderId: $0.pinnedFolderID) },
        )
    }

    func items(in container: BrowserSidebarDropContainer) -> [BrowserSidebarItemID] {
        core.items(container: container.core).map(BrowserSidebarItemID.init)
    }

    func container(of item: BrowserSidebarItemID) -> BrowserSidebarDropContainer? {
        core.container(item: item.core).map(BrowserSidebarDropContainer.init)
    }

    func tabIDs(in container: BrowserSidebarDropContainer) -> [String] {
        core.tabIds(container: container.core)
    }

    func descendantFolderIDs(including folderID: String) -> Set<String> {
        Set(core.descendantFolderIds(folderId: folderID))
    }

    func orderedTabIDs() -> [String] {
        core.orderedTabIds()
    }

    private mutating func uniqueCore() -> CoreSidebarTree {
        if !isKnownUniquelyReferenced(&core) {
            core = core.copy()
        }
        return core
    }
}

// MARK: - BrowserSidebarMovePlan

@MainActor struct BrowserSidebarMovePlan {
    let payload: BrowserSidebarDragPayload
    let destination: BrowserSidebarDropDestination
    let tabs: [BrowserChromeModel.Tab]
    let folders: [BrowserChromeModel.PinnedTabFolder]

    static func make(
        snapshot: BrowserSidebarSnapshot,
        payload: BrowserSidebarDragPayload,
        destination: BrowserSidebarDropDestination,
        transformTab: (BrowserChromeModel.Tab, BrowserSidebarDropContainer) -> BrowserChromeModel.Tab?,
    ) -> Self? {
        let originalTabs = Dictionary(snapshot.allTabs.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        // Dragged tabs take the target's terms; a folder's tabs move as they are.
        var moved: [String: BrowserChromeModel.Tab]?
        var movedChangesMore = false
        if case .tab = payload.primary {
            moved = [:]
            for id in payload.tabIDs {
                guard let old = originalTabs[id] else { continue }
                guard let transformed = transformTab(old, destination.container) else {
                    moved = nil
                    break
                }
                moved?[id] = transformed
                var arranged = transformed
                arranged.spaceID = old.spaceID
                arranged.placement = old.placement
                arranged.pinnedFolderID = old.pinnedFolderID
                arranged.pinnedSiblingRank = old.pinnedSiblingRank
                movedChangesMore = movedChangesMore || arranged != old
            }
        }
        guard let plan = coreSidebarMovePlan(
            layout: snapshot.sidebarLayout,
            drop: CoreSidebarDrop(
                primary: payload.primary.core,
                tabIds: Array(payload.tabIDs),
                container: destination.container.core,
                beforeItem: destination.beforeItem?.core,
            ),
            moved: moved.map { $0.values.map(\.sidebarCore) },
            movedChangesMore: movedChangesMore,
        ) else { return nil }
        let tabs = plan.tabs.compactMap { arrangement -> BrowserChromeModel.Tab? in
            guard var tab = moved?[arrangement.id] ?? originalTabs[arrangement.id] else { return nil }
            tab.spaceID = arrangement.spaceId
            tab.placement = BrowserTabPlacement(arrangement.placement)
            tab.pinnedFolderID = arrangement.pinnedFolderId
            tab.pinnedSiblingRank = arrangement.pinnedSiblingRank
            return tab
        }
        let details = Dictionary(snapshot.pinnedTabFolders.map { ($0.id, $0) }, uniquingKeysWith: { first, _ in first })
        let folders = plan.folders.compactMap { arrangement in details[arrangement.id]?.arranged(as: arrangement) }
        return Self(payload: payload, destination: destination, tabs: tabs, folders: folders)
    }
}

// MARK: - Core conversions

extension BrowserSidebarSnapshot {
    /// What the core's tree reads of the sidebar.
    var sidebarLayout: CoreSidebarLayout {
        CoreSidebarLayout(
            spaceIds: spaces.map(\.id),
            appTabIds: appTabs.map(\.id),
            tabs: allTabs.map(\.sidebarCore),
            folders: pinnedTabFolders.map(\.sidebarCore),
        )
    }
}

extension BrowserChromeModel.Tab {
    var sidebarCore: CoreSidebarTab {
        CoreSidebarTab(
            id: id,
            spaceId: spaceID,
            placement: placement.core,
            pinnedFolderId: pinnedFolderID,
            pinnedSiblingRank: pinnedSiblingRank,
        )
    }
}

extension BrowserChromeModel.PinnedTabFolder {
    var sidebarCore: CoreSidebarFolder {
        CoreSidebarFolder(
            id: id,
            spaceId: spaceID,
            parentFolderId: parentFolderID,
            isExpanded: isExpanded,
            pinnedSiblingRank: pinnedSiblingRank,
        )
    }

    /// This folder with the arrangement the core gives it.
    func arranged(as arrangement: CoreSidebarFolder) -> Self {
        var folder = self
        folder.spaceID = arrangement.spaceId
        folder.parentFolderID = arrangement.parentFolderId
        folder.isExpanded = arrangement.isExpanded
        folder.pinnedSiblingRank = arrangement.pinnedSiblingRank
        return folder
    }
}

extension BrowserSidebarDropContainer {
    init(_ core: CoreSidebarContainer) {
        let section: BrowserSidebarTabSection =
            switch core.section {
            case .app: .app
            case .spacePinned: .spacePinned
            case .temporary: .temporary
            }
        self.init(section: section, spaceID: core.spaceId, folderID: core.folderId)
    }

    var core: CoreSidebarContainer {
        let section: CoreSidebarSection =
            switch self.section {
            case .app: .app
            case .spacePinned: .spacePinned
            case .temporary: .temporary
            }
        return CoreSidebarContainer(section: section, spaceId: spaceID, folderId: folderID)
    }
}

extension BrowserSidebarItemID {
    init(_ core: CoreSidebarItem) {
        self =
            switch core {
            case .tab(let id): .tab(id)
            case .folder(let id): .folder(id)
            }
    }

    var core: CoreSidebarItem {
        switch self {
        case .tab(let id): .tab(id: id)
        case .folder(let id): .folder(id: id)
        }
    }
}
