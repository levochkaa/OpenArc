// BrowserCommandBarModel.swift

import Combine
import Foundation

// MARK: - BrowserCommandSuggestion

struct BrowserCommandSuggestion: Identifiable, Equatable {
    // MARK: Internal

    enum Kind: String, Equatable {
        case bookmark
        case history
        case openTab
        case url
        case search
        case googleSuggestion
        case aiSearch
        case command
        case note
    }

    let kind: Kind
    let displayText: String
    var detailText: String?
    let resolvedURLString: String
    let commandID: BrowserCommandID?
    let shortcut: BrowserKeyboardShortcut?
    var tabIDs: [String]
    /// The Space of a tab in another Space, named in place of "Switch to Tab".
    var spaceTitle: String?
    /// An open tab's icon, from the address its page last reported.
    var faviconURL: URL?
    /// The provider an Ask row sends the text to.
    var aiSearchProvider: BrowserAISearchProvider?
    /// The page's address as the field completes the typed text to it, such
    /// as "example.com/a" for "exam".
    var completionText: String?
    /// The page's icon from the browser's own records.
    var iconData: Data?
    /// Asks Apple Intelligence on this Mac and shows the answer in the bar.
    var isIntelligenceAnswer = false
    /// An entry that does something, such as opening a new document or a
    /// settings page: listed with the commands, after pages and searches,
    /// and, like a command, it leaves the typed text in the field.
    var isAction = false

    var tabID: String? {
        tabIDs.first
    }

    var id: String {
        "\(kind.rawValue)|\(commandID?.rawValue ?? "")|\(displayText)|\(resolvedURLString)|\(tabIDs.joined(separator: ","))"
    }

    var systemImageName: String {
        switch kind {
        case .bookmark:
            "star"
        case .history:
            "clock"
        case .openTab:
            "globe"
        case .url:
            "globe"
        case .googleSuggestion,
             .search:
            "magnifyingglass"
        case .aiSearch:
            "sparkles"
        case .command:
            commandID?.commandBarSystemImageName ?? "command"
        case .note:
            BrowserNoteURL.symbolName
        }
    }

    /// A page is shown in the field by its address, a search by its text.
    /// Commands and actions leave the typed text, so they have none.
    var fieldText: String? {
        coreCommandBarFieldText(suggestion: core)
    }

    /// What the command bar's list reads of this suggestion.
    var core: CoreCommandSuggestion {
        CoreCommandSuggestion(
            kind: kind.core,
            displayText: displayText,
            resolvedUrl: resolvedURLString,
            commandId: commandID?.rawValue,
            tabIds: tabIDs,
            isAction: isAction,
            completionText: completionText,
        )
    }

    init(
        kind: Kind,
        displayText: String,
        detailText: String? = nil,
        resolvedURLString: String = "",
        commandID: BrowserCommandID? = nil,
        shortcut: BrowserKeyboardShortcut? = nil,
        tabID: String? = nil,
        tabIDs: [String] = [],
    ) {
        self.kind = kind
        self.displayText = displayText
        self.detailText = detailText
        self.resolvedURLString = resolvedURLString
        self.commandID = commandID
        self.shortcut = shortcut
        self.tabIDs =
            if !tabIDs.isEmpty {
                Self.normalizedTabIDs(tabIDs)
            } else if let tabID {
                Self.normalizedTabIDs([tabID])
            } else {
                []
            }
    }

    /// The address as the field and the rows show it: no scheme, "www." or
    /// trailing slash, such as "github.com/openarc/pulls". Nil for addresses
    /// other than web pages.
    static func address(for urlString: String) -> String? {
        corePageAddress(url: urlString)
    }

    /// The address after a page's title: the whole address of a web page,
    /// the address as is otherwise.
    static func addressText(for urlString: String) -> String {
        corePageAddressText(url: urlString) ?? BrowserStrings.newTabTitle
    }

    /// A page title without the parts that repeat the address: a pull
    /// request's author, number and repository, and a video site's name.
    static func cleanedPageTitle(_ title: String, urlString: String) -> String {
        coreCleanedPageTitle(title: title, url: urlString)
    }

    // MARK: Private

    private static func normalizedTabIDs(_ ids: [String]) -> [String] {
        var seen = Set<String>()
        return ids.filter { id in
            guard !id.isEmpty, !seen.contains(id) else {
                return false
            }

            seen.insert(id)
            return true
        }
    }

