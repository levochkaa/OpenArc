// BrowserExtensions.swift

import AppKit
import Foundation

// MARK: - BrowserExtension

struct BrowserExtension: Identifiable, Equatable {
    let id: String
    var name: String
    var version: String
    var isEnabled: Bool
    var iconData: Data?
    var sidePanelURLString: String?
    /// Its named commands (`commands` in its manifest), which the command bar runs by their description.
    var commands = [BrowserExtensionCommand]()

    var iconImage: NSImage? {
        guard let iconData else {
            return nil
        }

        return BrowserImageThumbnailer.image(
            data: iconData,
            maximumPixelSize: BrowserImageThumbnailer.chromeIconMaximumPixelSize,
        )
    }
}

// MARK: - BrowserExtensionCommand

struct BrowserExtensionCommand: Equatable, Decodable {
    let name: String
    let description: String
}

// MARK: - Notification.Name

extension Notification.Name {
    /// Chromium's extensions changed: installed, removed, turned on or off.
    static let browserChromiumExtensionsDidChange = Notification.Name("BrowserChromiumExtensionsDidChange")
}

// MARK: - BrowserExtensionManaging

@MainActor protocol BrowserExtensionManaging: AnyObject {
    func installedExtensions() -> [BrowserExtension]
    func runAction(id: String) -> BrowserExtensionActionResult
    func setExtension(id: String, isEnabled: Bool) -> Bool
    func removeExtension(id: String) -> Bool
    /// Runs one of the extension's named commands, as its keyboard shortcut does; NO when the engine can't.
    func runCommand(id: String, command: String) -> Bool
    /// The Chromium profile folder the extensions live in.
    var profileDirectoryPath: String? { get }
}

extension BrowserExtensionManaging {
    var profileDirectoryPath: String? { nil }

    func runCommand(id _: String, command _: String) -> Bool { false }
}

// MARK: - BrowserExtensionActionResult

enum BrowserExtensionActionResult: Equatable {
    case popup(urlString: String)
    case sidePanel
    case handled
    case failed
}

// MARK: - BrowserEmptyExtensionManager

@MainActor final class BrowserEmptyExtensionManager: BrowserExtensionManaging {
    func installedExtensions() -> [BrowserExtension] {
        []
    }

    func runAction(id _: String) -> BrowserExtensionActionResult {
        .failed
    }

    func setExtension(id _: String, isEnabled _: Bool) -> Bool {
        false
    }

    func removeExtension(id _: String) -> Bool {
        false
    }
}

// MARK: - BrowserExtensionProfileSnapshotStore

enum BrowserExtensionProfileSnapshotStore {
    // MARK: Internal

    /// An installed extension's unpacked files and state, for WebKit pages to load.
    struct Files: Equatable {
        let id: String
        let name: String
        let version: String
        let directory: URL
        let isEnabled: Bool
        /// Chromium's Allow in Incognito.
        let allowsIncognito: Bool
    }

    /// The user's extensions in the first candidate profile that has any,
    /// with their folders under `Extensions/<id>/<version>`. Ones without a
    /// manifest on disk are left out.
    static func installedExtensionFiles(profileDirectories: [URL]) -> [Files] {
        coreChromiumInstalledExtensionFiles(profileDirectories: profileDirectories.map(\.path)).map {
            Files(
                id: $0.id, name: $0.name, version: $0.version,
                directory: URL(fileURLWithPath: $0.directory, isDirectory: true), isEnabled: $0.isEnabled,
                allowsIncognito: $0.allowsIncognito,
            )
        }
    }

    /// Reading the preferences and the extensions' folders runs in the Rust core
    /// (`extensions::chromium`, docs/rust-core.md); the list sorts by name in the user's locale.
    static func installedExtensions(profileDirectories: [URL]) -> [BrowserExtension] {
        coreChromiumInstalledExtensions(profileDirectories: profileDirectories.map(\.path))
            .map {
                BrowserExtension(
                    id: $0.id, name: $0.name, version: $0.version, isEnabled: $0.isEnabled, iconData: $0.icon,
                    sidePanelURLString: $0.sidePanelUrl,
                )
            }
            .sorted { $0.name.localizedStandardCompare($1.name) == .orderedAscending }
    }
}

// MARK: - BrowserExtensionRouting

enum BrowserExtensionRouting {
    static let extensionsURLString = "openarc://extensions/"
    static let chromeWebStoreURLString = "https://chromewebstore.google.com/"
    static let chromeWebStoreDetailBaseURLString = "https://chromewebstore.google.com/detail/"

    static func extensionResourceURLString(forExtensionID extensionID: String, path: String) -> String? {
        coreChromiumExtensionResourceUrl(extensionId: extensionID, path: path)
    }

    static func detailsURLString(forExtensionID extensionID: String) -> String {
        guard var components = URLComponents(string: extensionsURLString) else {
            return extensionsURLString
        }

        components.queryItems = [
            URLQueryItem(name: "id", value: extensionID),
        ]
        return components.url?.absoluteString ?? extensionsURLString
    }

    static func chromeWebStoreURLString(forExtensionID extensionID: String) -> String {
        guard !extensionID.isEmpty else {
            return chromeWebStoreURLString
        }

        return chromeWebStoreDetailBaseURLString + extensionID
    }
}

// MARK: - BrowserExtensionControlCenterItem

struct BrowserExtensionControlCenterItem: Identifiable, Equatable {
    enum Kind: Equatable {
        case installed(BrowserExtension)
        case add
    }

    let kind: Kind

    var id: String {
        switch kind {
        case .installed(let browserExtension):
            "extension:\(browserExtension.id)"
        case .add:
            "extension:add"
        }
    }
}

// MARK: - BrowserExtensionControlCenterModel

enum BrowserExtensionControlCenterModel {
    /// Two rows of four; Manage lists the rest.
    static let maximumVisibleTiles = 8

    static func gridItems(
        for extensions: [BrowserExtension],
        maximumVisibleTiles: Int = Self.maximumVisibleTiles,
    ) -> [BrowserExtensionControlCenterItem] {
        guard maximumVisibleTiles > 0 else {
            return []
        }

        let extensionLimit = max(maximumVisibleTiles - 1, 0)
        let installedItems = extensions
            .prefix(extensionLimit)
            .map { BrowserExtensionControlCenterItem(kind: .installed($0)) }

        return installedItems + [BrowserExtensionControlCenterItem(kind: .add)]
    }
}
