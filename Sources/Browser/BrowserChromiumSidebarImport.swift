// BrowserChromiumSidebarImport.swift

import Foundation

// MARK: - BrowserImportedSidebar + Cra

/// Cra keeps its sidebar in `sidebar.json`, Spaces and a flat list of items that
/// name their children; the core reads it.
extension BrowserImportedSidebar {
    init(craData data: Data) throws {
        self = try Self.reading { try coreImportCraSidebar(data: data) }
    }
}

// MARK: - BrowserImportedSidebar + Crest

/// Crest keeps its session as JSON in the `checkpoint` table of
/// `ControlPlane/session.sqlite`, in the `core` row; the core reads it.
extension BrowserImportedSidebar {
    init(crestSessionAt url: URL, fileManager _: FileManager = .default) throws {
        self = try Self.reading { try coreImportCrestSession(path: url.path) }
    }

    init(crestCheckpoint data: Data) throws {
        self = try Self.reading { try coreImportCrestCheckpoint(data: data) }
    }
}

// MARK: - BrowserImportedSidebar + Zen

/// Zen keeps its Spaces, folders, pinned tabs and Essentials in `zen-sessions.jsonlz4`.
extension BrowserImportedSidebar {
    init(zenSession data: Data) throws {
        self = try Self.reading { try coreImportZenSession(data: data, symbols: BrowserImportSymbols.shared) }
    }
}
