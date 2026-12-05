// BrowserChromeModel+PageTools.swift

import AppKit

// MARK: - BrowserChromeModel + PageTools

/// Reader, Summarize, the video viewer, Hide Distracting Items, highlights,
/// dark mode for sites, Back to Search Results and Recently Closed.
extension BrowserChromeModel {
    /// The shown page is a website the tools can work in.
    var canUsePageTools: Bool {
        guard let tab = currentTab, let scheme = URL(string: tab.urlString)?.scheme?.lowercased() else { return false }
        return scheme == "http" || scheme == "https"
    }

    /// Apple Intelligence can summarize on this Mac now.
    var canSummarizePages: Bool {
        BrowserIntelligence.currentAvailability().isAvailable
    }

    var isReaderShown: Bool {
        currentTab.map { pageTools.readerTabIDs.contains($0.id) } ?? false
    }

    var isVideoViewerShown: Bool {
        currentTab.map { pageTools.videoTabIDs.contains($0.id) } ?? false
    }

    // MARK: Reader

    /// Reader on and off for the shown page.
    @discardableResult func toggleReader() -> Bool {
        guard canUsePageTools, let tabID = currentTab?.id else { return false }
        if pageTools.readerTabIDs.contains(tabID) {
            closeReader(tabID: tabID)
        } else {
            openReader(tabID: tabID, summarize: false)
        }
        return true
    }

    func openReader(tabID: String, summarize: Bool) {
        let options = BrowserPageToolsOptions(
            settings: BrowserReaderSettings.load(),
            canSummarize: canSummarizePages,
        )
        let script = BrowserPageToolsScript.call(
            "window.__openArcMacTools.openReader(\(BrowserPageToolsScript.literal(options)))",
            readability: true,
        )
        evaluateJavaScript(script, inTabWithID: tabID) { [weak self] answer in
            guard let self else { return }
            guard answer == "opened" else {
                if summarize {
                    showSummaryCard(tabID: tabID)
                } else {
                    onPageToolNote?(BrowserStrings.readerUnavailable)
                }
                return
            }
            pageTools.readerTabIDs.insert(tabID)
            objectWillChange.send()
            schedulePageToolsPoll()
            if summarize {
                startSummary(tabID: tabID)
            }
        }
    }

    func closeReader(tabID: String) {
        pageTools.readerTabIDs.remove(tabID)
        objectWillChange.send()
        if pageTools.summaryTabID == tabID {
            pageTools.summaryTask?.cancel()
        }
        evaluateJavaScript(
            BrowserPageToolsScript.call("window.__openArcMacTools.closeReader()"),
            inTabWithID: tabID,
        ) { _ in }
    }

    // MARK: Summarize

    /// Summarize: the article in Reader with its summary on top, or a card
    /// over a page that has no article.
    @discardableResult func summarizeCurrentPage() -> Bool {
        guard canUsePageTools, let tabID = currentTab?.id else { return false }
        if pageTools.readerTabIDs.contains(tabID) {
            startSummary(tabID: tabID)
        } else {
            openReader(tabID: tabID, summarize: true)
        }
        return true
    }

    private func showSummaryCard(tabID: String) {
        let options = BrowserPageToolsOptions(
            settings: BrowserReaderSettings.load(),
            canSummarize: true,
            dark: NSApp.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua,
        )
        evaluateJavaScript(
            BrowserPageToolsScript.call(
                "window.__openArcMacTools.showSummaryCard(\(BrowserPageToolsScript.literal(options)))",
            ),
            inTabWithID: tabID,
        ) { [weak self] answer in
            guard answer == "shown" else { return }
            self?.startSummary(tabID: tabID)
        }
    }

