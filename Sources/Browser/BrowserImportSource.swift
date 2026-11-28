// BrowserImportSource.swift

import Foundation

// MARK: - BrowserImportEngine

/// How a browser keeps its profile on disk, which decides how it is read.
enum BrowserImportEngine: String {
    case chromium
    case firefox
    case safari
    /// A WebKit browser with its own sidebar files. Its cookies and keychain
    /// items belong to it and cannot be read, so only its files come across.
    case webkitApp
}

// MARK: - BrowserImportLocations

/// Where other browsers keep their data. Tests point it at a home of their own.
struct BrowserImportLocations {
    static var current: BrowserImportLocations {
        let fileManager = FileManager.default
        return BrowserImportLocations(
            home: fileManager.homeDirectoryForCurrentUser,
            applicationSupport: fileManager.urls(for: .applicationSupportDirectory, in: .userDomainMask).first,
        )
    }

    let home: URL
    let applicationSupport: URL

    init(home: URL, applicationSupport: URL? = nil) {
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
    case vivaldi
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
    case yab
    case vane
    case search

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

    // MARK: WebKit apps

    /// Vane is sandboxed. Its container is only looked at from outside here:
    /// reading inside another app's container can bring up a privacy prompt,
    /// which only an import the person started may cause.
    static func vaneContainer(in locations: BrowserImportLocations) -> URL {
        URL(fileURLWithPath: coreImportVaneContainer(locations: locations.core), isDirectory: true)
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

    /// The folder a WebKit app keeps its files in: Yab's earlier versions used `Fast`.
    func webKitAppDirectory(
        in locations: BrowserImportLocations = .current,
        fileManager _: FileManager = .default,
    ) -> URL? {
        coreImportSourceWebKitAppDirectory(source: core, locations: locations.core).map {
            URL(fileURLWithPath: $0, isDirectory: true)
        }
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