    func inlineCompletionSuffix(relativeTo query: String) -> String? {
        coreCommandBarInlineCompletionSuffix(suggestion: core, query: query)
    }

    mutating func appendTabIDs(_ ids: [String]) {
        tabIDs = Self.normalizedTabIDs(tabIDs + ids)
    }
}

extension BrowserCommandSuggestion.Kind {
    var core: CoreCommandSuggestionKind {
        switch self {
        case .bookmark: .bookmark
        case .history: .history
        case .openTab: .openTab
        case .url: .url
        case .search: .search
        case .googleSuggestion: .googleSuggestion
        case .aiSearch: .aiSearch
        case .command: .command
        case .note: .note
        }
    }
}

// MARK: - BrowserSuggestionProviding

protocol BrowserSuggestionProviding: Sendable {
    func suggestions(for query: String, maximumCount: Int) async -> [String]
}

// MARK: - BrowserGoogleSuggestionService

struct BrowserGoogleSuggestionService: BrowserSuggestionProviding {
    // MARK: Private

    private let session: URLSession

    init(session: URLSession = .shared) {
        self.session = session
    }

    // MARK: Internal

    func suggestions(for query: String, maximumCount: Int) async -> [String] {
        let trimmedQuery = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard
            !trimmedQuery.isEmpty,
            var components = URLComponents(string: "https://suggestqueries.google.com/complete/search")
        else {
            return []
        }

        components.queryItems = [
            URLQueryItem(name: "client", value: "firefox"),
            URLQueryItem(name: "q", value: trimmedQuery),
        ]
        // A plus would read as a space.
        let encodedQuery = components.percentEncodedQuery?.replacingOccurrences(of: "+", with: "%2B")
        components.percentEncodedQuery = encodedQuery

        guard let url = components.url else {
            return []
        }

        do {
            let (data, _) = try await session.data(from: url)
            let object = try JSONSerialization.jsonObject(with: data)
            guard
                let payload = object as? [Any],
                payload.count > 1,
                let suggestions = payload[1] as? [String]
            else {
                return []
            }

            return Array(suggestions.prefix(maximumCount))
        } catch {
            return []
        }
    }
}

// MARK: - BrowserCommandBarAnswer

/// Apple Intelligence's answer in the command bar.
struct BrowserCommandBarAnswer: Equatable {
    let question: String
    var text = ""
    var isFinished = false
    /// Why there is no answer, in place of one.
    var error: String?

    static func message(for error: Error) -> String {
        switch error as? BrowserIntelligenceError {
        case .unavailable(let availability)?: availability.message ?? BrowserStrings.maxAnswerFailed
        case .refused?: BrowserStrings.maxAnswerRefused
        default: BrowserStrings.maxAnswerFailed
        }
    }
}

// MARK: - BrowserCommandBarModel

@MainActor final class BrowserCommandBarModel: ObservableObject {
    // MARK: Internal

    /// The list scrolls past the first five rows.
    static let maximumSuggestions = Int(limits[0])
    /// Pages from tabs, bookmarks and history, besides the top hit.
    static let maximumPages = Int(limits[1])
    /// The search engine's suggestions.
    static let maximumRemoteSuggestions = Int(limits[2])
    /// Commands and actions listed after the pages and searches.
    static let maximumTrailingActions = Int(limits[3])
    static let maximumRecentPages = 5
    nonisolated static let maximumVisibleSuggestions = 5

    /// The list's limits, from the Rust core (`command_bar`).
    private static let limits = coreCommandBarLimits()

    @Published private(set) var isPresented = false
    @Published private(set) var focusRequestID = 0
    @Published private(set) var suggestions = [BrowserCommandSuggestion]()
    @Published private(set) var selectedSuggestionIndex: Int?
    /// The site the bar searches after Tab, shown as a chip before the query.
    @Published private(set) var activeSiteSearch: BrowserSiteSearch?
    @Published var query = "" {
        didSet {
            handleQueryChange()
        }
    }

    /// Where Option-Return sends a page; nil makes it a plain Return.
    var splitSubmitHandler: ((String) -> Void)?
    /// Where Command-Return sends a page; nil makes it a plain Return.
    var backgroundSubmitHandler: ((String) -> Void)?
    /// Whether the bar offers to answer the typed text with Apple Intelligence.
    var answersQuestionsProvider: (() -> Bool)?
    /// The answer to the asked text, written as it comes.
    @Published private(set) var intelligenceAnswer: BrowserCommandBarAnswer?
    /// Instant Links for Shift-Return on a search: opens its top results and
    /// answers true, or false to leave it a plain Return.
    var instantLinksHandler: ((String) -> Bool)?

