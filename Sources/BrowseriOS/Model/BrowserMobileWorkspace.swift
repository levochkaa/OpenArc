// BrowserMobileWorkspace.swift

import Foundation
import UIKit

// MARK: - BrowserMobileTab

struct BrowserMobileTab: Identifiable, Equatable {
    let id: String
    let runtimeID: String
    var urlString: String
    var title: String
    var state: BrowserMobilePageState
    var spaceID: String?
    var placement = BrowserTabPlacement.temporary
    var pinnedFolderID: String?
    var userTitleOverride: String?
    /// A private tab lives only in this window's memory: it is never saved,
    /// synced or archived, and its page keeps website data in memory only.
    var isPrivate = false
    /// The tab on screen as a page, or a link on it, opened this one: closed by a swipe from the edge, it leads there.
    var openerID: String?

    /// No page is open in it, nor on its way as in a popup that just opened.
    var isBlank: Bool { urlString == "about:blank" && !state.isOpeningPopup }

    var chatID: UUID? { BrowserMobileChatThread.id(in: urlString) }

    /// The name of the file the tab shows, nil for a page from the web.
    var fileName: String? { BrowserMobileOpenedFiles.name(of: urlString) }
}

// MARK: - BrowserMobileClosedTabs

/// What Undo needs to bring closed tabs back where they were.
struct BrowserMobileClosedTabs {
    struct Tab {
        let id: String
        let archiveID: String
        /// Its place among the pinned tabs, if it was pinned.
        let pinIndex: Int?
    }

    /// The tabs that went to the Archive. Private and blank tabs are gone for good.
    let archived: [Tab]
    /// How many tabs closed, the blank ones included.
    let count: Int

    fileprivate let order: [String]
    fileprivate let recent: [String]
    fileprivate let selectedTabID: String?
    /// No tab was left, so the window opened a blank one.
    fileprivate let emptiedWindow: Bool
}

// MARK: - BrowserMobileWorkspace

@MainActor final class BrowserMobileWorkspace {
    // MARK: Private

    private static let blankURL = URL(string: "about:blank")!

    // MARK: Internal

    var onChange: (() -> Void)?
    /// A page is about to open a tab of its own, or its link menu a link in
    /// a new tab, and select it; the page still shows.
    var onPageOpensTab: (() -> Void)?
    /// A link opened in a new tab behind the selected one.
    var onTabOpensInBackground: (() -> Void)?
    /// An extension sent the person to Settings › Extensions, or to the page there of the one with this ID.
    var onExtensionSettings: ((String?) -> Void)?
    /// The open page uses the two fingers on it itself.
    var onPinchTaken: (() -> Void)?
    private(set) var tabs = [BrowserMobileTab]()
    private(set) var selectedTabID: String? {
        didSet {
            guard let selectedTabID, !keepsRecentOrder else { return }
            if recentTabIDs.first != selectedTabID {
                if !recentTabIDs.contains(selectedTabID),
                   tabs.first(where: { $0.id == selectedTabID })?.placement != .temporary
                {
                    switcherInput = nil
                }
                recentTabIDs.removeAll { $0 == selectedTabID }
                recentTabIDs.insert(selectedTabID, at: 0)
                saveRecent()
            }
            if isReady, oldValue != selectedTabID, movesRecent {
                reconcileSwitcher()
                if switcherIDs.last != selectedTabID, let index = switcherIDs.firstIndex(of: selectedTabID) {
                    switcherIDs.append(switcherIDs.remove(at: index))
                    saveSwitcher()
                }
            }
        }
    }

    /// Tabs this window showed, the latest first.
    private(set) var recentTabIDs = [String]()
    private(set) var isRestoring = false
    private(set) var isReady = false
    private(set) var sessionError: String?
    private(set) var navigationError: String?
    private(set) var javaScriptDialog: BrowserMobileJavaScriptDialog?
    private(set) var httpAuthentication: BrowserMobileHTTPAuthentication?
    private(set) var profileDocument: BrowserMobileProfileDocument?
    private(set) var selectedSpaceID: String?
    /// Counts links that other apps opened here, so the UI shows each page
    /// instead of the search it opens on launch.
    private(set) var openedLinkCount = 0
    /// Counts files from other apps that could not open, for the UI to say so.
    private(set) var openedFileFailureCount = 0
    /// Search opens pages in private tabs. It lasts while the window is open.
    var isIncognito = false
    /// Says which sites open in private tabs.
    var privacy = BrowserMobilePrivacy.shared {
        didSet { extensionEngine?.privacy = privacy }
    }

    /// The sites' icons, kept in files named by host.
    var favicons = BrowserMobileFavicons.shared

    /// The tabs' pictures, which go when their tabs do.
    var thumbnails = BrowserMobileTabThumbnails.shared

    /// Set while a selection leaves the switcher's order as it is.
    private var keepsRecentOrder = false

    private let engine: any BrowserMobileEngine
    private let store: (any BrowserMobileSessionStoring)?
    private let navigationResolver: BrowserNavigationResolver
    private var hasRestored = false
    private var isClosed = false
    private var pendingSave: BrowserMobileSession?
    private var lastSaved: BrowserMobileSession?
    private var saveWorker: Task<Void, Never>?
    private var saveFailed = false
    private var isJavaScriptDialogPresentationActive = false
    private var isSyncActive = false
    private var isSceneAttached = false
    private var isActivityActive = false
    private let selectionLeaseOwner = UUID()
    private var expiryHydrationCheck: (@MainActor () -> Bool)?
    private var profileLoader: (@MainActor () async throws -> BrowserMobileProfileDocument)?
    private var sceneID = ""
    private var scenePreferences: UserDefaults?
    private var documentObserver: UUID?
    private var downloadsObserver: UUID?
    private var applyingDocument = false
    private var registeredRuntimeIDs = Set<String>()
    private var adoptedPopupRuntimeID: String?
    private var unloadedPersistentIDs = Set<String>()
    /// Links from other apps that arrived before the tabs were restored, or
    /// before it was known which of them open privately.
    private var pendingOpenedLinks = [URL]()
    /// Files other apps handed over that are still being copied.
    private var incomingFileCount = 0
    /// The state a popup's tab starts with while the profile document adds it.
    private var adoptedPopupState: BrowserMobilePageState?
    /// The tabs `notify` last saw.
    private var knownTabIDs = Set<String>()

    // Visual order survives preference changes independently of the history used on close.
    private var switcherIDs = [String]()
    private var switcherInput: [CoreSwitcherTab]?
    /// Pins of a workspace without a profile document.
    private let ownPins: BrowserMobileTabPins

    var syncSession: BrowserMobileSyncSession? { profileDocument?.syncSession }
    var downloads: BrowserMobileDownloads? { profileDocument?.downloads }

    var spaces: [BrowserSpaceSessionSnapshot] { profileDocument?.snapshot.spaces ?? [] }
    /// Every tab of this window: the mobile tabs and the window's private
    /// tabs. Space tabs open as mobile tabs and never show here themselves.
    var visibleTabs: [BrowserMobileTab] { tabs }

    var selectedTab: BrowserMobileTab? { tabs.first { $0.id == selectedTabID } }

    /// The tabs of the account's Spaces, as the Spaces picker lists them.
    /// They have no page here: opening one makes a mobile tab.
    var spaceTabs: [BrowserMobileTab] {
        (profileDocument?.snapshot.tabs ?? []).compactMap { record in
            guard let id = record.id else { return nil }
            let unavailable = BrowserMobileSession.tabURL(record.urlString) == nil
            return BrowserMobileTab(
                id: id, runtimeID: "", urlString: record.urlString, title: record.pageTitle ?? "",
                state: BrowserMobilePageState(
                    url: URL(string: record.urlString),
                    error: unavailable ? "This address is unavailable on this device." : nil,
                ),
                spaceID: record.spaceID, placement: record.placement, pinnedFolderID: record.pinnedFolderID,
                userTitleOverride: record.userTitleOverride,
            )
        }
    }

    /// The tab switcher's tabs from its start: the pinned ones in the order
    /// they were pinned, then the others, the newest last.
    var switcherTabs: [BrowserMobileTab] {
        reconcileSwitcher()
        let byID = Dictionary(uniqueKeysWithValues: tabs.map { ($0.id, $0) })
        let pins = tabPins
        return pins.ids.compactMap { byID[$0] } + switcherIDs.compactMap { pins.contains($0) ? nil : byID[$0] }
    }

