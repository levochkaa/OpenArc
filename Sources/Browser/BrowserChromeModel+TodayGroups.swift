// BrowserChromeModel+TodayGroups.swift

import Foundation

// MARK: - BrowserTodayGroup

/// A group Tidy Tabs made of a Space's Today tabs: a heading over its tabs.
/// Tabs are kept by their sync IDs, which last across launches.
struct BrowserTodayGroup: Codable, Equatable, Identifiable {
    let id: String
    var spaceID: String
    var title: String
    var tabSyncIDs: [String]
}

// MARK: - BrowserChromeModel + Today groups

extension BrowserChromeModel {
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

    /// Takes the heading away; the tabs stay where they are.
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

    /// Drops tabs that left Today or closed, and groups left empty.
    func pruneTodayGroups() {
        guard !todayGroups.isEmpty, !isRestoringSession else { return }
        var syncIDsBySpace = [String: Set<String>]()
        for tab in tabs where tab.placement == .temporary {
            syncIDsBySpace[tab.spaceID, default: []].insert(tab.syncID)
        }
        let pruned = todayGroups.compactMap { group -> BrowserTodayGroup? in
            var group = group
            let present = syncIDsBySpace[group.spaceID] ?? []
            group.tabSyncIDs = group.tabSyncIDs.filter { present.contains($0) }
            return group.tabSyncIDs.isEmpty ? nil : group
        }
        guard pruned != todayGroups else { return }
        todayGroups = pruned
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