    /// Reads the article, or the page's text, and streams the model's summary into the page.
    private func startSummary(tabID: String) {
        pageTools.summaryTask?.cancel()
        pageTools.summaryTabID = tabID
        let availability = BrowserIntelligence.currentAvailability()
        guard availability.isAvailable else {
            pushSummary(
                BrowserPageSummaryUpdate(finished: true, error: availability.message ?? BrowserStrings.maxAnswerFailed),
                tabID: tabID,
            )
            return
        }
        pushSummary(BrowserPageSummaryUpdate(), tabID: tabID)
        evaluateJavaScript(
            BrowserPageToolsScript.call("window.__openArcMacTools.readerText()", readability: true),
            inTabWithID: tabID,
        ) { [weak self] answer in
            guard let self else { return }
            struct Article: Decodable {
                var title: String?
                var text: String
            }
            guard let data = answer?.data(using: .utf8),
                  let article = try? JSONDecoder().decode(Article.self, from: data),
                  !article.text.trimmingCharacters(in: .whitespacesAndNewlines).isEmpty
            else {
                pushSummary(
                    BrowserPageSummaryUpdate(finished: true, error: BrowserStrings.maxAskOnPageNoText),
                    tabID: tabID,
                )
                return
            }
            pageTools.summaryTask = Task { @MainActor [weak self] in
                var last = Date.distantPast
                var text = ""
                do {
                    for try await partial in BrowserIntelligence.stream(
                        instructions: BrowserPageSummary.instructions,
                        prompt: BrowserPageSummary.prompt(title: article.title, text: article.text),
                    ) {
                        guard !Task.isCancelled else { return }
                        text = BrowserPageSummary.cleaned(partial)
                        if Date().timeIntervalSince(last) > 0.25 {
                            last = Date()
                            self?.pushSummary(BrowserPageSummaryUpdate(text: text), tabID: tabID)
                        }
                    }
                    guard !Task.isCancelled else { return }
                    self?.pushSummary(BrowserPageSummaryUpdate(text: text, finished: true), tabID: tabID)
                } catch {
                    guard !Task.isCancelled else { return }
                    self?.pushSummary(
                        BrowserPageSummaryUpdate(
                            text: text,
                            finished: true,
                            error: BrowserCommandBarAnswer.message(for: error),
                        ),
                        tabID: tabID,
                    )
                }
            }
        }
    }

    private func pushSummary(_ update: BrowserPageSummaryUpdate, tabID: String) {
        evaluateJavaScript(
            BrowserPageToolsScript.call(
                "window.__openArcMacTools.setSummary(\(BrowserPageToolsScript.literal(update)))",
            ),
            inTabWithID: tabID,
        ) { _ in }
    }

    // MARK: Video viewer

    /// The page's main video alone over the page, with the player's own
    /// controls for speed and subtitles; Escape puts it back.
    @discardableResult func toggleVideoViewer() -> Bool {
        guard canUsePageTools, let tabID = currentTab?.id else { return false }
        if pageTools.videoTabIDs.contains(tabID) {
            pageTools.videoTabIDs.remove(tabID)
            objectWillChange.send()
            evaluateJavaScript(
                BrowserPageToolsScript.call("window.__openArcMacTools.closeVideoViewer()"),
                inTabWithID: tabID,
            ) { _ in }
            return true
        }
        let labels = BrowserPageToolsOptions.Labels()
        evaluateJavaScript(
            BrowserPageToolsScript.call(
                "window.__openArcMacTools.openVideoViewer(\(BrowserPageToolsScript.literal(labels)))",
            ),
            inTabWithID: tabID,
        ) { [weak self] answer in
            guard let self else { return }
            guard answer == "opened" else {
                onPageToolNote?(BrowserStrings.videoViewerNoVideo)
                return
            }
            pageTools.videoTabIDs.insert(tabID)
            objectWillChange.send()
            schedulePageToolsPoll()
        }
        return true
    }

    // MARK: Polling

