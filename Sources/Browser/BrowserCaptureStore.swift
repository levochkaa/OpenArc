// BrowserCaptureStore.swift

import Foundation

// MARK: - BrowserCapture

/// A picture saved to the Library from a capture, with the page it came from.
struct BrowserCapture: Codable, Equatable, Identifiable {
    enum Kind: String, Codable {
        case area
        case image
        case fullPage
    }

    let id: UUID
    let createdAt: Date
    let kind: Kind
    let pageURL: String?
    let title: String?

    var fileName: String { id.uuidString + ".png" }
}

extension BrowserCapture {
    init?(_ core: CoreCapture) {
        guard let id = UUID(uuidString: core.id) else { return nil }
        let kind: Kind =
            switch core.kind {
            case .area: .area
            case .image: .image
            case .fullPage: .fullPage
            }
        self.init(
            id: id,
            createdAt: Date(timeIntervalSince1970: core.createdAt),
            kind: kind,
            pageURL: core.pageUrl,
            title: core.title,
        )
    }

    var core: CoreCapture {
        let kind: CoreCaptureKind =
            switch self.kind {
            case .area: .area
            case .image: .image
            case .fullPage: .fullPage
            }
        return CoreCapture(
            id: id.uuidString,
            createdAt: createdAt.timeIntervalSince1970,
            kind: kind,
            pageUrl: pageURL,
            title: title,
        )
    }
}

// MARK: - BrowserCaptureStore

/// Captures saved to the Library: PNG files in one folder and an index with
/// where each came from, which the core keeps. Media lists the folder like the other picture folders.
final class BrowserCaptureStore: @unchecked Sendable {
    // MARK: Internal

    static let didChangeNotification = Notification.Name("BrowserCaptureStoreDidChange")

    /// The running browser's store, next to its session data; set at launch.
    nonisolated(unsafe) static var shared: BrowserCaptureStore?

    let directory: URL

    // MARK: Private

    private let core: CoreCaptureStore

    /// Newest first.
    var captures: [BrowserCapture] {
        core.captures().compactMap(BrowserCapture.init)
    }

    init(directory: URL, fileManager _: FileManager = .default) {
        self.directory = directory
        self.core = CoreCaptureStore(directory: directory.path)
    }

    func fileURL(for capture: BrowserCapture) -> URL {
        directory.appendingPathComponent(capture.fileName, isDirectory: false)
    }

    /// The capture a file in the folder belongs to.
    func capture(forFileURL url: URL) -> BrowserCapture? {
        core.captureForFile(path: url.path).flatMap(BrowserCapture.init)
    }

    @discardableResult func save(
        png: Data,
        kind: BrowserCapture.Kind,
        pageURL: String?,
        title: String?,
        now: Date = Date(),
    ) -> BrowserCapture? {
        let draft = BrowserCapture(id: UUID(), createdAt: now, kind: kind, pageURL: pageURL, title: title)
        guard let saved = core.save(
            png: png,
            kind: draft.core.kind,
            pageUrl: pageURL,
            title: title,
            now: now.timeIntervalSince1970,
        )
        .flatMap(BrowserCapture.init) else { return nil }
        notifyChange()
        return saved
    }

    /// Replaces the picture of a saved capture, after an edit.
    func replacePNG(_ png: Data, of capture: BrowserCapture) {
        guard core.replacePng(png: png, capture: capture.core) else { return }
        notifyChange()
    }

    func delete(_ capture: BrowserCapture) {
        core.delete(capture: capture.core)
        notifyChange()
    }

    private func notifyChange() {
        NotificationCenter.default.post(name: Self.didChangeNotification, object: self)
    }
}
