// BrowserProfileImport.swift

import AppKit
import Foundation
import Security

// MARK: - BrowserImportedCookie

struct BrowserImportedCookie: Equatable {
    let host: String
    let name: String
    let value: String
    let path: String
    /// Microseconds since 1601, Chromium's own clock; 0 for a session cookie.
    let expires: Int64
    let isSecure: Bool
    let isHTTPOnly: Bool
    let sameSite: Int

    /// The domain attribute Chromium sets the cookie with: the host with its
    /// leading dot for a domain cookie, nil for a host-only one. Chromium makes a
    /// cookie with any domain a domain cookie and refuses a `__Host-` cookie that
    /// has one.
    var domainAttribute: String? {
        host.hasPrefix(".") ? host : nil
    }

    /// The page address Chromium checks a cookie against.
    var urlString: String {
        let bareHost = host.hasPrefix(".") ? String(host.dropFirst()) : host
        return "\(isSecure ? "https" : "http")://\(bareHost)\(path)"
    }
}

// MARK: - BrowserProfileImporter

/// Reads another browser's profile: a Chromium or Firefox profile folder, or
/// the ZIP Safari exports. Files are copied first, as that browser may be
/// running and holding its databases.
struct BrowserProfileImporter {
    // MARK: Internal

    enum ImportError: Error, Equatable {
        case noKeychainAccess
    }

    let source: BrowserBookmarkImportSource
    /// The chosen profile's folder. For Safari, the exported ZIP once one is chosen.
    let profileDirectory: URL
    var locations = BrowserImportLocations.current
    var profileName = ""
    /// Every profile found for the browser, newest first, for a profile picker.
    var profiles = [BrowserImportProfile]()
    /// The installed app, for its icon.
    var applicationURL: URL?
    /// Safari's exported ZIP, which stands in for a profile.
    var archiveURL: URL?
    /// The chosen profile's latest activity.
    var lastUsed: Date?

    /// The profile's folder name, such as `Default` or `Profile 2`.
    var profileFolderName: String {
        profileDirectory.lastPathComponent
    }

    var keychainService: String? {
        source.keychainService
    }

    /// What this browser can hand over.
    var supportedItems: Set<BrowserOnboardingImportItem> {
        source.supportedImportItems
    }

    /// Whether anything can be read yet: a profile folder, or Safari's ZIP.
    var hasImportableData: Bool {
        source.importsFromExportArchive
            ? archiveURL != nil
            : !profiles.isEmpty
                || FileManager.default.fileExists(atPath: profileDirectory.path)
    }

    /// Chromium passwords and cookies need the keychain entry they are sealed with.
    var needsKeychainKey: Bool {
        source.engine == .chromium && keychainService != nil
    }

    /// Whether a Primary Password keeps a Firefox profile's passwords locked.
    var savedLoginsLocked: Bool {
        source.engine == .firefox && coreImportFirefoxLoginsLocked(directory: profileDirectory.path)
    }

    /// Every supported browser that is installed or has a profile on this Mac,
    /// most recently used first. Each starts on its newest profile.
    static func detected(
        locations: BrowserImportLocations = .current,
        fileManager _: FileManager = .default,
        applicationURL: (String) -> URL? = { NSWorkspace.shared.urlForApplication(withBundleIdentifier: $0) },
    ) -> [BrowserProfileImporter] {
        var applications = [BrowserBookmarkImportSource: URL]()
        for source in BrowserBookmarkImportSource.allCases {
            applications[source] = source.bundleIdentifiers.lazy.compactMap(applicationURL).first
        }
        return coreImportDetect(locations: locations.core, installed: applications.keys.map(\.core)).map { found in
            let source = BrowserBookmarkImportSource(found.source)
            var importer = BrowserProfileImporter(
                source: source,
                profileDirectory: URL(fileURLWithPath: found.profileDirectory, isDirectory: true),
            )
            importer.locations = locations
            importer.profileName = found.profileName
            importer.lastUsed = found.lastUsed.map(Date.init(timeIntervalSince1970:))
            importer.profiles = found.profiles.map(BrowserImportProfile.init)
            importer.applicationURL = applications[source]
            return importer
        }
    }

    /// Safari's data from the ZIP it exported.
    static func safariArchive(_ url: URL, applicationURL: URL? = nil) -> BrowserProfileImporter {
        var importer = BrowserProfileImporter(source: .safari, profileDirectory: url)
        importer.profileName = url.deletingPathExtension().lastPathComponent
        importer.archiveURL = url
        importer.applicationURL = applicationURL
        return importer
    }

    // MARK: Encryption

    /// The key Chromium derives from its keychain password on macOS.
    static func derivedKey(fromKeychainPassword password: Data) -> Data {
        coreImportChromiumKey(keychainPassword: password)
    }

    /// Opens a `v10` value. Anything else in the column is plain text from an old profile.
    static func decrypt(_ value: Data, key: Data) -> Data? {
        coreImportChromiumDecrypt(value: value, key: key)
    }

