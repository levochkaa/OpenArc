// BrowserTabDriving.swift

import AppKit
import Foundation

// MARK: - BrowserTabCreationState

enum BrowserTabCreationState: Equatable {
    case creating
    case ready
    case failed
}

// MARK: - BrowserTabCloseOutcome

enum BrowserTabCloseOutcome: Equatable {
    case closed
    case cancelled
}

// MARK: - BrowserPeekOwner

struct BrowserPeekOwner {
    let tabID: String
    let profileCachePath: String?
}

// MARK: - BrowserClosedSmallWindow

struct BrowserClosedSmallWindow {
    let urlString: String
    let title: String
    let sourceSpaceID: String?
    let profileCachePath: String?
}

// MARK: - BrowserTabVisibleLayout

/// Several tabs shown at once in one window (Split View), in pane order.
struct BrowserTabVisibleLayout: Equatable {
    let tabIDs: [String]
    let orientation: BrowserTabSplitOrientation
    let fractions: [Double]?
    var developerTabIDs = Set<String>()
}

// MARK: - BrowserPageContextCommand

/// What a page's context menu asks the window to do, with a URL or text.
enum BrowserPageContextCommand: String {
    case openInSplitView
    case openInIncognito
    case openInNewWindow
    case translatePage
    case copyLinkToHighlight
    case highlightSelection
    case searchForSelection
    case savePage
    case viewSource
    case importPasswords
    /// The argument is the image's PNG, base64-encoded.
    case captureImage
}

// MARK: - BrowserPageTranslationStart

enum BrowserPageTranslationStart: Int {
    case unavailable
    case started
    case alreadyInLanguage
}

// MARK: - BrowserPageTranslationState

enum BrowserPageTranslationState: Int {
    case none
    case translating
    case translated
}

// MARK: - BrowserTabDriving