    /// The person moved to the selected suggestion; until then the field only
    /// completes what was typed and never replaces it.
    private var selectionWasChosen = false

    // MARK: Private

    /// The page the bar opened on, with its address as the query.
    private var presentedPage: BrowserCommandSuggestion?
    private let suggestionProvider: BrowserSuggestionProviding
    private let navigationResolver: BrowserNavigationResolver
    private let submitHandler: (String) -> Void
    private let openTabHandler: ([String]) -> Void
    private let commandHandler: (BrowserCommandID) -> Void
    private let suggestionDebounceNanoseconds: UInt64
    private let localSuggestionProvider: (String, Int) -> [BrowserCommandSuggestion]
    private let remoteSuggestionsEnabledProvider: () -> Bool
    private let aiSearchEnabledProvider: () -> Bool
    private let recentPagesProvider: (Int) -> [BrowserCommandSuggestion]
    private let aiSearchProviderProvider: () -> BrowserAISearchProvider
    private let siteSearchesProvider: () -> [BrowserSiteSearch]
    private let siteRecentPagesProvider: (BrowserSiteSearch, Int) -> [BrowserCommandSuggestion]

    private var suggestionLoadTask: Task<Void, Never>?
    private var answerTask: Task<Void, Never>?
    private var siteSearchTriggerQuery: String?
    /// The text whose completion Delete removed: until more is typed, the
    /// field keeps it as is and the search comes first.
    private var completionRemovedQuery: String?
    /// The search engine's latest suggestions and the text they answer.
    private var remoteSuggestions: (query: String, texts: [String])?

    var selectedSuggestion: BrowserCommandSuggestion? {
        guard
            let selectedSuggestionIndex,
            suggestions.indices.contains(selectedSuggestionIndex)
        else {
            return nil
        }

        return suggestions[selectedSuggestionIndex]
    }

    var selectedSuggestionID: String? {
        selectedSuggestion?.id
    }

    /// The site Tab would search, offered at the end of the field.
    var siteSearchCandidate: BrowserSiteSearch? {
        guard isPresented, activeSiteSearch == nil else { return nil }
        return BrowserSiteSearch.match(for: query, in: siteSearchesProvider())
    }

    var inlineCompletionSuffix: String? {
        selectedSuggestion?.inlineCompletionSuffix(relativeTo: query)
    }

    var previewDisplayText: String? {
        // Before anything is typed, the field keeps its placeholder over the recent pages.
        guard !query.isEmpty, let selectedSuggestion, selectedSuggestion.kind != .aiSearch,
              selectedSuggestion.kind != .command,
              let previewDisplayText = selectedSuggestion.fieldText else { return nil }
        let trimmedQuery = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard
            selectionWasChosen || inlineCompletionSuffix != nil,
            previewDisplayText != query,
            !(previewDisplayText == trimmedQuery && trimmedQuery != query)
        else {
            return nil
        }

        return previewDisplayText
    }

    init(
        suggestionProvider: BrowserSuggestionProviding,
        navigationResolver: BrowserNavigationResolver = BrowserNavigationResolver(),
        suggestionDebounceNanoseconds: UInt64 = 150_000_000,
        localSuggestionProvider: @escaping (String, Int) -> [BrowserCommandSuggestion] = { _, _ in [] },
        remoteSuggestionsEnabledProvider: @escaping () -> Bool = { true },
        aiSearchProviderProvider: @escaping () -> BrowserAISearchProvider = { .chatGPT },
        aiSearchEnabledProvider: @escaping () -> Bool = { true },
        recentPagesProvider: @escaping (Int) -> [BrowserCommandSuggestion] = { _ in [] },
        siteSearchesProvider: @escaping () -> [BrowserSiteSearch] = { [] },
        siteRecentPagesProvider: @escaping (BrowserSiteSearch, Int) -> [BrowserCommandSuggestion] = { _, _ in [] },
        submitHandler: @escaping (String) -> Void,
        openTabHandler: @escaping ([String]) -> Void = { _ in },
        commandHandler: @escaping (BrowserCommandID) -> Void = { _ in },
    ) {
        self.suggestionProvider = suggestionProvider
        self.navigationResolver = navigationResolver
        self.submitHandler = submitHandler
        self.openTabHandler = openTabHandler
        self.commandHandler = commandHandler
        self.suggestionDebounceNanoseconds = suggestionDebounceNanoseconds
        self.localSuggestionProvider = localSuggestionProvider
        self.remoteSuggestionsEnabledProvider = remoteSuggestionsEnabledProvider
        self.aiSearchProviderProvider = aiSearchProviderProvider
        self.aiSearchEnabledProvider = aiSearchEnabledProvider
        self.siteRecentPagesProvider = siteRecentPagesProvider
        self.recentPagesProvider = recentPagesProvider
        self.siteSearchesProvider = siteSearchesProvider
    }

