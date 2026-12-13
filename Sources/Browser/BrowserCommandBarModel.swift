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
    /// An entry that does something, such as opening a new document or a
    /// settings page: listed with the commands, after pages and searches,
    /// and, like a command, it leaves the typed text in the field.
    var isAction = false
    /// The symbol of a command row without a command ID: a plugin's command, whose `resolvedURLString` names
    /// the plugin and command, or an action on a thing by name.
    var pluginSymbol: String?
    /// An action on a thing by name (Go to a Space, Pin to a folder…), which the window performs.
    var namedAction: CoreNamedAction?

    var tabID: String? {
        tabIDs.first
    }

    /// The group of rows this one belongs to: pages, searches or commands.
    var listGroup: Int {
        switch kind {
        case .bookmark, .history, .note, .openTab, .url: isAction ? 2 : 0
        case .aiSearch, .googleSuggestion, .search: 1
        case .command: 2
        }
    }

    var id: String {
        let address = namedAction.map { coreCommandBarNamedActionIdentity(action: $0) } ?? resolvedURLString
        return "\(kind.rawValue)|\(commandID?.rawValue ?? "")|\(displayText)|\(address)|\(tabIDs.joined(separator: ","))"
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
            commandID?.commandBarSystemImageName ?? pluginSymbol ?? "command"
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
            commandId: commandID?.rawValue ?? namedAction?.preferredCommandId,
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
        guard let trimmedQuery = coreTrimmedTitle(title: query),
              let url = coreSearchSuggestionsUrl(query: trimmedQuery).flatMap(URL.init(string:))
        else {
            return []
        }

        do {
            let (data, _) = try await session.data(from: url)
            return Array(coreSearchSuggestions(data: data).prefix(maximumCount))
        } catch {
            return []
        }
    }
}

// MARK: - BrowserCommandBarAnswer

