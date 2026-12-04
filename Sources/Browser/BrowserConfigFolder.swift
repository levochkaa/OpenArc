// BrowserConfigFolder.swift

import CoreServices
import Foundation

// MARK: - BrowserConfigFolder

/// The folder of files a person writes by hand: themes, plugins, userscripts. The core decides where it is
/// (`~/.config/openarc`, its own folder for a copy started with `--runtime-suffix`, or `OPENARC_CONFIG_DIR`).
enum BrowserConfigFolder {
    static let url: URL = {
        let environment = ProcessInfo.processInfo.environment
        let path = coreConfigDirectory(environment: CoreConfigEnvironment(
            platform: .unix,
            home: NSHomeDirectory(),
            xdgConfigHome: environment["XDG_CONFIG_HOME"],
            appData: nil,
            overrideDirectory: environment["OPENARC_CONFIG_DIR"],
            runtimeSuffix: BrowserWebAppConfiguration.current()?.isolatedRuntimeSuffix
                ?? BrowserRuntimeIdentity.suffix(arguments: ProcessInfo.processInfo.arguments),
        ))
        return URL(fileURLWithPath: path, isDirectory: true)
    }()

    /// A folder inside it, made when missing.
    static func folder(_ name: String) -> URL {
        let folder = url.appendingPathComponent(name, isDirectory: true)
        try? FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        return folder
    }

    /// The text files directly in a folder, by name; at most `limit` bytes each.
    static func textFiles(in folder: URL, limit: Int = 4 << 20) -> [(name: String, contents: String)] {
        let names = (try? FileManager.default.contentsOfDirectory(atPath: folder.path)) ?? []
        return names.sorted().compactMap { name in
            let file = folder.appendingPathComponent(name)
            guard let values = try? file.resourceValues(forKeys: [.isRegularFileKey, .fileSizeKey]),
                  values.isRegularFile == true, (values.fileSize ?? 0) <= limit,
                  let contents = try? String(contentsOf: file, encoding: .utf8)
            else { return nil }
            return (name, contents)
        }
    }
}

// MARK: - BrowserFolderWatcher

/// Calls `onChange` on the main queue shortly after anything under a folder changes: a file written in place,
/// renamed, added or removed.
final class BrowserFolderWatcher: @unchecked Sendable {
    private var stream: FSEventStreamRef?
    private let onChange: @MainActor () -> Void

    init(folder: URL, latency: TimeInterval = 0.15, onChange: @escaping @MainActor () -> Void) {
        self.onChange = onChange
        var context = FSEventStreamContext(
            version: 0,
            info: Unmanaged.passUnretained(self).toOpaque(),
            retain: nil,
            release: nil,
            copyDescription: nil,
        )
        let callback: FSEventStreamCallback = { _, info, _, _, _, _ in
            guard let info else { return }
            let watcher = Unmanaged<BrowserFolderWatcher>.fromOpaque(info).takeUnretainedValue()
            MainActor.assumeIsolated { watcher.onChange() }
        }
        self.stream = FSEventStreamCreate(
            nil,
            callback,
            &context,
            [folder.resolvingSymlinksInPath().path] as CFArray,
            FSEventStreamEventId(kFSEventStreamEventIdSinceNow),
            latency,
            FSEventStreamCreateFlags(kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagNoDefer),
        )
        if let stream {
            FSEventStreamSetDispatchQueue(stream, .main)
            FSEventStreamStart(stream)
        }
    }

    deinit {
        if let stream {
            FSEventStreamStop(stream)
            FSEventStreamInvalidate(stream)
            FSEventStreamRelease(stream)
        }
    }
}