    /// Tab scopes the bar to the offered site; the typed keyword comes back
    /// if the scope is removed with Delete.
    @discardableResult func beginSiteSearch() -> Bool {
        guard let site = siteSearchCandidate else { return false }
        suggestionLoadTask?.cancel()
        siteSearchTriggerQuery = query
        activeSiteSearch = site
        query = ""
        return true
    }

    /// Delete in an empty field restores the keyword; Escape clears both.
    @discardableResult func endSiteSearch(restoringQuery: Bool) -> Bool {
        guard activeSiteSearch != nil else { return false }
        let trigger = siteSearchTriggerQuery ?? ""
        activeSiteSearch = nil
        siteSearchTriggerQuery = nil
        query = restoringQuery ? trigger : ""
        return true
    }

    @discardableResult func acceptSelectedSuggestion() -> Bool {
        guard let selectedSuggestion, let fieldText = selectedSuggestion.fieldText else {
            return false
        }

        if let completionSuffix = inlineCompletionSuffix {
            query += completionSuffix
        } else {
            guard fieldText != query else {
                return false
            }

            query = fieldText
        }

        selectPrimarySuggestionIfNeeded()
        return true
    }

    /// Delete over the completed part of the field: the text stays as typed,
    /// the page that completed it leaves the top, and the search comes first.
    @discardableResult func removeInlineCompletion() -> Bool {
        guard activeSiteSearch == nil, inlineCompletionSuffix != nil, !selectionWasChosen else { return false }
        completionRemovedQuery = query
        let trimmedQuery = query.trimmingCharacters(in: .whitespacesAndNewlines)
        let remote = remoteSuggestions?.query == trimmedQuery ? remoteSuggestions?.texts ?? [] : []
        suggestions = assembledSuggestions(
            for: trimmedQuery,
            localSuggestions: localSuggestionProvider(trimmedQuery, Self.localSuggestionLimit),
            remoteSuggestions: remote,
        )
        selectedSuggestionIndex = suggestions.isEmpty ? nil : 0
        return true
    }

    /// Text Delete left: it stays as it is, with the search first, until more
    /// is typed. Only typing completes the field.
    func deleteText(leaving text: String) {
        completionRemovedQuery = text
        query = text
    }

    /// `pageTitle` names the page whose address `initialQuery` is: until the
    /// address is edited, that page comes first, then the latest pages.
    func present(initialQuery: String = "", pageTitle: String? = nil) {
        suggestionLoadTask?.cancel()
        activeSiteSearch = nil
        siteSearchTriggerQuery = nil
        focusRequestID += 1
        isPresented = true
        presentedPage = pageTitle.flatMap { title in
            guard !initialQuery.isEmpty else { return nil }
            var page = BrowserCommandSuggestion(
                kind: .url,
                displayText: title.isEmpty ? initialQuery : title,
                resolvedURLString: initialQuery,
            )
            // The field keeps the address while the page is selected.
            page.completionText = initialQuery
            return page
        }
        if query == initialQuery {
            handleQueryChange()
        } else {
            query = initialQuery
        }
    }

    func dismiss() {
        clearAnswer()
        suggestionLoadTask?.cancel()
        suggestionLoadTask = nil
        presentedPage = nil
        isPresented = false
        activeSiteSearch = nil
        siteSearchTriggerQuery = nil
        completionRemovedQuery = nil
        remoteSuggestions = nil
        query = ""
        suggestions = []
        selectedSuggestionIndex = nil
    }