    /// The same browser on another of its profiles.
    func selecting(_ profile: BrowserImportProfile) -> BrowserProfileImporter {
        var importer = BrowserProfileImporter(source: source, profile: profile)
        importer.locations = locations
        importer.profiles = profiles
        importer.applicationURL = applicationURL
        return importer
    }

    /// The same browser on each of these profiles.
    func selecting(_ chosen: [BrowserImportProfile]) -> [BrowserProfileImporter] {
        chosen.map(selecting)
    }

    /// The same browser read from Safari's exported ZIP.
    func withArchive(_ url: URL) -> BrowserProfileImporter {
        var importer = Self.safariArchive(url, applicationURL: applicationURL)
        importer.locations = locations
        importer.profiles = profiles
        return importer
    }

    // MARK: Private

    /// Asks the keychain, which shows macOS's own prompt to the person.
    func encryptionKey() throws -> Data {
        guard let keychainService else { throw ImportError.noKeychainAccess }
        // A home of fixtures never reaches the person's keychain. Debug builds read a stand-in for the entry from
        // it, `.openarc-test-keychain/<service>`, so sign-ins and passwords can be checked with a made-up key.
        if let home = locations.fixtureHome {
            #if DEBUG
                let file = home.appendingPathComponent(".openarc-test-keychain", isDirectory: true)
                    .appendingPathComponent(keychainService, isDirectory: false)
                if let password = try? Data(contentsOf: file) {
                    return Self.derivedKey(fromKeychainPassword: password)
                }
            #endif
            throw ImportError.noKeychainAccess
        }
        let query: [String: Any] = [
            kSecClass as String: kSecClassGenericPassword,
            kSecAttrService as String: keychainService,
            kSecReturnData as String: true,
            kSecMatchLimit as String: kSecMatchLimitOne,
        ]
        var result: CFTypeRef?
        guard SecItemCopyMatching(query as CFDictionary, &result) == errSecSuccess,
              let password = result as? Data
        else {
            throw ImportError.noKeychainAccess
        }
        return Self.derivedKey(fromKeychainPassword: password)
    }

    // MARK: Reading

    /// Bookmarks of the chosen profile, or of Safari's ZIP; nil when there are none to read.
    func bookmarkItems() -> [BrowserBookmarkImportItem]? {
        if source.engine == .safari {
            return archiveURL.flatMap { BrowserSafariArchive(url: $0).bookmarkItems() }
        }
        return coreImportProfileBookmarks(source: source.core, directory: profileDirectory.path)?
            .map(BrowserBookmarkImportItem.init)
    }

    func history(limit: Int = 50000) -> [BrowserSearchDocument] {
        if source.engine == .safari {
            return archiveURL.map { BrowserSafariArchive(url: $0).history(limit: limit) } ?? []
        }
        return coreImportProfileHistory(source: source.core, directory: profileDirectory.path, limit: Int64(limit))
            .map(BrowserSearchDocument.init)
    }

    /// Saved passwords. Chromium's open with `key`; Firefox's open without one unless a Primary Password locks them.
    func savedLogins(key: Data?) -> [(login: BrowserSavedLogin, password: String)] {
        switch source.engine {
        case .chromium: key.map(logins(key:)) ?? []
        case .firefox: browserSavedLogins(coreImportFirefoxLogins(directory: profileDirectory.path))
        case .orion: []
        case .safari: archiveURL.map { BrowserSafariArchive(url: $0).logins() } ?? []
        }
    }

    /// Cookies that keep sites signed in. Chromium's open with `key`.
    func signInCookies(key: Data?, now: Date = Date()) -> [BrowserImportedCookie] {
        coreImportProfileCookies(
            source: source.core,
            directory: profileDirectory.path,
            key: key,
            now: now.timeIntervalSince1970,
        )
        .map(BrowserImportedCookie.init)
    }

    func logins(key: Data) -> [(login: BrowserSavedLogin, password: String)] {
        browserSavedLogins(coreImportChromiumLogins(directory: profileDirectory.path, key: key))
    }

    func cookies(key: Data, now: Date = Date()) -> [BrowserImportedCookie] {
        coreImportProfileCookies(
            source: .chromium,
            directory: profileDirectory.path,
            key: key,
            now: now.timeIntervalSince1970,
        )
        .map(BrowserImportedCookie.init)
    }

    /// Store pages for this profile's extensions. Chromium's own components are left out.
    func extensionStoreURLs(fileManager _: FileManager = .default) -> [URL] {
        coreImportExtensionStoreUrls(directory: profileDirectory.path).compactMap(URL.init(string:))
    }
}

// MARK: - BrowserProfileImporter + Profiles

private extension BrowserProfileImporter {
    /// Kept out of the type so its memberwise initializer stays.
    init(source: BrowserBookmarkImportSource, profile: BrowserImportProfile) {
        self.init(source: source, profileDirectory: profile.directory)
        self.profileName = profile.name
        self.lastUsed = profile.lastUsed
    }
}
