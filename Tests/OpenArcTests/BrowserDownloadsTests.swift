// BrowserDownloadsTests.swift

import Foundation
import Testing

@Test
@MainActor func downloadsModelMergesProgressUpdatesByID() {
    var dates = [
        Date(timeIntervalSince1970: 100),
        Date(timeIntervalSince1970: 120),
    ]
    let model = BrowserDownloadsModel(dateProvider: { dates.removeFirst() })

    model.apply(BrowserDownloadUpdate(
        id: "download-1",
        fileName: "archive.zip",
        urlString: "https://example.com/archive.zip",
        fullPath: "/Users/lev/Downloads/archive.zip",
        receivedBytes: 50,
        totalBytes: 100,
        currentSpeedBytesPerSecond: 10,
        state: .inProgress,
    ))

    #expect(model.items.count == 1)
    #expect(model.items[0].progressFraction == 0.5)
    #expect(model.hasActiveDownloads)

    model.apply(BrowserDownloadUpdate(
        id: "download-1",
        fileName: "archive.zip",
        urlString: "https://example.com/archive.zip",
        fullPath: nil,
        receivedBytes: 100,
        totalBytes: 100,
        currentSpeedBytesPerSecond: 0,
        state: .completed,
    ))

    #expect(model.items.count == 1)
    #expect(model.items[0].state == .completed)
    #expect(model.items[0].fullPath == "/Users/lev/Downloads/archive.zip")
    #expect(model.items[0].finishedAt == Date(timeIntervalSince1970: 120))
    #expect(!model.hasActiveDownloads)
}

@Test
@MainActor func clearFinishedDownloadsKeepsActiveDownloads() {
    let model = BrowserDownloadsModel(dateProvider: { Date(timeIntervalSince1970: 100) })

    model.apply(BrowserDownloadUpdate(
        id: "active",
        fileName: "active.dmg",
        urlString: "https://example.com/active.dmg",
        fullPath: "/Users/lev/Downloads/active.dmg",
        receivedBytes: 25,
        totalBytes: 100,
        currentSpeedBytesPerSecond: 5,
        state: .inProgress,
    ))
    model.apply(BrowserDownloadUpdate(
        id: "done",
        fileName: "done.dmg",
        urlString: "https://example.com/done.dmg",
        fullPath: "/Users/lev/Downloads/done.dmg",
        receivedBytes: 100,
        totalBytes: 100,
        currentSpeedBytesPerSecond: 0,
        state: .completed,
    ))

    model.clearFinishedDownloads()

    #expect(model.items.map(\.id) == ["active"])
}

@Test
@MainActor func onlyARunningDownloadCanBeCanceled() {
    let model = BrowserDownloadsModel()
    var canceled = [String]()
    model.onCancel = { canceled.append($0) }
    for (id, state) in [("running", BrowserDownloadState.inProgress), ("done", .completed)] {
        model.apply(BrowserDownloadUpdate(
            id: id,
            fileName: "\(id).zip",
            urlString: "https://example.com/\(id).zip",
            fullPath: nil,
            receivedBytes: 1,
            totalBytes: 2,
            currentSpeedBytesPerSecond: 1,
            state: state,
        ))
    }
    for item in model.items {
        model.cancel(item)
    }
    #expect(canceled == ["running"])
}

@MainActor private func update(
    _ id: String, _ state: BrowserDownloadState, profile: String? = nil,
) -> BrowserDownloadUpdate {
    BrowserDownloadUpdate(
        id: id,
        fileName: "\(id).zip",
        urlString: "https://example.com/\(id).zip",
        fullPath: "/tmp/\(id).zip",
        receivedBytes: 10,
        totalBytes: 100,
        currentSpeedBytesPerSecond: 5,
        state: state,
        profileCachePath: profile,
    )
}

