// BrowserDesktopHistoryClosureRetryTests.swift

import Foundation
import Testing

@Suite(.serialized)
@MainActor struct BrowserDesktopHistoryClosureRetryTests {
    @Test(arguments: [BrowserTabPlacement.spacePinned, .app])
    func undoCreationRemovesDormantPersistentIdentityWithoutRequestingANonexistentEngine(
        placement: BrowserTabPlacement,
    ) throws {
        let f = try ConfirmedCloseFixture()
        defer { f.close() }
        let url = try #require(URL(string: "https://example.com/dormant-created"))
        f.model.openURLInNewTab(url)
        f.flushReady()
        let created = try #require(f.model.tabs.first { $0.urlString == url.absoluteString })
        f.model.moveTab(withID: created.id, toPlacement: placement, atSectionIndex: 0)
        #expect(f.model.archiveSelectedTab())
        try f.finish(#require(f.driver.confirmedCloseRequests.last), .closed)
        #expect(f.model.tabs.contains { $0.id == created.id && $0.placement == placement })
        #expect(try f.store.loadArchivePage().entries.isEmpty)
        let requests = f.driver.confirmedCloseRequests.count
        let closes = f.driver.closedTabRequests.count
        let creates = f.driver.createdTabRequests.count
        // Native bridge has removed the unloaded record and would reject a new
        // confirmation request. The logical removal needs no second close.
        f.driver.closeRequestAdmissionResult = false
        #expect(f.model.undoManager.canUndo)
        f.model.undoManager.undo()
        #expect(!f.model.undoManager.isTabTransitionPending)
        #expect(!f.model.tabs.contains { $0.syncID == created.syncID })
        #expect(f.driver.confirmedCloseRequests.count == requests)
        #expect(f.driver.closedTabRequests.count == closes)
        #expect(f.driver.createdTabRequests.count == creates)
        #expect(try f.store.loadSnapshotStrict()?.tabs.contains { $0.id == created.syncID } == false)
        #expect(try f.hasTombstone(created.syncID))
        #expect(try f.store.loadArchivePage().entries.isEmpty)
        #expect(f.model.undoManager.canRedo)
        f.model.undoManager.redo()
        let restored = try #require(f.model.tabs.first { $0.urlString == url.absoluteString })
        #expect(restored.syncID != created.syncID && restored.id != created.id)
        #expect(restored.placement == placement)
        #expect(f.driver.createdTabRequests.count == creates + 1)
        #expect(try f.store.loadArchivePage().entries.isEmpty)
    }
}