    var supportsArchive: Bool { profileDocument?.supportsArchive == true }
    var canRestoreArchivedTab: Bool { canEdit && profileDocument?.canRestoreArchivedTab == true }
    var canManageArchive: Bool { canEdit && profileDocument?.canManageArchive == true }
    var isArchiveOperationInFlight: Bool { profileDocument?.isArchiveOperationInFlight == true }
    var archiveError: String? { profileDocument?.archiveError }
    var archiveRevision: Int { profileDocument?.archiveRevision ?? 0 }
    var automaticTabArchivalEnabled: Bool { profileDocument?.automaticTabArchivalEnabled ?? false }
    var temporaryTabLifetime: BrowserTemporaryTabLifetime { profileDocument?.temporaryTabLifetime ?? .defaultValue }
    var automaticTabArchivalError: String? { profileDocument?.automaticTabArchivalError }
    var canConfigureAutomaticTabArchival: Bool {
        canEdit && profileDocument?.supportsAutomaticTabArchival == true && profileDocument?.canManageArchive == true
    }

    var canFindInPage: Bool {
        guard isReady, !isClosed, !isRestoring, javaScriptDialog == nil, httpAuthentication == nil,
              let tab = selectedTab, tab.state.error == nil, tab.urlString != "about:blank"
        else { return false }
        return engine.canFindInPage(id: tab.runtimeID)
    }

    /// Another app's link or file waits to open, so the window should not turn to search.
    var isOpeningLink: Bool { !pendingOpenedLinks.isEmpty || incomingFileCount > 0 }

    var isFindInPageVisible: Bool { engine.isFindInPageVisible }

    /// The WebKit engine whose pages run extensions, if this workspace has one.
    var extensionEngine: BrowserWebKitEngine? { engine as? BrowserWebKitEngine }

    var pageZoom: CGFloat {
        get { selectedTab.map { engine.pageZoom(id: $0.runtimeID) } ?? 1 }
        set { selectedTab.map { engine.setPageZoom(id: $0.runtimeID, newValue) } }
    }

    var prefersDesktopSite: Bool {
        get { selectedTab.map { engine.prefersDesktopSite(id: $0.runtimeID) } ?? false }
        set { selectedTab.map { engine.setPrefersDesktopSite(id: $0.runtimeID, newValue) } }
    }

    /// Reader Mode for the selected tab.
    var isReading: Bool {
        get { selectedTab?.state.isReading ?? false }
        set { selectedTab.map { engine.setReading(id: $0.runtimeID, newValue) } }
    }

    /// Whether the open page has its own use for the fingers on it now.
    var pageTakesPinch: Bool { selectedTab.map { engine.takesPinch(id: $0.runtimeID) } ?? false }

    /// The pinned tabs, shared by all windows of the profile.
    private var tabPins: BrowserMobileTabPins { profileDocument?.tabPins ?? ownPins }

    private var movesRecent: Bool { BrowserMobileTabLayout.movesRecent(scenePreferences ?? .standard) }

    private var canEdit: Bool {
        isReady && !isClosed && !isRestoring && (profileDocument?.canEdit ?? true)
    }

    private var selectionKey: String { "mobile.scene." + Data(sceneID.utf8).base64EncodedString() }

    init(
        engine: any BrowserMobileEngine, store: any BrowserMobileSessionStoring,
        preferences: UserDefaults? = nil,
        navigationResolver: BrowserNavigationResolver = BrowserNavigationResolver(),
    ) {
        self.engine = engine
        self.store = store
        self.scenePreferences = preferences
        self.ownPins = BrowserMobileTabPins(preferences: preferences)
        self.navigationResolver = navigationResolver
        (engine as? BrowserWebKitEngine)?
            .onPrivateNavigation = { [weak self] in self?.submitInNewPrivateTab($0.absoluteString) }
        engine.onEvent = { [weak self] event in self?.receive(event) }
        engine.onPopupCreated = { [weak self] runtimeID, url in self?.adoptPopup(runtimeID: runtimeID, url: url) }
        ownPins.onChange = { [weak self] in self?.notify() }
    }

    init(
        engine: any BrowserMobileEngine, sceneID: String,
        profileLoader: @escaping @MainActor () async throws -> BrowserMobileProfileDocument,
        preferences: UserDefaults = .standard,
        navigationResolver: BrowserNavigationResolver = BrowserNavigationResolver(),
    ) {
        self.engine = engine
        self.store = nil
        self.navigationResolver = navigationResolver
        self.profileLoader = profileLoader
        self.sceneID = sceneID
        self.scenePreferences = preferences
        self.ownPins = BrowserMobileTabPins(preferences: nil)
        (engine as? BrowserWebKitEngine)?
            .onPrivateNavigation = { [weak self] in self?.submitInNewPrivateTab($0.absoluteString) }
        engine.onEvent = { [weak self] event in self?.receive(event) }
        engine.onPopupCreated = { [weak self] runtimeID, url in self?.adoptPopup(runtimeID: runtimeID, url: url) }
    }

    /// The tab pinned in a Space at this address. Favorites are the computer's own.
    func pinnedSpaceTabID(urlString: String) -> String? {
        profileDocument?.snapshot.tabs.first { $0.placement == .spacePinned && $0.urlString == urlString }?.id
    }

    /// Adds the tab's page to a Space as a pinned tab. The mobile tab stays where it is.
    @discardableResult func pinTab(
        id: String,
        spaceID: String? = nil,
        pinnedFolderID: String? = nil,
    ) -> String? {
        // A file is only on this device, so no Space holds it.
        guard canEdit, let profileDocument, let tab = tabs.first(where: { $0.id == id }), !tab.isPrivate,
              BrowserMobileSession.tabURL(tab.urlString) != nil, tab.urlString != "about:blank", tab.fileName == nil,
              let space = spaceID ?? selectedSpaceID ?? spaces.first?.id,
              let id = profileDocument.createTab(
                  urlString: tab.urlString, spaceID: space, placement: .spacePinned, pinnedFolderID: pinnedFolderID,
              ) else { return nil }
        if !tab.title.isEmpty {
            profileDocument.setPageTitle(tabID: id, title: tab.title)
        }
        return id
    }

    /// Whether the tab is pinned to the start of the tab switcher.
    func isTabPinned(id: String) -> Bool { tabPins.contains(id) }

    func setTabPinned(_ pinned: Bool, id: String) {
        guard canEdit, let tab = tabs.first(where: { $0.id == id }) else { return }
        if pinned {
            tabPins.pin(id, isPrivate: tab.isPrivate)
        } else {
            tabPins.unpin(id)
        }
    }

    /// Puts a tab before another one of the switcher, or last: among the pinned tabs or among the others,
    /// which pins or unpins it.
    func moveTab(id: String, before other: String?, isPinned: Bool) {
        guard canEdit, let tab = tabs.first(where: { $0.id == id }) else { return }
        if isPinned { return tabPins.move(id, isPrivate: tab.isPrivate, before: other) }
        reconcileSwitcher()
        switcherIDs = switcherIDs.moving(id, before: other)
        saveSwitcher()
        if tabPins.contains(id) { tabPins.unpin(id) } else { notify() }
    }

    func openChat(id: UUID) {
        guard canEdit else { return }
        navigationError = nil
        insertNewTab(url: BrowserMobileChatThread.url(id))
        notify()
    }

    func duplicateTab(id: String) {
        guard canEdit, let tab = tabs.first(where: { $0.id == id }) else { return }
        if let chatID = tab.chatID {
            let copy = BrowserMobileChatThread(id: UUID())
            do {
                try copy.save(BrowserMobileChatThread(id: chatID).load())
                openChat(id: copy.id)
            } catch {
                navigationError = String(mobile: "Tabs could not be saved. Try again.")
                notify()
            }
            return
        }
        guard let url = BrowserMobileSession.pageURL(tab.urlString) else { return }
        if tab.isPrivate {
            insertPrivateTab(url: url, selects: true)
        } else {
            insertNewTab(url: url)
        }
        notify()
    }

    func pageText(completion: @escaping @MainActor (BrowserMobilePageText?) -> Void) {
        guard let tab = selectedTab else { return completion(nil) }
        engine.pageText(id: tab.runtimeID, completion: completion)
    }

    /// Puts translations into the tab `pageText` was read from, unless it changed since.
    func applyTranslatedText(tabID: String, start: Int, texts: [String]) {
        guard let tab = tabs.first(where: { $0.id == tabID }) else { return }
        engine.applyTranslatedText(id: tab.runtimeID, start: start, texts: texts)
    }

