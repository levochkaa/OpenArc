// BrowserMobileOpenedFiles.swift

import Foundation
import UniformTypeIdentifiers

// MARK: - BrowserMobileOpenedFiles

/// Files from other apps and from Downloads that open in a tab. The app keeps its own copy of each, so the tab still
/// opens after the original moved or its permission ended.
///
/// A copy's address is `openarc-file://<id>/<name>`: it stays the same when the app's container moves, and every file
/// is an origin of its own, so one opened page cannot read another.
enum BrowserMobileOpenedFiles {
    // MARK: Internal

    static let scheme = "openarc-file"

    static let directory = FileManager.default
        .urls(for: .applicationSupportDirectory, in: .userDomainMask)[0]
        .appendingPathComponent("MobileProfile", isDirectory: true)
        .appendingPathComponent("OpenedFiles", isDirectory: true)

    /// The endings a tab shows, with the type each is served as.
    private static let types = [
        "html": "text/html", "htm": "text/html", "xhtml": "application/xhtml+xml", "xht": "application/xhtml+xml",
        "txt": "text/plain", "pdf": "application/pdf", "png": "image/png", "jpg": "image/jpeg", "jpeg": "image/jpeg",
        "gif": "image/gif", "webp": "image/webp", "avif": "image/avif", "bmp": "image/bmp", "svg": "image/svg+xml",
        "ico": "image/x-icon",
    ]

    private static let safeCharacters = CharacterSet(
        charactersIn: "ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789-._~",
    )

    static func canOpen(_ filename: String) -> Bool { types[ending(of: filename)] != nil }

    static func isAddress(_ address: String) -> Bool { url(address) != nil }

    /// The address when it names one file of one folder here, and nothing else.
    static func url(_ address: String) -> URL? {
        guard let url = URL(string: address), parts(of: url) != nil else { return nil }
        return url
    }

    /// The file's name, as the tab and the address row show it.
    static func name(of address: String?) -> String? {
        address.flatMap(URL.init(string:)).flatMap(parts)?.name
    }

    static func address(id: UUID, name: String) -> URL? {
        guard let encoded = name.addingPercentEncoding(withAllowedCharacters: safeCharacters) else { return nil }
        return url("\(scheme)://\(id.uuidString.lowercased())/\(encoded)")
    }

    static func fileURL(for url: URL, in directory: URL = directory) -> URL? {
        guard let (id, name) = parts(of: url) else { return nil }
        return folder(id, in: directory).appendingPathComponent(name, isDirectory: false)
    }

    /// How the file is served: a text file of a type unknown here shows as plain text.
    static func contentType(of name: String) -> String { types[ending(of: name)] ?? "text/plain" }

    /// Copies the file and returns the address to open. A file another app handed over by copy is removed from the
    /// inbox.
    static func take(
        _ source: URL, name: String? = nil, inPlace: Bool = true, in directory: URL = directory,
    ) async throws -> URL {
        try await Task.detached(priority: .userInitiated) {
            try copy(source, name: name ?? source.lastPathComponent, inPlace: inPlace, in: directory)
        }.value
    }

    /// Deletes the copy behind an address no tab and no archive entry holds.
    static func remove(_ address: String, in directory: URL = directory) {
        guard let url = URL(string: address), let (id, _) = parts(of: url) else { return }
        try? FileManager.default.removeItem(at: folder(id, in: directory))
    }

    /// Deletes the copies made before `date` that no address in `addresses` leads to: those of private tabs, and of
    /// tabs that closed without the archive.
    static func keepOnly(_ addresses: [String], madeBefore date: Date, in directory: URL = directory) {
        let kept = Set(addresses.compactMap { URL(string: $0).flatMap(parts)?.id })
        let folders = try? FileManager.default.contentsOfDirectory(
            at: directory, includingPropertiesForKeys: [.creationDateKey],
        )
        for folder in folders ?? [] {
            if let id = UUID(uuidString: folder.lastPathComponent), kept.contains(id) { continue }
            let made = try? folder.resourceValues(forKeys: [.creationDateKey]).creationDate
            if let made, made < date { try? FileManager.default.removeItem(at: folder) }
        }
    }

    // MARK: Private

    private static func ending(of name: String) -> String { (name as NSString).pathExtension.lowercased() }

    private static func folder(_ id: UUID, in directory: URL) -> URL {
        directory.appendingPathComponent(id.uuidString.lowercased(), isDirectory: true)
    }

    private static func parts(of url: URL) -> (id: UUID, name: String)? {
        guard let parts = URLComponents(url: url, resolvingAgainstBaseURL: false),
              parts.scheme?.lowercased() == scheme, let id = parts.host.flatMap(UUID.init(uuidString:)),
              parts.user == nil, parts.password == nil, parts.port == nil, parts.path.hasPrefix("/")
        else { return nil }
        let name = String(parts.path.dropFirst())
        guard !name.isEmpty, name != ".", name != "..", !name.contains("/"), !name.contains("\0") else { return nil }
        return (id, name)
    }

    /// The name to keep the file under, nil for one no tab shows. A name without a known ending gets the one of the
    /// file's type.
    private static func storedName(_ name: String, type: UTType?) -> String? {
        let name = BrowserMobileDownloadDisk.safeFilename(name)
        if canOpen(name) { return name }
        guard let type else { return nil }
        if let ending = type.preferredFilenameExtension, types[ending] != nil { return name + "." + ending }
        for (ending, mime) in types.sorted(by: { $0.key < $1.key })
            where UTType(filenameExtension: ending).map(type.conforms) == true && mime != "text/plain"
        {
            return name + "." + ending
        }
        return type.conforms(to: .plainText) ? name : nil
    }

    private static func copy(_ source: URL, name: String, inPlace: Bool, in directory: URL) throws -> URL {
        let hasAccess = source.startAccessingSecurityScopedResource()
        defer {
            if hasAccess { source.stopAccessingSecurityScopedResource() }
            if !inPlace { try? FileManager.default.removeItem(at: source) }
        }
        var coordination: NSError?
        var result = Result<URL, Error>.failure(CocoaError(.fileReadUnknown))
        // Waits for a file that is still in iCloud.
        NSFileCoordinator().coordinate(readingItemAt: source, options: .withoutChanges, error: &coordination) { file in
            result = Result { try store(file, name: name, in: directory) }
        }
        if let coordination { throw coordination }
        return try result.get()
    }

    private static func store(_ file: URL, name: String, in directory: URL) throws -> URL {
        let values = try file.resourceValues(forKeys: [.contentTypeKey, .isRegularFileKey])
        let id = UUID()
        guard values.isRegularFile == true, let name = storedName(name, type: values.contentType),
              let address = address(id: id, name: name)
        else { throw CocoaError(.fileReadUnsupportedScheme) }
        let files = FileManager.default
        try files.createDirectory(at: directory, withIntermediateDirectories: true)
        var root = directory
        var backup = URLResourceValues()
        backup.isExcludedFromBackup = true
        try root.setResourceValues(backup)
        let folder = folder(id, in: directory)
        try files.createDirectory(at: folder, withIntermediateDirectories: true)
        do {
            try files.copyItem(at: file, to: folder.appendingPathComponent(name, isDirectory: false))
        } catch {
            try? files.removeItem(at: folder)
            throw error
        }
        return address
    }
}