@MainActor protocol BrowserTabDriving: AnyObject {
    var onPageContextCommand: ((BrowserPageContextCommand, String) -> Void)? { get set }
    /// Where the next page keeps its data, nil for the window's own profile.
    var profileCachePathForNewTabs: String? { get set }
    /// The search engine a page's context menu names for a selection.
    var searchEngineName: (() -> String?)? { get set }
    var hostView: NSView { get }
    var onTabCreated: ((String, String, String, Bool) -> Void)? { get set }
    var onTabCreationStateChanged: ((String, BrowserTabCreationState) -> Void)? { get set }
    var onTabUpdated: ((String, String?, String?, String?) -> Void)? { get set }
    var onTabCloseRequestFinished: ((String, String, BrowserTabCloseOutcome) -> Void)? { get set }
    var onTabCloseConfirmationPresented: ((String) -> Void)? { get set }
    /// The tab to show at once when the shown tab's page closes, the one the model selects after; nil for none.
    var tabToShowAfterClosing: ((String) -> String?)? { get set }
    var onTabClosed: ((String) -> Void)? { get set }
    /// A tab that never showed a page only started a download, which has now ended.
    var onDownloadWithoutPage: ((String) -> Void)? { get set }
    var onStatusChanged: ((String, String) -> Void)? { get set }
    /// A key press goes to a tab's page before the menus (false), or comes back from it (true).
    var onPageKeyOffered: ((String, UInt16, NSEvent.ModifierFlags, Bool) -> Void)? { get set }
    var onNavigationStateChanged: ((String, Bool, Bool) -> Void)? { get set }
    var onLoadingStateChanged: ((String, Bool) -> Void)? { get set }
    /// A page's security level as its engine sees it (security_state::SecurityLevel numbers), -1 where it can't say.
    var onSecurityLevelChanged: ((String, String, Int) -> Void)? { get set }
    var onFindResultChanged: ((String, Int, Int, Bool) -> Void)? { get set }
    var onDownloadUpdated: ((BrowserDownloadUpdate) -> Void)? { get set }
    /// A visible split pane received focus, for example from a click.
    var onTabFocused: ((String) -> Void)? { get set }
    /// A tab's page asks to be shown: window.focus() from another page, a click on one of its notifications.
    var onTabActivationRequested: ((String) -> Void)? { get set }
    /// A divider drag or reset ended in the visible split: every pane's tab ID
    /// in pane order with its new size fraction.
    var onSplitResized: (([String], [Double]) -> Void)? { get set }
    /// Pane frames of the visible split in the host view, in pane order, after
    /// each layout that changes them; empty outside a split. Synchronous, so
    /// pane bars follow a live divider drag.
    var onSplitPaneLayout: (([String], [CGRect]) -> Void)? { get set }
    /// Asked before a link click in a tab's page leaves it, with the tab ID and
    /// target; true opens the link in Peek and keeps the tab on its page.
    var shouldPeekNavigation: ((String, String) -> Bool)? { get set }
    /// The Spaces a Peek card or small window can open in.
    var peekSpaces: (() -> [BrowserPeekSpace])? { get set }
    /// The profiles a small window's page can move to.
    var configureSmallWindow: ((BrowserPeekPanel) -> Void)? { get set }
    /// The data path of the profile a small window on the address opens in, when its site has one.
    var smallWindowProfileCachePath: ((String) -> String?)? { get set }
    /// A small window's page moved to the profile, by its folder: its site opens there from now on.
    var onSmallWindowMovedToProfile: ((String, String) -> Void)? { get set }
    /// The user closed a card belonging to this tab.
    var onPeekClosedByUser: ((String, BrowserPeekOwner) -> Void)? { get set }
    /// A closed small window and whether the user closed it, as opposed to the idle timer.
    var onLittleWindowClosed: ((BrowserClosedSmallWindow, Bool) -> Void)? { get set }
    /// Open in Split View from a Peek card, with its URL.
    var onOpenPeekInSplitView: ((String) -> Void)? { get set }
    /// Open In from a card or small window: the URL and the chosen Space.
    var onOpenPeekInSpace: ((String, String) -> Void)? { get set }
    /// A page asks for permissions; the answer goes to resolveSitePermissionRequest.
    var onSitePermissionRequested: ((BrowserSitePermissionRequest) -> Void)? { get set }
    /// The engine withdrew a request because its page navigated or closed.
    var onSitePermissionRequestDismissed: ((Int) -> Void)? { get set }
    /// A tab's renderer crashed or was killed, with Chromium's error code.
    var onRenderProcessTerminated: ((String, Int) -> Void)? { get set }
    /// A tab's pages started playing media or changed it; nil when they stop.
    var onMediaStateChanged: ((String, BrowserTabMediaState?) -> Void)? { get set }
    /// A tab's pages started or stopped using the camera, microphone or screen capture.
    var onCaptureChanged: ((String, Bool) -> Void)? { get set }
    /// A tab's page started, moved or stopped sharing a tab: the capturing tab, then this window's tab now shared (an
    /// empty string for another window's), or nil once it shares none.
    var onTabShareChanged: ((String, String?) -> Void)? { get set }
    /// The window's tabs in the sidebar's order, which the screen share picker lists.
    var tabOrderProvider: (() -> [String])? { get set }
    /// A tab's page entered or left fullscreen through the Fullscreen API.
    var onPageFullscreenChanged: ((String, Bool) -> Void)? { get set }
    /// A link in a tab's page opened a new tab: the new tab's ID, then the opener's.
    var onTabOpenedFromTab: ((String, String) -> Void)? { get set }
    /// Tabs with a Peek card, open or put away, and the address in each.
    var onPeekPagesChanged: (([String: String]) -> Void)? { get set }
    /// Tab, frame and the frame's address: the page has an address form.
    var onAddressFormFound: ((String, String, String) -> Void)? { get set }
    /// Tab, frame and the frame's address: the page has a card form.
    var onCardFormFound: ((String, String, String) -> Void)? { get set }
    /// Tab, the frame's address and the form's fields as JSON.
    var onAddressSubmitted: ((String, String, String) -> Void)? { get set }
    /// Tab, frame and the frame's address.
    var onPasswordFormFound: ((String, String, String) -> Void)? { get set }
    /// Tab, the frame's address, username and password.
    var onPasswordSubmitted: ((String, String, String, String) -> Void)? { get set }
    /// The prompt of a Peek card or small window was answered: true
    /// allows, false blocks, nil closes it without an answer.
    var onPeekSitePermissionAnswered: ((Int, Bool?) -> Void)? { get set }

