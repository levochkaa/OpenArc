// BrowserWebExtensionManifest.swift

import Foundation

// MARK: - BrowserWebExtensionManifest

/// What the install prompt and Settings read from an extension's manifest
/// before WebKit loads it. The Rust core reads it
/// (`Core/openarc-core/src/extensions/manifest.rs`).
struct BrowserWebExtensionManifest: Equatable {
    /// The file the page-hosted background loads before an extension's
    /// service worker script.
    static let serviceWorkerShimName = coreExtensionServiceWorkerShimName()

    /// What a service worker script expects of its global scope, for when it
    /// runs in a background page.
    static let serviceWorkerShim = coreExtensionServiceWorkerShim()

    let name: String?
    let version: String?
    let manifestVersion: Int
    /// `browser_specific_settings.gecko.id`, or the older `applications.gecko.id`.
    let geckoID: String?
    let permissions: [String]
    let optionalPermissions: [String]
    /// Host permissions and match patterns, from every place they can be.
    let matchPatterns: [String]
    /// Manifest keys present that WebKit ignores.
    let unsupportedKeys: [String]
    /// Requested permissions, required or optional, that WebKit lacks.
    let unsupportedPermissions: [String]
    /// What the prompt lists as not working, in plain words, without repeats.
    let unsupportedFeatures: [String]

    /// A manifest JSON cannot hold reads as an empty one.
    init(json: [String: Any]) {
        self.init(core: coreExtensionManifest(data: Self.data(json)) ?? coreExtensionManifest(data: Data("{}".utf8))!)
    }

    init(data: Data) throws {
        guard let manifest = coreExtensionManifest(data: data) else { throw CocoaError(.propertyListReadCorrupt) }
        self.init(core: manifest)
    }

    private init(core: CoreExtensionManifest) {
        self.name = core.name
        self.version = core.version
        self.manifestVersion = Int(core.manifestVersion)
        self.geckoID = core.geckoId
        self.permissions = core.permissions
        self.optionalPermissions = core.optionalPermissions
        self.matchPatterns = core.matchPatterns
        self.unsupportedKeys = core.unsupportedKeys
        self.unsupportedPermissions = core.unsupportedPermissions
        self.unsupportedFeatures = core.unsupportedFeatures
    }

    /// iOS WebKit runs no service workers without the browser entitlement, so
    /// a service worker background runs as background page scripts instead.
    /// Returns the changed manifest, or nil when it has no service worker.
    static func runningServiceWorkerAsScripts(
        _ json: [String: Any], workerSource: String?, siblingFiles: [String] = [],
    ) -> [String: Any]? {
        coreExtensionServiceWorkerScripts(
            manifest: data(json), workerSource: workerSource, siblingFiles: siblingFiles,
        ).flatMap(object)
    }

    /// iOS WebKit refuses a background page that stays loaded, which a
    /// Manifest V2 page is unless it says `"persistent": false`. Returns the
    /// changed manifest, or nil when the background is not persistent.
    static func nonPersistentBackground(_ json: [String: Any]) -> [String: Any]? {
        coreExtensionNonPersistentBackground(manifest: data(json)).flatMap(object)
    }

    /// The string arguments of `importScripts(...)` calls whose every argument
    /// is a string literal.
    static func literalImportScripts(in source: String) -> [String] {
        coreExtensionLiteralImportScripts(source: source)
    }

    /// A webpack chunk: a number, then optional dotted parts, then `.js`.
    static func isChunkFile(_ name: String) -> Bool {
        coreExtensionIsChunkFile(name: name)
    }

    /// Chrome accepts `//` comments in manifests; JSONSerialization does not.
    static func strippingComments(_ data: Data) -> Data {
        coreExtensionManifestStrippingComments(data: data)
    }

    private static func data(_ json: [String: Any]) -> Data {
        guard JSONSerialization.isValidJSONObject(json) else { return Data("{}".utf8) }
        return (try? JSONSerialization.data(withJSONObject: json)) ?? Data("{}".utf8)
    }

    private static func object(_ data: Data) -> [String: Any]? {
        (try? JSONSerialization.jsonObject(with: data)) as? [String: Any]
    }
}

// MARK: - BrowserWebExtensionPermissionText

/// The install prompt's lines for permissions and sites, as plain sentences.
enum BrowserWebExtensionPermissionText {
    static func lines(permissions: Set<String>, matchPatterns: [String]) -> [String] {
        coreExtensionPermissionLines(permissions: Array(permissions), matchPatterns: matchPatterns)
    }

    static func sitesLine(_ patterns: [String]) -> String? {
        coreExtensionSitesLine(patterns: patterns)
    }
}
