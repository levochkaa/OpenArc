// BrowserSharedLinkFollows.swift

import Foundation

// MARK: - BrowserSharedLinkFollow

/// A shared Space or folder someone added, and the pages its link held when
/// it was last read, to tell what its owner added or removed since.
struct BrowserSharedLinkFollow: Codable, Equatable {
    var shareID: String
    var spaceID: String
    var folderID: String?
    var urlStrings: [String]
}

// MARK: - BrowserSharedLinkFollows

/// Added shared Spaces and folders follow their links while OpenArc runs:
/// they are read again every 15 minutes, and what the owner added or removed
/// changes the person's copy. Pages the person added stay; a link that no
/// longer works stops being followed.
@MainActor final class BrowserSharedLinkFollows {
    struct Changes: Equatable {
        var added: [BrowserShareItem]
        var removedURLStrings: Set<String>
    }

    static let shared = BrowserSharedLinkFollows()

    private static let key = "browser.followedShares"

    private(set) var follows: [BrowserSharedLinkFollow]

    private let defaults: UserDefaults
    private var isUpdating = false

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.follows = defaults.data(forKey: Self.key)
            .flatMap { try? JSONDecoder().decode([BrowserSharedLinkFollow].self, from: $0) } ?? []
    }

    /// The tabs of a link's content, depth first.
    static func tabs(of content: BrowserSharedContent) -> [BrowserShareItem] {
        content.items.filter { $0.kind == .tab && !($0.urlString ?? "").isEmpty }
    }

    /// What the owner changed since the last read: pages new to the link and
    /// not already in the copy, and pages gone from the link.
    static func changes(known: [String], shared: [BrowserShareItem], local: Set<String>) -> Changes {
        let knownSet = Set(known)
        var seen = Set<String>()
        let added = shared.filter { item in
            guard let url = item.urlString, !knownSet.contains(url), !local.contains(url) else { return false }
            return seen.insert(url).inserted
        }
        let sharedURLs = Set(shared.compactMap(\.urlString))
        return Changes(added: added, removedURLStrings: knownSet.subtracting(sharedURLs))
    }

    func follow(shareID: String, spaceID: String, folderID: String?, content: BrowserSharedContent) {
        follows.removeAll { $0.spaceID == spaceID && $0.folderID == folderID }
        follows.append(BrowserSharedLinkFollow(
            shareID: shareID,
            spaceID: spaceID,
            folderID: folderID,
            urlStrings: Self.tabs(of: content).compactMap(\.urlString),
        ))
        persist()
    }

    /// Reads every followed link of this window's profile and applies its owner's changes.
    func update(model: BrowserChromeModel, store: BrowserShareStore) async {
        guard !isUpdating, store.canRead else { return }
        isUpdating = true
        defer { isUpdating = false }
        for follow in follows {
            // Another profile's Space, or one deleted since: left for its own window.
            guard let local = model.sharedContainerURLStrings(spaceID: follow.spaceID, folderID: follow.folderID)
            else { continue }
            let content: BrowserSharedContent
            do {
                content = try await store.content(id: follow.shareID)
            } catch BrowserShareError.notFound {
                follows.removeAll { $0 == follow }
                persist()
                continue
            } catch {
                continue
            }
            let shared = Self.tabs(of: content)
            let changes = Self.changes(known: follow.urlStrings, shared: shared, local: local)
            if !changes.added.isEmpty || !changes.removedURLStrings.isEmpty {
                model.applySharedLinkChanges(
                    added: changes.added.compactMap { item in item.urlString.map { (item.title, $0) } },
                    removedURLStrings: changes.removedURLStrings,
                    spaceID: follow.spaceID,
                    folderID: follow.folderID,
                )
            }
            if let index = follows.firstIndex(of: follow) {
                follows[index].urlStrings = shared.compactMap(\.urlString)
                persist()
            }
        }
    }

    private func persist() {
        if let data = try? JSONEncoder().encode(follows) {
            defaults.set(data, forKey: Self.key)
        }
    }
}
