// BrowserMaxCoordinator.swift

import AppKit
import Combine
import OSLog

// MARK: - BrowserDownloadRename

/// A download Tidy Downloads renamed, offered for undo until dismissed.
struct BrowserDownloadRename: Equatable, Identifiable {
    let id: String
    let oldName: String
    let newName: String
    let oldURL: URL
    let newURL: URL
}

// MARK: - BrowserLinkPreview

/// A 5-Second Preview: the link, where the pointer met it, and how far the summary is.
struct BrowserLinkPreview: Equatable {
    enum Phase: Equatable {
        case loading
        case ready(BrowserLinkSummary)
        case failed
    }

    let url: URL
    var title: String?
    var phase: Phase
}

// MARK: - BrowserMaxCoordinator

/// Runs a window's Max features against its model: titles for newly pinned
/// tabs, names for finished downloads, and the state their views show.
@MainActor final class BrowserMaxCoordinator: ObservableObject {
    // MARK: Tidy Tabs

    /// Today tabs a Space needs before the Tidy button shows.
    static let tidyTabsMinimumCount = 6

    // MARK: Private

    private static let logger = Logger(subsystem: "com.levochkaa.OpenArc", category: "Max")
    private static let renameCardDuration: TimeInterval = 8

    // MARK: Internal

    /// The latest renamed download, while its card shows.
    @Published private(set) var downloadRename: BrowserDownloadRename?
    /// The link preview on screen.
    @Published private(set) var linkPreview: BrowserLinkPreview?

    /// Pinned tabs Tidy Tab Titles just renamed, whose rows say how to rename them.
    private(set) var renameHintTabIDs = Set<String>() {
        didSet { model?.objectWillChange.send() }
    }

    /// Spaces whose Today tabs are being sorted now.
    private(set) var tidyingSpaceIDs = Set<String>() {
        didSet { model?.objectWillChange.send() }
    }

    // MARK: Ask on Page

    /// The answer to a question asked in Find, about the page on screen.
    @Published private(set) var pageAnswer: BrowserCommandBarAnswer? {
        // Find is drawn from the window model.
        didSet { model?.objectWillChange.send() }
    }

    private weak var model: BrowserChromeModel?
    private var titleTasks = [String: Task<Void, Never>]()
    private var renamedDownloadIDs = Set<String>()
    private var dismissTask: Task<Void, Never>?
    private var automaticTidyWork: DispatchWorkItem?
    private var automaticTidyDates = [String: Date]()
    private var instantLinksTask: Task<Void, Never>?
    private var pageAnswerTask: Task<Void, Never>?
    private var hoveredLink: URL?
    private var isShiftDown = false
    private var isPreviewHeld = false
    private var previewWork: DispatchWorkItem?
    private var previewTask: Task<Void, Never>?
    private var previewCache = [URL: (title: String?, summary: BrowserLinkSummary)]()
    private var previewCacheOrder = [URL]()

    var preferences: BrowserUserPreferencesStore? { model?.userPreferencesStore }

    init(model: BrowserChromeModel) {
        self.model = model
    }

    // MARK: 5-Second Previews

    /// Sites whose links preview on a rest, without Shift: search results and link lists.
    static func previewsOnRest(pageURL: URL?) -> Bool {
        guard let host = pageURL?.host?.lowercased() else { return false }
        let path = pageURL?.path ?? ""
        if host == "news.ycombinator.com" {
            return true
        }
        if host.hasPrefix("www.google.") || host.hasPrefix("google.") {
            return path == "/search"
        }
        if host == "duckduckgo.com" || host == "html.duckduckgo.com" || host == "www.bing.com" {
            return true
        }
        return false
    }

    /// Whether Group Tabs by Topic sorts a Space now.
    static func wantsAutomaticTidy(todayCount: Int, ungroupedCount: Int, lastTidy: Date?, now: Date = Date()) -> Bool {
        guard todayCount >= tidyTabsMinimumCount, ungroupedCount >= 3 else { return false }
        return lastTidy.map { now.timeIntervalSince($0) >= 300 } ?? true
    }

    /// The name, or the name with " (1)", " (2)"… when a file already has it.
    private static func availableURL(_ url: URL) -> URL {
        let manager = FileManager.default
        guard manager.fileExists(atPath: url.path) else { return url }
        let base = url.deletingPathExtension().lastPathComponent
        let pathExtension = url.pathExtension
        let folder = url.deletingLastPathComponent()
        for number in 1...99 {
            let name = pathExtension.isEmpty ? "\(base) (\(number))" : "\(base) (\(number)).\(pathExtension)"
            let candidate = folder.appendingPathComponent(name)
            if !manager.fileExists(atPath: candidate.path) {
                return candidate
            }
        }
        return url
    }

