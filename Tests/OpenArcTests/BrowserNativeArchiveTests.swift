// BrowserNativeArchiveTests.swift

import AppKit
import GRDB
import Testing

// MARK: - BrowserNativeArchiveTests

@Suite(.serialized) @MainActor struct BrowserNativeArchiveTests {
    @Test(arguments: [false, true])
    func restoreSmallWindowConsumesOnlyItsOwnLiveArchiveEntry(deleted: Bool) async throws {
        try await withNativeArchive { f in
            let url = "https://closed.example/small"
            let revision = f.model.archiveRevision
            f.driver.onLittleWindowClosed?(
                .init(urlString: url, title: "Closed panel", sourceSpaceID: "work", profileCachePath: nil),
                true,
            )
            try await nativeArchiveWait { f.model.archiveRevision > revision }
            let entry = try #require(try f.store.loadArchivePage().entries.first { $0.tab.urlString == url })
            if deleted {
                #expect(await f.model.deleteArchivedTab(id: entry.id))
            }
            #expect(f.model.restoreLastClosedTab())
            try await nativeArchiveWait { !f.model.undoManager.isTabTransitionPending }
            #expect(f.driver.littleWindowURLs == (deleted ? [] : [url]))
            #expect(try f.store.loadArchiveEntry(id: entry.id) == nil)
            #expect(try f.store.loadArchivePage().entries.count == f.entries.count)
        }
    }

    @Test(arguments: [false, true]) func aSmallWindowCanRetryWhenTheDatabaseOrPageFails(database: Bool) async throws {
        try await withNativeArchive { f in
            let url = "https://closed.example/retry"
            if database {
                try f
                    .sql(
                        "CREATE TRIGGER fail_remove BEFORE DELETE ON browser_tab_archive BEGIN SELECT RAISE(ABORT, 'injected'); END",
                    )
            }
            f.driver.smallWindowCanOpen = database
            f.driver.onLittleWindowClosed?(
                .init(urlString: url, title: "Retry", sourceSpaceID: "work", profileCachePath: "Profile 2"),
                true,
            )
            // Even an immediate Undo must wait for the insert before attempting to consume it.
            #expect(f.model.restoreLastClosedTab())
            try await nativeArchiveWait { !f.model.undoManager.isTabTransitionPending }
            #expect(f.driver.littleWindowURLs.isEmpty)
            let entry = try #require(try f.store.loadArchivePage().entries.first { $0.tab.urlString == url })
            if database {
                try f.sql("DROP TRIGGER fail_remove")
            }
            f.driver.smallWindowCanOpen = true
            #expect(f.model.restoreLastClosedTab())
            try await nativeArchiveWait { !f.model.undoManager.isTabTransitionPending }
            #expect(f.driver.littleWindowURLs == [url])
            #expect(f.driver.restoredSmallWindow?.profileCachePath == "Profile 2")
            #expect(f.driver.restoredSmallWindow?.sourceSpaceID == "work")
            #expect(try f.store.loadArchiveEntry(id: entry.id) == nil)
        }
    }

    @Test func matchingAddressesDoNotShareAnUndoEntryOrOverrideASiteProfile() async throws {
        try await withNativeArchive { f in
            let url = "https://closed.example/same"
            for title in ["Earlier", "Later"] {
                let revision = f.model.archiveRevision
                f.driver.onLittleWindowClosed?(
                    .init(urlString: url, title: title, sourceSpaceID: "work", profileCachePath: "Profile 1"),
                    true,
                )
                try await nativeArchiveWait { f.model.archiveRevision > revision }
            }
            #expect(f.model.restoreLastClosedTab())
            try await nativeArchiveWait { !f.model.undoManager.isTabTransitionPending }
            #expect(f.driver.restoredSmallWindow?.title == "Later")
            f.driver.smallWindowProfileCachePath = { _ in "Profile 2" }
            #expect(f.model.restoreLastClosedTab())
            try await nativeArchiveWait { !f.model.undoManager.isTabTransitionPending }
            #expect(f.driver.littleWindowURLs == [url])
            let remaining = try f.store.loadArchivePage().entries.filter { $0.tab.urlString == url }
            #expect(remaining.map(\.title) == ["Earlier"])
        }
    }

