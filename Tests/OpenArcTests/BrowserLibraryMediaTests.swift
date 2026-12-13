// BrowserLibraryMediaTests.swift

import AppKit
import Testing

// MARK: - BrowserLibraryMediaTests

@Suite(.serialized)
@MainActor struct BrowserLibraryMediaTests {
    @Test func mediaComesFromEveryFolderNewestFirstAndOnlyPictures() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("LibraryMedia-\(UUID())")
        let downloads = root.appendingPathComponent("Downloads")
        let desktop = root.appendingPathComponent("Desktop")
        try FileManager.default.createDirectory(at: downloads, withIntermediateDirectories: true)
        try FileManager.default.createDirectory(at: desktop, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let png = try #require(NSImage(size: NSSize(width: 4, height: 4), flipped: false) { _ in true }
            .tiffRepresentation
            .flatMap { NSBitmapImageRep(data: $0)?.representation(using: .png, properties: [:]) })
        let old = downloads.appendingPathComponent("old.png")
        let new = desktop.appendingPathComponent("new.png")
        try png.write(to: old)
        try png.write(to: new)
        try Data("text".utf8).write(to: desktop.appendingPathComponent("notes.txt"))
        try FileManager.default.setAttributes(
            [.modificationDate: Date(timeIntervalSince1970: 1)],
            ofItemAtPath: old.path,
        )

        let files = BrowserLibraryNSView.mediaFiles(in: [downloads, desktop, downloads], query: "")
        #expect(
            files.map(\.lastPathComponent) == ["new.png", "old.png"],
            "Both folders, newest first, no text, no repeats",
        )
        #expect(BrowserLibraryNSView.mediaFiles(in: [downloads, desktop], query: "old")
            .map(\.lastPathComponent) == ["old.png"])
    }
}

// MARK: - BrowserLibraryDownloadRowTests

@MainActor struct BrowserLibraryDownloadRowTests {
    @Test func aFinishedDownloadNamesItsKindAndSite() {
        let detail = BrowserLibraryNSView.downloadDetail(
            fileName: "hello-world-master.zip",
            urlString: "https://codeload.github.com/octocat/Hello-World/zip/refs/heads/master",
        )
        #expect(detail == BrowserStrings.libraryDownloadKindFromHost(
            kind: BrowserStrings.libraryDownloadKindZipArchive,
            host: "github.com",
        ))
        #expect(BrowserLibraryNSView.downloadDetail(fileName: "x", urlString: "about:blank")
            == BrowserStrings.libraryDownloadKindDownload)
    }

    @Test func aDownloadsKindFollowsItsExtension() {
        let kinds = [
            "a.zip": BrowserStrings.libraryDownloadKindZipArchive,
            "a.tar.gz": BrowserStrings.libraryDownloadKindArchive,
            "a.dmg": BrowserStrings.libraryDownloadKindDiskImage,
            "a.pdf": BrowserStrings.libraryDownloadKindPDF,
            "a.png": BrowserStrings.libraryDownloadKindImage,
            "a.mp4": BrowserStrings.libraryDownloadKindMovie,
            "a.mp3": BrowserStrings.libraryDownloadKindAudio,
            "1Mb.dat": BrowserStrings.libraryDownloadKindDownload,
        ]
        for (name, kind) in kinds {
            #expect(BrowserLibraryNSView.downloadKind(fileName: name) == kind, "\(name)")
        }
    }

    @Test func libraryWeeksFollowLocalCalendarDaysAcrossClockChanges() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "America/New_York"))
        let formatter = DateFormatter()
        formatter.dateStyle = .medium
        formatter.timeStyle = .none

        for (month, day) in [(3, 9), (11, 2)] {
            let now = try #require(calendar.date(from: DateComponents(year: 2026, month: month, day: day)))
            func header(_ age: Int, weekly: Bool = true) throws -> String {
                let date = try #require(calendar.date(byAdding: .day, value: -age, to: now))
                return BrowserLibraryNSView.dayHeader(for: date, calendar: calendar, now: now, groupWeeks: weekly)
            }
            #expect(try header(0) == BrowserStrings.libraryToday)
            #expect(try header(1) == BrowserStrings.libraryYesterday)
            for (age, weeks) in [(7, 1), (13, 1), (14, 2), (21, 3), (34, 4)] {
                #expect(coreLibraryWeeksAgo(daysAgo: Int64(age)) == UInt8(weeks))
                let title = try header(age)
                #expect(title == BrowserStrings.libraryWeeksAgo(UInt8(weeks)))
            }
            for age in [2, 6, 35] {
                let date = try #require(calendar.date(byAdding: .day, value: -age, to: now))
                #expect(try header(age) == formatter.string(from: date))
            }
            let mobileDate = try #require(calendar.date(byAdding: .day, value: -7, to: now))
            #expect(try header(7, weekly: false) == formatter.string(from: mobileDate))
        }
    }

    @Test func archivedPagesListTheirAddressWithoutTheScheme() {
        #expect(BrowserLibraryNSView.archiveDetail(for: "https://www.example.com/") == "example.com")
        #expect(BrowserLibraryNSView
            .archiveDetail(for: "https://example.com/?ref=a") == "example.com/?ref=a")
        #expect(BrowserLibraryNSView.archiveDetail(for: "openarc://history/") == "openarc://history")
        #expect(BrowserLibraryNSView
            .archiveDetail(for: "view-source:https://example.com") == "view-source:https://example.com")
    }
}

// MARK: - BrowserDownloadsTrayTests