    /// On in Settings and runnable on this Mac now.
    func isActive(_ feature: BrowserMaxFeature) -> Bool {
        guard let model, !model.isIncognito, model.userPreferencesStore.maxSettings.isEnabled(feature) else {
            return false
        }
        return BrowserIntelligence.shared.availability.isAvailable
    }

    // MARK: Tidy Tab Titles

    /// Tabs that went from Today to pinned get a shorter title, unless the
    /// person named them.
    func tabsDidChange(from oldTabs: [BrowserChromeModel.Tab], to newTabs: [BrowserChromeModel.Tab]) {
        scheduleAutomaticTidy()
        guard isActive(.tidyTabTitles), let model, !model.isMaxTabChangeExternal else { return }
        let oldPlacements = Dictionary(oldTabs.map { ($0.id, $0.placement) }, uniquingKeysWith: { first, _ in first })
        for tab in newTabs where tab.placement == .spacePinned || tab.placement == .app {
            guard oldPlacements[tab.id] == .temporary, tab.userTitleOverride == nil,
                  !titleTasks.keys.contains(tab.id) else { continue }
            tidyTitle(ofTabID: tab.id)
        }
    }

    func canTidyTabs(inSpaceID spaceID: String) -> Bool {
        guard isActive(.tidyTabs), let model else { return false }
        return model.todayTabs(inSpaceID: spaceID).count >= Self.tidyTabsMinimumCount
    }

    /// Sorts the Space's Today tabs into headed groups by topic. A sort the
    /// person did not ask for fails without a sound.
    func tidyTabs(inSpaceID spaceID: String, quietly: Bool = false) {
        // A second press while it sorts does nothing.
        guard let model, !tidyingSpaceIDs.contains(spaceID) else { return }
        // Tabs in folders are the person's own grouping and stay where they are.
        let inFolders = Set(model.todayGroupsByTabID(inSpaceID: spaceID).filter(\.value.showsAsFolder).keys)
        let tabs = model.todayTabs(inSpaceID: spaceID).filter { !inFolders.contains($0.id) }
        guard tabs.count >= 2 else { return }
        let entries = tabs.map { tab in
            BrowserMaxTasks.TabEntry(
                title: tab.displayTitle,
                host: tab.pageURL?.host.map(BrowserURLDisplayFormatter.hostDisplayString(forHost:)) ?? "",
            )
        }
        let ids = tabs.map(\.id)
        tidyingSpaceIDs.insert(spaceID)
        Task { [weak self] in
            defer { self?.tidyingSpaceIDs.remove(spaceID) }
            do {
                let groups = try await BrowserMaxTasks.tidyTabs(entries)
                guard let model = self?.model, !groups.isEmpty else {
                    if !quietly { NSSound.beep() }
                    return
                }
                model.applyTodayGroups(
                    groups.map { (title: $0.name, tabIDs: $0.tabs.map { ids[$0] }) },
                    inSpaceID: spaceID,
                )
            } catch {
                Self.logger.info("Tidy Tabs: no groups: \(String(describing: error))")
                if !quietly { NSSound.beep() }
            }
        }
    }

    // MARK: Tidy Downloads

    /// Renames a finished download and shows the card with Undo.
    func downloadDidFinish(_ item: BrowserDownloadItem) {
        guard isActive(.tidyDownloads), item.state == .completed, let fileURL = item.fileURL,
              !renamedDownloadIDs.contains(item.id) else { return }
        renamedDownloadIDs.insert(item.id)
        let pageTitle = model?.selectedPageTitle
        let sourceURL = URL(string: item.urlString)
        Task { [weak self] in
            do {
                guard let newName = try await BrowserMaxTasks.tidyDownloadName(
                    fileName: fileURL.lastPathComponent,
                    sourceURL: sourceURL,
                    pageTitle: pageTitle,
                ) else { return }
                self?.applyDownloadRename(item.id, from: fileURL, to: newName)
            } catch {
                Self.logger.info("Tidy Downloads: no name for a download: \(String(describing: error))")
            }
        }
    }

    func undoDownloadRename() {
        guard let rename = downloadRename, let model else { return }
        downloadRename = nil
        dismissTask?.cancel()
        _ = model.downloadsModel.moveFile(id: rename.id, from: rename.newURL, to: rename.oldURL)
    }

    func dismissDownloadRename() {
        dismissTask?.cancel()
        downloadRename = nil
    }