    @Test func aSmallWindowKeepsItsOriginalSpaceWhenTheSelectionChanges() async throws {
        try await withNativeArchive { f in
            let url = "https://closed.example/last"
            let spaces = try #require(f.driver.peekSpaces?())
            let original = try #require(spaces.first(where: \.isSelected)?.id)
            f.model.createNewSpace()
            #expect(f.model.selectedSpaceID != original)
            let revision = f.model.archiveRevision
            f.driver.onLittleWindowClosed?(
                .init(urlString: url, title: "Last page", sourceSpaceID: original, profileCachePath: nil),
                false,
            )
            try await nativeArchiveWait { f.model.archiveRevision > revision }
            let entries = try f.store.loadArchivePage().entries
            let entry = try #require(entries.first { $0.tab.urlString == url })
            #expect(entry.tab.spaceID == original)
            #expect(entry.title == "Last page")
        }
    }
}

// MARK: - NativeArchiveLoadGate

@MainActor private final class NativeArchiveLoadGate {
    // MARK: Internal

    private(set) var queries = [String]()
    private(set) var cursors = [BrowserTabArchiveCursor?]()

    // MARK: Private

    private var held = [(String, CheckedContinuation<BrowserTabArchivePage, any Error>)]()

    func load(_ query: String, _ cursor: BrowserTabArchiveCursor?, _: Int) async throws -> BrowserTabArchivePage {
        queries.append(query)
        cursors.append(cursor)
        return try await withCheckedThrowingContinuation { held.append((query, $0)) }
    }

    func complete(_ query: String, page: BrowserTabArchivePage) {
        guard let index = held.firstIndex(where: { $0.0 == query }) else { return }
        held.remove(at: index).1.resume(returning: page)
    }

    func completeAll(page: BrowserTabArchivePage) {
        let pending = held
        held.removeAll()
        pending.forEach { $0.1.resume(returning: page) }
    }
}

// MARK: - NativeArchiveAlerts

@MainActor private final class NativeArchiveAlerts {
    // MARK: Internal

    private(set) var alert: BrowserAlert?

    // MARK: Private

    private var completion: (@MainActor (NSApplication.ModalResponse) -> Void)?

    func present(_ alert: BrowserAlert, completion: @escaping @MainActor (NSApplication.ModalResponse) -> Void) {
        self.alert = alert
        self.completion = completion
    }

    func respond(_ response: NSApplication.ModalResponse) {
        let callback = completion
        alert = nil
        completion = nil
        callback?(response)
    }
}

/// Waits up to 10 s by the clock, so a busy machine that stretches each sleep
/// does not fail the test.
@MainActor private func nativeArchiveWait(_ predicate: @MainActor () -> Bool) async throws {
    let deadline = ContinuousClock.now + .seconds(10)
    while ContinuousClock.now < deadline {
        if predicate() {
            return
        }
        try await Task.sleep(for: .milliseconds(10))
    }
    if predicate() {
        return
    }
    Issue.record("Native Archive did not reach the expected state")
    throw NativeArchiveTestError.timeout
}

// MARK: - NativeArchiveTestError

private enum NativeArchiveTestError: Error { case timeout }

@MainActor private func withNativeArchive(
    ready: Bool = true,
    _ body: @MainActor (NativeArchiveFixture) async throws -> Void,
) async throws {
    _ = NSApplication.shared
    let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: directory) }
    try await runNativeArchive(directory: directory, ready: ready, body: body)
}