    func restoreOriginalText() {
        selectedTab.map { engine.restoreOriginalText(id: $0.runtimeID) }
    }

    /// Opens a page's link in a new tab next to the current one; in the
    /// background, the current tab stays selected.
    func openLinkInNewTab(_ url: URL, inBackground: Bool) {
        guard canEdit, let url = BrowserMobileSession.allowedURL(url.absoluteString) else { return }
        guard !privacy.isReadingAdultList else {
            privacy.whenAdultListIsRead { [weak self] in self?.openLinkInNewTab(url, inBackground: inBackground) }
            return
        }
        if inBackground { onTabOpensInBackground?() }
        let openerID = selectedTabID
        defer { rememberOpener(openerID) }
        // A link from a private page stays private.
        if selectedTab?.isPrivate == true || privacy.shouldOpenPrivately(url) {
            insertPrivateTab(url: url, selects: !inBackground)
            notify()
            return
        }
        guard inBackground else {
            insertNewTab(url: url)
            notify()
            return
        }
        if let profileDocument {
            _ = profileDocument.createMobileTab(urlString: url.absoluteString)
            return
        }
        let tab = BrowserMobileTab(
            id: UUID().uuidString,
            runtimeID: UUID().uuidString,
            urlString: url.absoluteString,
            title: "",
            state: BrowserMobilePageState(url: url),
        )
        tabs.append(tab)
        enqueueCurrentSession()
        engine.createTab(id: tab.runtimeID, url: url)
        notify()
    }

    @discardableResult func setAutomaticTabArchival(lifetime: BrowserTemporaryTabLifetime?) -> Bool {
        guard canConfigureAutomaticTabArchival else { return false }
        return profileDocument?.setAutomaticTabArchival(lifetime: lifetime) ?? false
    }

    func reloadAutomaticTabArchivalSettings() {
        profileDocument?.reloadAutomaticTabArchivalSettings()
        notify()
    }

    func archivePage(before: BrowserTabArchiveCursor? = nil, limit: Int = 50) throws -> BrowserTabArchivePage {
        guard let profileDocument else { throw BrowserTabArchiveError.unsupportedStore }
        return try profileDocument.archivePage(before: before, limit: limit)
    }

    func searchArchivePage(
        query: String, before: BrowserTabArchiveCursor? = nil, limit: Int = 50,
    ) async throws -> BrowserTabArchivePage {
        guard let profileDocument else { throw BrowserTabArchiveError.unsupportedStore }
        return try await profileDocument.searchArchivePage(query: query, before: before, limit: limit)
    }

    func archiveClearBoundary() async throws -> BrowserTabArchiveBoundary {
        guard let profileDocument else { throw BrowserTabArchiveError.unsupportedStore }
        return try await profileDocument.archiveClearBoundary()
    }

    @discardableResult func deleteArchivedTab(id: String) async -> Bool {
        guard canManageArchive, let profileDocument else { return false }
        return await profileDocument.deleteArchivedTab(id: id)
    }

    @discardableResult func clearArchive(through boundary: BrowserTabArchiveBoundary) async -> Bool {
        guard canManageArchive, let profileDocument else { return false }
        return await profileDocument.clearArchive(through: boundary)
    }

    /// Opens an archived tab again as a new mobile tab, pinned at `pinIndex` if it was pinned.
    @discardableResult func restoreArchivedTab(id: String, pinIndex: Int? = nil, openerID: String? = nil) -> String? {
        guard canRestoreArchivedTab,
              let restoredID = profileDocument?.restoreArchivedMobileTab(archiveID: id)
        else { return nil }
        if let pinIndex { tabPins.pin(restoredID, isPrivate: false, at: pinIndex) }
        selectTab(id: restoredID)
        if let openerID { rememberOpener(openerID) }
        return restoredID
    }

    /// Opens a Space tab from the account's computers as a mobile tab, or
    /// selects the mobile tab already showing its address.
    @discardableResult func openSpaceTab(id: String) -> String? {
        guard canEdit, let profileDocument,
              let record = profileDocument.snapshot.tabs.first(where: { $0.id == id })
        else { return nil }
        guard let url = BrowserMobileSession.tabURL(record.urlString) else {
            navigationError = "This address is unavailable on this device."
            notify()
            return nil
        }
        if let open = tabs.first(where: { !$0.isPrivate && $0.urlString == url.absoluteString }) {
            selectTab(id: open.id)
            return open.id
        }
        navigationError = nil
        guard let tabID = profileDocument.createMobileTab(
            urlString: url.absoluteString, title: record.userTitleOverride ?? record.pageTitle,
        ) else { return nil }
        selectTab(id: tabID)
        return tabID
    }

    @discardableResult func presentFindInPage() -> Bool {
        guard canFindInPage, let tab = selectedTab else { return false }
        return engine.presentFindInPage(id: tab.runtimeID)
    }

    func dismissFindInPage() { engine.dismissFindInPage() }

    func restore() async {
        guard !isClosed, !hasRestored, !isRestoring else { return }
        if profileLoader != nil {
            await restoreProfile()
            return
        }
        isRestoring = true
        sessionError = nil
        notify()
        do {
            let saved = try await store?.load()
            guard !isClosed else { isRestoring = false
                return
            }
            try saved?.validate()
            let logicalTabs = saved?.tabs ?? []
            tabs = logicalTabs.map {
                BrowserMobileTab(
                    id: $0.id,
                    runtimeID: UUID().uuidString,
                    urlString: $0.urlString,
                    title: $0.title,
                    state: BrowserMobilePageState(url: URL(string: $0.urlString)),
                )
            }
            selectedTabID = saved?.selectedTabID ?? tabs.first?.id
            lastSaved = saved
            hasRestored = true
            // Register every identity before the first engine call. Engine
            // state events are allowed to arrive synchronously from create.
            let restoringTabs = tabs
            for tab in restoringTabs where tab.chatID == nil {
                guard !isClosed else { break }
                engine.createTab(id: tab.runtimeID, url: URL(string: tab.urlString)!)
            }
            guard !isClosed else { isRestoring = false
                return
            }
            isRestoring = false
            isReady = true
            if tabs.isEmpty {
                insertNewTab(url: Self.blankURL)
            } else {
                selectCurrentRuntime()
            }
            enqueueCurrentSession()
            notify()
            openPendingLinks()
        } catch {
            guard !isClosed else { isRestoring = false
                return
            }
            isRestoring = false
            isReady = false
            sessionError = error.localizedDescription
            notify()
        }
    }

    /// Opens a link that another app handed over, as the default browser
    /// does: in a new tab that takes the selection, or in an empty one.
    func openLinkFromAnotherApp(_ url: URL) {
        guard let url = BrowserMobileSession.allowedURL(url.absoluteString), url.scheme != "about" else { return }
        openReceived(url)
    }

    /// Opens a file that another app handed over, as its links open.
    func openFileFromAnotherApp(_ source: URL, inPlace: Bool) async {
        incomingFileCount += 1
        let url = try? await BrowserMobileOpenedFiles.take(source, inPlace: inPlace)
        incomingFileCount -= 1
        guard !isClosed else { return }
        guard let url else {
            openedFileFailureCount += 1
            notify()
            return
        }
        openReceived(url)
    }

    /// Opens a file of Downloads, already copied, in a new tab. One a private page downloaded stays private.
    func openFile(_ url: URL, isPrivate: Bool) {
        guard canEdit, BrowserMobileOpenedFiles.isAddress(url.absoluteString) else { return }
        navigationError = nil
        if isPrivate || selectedTab?.isPrivate == true {
            insertPrivateTab(url: url, selects: true)
        } else {
            insertNewTab(url: url)
        }
        notify()
    }

    /// Deletes the icons and pictures of every site that is not open in a
    /// tab, here or in a Space. Goes with clearing history.
    func clearPageTraces() async {
        guard let profileDocument else { return }
        favicons.clear(
            keepingPages: (profileDocument.mobileTabs.map(\.record.urlString))
                + profileDocument.snapshot.tabs.map(\.urlString),
        )
        thumbnails.removeSaved(except: Set(profileDocument.mobileTabs.map(\.id)))
        await thumbnails.waitForDisk()
        notify()
    }

    func newTab() {
        guard canEdit else { return }
        navigationError = nil
        insertNewTab(url: Self.blankURL)
        notify()
    }

