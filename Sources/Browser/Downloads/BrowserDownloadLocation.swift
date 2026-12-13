// BrowserDownloadLocation.swift

import Combine
import Foundation

// MARK: - BrowserDownloadLocation

/// The GPUI library finds this class by its Objective-C name without linking the application.
@objc(BrowserDownloadLocation) final class BrowserDownloadLocation: NSObject {
    /// Most defaults notifications are unrelated, even a change of active profile. Only inspect
    /// the shared settings JSON when it changed. Do no filesystem work until a manager asks.
    struct FolderChanges {
        private var stored: String?
        private var fallback: String?
        private var overrides = [String: String]()

        mutating func update(_ defaults: UserDefaults) -> Bool {
            let raw = defaults.string(forKey: BrowserUserPreferencesStore.profileSettingsKey)
            let legacy = defaults.string(forKey: BrowserUserPreferencesStore.downloadDirectoryKey) ?? ""
            guard raw != stored || legacy != fallback else { return false }
            let settings = raw.flatMap { try? JSONSerialization.jsonObject(with: Data($0.utf8)) as? [String: Any] }
            let folders = (settings ?? [:]).compactMapValues { value -> String? in
                guard let path = (value as? [String: Any])?["downloadDirectory"] as? String else { return nil }
                return path == legacy ? nil : path
            }
            let changed = fallback != legacy || overrides != folders
            stored = raw
            fallback = legacy
            overrides = folders
            return changed
        }
    }

    @MainActor private static var subscription: AnyCancellable?

    /// Engines with a single folder follow the profile in front.
    @objc static func directoryPath() -> String {
        let defaults = UserDefaults.standard
        return directoryPath(for: BrowserUserPreferencesStore.activeProfileID(defaults), userDefaults: defaults)
    }

    /// Called by the engine on its own thread. UserDefaults is thread-safe.
    static func directoryPath(for profile: String, userDefaults: UserDefaults) -> String {
        directory(
            customPath: BrowserUserPreferencesStore.profileSettings(for: profile, userDefaults: userDefaults)
                .downloadDirectoryPath,
        ).path
    }

    /// WebKit passes the profile's data path. A page with no explicit path uses the default store.
    @objc(directoryForProfilePath:) static func directoryPath(forProfilePath path: String?) -> String {
        directoryPath(forProfilePath: path, userDefaults: .standard)
    }

    static func directoryPath(forProfilePath path: String?, userDefaults: UserDefaults) -> String {
        let name = path.flatMap { $0.isEmpty ? nil : ($0 as NSString).lastPathComponent }
        return directoryPath(for: name ?? BrowserProfile.defaultDirectoryName, userDefaults: userDefaults)
    }

    /// Reinstalling the resolver updates existing download managers. Future ones supply their own
    /// profile when they start, including the original profile of a private window.
    @MainActor @objc static func followDownloadFolders(_ install: @escaping (@escaping @Sendable (String) -> String)
        -> Void)
    {
        var changes = FolderChanges()
        let refresh = {
            if changes.update(.standard) {
                install { directoryPath(for: $0, userDefaults: .standard) }
            }
        }
        subscription = NotificationCenter.default
            .publisher(for: UserDefaults.didChangeNotification)
            .receive(on: DispatchQueue.main)
            .sink { _ in refresh() }
        refresh()
    }

    static func directory(customPath: String?, fileManager: FileManager = .default) -> URL {
        var isDirectory: ObjCBool = false
        if let customPath, !customPath.isEmpty,
           fileManager.fileExists(atPath: customPath, isDirectory: &isDirectory), isDirectory.boolValue
        {
            return URL(fileURLWithPath: customPath, isDirectory: true)
        }
        return defaultDirectory(fileManager: fileManager)
    }

    static func defaultDirectory(fileManager: FileManager = .default) -> URL {
        fileManager.urls(for: .downloadsDirectory, in: .userDomainMask).first ?? fileManager.temporaryDirectory
    }
}
