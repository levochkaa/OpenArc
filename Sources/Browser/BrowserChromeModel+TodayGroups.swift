// BrowserChromeModel+TodayGroups.swift

import Foundation

// MARK: - BrowserTodayGroup

/// Today tabs held together: under a heading, as Tidy Tabs makes them, or in
/// a folder that opens and closes. Tabs are kept by their sync IDs, which last
/// across launches, and stay next to each other in Today.
struct BrowserTodayGroup: Codable, Equatable, Identifiable {
    let id: String
    var spaceID: String
    var title: String
    var tabSyncIDs: [String]
    /// A folder row instead of a heading; nil in groups saved before folders.
    var isFolder: Bool?
    /// A closed folder shows only its row and its shown tab.
    var isCollapsed: Bool?

    var showsAsFolder: Bool { isFolder == true }
    var isExpanded: Bool { isCollapsed != true }
}

/// The rules and the stored format live in the Rust core (`today_groups`, docs/rust-core.md).
extension BrowserTodayGroup {
    init(_ core: CoreTodayGroup) {
        self.init(
            id: core.id, spaceID: core.spaceId, title: core.title, tabSyncIDs: core.tabSyncIds, isFolder: core.isFolder,
            isCollapsed: core.isCollapsed,
        )
    }

    var core: CoreTodayGroup {
        .init(
            id: id, spaceId: spaceID, title: title, tabSyncIds: tabSyncIDs, isFolder: isFolder,
            isCollapsed: isCollapsed,
        )
    }
}

// MARK: - BrowserChromeModel + Today groups

extension BrowserChromeModel {
    /// The prefix that tells a Today folder's sidebar row from a pinned folder's.
    static let todayFolderRowPrefix = "today:"

    /// Today folders and groups live in windows that keep a session.
    var supportsTodayFolders: Bool { windowMode.persistsSession && supportsSpaces }

    /// A Space's Today tabs, in sidebar order.
    func todayTabs(inSpaceID spaceID: String) -> [Tab] {
        tabs.filter { $0.spaceID == spaceID && $0.placement == .temporary }
    }

    /// The group of each Today tab of a Space that is in one, by tab ID.
    func todayGroupsByTabID(inSpaceID spaceID: String) -> [String: BrowserTodayGroup] {
        let groups = todayGroups.filter { $0.spaceID == spaceID }
        guard !groups.isEmpty else { return [:] }
        var groupBySyncID = [String: BrowserTodayGroup]()
        for group in groups {
            for syncID in group.tabSyncIDs {
                groupBySyncID[syncID] = group
            }
        }
        var result = [String: BrowserTodayGroup]()
        for tab in tabs where tab.spaceID == spaceID && tab.placement == .temporary {
            if let group = groupBySyncID[tab.syncID] {
                result[tab.id] = group
            }
        }
        return result
    }

    /// The Space's Today folders, in sidebar order.
    func todayFolders(inSpaceID spaceID: String) -> [BrowserTodayGroup] {
        let byTab = todayGroupsByTabID(inSpaceID: spaceID)
        var seen = Set<String>()
        return todayTabs(inSpaceID: spaceID).compactMap { tab in
            guard let group = byTab[tab.id], group.showsAsFolder, seen.insert(group.id).inserted else { return nil }
            return group
        }
    }

    /// A folder in Today with the given tabs, where the first of them was;
    /// answers the folder's ID.
    @discardableResult func createTodayFolder(
        title: String = BrowserStrings.pinnedTabFolderDefaultTitle,
        tabIDs: [String],
        inSpaceID spaceID: String,
    ) -> String? {
        guard let plan = coreTodayFolderCreated(
            groups: todayGroups.map(\.core), today: todayTabs(inSpaceID: spaceID).map(\.coreToday), tabIds: tabIDs,
        ) else { return nil }
        // Tabs leave the groups they were in.
        todayGroups = plan.edit.groups.map(BrowserTodayGroup.init)
        reorderTodayTabs(plan.edit.order, inSpaceID: spaceID, undoActionName: BrowserStrings.pinnedTabFolderNewAction)
        let folder = BrowserTodayGroup(
            id: UUID().uuidString,
            spaceID: spaceID,
            title: title,
            tabSyncIDs: plan.memberSyncIds,
            isFolder: true,
        )
        todayGroups = todayGroups.filter { !$0.tabSyncIDs.isEmpty } + [folder]
        saveTodayGroups()
        return folder.id
    }

    /// Moves a Today tab to the end of a Today folder of its Space.
    func moveTabToTodayFolder(tabID: String, folderID: String) {
        guard let tab = tabs.first(where: { $0.id == tabID && $0.placement == .temporary }),
              let edit = coreTodayTabMovedToFolder(
                  groups: todayGroups.map(\.core), today: allTodayTabs, tabId: tabID, folderId: folderID,
              )
        else { return }
        applyTodayGroupEdit(edit, inSpaceID: tab.spaceID, undoActionName: BrowserStrings.tabMoveToFolderAction)
    }

    /// Takes a tab out of its Today group; it goes right below the group.
    func removeTabFromTodayGroup(tabID: String) {
        guard let tab = tabs.first(where: { $0.id == tabID && $0.placement == .temporary }),
              let edit = coreTodayTabRemovedFromGroup(
                  groups: todayGroups.map(\.core),
                  today: allTodayTabs,
                  tabId: tabID,
              )
        else { return }
        applyTodayGroupEdit(edit, inSpaceID: tab.spaceID, undoActionName: BrowserStrings.tabRemoveFromFolderAction)
    }

