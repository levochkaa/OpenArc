// BrowserBundleReplacement.swift

import Foundation

// MARK: - BrowserBundleReplacement

/// Whether the app's bundle was replaced under the running process. A newer build copied over the app while it
/// runs takes away the folder the Chrome engine starts its page processes from (its framework's version folder),
/// so no new page starts until a relaunch: a new tab stays empty or shows a crash page with error code 7. The app
/// then offers the relaunch instead (`BrowserUpdateToast.replaced`, the crash page's words).
@MainActor final class BrowserBundleReplacement {
    // MARK: Internal

    /// Watches only in a launch that runs Chromium: a WebKit or Ladybird launch starts no process from the folder
    /// and keeps no hold on the Chrome engine's framework.
    static let shared = BrowserBundleReplacement(
        versionFolder: BrowserInterfaceChoice.currentGPUIShellEngine() == .chrome
            ? BrowserBundleReplacement.engineVersionFolder(bundlePath: Bundle.main.bundlePath)
            : nil,
    )

    /// The bundle on disk no longer holds what this process started from.
    private(set) var isReplaced = false
    var onReplaced: () -> Void = {}

    // MARK: Private

    private let versionFolder: URL?
    private let fileManager: FileManager
    private var source: DispatchSourceFileSystemObject?

    init(versionFolder: URL?, fileManager: FileManager = .default) {
        self.versionFolder = versionFolder
        self.fileManager = fileManager
    }

    /// The version folder of the Chrome engine in an app bundle, whose `Helpers` the engine starts its processes
    /// from. Nil for a bundle without the engine.
    nonisolated static func engineVersionFolder(bundlePath: String, fileManager: FileManager = .default) -> URL? {
        guard let version = BrowserEngineChoice.chromiumVersion(bundlePath: bundlePath, fileManager: fileManager)
        else { return nil }
        return URL(fileURLWithPath: bundlePath, isDirectory: true)
            .appendingPathComponent(
                "Contents/Frameworks/\(BrowserEngineChoice.frameworkName).framework/Versions/\(version)",
                isDirectory: true,
            )
    }

    /// Watches the folder, so the moment it is deleted or renamed is known without polling.
    func start() {
        guard source == nil, !isReplaced, let versionFolder else { return }
        let descriptor = open(versionFolder.path, O_EVTONLY)
        guard descriptor >= 0 else {
            check()
            return
        }
        let source = DispatchSource.makeFileSystemObjectSource(
            fileDescriptor: descriptor,
            eventMask: [.delete, .rename, .revoke],
            queue: .main,
        )
        source.setEventHandler { [weak self] in MainActor.assumeIsolated { _ = self?.check() } }
        source.setCancelHandler { close(descriptor) }
        source.resume()
        self.source = source
    }

    /// Looks at the disk again. The watch alone misses an app moved as a whole and another put in its place,
    /// which renames none of its folders, so this also runs when the app comes forward and when a page's
    /// process goes away.
    @discardableResult func check() -> Bool {
        guard !isReplaced, let versionFolder else { return isReplaced }
        let helpers = versionFolder.appendingPathComponent("Helpers", isDirectory: true)
        guard !fileManager.fileExists(atPath: helpers.path) else { return false }
        isReplaced = true
        source?.cancel()
        source = nil
        onReplaced()
        return true
    }
}
