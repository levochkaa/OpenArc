// BrowserLibraryMediaTests.swift

import AppKit
import Testing

// MARK: - BrowserLibraryMediaTests

@Suite(.serialized)
@MainActor struct BrowserLibraryMediaTests {}

// MARK: - BrowserLibraryDownloadRowTests

@MainActor struct BrowserLibraryDownloadRowTests {}

// MARK: - BrowserDownloadsTrayTests

@MainActor struct BrowserDownloadsTrayTests {}

// MARK: - BrowserLibraryRefreshTests

@MainActor struct BrowserLibraryRefreshTests {}

// MARK: - BrowserLibraryMediaSourceTests

@MainActor struct BrowserLibraryMediaSourceTests {
    @Test func everyFolderShowsUntilItIsTurnedOffAndTheChoiceIsKept() throws {
        let defaults = try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("MediaSources")))
        let store = BrowserUserPreferencesStore(userDefaults: defaults)
        #expect(store.hiddenMediaSources.isEmpty, "All folders by default")
        store.hiddenMediaSources.insert(.desktop)
        #expect(BrowserUserPreferencesStore(userDefaults: defaults).hiddenMediaSources == [.desktop])
        let custom = FileManager.default.temporaryDirectory.standardizedFileURL.path
        #expect(BrowserLibraryMediaSource.downloads
            .folder(downloadDirectoryPath: custom)?
            .standardizedFileURL
            .path == custom)
    }
}