    /// Keeps the card while the pointer is on it.
    func holdDownloadRename(_ isHeld: Bool) {
        dismissTask?.cancel()
        if !isHeld {
            scheduleRenameDismissal()
        }
    }

    /// The pointer is on a link now, or on none.
    func linkStatusDidChange(_ status: String?) {
        hoveredLink = status.flatMap(URL.init(string:)).flatMap { url in
            ["http", "https"].contains(url.scheme?.lowercased()) ? url : nil
        }
        schedulePreview()
    }

    /// Shift went down or up while the pointer rests.
    func shiftDidChange(_ isDown: Bool) {
        guard isShiftDown != isDown else { return }
        isShiftDown = isDown
        if isDown {
            schedulePreview()
        }
    }

    /// The pointer is on the preview card, which keeps it open.
    func holdLinkPreview(_ isHeld: Bool) {
        isPreviewHeld = isHeld
        if !isHeld {
            schedulePreview()
        }
    }

    func dismissLinkPreview() {
        previewWork?.cancel()
        previewTask?.cancel()
        linkPreview = nil
        isPreviewHeld = false
    }

    /// Find offers Ask for text that reads as a question: three words or more, or a question mark.
    func offersAskOnPage(for query: String) -> Bool {
        guard isActive(.askOnPage) else { return false }
        let trimmed = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let words = trimmed.split(whereSeparator: \.isWhitespace)
        return words.count >= 3 || (trimmed.hasSuffix("?") && trimmed.count > 3)
    }

    /// Reads the shown page and streams the model's answer to `question`.
    func askOnPage(_ question: String) {
        let question = question.trimmingCharacters(in: .whitespacesAndNewlines)
        guard isActive(.askOnPage), !question.isEmpty, let model, let tabID = model.selectedTabID else { return }
        pageAnswerTask?.cancel()
        pageAnswer = BrowserCommandBarAnswer(question: question)
        let title = model.selectedPageTitle
        model
            .evaluateJavaScript(
                "(document.body && document.body.innerText) || ''",
                inTabWithID: tabID,
            ) { [weak self] text in
                guard let self, pageAnswer?.question == question else { return }
                let pageText = text ?? ""
                guard !pageText.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty else {
                    pageAnswer?.isFinished = true
                    pageAnswer?.error = BrowserStrings.maxAskOnPageNoText
                    return
                }
                pageAnswerTask = Task { [weak self] in
                    do {
                        for try await partial in BrowserIntelligence.stream(
                            instructions: BrowserMaxTasks.askOnPageInstructions,
                            prompt: BrowserMaxTasks.askOnPagePrompt(question: question, title: title, text: pageText),
                        ) {
                            guard !Task.isCancelled else { return }
                            self?.pageAnswer?.text = partial
                        }
                        guard !Task.isCancelled else { return }
                        self?.pageAnswer?.isFinished = true
                    } catch {
                        guard !Task.isCancelled else { return }
                        self?.pageAnswer?.isFinished = true
                        self?.pageAnswer?.error = BrowserCommandBarAnswer.message(for: error)
                    }
                }
            }
    }

    func clearPageAnswer() {
        pageAnswerTask?.cancel()
        pageAnswerTask = nil
        if pageAnswer != nil {
            pageAnswer = nil
        }
    }

    // MARK: Instant Links

    /// Shift-Return on a search: a blank tab opens at once and goes to the
    /// top result; a request for several pages opens each in a tab, or side
    /// by side when asked. False leaves the search a plain one.
    func openInstantLinks(for query: String) -> Bool {
        guard isActive(.instantLinks), let model, let tabID = model.openInstantLinksTab() else { return false }
        instantLinksTask?.cancel()
        instantLinksTask = Task { [weak self] in
            await self?.runInstantLinks(query: query, firstTabID: tabID)
        }
        return true
    }