@Test
@MainActor func finishedDownloadsOutliveTheWindowAndReachTheProfilesOtherWindows() {
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("Downloads-\(UUID()).json")
    defer { try? FileManager.default.removeItem(at: file) }
    let history = BrowserDownloadHistory(fileURL: file)
    let first = BrowserDownloadsModel(history: history)
    let second = BrowserDownloadsModel(history: history)

    first.apply(update("a", .inProgress))
    #expect(history.items.isEmpty, "A running download is not history yet")
    first.apply(update("a", .completed))
    first.apply(update("b", .canceled))
    #expect(Set(second.items.map(\.id)) == ["a", "b"], "The other window lists them at once")

    let relaunched = BrowserDownloadsModel(history: BrowserDownloadHistory(fileURL: file))
    #expect(Set(relaunched.items.map(\.fileName)) == ["a.zip", "b.zip"])
    #expect(relaunched.items.first { $0.fileName == "a.zip" }?.state == .completed)
    #expect(relaunched.items.allSatisfy { $0.currentSpeedBytesPerSecond == 0 })
    relaunched.apply(update("a", .completed))
    #expect(relaunched.items.count == 3, "The engine's new download 'a' is not the kept one")

    second.clearFinishedDownloads()
    #expect(first.items.isEmpty, "Clear Downloads clears every window")
    #expect(BrowserDownloadHistory(fileURL: file).items.isEmpty)
}

@Test
@MainActor func aWindowWithoutHistoryKeepsItsDownloadsToItself() {
    let model = BrowserDownloadsModel()
    model.apply(update("c", .completed))
    #expect(model.items.map(\.id) == ["c"])
}

@Test @MainActor func exitDismissesTheCommandBarBeforeDownloadsAndKeepsTheSelectedTab() {
    let f = SidebarDragFixture()
    f.model.selectTab(id: f.id("x"))
    f.model.openLibrary(section: .downloads)
    f.model.presentCommandBar()
    #expect(f.model.performExit())
    #expect(!f.model.commandBarModel.isPresented)
    #expect(f.model.librarySection == .downloads)
    #expect(f.model.performExit())
    #expect(f.model.librarySection == nil)
    #expect(f.model.selectedTabID == f.id("x"))
    #expect(!f.model.performExit())
    f.model.toggleLibrary()
    #expect(f.model.librarySection == .downloads)
}