    func moveSelection(by offset: Int) {
        guard !suggestions.isEmpty else {
            return
        }

        let currentIndex = selectedSuggestionIndex ?? 0
        selectionWasChosen = true
        selectedSuggestionIndex = min(max(currentIndex + offset, 0), suggestions.count - 1)
    }

    func selectSuggestion(id: String) {
        guard let index = suggestions.firstIndex(where: { $0.id == id }) else {
            return
        }

        selectedSuggestionIndex = index
    }

    /// Command-Return: the chosen page opens in a tab behind and the bar stays,
    /// for the next one. Commands and tabs go as with Return.
    func submitSelectionInBackground() {
        guard
            let backgroundSubmitHandler,
            let suggestion = selectedSuggestion ?? primarySuggestion(for: query),
            !suggestion.isIntelligenceAnswer,
            suggestion.kind != .command,
            suggestion.kind != .openTab,
            !suggestion.resolvedURLString.isEmpty
        else {
            submitSelection()
            return
        }
        backgroundSubmitHandler(suggestion.resolvedURLString)
    }

    /// Option-Return: the chosen page opens in a Split View beside the one on
    /// screen. Commands and tabs go as with Return.
    func submitSelectionInSplitView() {
        guard
            let splitSubmitHandler,
            let suggestion = selectedSuggestion ?? primarySuggestion(for: query),
            !suggestion.isIntelligenceAnswer,
            suggestion.kind != .command,
            suggestion.kind != .openTab,
            !suggestion.resolvedURLString.isEmpty
        else {
            submitSelection()
            return
        }
        splitSubmitHandler(suggestion.resolvedURLString)
        dismiss()
    }

    /// Shift-Return: a search opens its top result through Instant Links.
    /// Anything else goes as with Return.
    func submitSelectionWithInstantLinks() {
        guard let suggestion = selectedSuggestion ?? primarySuggestion(for: query),
              [.search, .googleSuggestion].contains(suggestion.kind),
              let instantLinksHandler
        else {
            submitSelection()
            return
        }
        let text = suggestion.kind == .search ? query : suggestion.displayText
        let trimmed = text.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !trimmed.isEmpty, activeSiteSearch == nil, instantLinksHandler(trimmed) else {
            submitSelection()
            return
        }
        dismiss()
    }

    func submitSelection() {
        guard let suggestion = selectedSuggestion ?? primarySuggestion(for: query) else {
            return
        }
        if suggestion.isIntelligenceAnswer {
            answer(suggestion.detailText ?? query)
            return
        }

        if suggestion.kind == .command, let commandID = suggestion.commandID {
            dismiss()
            commandHandler(commandID)
        } else if suggestion.kind == .openTab, !suggestion.tabIDs.isEmpty {
            openTabHandler(suggestion.tabIDs)
            dismiss()
        } else {
            submitHandler(suggestion.resolvedURLString)
            dismiss()
        }
    }

    func submitSuggestion(id: String) {
        selectSuggestion(id: id)
        submitSelection()
    }

    func waitForPendingSuggestionLoad() async {
        await suggestionLoadTask?.value
    }
}

