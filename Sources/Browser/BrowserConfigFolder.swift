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
///
/// Each folder and file under it has a kqueue source of its own, which reports every write as it happens. FSEvents
/// alone holds back repeated writes to one file for seconds, and sometimes never reports the last one, so an edit
/// could go unseen. Its stream stays as a backstop for what lies deeper than the sources reach.
@MainActor final class BrowserFolderWatcher {
    private static let maximumDepth = 3
    private static let maximumSources = 512

    private let folder: URL
    private let latency: TimeInterval
    private let onChange: @MainActor () -> Void
    private var stream: FSEventStreamRef?
    private var sources = [String: DispatchSourceFileSystemObject]()
    private var pendingChange: DispatchWorkItem?

    init(folder: URL, latency: TimeInterval = 0.15, onChange: @escaping @MainActor () -> Void) {
        self.folder = folder.resolvingSymlinksInPath()
        self.latency = latency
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
            MainActor.assumeIsolated { watcher.folderDidChange() }
        }
        self.stream = FSEventStreamCreate(
            nil,
            callback,
            &context,
            [self.folder.path] as CFArray,
            FSEventStreamEventId(kFSEventStreamEventIdSinceNow),
            latency,
            FSEventStreamCreateFlags(kFSEventStreamCreateFlagFileEvents | kFSEventStreamCreateFlagNoDefer),
        )
        if let stream {
            FSEventStreamSetDispatchQueue(stream, .main)
            FSEventStreamStart(stream)
        }
        watchItems()
    }

    isolated deinit {
        if let stream {
            FSEventStreamStop(stream)
            FSEventStreamInvalidate(stream)
            FSEventStreamRelease(stream)
        }
        pendingChange?.cancel()
        for source in sources.values {
            source.cancel()
        }
    }

    /// Reports the change once writes settle, and watches what the folder holds now.
    private func folderDidChange() {
        pendingChange?.cancel()
        let change = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated {
                guard let self else { return }
                self.watchItems()
                self.onChange()
            }
        }
        pendingChange = change
        DispatchQueue.main.asyncAfter(deadline: .now() + latency, execute: change)
    }

    /// A source for the folder, each folder under it and each file in them, down to `maximumDepth`.
    private func watchItems() {
        var paths = [folder.path]
        var level = [folder]
        for _ in 0..<Self.maximumDepth where paths.count < Self.maximumSources {
            var next = [URL]()
            for directory in level {
                let items = (try? FileManager.default.contentsOfDirectory(
                    at: directory,
                    includingPropertiesForKeys: [.isDirectoryKey, .isRegularFileKey],
                    options: [.skipsHiddenFiles],
                )) ?? []
                for item in items where paths.count < Self.maximumSources {
                    let values = try? item.resourceValues(forKeys: [.isDirectoryKey, .isRegularFileKey])
                    if values?.isDirectory == true {
                        paths.append(item.path)
                        next.append(item)
                    } else if values?.isRegularFile == true {
                        paths.append(item.path)
                    }
                }
            }
            level = next
        }
        let wanted = Set(paths)
        for (path, source) in sources where !wanted.contains(path) {
            source.cancel()
            sources[path] = nil
        }
        for path in paths where sources[path] == nil {
            let descriptor = open(path, O_EVTONLY)
            guard descriptor >= 0 else { continue }
            let source = DispatchSource.makeFileSystemObjectSource(
                fileDescriptor: descriptor,
                eventMask: [.write, .extend, .delete, .rename, .attrib, .link, .revoke],
                queue: .main,
            )
            source.setEventHandler { [weak self] in
                MainActor.assumeIsolated {
                    guard let self else { return }
                    // A file replaced by a rename or deleted is a new item: its source watches the old one.
                    if !source.data.isDisjoint(with: [.delete, .rename, .revoke]) {
                        source.cancel()
                        self.sources[path] = nil
                    }
                    self.folderDidChange()
                }
            }
            source.setCancelHandler { close(descriptor) }
            sources[path] = source
            source.resume()
        }
    }
}
