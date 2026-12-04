// BrowserUserScriptsTests.swift

import Foundation
import Testing

@MainActor struct BrowserUserScriptsTests {
    /// The pair comes from a smoke-test copy's Secure Preferences, where Chromium recorded the extension it loaded.
    @Test func extensionIDMatchesChromium() {
        let path = "/Users/lev/Library/Application Support/OpenArc/Userscripts-cef-smoke-dwkmxq/extension"
        #expect(BrowserUserScripts.chromiumExtensionID(path: path) == "micbfenogkhbnibkogkeooppbjlimdbk")
    }

    @Test func folderIsTheConfigFolders() {
        #expect(BrowserConfigFolder.url.path.contains("openarc"))
    }
}