    /// Reader's buttons and the video viewer's close act in the page; the
    /// shown page is asked what they did while either is open.
    private func schedulePageToolsPoll() {
        guard !pageTools.isPolling, pageTools.needsPolling else { return }
        pageTools.isPolling = true
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.4) { [weak self] in
            self?.pollPageTools()
        }
    }

    private func pollPageTools() {
        pageTools.isPolling = false
        guard pageTools.needsPolling else { return }
        guard let tabID = currentTab?.id,
              pageTools.readerTabIDs.contains(tabID) || pageTools.videoTabIDs.contains(tabID)
        else {
            schedulePageToolsPoll()
            return
        }
        evaluateJavaScript(
            BrowserPageToolsScript.call("window.__openArcMacTools.poll()"),
            inTabWithID: tabID,
        ) { [weak self] answer in
            guard let self else { return }
            if let poll = BrowserPageToolsPoll.decode(answer) {
                handlePageToolsPoll(poll, tabID: tabID)
            }
            schedulePageToolsPoll()
        }
    }

    func handlePageToolsPoll(_ poll: BrowserPageToolsPoll, tabID: String) {
        if let settings = poll.settings {
            var saved = BrowserReaderSettings.load()
            saved.theme = settings.theme
            saved.font = settings.font
            saved.size = settings.size
            saved.save()
        }
        if !poll.reader, pageTools.readerTabIDs.remove(tabID) != nil {
            objectWillChange.send()
        }
        if !poll.video, pageTools.videoTabIDs.remove(tabID) != nil {
            objectWillChange.send()
        }
        if poll.summaryRequested {
            startSummary(tabID: tabID)
        }
    }

    // MARK: Hide Distracting Items

    /// Clicked parts of the page hide on this site from now on, kept in its Boost.
    @discardableResult func hideDistractingItems() -> Bool {
        guard canEditBoost, let host = currentBoostHost else { return false }
        if boostZapSession != nil {
            stopZapping()
            return true
        }
        startZapping(host: host)
        onPageToolNote?(BrowserStrings.hideDistractingItemsHint)
        return true
    }

    // MARK: Highlights

    /// Marks the selected text, keeps it for the next visit and adds it to the
    /// page's note with a link back.
    @discardableResult func highlightSelection() -> Bool {
        guard canUsePageTools, let tab = currentTab, !isIncognito else { return false }
        let urlString = tab.urlString
        evaluateJavaScript(
            BrowserPageToolsScript.call("window.__openArcMacTools.highlightSelection()"),
            inTabWithID: tab.id,
        ) { [weak self] answer in
            guard let self else { return }
            struct Selection: Decodable {
                var text: String
                var title: String?
            }
            guard let data = answer?.data(using: .utf8),
                  let selection = try? JSONDecoder().decode(Selection.self, from: data)
            else {
                onPageToolNote?(BrowserStrings.highlightNoSelection)
                return
            }
            let title = selection.title?.isEmpty == false ? selection.title! : tab.title
            let noteID = recordHighlight(selection.text, title: title, urlString: urlString)
            BrowserPageHighlights.shared.add(selection.text, urlString: urlString, noteID: noteID)
            onPageToolNote?(BrowserStrings.highlightAdded(title))
        }
        return true
    }

    /// The page's note: made on the first highlight, each highlight a quote below the link.
    private func recordHighlight(_ text: String, title: String, urlString: String) -> String? {
        guard supportsNotes else { return nil }
        let quote = text.split(separator: "\n").map { "> " + $0 }.joined(separator: "\n")
        if let noteID = BrowserPageHighlights.shared.noteID(forURLString: urlString),
           let note = notesStore.note(id: noteID)
        {
            notesStore.update(id: noteID, markdown: note.markdown + "\n\n" + quote)
            return noteID
        }
        let link = "[\(title.replacingOccurrences(of: "]", with: ")"))](\(urlString))"
        return notesStore.createNote(title: title, markdown: link + "\n\n" + quote).id
    }

    // MARK: Dark mode for sites

    var isSiteDarkModeOn: Bool {
        currentTab.flatMap { BrowserSiteDarkMode.shared.isOn(forURLString: $0.urlString) } ?? false
    }

    /// Dark Mode for This Site: the site's pages turn dark from now on, or back.
    @discardableResult func toggleSiteDarkMode() -> Bool {
        guard canUsePageTools, let tab = currentTab else { return false }
        BrowserSiteDarkMode.shared.toggle(forURLString: tab.urlString)
        objectWillChange.send()
        for other in tabs where URL(string: other.urlString)?.host == URL(string: tab.urlString)?.host {
            applyPageTools(tabID: other.id, urlString: other.urlString)
        }
        return true
    }

    /// A page that finished loading gets its site's dark mode and its highlights again.
    func applyPageTools(tabID: String, urlString: String) {
        guard let scheme = URL(string: urlString)?.scheme?.lowercased(), scheme == "http" || scheme == "https"
        else { return }
        let dark = !isIncognito && BrowserSiteDarkMode.shared.isOn(forURLString: urlString)
        applyDarkMode(dark, tabID: tabID)
        let highlights = isIncognito ? [] : BrowserPageHighlights.shared.texts(forURLString: urlString)
        if !highlights.isEmpty {
            evaluateJavaScript(
                BrowserPageToolsScript.call(
                    "window.__openArcMacTools.applyHighlights(\(BrowserPageToolsScript.literal(highlights)))",
                ),
                inTabWithID: tabID,
            ) { _ in }
        }
    }

    /// Chromium darkens the page itself, and sites with a dark theme of
    /// their own show it; other engines invert the page's colors.
    private func applyDarkMode(_ on: Bool, tabID: String) {
        guard on || pageTools.engineDarkTabIDs.contains(tabID) else {
            return
        }
        let media = on ? #"{"features":[{"name":"prefers-color-scheme","value":"dark"}]}"# : #"{"features":[]}"#
        executeDevTools(method: "Emulation.setEmulatedMedia", paramsJSON: media, tabID: tabID) { [weak self] answer in
            guard let self else { return }
            guard answer != nil else {
                evaluateJavaScript(
                    BrowserPageToolsScript.call("window.__openArcMacTools.setDarkMode(\(on))"),
                    inTabWithID: tabID,
                ) { _ in }
                return
            }
            let override = on ? #"{"enabled":true}"# : "{}"
            executeDevTools(method: "Emulation.setAutoDarkModeOverride", paramsJSON: override, tabID: tabID) { _ in }
            if on {
                pageTools.engineDarkTabIDs.insert(tabID)
            } else {
                pageTools.engineDarkTabIDs.remove(tabID)
            }
        }
    }

    // MARK: Back to Search Results

    /// Goes back to the latest search results page in the tab's history.
    @discardableResult func backToSearchResults() -> Bool {
        guard currentTab != nil, canGoBack else { return false }
        goBackToLatestPage(where: { BrowserSearchEngine.engine(ofResultsPage: $0) != nil }) { [weak self] found in
            if !found {
                self?.onPageToolNote?(BrowserStrings.backToSearchResultsNone)
            }
        }
        return true
    }

    // MARK: Notify Me

    /// The shown page is watched with Notify Me.
    var isCurrentPageWatched: Bool {
        currentTab.flatMap { BrowserPageWatchStore.shared.watch(forURLString: $0.urlString) } != nil
    }

    /// Notify Me: asks what to look for on the page and how often.
    @discardableResult func presentPageWatch() -> Bool {
        guard canUsePageTools, !isIncognito, let tab = currentTab, let onPresentPageWatch else { return false }
        onPresentPageWatch(tab.urlString, tab.title)
        return true
    }

    // MARK: Boost from a description

    /// New Boost from Description: the panel that has Apple Intelligence write one.
    @discardableResult func presentBoostDescription() -> Bool {
        guard canEditBoost, let host = currentBoostHost, let onPresentBoostDescription else { return false }
        onPresentBoostDescription(host)
        return true
    }

    /// Writes the Boost and turns it on; the error to show, or nil.
    func writeBoost(request: String, host: String) async -> String? {
        let outline: String? = await withCheckedContinuation { continuation in
            guard let tabID = currentTab?.id else {
                continuation.resume(returning: nil)
                return
            }
            evaluateJavaScript(BrowserBoostWriter.pageOutlineScript, inTabWithID: tabID) { answer in
                continuation.resume(returning: answer)
            }
        }
        do {
            let written = try await BrowserBoostWriter.boost(for: request, host: host, outline: outline)
            guard !written.css.isEmpty || !written.javaScript.isEmpty else {
                return BrowserStrings.boostDescriptionEmpty
            }
            updateBoost(host: host) { boost in
                if !written.css.isEmpty {
                    boost.css += (boost.css.isEmpty ? "" : "\n\n") + "/* \(written.name) */\n" + written.css
                }
                if !written.javaScript.isEmpty {
                    boost.javaScript += (boost.javaScript.isEmpty ? "" : "\n\n") + "// \(written.name)\n"
                        + written.javaScript
                }
                if boost.title == nil, !written.name.isEmpty {
                    boost.title = written.name
                }
                boost.isEnabled = true
            }
            if !written.javaScript.isEmpty, let tabID = currentTab?.id {
                evaluateJavaScript("location.reload(); undefined", inTabWithID: tabID) { _ in }
            }
            return nil
        } catch {
            return BrowserCommandBarAnswer.message(for: error)
        }
    }

    // MARK: Recently Closed

    /// The latest closed tabs, newest first, from the Archive.
    func recentlyClosedTabs(limit: Int = 12) -> [BrowserTabArchiveEntry] {
        guard canBrowseArchive, let archive = sessionSnapshotStore as? any BrowserTabArchiveStoring else { return [] }
        return (try? archive.loadArchivePage(before: nil, limit: limit).entries) ?? []
    }

    /// Opens a closed tab again where it was, and shows it.
    @discardableResult func reopenRecentlyClosedTab(id: String) -> Bool {
        guard let tabID = restoreArchivedTab(id: id) else { return false }
        selectTab(id: tabID)
        return true
    }
}

