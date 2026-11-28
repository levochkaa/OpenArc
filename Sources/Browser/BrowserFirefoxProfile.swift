// BrowserFirefoxProfile.swift

import Foundation

// MARK: - BrowserFirefoxProfile

/// Reads a Firefox-family profile (Firefox, Zen, LibreWolf, Floorp, Waterfox)
/// through the core, which copies its databases first, as the browser may be running.
enum BrowserFirefoxProfile {
    /// Profiles listed in `profiles.ini` that hold bookmarks, history or cookies.
    /// Without the file, every folder in `Profiles` is tried.
    static func profiles(in root: URL, fileManager _: FileManager = .default) -> [BrowserImportProfile] {
        coreImportFirefoxProfiles(root: root.path).map(BrowserImportProfile.init)
    }

    /// The toolbar, menu, Other and Mobile bookmarks, in that order. Nil
    /// without a `places.sqlite`.
    static func bookmarkItems(profileDirectory: URL) -> [BrowserBookmarkImportItem]? {
        coreImportProfileBookmarks(source: .firefox, directory: profileDirectory.path)?
            .map(BrowserBookmarkImportItem.init)
    }

    /// Visited pages, newest first. Typed visits are counted from the visit list.
    static func history(profileDirectory: URL, limit: Int = 50000) -> [BrowserSearchDocument] {
        coreImportProfileHistory(source: .firefox, directory: profileDirectory.path, limit: Int64(limit))
            .map(BrowserSearchDocument.init)
    }

    /// Cookies of the ordinary browsing context that have not expired. Those of
    /// containers and partitioned third-party cookies are left out.
    static func cookies(profileDirectory: URL, now: Date = Date()) -> [BrowserImportedCookie] {
        coreImportProfileCookies(
            source: .firefox,
            directory: profileDirectory.path,
            key: nil,
            now: now.timeIntervalSince1970,
        )
        .map(BrowserImportedCookie.init)
    }
}
