// BrowserTabIconTests.swift

import AppKit
import Testing

// MARK: - BrowserTabIconTests

@Suite(.serialized)
@MainActor struct BrowserTabIconTests {
    @Test func tabIconsSurviveTheStoreButNotEquality() throws {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent("TabIcons-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: directory) }
        let databaseURL = directory.appendingPathComponent("session.sqlite")
        let snapshot = BrowserTabSessionSnapshot(
            spaces: [.init(id: "s", title: "Space", systemImageName: "star")],
            tabs: [
                .init(
                    id: "a",
                    urlString: "https://a.example",
                    placement: .spacePinned,
                    spaceID: "s",
                    systemImageName: "leaf",
                ),
                .init(id: "b", urlString: "https://b.example", spaceID: "s"),
            ],
        )
        do {
            let store = try BrowserSQLiteSessionStore(databaseURL: databaseURL)
            store.saveSnapshot(snapshot)
        }
        let reopened = try BrowserSQLiteSessionStore(databaseURL: databaseURL)
        let tabs = try #require(reopened.loadSnapshot()?.tabs)
        #expect(tabs.map(\.systemImageName) == ["leaf", nil])
        #expect(
            BrowserTabSessionSnapshotTab(id: "a", urlString: "https://a.example", systemImageName: "leaf")
                == BrowserTabSessionSnapshotTab(id: "a", urlString: "https://a.example"),
            "Icons are local, so sync and archive checks ignore them",
        )
    }

    @Test func anIconOnlyChangeIsNotDroppedAsADuplicateWrite() {
        func write(_ icon: String?) -> BrowserSessionWrite {
            BrowserSessionWrite(
                snapshot: .init(tabs: [.init(id: "a", urlString: "https://a.example", systemImageName: icon)]),
                origin: .local(syncMove: nil),
            )
        }
        var buffer = BrowserSessionWriteBuffer()
        let accepted = [buffer.append(write(nil)), buffer.append(write("leaf")), buffer.append(write("leaf"))]
        #expect(accepted == [true, true, true])
        #expect(buffer.writes.map { $0.snapshot.tabs.first?.systemImageName } == [nil, "leaf"])
    }
}

// MARK: - BrowserExpiryRecoveryIconTests

@Test func archiveEntriesRecoveredFromThisDeviceKeepItsIcon() {
    let canonical = BrowserTabArchiveEntry(
        id: "entry",
        tab: .init(id: "a", urlString: "https://a.example/old", spaceID: "s", lastActivityTimestamp: 100),
        archivedAt: 200,
        title: "Old",
    )
    let local = BrowserTabSessionSnapshot(tabs: [.init(
        id: "a",
        urlString: "https://a.example/new",
        spaceID: "s",
        systemImageName: "leaf",
    )])
    let entries = BrowserSyncExpiryRecovery.localEntries(canonical: canonical, pending: [], local: local)
    #expect(!entries.isEmpty && entries.allSatisfy { $0.tab.systemImageName == "leaf" })
}
