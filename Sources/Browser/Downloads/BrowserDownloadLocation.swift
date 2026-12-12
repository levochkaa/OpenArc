// BrowserDownloadLocation.swift

import Foundation

// MARK: - BrowserDownloadLocation

/// Where the engine saves downloads: the folder the active profile chose in
/// Settings while it exists, otherwise the user's Downloads folder. The
/// engine keeps one folder at a time, so it follows the profile in front.
@objc final class BrowserDownloadLocation: NSObject {
    /// Called by the engine on its own thread; `UserDefaults` is thread-safe.
    @objc static func directoryPath() -> String {
        let defaults = UserDefaults.standard
        let profile = BrowserUserPreferencesStore.activeProfileID(defaults)
        return directory(
            customPath: BrowserUserPreferencesStore.profileSettings(for: profile, userDefaults: defaults)
                .downloadDirectoryPath,
        ).path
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