    /// Group Tabs by Topic: once the shown Space's Today has six or more
    /// tabs and three of them are in no group, the tabs are sorted by topic
    /// without a click, after the tabs have settled and at most every five
    /// minutes per Space.
    private func scheduleAutomaticTidy() {
        guard isActive(.autoTidyTabs), let model, let spaceID = model.selectedSpaceID else { return }
        automaticTidyWork?.cancel()
        let work = DispatchWorkItem { [weak self] in
            guard let self, let model = self.model, isActive(.autoTidyTabs),
                  Self.wantsAutomaticTidy(
                      todayCount: model.todayTabs(inSpaceID: spaceID).count,
                      ungroupedCount: model.todayTabs(inSpaceID: spaceID)
                          .count { model.todayGroupsByTabID(inSpaceID: spaceID)[$0.id] == nil },
                      lastTidy: self.automaticTidyDates[spaceID],
                  )
            else { return }
            automaticTidyDates[spaceID] = Date()
            tidyTabs(inSpaceID: spaceID, quietly: true)
        }
        automaticTidyWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + 8, execute: work)
    }

    /// Waits for the pointer to rest: 0.3 s with Shift, 0.5 s on sites that preview on a rest.
    /// A preview on screen leaves 0.4 s after the pointer leaves the link and the card.
    private func schedulePreview() {
        previewWork?.cancel()
        guard isActive(.fiveSecondPreviews), let model else {
            if linkPreview != nil { dismissLinkPreview() }
            return
        }
        let shift = isShiftDown || NSEvent.modifierFlags.contains(.shift)
        guard let link = hoveredLink, link != model.selectedPageURL,
              shift || Self.previewsOnRest(pageURL: model.selectedPageURL)
        else {
            guard linkPreview != nil, !isPreviewHeld else { return }
            let work = DispatchWorkItem { [weak self] in
                guard let self, !isPreviewHeld, hoveredLink != linkPreview?.url else { return }
                dismissLinkPreview()
            }
            previewWork = work
            DispatchQueue.main.asyncAfter(deadline: .now() + 0.4, execute: work)
            return
        }
        guard linkPreview?.url != link else { return }
        let work = DispatchWorkItem { [weak self] in
            guard let self, hoveredLink == link else { return }
            startPreview(of: link)
        }
        previewWork = work
        DispatchQueue.main.asyncAfter(deadline: .now() + (shift ? 0.3 : 0.5), execute: work)
    }

    private func startPreview(of url: URL) {
        previewTask?.cancel()
        if let cached = previewCache[url] {
            linkPreview = BrowserLinkPreview(url: url, title: cached.title, phase: .ready(cached.summary))
            return
        }
        linkPreview = BrowserLinkPreview(url: url, title: nil, phase: .loading)
        previewTask = Task { [weak self] in
            guard let html = await BrowserLinkFetch.html(at: url) else {
                self?.finishPreview(url, title: nil, summary: nil)
                return
            }
            let page = BrowserMaxText.pageContent(fromHTML: html, baseURL: url)
            guard !Task.isCancelled else { return }
            self?.updatePreviewTitle(url, title: page.title)
            let summary = try? await BrowserMaxTasks.linkSummary(page, url: url)
            guard !Task.isCancelled else { return }
            self?.finishPreview(url, title: page.title, summary: summary)
        }
    }

    private func updatePreviewTitle(_ url: URL, title: String?) {
        guard linkPreview?.url == url else { return }
        linkPreview?.title = title
    }

    private func finishPreview(_ url: URL, title: String?, summary: BrowserLinkSummary?) {
        if let summary, !summary.headline.isEmpty {
            previewCache[url] = (title, summary)
            previewCacheOrder.removeAll { $0 == url }
            previewCacheOrder.append(url)
            if previewCacheOrder.count > 40 {
                previewCache[previewCacheOrder.removeFirst()] = nil
            }
        }
        guard linkPreview?.url == url else { return }
        linkPreview?.title = title ?? linkPreview?.title
        linkPreview?.phase = summary.map { .ready($0) } ?? .failed
    }

    /// Each search loads in a tab of its own, the first in the blank tab;
    /// each tab then goes to its first result, and further results open
    /// below it. A search with no result stays on its results page.
    private func runInstantLinks(query: String, firstTabID: String) async {
        let plan: BrowserInstantLinksPlan
        do {
            plan = try await BrowserMaxTasks.instantLinksPlan(for: query)
        } catch {
            Self.logger.info("Instant Links: no plan, one search: \(String(describing: error))")
            plan = BrowserInstantLinksPlan(searches: [query], resultsPerSearch: 1, layout: .tabs, folderName: "")
        }
        guard !Task.isCancelled, let model, let spaceID = model.tabs.first(where: { $0.id == firstTabID })?.spaceID
        else { return }
        let engine = model.userPreferencesStore.searchEngine
        var searchTabs = [String]()
        for (index, search) in plan.searches.enumerated() {
            let address = engine.searchURLString(for: search)
            if index == 0 {
                model.navigateTab(id: firstTabID, toURLString: address)
                searchTabs.append(firstTabID)
            } else if let url = URL(string: address), let tabID = model.openURLInBackgroundTab(url) {
                placeTab(tabID, below: searchTabs.last ?? firstTabID, inSpaceID: spaceID)
                searchTabs.append(tabID)
            }
        }
        let script = BrowserInstantLinksSearch.resultsScript(for: engine)
        let results = await searchResults(inTabIDs: searchTabs, script: script)
        guard !Task.isCancelled, let model = self.model else { return }
        var opened = [String]()
        var seen = Set<URL>()
        for tabID in searchTabs where model.tabs.contains(where: { $0.id == tabID }) {
            let urls = results[tabID, default: []].filter { seen.insert($0).inserted }.prefix(plan.resultsPerSearch)
            guard let first = urls.first else {
                opened.append(tabID)
                continue
            }
            model.navigateTab(id: tabID, toURLString: first.absoluteString)
            opened.append(tabID)
            var previousID = tabID
            for url in urls.dropFirst() {
                guard let extraID = model.openURLInBackgroundTab(url) else { continue }
                placeTab(extraID, below: previousID, inSpaceID: spaceID)
                opened.append(extraID)
                previousID = extraID
            }
        }
        switch plan.layout {
        case .split where opened.count > 1:
            for (anchor, tabID) in zip(opened, opened.dropFirst().prefix(3)) {
                model.openInSplitView(tabID: tabID, anchorTabID: anchor)
            }
        case .folder where model.supportsTodayFolders:
            let title = plan.folderName.isEmpty ? query : plan.folderName
            model.createTodayFolder(title: String(title.prefix(40)), tabIDs: opened, inSpaceID: spaceID)
        default:
            break
        }
    }

    /// Asks each tab for its search results until it lists some, for up to 12 s.
    private func searchResults(inTabIDs tabIDs: [String], script: String) async -> [String: [URL]] {
        var results = [String: [URL]]()
        try? await Task.sleep(for: .milliseconds(700))
        let deadline = Date().addingTimeInterval(12)
        while results.count < tabIDs.count, Date() < deadline, !Task.isCancelled {
            for tabID in tabIDs where results[tabID] == nil {
                guard let model, model.tabs.contains(where: { $0.id == tabID }) else {
                    results[tabID] = []
                    continue
                }
                let value = await withCheckedContinuation { (continuation: CheckedContinuation<String?, Never>) in
                    model.evaluateJavaScript(script, inTabWithID: tabID) { continuation.resume(returning: $0) }
                }
                let urls = BrowserInstantLinksSearch.resultURLs(fromScriptValue: value)
                if !urls.isEmpty {
                    results[tabID] = urls
                }
            }
            try? await Task.sleep(for: .milliseconds(400))
        }
        return results
    }

    /// Each new tab goes right below the one before it, not to the end of Today.
    private func placeTab(_ tabID: String, below previousID: String, inSpaceID spaceID: String) {
        guard let model, let index = model.todayTabs(inSpaceID: spaceID).firstIndex(where: { $0.id == previousID })
        else { return }
        model.moveTab(withID: tabID, toPlacement: .temporary, atSectionIndex: index + 1)
    }

    private func tidyTitle(ofTabID tabID: String) {
        guard let tab = model?.tabs.first(where: { $0.id == tabID }) else { return }
        let title = tab.pageTitle
        let url = tab.pageURL
        titleTasks[tabID] = Task { [weak self] in
            defer { self?.titleTasks[tabID] = nil }
            do {
                guard let shortTitle = try await BrowserMaxTasks.tidyTitle(title: title, url: url),
                      let self, let model, let current = model.tabs.first(where: { $0.id == tabID }),
                      current.placement != .temporary, current.userTitleOverride == nil
                else { return }
                model.applyTidyTitle(shortTitle, toTabID: tabID)
                renameHintTabIDs.insert(tabID)
                try? await Task.sleep(for: .seconds(3))
                renameHintTabIDs.remove(tabID)
            } catch {
                Self.logger.info("Tidy Tab Titles: no title: \(String(describing: error))")
            }
        }
    }

    private func applyDownloadRename(_ id: String, from oldURL: URL, to newName: String) {
        guard let model else { return }
        let newURL = Self.availableURL(oldURL.deletingLastPathComponent().appendingPathComponent(newName))
        guard model.downloadsModel.moveFile(id: id, from: oldURL, to: newURL) else { return }
        downloadRename = BrowserDownloadRename(
            id: id,
            oldName: oldURL.lastPathComponent,
            newName: newURL.lastPathComponent,
            oldURL: oldURL,
            newURL: newURL,
        )
        scheduleRenameDismissal()
    }

    private func scheduleRenameDismissal() {
        dismissTask?.cancel()
        dismissTask = Task { [weak self] in
            try? await Task.sleep(for: .seconds(Self.renameCardDuration))
            guard !Task.isCancelled else { return }
            self?.downloadRename = nil
        }
    }
}