// MARK: - BrowserSiteDarkMode

/// Sites whose pages show dark, kept per host on this Mac.
@MainActor final class BrowserSiteDarkMode {
    static let shared = BrowserSiteDarkMode()

    private static let key = "browser.siteDarkMode.hosts"

    private let defaults: UserDefaults
    private var hosts: Set<String>

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.hosts = Set(defaults.stringArray(forKey: Self.key) ?? [])
    }

    static func host(of urlString: String) -> String? {
        guard let host = URL(string: urlString)?.host?.lowercased(), !host.isEmpty else { return nil }
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }

    func isOn(forURLString urlString: String) -> Bool {
        Self.host(of: urlString).map(hosts.contains) ?? false
    }

    func toggle(forURLString urlString: String) {
        guard let host = Self.host(of: urlString) else { return }
        if hosts.remove(host) == nil {
            hosts.insert(host)
        }
        defaults.set(hosts.sorted(), forKey: Self.key)
    }
}

// MARK: - BrowserPageHighlights

/// Highlighted text per page, found and marked again on each visit, with the
/// note the highlights went to.
@MainActor final class BrowserPageHighlights {
    struct Page: Codable, Equatable {
        var texts: [String]
        var noteID: String?
    }

    static let shared = BrowserPageHighlights()

    private static let key = "browser.pageHighlights"
    private static let pageLimit = 500

