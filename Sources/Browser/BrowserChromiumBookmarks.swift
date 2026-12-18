// BrowserChromiumBookmarks.swift

import Foundation

// MARK: - BrowserChromiumBookmarkStore

/// OpenArc's bookmarks in the engine's `Bookmarks` file; the core reads and writes it.
final class BrowserChromiumBookmarkStore: BrowserBookmarkStoring {
    // MARK: Private

    private struct ImportItems {
        let sourceWasAvailable: Bool
        let items: [BrowserBookmarkImportItem]
    }

    static let maximumSafariBookmarksFileSize = 50 * 1024 * 1024

    private let core: CoreBookmarkStore
    private let fileManager: FileManager

    init(profileDirectoryCandidates: [URL], fileManager: FileManager = .default) {
        self.core = CoreBookmarkStore(
            profileDirectories: profileDirectoryCandidates.map(\.path),
            untitledFolder: BrowserStrings.bookmarksUntitledFolder,
        )
        self.fileManager = fileManager
    }

    /// The bar, Other and Mobile bookmarks of a Chromium `Bookmarks` file, in that order.
    static func importItems(fromChromiumBookmarksURL bookmarkURL: URL) -> [BrowserBookmarkImportItem] {
        coreImportChromiumBookmarks(file: bookmarkURL.path).map(BrowserBookmarkImportItem.init)
    }

    /// Bookmarks from the Netscape HTML file Safari and other browsers export.
    static func importItems(fromSafariHTMLData data: Data) -> [BrowserBookmarkImportItem] {
        coreImportNetscapeBookmarks(data: data, untitledFolder: BrowserStrings.bookmarksUntitledFolder)
            .map(BrowserBookmarkImportItem.init)
    }

    private static func item(_ core: CoreBookmarkItem) -> BrowserBookmarkItem {
        BrowserBookmarkItem(
            id: core.id,
            kind: core.isFolder ? .folder : .bookmark,
            title: core.title,
            urlString: core.urlString,
            children: core.children.map(item),
        )
    }

    private static func coreItem(_ item: BrowserBookmarkImportItem) -> CoreBookmarkImportItem {
        CoreBookmarkImportItem(title: item.title, urlString: item.urlString, children: item.children.map(coreItem))
    }

    // MARK: Internal

    func loadBookmarkBarItems() -> [BrowserBookmarkItem] {
        core.bookmarkBarItems().map(Self.item)
    }

    func containsBookmark(urlString: String) -> Bool {
        core.containsBookmark(urlString: urlString)
    }

    @discardableResult func addBookmark(title: String, urlString: String) -> Bool {
        core.addBookmark(title: title, urlString: urlString)
    }

    @discardableResult func removeBookmark(urlString: String) -> Bool {
        core.removeBookmark(urlString: urlString)
    }

    @discardableResult func deleteBookmark(id: String) -> Bool {
        core.deleteBookmark(id: id)
    }

    @discardableResult func renameBookmark(id: String, title: String) -> Bool {
        core.renameBookmark(id: id, title: title)
    }

    @discardableResult func updateBookmarkAddress(id: String, urlString: String) -> Bool {
        core.updateBookmarkAddress(id: id, urlString: urlString)
    }

    @discardableResult func moveBookmark(id: String, toFolderID: String?) -> Bool {
        core.moveBookmark(id: id, toFolderId: toFolderID)
    }

    @discardableResult func moveBookmark(id: String, toFolderID: String?, atIndex index: Int) -> Bool {
        core.moveBookmarkTo(id: id, toFolderId: toFolderID, index: Int64(index))
    }

    @discardableResult func insertBookmark(
        title: String,
        urlString: String,
        toFolderID: String?,
        atIndex index: Int?,
    ) -> String? {
        core.insertBookmark(title: title, urlString: urlString, toFolderId: toFolderID, index: index.map(Int64.init))
    }

    @discardableResult func insertFolder(title: String, toFolderID: String?, atIndex index: Int?) -> String? {
        core.insertFolder(title: title, toFolderId: toFolderID, index: index.map(Int64.init))
    }

    @discardableResult func createFolder(title: String) -> String? {
        core.createFolder(title: title)
    }

    @discardableResult func importBookmarks(from source: BrowserBookmarkImportSource) -> BrowserBookmarkImportResult {
        importBookmarkItems(loadImportItems(from: source), from: source)
    }

    @discardableResult func importSafariBookmarks(from sourceURL: URL) -> BrowserBookmarkImportResult {
        importBookmarkItems(loadSafariExportImportItems(from: sourceURL), from: .safari)
    }

    @discardableResult func importBookmarksHTML(from sourceURL: URL) -> Int {
        let loaded = loadSafariExportImportItems(from: sourceURL)
        guard loaded.sourceWasAvailable, !loaded.items.isEmpty else {
            return 0
        }
        return Int(core.importItems(
            items: loaded.items.map(Self.coreItem),
            folderTitle: BrowserStrings.bookmarksImportedHTMLFolder,
        ))
    }

    @discardableResult func importBookmarkItems(
        _ items: [BrowserBookmarkImportItem],
        from source: BrowserBookmarkImportSource,
    ) -> BrowserBookmarkImportResult {
        importBookmarkItems(ImportItems(sourceWasAvailable: true, items: items), from: source)
    }

