// BrowserWebKitAppImport.swift

import Foundation

// MARK: - BrowserWebKitAppImport

/// Reads the files of WebKit browsers that keep their Spaces in plain JSON,
/// Yab, Vane and Search, through the core. Their cookies and passwords stay with them.
enum BrowserWebKitAppImport {
    typealias Node = BrowserImportedSidebar.Node
    typealias Space = BrowserImportedSidebar.Space

    static let yabFirstSpaceID = "00000000-0000-0000-0000-000000000001"
    static let yabSharedPinsID = "00000000-0000-0000-0000-000000000A11"
    static let searchPersonalProfileID = "00000000-0000-0000-0000-0000000000A1"

    static func sidebar(
        of source: BrowserBookmarkImportSource,
        directory: URL,
        fileManager _: FileManager = .default,
    ) throws -> BrowserImportedSidebar {
        try BrowserImportedSidebar.reading {
            try coreImportWebKitAppSidebar(source: source.core, directory: directory.path)
        }
    }

    /// Bookmarks of every profile; several profiles each keep a folder of their name.
    static func bookmarkItems(
        of source: BrowserBookmarkImportSource,
        directory: URL,
        fileManager _: FileManager = .default,
    ) -> [BrowserBookmarkImportItem]? {
        guard source.engine == .webkitApp else { return nil }
        return coreImportProfileBookmarks(source: source.core, directory: directory.path)?
            .map(BrowserBookmarkImportItem.init)
    }

    /// Every profile's history, one entry per page, newest first.
    static func history(
        of source: BrowserBookmarkImportSource,
        directory: URL,
        limit: Int = 50000,
        fileManager _: FileManager = .default,
    ) -> [BrowserSearchDocument] {
        guard source.engine == .webkitApp else { return [] }
        return coreImportProfileHistory(source: source.core, directory: directory.path, limit: Int64(limit))
            .map(BrowserSearchDocument.init)
    }

    static func yabSidebar(directory: URL, fileManager: FileManager = .default) throws -> BrowserImportedSidebar {
        try sidebar(of: .yab, directory: directory, fileManager: fileManager)
    }

    static func searchSidebar(directory: URL, fileManager: FileManager = .default) throws -> BrowserImportedSidebar {
        try sidebar(of: .search, directory: directory, fileManager: fileManager)
    }

    static func vaneSidebar(directory: URL, fileManager: FileManager = .default) throws -> BrowserImportedSidebar {
        try sidebar(of: .vane, directory: directory, fileManager: fileManager)
    }

    /// Profile names by upper-case id, from `profiles.json`.
    static func searchProfileNames(directory: URL, fileManager _: FileManager = .default) -> [String: String] {
        coreImportSearchProfileNames(directory: directory.path)
    }

    /// Profile names by file suffix: empty for the first profile, `-<lower-case id>` for others.
    static func vaneProfileNames(directory: URL, fileManager _: FileManager = .default) -> [String: String] {
        coreImportVaneProfileNames(directory: directory.path)
    }
}