    func toggleTodayFolderExpanded(id: String) {
        guard let index = todayGroups.firstIndex(where: { $0.id == id }) else { return }
        todayGroups[index].isCollapsed = todayGroups[index].isExpanded
        saveTodayGroups()
    }

    /// Takes the heading or folder away; the tabs stay where they are.
    func ungroupTodayGroup(id: String) {
        todayGroups.removeAll { $0.id == id }
        saveTodayGroups()
    }

    func renameTodayGroup(id: String, title: String) {
        let trimmed = title.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, let index = todayGroups.firstIndex(where: { $0.id == id }) else { return }
        todayGroups[index].title = trimmed
        saveTodayGroups()
    }

    /// Archives the group's tabs, as Clear does for Today.
    func archiveTodayGroup(id: String) {
        guard let group = todayGroups.first(where: { $0.id == id }) else { return }
        let syncIDs = Set(group.tabSyncIDs)
        let ids = tabs.filter { $0.placement == .temporary && syncIDs.contains($0.syncID) }.map(\.id)
        for tabID in ids {
            closeTab(id: tabID)
        }
    }

    /// Keeps groups true to Today after a change: tabs that left Today or
    /// closed go, empty groups go, and a folder follows drags. A tab dragged
    /// out of a folder leaves it; one dropped between two of its tabs joins.
    func pruneTodayGroups(previous: [Tab] = []) {
        guard !todayGroups.isEmpty, !isRestoringSession else { return }
        let today = Self.todaySpaces(tabs)
        let before = Self.todaySpaces(previous)
        guard let pruned = coreTodayGroupsPruned(
            groups: todayGroups.map(\.core), today: today, previous: before == today ? nil : before,
        ) else { return }
        todayGroups = pruned.map(BrowserTodayGroup.init)
        saveTodayGroups()
    }

    func loadTodayGroups() {
        guard windowMode.persistsSession,
              let data = UserDefaults.standard.data(forKey: todayGroupsKey),
              let groups = coreTodayGroupsRead(data: data)
        else { return }
        todayGroups = groups.map(BrowserTodayGroup.init)
    }

    func saveTodayGroups() {
        guard windowMode.persistsSession else { return }
        if todayGroups.isEmpty {
            UserDefaults.standard.removeObject(forKey: todayGroupsKey)
        } else {
            UserDefaults.standard.set(coreTodayGroupsWrite(groups: todayGroups.map(\.core)), forKey: todayGroupsKey)
        }
    }

    /// Every Today tab, in sidebar order.
    private var allTodayTabs: [CoreTodayTab] {
        tabs.filter { $0.placement == .temporary }.map(\.coreToday)
    }

    /// The Spaces' Today tabs by sync ID, in sidebar order.
    private static func todaySpaces(_ tabs: [Tab]) -> [CoreTodaySpace] {
        var order = [String]()
        var bySpace = [String: [String]]()
        for tab in tabs where tab.placement == .temporary {
            if bySpace[tab.spaceID] == nil {
                order.append(tab.spaceID)
            }
            bySpace[tab.spaceID, default: []].append(tab.syncID)
        }
        return order.map { CoreTodaySpace(spaceId: $0, syncIds: bySpace[$0] ?? []) }
    }

    /// Takes the edit's groups, puts the Space's Today tabs in its order, and drops groups left empty.
    private func applyTodayGroupEdit(_ edit: CoreTodayGroupEdit, inSpaceID spaceID: String, undoActionName: String) {
        todayGroups = edit.groups.map(BrowserTodayGroup.init)
        reorderTodayTabs(edit.order, inSpaceID: spaceID, undoActionName: undoActionName)
        todayGroups = todayGroups.filter { !$0.tabSyncIDs.isEmpty }
        saveTodayGroups()
    }

    private var todayGroupsKey: String {
        // A test copy with its own runtime suffix keeps its groups apart.
        let suffix = BrowserRuntimeIdentity.suffix(arguments: CommandLine.arguments).map { ".\($0)" } ?? ""
        return "browser.max.todayGroups.\(profile.id)\(suffix)"
    }
}

// MARK: - BrowserTodayGroupOrder

/// How a Today folder follows a reordering of Today.
enum BrowserTodayGroupOrder {
    /// The tabs a reordering moved: all but the longest run kept in the old order.
    static func movedSyncIDs(from old: [String], to new: [String]) -> Set<String> {
        Set(coreTodayMovedSyncIds(oldOrder: old, newOrder: new))
    }

    /// A folder's members after a reordering: a moved tab between two members
    /// joins, a moved member away from the others leaves, and what is still
    /// apart keeps only the longest run.
    static func folderMembers(
        _ members: [String], order: [String], moved: Set<String>, otherGroupMembers: Set<String>,
    ) -> [String] {
        coreTodayFolderMembers(
            members: members, order: order, moved: Array(moved), otherGroupMembers: Array(otherGroupMembers),
        )
    }
}

private extension BrowserChromeModel.Tab {
    var coreToday: CoreTodayTab { .init(id: id, syncId: syncID, spaceId: spaceID) }
}
