// BrowserImportSource.swift

import Foundation

// MARK: - BrowserImportEngine

/// How a browser keeps its profile on disk, which decides how it is read.
enum BrowserImportEngine: String {
    case chromium
    case firefox
    case safari
    case orion
}

// MARK: - BrowserImportLocations

/// Where other browsers keep their data. Tests point it at a home of their own, and a test copy at a home of
/// fixtures with `OPENARC_IMPORT_HOME`.
struct BrowserImportLocations {
    static var current: BrowserImportLocations {
        if let home = ProcessInfo.processInfo.environment["OPENARC_IMPORT_HOME"], !home.isEmpty {
            return BrowserImportLocations(home: URL(fileURLWithPath: home, isDirectory: true))
        }
        let fileManager = FileManager.default
        return BrowserImportLocations(
            home: fileManager.homeDirectoryForCurrentUser,
            applicationSupport: fileManager.urls(for: .applicationSupportDirectory, in: .userDomainMask).first,
            isFixture: false,
        )
    }

    /// The home of fixtures a test copy reads instead of the person's (`OPENARC_IMPORT_HOME`).
    let fixtureHome: URL?

    let home: URL
    let applicationSupport: URL

    init(home: URL, applicationSupport: URL? = nil, isFixture: Bool = true) {
        self.fixtureHome = isFixture ? home : nil
        self.home = home
        self.applicationSupport = applicationSupport
            ?? home.appendingPathComponent("Library/Application Support", isDirectory: true)
    }
}

// MARK: - BrowserImportProfile

/// One profile of another browser.
struct BrowserImportProfile: Hashable {
    let name: String
    let directory: URL
    /// The profile's latest activity, from its own records or its files' dates.
    let lastUsed: Date?
}

// MARK: - BrowserBookmarkImportSource

/// A browser OpenArc can import from.
enum BrowserBookmarkImportSource: String, CaseIterable, Identifiable {
    case arc
    case dia
    case chrome
    case brave
    case edge
    case opera
    case operaGX = "opera-gx"
    case vivaldi
    case yandex
    case helium
    case comet
    case atlas
    case ardia
    case aside
    case cra
    case crest
    case chromium
    case firefox
    case zen
    case librewolf
    case floorp
    case waterfox
    case safari
    case orion

    // MARK: Internal

    var id: String {
        rawValue
    }

    /// The product name, as the import lists show it.
    var browserName: String {
        coreImportSourceBrowserName(source: core)
    }

    var title: String {
        BrowserStrings.bookmarksImport(from: browserName)
    }

    var importedFolderTitle: String {
        BrowserStrings.bookmarksImported(from: browserName)
    }

    var engine: BrowserImportEngine {
        BrowserImportEngine(coreImportSourceEngine(source: core))
    }

    /// The app's bundle identifiers, the usual one first.
    var bundleIdentifiers: [String] {
        coreImportSourceBundleIdentifiers(source: core)
    }

    /// The keychain entry that seals a Chromium browser's passwords and cookies;
    /// nil where none is known.
    var keychainService: String? {
        coreImportSourceKeychainService(source: core)
    }

    /// What can come across. Firefox seals passwords with NSS, which is not
    /// read here; Safari's come from its exported ZIP.
    var supportedImportItems: Set<BrowserOnboardingImportItem> {
        Set(coreImportSourceSupportedItems(source: core).map(BrowserOnboardingImportItem.init))
    }

    /// Whether the browser keeps Spaces in files of its own that can be read.
    var keepsSidebarFiles: Bool {
        coreImportSourceKeepsSidebarFiles(source: core)
    }

    /// Safari's data is read from a ZIP the person exports from it.
    var importsFromExportArchive: Bool {
        engine == .safari
    }

    static func modificationDate(of url: URL, fileManager: FileManager) -> Date? {
        (try? fileManager.attributesOfItem(atPath: url.path))?[.modificationDate] as? Date
    }

    /// The browser's folder in Application Support; nil for Safari.
    func dataDirectory(in locations: BrowserImportLocations) -> URL? {
        coreImportSourceDataDirectory(source: core, locations: locations.core).map {
            URL(fileURLWithPath: $0, isDirectory: true)
        }
    }

    /// Profiles that hold data, newest first.
    func importProfiles(
        in locations: BrowserImportLocations = .current,
        fileManager _: FileManager = .default,
    ) -> [BrowserImportProfile] {
        coreImportProfiles(source: core, locations: locations.core).map(BrowserImportProfile.init)
    }

    // MARK: Chromium

    /// Folders holding `Local State`. Most browsers keep one at their data
    /// folder; Atlas keeps them up to two levels below it.
    func chromiumUserDataDirectories(
        in locations: BrowserImportLocations = .current,
        fileManager _: FileManager = .default,
    ) -> [URL] {
        coreImportChromiumUserDataDirectories(source: core, locations: locations.core).map {
            URL(fileURLWithPath: $0, isDirectory: true)
        }
    }

    /// Every Chromium profile folder (`Default`, `Profile N`, Crest's `Crest-<id>`)
    /// with data. Opera keeps its only profile in the data folder itself.
    func chromiumProfileDirectories(
        in locations: BrowserImportLocations = .current,
        fileManager _: FileManager = .default,
    ) -> [URL] {
        coreImportChromiumProfileDirectories(source: core, locations: locations.core).map {
            URL(fileURLWithPath: $0, isDirectory: true)
        }
    }

    /// A file of each Chromium profile of the browser that has it; other engines have none.
    func chromiumProfileFiles(
        named fileName: String,
        in locations: BrowserImportLocations = .current,
        fileManager _: FileManager = .default,
    ) -> [URL] {
        coreImportChromiumProfileFiles(source: core, name: fileName, locations: locations.core).map {
            URL(fileURLWithPath: $0, isDirectory: false)
        }
    }
}