/// Apple Intelligence's answer to a question about the page.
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
    /// Pages from tabs, bookmarks, history and built-in addresses, besides the top hit.
    static let maximumPages = Int(limits[1])
    /// The search engine's suggestions.
    static let maximumRemoteSuggestions = Int(limits[2])
    /// Commands and actions listed after the pages and searches.
    static let maximumTrailingActions = Int(limits[3])
    static let maximumRecentPages = 5
    nonisolated static let maximumVisibleSuggestions = 5

    /// The list's limits, from the Rust core (`command_bar`).
    private static let limits = coreCommandBarLimits()

    /// Missing tab icons can trigger an external domain lookup.
    let allowsSharedFavicons: Bool

    @Published private(set) var isPresented = false
    @Published private(set) var focusRequestID = 0
    @Published private(set) var suggestions = [BrowserCommandSuggestion]()
    @Published private(set) var selectedSuggestionIndex: Int?
    /// The site the bar searches after Tab, shown as a chip before the query.
    @Published private(set) var activeSiteSearch: BrowserSiteSearch?
    /// The answer to the typed text, shown above the list.
    @Published private(set) var instantAnswer: BrowserInstantAnswer? {
        didSet {
            if instantAnswer == nil { instantAnswerText = nil }
            // An answer that goes, or turns into one of another kind, gives the selection back to the rows.
            guard isInstantAnswerSelected, instantAnswer == nil || instantAnswer?.kind != oldValue?.kind else { return }
            deselectInstantAnswer()
        }
    }

    /// The answer's card is the arrow keys' stop above the first row: Return then does what its click does.
    @Published private(set) var isInstantAnswerSelected = false
    @Published var query = "" {
        didSet {
            handleQueryChange()
        }
    }

    /// Where Option-Return sends a page; nil makes it a plain Return.
    var splitSubmitHandler: ((String) -> Void)?
    /// Where Command-Return sends a page; nil makes it a plain Return.
    var backgroundSubmitHandler: ((String) -> Void)?
    /// Instant Links for Shift-Return on a search: opens its top results and
    /// answers true, or false to leave it a plain Return.
    var instantLinksHandler: ((String) -> Bool)?

    /// The search engine the menu on the field's magnifier shows and changes.
    var searchEngineChoice: (current: () -> BrowserSearchEngine, select: (BrowserSearchEngine) -> Void)?
    /// The person's latest searches with the search engine, newest first.
    var recentSearchesProvider: (Int) -> [String] = { _ in [] }
    /// Takes a visited page out of the history's suggestions, for Shift-Delete or a row's ×; nil offers neither.
    var removeSuggestionHandler: ((BrowserCommandSuggestion) -> Void)?

    /// Includes Escape and clicks outside the field.
    var onDismiss: (() -> Void)?

    /// A command takes the place of a page.
    var onActionSelected: ((BrowserCommandID?) -> Void)?

    /// Performs a row that acts on a thing by name.
    var namedActionHandler: ((CoreNamedAction) -> Void)?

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
    private let knownAddressesEnabledProvider: () -> Bool
    /// Settings ▸ Search ▸ Instant Answers: off, no answer card shows and none is asked for.
    private let instantAnswersEnabledProvider: () -> Bool
    private let aiSearchEnabledProvider: () -> Bool
    private let recentPagesProvider: (Int) -> [BrowserCommandSuggestion]
    private let aiSearchProviderProvider: () -> BrowserAISearchProvider
    /// Whether the Ask row goes to the app's own chat, which the person signed in to.
    private let askChatProvider: () -> Bool
    private let siteSearchesProvider: () -> [BrowserSiteSearch]
    private let siteRecentPagesProvider: (BrowserSiteSearch, Int) -> [BrowserCommandSuggestion]
    private let instantAnswerProvider: BrowserInstantAnswerProviding?
    private let instantAnswerDebounceNanoseconds: UInt64

    private var suggestionLoadTask: Task<Void, Never>?
    private var instantAnswerTask: Task<Void, Never>?
    /// The query that produced the current card.
    private var instantAnswerText: String?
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
        allowsSharedFavicons: Bool = true,
        navigationResolver: BrowserNavigationResolver = BrowserNavigationResolver(),
        suggestionDebounceNanoseconds: UInt64 = 150_000_000,
        localSuggestionProvider: @escaping (String, Int) -> [BrowserCommandSuggestion] = { _, _ in [] },
        remoteSuggestionsEnabledProvider: @escaping () -> Bool = { true },
        knownAddressesEnabledProvider: (() -> Bool)? = nil,
        instantAnswersEnabledProvider: @escaping () -> Bool = { true },
        aiSearchProviderProvider: @escaping () -> BrowserAISearchProvider = { .chatGPT },
        aiSearchEnabledProvider: @escaping () -> Bool = { true },
        askChatProvider: @escaping () -> Bool = { false },
        recentPagesProvider: @escaping (Int) -> [BrowserCommandSuggestion] = { _ in [] },
        siteSearchesProvider: @escaping () -> [BrowserSiteSearch] = { [] },
        siteRecentPagesProvider: @escaping (BrowserSiteSearch, Int) -> [BrowserCommandSuggestion] = { _, _ in [] },
        instantAnswerProvider: BrowserInstantAnswerProviding? = nil,
        instantAnswerDebounceNanoseconds: UInt64 = 250_000_000,
        submitHandler: @escaping (String) -> Void,
        openTabHandler: @escaping ([String]) -> Void = { _ in },
        commandHandler: @escaping (BrowserCommandID) -> Void = { _ in },
    ) {
        self.suggestionProvider = suggestionProvider
        self.allowsSharedFavicons = allowsSharedFavicons
        self.navigationResolver = navigationResolver
        self.submitHandler = submitHandler
        self.openTabHandler = openTabHandler
        self.commandHandler = commandHandler
        self.suggestionDebounceNanoseconds = suggestionDebounceNanoseconds
        self.localSuggestionProvider = localSuggestionProvider
        self.remoteSuggestionsEnabledProvider = remoteSuggestionsEnabledProvider
        self.knownAddressesEnabledProvider = knownAddressesEnabledProvider ?? remoteSuggestionsEnabledProvider
        self.instantAnswersEnabledProvider = instantAnswersEnabledProvider
        self.aiSearchProviderProvider = aiSearchProviderProvider
        self.aiSearchEnabledProvider = aiSearchEnabledProvider
        self.askChatProvider = askChatProvider
        self.siteRecentPagesProvider = siteRecentPagesProvider
        self.recentPagesProvider = recentPagesProvider
        self.siteSearchesProvider = siteSearchesProvider
        self.instantAnswerProvider = instantAnswerProvider
        self.instantAnswerDebounceNanoseconds = instantAnswerDebounceNanoseconds
    }

    /// A visited page can leave the suggestions; open tabs, bookmarks, searches and commands cannot.
    func canRemoveSuggestion(_ suggestion: BrowserCommandSuggestion) -> Bool {
        removeSuggestionHandler != nil && suggestion.kind == .history && !suggestion.isAction
            && !suggestion.resolvedURLString.isEmpty
    }

    /// Removes the row and its page from the history's suggestions; the selection stays at its place.
    @discardableResult func removeSuggestion(id: String) -> Bool {
        guard let index = suggestions.firstIndex(where: { $0.id == id }), canRemoveSuggestion(suggestions[index])
        else { return false }
        let removed = suggestions.remove(at: index)
        removeSuggestionHandler?(removed)
        if let selected = selectedSuggestionIndex {
            selectedSuggestionIndex = suggestions.isEmpty
                ? nil
                : min(
                    selected > index ? selected - 1 : selected,
                    suggestions.count - 1,
                )
        }
        return true
    }

    /// Shift-Delete over a selected visited page.
    @discardableResult func removeSelectedSuggestion() -> Bool {
        guard let selectedSuggestion else { return false }
        return removeSuggestion(id: selectedSuggestion.id)
    }

    /// Picks the engine from the magnifier's menu: the typed text is searched there from now on.
    func selectSearchEngine(_ engine: BrowserSearchEngine) {
        searchEngineChoice?.select(engine)
        handleQueryChange()
    }

    /// Searches an earlier search again, from the magnifier's menu.
    func searchAgain(_ text: String) {
        guard let search = primarySuggestion(for: text) else { return }
        submitHandler(search.resolvedURLString)
        dismiss()
    }

    /// Command-Down and Command-Up: the first row of the next or previous
    /// group, as pages, searches and commands come in turn.
    func moveSelectionToGroup(forward: Bool) {
        guard !suggestions.isEmpty else { return }
        isInstantAnswerSelected = false
        // The Rust core (`command_bar`) picks the row.
        let target = Int(coreCommandBarGroupTarget(
            groups: suggestions.map { UInt32($0.listGroup) },
            current: UInt32(selectedSuggestionIndex ?? 0),
            forward: forward,
        ))
        selectionWasChosen = true
        selectedSuggestionIndex = target
    }

    /// A click on the answer: its page, or a search for the text when it has
    /// none. Answers a click copies are copied by the view.
    func openInstantAnswer() {
        guard let instantAnswer, instantAnswer.copyText == nil else { return }
        if let url = instantAnswer.openURL {
            submitHandler(url.absoluteString)
            dismiss()
        } else if let search = primarySuggestion(for: query.trimmingCharacters(in: .whitespacesAndNewlines)) {
            submitHandler(search.resolvedURLString)
            dismiss()
        }
    }

    func waitForPendingInstantAnswer() async {
        await instantAnswerTask?.value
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
        suggestionLoadTask?.cancel()
        suggestionLoadTask = nil
        instantAnswerTask?.cancel()
        instantAnswerTask = nil
        instantAnswer = nil
        presentedPage = nil
        isPresented = false
        onDismiss?()
        activeSiteSearch = nil
        siteSearchTriggerQuery = nil
        completionRemovedQuery = nil
        remoteSuggestions = nil
        query = ""
        suggestions = []
        selectedSuggestionIndex = nil
        isInstantAnswerSelected = false
    }

    /// Up from the first row, or either arrow over an empty list, moves onto the answer's card above the list;
    /// Down from the card comes back to the first row.
    func moveSelection(by offset: Int) {
        if isInstantAnswerSelected {
            guard offset > 0, !suggestions.isEmpty else { return }
            isInstantAnswerSelected = false
            selectionWasChosen = true
            selectedSuggestionIndex = 0
            return
        }
        if instantAnswer != nil, suggestions.isEmpty || (offset < 0 && (selectedSuggestionIndex ?? 0) == 0) {
            isInstantAnswerSelected = true
            selectedSuggestionIndex = nil
            return
        }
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

        isInstantAnswerSelected = false
        selectedSuggestionIndex = index
    }

    /// Command-Return: the chosen page opens in a tab behind and the bar stays,
    /// for the next one. Commands and tabs go as with Return.
    func submitSelectionInBackground() {
        // The answer's card does what its click does, whatever the modifiers.
        if isInstantAnswerSelected {
            submitSelection()
            return
        }
        guard
            let backgroundSubmitHandler,
            let suggestion = selectedSuggestion ?? primarySuggestion(for: query),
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
        if isInstantAnswerSelected {
            submitSelection()
            return
        }
        guard
            let splitSubmitHandler,
            let suggestion = selectedSuggestion ?? primarySuggestion(for: query),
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
        if isInstantAnswerSelected {
            submitSelection()
            return
        }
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
        dismissForAction()
    }

    func submitSelection() {
        if isInstantAnswerSelected {
            openInstantAnswer()
            return
        }
        guard let suggestion = selectedSuggestion ?? primarySuggestion(for: query) else {
            return
        }
        if suggestion.kind == .command, let commandID = suggestion.commandID {
            dismissForAction(commandID)
            commandHandler(commandID)
        } else if suggestion.kind == .command, let namedAction = suggestion.namedAction {
            dismissForAction()
            namedActionHandler?(namedAction)
        } else if suggestion.kind == .command,
                  suggestion.resolvedURLString.hasPrefix(BrowserPlugins.commandURLPrefix)
        {
            dismissForAction()
            let key = suggestion.resolvedURLString.dropFirst(BrowserPlugins.commandURLPrefix.count)
            let parts = key.split(separator: "/", maxSplits: 1).map(String.init)
            if parts.count == 2 {
                Task { @MainActor in _ = try? await BrowserPlugins.shared.run(plugin: parts[0], command: parts[1]) }
            }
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
        // A press can arrive after the list changed. Never submit another row in its place.
        guard selectedSuggestion?.id == id else { return }
        submitSelection()
    }

    func waitForPendingSuggestionLoad() async {
        await suggestionLoadTask?.value
    }

    private func dismissForAction(_ command: BrowserCommandID? = nil) {
        dismiss()
        onActionSelected?(command)
    }

    /// The selection leaves the answer's card for the first row.
    private func deselectInstantAnswer() {
        isInstantAnswerSelected = false
        if selectedSuggestionIndex == nil {
            selectedSuggestionIndex = suggestions.isEmpty ? nil : 0
        }
    }
}

