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
        startZapping(currentSiteBoostTarget(host: host))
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

    /// Adaptive Dark Mode is on for the shown site, whatever the appearance.
    var isSiteDarkModeOn: Bool {
        currentTab.flatMap { BrowserSiteDarkMode.shared.isOn(forURLString: $0.urlString) } ?? false
    }

    /// Changing a site's exception keeps its host, which incognito windows do not.
    var canToggleSiteDarkMode: Bool {
        canUsePageTools && !(isIncognito && BrowserSiteDarkMode.shared.isEnabled)
    }

    /// Dark Mode for This Site: turns Adaptive Dark Mode on, or once it is on,
    /// turns it off or back on for the shown site.
    @discardableResult func toggleSiteDarkMode() -> Bool {
        guard canToggleSiteDarkMode, let tab = currentTab else { return false }
        BrowserSiteDarkMode.shared.toggle(forURLString: tab.urlString)
        return true
    }

    /// Pages show dark or light again after Adaptive Dark Mode, a site's
    /// exception or the appearance changed.
    func applySiteDarkModeToOpenPages() {
        objectWillChange.send()
        for tab in tabs {
            guard let scheme = URL(string: tab.urlString)?.scheme?.lowercased(), scheme == "http" || scheme == "https"
            else { continue }
            let dark = BrowserSiteDarkMode.shared.showsDark(forURLString: tab.urlString)
            if dark || pageTools.darkTabIDs.contains(tab.id) {
                applyDarkMode(dark, tabID: tab.id)
            }
        }
    }

    /// A page that finished loading gets its site's dark mode and its highlights again.
    func applyPageTools(tabID: String, urlString: String) {
        guard let scheme = URL(string: urlString)?.scheme?.lowercased(), scheme == "http" || scheme == "https"
        else { return }
        applyDarkMode(BrowserSiteDarkMode.shared.showsDark(forURLString: urlString), tabID: tabID)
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
    /// their own show it. A WebKit page answers both methods with
    /// `OpenArcAdaptiveDarkMode.js` in its own world; Ladybird, which has no
    /// DevTools here, runs the same script in the page.
    private func applyDarkMode(_ on: Bool, tabID: String) {
        guard on || pageTools.darkTabIDs.contains(tabID) else {
            return
        }
        if on {
            pageTools.darkTabIDs.insert(tabID)
        } else {
            pageTools.darkTabIDs.remove(tabID)
        }
        let media = on ? #"{"features":[{"name":"prefers-color-scheme","value":"dark"}]}"# : #"{"features":[]}"#
        executeDevTools(method: "Emulation.setEmulatedMedia", paramsJSON: media, tabID: tabID) { [weak self] answer in
            guard let self else { return }
            guard answer != nil else {
                evaluateJavaScript(BrowserPageToolsScript.setAdaptiveDarkMode(on), inTabWithID: tabID) { _ in }
                return
            }
            let override = on ? #"{"enabled":true}"# : "{}"
            executeDevTools(method: "Emulation.setAutoDarkModeOverride", paramsJSON: override, tabID: tabID) { _ in }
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
            updateBoost(currentSiteBoostTarget(host: host)) { boost in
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

/// Adaptive Dark Mode: while it is on and OpenArc's appearance is dark,
/// websites show dark, even ones without a dark theme, except the sites
/// turned off for it. Kept on this Mac.
@MainActor final class BrowserSiteDarkMode {
    static let shared = BrowserSiteDarkMode()
    /// Posted when Adaptive Dark Mode, a site's exception or the appearance changes.
    static let didChange = Notification.Name("BrowserSiteDarkMode.didChange")

    private static let enabledKey = "browser.adaptiveDarkMode.enabled"
    private static let excludedKey = "browser.adaptiveDarkMode.excludedHosts"

    /// Whether OpenArc's appearance is dark now.
    var isAppearanceDark: () -> Bool = {
        NSApp?.effectiveAppearance.bestMatch(from: [.darkAqua, .aqua]) == .darkAqua
    }

    var isEnabled: Bool {
        didSet {
            guard isEnabled != oldValue else { return }
            defaults.set(isEnabled, forKey: Self.enabledKey)
            changed()
        }
    }

    private let defaults: UserDefaults
    private var excludedHosts: Set<String>

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.isEnabled = defaults.bool(forKey: Self.enabledKey)
        self.excludedHosts = Set(defaults.stringArray(forKey: Self.excludedKey) ?? [])
    }

    static func host(of urlString: String) -> String? {
        guard let host = URL(string: urlString)?.host?.lowercased(), !host.isEmpty else { return nil }
        return host.hasPrefix("www.") ? String(host.dropFirst(4)) : host
    }

    /// On for the site, whatever the appearance.
    func isOn(forURLString urlString: String) -> Bool {
        guard isEnabled, let host = Self.host(of: urlString) else { return false }
        return !excludedHosts.contains(host)
    }

    /// The site's pages show dark now.
    func showsDark(forURLString urlString: String) -> Bool {
        isOn(forURLString: urlString) && isAppearanceDark()
    }

    /// Turns Adaptive Dark Mode on for the site: everywhere when it was off,
    /// or back from the site's exception; or turns it off for the site.
    func toggle(forURLString urlString: String) {
        guard let host = Self.host(of: urlString) else { return }
        if !isEnabled {
            excludedHosts.remove(host)
            saveExcludedHosts()
            isEnabled = true
            return
        }
        if excludedHosts.remove(host) == nil {
            excludedHosts.insert(host)
        }
        saveExcludedHosts()
        changed()
    }

    /// What a WebKit document reads as it starts, to turn dark before it
    /// draws: `__openArcAdaptiveDarkMode.boot`'s argument as JSON.
    func bootConfiguration() -> String {
        let configuration: [String: Any] = [
            "enabled": isEnabled,
            "dark": isAppearanceDark(),
            "excludedHosts": excludedHosts.sorted(),
        ]
        guard let data = try? JSONSerialization.data(withJSONObject: configuration, options: [.sortedKeys]) else {
            return "{}"
        }
        return String(decoding: data, as: UTF8.self)
    }

    /// The appearance changed.
    func appearanceChanged() {
        if isEnabled { changed() }
    }

    private func saveExcludedHosts() {
        defaults.set(excludedHosts.sorted(), forKey: Self.excludedKey)
    }

    private func changed() {
        NotificationCenter.default.post(name: Self.didChange, object: self)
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