    private let defaults: UserDefaults
    private var pages: [String: Page]

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.pages = defaults.data(forKey: Self.key)
            .flatMap { try? JSONDecoder().decode([String: Page].self, from: $0) } ?? [:]
    }

    /// The page's address without its fragment, so a link to a highlight finds the page's highlights.
    static func pageKey(_ urlString: String) -> String {
        guard var components = URLComponents(string: urlString) else { return urlString }
        components.fragment = nil
        return components.string ?? urlString
    }

    func texts(forURLString urlString: String) -> [String] {
        pages[Self.pageKey(urlString)]?.texts ?? []
    }

    func noteID(forURLString urlString: String) -> String? {
        pages[Self.pageKey(urlString)]?.noteID
    }

    func add(_ text: String, urlString: String, noteID: String?) {
        let key = Self.pageKey(urlString)
        var page = pages[key] ?? Page(texts: [], noteID: nil)
        if !page.texts.contains(text) {
            page.texts.append(text)
        }
        page.noteID = noteID ?? page.noteID
        pages[key] = page
        if pages.count > Self.pageLimit, let oldest = pages.keys.sorted().first {
            pages.removeValue(forKey: oldest)
        }
        if let data = try? JSONEncoder().encode(pages) {
            defaults.set(data, forKey: Self.key)
        }
    }
}