@MainActor private extension BrowserCommandBarModel {
    func handleQueryChange() {
        if intelligenceAnswer?.question != query.trimmingCharacters(in: .whitespacesAndNewlines) {
            clearAnswer()
        }
        suggestionLoadTask?.cancel()
        suggestionLoadTask = nil
        selectionWasChosen = false

        guard isPresented else {
            suggestions = []
            selectedSuggestionIndex = nil
            return
        }

        let trimmedQuery = query.trimmingCharacters(in: .whitespacesAndNewlines)
        if let site = activeSiteSearch {
            // Lists only the query, which opens the site's results. Before
            // anything is typed, the site's earlier results pages.
            if trimmedQuery.isEmpty {
                // Shown as searches: a magnifier, the page's title without the
                // site's name, no address.
                suggestions = siteRecentPagesProvider(site, Self.maximumRecentPages).map {
                    BrowserCommandSuggestion(
                        kind: .search,
                        displayText: site.resultsTitle($0.displayText),
                        resolvedURLString: $0.resolvedURLString,
                    )
                }
                selectedSuggestionIndex = suggestions.isEmpty ? nil : 0
                return
            }
            suggestions = site.searchURLString(for: trimmedQuery).flatMap { urlString in
                trimmedQuery.isEmpty
                    ? nil
                    : [BrowserCommandSuggestion(
                        kind: .search,
                        displayText: trimmedQuery,
                        resolvedURLString: urlString,
                    )]
            } ?? []
            selectedSuggestionIndex = suggestions.isEmpty ? nil : 0
            return
        }
        // The address the bar opened with, unedited: that page, then the latest ones.
        if let page = presentedPage, query == page.resolvedURLString {
            let recent = recentPagesProvider(Self.maximumRecentPages)
                .filter { $0.resolvedURLString != page.resolvedURLString }
            suggestions = [page] + recent.prefix(Self.maximumRecentPages - 1)
            selectedSuggestionIndex = 0
            return
        }
        // Before anything is typed, the latest pages are one key away.
        if trimmedQuery.isEmpty {
            suggestions = recentPagesProvider(Self.maximumRecentPages)
            selectedSuggestionIndex = suggestions.isEmpty ? nil : 0
            return
        }
        let localSuggestions = localSuggestionProvider(trimmedQuery, Self.localSuggestionLimit)
        // The last suggestions stay while the next ones load, when they still
        // start with the text, so the list doesn't jump on every key.
        let carriedRemote = remoteSuggestions.map { previous in
            coreCommandBarCarriedRemote(texts: previous.texts, query: trimmedQuery)
        } ?? []
        suggestions = assembledSuggestions(
            for: trimmedQuery,
            localSuggestions: localSuggestions,
            remoteSuggestions: carriedRemote,
        )
        selectedSuggestionIndex = suggestions.isEmpty ? nil : 0

        guard !trimmedQuery.isEmpty, remoteSuggestionsEnabledProvider() else {
            return
        }

        let currentQuery = trimmedQuery
        suggestionLoadTask = Task { [weak self] in
            guard let self else {
                return
            }

            if suggestionDebounceNanoseconds > 0 {
                do {
                    try await Task.sleep(nanoseconds: suggestionDebounceNanoseconds)
                } catch {
                    return
                }
            }

            guard !Task.isCancelled, remoteSuggestionsEnabledProvider() else {
                return
            }

            let remoteSuggestions = await suggestionProvider.suggestions(
                for: currentQuery,
                maximumCount: Self.maximumRemoteSuggestions,
            )

            guard !Task.isCancelled else {
                return
            }

            let trimmedLiveQuery = query.trimmingCharacters(in: .whitespacesAndNewlines)
            guard isPresented, activeSiteSearch == nil, trimmedLiveQuery == currentQuery else {
                return
            }

            self.remoteSuggestions = (currentQuery, remoteSuggestions)
            let previousSelection = selectedSuggestion
            let localSuggestions = localSuggestionProvider(currentQuery, Self.localSuggestionLimit)
            suggestions = assembledSuggestions(
                for: currentQuery,
                localSuggestions: localSuggestions,
                remoteSuggestions: remoteSuggestions,
            )
            // The chosen row stays chosen where it moved.
            selectedSuggestionIndex = suggestions.isEmpty
                ? nil
                : previousSelection.flatMap { selected in suggestions.firstIndex { $0.id == selected.id } }
                    ?? min(selectedSuggestionIndex ?? 0, suggestions.count - 1)
        }
    }

