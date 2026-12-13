// BrowserProfiles.swift

import Combine
import Foundation

// MARK: - BrowserProfile

struct BrowserProfile: Equatable, Identifiable {
    static let defaultDirectoryName = "Default"
    static let defaultName = "Default"
    static let placeholderNames: Set = ["Your Chromium", "Your OpenArc"]

    static var defaultProfile: BrowserProfile {
        BrowserProfile(directoryName: defaultDirectoryName, name: defaultName)
    }

    let directoryName: String
    var name: String

    var id: String {
        directoryName
    }

    var displayName: String {
        coreProfileDisplayName(directoryName: directoryName, name: name)
    }

    var isDefault: Bool {
        directoryName == Self.defaultDirectoryName
    }
}

// MARK: - BrowserProfileStore

/// The profiles of the Chromium user data folder. The Rust core (`profiles`)
/// reads and writes `Local State` and OpenArc's own name and deletion lists.
final class BrowserProfileStore: ObservableObject {
    // MARK: Internal

    @Published private(set) var profiles: [BrowserProfile]

    let rootCacheURL: URL

    // MARK: Private

    private let core: CoreProfileStore
    private let sessionStorageURL: URL?

    var defaultProfile: BrowserProfile {
        profile(withID: BrowserProfile.defaultDirectoryName) ?? BrowserProfile.defaultProfile
    }

    init(rootCacheURL: URL, sessionStorageURL: URL? = nil, fileManager _: FileManager = .default) {
        self.rootCacheURL = rootCacheURL
        self.sessionStorageURL = sessionStorageURL
        self.core = CoreProfileStore(root: rootCacheURL.path)
        self.profiles = core.profiles().map(BrowserProfile.init)
    }

    func savedSpaceProfiles() -> [String] {
        guard let sessionStorageURL else { return [] }
        return coreSavedSpaceProfiles(
            sessionDirectory: sessionStorageURL.path,
            directories: profiles.map(\.directoryName),
        )
    }

    func profile(withID profileID: String) -> BrowserProfile? {
        profiles.first { $0.id == profileID }
    }

    func profileDirectoryURL(for profile: BrowserProfile) -> URL {
        rootCacheURL.appendingPathComponent(profile.directoryName, isDirectory: true)
    }

    /// A new profile, named `name` when given, else the next free "Profile N".
    @discardableResult func createProfile(named name: String? = nil) -> BrowserProfile {
        let profile = BrowserProfile(core.createProfile(name: name))
        reload()
        return profile
    }

    /// Renames a profile everywhere OpenArc shows it; the folder keeps its name.
    @discardableResult func renameProfile(_ profile: BrowserProfile, to name: String) -> Bool {
        defer { reload() }
        return core.renameProfile(directoryName: profile.directoryName, currentName: profile.name, name: name)
    }

    @discardableResult func deleteProfile(_ profile: BrowserProfile) -> Bool {
        defer { reload() }
        return core.deleteProfile(directoryName: profile.directoryName)
    }

    func refresh() {
        core.refresh()
        reload()
    }

    private func reload() {
        let loaded = core.profiles().map(BrowserProfile.init)
        if loaded != profiles {
            profiles = loaded
        }
    }
}

extension BrowserProfile {
    init(_ core: CoreProfile) {
        self.init(directoryName: core.directoryName, name: core.name)
    }
}

// MARK: - BrowserSpaceProfileDirectories

/// What a window needs to know about profiles to put a Space in another one.
struct BrowserSpaceProfileDirectories {
    let windowProfile: String
    let profiles: () -> [BrowserProfile]
    let cachePath: (String) -> String?
    /// Makes a profile with the given name: for a new Space, or another browser's profile on import.
    var createNamedProfile: (String) -> String? = { _ in nil }
}
