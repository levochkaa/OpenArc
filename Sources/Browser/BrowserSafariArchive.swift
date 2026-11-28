// BrowserSafariArchive.swift

import Foundation

// MARK: - BrowserSafariArchive

/// The ZIP Safari writes with File > Export Browsing Data: `Bookmarks.html`,
/// one `History.json` per Safari profile and `Passwords.csv`. The core reads it.
struct BrowserSafariArchive {
    let url: URL

    /// Entries of a history file, whose metadata says `"data_type": "history"`;
    /// nil for any other JSON.
    static func historyDocuments(fromJSON data: Data) -> [BrowserSearchDocument]? {
        coreImportSafariHistoryDocuments(data: data)?.map(BrowserSearchDocument.init)
    }

    /// Passwords from the `Title,URL,Username,Password,Notes,OTPAuth` file,
    /// found by their column names.
    static func logins(fromCSV data: Data) -> [(login: BrowserSavedLogin, password: String)] {
        browserSavedLogins(coreImportSafariLogins(data: data))
    }

    /// Fields of a comma-separated text, with quoted fields holding commas,
    /// line breaks and doubled quotes.
    static func csvRows(_ text: String) -> [[String]] {
        coreImportCsvRows(text: text)
    }

    /// Nil when the archive cannot be opened or holds no bookmarks file.
    func bookmarkItems() -> [BrowserBookmarkImportItem]? {
        accessing {
            coreImportSafariArchiveBookmarks(
                archive: url.path,
                untitledFolder: BrowserStrings.bookmarksUntitledFolder,
            )?.map(BrowserBookmarkImportItem.init)
        }
    }

    /// Pages from every profile's history, a page visited in several counted once.
    func history(limit: Int = 50000) -> [BrowserSearchDocument] {
        accessing {
            coreImportSafariArchiveHistory(archive: url.path, limit: Int64(limit)).map(BrowserSearchDocument.init)
        }
    }

    func logins() -> [(login: BrowserSavedLogin, password: String)] {
        accessing { browserSavedLogins(coreImportSafariArchiveLogins(archive: url.path)) }
    }

    /// A file the person picked is readable only while its security scope is open.
    private func accessing<T>(_ read: () -> T) -> T {
        let didStartAccessing = url.startAccessingSecurityScopedResource()
        defer {
            if didStartAccessing {
                url.stopAccessingSecurityScopedResource()
            }
        }
        return read()
    }
}
