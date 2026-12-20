// BrowserSidebarTabDragTests.swift

import AppKit
import Testing

@Suite(.serialized)
@MainActor struct BrowserSidebarDropTests {
    @Test func moveIntentValidationKeepsTabAndFolderNamespacesDistinct() throws {
        let write = BrowserSessionWrite(snapshot: .init(tabs: []), origin: .local(syncMove: .init(items: [
            .init(entityType: .tab, entityID: "shared"), .init(entityType: .folder, entityID: "shared"),
        ])))
        try write.validate()
        #expect(throws: BrowserSessionWriteError.duplicateMoveIDs) {
            try BrowserSessionWrite(snapshot: .init(tabs: []), origin: .local(syncMove: .init(items: [
                .init(entityType: .folder, entityID: "shared"), .init(entityType: .folder, entityID: "shared"),
            ]))).validate()
        }
    }
}