    /// Opens what the user typed in a new tab, so the current page stays.
    func submitInNewTab(_ input: String) {
        guard canEdit else { return }
        guard let resolution = navigationResolver.resolve(input),
              let url = BrowserMobileSession.allowedURL(resolution.resolvedURLString)
        else {
            navigationError = "This address cannot be opened in this browser. Use an HTTP or HTTPS address."
            notify()
            return
        }
        guard !privacy.isReadingAdultList else {
            privacy.whenAdultListIsRead { [weak self] in self?.submitInNewTab(input) }
            return
        }
        navigationError = nil
        if let tab = selectedTab, !tab.isPrivate, tab.isBlank, tab.state.error == nil {
            submit(input)
            return
        }
        insertNewTab(url: url)
        notify()
    }

    /// Opens what the user typed in a new private tab.
    func submitInNewPrivateTab(_ input: String) {
        guard canEdit else { return }
        guard let resolution = navigationResolver.resolve(input),
              let url = BrowserMobileSession.allowedURL(resolution.resolvedURLString)
        else {
            navigationError = "This address cannot be opened in this browser. Use an HTTP or HTTPS address."
            notify()
            return
        }
        navigationError = nil
        insertPrivateTab(url: url, selects: true)
        notify()
    }

    func snapshot(
        tabID: String, rect: CGRect? = nil, width: CGFloat, completion: @escaping @MainActor (UIImage?) -> Void,
    ) {
        guard let tab = tabs.first(where: { $0.id == tabID }), registeredRuntimeIDs.contains(tab.runtimeID)
            || profileDocument == nil
        else {
            completion(nil)
            return
        }
        engine.snapshot(id: tab.runtimeID, rect: rect, width: width, completion: completion)
    }

    func setObscuredInsets(_ insets: UIEdgeInsets) { engine.setObscuredInsets(insets) }

    func setViewportInsets(minimum: UIEdgeInsets, maximum: UIEdgeInsets) {
        engine.setViewportInsets(minimum: minimum, maximum: maximum)
    }

    func setAllowsElementFullscreen(_ allows: Bool) { engine.setAllowsElementFullscreen(allows) }

    func scrollView(tabID: String) -> UIScrollView? {
        guard let tab = tabs.first(where: { $0.id == tabID }) else { return nil }
        return engine.scrollView(id: tab.runtimeID)
    }

    /// The tab's page for the share sheet, while it shows `url`.
    func sharedPage(tabID: String, url: URL) -> Any? {
        guard let tab = tabs.first(where: { $0.id == tabID }) else { return nil }
        return engine.sharedPage(id: tab.runtimeID, url: url)
    }

    func iconURLs(tabID: String, completion: @escaping @MainActor ([URL]) -> Void) {
        guard let tab = tabs.first(where: { $0.id == tabID }) else {
            completion([])
            return
        }
        engine.iconURLs(id: tab.runtimeID, completion: completion)
    }

    func submit(_ input: String) {
        guard canEdit else { return }
        guard let resolution = navigationResolver.resolve(input),
              let url = BrowserMobileSession.allowedURL(resolution.resolvedURLString)
        else {
            navigationError = "This address cannot be opened in this browser. Use an HTTP or HTTPS address."
            notify()
            return
        }
        guard !privacy.isReadingAdultList || selectedTab?.isPrivate == true else {
            privacy.whenAdultListIsRead { [weak self] in self?.submit(input) }
            return
        }
        navigationError = nil
        if selectedTab?.isPrivate != true, privacy.shouldOpenPrivately(url) {
            insertPrivateTab(url: url, selects: true)
            notify()
            return
        }
        if let index = tabs.firstIndex(where: { $0.id == selectedTabID }), tabs[index].isPrivate {
            if tabs[index].urlString != url.absoluteString {
                tabs[index].title = ""
                tabs[index].state.title = ""
            }
            tabs[index].urlString = url.absoluteString
            tabs[index].state.url = url
            tabs[index].state.error = nil
            engine.navigate(id: tabs[index].runtimeID, url: url)
            notify()
            return
        }
        if let profileDocument {
            guard let tab = selectedTab else {
                insertNewTab(url: url)
                notify()
                return
            }
            if tab.urlString == url.absoluteString, registeredRuntimeIDs.contains(tab.runtimeID) {
                engine.navigate(id: tab.runtimeID, url: url)
            } else {
                // Reconciliation owns exactly one create/navigation after the
                // document accepts the action, including unsupported URL recovery.
                if !profileDocument.updateMobileTab(id: tab.id, urlString: url.absoluteString) {
                    navigationError = profileDocument.mobileTabError
                }
            }
            notify()
            return
        }
        guard let index = tabs.firstIndex(where: { $0.id == selectedTabID }) else {
            insertNewTab(url: url)
            notify()
            return
        }
        let runtimeID = tabs[index].runtimeID
        let wasChat = tabs[index].chatID != nil
        if tabs[index].urlString != url.absoluteString {
            tabs[index].title = ""
            tabs[index].state.title = ""
        }
        tabs[index].urlString = url.absoluteString
        tabs[index].state.url = url
        tabs[index].state.error = nil
        enqueueCurrentSession()
        if wasChat {
            engine.createTab(id: runtimeID, url: url)
            selectCurrentRuntime()
        } else {
            engine.navigate(id: runtimeID, url: url)
        }
        notify()
    }

    func selectTab(id: String) {
        guard canEdit, tabs.contains(where: { $0.id == id }) else { return }
        let previousID = selectedTabID
        unloadedPersistentIDs.remove(id)
        selectedTabID = id
        cancelJavaScriptDialogIfSelectionChanged()
        navigationError = nil
        enqueueCurrentSession()
        selectCurrentRuntime()
        recordSelectionActivity(previousID: previousID)
        notify()
    }

    /// Selects a tab without making it the newest in the switcher, as a
    /// swipe along the bar moves through the row without reordering it.
    func selectTabInPlace(id: String) {
        keepsRecentOrder = true
        defer { keepsRecentOrder = false }
        selectTab(id: id)
    }

    /// The Space the Spaces picker shows. The selected tab stays.
    func selectSpace(id: String) {
        guard canEdit, spaces.contains(where: { $0.id == id }) else { return }
        selectedSpaceID = id
        saveSceneSelection()
        notify()
    }

    /// Closes the tab; returns the archive entry's ID when it went to the
    /// archive, to restore it by.
    @discardableResult func closeTab(id: String) -> String? {
        guard canEdit, let tab = tabs.first(where: { $0.id == id }) else { return nil }
        let previousID = selectedTabID
        defer {
            if selectedTabID != previousID {
                recordSelectionActivity(previousID: previousID)
            }
        }
        if tab.isPrivate {
            // Closing discards it: nothing is archived or saved.
            removePrivateTab(tab)
            engine.closeTab(id: tab.runtimeID)
            return nil
        }
        if let profileDocument {
            let current = profileDocument.mobileTab(id: id)
            let title = current?.record.urlString == tab.urlString ? tab.title : nil
            let archiveID = profileDocument.closeMobileTab(id: id, displayTitle: title)
            if profileDocument.mobileTab(id: id) != nil {
                navigationError = profileDocument.archiveError ?? profileDocument.mobileTabError
                updateProfileError()
                notify()
                return nil
            }
            return archiveID
        }
        removeTab(runtimeID: tab.runtimeID)
        if tab.chatID == nil { engine.closeTab(id: tab.runtimeID) }
        return nil
    }

    /// The tab's place among the pinned ones, to bring it back there.
    func pinIndex(id: String) -> Int? { tabPins.index(of: id) }

    /// The unpinned tabs beside this one that "Close Other Tabs" closes: a
    /// private tab's are private, any other's are not.
    func closableTabs(besides id: String) -> [String] {
        guard let tab = tabs.first(where: { $0.id == id }) else { return [] }
        return switcherTabs
            .filter { $0.id != id && $0.isPrivate == tab.isPrivate && !tabPins.contains($0.id) }
            .map(\.id)
    }

    /// Shows this tab and closes the others, except pinned ones.
    @discardableResult func closeOtherTabs(id: String) -> BrowserMobileClosedTabs? {
        closeTabs(ids: closableTabs(besides: id), selecting: id)
    }

    /// Closes this tab, pinned or not, and all the others except pinned ones.
    @discardableResult func closeAllTabs(from id: String) -> BrowserMobileClosedTabs? {
        closeTabs(ids: closableTabs(besides: id) + [id])
    }

