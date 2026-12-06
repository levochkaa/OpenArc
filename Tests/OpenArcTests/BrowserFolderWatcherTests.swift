// BrowserFolderWatcherTests.swift

import Foundation
import Testing

@MainActor struct BrowserFolderWatcherTests {
    /// Each of several quick edits to one file in place reaches the watcher, as a userscript or theme saved again and
    /// again in an editor does. FSEvents alone held such edits back for seconds and sometimes lost the last one.
    @Test func everyQuickEditToOneFileIsReported() async throws {
        let folder = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserFolderWatcherTests-\(UUID().uuidString)", isDirectory: true)
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let file = folder.appendingPathComponent("smoke.user.js")
        try Data("first".utf8).write(to: file)

        var seen = [String]()
        let watcher = BrowserFolderWatcher(folder: folder, latency: 0.05) {
            seen.append((try? String(contentsOf: file, encoding: .utf8)) ?? "")
        }
        for marker in ["second", "third", "fourth", "fifth"] {
            // Written in place, as a script that opens the file and writes it does.
            let handle = try FileHandle(forWritingTo: file)
            try handle.truncate(atOffset: 0)
            try handle.write(contentsOf: Data(marker.utf8))
            try handle.close()
            let deadline = Date().addingTimeInterval(2)
            while seen.last != marker, Date() < deadline {
                try await Task.sleep(for: .milliseconds(20))
            }
            #expect(seen.last == marker, "seen \(seen)")
        }

        // A file added in a new folder is reported too.
        let plugin = folder.appendingPathComponent("plugin", isDirectory: true)
        try FileManager.default.createDirectory(at: plugin, withIntermediateDirectories: true)
        let count = seen.count
        let deadline = Date().addingTimeInterval(2)
        while seen.count == count, Date() < deadline {
            try await Task.sleep(for: .milliseconds(20))
        }
        #expect(seen.count > count)
        withExtendedLifetime(watcher) {}
    }
}
