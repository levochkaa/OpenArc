// BrowserSidebarImport.swift

import Foundation

// MARK: - BrowserImportedSidebar

/// Another browser's Spaces, pinned tabs, folders and Favorites, read from its
/// own files. Each browser's reader fills the same shape.
struct BrowserImportedSidebar: Equatable {
    // MARK: Internal

    enum ImportError: Error, Equatable {
        case missing
        case unreadable
    }

    indirect enum Node: Equatable {
        /// `title` is the name the user gave the tab; `savedTitle` the page's own.
        case tab(title: String?, savedTitle: String?, urlString: String)
        case folder(title: String?, icon: String?, children: [Node])

        // MARK: Internal

        /// Every tab in this node, depth first.
        var tabs: [Node] {
            switch self {
            case .tab: [self]
            case .folder(_, _, let children): children.flatMap(\.tabs)
            }
        }
    }

    struct Space: Equatable {
        var title: String?
        var icon: String?
        var pinned: [Node]
        var theme: BrowserSpaceTheme?
        /// The browser's Chromium profile folder for the Space, such as `Profile 2`;
        /// nil for `Default`, or where the browser keeps no Chromium profiles.
        var profileDirectory: String?
    }

    var spaces: [Space]
    var favorites: [Node]
    /// Names the browser gives its Chromium profile folders, where its own files
    /// name them better than Chromium's `Local State` does.
    var profileNames = [String: String]()

    var pinnedTabCount: Int { spaces.flatMap(\.pinned).flatMap(\.tabs).count }

    /// The sidebar `source` keeps on this Mac.
    static func load(
        _ source: BrowserBookmarkImportSource,
        locations: BrowserImportLocations = .current,
        fileManager _: FileManager = .default,
    ) throws -> BrowserImportedSidebar {
        try reading {
            try coreImportSidebar(source: source.core, locations: locations.core, symbols: BrowserImportSymbols.shared)
        }
    }

    /// A theme from colors written as `#RRGGBB`, the first one leading.
    static func theme(hexColors: [String]) -> BrowserSpaceTheme? {
        coreImportHexTheme(hexColors: hexColors).flatMap(BrowserSpaceTheme.init)
    }
}

// MARK: - BrowserSidebarProfileChoice

/// Which of the source browser's profiles a sidebar import takes, by its folder
/// name (`Default`, `Profile 2`). A Space on a skipped profile stays behind; one
/// on a profile in `targets` goes to that OpenArc profile; any other goes to the window's.
struct BrowserSidebarProfileChoice: Equatable {
    var skipped = Set<String>()
    var targets = [String: String]()
    /// The selected source profile that goes to this window. A direct sidebar import has no picker.
    var main: String?

    func includes(_ folder: String) -> Bool {
        !skipped.contains(folder) && (main == nil || main == folder || targets[folder] != nil)
    }
}

// MARK: - BrowserSidebarImportResult

struct BrowserSidebarImportResult: Equatable {
    var spaceCount = 0
    var pinnedTabCount = 0
    var folderCount = 0
    var favoriteCount = 0

    var isEmpty: Bool { spaceCount == 0 && favoriteCount == 0 }
}