    /// Closes the tabs at once. Returns what `restoreClosedTabs` needs to
    /// bring them back, or nil when none of them went to the Archive.
    @discardableResult func closeTabs(ids: [String], selecting: String? = nil) -> BrowserMobileClosedTabs? {
        let closing = Set(ids)
        guard canEdit, tabs.contains(where: { closing.contains($0.id) }) else { return nil }
        reconcileSwitcher()
        let order = switcherIDs
        let recent = recentTabIDs
        let previousID = selectedTabID
        if let selecting { selectTab(id: selecting) }
        var archived = [BrowserMobileClosedTabs.Tab]()
        let close = { [self] in
            // The selected tab goes last, so no page shows for a moment in between.
            for tab in tabs.filter({ closing.contains($0.id) && $0.id != selectedTabID })
                + tabs.filter({ closing.contains($0.id) && $0.id == selectedTabID })
            {
                let pinIndex = tabPins.index(of: tab.id)
                guard let archiveID = closeTab(id: tab.id) else { continue }
                archived.append(.init(id: tab.id, archiveID: archiveID, pinIndex: pinIndex))
            }
        }
        if let profileDocument {
            profileDocument.batch(close)
        } else {
            close()
        }
        if selectedTabID != previousID { recordSelectionActivity(previousID: previousID) }
        guard !archived.isEmpty else { return nil }
        // Undo adds them in the order they had among the tabs.
        archived.sort { (order.firstIndex(of: $0.id) ?? 0) < (order.firstIndex(of: $1.id) ?? 0) }
        return BrowserMobileClosedTabs(
            archived: archived, count: closing.count, order: order, recent: recent, selectedTabID: previousID,
            emptiedWindow: tabs.isEmpty,
        )
    }

    /// Brings closed tabs back in their places, pinned if they were, and shows
    /// the tab that showed before. Returns the new ID of each restored tab by
    /// its old one.
    @discardableResult func restoreClosedTabs(_ closed: BrowserMobileClosedTabs) -> [String: String] {
        guard canRestoreArchivedTab, let profileDocument else { return [:] }
        let blank = closed.emptiedWindow
            ? tabs.first { $0.urlString == Self.blankURL.absoluteString && !$0.isPrivate }?.id
            : nil
        var restored = [String: String]()
        profileDocument.batch {
            for tab in closed.archived {
                guard let id = profileDocument.restoreArchivedMobileTab(archiveID: tab.archiveID) else { continue }
                restored[tab.id] = id
                if let pinIndex = tab.pinIndex {
                    profileDocument.tabPins.pin(id, isPrivate: false, at: pinIndex)
                }
            }
            if !restored.isEmpty, let blank { profileDocument.closeMobileTab(id: blank, archives: false) }
        }
        guard !restored.isEmpty else { return [:] }
        reconcileSwitcher()
        let open = Set(tabs.map(\.id))
        // The previous order, with the tabs opened since after it.
        func reordered(_ previous: [String], _ current: [String]) -> [String] {
            let kept = previous.map { restored[$0] ?? $0 }.filter(open.contains)
            return kept + current.filter { !kept.contains($0) && open.contains($0) }
        }
        switcherIDs = reordered(closed.order, switcherIDs)
        saveSwitcher()
        recentTabIDs = reordered(closed.recent, recentTabIDs)
        saveRecent()
        if let previous = closed.selectedTabID.map({ restored[$0] ?? $0 }), open.contains(previous) {
            selectTabInPlace(id: previous)
        } else {
            notify()
        }
        return restored
    }

    func goBack() {
        guard canEdit, let tab = selectedTab, tab.state.canGoBack else { return }
        engine.goBack(id: tab.runtimeID)
    }

    func goForward() {
        guard canEdit, let tab = selectedTab, tab.state.canGoForward else { return }
        engine.goForward(id: tab.runtimeID)
    }

    func reload() {
        guard canEdit, let tab = selectedTab else { return }
        engine.reload(id: tab.runtimeID)
    }

    func reloadOrStop() {
        guard canEdit, let tab = selectedTab else { return }
        if tab.state.isLoading {
            engine.stop(id: tab.runtimeID)
        } else {
            engine.reload(id: tab.runtimeID)
        }
    }

    func setSyncActive(_ active: Bool) {
        if !active {
            // A page's last changes go up before the app may be suspended.
            profileDocument?.flushMobileTabSync()
        }
        isSyncActive = active && !isClosed
        syncSession?.setSceneActive(isSyncActive, sceneID: sceneID)
    }

    /// Attachment outlives foreground activity. A background window still owns
    /// its selection; a retained but disconnected workspace does not.
    func setSceneAttached(_ attached: Bool) {
        let next = attached && !isClosed
        guard isSceneAttached != next else { return }
        if !next {
            setActivityActive(false)
        }
        isSceneAttached = next
        updateSelectionLease()
    }

    func setExpiryHydrationCheck(_ check: @escaping @MainActor () -> Bool) {
        expiryHydrationCheck = check
        updateSelectionLease()
    }

    func setActivityActive(_ active: Bool) {
        let next = active && isSceneAttached && !isClosed
        guard isActivityActive != next else { return }
        // Record both arrival and departure. A tab used for hours must not look
        // idle immediately after switching away or backgrounding its window.
        if isActivityActive {
            recordSelectionActivity()
        }
        isActivityActive = next
        if next {
            recordSelectionActivity()
        }
        updateSelectionLease()
    }

    func setJavaScriptDialogPresentationActive(_ active: Bool) {
        let next = active && !isClosed
        let changed = isJavaScriptDialogPresentationActive != next
        isJavaScriptDialogPresentationActive = next
        if !isJavaScriptDialogPresentationActive {
            cancelJavaScriptDialog()
            cancelHTTPAuthentication()
        }
        engine.setJavaScriptDialogPresentationActive(isJavaScriptDialogPresentationActive)
        if changed {
            notify()
        }
    }

    func resolveJavaScriptDialog(id: UUID, response: BrowserMobileJavaScriptDialogResponse) {
        guard let dialog = javaScriptDialog, dialog.id == id else { return }
        let mayRespond = canEdit && isJavaScriptDialogPresentationActive
            && selectedTab?.runtimeID == dialog.runtimeID
        javaScriptDialog = nil
        engine.resolveJavaScriptDialog(id: id, response: mayRespond ? response : .cancel)
        notify()
    }

    func resolveHTTPAuthentication(id: UUID, response: BrowserMobileHTTPAuthenticationResponse) {
        guard let request = httpAuthentication, request.id == id else { return }
        let mayRespond = canEdit && isJavaScriptDialogPresentationActive && javaScriptDialog == nil
            && selectedTab?.runtimeID == request.runtimeID
        httpAuthentication = nil
        engine.resolveHTTPAuthentication(id: id, response: mayRespond ? response : .cancel)
        notify()
    }

    func cancelHTTPAuthentication() {
        guard let request = httpAuthentication else { return }
        httpAuthentication = nil
        engine.resolveHTTPAuthentication(id: request.id, response: .cancel)
        notify()
    }

    @discardableResult func retryPersistence() async -> Bool {
        if !hasRestored {
            await restore()
            return isReady
        }
        if let profileDocument {
            let succeeded = profileDocument.retryPersistence()
            updateProfileError()
            notify()
            return succeeded
        }
        saveFailed = false
        sessionError = nil
        startSaveWorker()
        notify()
        return await flushPersistence()
    }

    @discardableResult func flushPersistence() async -> Bool {
        if let profileDocument {
            return !profileDocument.hasUncommittedWrites
        }
        startSaveWorker()
        while let worker = saveWorker {
            await worker.value
        }
        return hasRestored && pendingSave == nil && sessionError == nil
    }

    @discardableResult func shutdown() async -> Bool {
        if !isClosed {
            setSceneAttached(false)
            isClosed = true
            isReady = false
            setJavaScriptDialogPresentationActive(false)
            setSyncActive(false)
            engine.onEvent = nil
            engine.onPopupCreated = nil
            if let documentObserver {
                profileDocument?.removeObserver(documentObserver)
            }
            documentObserver = nil
            if let downloadsObserver {
                downloads?.removeObserver(downloadsObserver)
            }
            downloadsObserver = nil
            let privateIDs = Set(tabs.filter(\.isPrivate).map(\.id))
            tabPins.forget(privateIDs)
            privateIDs.forEach(thumbnails.remove)
            engine.shutdown()
            notify()
        }
        return await flushPersistence()
    }

    private func openReceived(_ url: URL) {
        openTab(received: url)
        if let tab = selectedTab, !tab.isPrivate, tab.urlString == url.absoluteString {
            engine.receivedFromApp(id: tab.runtimeID, url: url)
        }
    }