    func createTab(withURLString urlString: String, makeActive: Bool) -> String
    /// True admits another attempt for a synchronously refused creation.
    /// Creation-state notifications use onTabCreationStateChanged; admission
    /// does not establish readiness or guarantee completion of an accepted attempt.
    func retryTabCreation(withID tabID: String, urlString: String) -> Bool
    func selectTab(withID tabID: String)
    /// Shows every tab of a Split View with the active tab focused. nil shows
    /// only the active tab. Tabs without an engine are skipped.
    func setVisibleTabLayout(_ layout: BrowserTabVisibleLayout?)
    func deselectActiveTab()
    /// Accepts the latest target for an existing tab, including a pending engine.
    /// Returns false for an empty target or an unknown/closing tab.
    @discardableResult func navigateTab(withID tabID: String, toURLString urlString: String) -> Bool
    func navigateActiveTab(toURLString urlString: String)
    func goBackActiveTab()
    /// The active tab's history, oldest first, and the current page's index.
    func navigationEntriesForActiveTab(completion: @escaping @MainActor ([BrowserNavigationEntry], Int) -> Void)
    func goToHistoryOffsetInActiveTab(_ offset: Int)
    func setMediaVolume(_ volume: Double, forTabWithID tabID: String)
    func fillPassword(username: String, password: String, frameID: String, origin: String, tabID: String)
    func fillAddress(json: String, frameID: String, origin: String, tabID: String)
    func evaluateJavaScript(
        _ code: String,
        inTabWithID tabID: String,
        completion: @escaping @MainActor (String?) -> Void,
    )
    func goForwardActiveTab()
    func reloadActiveTab()
    func reloadActiveTabIgnoringCache()
    func clearCacheAndReloadActiveTab()
    func clearCookiesAndReloadActiveTab()
    func stopLoadingActiveTab()
    func saveActiveTab(withSuggestedName suggestedName: String?)
    func captureFullPageActiveTabToPasteboard()
    func captureActiveTabPicture(completion: @escaping @MainActor (Data?) -> Void)
    /// Part of a tab's visible page as PNG data; nil without a page.
    func captureTabRegion(tabID: String, fraction: CGRect, completion: @escaping @MainActor (Data?) -> Void)
    /// A tab's whole page at most `maximumPixelWidth` pixels wide as PNG data; nil without a page.
    func captureTabPreview(tabID: String, maximumPixelWidth: CGFloat, completion: @escaping @MainActor (Data?) -> Void)
    func cancelDownload(id: String)
    /// A Cocoa action for the active page's own view; false without one.
    @discardableResult func sendActionToActivePage(_ action: Selector) -> Bool
    func focusActivePage()
    /// The outlined part of the page as fractions of its view, y downward.
    func captureActiveTabRegionToPasteboard(fraction: CGRect)
    func pasteAndMatchStyleActiveTab()
    func printActiveTab()
    /// The active page can show its engine's Cast dialog.
    func canCastActiveTab() -> Bool
    /// The engine's Cast dialog over the active page.
    func castActiveTab()
    /// Opens the page's Developer Tools in their own window.
    func showDevToolsForActiveTab()
    /// Developer Tools with the element picker on.
    func inspectElementsInActiveTab()
    /// Developer Tools on their Console panel.
    func showJavaScriptConsoleForActiveTab()
    func showNetworkInspectorForActiveTab()
    /// The page in a small window of its own.
    func showLittleWindow(withURLString urlString: String)
    func prepareLittleWindow(_ closed: BrowserClosedSmallWindow) -> ((Bool) -> Void)?
    /// A web sign-in in a small window, which its callback closes.
    func showSignInWindow(withURLString urlString: String)
    /// Peek card over the window.
    func restorePeek(withURLString urlString: String, owner: BrowserPeekOwner)
    /// An empty small window with its address field focused.
    func showNewLittleWindow()
    /// Closes the window's Peek cards and small windows with it.
    func closePeeks()
    /// Moves the page's playing video into Picture in Picture, or back.
    func setPictureInPicture(_ active: Bool, forTabWithID tabID: String)
    func canShareTab(withID tabID: String, unloadedURLString: String?) -> Bool
    /// Shares the tab `tabID` in place of the tab the page of `capturerTabID` shares now.
    @discardableResult func shareTab(withID tabID: String, insteadForTabWithID capturerTabID: String) -> Bool
    func togglePictureInPictureInActiveTab()
    /// The active page's certificate and its issuers, as DER; empty without one.
    func activeTabCertificateChain() -> [Data]
    func requestActiveTabWebAppManifest() async -> String?
    /// The text selected in the active page; empty or nil without a selection.
    func requestActiveTabSelectedText() async -> String?
    func setActiveTabZoomLevel(_ zoomLevel: Double)
    /// The page's current zoom level, or nil without an attached page.
    func zoomLevel(forTabWithID tabID: String) -> Double?
    /// Mute Tab. The engine keeps the state for a tab whose page attaches later.
    func setAudioMuted(_ muted: Bool, forTabWithID tabID: String)
    /// true allows, false blocks, nil dismisses the request without an answer.
    func resolveSitePermissionRequest(_ id: Int, allowed: Bool?)
    /// Plays, pauses or skips the media a tab is playing.
    func controlMedia(_ action: BrowserMediaAction, inTabWithID tabID: String)
    /// The waiting requests of Peek cards and small windows, in arrival
    /// order; each card shows its oldest.
    func showPeekSitePermissionRequests(_ requests: [BrowserSitePermissionRequest])
    func isPeekSessionOpen(_ sessionID: Int) -> Bool
    func rendererProcessIDsByTabID() -> [String: Int32]
    func executeDevTools(
        method: String,
        paramsJSON: String,
        tabID: String,
        completion: @escaping @MainActor (String?) -> Void,
    )
    func fillPasswordInMainFrame(username: String, password: String, origin: String, tabID: String) -> Bool
    /// Whether the engine has a separate cookie store for each imported profile.
    var supportsProfileCookieImport: Bool { get }
    /// Sets cookies in the profile kept at `profileCachePath`, or in the window's own when nil.
    @discardableResult func importCookies(_ cookies: [BrowserImportedCookie], profileCachePath: String?) -> Int
    /// Pages kept drawn below the shown one, for switches without a blank pane.
    func setWarmTabs(_ tabIDs: [String])
    /// Pages an agent drives, kept drawn below the shown one so its clicks and keys go through the engine's own
    /// input as a person's do.
    func setAgentTabs(_ tabIDs: [String])
    func translateTab(withID tabID: String, toLanguage language: String) -> BrowserPageTranslationStart
    func revertTranslation(ofTabWithID tabID: String)
    func translationState(ofTabWithID tabID: String) -> BrowserPageTranslationState
    /// Puts a prompt over a Peek's page. False when the Peek is gone.
    func hostPrompt(_ prompt: NSView, height: CGFloat, inPeekSession sessionID: Int) -> Bool
    /// Chromium's settings for a page that differ from the profile default.
    func siteSettings(forURLString urlString: String) -> [BrowserSiteSettingKind: BrowserSiteSettingValue]
    func setSiteSetting(_ kind: BrowserSiteSettingKind, value: BrowserSiteSettingValue, forURLString urlString: String)
    func findInActiveTab(text: String, forward: Bool, matchCase: Bool, findNext: Bool)
    func stopFindingInActiveTab(clearSelection: Bool)
    /// Admits a manual close. Completion carries the same nonce; only `.closed`
    /// means the engine has closed. Forced/structural closes supersede this request.
    @discardableResult func requestCloseTab(withID tabID: String, requestID: String) -> Bool
    func closeTab(withID tabID: String, forceClose: Bool)
    /// Asks the page in fullscreen, if any, to leave it.
    func exitPageFullscreen()
    /// Takes a ready page out of this window without closing it; nil when it cannot
    /// move now, such as while it loads its first page or shows a dialog.
    func detachPage(ofTabWithID tabID: String) -> BrowserTabPageHandoff?
    /// Shows a page another window detached and returns its tab ID here.
    func adoptPage(_ handoff: BrowserTabPageHandoff, makeActive: Bool) -> String?
    /// A picture of a page on its way to another window, as PNG.
    func capturePicture(of handoff: BrowserTabPageHandoff, completion: @escaping @MainActor (Data?) -> Void)
    func prepareForEngineShutdown()
    /// The engine that shows the active tab's page.
    var activeTabEngine: BrowserPageEngine { get }
    /// The active tab shows a website, which either engine can show.
    var activeTabCanSwitchEngine: Bool { get }
    /// Shows the active tab's page in `engine` and keeps that choice for its site.
    func openActiveTab(in engine: BrowserPageEngine)
}

