// BrowserProfileBackup.swift

import Foundation

// MARK: - BrowserProfileBackupArchiver

final class BrowserProfileBackupArchiver {
    // MARK: Private

    private let rootCacheURL: URL
    private let backupDirectoryURL: URL
    private let now: () -> Date

    init(
        rootCacheURL: URL,
        backupDirectoryURL: URL? = nil,
        fileManager _: FileManager = .default,
        now: @escaping () -> Date = Date.init,
    ) {
        self.rootCacheURL = rootCacheURL
        self.backupDirectoryURL = backupDirectoryURL ?? rootCacheURL.appendingPathComponent(
            "Backups",
            isDirectory: true,
        )
        self.now = now
    }

    // MARK: Internal

    /// Zips the profile's folder with `Local State` and a manifest; the Rust
    /// core (`profiles`) writes the archive.
    func createBackup(for profile: BrowserProfile) throws -> URL {
        do {
            let path = try coreProfileCreateBackup(
                root: rootCacheURL.path,
                backups: backupDirectoryURL.path,
                directoryName: profile.directoryName,
                displayName: profile.displayName,
                appVersion: Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
                    ?? "unknown",
                now: now().timeIntervalSince1970,
            )
            return URL(fileURLWithPath: path)
        } catch CoreProfileBackupError.MissingProfileDirectory(let path) {
            throw BrowserProfileBackupError.missingProfileDirectory(URL(fileURLWithPath: path, isDirectory: true))
        } catch CoreProfileBackupError.NoUniqueName(let path) {
            throw BrowserProfileBackupError.unableToCreateUniqueDestination(URL(
                fileURLWithPath: path,
                isDirectory: true,
            ))
        }
    }
}

// MARK: - BrowserProfileBackupError

enum BrowserProfileBackupError: LocalizedError {
    case missingProfileDirectory(URL)
    case unableToCreateUniqueDestination(URL)

    // MARK: Internal

    var errorDescription: String? {
        switch self {
        case .missingProfileDirectory(let url):
            "Profile directory does not exist: \(url.path)"
        case .unableToCreateUniqueDestination(let url):
            "Unable to create a unique backup name in \(url.path)"
        }
    }
}

extension BrowserProfileStore {
    func createBackup(for profile: BrowserProfile) throws -> URL {
        try BrowserProfileBackupArchiver(rootCacheURL: rootCacheURL).createBackup(for: profile)
    }
}