    private func importBookmarkItems(
        _ importItems: ImportItems,
        from source: BrowserBookmarkImportSource,
    ) -> BrowserBookmarkImportResult {
        guard importItems.sourceWasAvailable else {
            return BrowserBookmarkImportResult(source: source, importedCount: 0, sourceWasAvailable: false)
        }
        // Onto the bar itself while it is empty, as the bookmarks were in the other browser; else in its folder.
        let count = core.importBrowserItems(
            items: importItems.items.map(Self.coreItem),
            folderTitle: source.importedFolderTitle,
        )
        return BrowserBookmarkImportResult(source: source, importedCount: Int(count), sourceWasAvailable: true)
    }

    private func loadImportItems(from source: BrowserBookmarkImportSource) -> ImportItems {
        switch source.engine {
        case .chromium:
            return loadChromiumImportItems(from: source)
        case .firefox:
            let lists = source.importProfiles(fileManager: fileManager).compactMap {
                BrowserFirefoxProfile.bookmarkItems(profileDirectory: $0.directory)
            }
            return ImportItems(sourceWasAvailable: !lists.isEmpty, items: lists.flatMap(\.self))
        case .safari:
            return ImportItems(sourceWasAvailable: false, items: [])
        case .orion:
            let lists = source.importProfiles(fileManager: fileManager).compactMap { profile in
                coreImportProfileBookmarks(source: .orion, directory: profile.directory.path)?
                    .map(BrowserBookmarkImportItem.init)
            }
            return ImportItems(sourceWasAvailable: !lists.isEmpty, items: lists.flatMap(\.self))
        }
    }

    private func loadChromiumImportItems(from source: BrowserBookmarkImportSource) -> ImportItems {
        let bookmarkURLs = source.chromiumProfileFiles(named: "Bookmarks", fileManager: fileManager)
        guard !bookmarkURLs.isEmpty else {
            return ImportItems(sourceWasAvailable: false, items: [])
        }

        let items = bookmarkURLs.flatMap { bookmarkURL in
            Self.importItems(fromChromiumBookmarksURL: bookmarkURL)
        }
        return ImportItems(sourceWasAvailable: true, items: items)
    }

    private func loadSafariExportImportItems(from sourceURL: URL) -> ImportItems {
        let didStartAccessing = sourceURL.startAccessingSecurityScopedResource()
        defer {
            if didStartAccessing {
                sourceURL.stopAccessingSecurityScopedResource()
            }
        }

        switch sourceURL.pathExtension.lowercased() {
        case "htm",
             "html":
            guard let data = safariBookmarksHTMLData(from: sourceURL) else {
                return ImportItems(sourceWasAvailable: true, items: [])
            }
            return ImportItems(sourceWasAvailable: true, items: Self.importItems(fromSafariHTMLData: data))
        case "zip":
            return loadSafariArchiveImportItems(from: sourceURL)
        default:
            return ImportItems(sourceWasAvailable: false, items: [])
        }
    }

    private func loadSafariArchiveImportItems(from archiveURL: URL) -> ImportItems {
        ImportItems(sourceWasAvailable: true, items: BrowserSafariArchive(url: archiveURL).bookmarkItems() ?? [])
    }

    private func safariBookmarksHTMLData(from sourceURL: URL) -> Data? {
        if
            let fileSize = try? sourceURL.resourceValues(forKeys: [.fileSizeKey]).fileSize,
            fileSize > Self.maximumSafariBookmarksFileSize
        {
            return nil
        }

        return try? Data(contentsOf: sourceURL, options: .mappedIfSafe)
    }
}

// MARK: - BrowserBookmarkImportItem

/// A bookmark, or a folder of them, read from another browser.
struct BrowserBookmarkImportItem: Equatable {
    let title: String
    let urlString: String?
    let children: [BrowserBookmarkImportItem]
}

// MARK: - BrowserBookmarkSearch

enum BrowserBookmarkSearch {
    // MARK: Internal

    static func containsBookmark(in items: [BrowserBookmarkItem], urlString: String) -> Bool {
        flattenedBookmarks(in: items).contains {
            normalizedURLString($0.urlString ?? "") == normalizedURLString(urlString)
        }
    }

    static func matchingBookmarks(in items: [BrowserBookmarkItem], query: String) -> [BrowserBookmarkItem] {
        flattenedBookmarks(in: items).filter { item in
            normalized(item.displayTitle).contains(query)
                || normalized(item.urlString ?? "").contains(query)
        }
    }

    static func normalized(_ value: String) -> String {
        coreBookmarkNormalizedText(text: value)
    }

    // MARK: Private

    private static func flattenedBookmarks(in items: [BrowserBookmarkItem]) -> [BrowserBookmarkItem] {
        items.flatMap { item -> [BrowserBookmarkItem] in
            if item.isFolder {
                return flattenedBookmarks(in: item.children)
            }

            return [item]
        }
    }

    private static func normalizedURLString(_ urlString: String) -> String {
        coreBookmarkNormalizedUrl(url: urlString)
    }
}