@MainActor private func runNativeArchive(
    directory: URL,
    ready: Bool,
    body: @MainActor (NativeArchiveFixture) async throws -> Void,
) async throws {
    let fixture = try NativeArchiveFixture(directory: directory, ready: ready)
    defer { fixture.model.discardUnsavedSessionForClosure()
        fixture.model.prepareForTermination()
        fixture.preferences.removePersistentDomain(forName: fixture.suite)
    }
    try await body(fixture)
}

// MARK: - NativeArchiveFixture

@MainActor private final class NativeArchiveFixture {
    // MARK: Internal

    let databaseURL: URL
    let store: BrowserSQLiteSessionStore
    let model: BrowserChromeModel
    let driver = FakeBrowserTabDriver()
    let suite = BrowserTestDefaults.suiteName("NativeArchive")
    let preferences: UserDefaults
    let entries: [BrowserTabArchiveEntry]

    init(directory: URL, ready: Bool) throws {
        self.databaseURL = directory.appendingPathComponent("Profile.sqlite")
        self.store = try BrowserSQLiteSessionStore(databaseURL: databaseURL)
        self.preferences = try #require(UserDefaults(suiteName: suite))
        let space = BrowserSpaceSessionSnapshot(id: "work", title: "Work", systemImageName: "globe")
        var snapshot = BrowserTabSessionSnapshot(spaces: [space], tabs: [
            .init(id: "active", urlString: "https://active.example", spaceID: "work", lastActivityTimestamp: 100),
        ] + (0..<3).map { index in
            .init(
                id: "old-\(index)",
                urlString: "https://example.com/\(index)",
                userTitleOverride: "Name \(index)",
                spaceID: index == 2
                    ? "deleted"
                    : "work",
                lastActivityTimestamp: 50,
            )
        })
        try store.writeSessionBatch([.init(snapshot: snapshot, origin: .local(syncMove: nil))])
        var archived = [BrowserTabArchiveEntry]()
        for index in 0..<3 {
            let tab = try #require(snapshot.tabs.first { $0.id == "old-\(index)" })
            let entry = BrowserTabArchiveEntry(
                id: "archive-\(index)",
                tab: tab,
                archivedAt: Double(index + 1),
                title: "Page \(index)",
            )
            snapshot = .init(spaces: snapshot.spaces, tabs: snapshot.tabs.filter { $0.id != tab.id })
            try store.writeSessionBatch([.init(
                snapshot: snapshot,
                origin: .local(syncMove: nil),
                archiveAction: .insert(entry),
            )])
            archived.append(entry)
        }
        self.entries = archived
        self.model = BrowserChromeModel(
            tabDriver: driver,
            sessionSnapshotStore: store,
            sessionPreferencesStore: store,
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: BrowserUserPreferencesStore(userDefaults: preferences),
            shortcutStore: BrowserShortcutStore(userDefaults: preferences),
            extensionManager: FakeBrowserExtensionManager(),
            dateProvider: { Date(timeIntervalSince1970: 100) },
            windowTitleHandler: { _ in },
            allTabsClosedHandler: {},
        )
        if ready {
            model.handleContextReady()
            driver.flushPendingCreateEvents()
        }
    }

    func sql(_ sql: String) throws {
        try DatabaseQueue(path: databaseURL.path).write { try $0.execute(sql: sql) }
    }

    func appendArchive(id: String, date: TimeInterval) throws -> BrowserTabArchiveEntry {
        let old = try #require(try store.loadSnapshotStrict())
        let tab = BrowserTabSessionSnapshotTab(
            id: id,
            urlString: "https://later.example",
            spaceID: "work",
            lastActivityTimestamp: 100,
        )
        try store.writeSessionBatch([.init(
            snapshot: .init(spaces: old.spaces, tabs: old.tabs + [tab]),
            origin: .local(syncMove: nil),
        )])
        let entry = BrowserTabArchiveEntry(id: "archive-" + id, tab: tab, archivedAt: date)
        try store.writeSessionBatch([.init(
            snapshot: old,
            origin: .local(syncMove: nil),
            archiveAction: .insert(entry),
        )])
        return entry
    }
}