@Test @MainActor func pageEscapesPairOnlyInTheSameWindow() throws {
    let first = SidebarDragFixture()
    let second = SidebarDragFixture(windowMode: .incognito)
    first.model.selectTab(id: first.id("x"))
    try second.model.openURLInNewTab(#require(URL(string: "https://private.example/")))
    second.driver.flushPendingCreateEvents()
    let privateID = try #require(second.model.selectedTabID)
    for window in [first, second] {
        window.model.openLibrary(section: .downloads)
        #expect(window.model.librarySection == .downloads)
    }

    #expect(!first.model.performExitForEscape(.page, at: 1))
    #expect(!second.model.performExitForEscape(.page, at: 1.17))
    #expect(second.model.librarySection == .downloads)
    #expect(second.model.performExitForEscape(.page, at: 1.34))
    #expect(second.model.librarySection == nil)
    #expect(first.model.librarySection == .downloads)
    #expect(first.model.selectedTabID == first.id("x"))
    #expect(second.model.selectedTabID == privateID)
}

@Test @MainActor func pageEscapesResetOnTabChangesAndTextFieldInput() {
    let f = SidebarDragFixture()
    let model = f.model
    model.selectTab(id: f.id("x"))
    model.openLibrary(section: .downloads)
    #expect(!model.performExitForEscape(.page, at: 1))
    model.selectTab(id: f.id("y"))
    #expect(!model.performExitForEscape(.page, at: 1.1))
    model.selectTab(id: f.id("x"))
    model.selectTab(id: f.id("y"))
    #expect(!model.performExitForEscape(.page, at: 1.2))
    #expect(!model.performExitForEscape(.textField, at: 1.3))
    #expect(!model.performExitForEscape(.page, at: 1.4))
    #expect(model.librarySection == .downloads)
    #expect(model.performExitForEscape(.page, at: 1.5))
    #expect(model.librarySection == nil)
    #expect(model.selectedTabID == f.id("y"))
}

@Test @MainActor func nextLibraryVisitShowsNewestDownloadAndProgressKeepsTheChosenSection() {
    let f = SidebarDragFixture()
    f.model.openLibrary(section: .archive)
    f.driver.onDownloadUpdated?(update("old", .inProgress))
    #expect(f.model.librarySection == .archive)
    f.model.closeLibrary()
    f.driver.onDownloadUpdated?(update("new", .completed))
    #expect(f.model.librarySection == nil)
    f.model.toggleLibrary()
    #expect(f.model.librarySection == .downloads)
    f.model.openLibrary(section: .media)
    f.model.closeLibrary()
    f.driver.onDownloadUpdated?(update("old", .completed))
    f.model.toggleLibrary()
    #expect(f.model.librarySection == .media)
    #expect(f.model.downloadsModel.items.map(\.id) == ["new", "old"])
    #expect(f.model.downloadLaunch?.id == "new")
}

@MainActor private func downloadWindow(
    home: BrowserDownloadHistory,
    work: BrowserDownloadHistory,
) -> SidebarDragFixture {
    let downloads = BrowserDownloadsModel(history: home, historyForProfile: { $0 == "/profiles/Work" ? work : nil })
    let f = SidebarDragFixture(pinned: [], apps: ["mail"], downloadsModel: downloads)
    f.model.profileDirectories = BrowserSpaceProfileDirectories(
        windowProfile: "Default",
        profiles: { [] },
        cachePath: { "/profiles/\($0)" },
    )
    f.model.selectTab(id: f.id("x"))
    f.model.setProfile("Work", forSpaceID: "s")
    f.driver.flushPendingCreateEvents()
    return f
}

@Test @MainActor func quitCountsEachTransferOnceEvenWhenNoWindowShowsItsProfile() {
    let dock = BrowserDockDownloads()
    let home = BrowserDownloadHistory(fileURL: nil)
    let work = BrowserDownloadHistory(fileURL: nil)
    let windows = (0..<2).map { _ in
        BrowserDownloadsModel(history: home, historyForProfile: { $0 == "/profiles/Work" ? work : nil })
    }
    dock.register(home)
    dock.register(work)
    dock.register(work)
    windows[0].apply(update("file", .inProgress, profile: "/profiles/Work"))

    func idleInstallDue() -> Bool {
        coreIdleInstallDue(state: CoreIdleInstallState(
            updateReady: true,
            idleSeconds: 600,
            mediaActive: false,
            downloadsActive: dock.progress.activeCount > 0,
        ))
    }

    for visible in 0...windows.count {
        #expect(!idleInstallDue())
        if visible > 0 {
            windows[visible - 1].selectProfile("/profiles/Work")
        }
        #expect(windows.filter(\.hasActiveDownloads).count == visible)
        let count = dock.progress.activeCount
        #expect(count == 1)
        let policy = BrowserQuitWarningPolicy(warnsBeforeQuitting: false, openTabCount: 0, activeDownloadCount: count)
        #expect(policy.warning == .downloads)
    }

    windows[0].apply(update("file", .inProgress))
    #expect(dock.progress.activeCount == 2)
    windows[0].apply(update("file", .completed, profile: "/profiles/Work"))
    #expect(dock.progress.activeCount == 1)
    windows[0].apply(update("file", .canceled))
    #expect(dock.progress.activeCount == 0)
    #expect(idleInstallDue())
}

@Test @MainActor func delayedTabAndPeekDownloadsReachOnlyTheirOriginalProfile() throws {
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
    defer { try? FileManager.default.removeItem(at: root) }
    let homeFile = root.appendingPathComponent("Default.json")
    let workFile = root.appendingPathComponent("Work.json")
    let home = BrowserDownloadHistory(fileURL: homeFile)
    let work = BrowserDownloadHistory(fileURL: workFile)
    let f = downloadWindow(home: home, work: work)
    let path = try #require(f.driver.profileCachePathForNewTabs)
    #expect(path == "/profiles/Work")
    f.driver.showPeek(withURLString: "https://example.com/peek")
    f.model.selectSpace(id: "t")
    #expect(f.driver.profileCachePathForNewTabs == nil)
    f.model.openLibrary(section: .media)
    f.model.closeLibrary()
    f.driver.emitDownloadUpdate(update("tab", .completed, profile: path))
    f.driver.emitDownloadUpdate(update("peek", .inProgress, profile: path))
    #expect(f.model.downloadsModel.items.isEmpty)
    #expect(f.model.downloadLaunch == nil)
    f.model.toggleLibrary()
    #expect(f.model.librarySection == .media)
    f.model.closeLibrary()
    #expect(BrowserDownloadHistory(fileURL: workFile).items.map(\.fileName) == ["tab.zip"])
    f.driver.emitDownloadUpdate(update("peek", .completed, profile: path))
    #expect(f.model.downloadsModel.items.isEmpty)
    #expect(home.items.isEmpty)
    #expect(!FileManager.default.fileExists(atPath: homeFile.path))
    #expect(Set(BrowserDownloadHistory(fileURL: workFile).items.map(\.fileName)) == ["tab.zip", "peek.zip"])
    f.model.selectSpace(id: "s")
    #expect(Set(f.model.downloadsModel.items.map(\.id)) == ["tab", "peek"])
    #expect(f.model.downloadLaunch == nil)
}

@Test @MainActor func splitDownloadStaysCancelableAfterSwitchingSpacesAndAcrossWindows() throws {
    let home = BrowserDownloadHistory(fileURL: nil)
    let work = BrowserDownloadHistory(fileURL: nil)
    let f = downloadWindow(home: home, work: work)
    let peer = BrowserDownloadsModel(history: work)
    let path = try #require(f.driver.profileCachePathForNewTabs)
    #expect(f.model.openInSplitView(tabID: f.id("y")))
    f.model.selectTab(id: f.id("x"))
    f.driver.emitDownloadUpdate(update("pane", .inProgress, profile: path))
    #expect(f.model.downloadLaunch?.id == "pane")
    f.model.selectSpace(id: "t")
    #expect(f.model.downloadLaunch == nil)
    #expect(!f.model.downloadsModel.hasActiveDownloads)
    #expect(peer.hasActiveDownloads)
    f.driver.emitDownloadUpdate(update("home", .completed))
    f.model.selectSpace(id: "s")
    let item = try #require(f.model.downloadsModel.items.first)
    #expect(item.id == "pane")
    f.model.downloadsModel.cancel(item)
    #expect(f.driver.canceledDownloadIDs == ["pane"])
    f.model.setProfile("Default", forSpaceID: "s")
    f.driver.emitDownloadUpdate(update("pane", .canceled, profile: path))
    #expect(peer.items.first?.state == .canceled)
    #expect(f.model.downloadsModel.items.map(\.id) == ["home"])
    peer.clearFinishedDownloads()
    #expect(work.items.isEmpty)
    #expect(home.items.map(\.id) == ["home"])
}

@Test @MainActor func favoriteUsesTheWindowProfileInsideAnotherProfilesSpace() throws {
    let home = BrowserDownloadHistory(fileURL: nil)
    let work = BrowserDownloadHistory(fileURL: nil)
    let f = downloadWindow(home: home, work: work)
    let path = try #require(f.driver.profileCachePathForNewTabs)
    f.driver.emitDownloadUpdate(update("work", .completed, profile: path))
    f.model.selectTab(id: f.id("mail"))
    #expect(f.model.selectedSpaceID == "s")
    #expect(f.model.downloadsModel.items.isEmpty)
    f.driver.emitDownloadUpdate(update("favorite", .inProgress))
    #expect(f.model.downloadsModel.hasActiveDownloads)
    f.model.selectTab(id: f.id("x"))
    f.driver.emitDownloadUpdate(update("favorite", .completed))
    #expect(f.model.downloadsModel.items.map(\.id) == ["work"])
    #expect(home.items.map(\.id) == ["favorite"])
    f.driver.emitDownloadUpdate(update("unknown", .completed, profile: "/unregistered/Work"))
    #expect(home.items.map(\.id) == ["favorite"])
    #expect(work.items.map(\.id) == ["work"])
}

@Test @MainActor func privatePeekDoesNotJoinAnotherWindowsHistory() throws {
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("Downloads-\(UUID()).json")
    defer { try? FileManager.default.removeItem(at: file) }
    let incognito = SidebarDragFixture(windowMode: .incognito)
    incognito.driver.showPeek(withURLString: "https://example.com/private")
    let regular =
        SidebarDragFixture(downloadsModel: BrowserDownloadsModel(history: BrowserDownloadHistory(fileURL: file)))
    incognito.driver.emitDownloadUpdate(update("private", .inProgress))
    #expect(regular.model.downloadsModel.items.isEmpty)
    let item = try #require(incognito.model.downloadsModel.items.first)
    incognito.model.downloadsModel.cancel(item)
    #expect(incognito.driver.canceledDownloadIDs == ["private"])
    incognito.driver.emitDownloadUpdate(update("private", .completed))
    #expect(incognito.model.downloadsModel.items.first?.state == .completed)
    #expect(regular.model.downloadsModel.items.isEmpty)
    #expect(!FileManager.default.fileExists(atPath: file.path))
}

@Test @MainActor func aTransferredPageKeepsItsDownloadsInABlankWindow() throws {
    let home = BrowserDownloadHistory(fileURL: nil)
    let work = BrowserDownloadHistory(fileURL: nil)
    let downloads = BrowserDownloadsModel(history: home, historyForProfile: { $0 == "/profiles/Work" ? work : nil })
    let f = SidebarDragFixture(downloadsModel: downloads, windowMode: .blank)
    let page = BrowserTabPageHandoff(
        page: "transferred" as NSString, canGoBack: false, canGoForward: false, isLoading: false,
        profileCachePath: "/profiles/Work", urlString: "https://example.com/transferred",
    )
    _ = try #require(f.model.adoptPageAsNewTab(page, makeActive: true))
    f.driver.emitDownloadUpdate(update("transfer", .inProgress, profile: page.profileCachePath))
    #expect(downloads.hasActiveDownloads)
    f.model.createNewTab()
    #expect(downloads.items.isEmpty)
    f.driver.emitDownloadUpdate(update("transfer", .completed, profile: page.profileCachePath))
    #expect(home.items.isEmpty)
    #expect(work.items.map(\.id) == ["transfer"])
}

@Test(arguments: ["chrome", "ladybird"])
@MainActor func downloadWithoutATabNeedsItsExplicitEngineAndProfile(engine: String) throws {
    let path = "/synthetic/Profile 1"
    let file = FileManager.default.temporaryDirectory.appendingPathComponent("Downloads-\(UUID()).json")
    defer { try? FileManager.default.removeItem(at: file) }
    let history = BrowserDownloadHistory(fileURL: file)
    let model = BrowserDownloadsModel(historyForProfile: { $0 == path ? history : nil })
    let name = Notification.Name("OpenArc\(engine.capitalized)ProfileDownload")
    var info: [String: Any] = [
        "id": "\(engine)-7", "fileName": "test", "url": "https://example.test/",
        "fullPath": "/tmp/test", "receivedBytes": NSNumber(value: 36),
        "totalBytes": NSNumber(value: 36), "currentSpeed": NSNumber(value: 0), "state": "completed",
    ]
    #expect(BrowserDownloadUpdate.engineProfileDownload(.init(name: name, object: path, userInfo: info)) == nil)
    info["profilePath"] = path
    #expect(BrowserDownloadUpdate.engineProfileDownload(.init(
        name: name,
        object: "/synthetic/Default",
        userInfo: info,
    )) == nil)
    let wrong = Notification
        .Name(engine == "chrome" ? "OpenArcLadybirdProfileDownload" : "OpenArcChromeProfileDownload")
    #expect(BrowserDownloadUpdate.engineProfileDownload(.init(name: wrong, object: path, userInfo: info)) == nil)
    let event = try #require(BrowserDownloadUpdate.engineProfileDownload(.init(
        name: name,
        object: path,
        userInfo: info,
    )))
    #expect(!model.apply(event))
    #expect(model.items.isEmpty)
    #expect(BrowserDownloadHistory(fileURL: file).items.map(\.fullPath) == ["/tmp/test"])
    model.selectProfile(path)
    #expect(model.items.map(\.state) == [.completed])
}