    private func openTab(received url: URL) {
        guard canEdit else {
            if !isReady, !isClosed { pendingOpenedLinks.append(url) }
            return
        }
        guard !privacy.isReadingAdultList else {
            pendingOpenedLinks.append(url)
            privacy.whenAdultListIsRead { [weak self] in self?.openPendingLinks() }
            return
        }
        openedLinkCount += 1
        navigationError = nil
        if let tab = selectedTab, !tab.isPrivate, tab.isBlank, tab.state.error == nil {
            guard let name = BrowserMobileOpenedFiles.name(of: url.absoluteString) else {
                submit(url.absoluteString)
                return
            }
            if let profileDocument {
                if profileDocument.updateMobileTab(id: tab.id, urlString: url.absoluteString) {
                    profileDocument.setMobileTabTitle(id: tab.id, title: name)
                } else {
                    navigationError = profileDocument.mobileTabError
                }
                notify()
                return
            }
        }
        insertNewTab(url: url)
        notify()
    }

    private func reconcileSwitcher() {
        guard isReady else { return }
        let input = tabs.map { tab in
            CoreSwitcherTab(
                id: tab.id,
                temporary: tab.placement == .temporary,
                unloaded: unloadedPersistentIDs.contains(tab.id),
                activity: 0,
            )
        }
        guard switcherInput != input else { return }
        let initial = switcherIDs.isEmpty
        switcherInput = input
        let restoreRecent = initial && movesRecent
        var candidates = input
        if restoreRecent, let profileDocument {
            let activity = Dictionary(
                profileDocument.mobileTabs.map { ($0.id, $0.record.lastActivityAt?.timeIntervalSince1970 ?? 0) },
                uniquingKeysWith: { first, _ in first },
            )
            for index in candidates.indices {
                candidates[index].activity = activity[candidates[index].id] ?? 0
            }
        }
        let order = coreMobileSwitcherOrder(tabs: candidates, recent: recentTabIDs)
        let listed = (restoreRecent ? order : order.sorted()).map { tabs[Int($0)].id }
        var remaining = Set(listed)
        let next = switcherIDs.filter { remaining.remove($0) != nil } + listed.filter { remaining.contains($0) }
        if next != switcherIDs {
            switcherIDs = next
            saveSwitcher()
        }
    }

    private func saveRecent() {
        let privateIDs = Set(tabs.filter(\.isPrivate).map(\.id))
        scenePreferences?.set(recentTabIDs.filter { !privateIDs.contains($0) }, forKey: selectionKey + ".recent")
    }

    private func saveSwitcher() {
        guard let scenePreferences else { return }
        let privateIDs = Set(tabs.filter(\.isPrivate).map(\.id))
        scenePreferences.set(switcherIDs.filter { !privateIDs.contains($0) }, forKey: selectionKey + ".switcher")
    }

    private func openPendingLinks() {
        let links = pendingOpenedLinks
        pendingOpenedLinks = []
        links.forEach(openReceived)
    }

    private func restoreProfile() async {
        guard let profileLoader else { return }
        isRestoring = true
        sessionError = nil
        notify()
        do {
            let document = try await profileLoader()
            guard !isClosed else { isRestoring = false
                return
            }
            profileDocument = document
            engine.setDownloads(document.downloads)
            downloadsObserver = document.downloads?.observe { [weak self] in self?.notify() }
            selectedSpaceID = scenePreferences?.string(forKey: selectionKey + ".space")
            switcherIDs = scenePreferences?.stringArray(forKey: selectionKey + ".switcher") ?? []
            recentTabIDs = scenePreferences?.stringArray(forKey: selectionKey + ".recent") ?? []
            selectedTabID = scenePreferences?.string(forKey: selectionKey + ".tab")
            if selectedSpaceID == nil {
                let filename = Data(sceneID.utf8).base64EncodedString().replacingOccurrences(of: "/", with: "_") + ".json"
                let importedID = BrowserMobileProfileRegistry.legacySpaceID(filename: filename)
                if document.snapshot.spaces?.contains(where: { $0.id == importedID }) == true {
                    selectedSpaceID = importedID
                }
            }
            if selectedTabID.map({ document.mobileTab(id: $0) == nil }) ?? true {
                selectedTabID = recentTabIDs.first { document.mobileTab(id: $0) != nil } ?? document.mobileTabs.last?.id
            }
            // Pictures of tabs that closed while the app could not delete them.
            thumbnails.removeSaved(except: Set(document.mobileTabs.map(\.id)))
            hasRestored = true
            isRestoring = false
            isReady = true
            documentObserver = document.observe { [weak self] snapshot in self?.applyProfile(snapshot) }
            ensureMobileTab()
            reconcileSwitcher()
            recordSelectionActivity()
            syncSession?.setSceneActive(isSyncActive, sceneID: sceneID)
            openPendingLinks()
        } catch {
            isRestoring = false
            guard !isClosed else { return }
            isReady = false
            sessionError = error.localizedDescription
            notify()
        }
    }

    /// Mirrors the document's mobile tabs; the Space snapshot only feeds the
    /// Spaces picker.
    private func applyProfile(_: BrowserTabSessionSnapshot) {
        guard !isClosed, let profileDocument else { return }
        applyingDocument = true
        defer { applyingDocument = false }
        let previous = Dictionary(uniqueKeysWithValues: tabs.map { ($0.id, $0) })
        let privateTabs = tabs.filter(\.isPrivate)
        let oldSelectionIndex = visibleTabs.firstIndex { $0.id == selectedTabID } ?? 0
        tabs = profileDocument.mobileTabs.map { entry in
            let id = entry.id
            let record = entry.record
            var tab = previous[id] ?? BrowserMobileTab(
                id: id, runtimeID: adoptedPopupRuntimeID ?? UUID().uuidString,
                urlString: record.urlString, title: record.title ?? "",
                state: adoptedPopupState ?? BrowserMobilePageState(url: URL(string: record.urlString)),
            )
            if previous[id] == nil, adoptedPopupRuntimeID != nil {
                registeredRuntimeIDs.insert(tab.runtimeID)
            }
            if tab.urlString != record.urlString {
                tab.title = ""
            }
            tab.urlString = record.urlString
            if tab.title.isEmpty, let title = record.title {
                // The title another device read, until this page reports its own.
                tab.title = title
            }
            if BrowserMobileSession.tabURL(record.urlString) == nil {
                tab.state = BrowserMobilePageState(
                    url: URL(string: record.urlString),
                    error: "This address is unavailable on this device.",
                )
            }
            return tab
        }
        // Private tabs are not in the document; they stay as they are.
        tabs += privateTabs
        let surviving = Set(tabs.map(\.id))
        unloadedPersistentIDs.formIntersection(surviving)
        for tab in previous.values where !surviving.contains(tab.id) {
            if registeredRuntimeIDs.remove(tab.runtimeID) != nil {
                engine.closeTab(id: tab.runtimeID)
            }
        }
        if !spaces.contains(where: { $0.id == selectedSpaceID }) {
            selectedSpaceID = spaces.first?.id
        }
        if !visibleTabs.contains(where: { $0.id == selectedTabID }) {
            let visible = visibleTabs.filter { !unloadedPersistentIDs.contains($0.id) }
            let recent = recentTabIDs.first { id in visible.contains { $0.id == id } }
            selectedTabID = recent ?? (visible.isEmpty ? nil : visible[min(oldSelectionIndex, visible.count - 1)].id)
        }
        cancelJavaScriptDialogIfSelectionChanged()
        // Register all logical identities before WebKit can call back synchronously.
        for tab in tabs {
            guard !unloadedPersistentIDs.contains(tab.id) else { continue }
            guard let url = BrowserMobileSession.pageURL(tab.urlString) else {
                if registeredRuntimeIDs.remove(tab.runtimeID) != nil {
                    engine.closeTab(id: tab.runtimeID)
                    if let index = tabs.firstIndex(where: { $0.id == tab.id }) {
                        // An engine ID cannot be reused after close.
                        let old = tabs[index]
                        tabs[index] = BrowserMobileTab(
                            id: old.id,
                            runtimeID: UUID().uuidString,
                            urlString: old.urlString,
                            title: old.title,
                            state: old.state,
                            spaceID: old.spaceID,
                            placement: old.placement,
                            pinnedFolderID: old.pinnedFolderID,
                            userTitleOverride: old.userTitleOverride,
                        )
                    }
                }
                continue
            }
            if registeredRuntimeIDs.insert(tab.runtimeID).inserted {
                engine.createTab(id: tab.runtimeID, url: url)
            } else if previous[tab.id]?.urlString != tab.urlString, previous[tab.id] != nil {
                engine.navigate(id: tab.runtimeID, url: url)
            }
        }
        updateProfileError()
        saveSceneSelection()
        selectCurrentRuntime()
        if tabs.isEmpty {
            // A window always holds a tab, also after other devices closed them all.
            DispatchQueue.main.async { [weak self] in self?.ensureMobileTab() }
        }
        notify()
    }

