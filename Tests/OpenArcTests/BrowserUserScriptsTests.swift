// BrowserUserScriptsTests.swift

import Foundation
import Testing

@MainActor struct BrowserUserScriptsTests {
    @Test func folderIsTheConfigFolders() {
        #expect(BrowserConfigFolder.url.path.contains("openarc"))
    }
}