@MainActor struct BrowserDownloadsTrayTests {
    @Test func theTrayListsTheNewestFilesNewestLastWithoutUnfinishedOnes() throws {
        let root = FileManager.default.temporaryDirectory.appendingPathComponent("DownloadsTray-\(UUID())")
        try FileManager.default.createDirectory(at: root, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: root) }
        let names = ["a.txt", "b.txt", "c.txt", "d.txt", "e.txt", "f.crdownload", ".hidden"]
        for (index, name) in names.enumerated() {
            let url = root.appendingPathComponent(name)
            try Data("x".utf8).write(to: url)
            try FileManager.default.setAttributes(
                [.creationDate: Date(timeIntervalSince1970: 1_000_000 + Double(index) * 60)],
                ofItemAtPath: url.path,
            )
        }
        let entries = BrowserDownloadsTrayView.recentEntries(in: root)
        #expect(entries.count == BrowserDownloadsTrayView.maximumEntries)
        #expect(!entries.contains { $0.url.pathExtension == "crdownload" || $0.url.lastPathComponent.hasPrefix(".") })
        #expect(entries.map(\.date) == entries.map(\.date).sorted(), "The newest by the button, at the bottom")
        let newest = root.appendingPathComponent("e.txt").path
        let hiding = BrowserDownloadsTrayView.recentEntries(in: root, hiding: [newest])
        #expect(!hiding.contains { $0.url.path == newest }, "A file taken out of the tray stays out")
        #expect(hiding.count == BrowserDownloadsTrayView.maximumEntries, "and an older one takes its place")
    }

    @Test func aCanceledDownloadTakesItsPlaceByDateAndSaysWhereItCameFrom() {
        func entry(_ name: String, _ minute: Double, canceled: Bool = false) -> BrowserDownloadsTrayView.Entry {
            BrowserDownloadsTrayView.Entry(
                url: URL(fileURLWithPath: "/tmp/\(name)"),
                date: Date(timeIntervalSince1970: minute * 60),
                progress: canceled ? BrowserStrings.downloadsTrayCanceled(host: "httpbin.org") : nil,
                isCanceled: canceled,
            )
        }
        let running = BrowserDownloadsTrayView.Entry(
            url: URL(fileURLWithPath: "/tmp/big.iso"),
            date: Date(timeIntervalSince1970: 0),
            progress: "1 MB of 2 MB",
        )
        let merged = BrowserDownloadsTrayView.merged(
            files: [entry("a", 1), entry("b", 3), entry("big.iso", 0)],
            canceled: [entry("2048", 2, canceled: true)],
            running: [running],
        )
        #expect(merged.map(\.url.lastPathComponent) == ["a", "2048", "b", "big.iso"])
        #expect(merged[1].isCanceled)
        #expect(merged[1].progress == BrowserStrings.downloadsTrayCanceled(host: "httpbin.org"))
        #expect(BrowserStrings.downloadsTrayCanceled(host: nil) == BrowserStrings.downloadsCanceledDetail)
    }
}

// MARK: - BrowserLibraryRefreshTests

@MainActor struct BrowserLibraryRefreshTests {
    /// A hidden Library builds no rows on model changes; it builds them once as it shows,
    /// and a layout without new rows keeps the ones it has.
    @Test func aHiddenLibraryBuildsRowsOnlyOnceItShows() throws {
        let driver = FakeBrowserTabDriver()
        let defaults = try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("LibraryRefresh")))
        let model = BrowserChromeModel(
            tabDriver: driver,
            sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(tabs: [
                .init(urlString: "https://one.example"),
            ])),
            sessionPreferencesStore: InMemorySessionPreferencesStore(storedSelectedTabIndex: 0),
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
            shortcutStore: BrowserShortcutStore(userDefaults: defaults),
            extensionManager: FakeBrowserExtensionManager(),
            windowTitleHandler: { _ in },
            allTabsClosedHandler: {},
        )
        model.handleContextReady()
        driver.flushPendingCreateEvents()
        let window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: 600, height: 500),
            styleMask: [.borderless],
            backing: .buffered,
            defer: true,
        )
        let library = BrowserLibraryNSView(model: model)
        library.frame = NSRect(x: 0, y: 0, width: 400, height: 500)
        library.isHidden = true
        window.contentView?.addSubview(library)

        library.refresh()
        library.needsLayout = true
        library.layoutSubtreeIfNeeded()
        #expect(library.documentBuildCount == 0, "Hidden, it builds nothing")
        #expect(library.hasDeferredRefresh)

        library.isHidden = false
        library.layoutSubtreeIfNeeded()
        #expect(library.documentBuildCount == 1, "Shown, it catches up once")
        #expect(!library.hasDeferredRefresh)

        library.needsLayout = true
        library.layoutSubtreeIfNeeded()
        #expect(library.documentBuildCount == 1, "A layout without new rows keeps the rows")

        library.isHidden = true
        library.refresh()
        library.isHidden = false
        library.refresh()
        library.layoutSubtreeIfNeeded()
        #expect(library.documentBuildCount == 1, "Opening it again with the same contents keeps the rows")
    }
}

// MARK: - BrowserLibraryMediaSourceTests

@MainActor struct BrowserLibraryMediaSourceTests {
    @Test func everyFolderShowsUntilItIsTurnedOffAndTheChoiceIsKept() throws {
        let defaults = try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("MediaSources")))
        let store = BrowserUserPreferencesStore(userDefaults: defaults)
        #expect(store.hiddenMediaSources.isEmpty, "All folders by default")
        store.hiddenMediaSources.insert(.desktop)
        #expect(BrowserUserPreferencesStore(userDefaults: defaults).hiddenMediaSources == [.desktop])
        let custom = FileManager.default.temporaryDirectory.standardizedFileURL.path
        #expect(BrowserLibraryMediaSource.downloads
            .folder(downloadDirectoryPath: custom)?
            .standardizedFileURL
            .path == custom)
    }
}
