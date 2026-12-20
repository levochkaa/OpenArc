// BrowserMobileChatThread.swift

import Foundation

/// Only the opaque identifier travels through the tab and archive stores.
struct BrowserMobileChatThread {
    struct Turn: Codable {
        let prompt: String
        var text = ""
        var complete = false
        var note = ""
    }

    let id: UUID

    private var file: URL {
        FileManager.default.urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
            .appendingPathComponent("Chats", isDirectory: true)
            .appendingPathComponent(id.uuidString)
            .appendingPathExtension("json")
    }

    static func url(_ id: UUID) -> URL { URL(string: "openarc://chat/\(id.uuidString)")! }

    static func id(in address: String) -> UUID? {
        let prefix = "openarc://chat/"
        guard address.hasPrefix(prefix) else { return nil }
        return UUID(uuidString: String(address.dropFirst(prefix.count)))
    }

    func load() -> [Turn] {
        guard let data = try? Data(contentsOf: file) else { return [] }
        return (try? JSONDecoder().decode([Turn].self, from: data)) ?? []
    }

    func save(_ turns: [Turn]) throws {
        var directory = file.deletingLastPathComponent()
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        var values = URLResourceValues()
        values.isExcludedFromBackup = true
        try directory.setResourceValues(values)
        try JSONEncoder().encode(turns).write(to: file, options: [.atomic, .completeFileProtection])
    }

    func remove() { try? FileManager.default.removeItem(at: file) }
}
