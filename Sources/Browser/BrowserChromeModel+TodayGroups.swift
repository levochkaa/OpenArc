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
        let today = todayTabs(inSpaceID: spaceID)
        let chosen = Set(tabIDs)
        let members = tabIDs.compactMap { id in today.first { $0.id == id } }
        guard let first = today.firstIndex(where: { chosen.contains($0.id) }), !members.isEmpty else { return nil }
        let syncIDs = Set(members.map(\.syncID))
        // Tabs leave the groups they were in.
        for index in todayGroups.indices {
            todayGroups[index].tabSyncIDs.removeAll { syncIDs.contains($0) }
        }
        var order = today.filter { !chosen.contains($0.id) }.map(\.id)
        let insertion = today[..<first].count { !chosen.contains($0.id) }
        order.insert(contentsOf: members.map(\.id), at: insertion)
        reorderTodayTabs(order, inSpaceID: spaceID, undoActionName: BrowserStrings.pinnedTabFolderNewAction)
        let folder = BrowserTodayGroup(
            id: UUID().uuidString,
            spaceID: spaceID,
            title: title,
            tabSyncIDs: members.map(\.syncID),
            isFolder: true,
        )
        todayGroups = todayGroups.filter { !$0.tabSyncIDs.isEmpty } + [folder]
        saveTodayGroups()
        return folder.id
    }

    /// Moves a Today tab to the end of a Today folder of its Space.
    func moveTabToTodayFolder(tabID: String, folderID: String) {
        guard let tab = tabs.first(where: { $0.id == tabID && $0.placement == .temporary }),
              let folderIndex = todayGroups.firstIndex(where: { $0.id == folderID && $0.spaceID == tab.spaceID })
        else { return }
        for index in todayGroups.indices {
            todayGroups[index].tabSyncIDs.removeAll { $0 == tab.syncID }
        }
        let members = Set(todayGroups[folderIndex].tabSyncIDs)
        var order = todayTabs(inSpaceID: tab.spaceID).filter { $0.id != tabID }
        let last = order.lastIndex { members.contains($0.syncID) } ?? -1
        order.insert(tab, at: last + 1)
        todayGroups[folderIndex].tabSyncIDs.append(tab.syncID)
        todayGroups[folderIndex].isCollapsed = false
        reorderTodayTabs(order.map(\.id), inSpaceID: tab.spaceID, undoActionName: BrowserStrings.tabMoveToFolderAction)
        todayGroups = todayGroups.filter { !$0.tabSyncIDs.isEmpty }
        saveTodayGroups()
    }

    /// Takes a tab out of its Today group; it goes right below the group.
    func removeTabFromTodayGroup(tabID: String) {
        guard let tab = tabs.first(where: { $0.id == tabID && $0.placement == .temporary }),
              let groupIndex = todayGroups.firstIndex(where: { $0.tabSyncIDs.contains(tab.syncID) })
        else { return }
        let members = Set(todayGroups[groupIndex].tabSyncIDs)
        var order = todayTabs(inSpaceID: tab.spaceID).filter { $0.id != tabID }
        let last = order.lastIndex { members.contains($0.syncID) } ?? -1
        order.insert(tab, at: last + 1)
        todayGroups[groupIndex].tabSyncIDs.removeAll { $0 == tab.syncID }
        reorderTodayTabs(order.map(\.id), inSpaceID: tab.spaceID, undoActionName: BrowserStrings.tabRemoveFromFolderAction)
        todayGroups = todayGroups.filter { !$0.tabSyncIDs.isEmpty }
        saveTodayGroups()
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
        var todayBySpace = [String: [Tab]]()
        for tab in tabs where tab.placement == .temporary {
            todayBySpace[tab.spaceID, default: []].append(tab)
        }
        var oldBySpace = [String: [String]]()
        for tab in previous where tab.placement == .temporary {
            oldBySpace[tab.spaceID, default: []].append(tab.syncID)
        }
        var updated = todayGroups
        for index in updated.indices {
            let today = todayBySpace[updated[index].spaceID] ?? []
            let present = Set(today.map(\.syncID))
            updated[index].tabSyncIDs = updated[index].tabSyncIDs.filter { present.contains($0) }
            guard updated[index].showsAsFolder else { continue }
            let order = today.map(\.syncID)
            let moved = BrowserTodayGroupOrder.movedSyncIDs(
                from: oldBySpace[updated[index].spaceID] ?? order,
                to: order,
            )
            updated[index].tabSyncIDs = BrowserTodayGroupOrder.folderMembers(
                updated[index].tabSyncIDs,
                order: order,
                moved: moved,
                otherGroupMembers: Set(updated.enumerated()
                    .filter { $0.offset != index }
                    .flatMap(\.element.tabSyncIDs)),
            )
        }
        // A tab that joined a folder leaves the group it was in.
        for index in updated.indices where updated[index].showsAsFolder {
            let members = Set(updated[index].tabSyncIDs)
            for other in updated.indices where other != index {
                updated[other].tabSyncIDs.removeAll { members.contains($0) }
            }
        }
        updated.removeAll { $0.tabSyncIDs.isEmpty }
        guard updated != todayGroups else { return }
        todayGroups = updated
        saveTodayGroups()
    }

    func loadTodayGroups() {
        guard windowMode.persistsSession,
              let data = UserDefaults.standard.data(forKey: todayGroupsKey),
              let groups = try? JSONDecoder().decode([BrowserTodayGroup].self, from: data)
        else { return }
        todayGroups = groups
    }

    func saveTodayGroups() {
        guard windowMode.persistsSession else { return }
        if todayGroups.isEmpty {
            UserDefaults.standard.removeObject(forKey: todayGroupsKey)
        } else {
            UserDefaults.standard.set(try? JSONEncoder().encode(todayGroups), forKey: todayGroupsKey)
        }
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
        let oldIndex = Dictionary(old.enumerated().map { ($0.element, $0.offset) }, uniquingKeysWith: { first, _ in first })
        let sequence = new.compactMap { id in oldIndex[id].map { (id, $0) } }
        // Longest increasing subsequence of old positions, by patience sorting.
        var tails = [Int]()
        var tailIndex = [Int]()
        var parent = [Int](repeating: -1, count: sequence.count)
        for (position, element) in sequence.enumerated() {
            var low = 0
            var high = tails.count
            while low < high {
                let middle = (low + high) / 2
                if tails[middle] < element.1 {
                    low = middle + 1
                } else {
                    high = middle
                }
            }
            if low > 0 {
                parent[position] = tailIndex[low - 1]
            }
            if low == tails.count {
                tails.append(element.1)
                tailIndex.append(position)
            } else {
                tails[low] = element.1
                tailIndex[low] = position
            }
        }
        var kept = Set<String>()
        var cursor = tailIndex.last ?? -1
        while cursor >= 0 {
            kept.insert(sequence[cursor].0)
            cursor = parent[cursor]
        }
        // Tabs new to Today did not move; they arrived.
        return Set(sequence.map(\.0)).subtracting(kept)
    }

    /// A folder's members after a reordering: a moved tab between two members
    /// joins, a moved member away from the others leaves, and what is still
    /// apart keeps only the longest run.
    static func folderMembers(
        _ members: [String],
        order: [String],
        moved: Set<String>,
        otherGroupMembers: Set<String>,
    ) -> [String] {
        var inFolder = Set(members)
        guard !inFolder.isEmpty else { return [] }
        for (index, id) in order.enumerated() where moved.contains(id) {
            let before = order[..<index].last { !moved.contains($0) || inFolder.contains($0) }
            let after = order[(index + 1)...].first { !moved.contains($0) || inFolder.contains($0) }
            let between = before.map(inFolder.contains) == true && after.map(inFolder.contains) == true
            if inFolder.contains(id) {
                let touches = (index > 0 && inFolder.contains(order[index - 1]))
                    || (index + 1 < order.count && inFolder.contains(order[index + 1]))
                if !touches {
                    inFolder.remove(id)
                }
            } else if between, !otherGroupMembers.contains(id) || moved.contains(id) {
                inFolder.insert(id)
            }
        }
        // The longest run of members stays; the rest leave.
        var best = (start: 0, length: 0)
        var start = 0
        var length = 0
        for (index, id) in order.enumerated() {
            if inFolder.contains(id) {
                if length == 0 {
                    start = index
                }
                length += 1
                if length > best.length {
                    best = (start, length)
                }
            } else {
                length = 0
            }
        }
        return Array(order[best.start ..< best.start + best.length])
    }
}
