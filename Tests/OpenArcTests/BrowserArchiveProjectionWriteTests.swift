// BrowserArchiveProjectionWriteTests.swift

import Foundation
import Testing

// MARK: - BrowserArchiveProjectionWriteTests

@Suite(.serialized) @MainActor struct BrowserArchiveProjectionWriteTests {
    @Test func normalizationBytesCountTowardTheSameBoundedFailureBufferAction() throws {
        let snapshot = BrowserTabSessionSnapshot(tabs: [])
        let entry = BrowserTabArchiveEntry(
            id: "archive-a", tab: .init(id: "a", urlString: "https://example.com/a"), archivedAt: 1,
        )
        let ordinary = BrowserSessionWrite(
            snapshot: snapshot,
            origin: .local(syncMove: nil),
            archiveAction: .insert(entry),
        )
        let projection = BrowserTabSessionSnapshot(tabs: [entry.tab])
        let normalized = BrowserSessionWrite(
            snapshot: snapshot, origin: ordinary.origin, archiveAction: ordinary.archiveAction,
            archiveProjectionSnapshot: projection,
        )
        let encoder = JSONEncoder()
        let originalBytes = try encoder.encode(snapshot).count + encoder.encode(BrowserTabArchiveAction.insert(entry))
            .count
        let allBytes = try originalBytes + encoder.encode(projection).count
        var ordinaryBuffer = BrowserSessionWriteBuffer(maximumBytes: originalBytes)
        let ordinaryAccepted = ordinaryBuffer.append(ordinary)
        #expect(ordinaryAccepted && ordinaryBuffer.encodedBytes == originalBytes)
        var tooSmall = BrowserSessionWriteBuffer(maximumBytes: originalBytes)
        let normalizedAccepted = tooSmall.append(normalized)
        #expect(!normalizedAccepted && tooSmall.writes.isEmpty)
        #expect(tooSmall.failure?.reason == .bufferLimitExceeded)
        var exact = BrowserSessionWriteBuffer(maximumBytes: allBytes)
        let exactAccepted = exact.append(normalized)
        #expect(exactAccepted && exact.writes == [normalized] && exact.encodedBytes == allBytes)
        let duplicateAccepted = exact.append(normalized)
        #expect(duplicateAccepted && exact.writes.count == 1 && exact.encodedBytes == allBytes)
    }
}

private func archiveProjectionSnapshot(
    _ snapshot: BrowserTabSessionSnapshot, tabs: [BrowserTabSessionSnapshotTab],
) -> BrowserTabSessionSnapshot {
    .init(version: snapshot.version, spaces: snapshot.spaces, pinnedTabFolders: snapshot.pinnedTabFolders, tabs: tabs)
}