@MainActor private extension BrowserCommandBarModel {
    func handleQueryChange() {
        suggestionLoadTask?.cancel()
        suggestionLoadTask = nil
        selectionWasChosen = false
        isInstantAnswerSelected = false
        updateInstantAnswer()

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
            // The chosen row stays chosen where it moved; the answer's card, when chosen, stays so.
            guard !isInstantAnswerSelected else { return }
            selectedSuggestionIndex = suggestions.isEmpty
                ? nil
                : previousSelection.flatMap { selected in suggestions.firstIndex { $0.id == selected.id } }
                    ?? min(selectedSuggestionIndex ?? 0, suggestions.count - 1)
        }
    }

    /// The Rust core (`command_bar`) ranks the search, matching actions, pages and engine suggestions.
    func assembledSuggestions(
        for query: String,
        localSuggestions: [BrowserCommandSuggestion],
        remoteSuggestions: [String],
    ) -> [BrowserCommandSuggestion] {
        guard !query.isEmpty else {
            return []
        }
        let primary = primarySuggestion(for: query)
        let aiSearch = aiSearchEnabledProvider() || askChatProvider() ? aiSearchSuggestion(for: query) : nil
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
            showKnownAddresses: knownAddressesEnabledProvider(),
            local: localSuggestions.map(\.core),
            primary: primary?.core,
            aiSearch: aiSearch?.core,
            remote: remote.map(\.core),
        ))
        return rows.compactMap { row in
            var suggestion: BrowserCommandSuggestion? =
                switch row.source {
                case .local(let index): localSuggestions[Int(index)]
                case .primary: primary
                case .aiSearch: aiSearch
                case .remote(let index): remote[remote.startIndex + Int(index)]
                case .knownAddress(let displayText, let resolvedURL):
                    BrowserCommandSuggestion(kind: .url, displayText: displayText, resolvedURLString: resolvedURL)
                }
            suggestion?.tabIDs = row.tabIds
            suggestion?.completionText = row.completionText
            return suggestion
        }
    }

    static var localSuggestionLimit: Int { maximumPages + 6 }

    /// Sums and conversions answer at once. Other answers load after a pause.
    func updateInstantAnswer() {
        instantAnswerTask?.cancel()
        instantAnswerTask = nil
        let text = query.trimmingCharacters(in: .whitespacesAndNewlines)
        guard isPresented, activeSiteSearch == nil, !text.isEmpty, instantAnswersEnabledProvider(),
              let provider = instantAnswerProvider,
              presentedPage.map({ query != $0.resolvedURLString }) ?? true
        else {
            instantAnswer = nil
            return
        }
        if let local = provider.localAnswer(for: text) {
            instantAnswerText = text
            instantAnswer = local
            return
        }
        guard let kind = provider.networkAnswerKind(for: text), remoteSuggestionsEnabledProvider() else {
            instantAnswer = nil
            return
        }
        if instantAnswer?.kind != kind
            || !coreInstantAnswerContinuesQuery(answered: instantAnswerText ?? "", current: text)
        {
            instantAnswer = nil
        }
        let debounce = instantAnswerDebounceNanoseconds
        instantAnswerTask = Task { [weak self] in
            if debounce > 0 {
                do { try await Task.sleep(nanoseconds: debounce) } catch { return }
            }
            // The switch may have gone off while typing paused.
            guard self?.instantAnswersEnabledProvider() == true,
                  self?.remoteSuggestionsEnabledProvider() == true else { return }
            let answer = await provider.answer(for: text)
            guard !Task.isCancelled, let self, isPresented,
                  query.trimmingCharacters(in: .whitespacesAndNewlines) == text
            else { return }
            instantAnswerText = text
            instantAnswer = answer
        }
    }

    func aiSearchSuggestion(for query: String) -> BrowserCommandSuggestion {
        if askChatProvider() {
            return BrowserCommandSuggestion(
                kind: .aiSearch,
                displayText: BrowserStrings.commandBarAskChat,
                detailText: query,
                resolvedURLString: BrowserChatURL.askURLString(prompt: query),
            )
        }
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
