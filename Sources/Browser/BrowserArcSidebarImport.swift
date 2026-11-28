// BrowserArcSidebarImport.swift

import Foundation

// MARK: - BrowserImportedSidebar + Arc

/// Arc's Spaces, pinned tabs, folders and Favorites as the core reads them from
/// its `StorableSidebar.json`.
extension BrowserImportedSidebar {
    /// Arc's sidebar icon names, as the closest symbols.
    static let arcIconSymbols = coreImportArcIconSymbols()

    init(arcData data: Data) throws {
        self = try Self.reading { try coreImportArcSidebar(data: data, symbols: BrowserImportSymbols.shared) }
    }
}