    /// One top hit, the search for the text, then pages: those that start
    /// with the text first, then the others taking turns with the search
    /// engine's suggestions. Commands and actions that did not make the top
    /// come last. The Rust core (`command_bar`) orders the list; this hands it
    /// the candidates.
    func assembledSuggestions(
        for query: String,
        localSuggestions: [BrowserCommandSuggestion],
        remoteSuggestions: [String],
    ) -> [BrowserCommandSuggestion] {
        guard !query.isEmpty else {
            return []
        }
        let primary = primarySuggestion(for: query)
        let aiSearch = aiSearchEnabledProvider() ? aiSearchSuggestion(for: query) : nil
        let remote = remoteSuggestions.compactMap { remoteSuggestion -> BrowserCommandSuggestion? in
            let trimmedSuggestion = remoteSuggestion.trimmingCharacters(in: .whitespacesAndNewlines)
            guard !trimmedSuggestion.isEmpty, let resolvedSuggestion = navigationResolver.resolve(trimmedSuggestion)
            else {
                return nil
            }
            return BrowserCommandSuggestion(
                kind: resolvedSuggestion.kind == .url ? .url : .googleSuggestion,
                displayText: trimmedSuggestion,
                resolvedURLString: resolvedSuggestion.resolvedURLString,
            )
        }
        .prefix(Self.maximumRemoteSuggestions)
        let rows = coreCommandBarAssemble(input: CoreCommandBarInput(
            query: query,
            field: self.query,
            completionRemoved: completionRemovedQuery == self.query,
            local: localSuggestions.map(\.core),
            primary: primary?.core,
            aiSearch: aiSearch?.core,
            remote: remote.map(\.core),
        ))
        var assembled = rows.compactMap { row in
            var suggestion: BrowserCommandSuggestion? =
                switch row.source {
                case .local(let index): localSuggestions[Int(index)]
                case .primary: primary
                case .aiSearch: aiSearch
                case .remote(let index): remote[remote.startIndex + Int(index)]
                }
            suggestion?.tabIDs = row.tabIds
            suggestion?.completionText = row.completionText
            return suggestion
        }
        // The on-device answer goes right after the search, in place of the
        // last page or suggestion when the list is full.
        if answersQuestionsProvider?() == true, primary?.kind != .url {
            let index = primary.flatMap { primary in assembled.firstIndex { $0.id == primary.id } }
                .map { $0 + 1 } ?? 0
            assembled.insert(intelligenceAnswerSuggestion(for: query), at: min(index, assembled.count))
            if assembled.count > Self.maximumSuggestions,
               let last = assembled
                .lastIndex(where: { $0.kind != .command && !$0.isAction && !$0.isIntelligenceAnswer })
            {
                assembled.remove(at: last)
            }
        }
        return assembled
    }

    static var localSuggestionLimit: Int { maximumPages + 6 }

    /// "Ask Apple Intelligence": answered in the bar, without opening a page.
    func intelligenceAnswerSuggestion(for query: String) -> BrowserCommandSuggestion {
        var suggestion = BrowserCommandSuggestion(
            kind: .aiSearch,
            displayText: BrowserStrings.commandBarAskAI(BrowserStrings.maxAppleIntelligence),
            detailText: query,
            resolvedURLString: "",
        )
        suggestion.isIntelligenceAnswer = true
        return suggestion
    }

    /// Streams the model's answer to `question` into `intelligenceAnswer`.
    func answer(_ question: String) {
        let question = question.trimmingCharacters(in: .whitespacesAndNewlines)
        guard !question.isEmpty else { return }
        answerTask?.cancel()
        intelligenceAnswer = BrowserCommandBarAnswer(question: question)
        answerTask = Task { [weak self] in
            do {
                for try await text in BrowserIntelligence.stream(
                    instructions: BrowserMaxTasks.commandBarInstructions,
                    prompt: question,
                ) {
                    guard !Task.isCancelled else { return }
                    self?.intelligenceAnswer?.text = text
                }
                guard !Task.isCancelled else { return }
                self?.intelligenceAnswer?.isFinished = true
            } catch {
                guard !Task.isCancelled else { return }
                self?.intelligenceAnswer?.isFinished = true
                self?.intelligenceAnswer?.error = BrowserCommandBarAnswer.message(for: error)
            }
        }
    }

    private func clearAnswer() {
        answerTask?.cancel()
        answerTask = nil
        if intelligenceAnswer != nil {
            intelligenceAnswer = nil
        }
    }

    func aiSearchSuggestion(for query: String) -> BrowserCommandSuggestion {
        let provider = aiSearchProviderProvider()
        var suggestion = BrowserCommandSuggestion(
            kind: .aiSearch,
            displayText: BrowserStrings.commandBarAskAI(provider.title),
            detailText: query,
            resolvedURLString: provider.searchURLString(for: query),
        )
        suggestion.aiSearchProvider = provider
        return suggestion
    }

    func primarySuggestion(for query: String) -> BrowserCommandSuggestion? {
        guard let resolvedQuery = navigationResolver.resolve(query) else {
            return nil
        }

        let kind: BrowserCommandSuggestion.Kind =
            switch resolvedQuery.kind {
            case .url:
                .url
            case .search:
                .search
            }

        return BrowserCommandSuggestion(
            kind: kind,
            displayText: resolvedQuery.displayText,
            resolvedURLString: resolvedQuery.resolvedURLString,
        )
    }

    func selectPrimarySuggestionIfNeeded() {
        guard !suggestions.isEmpty else {
            selectedSuggestionIndex = nil
            return
        }

        selectedSuggestionIndex = 0
    }
}