extension BrowserTabDriving {
    var supportsProfileCookieImport: Bool { true }

    /// Part of a tab's visible page as PNG data; nil without a page.
    func captureTabRegion(tabID _: String, fraction _: CGRect, completion: @escaping @MainActor (Data?) -> Void) {
        completion(nil)
    }

    func captureTabPreview(
        tabID _: String,
        maximumPixelWidth _: CGFloat,
        completion: @escaping @MainActor (Data?) -> Void,
    ) {
        completion(nil)
    }

    var activeTabEngine: BrowserPageEngine { .chromium }
    var activeTabCanSwitchEngine: Bool { false }
    func openActiveTab(in _: BrowserPageEngine) {}
}

// MARK: - BrowserTabPageHandoff

/// A live page on its way from one window to another window of the same profile.
struct BrowserTabPageHandoff {
    /// The engine's page. Dropped without being adopted, the page closes.
    let page: AnyObject
    let canGoBack: Bool
    let canGoForward: Bool
    let isLoading: Bool
    /// The data store the page was created with, nil for the profile's own.
    var profileCachePath: String?
    /// The tab's title and address in the window it leaves, for a window that has no row
    /// for it yet.
    var title = ""
    var urlString = ""
}

// MARK: - BrowserNavigationEntry

/// One page of a tab's history, as far from the current page as `offset`.
struct BrowserNavigationEntry: Equatable {
    let urlString: String
    let title: String
    var offset = 0

    var displayTitle: String { title.isEmpty ? urlString : title }

    var faviconURL: URL? {
        guard let url = URL(string: urlString), let scheme = url.scheme, let host = url.host else { return nil }
        return URL(string: "\(scheme)://\(host)/favicon.ico")
    }

    /// The pages one button leads to, nearest first.
    static func list(_ entries: [Self], currentIndex: Int, goingBack: Bool) -> [Self] {
        let indices = goingBack
            ? Array((0..<min(currentIndex, entries.count)).reversed())
            : Array(min(currentIndex + 1, entries.count)..<entries.count)
        return indices.map { index in
            var entry = entries[index]
            entry.offset = index - currentIndex
            return entry
        }
    }
}