    /// Opens a blank tab when the window has none. It stays on this device
    /// until it opens a page.
    private func ensureMobileTab() {
        guard profileDocument != nil, tabs.isEmpty, canEdit else { return }
        insertNewTab(url: Self.blankURL)
        notify()
    }

    private func saveSceneSelection() {
        scenePreferences?.set(selectedSpaceID, forKey: selectionKey + ".space")
        if selectedTab?.isPrivate != true {
            scenePreferences?.set(selectedTabID, forKey: selectionKey + ".tab")
        }
        updateSelectionLease()
    }

    private func updateSelectionLease() {
        guard let profileDocument else { return }
        if isSceneAttached {
            profileDocument.updateSelectionLease(owner: selectionLeaseOwner, selectedTabID: selectedTabID)
            profileDocument.updateExpiryLease(
                owner: selectionLeaseOwner, isActive: isActivityActive, isHydrated: isReady && !isRestoring,
                hydrationCheck: { [weak self] in
                    guard let self, isReady, !isRestoring, !isClosed else { return false }
                    return expiryHydrationCheck?() ?? true
                },
            )
        } else {
            profileDocument.removeSelectionLease(owner: selectionLeaseOwner)
        }
    }

    private func recordSelectionActivity(previousID: String? = nil) {
        guard isActivityActive, isReady, !isClosed, !isRestoring else { return }
        profileDocument?.recordActivity(tabIDs: Set([previousID, selectedTabID].compactMap(\.self)))
    }

    private func selectCurrentRuntime() {
        if profileDocument != nil, let tab = selectedTab,
           !unloadedPersistentIDs.contains(tab.id), !registeredRuntimeIDs.contains(tab.runtimeID),
           let url = BrowserMobileSession.pageURL(tab.urlString)
        {
            registeredRuntimeIDs.insert(tab.runtimeID)
            engine.createTab(id: tab.runtimeID, url: url)
        }
        let id = selectedTab?.chatID == nil ? selectedTab?.runtimeID : nil
        engine.selectTab(id: profileDocument == nil || id.map(registeredRuntimeIDs.contains) == true ? id : nil)
    }

    private func updateProfileError() {
        guard let failure = profileDocument?.persistenceFailure else { sessionError = nil
            return
        }
        sessionError = failure.isRetryable
            ? "Changes could not be saved. Retry before closing the browser."
            : "Changes could not be saved. Keep this window open to preserve your unsaved work."
    }

    private func insertNewTab(url: URL) {
        let isChat = BrowserMobileChatThread.id(in: url.absoluteString) != nil
        let title = isChat
            ? BrowserMobileAISearch.openArcChat.title
            : BrowserMobileOpenedFiles.name(of: url.absoluteString)
        if !isChat, privacy.shouldOpenPrivately(url) {
            insertPrivateTab(url: url, selects: true)
            return
        }
        if let profileDocument {
            guard let id = profileDocument.createMobileTab(urlString: url.absoluteString, title: title) else {
                navigationError = profileDocument.mobileTabError
                return
            }
            selectTab(id: id)
            return
        }
        let tab = BrowserMobileTab(
            id: UUID().uuidString,
            runtimeID: UUID().uuidString,
            urlString: url.absoluteString,
            title: title ?? "",
            state: BrowserMobilePageState(url: url),
        )
        tabs.append(tab)
        selectedTabID = tab.id
        cancelJavaScriptDialogIfSelectionChanged()
        enqueueCurrentSession()
        guard !isChat else {
            selectCurrentRuntime()
            return
        }
        engine.createTab(id: tab.runtimeID, url: url)
        if tabs.contains(where: { $0.id == tab.id }) {
            engine.selectTab(id: tab.runtimeID)
        }
    }

    private func insertPrivateTab(url: URL, selects: Bool) {
        let runtimeID = UUID().uuidString
        appendPrivateTab(runtimeID: runtimeID, state: BrowserMobilePageState(url: url), selects: selects)
        engine.createPrivateTab(id: runtimeID, url: url)
        if selects, selectedTab?.runtimeID == runtimeID {
            engine.selectTab(id: runtimeID)
        }
    }

    /// Adds a private tab to this window only; the profile document and the
    /// saved session never hear of it.
    private func appendPrivateTab(runtimeID: String, state: BrowserMobilePageState, selects: Bool) {
        let tab = BrowserMobileTab(
            id: UUID().uuidString,
            runtimeID: runtimeID,
            urlString: (state.url ?? Self.blankURL).absoluteString,
            title: BrowserMobileOpenedFiles.name(of: state.url?.absoluteString) ?? "",
            state: state,
            isPrivate: true,
        )
        tabs.append(tab)
        registeredRuntimeIDs.insert(runtimeID)
        guard selects else { return }
        let previousID = selectedTabID
        selectedTabID = tab.id
        cancelJavaScriptDialogIfSelectionChanged()
        recordSelectionActivity(previousID: previousID)
    }

    private func removePrivateTab(_ tab: BrowserMobileTab) {
        guard let index = tabs.firstIndex(where: { $0.id == tab.id }) else { return }
        tabs.remove(at: index)
        tabPins.forget([tab.id])
        if tab.fileName != nil, !tabs.contains(where: { $0.urlString == tab.urlString }) {
            BrowserMobileOpenedFiles.remove(tab.urlString)
        }
        registeredRuntimeIDs.remove(tab.runtimeID)
        recentTabIDs.removeAll { $0 == tab.id }
        if selectedTabID == tab.id {
            let candidates = profileDocument == nil
                ? tabs
                : visibleTabs.filter { !unloadedPersistentIDs.contains($0.id) }
            let recent = recentTabIDs.first { id in candidates.contains { $0.id == id } }
            selectedTabID = recent ?? candidates.last?.id
        }
        cancelJavaScriptDialogIfSelectionChanged()
        if profileDocument == nil, tabs.isEmpty, canEdit {
            insertNewTab(url: Self.blankURL)
        } else {
            enqueueCurrentSession()
            selectCurrentRuntime()
        }
        notify()
    }

    /// The tab a page just opened in front remembers the one on screen before it.
    private func rememberOpener(_ openerID: String?) {
        guard selectedTabID != openerID, let index = tabs.firstIndex(where: { $0.id == selectedTabID }) else { return }
        tabs[index].openerID = openerID
    }

    private func adoptPopup(runtimeID: String, url: URL?) {
        guard !tabs.contains(where: { $0.runtimeID == runtimeID }) else { return }
        guard canEdit else { engine.closeTab(id: runtimeID)
            return
        }
        // An empty window may come with a fragment (about:blank#name).
        let isBlank = url?.absoluteString.lowercased().hasPrefix("about:blank#") ?? true
        guard let url = isBlank ? Self.blankURL : url.flatMap({ BrowserMobileSession.allowedURL($0.absoluteString) })
        else {
            navigationError = "This popup address cannot be opened in this browser."
            engine.closeTab(id: runtimeID)
            notify()
            return
        }
        onPageOpensTab?()
        let openerID = selectedTabID
        defer { rememberOpener(openerID) }
        // The page that opened the popup can write into it until its own page
        // arrives, so the tab neither shows nor saves the address before that.
        let state = BrowserMobilePageState(url: Self.blankURL, isOpeningPopup: url != Self.blankURL)
        if engine.isPrivateTab(id: runtimeID) {
            appendPrivateTab(runtimeID: runtimeID, state: state, selects: true)
            engine.selectTab(id: runtimeID)
            notify()
            return
        }
        if let profileDocument {
            adoptedPopupRuntimeID = runtimeID
            adoptedPopupState = state
            defer {
                adoptedPopupRuntimeID = nil
                adoptedPopupState = nil
            }
            if let id = profileDocument.createMobileTab(urlString: Self.blankURL.absoluteString) {
                selectTab(id: id)
            } else {
                engine.closeTab(id: runtimeID)
            }
            return
        }
        let tab = BrowserMobileTab(
            id: UUID().uuidString,
            runtimeID: runtimeID,
            urlString: Self.blankURL.absoluteString,
            title: "",
            state: state,
        )
        tabs.append(tab)
        selectedTabID = tab.id
        cancelJavaScriptDialogIfSelectionChanged()
        navigationError = nil
        enqueueCurrentSession()
        engine.selectTab(id: runtimeID)
        notify()
    }

