// BrowserSyncExpiryRecovery.swift

import Foundation

// MARK: - BrowserSyncAutoArchiveData

/// Immutable server recovery, independent from the permanently deleted identity.
struct BrowserSyncAutoArchiveData: Codable, Equatable {
    // MARK: Internal

    let archivedAt: String
    let sourceServerSeq: Int
    let tab: BrowserSyncEventTabData

    /// The archive entry this recovery copy gives, named `id` (`sync::expiry`).
    func entry(event: BrowserSyncEvent, id: String) throws -> BrowserTabArchiveEntry {
        do {
            return try .init(coreSyncExpiryArchiveEntry(recovery: core, event: event.core, id: id))
        } catch is CoreSyncError {
            throw BrowserSyncOutboxError.invalidEvent
        }
    }
}

// MARK: - BrowserSyncExpiryRecovery

/// Recover content from immutable pending writes even if an older binary has
/// already hidden the tab with a tombstone. This never changes live projection.
enum BrowserSyncExpiryRecovery {
    static func localEntries(
        canonical: BrowserTabArchiveEntry, pending: [BrowserSyncQueuedMutation],
        local: BrowserTabSessionSnapshot?,
    ) -> [BrowserTabArchiveEntry] {
        coreSyncExpiryLocalEntries(canonical: canonical.core, pending: pending.map(\.core), local: local?.core)
            .map(BrowserTabArchiveEntry.init)
    }
}
