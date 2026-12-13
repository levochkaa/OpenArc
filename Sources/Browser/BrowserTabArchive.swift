// BrowserTabArchive.swift

import Foundation

// MARK: - BrowserTabArchiveEntry

/// A profile-local recovery record. Restoring creates a new tab identity; the
/// original identity can remain permanently deleted in the sync protocol.
struct BrowserTabArchiveEntry: Codable, Equatable {
    // MARK: Internal

    let id: String
    /// The closed tab; for a deleted Space or folder, its first tab, which search and the icon read.
    let tab: BrowserTabSessionSnapshotTab
    let archivedAt: TimeInterval
    let title: String?
    /// How the entry came to the Archive; nil in entries kept before this was recorded.
    let closedBy: BrowserTabArchiveCloseKind?
    /// A deleted Space's or folder's contents, which come back together.
    let group: BrowserTabArchiveGroup?

    /// How the Archive's filter sorts it: an entry from before this was kept reads as closed by hand.
    var closeKind: BrowserTabArchiveCloseKind {
        .init(coreTabArchiveEntryCloseKind(entry: core))
    }

    init(
        id: String,
        tab: BrowserTabSessionSnapshotTab,
        archivedAt: TimeInterval,
        title: String? = nil,
        closedBy: BrowserTabArchiveCloseKind? = nil,
        group: BrowserTabArchiveGroup? = nil,
    ) {
        self.id = id
        self.tab = tab
        self.archivedAt = archivedAt
        self.title = title
        self.closedBy = closedBy
        self.group = group
    }

    func validate() throws {
        guard coreTabArchiveEntryIsValid(entry: core) else { throw BrowserTabArchiveError.invalidEntry }
    }

    /// The same entry with another copy of its tab.
    func replacingTab(_ tab: BrowserTabSessionSnapshotTab) -> Self {
        .init(id: id, tab: tab, archivedAt: archivedAt, title: title, closedBy: closedBy, group: group)
    }
}

// MARK: - BrowserTabArchiveCloseKind

enum BrowserTabArchiveCloseKind: String, Codable, CaseIterable {
    case manual
    case automatic
    case deletedContainer
}

// MARK: - BrowserTabArchiveGroup

/// A deleted Space or folder as the session had it: the record Archive's Restore and Undo bring back.
struct BrowserTabArchiveGroup: Codable, Equatable {
    enum Kind: String, Codable {
        case space
        case folder
    }

    let kind: Kind
    let title: String
    let systemImageName: String?
    let space: BrowserSpaceSessionSnapshot?
    let spaceIndex: Int?
    let folders: [BrowserPinnedTabFolderSessionSnapshot]
    let tabs: [BrowserTabSessionSnapshotTab]
    let splitGroups: [BrowserTabSplitGroupSessionSnapshot]?
}

// MARK: - BrowserTabArchiveCursor

struct BrowserTabArchiveCursor: Equatable {
    let archivedAt: TimeInterval
    let id: String
}

// MARK: - BrowserTabArchivePage

struct BrowserTabArchivePage: Equatable {
    let entries: [BrowserTabArchiveEntry]
    let nextCursor: BrowserTabArchiveCursor?
}

// MARK: - BrowserTabArchiveBoundary

/// The durable insertion high-water mark, captured before Clear confirmation.
/// Wall-clock adjustments and later insertions cannot widen this scope.
struct BrowserTabArchiveBoundary: Equatable {
    let insertionSequence: Int64
}

// MARK: - BrowserTabArchiveAction

enum BrowserTabArchiveAction: Codable, Equatable {
    case insert(BrowserTabArchiveEntry)
    case restore(archiveID: String, tabID: String)
}

// MARK: - BrowserTabArchiveStoring

protocol BrowserTabArchiveStoring {
    func loadArchiveEntry(id: String) throws -> BrowserTabArchiveEntry?
    func loadArchivePage(before: BrowserTabArchiveCursor?, limit: Int) throws -> BrowserTabArchivePage
    nonisolated(nonsending) func searchArchivePage(
        query: String, before: BrowserTabArchiveCursor?, limit: Int,
    ) async throws -> BrowserTabArchivePage
    nonisolated(nonsending) func archiveClearBoundary() async throws -> BrowserTabArchiveBoundary
    nonisolated(nonsending) func removeArchiveEntry(id: String) async throws -> Bool
    nonisolated(nonsending) func clearArchive(through boundary: BrowserTabArchiveBoundary) async throws -> Int
}

extension BrowserTabArchiveStoring {
    func loadArchivePage() throws -> BrowserTabArchivePage {
        try loadArchivePage(before: nil, limit: 50)
    }
}

// MARK: - BrowserTabArchiveError

enum BrowserTabArchiveError: Error, Equatable {
    case archiveAlreadyRestored
    case archiveIDConflict
    case entryMissing
    case invalidEntry
    case invalidTransition
    case invalidCursor
    case invalidLimit
    case invalidQuery
    case invalidBoundary
    case restoredTabIDNotFresh
    case unsupportedStore
    case requiresLocalWrite
}