    private func receive(_ event: BrowserMobileEngineEvent) {
        guard !isClosed else { return }
        switch event {
        case .state(let runtimeID, let state):
            guard let index = tabs.firstIndex(where: { $0.runtimeID == runtimeID }) else { return }
            let previousURL = tabs[index].urlString
            let previousTitle = tabs[index].title
            tabs[index].state = state
            if let url = state.url, BrowserMobileSession.pageURL(url.absoluteString) != nil {
                if previousURL != url.absoluteString {
                    tabs[index].title = BrowserMobileOpenedFiles.name(of: url.absoluteString) ?? ""
                }
                tabs[index].urlString = url.absoluteString
            }
            if !state.title.isEmpty {
                tabs[index].title = state.title
            }
            if !tabs[index].isPrivate, previousURL != tabs[index].urlString || previousTitle != tabs[index].title {
                if let profileDocument {
                    if !applyingDocument, previousURL != tabs[index].urlString {
                        profileDocument.updateMobileTab(id: tabs[index].id, urlString: tabs[index].urlString)
                    }
                    if !applyingDocument, previousTitle != tabs[index].title, !tabs[index].title.isEmpty {
                        profileDocument.setMobileTabTitle(id: tabs[index].id, title: tabs[index].title)
                        // Space tabs never load here, so the open page names the ones at its address.
                        let address = tabs[index].urlString
                        for record in profileDocument.snapshot.tabs where record.urlString == address {
                            if let id = record.id {
                                profileDocument.setPageTitle(tabID: id, title: tabs[index].title)
                            }
                        }
                    }
                } else {
                    enqueueCurrentSession()
                }
            }
            notify()
        case .closed(let runtimeID):
            if let tab = tabs.first(where: { $0.runtimeID == runtimeID && $0.isPrivate }) {
                removePrivateTab(tab)
            } else if let profileDocument {
                guard registeredRuntimeIDs.remove(runtimeID) != nil,
                      let tab = tabs.first(where: { $0.runtimeID == runtimeID }) else { return }
                // A page that closes itself goes without an Archive entry.
                profileDocument.closeMobileTab(id: tab.id, archives: false)
            } else {
                removeTab(runtimeID: runtimeID)
            }
        case .javaScriptDialogRequested(let dialog):
            guard canEdit, isJavaScriptDialogPresentationActive, httpAuthentication == nil,
                  selectedTab?.runtimeID == dialog.runtimeID
            else {
                engine.resolveJavaScriptDialog(id: dialog.id, response: .cancel)
                return
            }
            if let current = javaScriptDialog {
                if current.id != dialog.id {
                    engine.resolveJavaScriptDialog(id: dialog.id, response: .cancel)
                }
                return
            }
            javaScriptDialog = dialog
            notify()
        case .openInNewTab(let url, let inBackground):
            openLinkInNewTab(url, inBackground: inBackground)
        case .linkWillOpenInNewTab(let url):
            if canEdit, BrowserMobileSession.allowedURL(url.absoluteString) != nil { onPageOpensTab?() }
        case .pinchTaken(let runtimeID):
            if selectedTab?.runtimeID == runtimeID { onPinchTaken?() }
        case .extensionSettingsRequested(let id):
            if canEdit { onExtensionSettings?(id) }
        case .activateRequested(let runtimeID):
            guard let tab = tabs.first(where: { $0.runtimeID == runtimeID }) else { return }
            selectTab(id: tab.id)
        case .javaScriptDialogFinished(let id):
            guard javaScriptDialog?.id == id else { return }
            javaScriptDialog = nil
            notify()
        case .httpAuthenticationRequested(let request):
            guard canEdit, isJavaScriptDialogPresentationActive, javaScriptDialog == nil,
                  selectedTab?.runtimeID == request.runtimeID
            else {
                engine.resolveHTTPAuthentication(id: request.id, response: .cancel)
                return
            }
            if let current = httpAuthentication {
                if current.id != request.id {
                    engine.resolveHTTPAuthentication(id: request.id, response: .cancel)
                }
                return
            }
            engine.dismissFindInPage()
            httpAuthentication = request
            notify()
        case .httpAuthenticationFinished(let id):
            guard httpAuthentication?.id == id else { return }
            httpAuthentication = nil
            notify()
        }
    }

    private func removeTab(runtimeID: String) {
        guard let index = tabs.firstIndex(where: { $0.runtimeID == runtimeID }) else { return }
        let removed = tabs.remove(at: index)
        tabPins.forget([removed.id])
        if selectedTabID == removed.id {
            selectedTabID = tabs.isEmpty ? nil : tabs[min(index, tabs.count - 1)].id
        }
        cancelJavaScriptDialogIfSelectionChanged()
        if tabs.isEmpty, canEdit {
            insertNewTab(url: Self.blankURL)
        } else {
            enqueueCurrentSession()
            selectCurrentRuntime()
        }
        notify()
    }

    private func cancelJavaScriptDialogIfSelectionChanged() {
        if let dialog = javaScriptDialog, dialog.runtimeID != selectedTab?.runtimeID {
            cancelJavaScriptDialog()
        }
        if let request = httpAuthentication, request.runtimeID != selectedTab?.runtimeID {
            cancelHTTPAuthentication()
        }
    }

    private func cancelJavaScriptDialog() {
        guard let dialog = javaScriptDialog else { return }
        javaScriptDialog = nil
        engine.resolveJavaScriptDialog(id: dialog.id, response: .cancel)
        notify()
    }

    private func snapshot() -> BrowserMobileSession {
        let saved = tabs.filter { !$0.isPrivate }
        let savedIDs = Set(saved.map(\.id))
        // While a private tab shows, the saved selection is the saved tab shown last.
        let selected = selectedTabID.flatMap { savedIDs.contains($0) ? $0 : nil }
            ?? recentTabIDs.first { savedIDs.contains($0) } ?? saved.last?.id
        return BrowserMobileSession(
            tabs: saved.map { .init(id: $0.id, urlString: $0.urlString, title: $0.title) },
            selectedTabID: selected,
        )
    }

    private func enqueueCurrentSession() {
        guard hasRestored, !isRestoring else { return }
        if let profileDocument {
            saveSceneSelection()
            if !applyingDocument, let tab = selectedTab, !tab.isPrivate {
                profileDocument.updateMobileTab(id: tab.id, urlString: tab.urlString)
            }
            return
        }
        let latest = snapshot()
        if latest == pendingSave || (pendingSave == nil && saveWorker == nil && latest == lastSaved) {
            return
        }
        pendingSave = latest
        startSaveWorker()
    }

    private func startSaveWorker() {
        guard hasRestored, !saveFailed, pendingSave != nil, saveWorker == nil else { return }
        // One retained worker and one replaceable pending snapshot bound memory
        // and prevent an older asynchronous save from finishing after a newer one.
        saveWorker = Task { await self.drainSaves() }
    }

    private func drainSaves() async {
        while let session = pendingSave {
            pendingSave = nil
            do {
                try await store?.save(session)
                lastSaved = session
                sessionError = nil
            } catch {
                if pendingSave == nil {
                    pendingSave = session
                }
                saveFailed = true
                sessionError = error.localizedDescription
                break
            }
        }
        saveWorker = nil
        notify()
    }

    private func notify() {
        removeClosedTabsPictures()
        onChange?()
    }

    /// Whichever way a tab left, its picture goes too.
    private func removeClosedTabsPictures() {
        let open = Set(tabs.map(\.id))
        knownTabIDs.subtracting(open).forEach(thumbnails.remove)
        knownTabIDs = open
    }
}

extension [BrowserPinnedTabFolderSessionSnapshot] {
    /// The names of the folders around this one and its own, "Work / Docs", for menus.
    func path(to folder: Element) -> String {
        var names = [folder.title]
        var parent = folder.parentFolderID
        var seen: Set<String> = [folder.id]
        while let id = parent, seen.insert(id).inserted, let ancestor = first(where: { $0.id == id }) {
            names.insert(ancestor.title, at: 0)
            parent = ancestor.parentFolderID
        }
        return names.joined(separator: " / ")
    }
}
