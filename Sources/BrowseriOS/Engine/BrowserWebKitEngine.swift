// BrowserWebKitEngine.swift

import Combine
import Foundation
import UIKit
import WebKit

// MARK: - BrowserWebKitEngine

/// Each scene owns its engine and views; persistent tab IDs belong to the model.
@MainActor final class BrowserWebKitEngine: NSObject, BrowserMobileEngine {
    // MARK: Private

    private enum RetryLoad {
        case url(URL)
        case html(String, URL?)
    }

    private struct PendingDialog {
        let request: BrowserMobileJavaScriptDialog
        let generation: Int
        let completion: @MainActor (BrowserMobileJavaScriptDialogResponse) -> Void
    }

    /// The address an app question opens, and the last one the page asked
    /// for while it waited: a page tries its app, then its App Store page.
    private final class OtherAppRequest {
        let url: URL
        var fallback: URL?

        init(url: URL) {
            self.url = url
        }
    }

    private struct PendingAuthentication {
        let request: BrowserMobileHTTPAuthentication
        let generation: Int
        let webViewID: ObjectIdentifier
        let completion: @MainActor (URLSession.AuthChallengeDisposition, URLCredential?) -> Void
    }

    private final class DownloadHandoff {
        // MARK: Internal

        let runtimeID: String
        let generation: Int
        weak var coordinator: BrowserMobileDownloads?
        let sourceURL: URL?

        init(record: Record, coordinator: BrowserMobileDownloads, sourceURL: URL?) {
            self.runtimeID = record.id
            self.generation = record.generation
            self.coordinator = coordinator
            self.sourceURL = sourceURL
        }
    }

    /// The page behind a link, loading while the link's menu is open.
    private final class LinkPreviewController: UIViewController {
        /// Inside a plain root view, so a new tab can take the loaded page
        /// out of the menu without leaving the menu viewless.
        private(set) lazy var webView: WKWebView = {
            // The tab's site version, so the page a new tab takes over is the one it would load.
            configuration.defaultWebpagePreferences.preferredContentMode = prefersDesktop ? .desktop : .mobile
            let webView = BrowserPageWebView(frame: .zero, configuration: configuration)
            webView.customUserAgent = prefersDesktop ? BrowserWebKitEngine.desktopUserAgent : nil
            webView.allowsLinkPreview = false
            webView.load(URLRequest(url: url))
            return webView
        }()

        private let url: URL
        private let configuration: WKWebViewConfiguration
        private let prefersDesktop: Bool

        init(url: URL, configuration: WKWebViewConfiguration, prefersDesktop: Bool) {
            self.url = url
            self.configuration = configuration
            self.prefersDesktop = prefersDesktop
            super.init(nibName: nil, bundle: nil)
        }

        @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) is not supported") }

        override func loadView() {
            let root = UIView()
            webView.frame = root.bounds
            webView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
            root.addSubview(webView)
            view = root
        }
    }

    /// Tells the engine when it lays the page out at a new size.
    private final class HostView: UIView {
        var onLayout: (() -> Void)?

        override func layoutSubviews() {
            super.layoutSubviews()
            onLayout?()
        }
    }

    /// Hands the page tools' messages to the engine without WebKit retaining it.
    private final class PageToolsMessageProxy: NSObject, WKScriptMessageHandler {
        weak var engine: BrowserWebKitEngine?

        init(engine: BrowserWebKitEngine) { self.engine = engine }

        func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) {
            engine?.receivePageToolsMessage(message)
        }
    }

    /// Hands Adaptive Dark Mode's messages to the engine without WebKit retaining it.
    private final class AdaptiveDarkModeMessageProxy: NSObject, WKScriptMessageHandler {
        weak var engine: BrowserWebKitEngine?

        init(engine: BrowserWebKitEngine) { self.engine = engine }

        func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) {
            engine?.receiveAdaptiveDarkModeMessage(message)
        }
    }

    private final class Record {
        // MARK: Internal

        let id: String
        /// The page keeps its website data in the engine's private store.
        let isPrivate: Bool
        /// Another page opened it and may still write into its first, empty document.
        var isPopup = false
        var webView: WKWebView?
        var state: BrowserMobilePageState
        var lastEmitted: BrowserMobilePageState?
        var observations = [NSKeyValueObservation]()
        var pullToRefresh: BrowserPullToRefresh?
        var retryLoad: RetryLoad
        var committedState: BrowserMobilePageState?
        var committedRetryLoad: RetryLoad?
        var isRestoringDownloadedDocument = false
        var generation = 0
        var currentNavigation: WKNavigation?
        /// The address of the document the page last committed.
        var committedURL: URL?
        /// The page's frames whose Adaptive Dark Mode started, so a change reaches each of them.
        var adaptiveDarkModeFrames = [WKFrameInfo]()
        /// Adaptive Dark Mode has yet to say that the document shows in its final colors: the ones it has now are
        /// the site's light ones, which nobody sees.
        var awaitsDarkColors = false
        // Weak keys retain generation information while WebKit can deliver that
        // navigation, without an ever-growing set of canceled navigation IDs.
        let navigationGenerations = NSMapTable<WKNavigation, NSNumber>.weakToStrongObjects()
        var allowsPageMetadata = false
        /// The site version picked from the page menu; `nil` keeps the
        /// window's default, see `defaultsToDesktopSite(idiom:traits:)`.
        var prefersDesktop: Bool?
        var textZoom: CGFloat = 1
        /// What the page last said about the fingers on it, see `takesPinch(id:)`.
        var takesPinch = false
        /// A frame ends the page where the bar begins.
        var endsInFrame = false
        var hasAppliedTextZoom = false
        var hasStartedCurrentNavigation = false
        var hasCommittedDialogDocument = false
        var isReplacingDialogDocument = false
        /// The bar's insets did not fit the page when they came, so it takes
        /// them once it has a size.
        var needsViewportInsets = false
        /// iOS ended the page's process while it was out of sight; it loads
        /// again the next time it shows, keeping its title and picture meanwhile.
        var needsReloadAfterTermination = false
        /// When the page last reloaded by itself after its process ended.
        var lastTerminationReload: DispatchTime?
        // Keep the accepted document URL independently of WKWebView.url and
        // WKFrameInfo, which can already report a fragment target before policy.
        var dialogDocumentURL: URL?
        /// What led the page to where it is going.
        var links = BrowserMobileLinkChain()
        /// The page whose link opened this one.
        var openerURL: URL?
        /// A link on its way to its app.
        var openingOtherApp: OtherAppRequest?

        init(id: String, url: URL?, isPrivate: Bool = false) {
            self.id = id
            self.isPrivate = isPrivate
            self.state = BrowserMobilePageState(url: url)
            self.retryLoad = .url(url ?? URL(string: "about:blank")!)
        }
    }

    // MARK: Internal

    /// Reader Mode and translation run here, out of the page's sight.
    /// WebKit's `_WKNavigationActionPolicyAllowWithoutTryingAppLink`: loads
    /// in the tab without first offering the URL to an app that claims it.
    static let allowWithoutTryingAppLink = WKNavigationActionPolicy(
        rawValue: WKNavigationActionPolicy.allow.rawValue + 2,
    ) ?? .allow
    /// `WebKitErrorFrameLoadInterruptedByPolicyChange`: a policy check
    /// canceled the load.
    static let frameLoadInterruptedByPolicyChange = 102
    static let pageToolsWorld = WKContentWorld.world(name: "OpenArcPageTools")
    static let pageToolsMessageName = "openArcPageTools"
    /// Adaptive Dark Mode's world: the page sees its styles, not its globals.
    static let adaptiveDarkModeWorld = WKContentWorld.world(name: "OpenArcAdaptiveDarkMode")
    /// Each frame's Adaptive Dark Mode posts "ready" as it starts, "shown" once the page shows in its final colors
    /// and "settled" once a change reached the page.
    static let adaptiveDarkModeMessageName = "openArcAdaptiveDarkMode"
    /// What the script shows in place of a light page until its dark colors are ready.
    static let darkCanvas = UIColor(white: 30 / 255, alpha: 1)

    /// `OpenArcAdaptiveDarkMode.js`, the Mac's WebKit and Ladybird script, read once from the app.
    static let adaptiveDarkModeSource: String = {
        let bundle = Bundle(for: BrowserWebKitEngine.self)
        return bundle.url(forResource: "OpenArcAdaptiveDarkMode", withExtension: "js")
            .flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""
    }()

    /// Readability and the page tools, read once from the app.
    static let pageToolsSource: String = {
        let bundle = Bundle(for: BrowserWebKitEngine.self)
        let parts = ["Readability", "Readability-readerable", "BrowserMobilePageTools"].compactMap { name in
            bundle.url(forResource: name, withExtension: "js").flatMap { try? String(contentsOf: $0, encoding: .utf8) }
        }
        return parts.count == 3 ? parts.joined(separator: "\n;\n") : ""
    }()

    /// Tells whether the page takes a pinch itself.
    static let pinchSource = Bundle(for: BrowserWebKitEngine.self)
        .url(forResource: "BrowserMobilePinch", withExtension: "js")
        .flatMap { try? String(contentsOf: $0, encoding: .utf8) } ?? ""

    private static let blankURL = URL(string: "about:blank")!
    private static let historyCleared = Notification.Name("BrowserWebKitEngine.historyCleared")

    /// When to look at a frame, which draws without a word: enough for one that loads after its page.
    private static let frameLooks: [TimeInterval] = [0.15, 0.6, 1.5, 3]

    let hostView: UIView = HostView(frame: .zero)
    /// A page in sight whose process ends again this soon after loading
    /// again by itself shows the error instead of looping.
    var terminationRetryInterval = BrowserDelay.seconds(15)
    var onPrivateNavigation: ((URL) -> Void)?
    /// Says which sites open in private tabs.
    var privacy = BrowserMobilePrivacy.shared
    var onPopupCreated: ((String, URL?) -> Void)?

    var onEvent: ((BrowserMobileEngineEvent) -> Void)? {
        didSet {
            if onEvent == nil {
                dismissFindInPage()
                cancelJavaScriptDialog()
                cancelHTTPAuthentication(abort: false)
            }
        }
    }

    /// Whether a link opens in the app that takes it; tests set both.
    var opensLinksInApps: () -> Bool = { BrowserMobileAppLinksSetting.opensInApps() }
    var openAddress: (URL, @escaping @MainActor @Sendable (Bool) -> Void) -> Void = { url, completion in
        UIApplication.shared.open(url, completionHandler: completion)
    }

    /// This engine as an extension window, while it runs extensions.
    private var windowAdapter: AnyObject?
    private var historyObservation: AnyCancellable?
    private let dataStore: WKWebsiteDataStore
    /// The in-memory store all private tabs share; it goes with the last of them.
    private var privateDataStore: WKWebsiteDataStore?
    private let openedFileLoader = BrowserMobileOpenedFileLoader()
    private var records = [String: Record]()
    private var lastFindText: String?
    private weak var lastFindWebView: WKWebView?
    /// The link preview's page while its menu opens the link in a new tab,
    /// for that tab to show at once instead of a blank page.
    private var linkPreviewHandoff: (url: URL, webView: WKWebView)?
    private var idsByWebView = [ObjectIdentifier: String]()
    private weak var mountedWebView: WKWebView?
    private var isShutDown = false
    private var selectedRuntimeID: String?

    private var isDialogPresentationActive = false
    private var pendingDialog: PendingDialog?
    private var pendingOtherApp: (id: UUID, request: OtherAppRequest)?
    private var isFinishingDialog = false
    private var pendingAuthentication: PendingAuthentication?
    private var isFinishingAuthentication = false
    private var downloads: BrowserMobileDownloads?
    private var obscuredInsets = UIEdgeInsets.zero
    private var viewportInsets = (minimum: UIEdgeInsets.zero, maximum: UIEdgeInsets.zero)
    private var allowsElementFullscreen = false
    private var sceneActivationObservation: NSObjectProtocol?
    private let actionDownloads = NSMapTable<WKNavigationAction, DownloadHandoff>.weakToStrongObjects()
    private let responseDownloads = NSMapTable<WKNavigationResponse, DownloadHandoff>.weakToStrongObjects()
    private var contentRulesObservation: AnyCancellable?
    private var darkModeObservation: NSObjectProtocol?
    private let enableExtensions: Bool
    /// Pages in the order they opened, the window's tab order for extensions.
    private var recordOrder = [String]()
    private var extensionTabsByID = [String: AnyObject]()
    private let storeButton = UIButton(configuration: .filled())
    private var storeButtonBottom: NSLayoutConstraint?
    private var storeItem: BrowserWebExtensionStoreItem?
    private var extensionsObservation: AnyCancellable?

    @available(iOS 18.4,*) private(set) var extensionWindow: BrowserWebKitExtensionWindow? {
        get { windowAdapter as? BrowserWebKitExtensionWindow }
        set { windowAdapter = newValue }
    }

    var isFindInPageVisible: Bool {
        guard #available(iOS 16,*) else { return false }
        return mountedWebView?.findInteraction?.isFindNavigatorVisible == true
    }

    // MARK: Extensions

    /// Whether the pages keep no website data, which limits them to the
    /// extensions allowed in private browsing.
    var isEphemeral: Bool { !dataStore.isPersistent }

    @available(iOS 18.4,*) var extensionTabs: [BrowserWebKitExtensionTab] {
        recordOrder.compactMap { extensionTabsByID[$0] as? BrowserWebKitExtensionTab }
    }

    @available(iOS 18.4,*) var selectedExtensionTab: BrowserWebKitExtensionTab? {
        selectedRuntimeID.flatMap { extensionTabsByID[$0] as? BrowserWebKitExtensionTab }
    }

    /// Whether Add to OpenArc stands over the selected page.
    var isOfferingExtension: Bool { !storeButton.isHidden }

    @available(iOS 18.4,*) private var extensions: BrowserMobileExtensions? { enableExtensions ? .shared : nil }

    /// `extensions` runs the app's extensions in this engine's pages; a
    /// private store runs only those allowed in private browsing.
    init(dataStore: WKWebsiteDataStore = .default(), enableExtensions: Bool = false) {
        self.dataStore = dataStore
        self.enableExtensions = enableExtensions
        super.init()
        self.historyObservation = NotificationCenter.default
            .publisher(for: Self.historyCleared, object: dataStore)
            .sink { [weak self] _ in self?.resetNavigationHistory() }
        (hostView as? HostView)?.onLayout = { [weak self] in self?.applyPendingViewportInsets() }
        if #available(iOS 18.4,*), let extensions {
            self.extensionWindow = BrowserWebKitExtensionWindow(engine: self)
            extensions.register(self)
            configureStoreButton()
            self.extensionsObservation = extensions.changes.sink { [weak self] in self?.updateStoreButton() }
        }
        // A page whose process ended in the background loads again as its window comes back.
        self.sceneActivationObservation = NotificationCenter.default.addObserver(
            forName: UIScene.didActivateNotification, object: nil, queue: .main,
        ) { [weak self] _ in
            MainActor.assumeIsolated {
                self?.reloadShownPageAfterTermination()
                BrowserSiteDarkMode.shared.appearanceChanged()
            }
        }
        // Adaptive Dark Mode, a site's exception or the appearance changed.
        self.darkModeObservation = NotificationCenter.default.addObserver(
            forName: BrowserSiteDarkMode.didChange, object: nil, queue: .main,
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.followAdaptiveDarkMode() }
        }
        // The blocker's lists for each tab's site; the next load picks them up.
        self.contentRulesObservation = BrowserWebKitContentRules.shared.changes.sink { [weak self] in
            guard let self else { return }
            let opensWindows = BrowserMobileContentBlocking.opensWindowsSomewhere()
            for record in records.values {
                guard let webView = record.webView else { continue }
                webView.configuration.preferences.javaScriptCanOpenWindowsAutomatically = opensWindows
                BrowserWebKitContentRules.shared.apply(
                    to: webView.configuration.userContentController, urlString: webView.url?.absoluteString,
                )
            }
        }
    }

    /// A link tap, or a navigation the page's script made while handling a
    /// tap. WebKit reports the second only through `_isUserInitiated`.
    static func isUserAction(_ action: WKNavigationAction) -> Bool {
        if action.navigationType == .linkActivated {
            return true
        }
        guard action.responds(to: NSSelectorFromString("_isUserInitiated")) else { return false }
        return action.value(forKey: "_isUserInitiated") as? Bool == true
    }

    /// The page is pulled down past its top, as for pull to refresh.
    static func isPulledPastTop(_ scrollView: UIScrollView) -> Bool {
        scrollView.contentOffset.y < -scrollView.adjustedContentInset.top - 0.5
    }

    /// WebKit's own test: insets with both a width and a height must leave
    /// the page some of each. The minimum insets never exceed the maximum.
    nonisolated static func viewportInsets(_ insets: UIEdgeInsets, fit size: CGSize) -> Bool {
        let width = insets.left + insets.right
        let height = insets.top + insets.bottom
        return width <= 0 || height <= 0 || (size.width > width && size.height > height)
    }

    static func clearHistory(in store: WKWebsiteDataStore) {
        NotificationCenter.default.post(name: historyCleared, object: store)
    }

    private static func authenticationOrigin(_ space: URLProtectionSpace) -> String? {
        let unsafeHostScalars = CharacterSet.whitespacesAndNewlines
            .union(.controlCharacters)
            .union(CharacterSet(charactersIn: "/\\?#@"))
        guard space.authenticationMethod == NSURLAuthenticationMethodHTTPBasic, !space.isProxy(),
              let scheme = space.protocol?.lowercased(), scheme == "http" || scheme == "https",
              !space.host.isEmpty, (0...65535).contains(space.port),
              !space.host.unicodeScalars.contains(where: unsafeHostScalars.contains)
        else { return nil }
        var components = URLComponents()
        components.scheme = scheme
        components.host = space.host
        if space.port > 0, !(scheme == "http" && space.port == 80), !(scheme == "https" && space.port == 443) {
            components.port = space.port
        }
        guard let url = components.url, url.host?.isEmpty == false else { return nil }
        return url.absoluteString
    }

    private static func dialogOrigin(_ frame: WKFrameInfo) -> String {
        let origin = frame.securityOrigin
        guard !origin.host.isEmpty, !origin.protocol.isEmpty else {
            return String(mobile: "Unknown origin")
        }
        var components = URLComponents()
        components.scheme = origin.protocol
        components.host = origin.host
        if origin.port > 0,
           !(origin.protocol == "https" && origin.port == 443),
           !(origin.protocol == "http" && origin.port == 80)
        {
            components.port = origin.port
        }
        return components.string ?? origin.host
    }

    private static func isFragmentNavigation(from previous: URL?, to next: URL?) -> Bool {
        guard let previous, let next, previous != next,
              var previousParts = URLComponents(url: previous, resolvingAgainstBaseURL: false),
              var nextParts = URLComponents(url: next, resolvingAgainstBaseURL: false)
        else { return false }
        previousParts.fragment = nil
        nextParts.fragment = nil
        return previousParts == nextParts
    }

    private static func isAllowed(_ url: URL) -> Bool {
        switch url.scheme?.lowercased() {
        case "http",
             "https": url.host?.isEmpty == false
        case "about": url.absoluteString.lowercased().split(separator: "#").first == "about:blank"
        case BrowserMobileOpenedFiles.scheme: BrowserMobileOpenedFiles.isAddress(url.absoluteString)
        default: false
        }
    }

    private static func isAllowed(_ action: WKNavigationAction) -> Bool {
        guard let url = action.request.url else { return false }
        if Self.isAllowed(url) {
            return true
        }
        // srcdoc is an embedded HTML document, not an address the browser can
        // open as a top-level page or external application.
        return action.targetFrame?.isMainFrame == false
            && url.absoluteString.lowercased().split(separator: "#").first == "about:srcdoc"
    }

    /// Opens the address, or the fallback when no app takes it.
    private static func open(_ url: URL, fallback: URL?) {
        UIApplication.shared.open(url) { opened in
            guard !opened, let fallback else { return }
            UIApplication.shared.open(fallback)
        }
    }

    private static func color(rgb value: Any?) -> UIColor? {
        guard let parts = value as? [NSNumber], parts.count == 3 else { return nil }
        return UIColor(
            red: CGFloat(parts[0].doubleValue) / 255, green: CGFloat(parts[1].doubleValue) / 255,
            blue: CGFloat(parts[2].doubleValue) / 255, alpha: 1,
        )
    }

    func setDownloads(_ downloads: BrowserMobileDownloads?) {
        self.downloads = isShutDown ? nil : downloads
    }

    func createTab(id: String, url: URL) {
        createTab(id: id, url: url, isPrivate: false)
    }

    func createPrivateTab(id: String, url: URL) {
        createTab(id: id, url: url, isPrivate: true)
    }

    func isPrivateTab(id: String) -> Bool { records[id]?.isPrivate == true }

    /// The store a new private page uses: the one the open private tabs
    /// share, or a fresh in-memory one.
    func currentPrivateDataStore() -> WKWebsiteDataStore {
        if let privateDataStore { return privateDataStore }
        let store = WKWebsiteDataStore.nonPersistent()
        privateDataStore = store
        return store
    }

    func selectTab(id: String?) {
        guard !isShutDown else { return }
        let record = id.flatMap { records[$0] }
        if selectedRuntimeID != record?.id {
            dismissFindInPage()
            let previousID = selectedRuntimeID
            selectedRuntimeID = record?.id
            cancelJavaScriptDialog()
            cancelHTTPAuthentication(abort: false)
            if #available(iOS 18.4,*), let extensions, let tab = selectedExtensionTab {
                let previous = previousID.flatMap { extensionTabsByID[$0] as? BrowserWebKitExtensionTab }
                extensions.controller.didActivateTab(tab, previousActiveTab: previous)
                extensions.controller.didSelectTabs([tab])
                if let previous { extensions.controller.didDeselectTabs([previous]) }
            }
            updateStoreButton()
        }
        let startsInitialLoad = record?.webView == nil
        let next = record.map { ensureWebView($0) }
        defer { reloadShownPageAfterTermination() }
        guard mountedWebView !== next else { return }
        mountedWebView?.removeFromSuperview()
        mountedWebView = next
        guard let next else { return }
        applyObscuredInsets(to: next)
        mount(next)
        if startsInitialLoad, let record, let url = record.state.url {
            navigate(record: record, url: url)
        }
    }

    func navigate(id: String, url: URL) {
        guard let record = records[id] else { return }
        navigate(record: record, url: url)
    }

    func receivedFromApp(id: String, url: URL) {
        guard let record = records[id] else { return }
        record.links.receive(url, isLoading: record.webView != nil)
    }

    func goBack(id: String) {
        guard let record = records[id], let webView = record.webView,
              let item = webView.backForwardList.backItem else { return }
        begin(record, url: item.url) { webView.goBack() }
    }

    func goForward(id: String) {
        guard let record = records[id], let webView = record.webView,
              let item = webView.backForwardList.forwardItem else { return }
        begin(record, url: item.url) { webView.goForward() }
    }

    func reload(id: String) {
        guard let record = records[id], !loadPopupAgain(record) else { return }
        if record.state.error != nil {
            switch record.retryLoad {
            case .url(let url): navigate(record: record, url: url)
            case .html(let html, let baseURL): loadHTMLString(html, baseURL: baseURL, id: id)
            }
        } else if let webView = record.webView {
            begin(record, url: record.state.url) { webView.reload() }
        } else if let url = record.state.url {
            navigate(record: record, url: url)
        }
    }

    func stop(id: String) {
        guard let record = records[id] else { return }
        record.generation += 1
        record.state.isOpeningPopup = false
        record.isReplacingDialogDocument = false
        cancelJavaScriptDialog(runtimeID: id)
        cancelHTTPAuthentication(runtimeID: id)
        record.allowsPageMetadata = false
        record.hasStartedCurrentNavigation = false
        record.webView?.stopLoading()
        record.state.isLoading = false
        emit(record)
    }

    func closeTab(id: String) {
        guard let record = records.removeValue(forKey: id) else { return }
        if selectedRuntimeID == id {
            dismissFindInPage()
            selectedRuntimeID = nil
        }
        cancelJavaScriptDialog(runtimeID: id)
        cancelHTTPAuthentication(runtimeID: id)
        recordOrder.removeAll { $0 == id }
        if #available(iOS 18.4,*), let tab = extensionTabsByID.removeValue(forKey: id) as? BrowserWebKitExtensionTab {
            extensions?.controller.didCloseTab(tab, windowIsClosing: isShutDown)
        }
        detachWebView(record)
        if record.isPrivate, !records.values.contains(where: \.isPrivate) {
            privateDataStore = nil
        }
        onEvent?(.closed(id: id))
    }

    func shutdown() {
        guard !isShutDown else { return }
        dismissFindInPage()
        isShutDown = true
        isDialogPresentationActive = false
        selectedRuntimeID = nil
        cancelJavaScriptDialog()
        cancelHTTPAuthentication()
        onEvent = nil
        onPopupCreated = nil
        downloads = nil
        actionDownloads.removeAllObjects()
        responseDownloads.removeAllObjects()
        for id in Array(records.keys) {
            closeTab(id: id)
        }
        extensionsObservation = nil
        if let sceneActivationObservation {
            NotificationCenter.default.removeObserver(sceneActivationObservation)
            self.sceneActivationObservation = nil
        }
        if let darkModeObservation {
            NotificationCenter.default.removeObserver(darkModeObservation)
            self.darkModeObservation = nil
        }
        if #available(iOS 18.4,*), extensions != nil {
            extensions?.unregister(self)
            extensionWindow = nil
        }
    }

    func snapshot(
        id: String, rect: CGRect?, width: CGFloat, completion: @escaping @MainActor (UIImage?) -> Void,
    ) {
        guard !isShutDown, let webView = records[id]?.webView, webView.bounds.width > 0, width > 0 else {
            completion(nil)
            return
        }
        let configuration = WKSnapshotConfiguration()
        configuration.afterScreenUpdates = false
        if let rect { configuration.rect = rect }
        configuration.snapshotWidth = NSNumber(value: Double(min(width, rect?.width ?? webView.bounds.width)))
        let bounds = webView.bounds
        webView.takeSnapshot(with: configuration) { [weak self] image, _ in
            MainActor.assumeIsolated {
                guard let self else { return completion(image) }
                completion(self.addingEdge(
                    self.records[id]?.state.edgeColor,
                    to: image,
                    of: rect ?? bounds,
                    in: bounds,
                ))
            }
        }
    }

    /// WebKit gives a document the fullscreen API as it creates it, so an
    /// open page follows from its next load.
    func setAllowsElementFullscreen(_ allows: Bool) {
        guard allowsElementFullscreen != allows else { return }
        allowsElementFullscreen = allows
        for record in records.values {
            if #available(iOS 15.4,*) { record.webView?.configuration.preferences.isElementFullscreenEnabled = allows }
        }
    }

    func setViewportInsets(minimum: UIEdgeInsets, maximum: UIEdgeInsets) {
        viewportInsets = (minimum, maximum)
        for record in records.values {
            applyViewportInsets(to: record)
        }
    }

    func setObscuredInsets(_ insets: UIEdgeInsets) {
        obscuredInsets = insets
        storeButtonBottom?.constant = -(max(insets.bottom, hostView.safeAreaInsets.bottom) + 16)
        // The bar sets these in every frame it moves. Another tab's page takes them as it comes to the screen.
        if let mountedWebView { applyObscuredInsets(to: mountedWebView) }
    }

    func pageZoom(id: String) -> CGFloat {
        records[id]?.textZoom ?? 1
    }

    /// Scales the page's text, which reflows it; page zoom would keep the
    /// mobile layout's width and push the text past the screen's edge.
    func setPageZoom(id: String, _ zoom: CGFloat) {
        guard !isShutDown, let record = records[id] else { return }
        record.textZoom = zoom
        applyTextZoom(record)
    }

    func prefersDesktopSite(id: String) -> Bool {
        records[id].map(prefersDesktopSite) ?? false
    }

    func setPrefersDesktopSite(id: String, _ prefersDesktop: Bool) {
        guard !isShutDown, let record = records[id], prefersDesktopSite(record) != prefersDesktop else { return }
        record.prefersDesktop = prefersDesktop
        record.webView?.reloadFromOrigin()
    }

    func setReading(id: String, _ reading: Bool) {
        guard !isShutDown, let record = records[id], let webView = record.webView,
              record.state.isReading != reading else { return }
        let generation = record.generation
        let finish: @MainActor (Result<Any, Error>) -> Void = { [weak self, weak record] result in
            guard let self, let record, records[record.id] === record, record.generation == generation else { return }
            let isReading = reading && (try? result.get()) as? Bool == true
            record.state.isReading = isReading
            record.state.isTranslated = false
            emit(record)
        }
        if reading {
            var host = webView.url?.host ?? ""
            if host.hasPrefix("www.") {
                host.removeFirst(4)
            }
            let size = record.textZoom == 1 ? "100%" : "\(Int((record.textZoom * 100).rounded()))%"
            webView.callAsyncJavaScript(
                "__openArcPageTools.restoreText(); return __openArcPageTools.enterReader(title, host, size)",
                arguments: [
                    "title": String(mobile: "View Normal Page"),
                    "host": host,
                    "size": size,
                ],
                in: nil, in: Self.pageToolsWorld, completionHandler: finish,
            )
        } else {
            webView.callAsyncJavaScript(
                "__openArcPageTools.restoreText(); __openArcPageTools.exitReader(); return false",
                arguments: [:], in: nil, in: Self.pageToolsWorld, completionHandler: finish,
            )
        }
    }

    func pageText(id: String, completion: @escaping @MainActor (BrowserMobilePageText?) -> Void) {
        guard !isShutDown, let record = records[id], let webView = record.webView, record.hasCommittedDialogDocument
        else { return completion(nil) }
        webView.callAsyncJavaScript(
            "return window.__openArcPageTools ? __openArcPageTools.collectText() : null",
            arguments: [:], in: nil, in: Self.pageToolsWorld,
        ) { result in
            guard let value = (try? result.get()) as? [String: Any], let texts = value["texts"] as? [String],
                  texts.contains(where: { !$0.isEmpty })
            else { return completion(nil) }
            completion(BrowserMobilePageText(texts: texts, language: value["lang"] as? String ?? ""))
        }
    }

    func applyTranslatedText(id: String, start: Int, texts: [String]) {
        guard !isShutDown, let record = records[id], let webView = record.webView else { return }
        webView.callAsyncJavaScript(
            "__openArcPageTools.applyText(start, texts)", arguments: ["start": start, "texts": texts],
            in: nil, in: Self.pageToolsWorld,
        )
        if !record.state.isTranslated {
            record.state.isTranslated = true
            emit(record)
        }
    }

    func restoreOriginalText(id: String) {
        guard !isShutDown, let record = records[id], let webView = record.webView else { return }
        webView.callAsyncJavaScript(
            "__openArcPageTools.restoreText()", arguments: [:], in: nil, in: Self.pageToolsWorld,
        )
        record.state.isTranslated = false
        emit(record)
    }

    func scrollView(id: String) -> UIScrollView? {
        isShutDown ? nil : records[id]?.webView?.scrollView
    }

    func takesPinch(id: String) -> Bool { records[id]?.takesPinch == true }

    func sharedPage(id: String, url: URL) -> Any? {
        guard #available(iOS 16.4, *), !isShutDown, let webView = records[id]?.webView,
              webView.url == url else { return nil }
        return webView
    }

    func iconURLs(id: String, completion: @escaping @MainActor ([URL]) -> Void) {
        guard !isShutDown, let record = records[id], let webView = record.webView,
              record.hasCommittedDialogDocument, !record.state.isLoading
        else {
            completion([])
            return
        }
        // SVG icons are drawn into a canvas in the page, since UIKit cannot
        // decode SVG; a cross-origin icon that taints the canvas stays a link.
        let script = """
        const links = Array.from(document.querySelectorAll(
          'link[rel~="icon"], link[rel~="apple-touch-icon"], link[rel~="apple-touch-icon-precomposed"]'));
        const rows = links.map(l => [l.href, l.rel, (l.sizes && l.sizes.value) || '', l.type || '']);
        for (const row of rows) {
          if (!(row[3].includes('svg') || /\\.svg([?#]|$)/i.test(row[0]))) continue;
          try {
            const image = new Image();
            image.src = row[0];
            await image.decode();
            const canvas = document.createElement('canvas');
            canvas.width = 96;
            canvas.height = 96;
            canvas.getContext('2d').drawImage(image, 0, 0, 96, 96);
            row[0] = canvas.toDataURL('image/png');
            row[2] = '96x96';
            row[3] = 'image/png';
          } catch (error) {}
        }
        return rows;
        """
        webView.callAsyncJavaScript(script, arguments: [:], in: nil, in: .defaultClient) { result in
            MainActor.assumeIsolated {
                let rows = (try? result.get()) as? [[String]] ?? []
                completion(BrowserMobileFavicons.rankedIconURLs(rows, pageURL: webView.url))
            }
        }
    }

    func setJavaScriptDialogPresentationActive(_ active: Bool) {
        isDialogPresentationActive = active && !isShutDown
        if isDialogPresentationActive, #available(iOS 18.4,*) { extensions?.focus(self) }
        if !isDialogPresentationActive {
            dismissFindInPage()
            cancelJavaScriptDialog()
            cancelHTTPAuthentication(abort: false)
        }
    }

    func canFindInPage(id: String) -> Bool {
        guard !isShutDown, isDialogPresentationActive, selectedRuntimeID == id, let record = records[id],
              record.hasCommittedDialogDocument, !record.isReplacingDialogDocument,
              !record.state.isLoading, record.state.error == nil, pendingDialog == nil, pendingAuthentication == nil,
              let webView = record.webView, mountedWebView === webView,
              webView.superview === hostView, let window = webView.window,
              !window.isHidden, window.windowScene?.activationState == .foregroundActive
        else { return false }
        return true
    }

    /// Find starts from what was last looked for on any page that is not
    /// private, as long as the app runs.
    @discardableResult func presentFindInPage(id: String) -> Bool {
        guard canFindInPage(id: id), let webView = records[id]?.webView else { return false }
        guard #available(iOS 16, *) else {
            guard let presenter = webView.window?.rootViewController,
                  presenter.presentedViewController == nil else { return false }
            let alert = UIAlertController(title: String(mobile: "Find on Page"), message: nil, preferredStyle: .alert)
            alert.addTextField { $0.placeholder = String(mobile: "Search…") }
            alert.addAction(UIAlertAction(title: String(mobile: "Cancel"), style: .cancel))
            alert.addAction(
                UIAlertAction(title: String(mobile: "Find in Page"), style: .default) { [
                    weak alert,
                    weak webView,
                ] _ in
                    guard let text = alert?.textFields?.first?.text, !text.isEmpty else { return }
                    webView?.find(text, configuration: WKFindConfiguration(), completionHandler: { _ in })
                },
            )
            presenter.present(alert, animated: true)
            return true
        }
        rememberFindText(of: lastFindWebView)
        webView.isFindInteractionEnabled = true
        guard let interaction = webView.findInteraction else { return false }
        guard !interaction.isFindNavigatorVisible else { return true }
        if let lastFindText, interaction.searchText?.isEmpty != false {
            interaction.searchText = lastFindText
        }
        lastFindWebView = webView
        interaction.presentFindNavigator(showingReplace: false)
        return true
    }

    func dismissFindInPage() {
        guard let webView = mountedWebView else { return }
        rememberFindText(of: webView)
        if #available(iOS 16,*) { webView.findInteraction?.dismissFindNavigator() }
        // Disabled outside an admitted context so WebKit's own Cmd-F cannot
        // reopen a hidden, failed or competing page behind a modal.
        if #available(iOS 16,*) { webView.isFindInteractionEnabled = false }
    }

    func resolveJavaScriptDialog(id: UUID, response: BrowserMobileJavaScriptDialogResponse) {
        guard let pending = pendingDialog, pending.request.id == id else { return }
        // The page's own navigation keeps an app question; see `openInOtherApp`.
        let isCurrent = !isShutDown && isDialogPresentationActive
            && selectedRuntimeID == pending.request.runtimeID
            && (pending.request.kind == .openApp
                || records[pending.request.runtimeID]?.generation == pending.generation)
        finishJavaScriptDialog(pending, response: isCurrent ? response : .cancel)
    }

    /// The delegate and tests share this admission/completion boundary. There is
    /// no waiting queue: a hidden, busy or detached scene responds neutrally.
    func requestJavaScriptDialog(
        in webView: WKWebView,
        kind: BrowserMobileJavaScriptDialog.Kind,
        message: String,
        origin: String,
        completion: @escaping @MainActor (BrowserMobileJavaScriptDialogResponse) -> Void,
    ) {
        guard !isShutDown, !isFinishingDialog, !isFinishingAuthentication, isDialogPresentationActive,
              pendingAuthentication == nil, let record = record(for: webView),
              record.hasCommittedDialogDocument, !record.isReplacingDialogDocument,
              selectedRuntimeID == record.id, pendingDialog == nil, onEvent != nil
        else { completion(.cancel)
            return
        }
        let request = BrowserMobileJavaScriptDialog(
            id: UUID(), runtimeID: record.id, origin: origin, message: message, kind: kind,
        )
        dismissFindInPage()
        pendingDialog = PendingDialog(request: request, generation: record.generation, completion: completion)
        onEvent?(.javaScriptDialogRequested(request))
    }

    func resolveHTTPAuthentication(id: UUID, response: BrowserMobileHTTPAuthenticationResponse) {
        guard let pending = pendingAuthentication, pending.request.id == id else { return }
        finishHTTPAuthentication(pending, response: response)
    }

    /// Shared by the real WKNavigationDelegate and engine tests. Basic auth may
    /// precede the first commit or belong to a subresource, so no committed-page
    /// requirement or top-level-origin comparison belongs here. WebKit supplies
    /// no navigation/frame identity; generation protects admitted tokens, not a
    /// challenge that first arrives after an unrelated navigation has begun.
    func requestHTTPAuthentication(
        in webView: WKWebView,
        challenge: URLAuthenticationChallenge,
        completion: @escaping @MainActor (URLSession.AuthChallengeDisposition, URLCredential?) -> Void,
    ) {
        guard let origin = Self.authenticationOrigin(challenge.protectionSpace) else {
            // Preserve WKNavigationDelegate's default for every unsupported
            // protection space, including server trust, Digest and proxy auth.
            completion(.rejectProtectionSpace, nil)
            return
        }
        guard !isFinishingAuthentication, !isFinishingDialog,
              pendingAuthentication == nil, pendingDialog == nil,
              let record = record(for: webView), canPresentHTTPAuthentication(record)
        else {
            // Unprompted challenges keep WebKit's default: no credential is
            // sent and the server's 401 document renders, so Reload can retry.
            completion(.rejectProtectionSpace, nil)
            return
        }
        let request = BrowserMobileHTTPAuthentication(
            id: UUID(), runtimeID: record.id, origin: origin,
            realm: challenge.protectionSpace.realm, previousFailureCount: challenge.previousFailureCount,
        )
        dismissFindInPage()
        pendingAuthentication = PendingAuthentication(
            request: request, generation: record.generation, webViewID: ObjectIdentifier(webView),
            completion: completion,
        )
        onEvent?(.httpAuthenticationRequested(request))
    }

    /// Local-document seam for integration tests; production addresses use navigate.
    @discardableResult func loadHTMLString(_ html: String, baseURL: URL?, id: String) -> WKNavigation? {
        guard let record = records[id] else { return nil }
        let webView = ensureWebView(record)
        record.retryLoad = .html(html, baseURL)
        return begin(record, url: baseURL ?? URL(string: "about:blank")) {
            webView.loadHTMLString(html, baseURL: baseURL)
        }
    }

    func webView(for id: String) -> WKWebView? { records[id]?.webView }

    /// Shared by WKUIDelegate and tests. WebKit performs the popup load itself.
    func adoptPopup(
        configuration: WKWebViewConfiguration, url: URL?, openerID: String? = nil,
    ) -> WKWebView? {
        guard !isShutDown, let onPopupCreated, url.map(Self.isAllowed) ?? true else { return nil }
        let id = UUID().uuidString
        // WebKit hands a popup its opener's configuration, and with it the
        // opener's website data store.
        let isPrivate = privateDataStore.map { configuration.websiteDataStore === $0 } ?? false
        let record = Record(id: id, url: Self.blankURL, isPrivate: isPrivate)
        record.isPopup = true
        if let opener = openerID.flatMap({ records[$0] }) {
            record.links = opener.links
            record.openerURL = opener.committedURL
        }
        if let url, url != Self.blankURL {
            record.retryLoad = .url(url)
            // The opener can write into the popup until its page arrives, so
            // the address is not shown as the popup's before that.
            record.state.isOpeningPopup = true
        }
        records[id] = record
        openExtensionTab(record)
        let webView = ensureWebView(record, configuration: configuration)
        onPopupCreated(id, url)
        // Adoption can synchronously close the popup or shut down this scene.
        guard records[id] === record else { return nil }
        return webView
    }

    func extensionPageState(id: String) -> BrowserMobilePageState? { records[id]?.state }

    /// An extension asked to show this tab; the workspace selects it.
    func requestExtensionActivation(id: String) {
        guard records[id] != nil else { return }
        onEvent?(.activateRequested(id: id))
    }

    /// Opens a tab for an extension through the workspace and returns it,
    /// when the workspace made it at once.
    @available(iOS 18.4,*) func openExtensionTab(url: URL?, active: Bool) -> BrowserWebKitExtensionTab? {
        let before = Set(records.keys)
        onEvent?(.openInNewTab(url ?? URL(string: "about:blank")!, inBackground: !active))
        return recordOrder.last { !before.contains($0) }.flatMap { extensionTabsByID[$0] as? BrowserWebKitExtensionTab }
    }

    /// Opens the link from its menu: the page starts moving away and the
    /// preview's page takes its place at once; the tab, the slower part,
    /// opens on the next pass and takes that page over, or the page goes
    /// when no tab does.
    func openInNewTab(_ url: URL, preview: WKWebView) {
        onEvent?(.linkWillOpenInNewTab(url))
        preview.removeFromSuperview()
        preview.frame = hostView.bounds
        preview.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        hostView.insertSubview(preview, belowSubview: storeButton)
        DispatchQueue.main.async { [weak self] in
            guard let self else { return preview.removeFromSuperview() }
            linkPreviewHandoff = (url, preview)
            onEvent?(.openInNewTab(url, inBackground: false))
            if linkPreviewHandoff != nil { preview.removeFromSuperview() }
            linkPreviewHandoff = nil
        }
    }

    /// Adaptive Dark Mode, a site's exception or the appearance changed:
    /// later documents start with the new state, and open pages and their
    /// frames turn dark or back now.
    func followAdaptiveDarkMode() {
        var controllers = Set<ObjectIdentifier>()
        let darkMode = BrowserSiteDarkMode.shared
        for record in records.values {
            guard let webView = record.webView else { continue }
            let controller = webView.configuration.userContentController
            if controllers.insert(ObjectIdentifier(controller)).inserted {
                controller.removeAllUserScripts()
                installUserScripts(in: controller)
            }
            let on = webView.url.map { darkMode.showsDark(forURLString: $0.absoluteString) } ?? false
            let call = "window.__openArcAdaptiveDarkMode && window.__openArcAdaptiveDarkMode.set(\(on))"
            // A page that started while the mode was off has no script yet.
            let main = on && !Self.adaptiveDarkModeSource.isEmpty ? Self.adaptiveDarkModeSource + "\n;\n" + call : call
            webView.evaluateJavaScript(main, in: nil, in: Self.adaptiveDarkModeWorld) { _ in }
            for frame in record.adaptiveDarkModeFrames {
                webView.evaluateJavaScript(call, in: frame, in: Self.adaptiveDarkModeWorld) { _ in }
            }
        }
    }

    fileprivate func receiveAdaptiveDarkModeMessage(_ message: WKScriptMessage) {
        guard let webView = message.webView, let record = record(for: webView) else { return }
        switch message.body as? String {
        case "ready":
            // A new main document forgets the old one's frames.
            if message.frameInfo.isMainFrame {
                record.adaptiveDarkModeFrames.removeAll()
            } else if record.adaptiveDarkModeFrames.count < 64 {
                record.adaptiveDarkModeFrames.append(message.frameInfo)
            }
        case "settled", "shown":
            // The page's colors changed: the color under the status bar is read again.
            guard message.frameInfo.isMainFrame else { return }
            if record.awaitsDarkColors {
                record.awaitsDarkColors = false
                refresh(record)
            }
            webView.evaluateJavaScript(
                "window.__openArcPageTools && window.__openArcPageTools.refreshTopColor && "
                    + "window.__openArcPageTools.refreshTopColor()",
                in: nil, in: Self.pageToolsWorld,
            ) { _ in }
        default:
            break
        }
    }

    fileprivate func receivePageToolsMessage(_ message: WKScriptMessage) {
        guard let webView = message.webView, let record = record(for: webView),
              let body = message.body as? [String: Any] else { return }
        if let takesPinch = body["takesPinch"] as? Bool {
            record.takesPinch = takesPinch
            if takesPinch { onEvent?(.pinchTaken(id: record.id)) }
            return
        }
        if let isPinned = body["hasPinnedBottom"] as? Bool {
            if message.frameInfo.isMainFrame { (webView as? BrowserPageWebView)?.hasPinnedBottom = isPinned }
            return
        }
        if let endsInFrame = body["endsInFrame"] as? Bool {
            guard message.frameInfo.isMainFrame else { return }
            record.endsInFrame = endsInFrame
            if endsInFrame {
                for delay in Self.frameLooks { readFrameEdge(of: record, after: delay) }
            } else if record.state.edgeColor != nil {
                record.state.edgeColor = nil
                emit(record)
            }
            return
        }
        // The page's word for the Android app.
        if body["leavesPinch"] != nil { return }
        if body["reader"] as? Bool == false {
            record.state.isReading = false
            record.state.isTranslated = false
        }
        if body.keys.contains("edgeColor") {
            guard message.frameInfo.isMainFrame, record.allowsPageMetadata, !record.awaitsDarkColors else { return }
            // WebKit colors the strip under what the page pins by itself.
            let isPinned = (webView as? BrowserPageWebView)?.hasPinnedBottom == true
            record.state.edgeColor = isPinned ? nil : Self.color(rgb: body["edgeColor"])
        }
        if body.keys.contains("bottomColor") {
            guard message.frameInfo.isMainFrame, record.allowsPageMetadata, !record.awaitsDarkColors else { return }
            record.state.bottomColor = Self.color(rgb: body["bottomColor"])
        }
        if body.keys.contains("topColor") {
            // Only the page now shown reports; an earlier document's color went with its commit.
            guard message.frameInfo.isMainFrame, record.allowsPageMetadata, !record.awaitsDarkColors else { return }
            let color = Self.color(rgb: body["topColor"])
            // Pulled down past its top, the page's pinned header no longer reads as
            // pinned; the bar above keeps its color, as Safari's does, until the
            // page is back and reports again.
            if color != nil || !Self.isPulledPastTop(webView.scrollView) {
                record.state.topColor = color
            }
        }
        emit(record)
    }

    /// A frame's document is its own, so only a picture of the page's last rows tells what color goes on under the bar.
    private func readFrameEdge(of record: Record, after delay: TimeInterval) {
        let address = record.committedURL
        DispatchQueue.main.asyncAfter(deadline: .now() + delay) { [weak self, weak record] in
            guard let self, let record, record.endsInFrame, record.committedURL == address, let webView = record.webView
            else { return }
            let rows = CGRect(
                x: 0, y: webView.bounds.height - obscuredInsets.bottom - 4, width: webView.bounds.width, height: 4,
            )
            snapshot(id: record.id, rect: rows, width: 64) { [weak self, weak record] image in
                guard let self, let record, record.endsInFrame, record.committedURL == address,
                      let color = image?.cgImage.flatMap(BrowserMobileBackdrop.mainColor(of:)),
                      record.state.edgeColor != color else { return }
                record.state.edgeColor = color
                emit(record)
            }
        }
    }

    /// The browser draws the page's lower edge on under its bar, so a picture of the page has it there too.
    private func addingEdge(_ color: UIColor?, to image: UIImage?, of rect: CGRect, in bounds: CGRect) -> UIImage? {
        let strip = CGRect(
            x: 0, y: bounds.height - obscuredInsets.bottom, width: bounds.width, height: obscuredInsets.bottom,
        ).intersection(rect)
        guard let color, let image, !strip.isEmpty, rect.width > 0 else { return image }
        let scale = image.size.width / rect.width
        let format = UIGraphicsImageRendererFormat()
        format.scale = image.scale
        return UIGraphicsImageRenderer(size: image.size, format: format).image { context in
            image.draw(at: .zero)
            color.setFill()
            context.fill(strip.offsetBy(dx: -rect.minX, dy: -rect.minY).applying(.init(scaleX: scale, y: scale)))
        }
    }

    /// A document no script runs in, such as a PDF, never says that it shows: once loaded it has its final colors.
    private func endWaitWithoutDarkMode(_ record: Record) {
        guard record.awaitsDarkColors, let webView = record.webView else { return }
        let url = record.committedURL
        webView.evaluateJavaScript(
            "!!window.__openArcAdaptiveDarkMode", in: nil, in: Self.adaptiveDarkModeWorld,
        ) { [weak self, weak record] result in
            guard let self, let record, record.awaitsDarkColors, record.committedURL == url,
                  (try? result.get()) as? Bool != true else { return }
            record.awaitsDarkColors = false
            refresh(record)
        }
    }

    /// A popup whose page never arrived has nothing to reload: asks for its
    /// page again, the address still about:blank until it comes.
    private func loadPopupAgain(_ record: Record) -> Bool {
        guard record.isPopup, record.committedURL == nil, let webView = record.webView,
              case .url(let url) = record.retryLoad else { return false }
        record.state.isOpeningPopup = true
        begin(record, url: Self.blankURL) { webView.load(URLRequest(url: url)) }
        return true
    }

    private func detachWebView(_ record: Record) {
        if let webView = record.webView {
            idsByWebView.removeValue(forKey: ObjectIdentifier(webView))
        }
        record.observations.forEach { $0.invalidate() }
        record.observations.removeAll()
        record.webView?.navigationDelegate = nil
        record.webView?.uiDelegate = nil
        record.webView?.stopLoading()
        record.webView?.removeFromSuperview()
        if mountedWebView === record.webView {
            mountedWebView = nil
        }
    }

    /// WebKit owns the back/forward list. Replace only views that have history,
    /// keeping tab identities and deferring hidden pages' loads until selection.
    private func resetNavigationHistory() {
        guard !isShutDown else { return }
        lastFindText = nil
        linkPreviewHandoff = nil
        for record in Array(records.values) where !record.isPrivate {
            guard let webView = record.webView, webView.canGoBack || webView.canGoForward else { continue }
            if selectedRuntimeID == record.id { dismissFindInPage() }
            cancelJavaScriptDialog(runtimeID: record.id)
            cancelHTTPAuthentication(runtimeID: record.id)
            let replacement = Record(id: record.id, url: webView.url ?? record.state.url)
            replacement.prefersDesktop = record.prefersDesktop
            replacement.textZoom = record.textZoom
            replacement.state.title = record.state.title
            records[record.id] = replacement
            detachWebView(record)
            emit(replacement)
            if selectedRuntimeID == record.id { selectTab(id: record.id) }
        }
    }

    private func applyObscuredInsets(to webView: WKWebView) {
        guard !webView.isInElementFullscreen else { return }
        if #available(iOS 26,*) {
            webView.obscuredContentInsets = obscuredInsets
            (webView as? BrowserPageWebView)?.coveredInsets = obscuredInsets
        } else {
            let scroll = webView.scrollView
            scroll.contentInsetAdjustmentBehavior = .never
            let atTop = scroll.contentOffset.y <= -scroll.adjustedContentInset.top
            scroll.contentInset = obscuredInsets
            scroll.scrollIndicatorInsets = obscuredInsets
            if atTop { scroll.contentOffset.y = -obscuredInsets.top }
        }
    }

    /// WebKit throws when the bar's insets leave the page no room, which they
    /// do for a page not laid out yet, at size zero, whenever the screen gives
    /// it side insets (a status corner block on iPhone Duo, landscape). Such a
    /// page takes them once it has a size.
    private func applyViewportInsets(to record: Record) {
        guard let webView = record.webView, !webView.isInElementFullscreen else { return }
        let (minimum, maximum) = viewportInsets
        record.needsViewportInsets = !Self.viewportInsets(maximum, fit: webView.frame.size)
        guard !record.needsViewportInsets else { return }
        if #available(iOS 15.5,*) { webView.setMinimumViewportInset(minimum, maximumViewportInset: maximum) }
    }

    private func applyPendingViewportInsets() {
        for record in records.values where record.needsViewportInsets {
            applyViewportInsets(to: record)
        }
    }

    /// The page tools at the end of each main document, the pinch's script in
    /// every frame and, while Adaptive Dark Mode is on, its script at the start of every frame, told whether
    /// to start; a change installs them again for later documents.
    private func installUserScripts(in controller: WKUserContentController) {
        if !Self.pageToolsSource.isEmpty {
            controller.addUserScript(WKUserScript(
                source: Self.pageToolsSource, injectionTime: .atDocumentEnd, forMainFrameOnly: true,
                in: Self.pageToolsWorld,
            ))
            controller.addUserScript(WKUserScript(
                source: Self.pinchSource, injectionTime: .atDocumentStart, forMainFrameOnly: false,
                in: Self.pageToolsWorld,
            ))
        }
        let darkMode = BrowserSiteDarkMode.shared
        if darkMode.isEnabled, !Self.adaptiveDarkModeSource.isEmpty {
            controller.addUserScript(WKUserScript(
                source: Self.adaptiveDarkModeSource
                    + "\n;\nwindow.__openArcAdaptiveDarkMode.boot(\(darkMode.bootConfiguration()));",
                injectionTime: .atDocumentStart, forMainFrameOnly: false, in: Self.adaptiveDarkModeWorld,
            ))
        }
    }

    /// Fills the host with the page by its autoresizing mask, not by
    /// constraints: full screen moves the page into its own window by frame
    /// and mask, and a page held by Auto Layout there sizes to nothing, a
    /// black screen. A page leaving full screen comes back at the size the
    /// host had when it left, which folding an iPhone Duo or turning an iPad
    /// meanwhile changes.
    private func mount(_ webView: WKWebView) {
        if webView.superview !== hostView {
            hostView.addSubview(webView)
        }
        webView.translatesAutoresizingMaskIntoConstraints = true
        webView.autoresizingMask = [.flexibleWidth, .flexibleHeight]
        webView.frame = hostView.bounds
        hostView.bringSubviewToFront(storeButton)
        applyPendingViewportInsets()
    }

    private func remountAfterFullscreen(_ webView: WKWebView) {
        guard mountedWebView === webView, webView.superview !== hostView || webView.frame != hostView.bounds
        else { return }
        mount(webView)
    }

    /// Full screen leaves the page the insets it had on entering; the bar,
    /// the clock and the screen's orientation may have changed since.
    private func leftFullscreen(_ record: Record) {
        guard let webView = record.webView, !webView.isInElementFullscreen else { return }
        remountAfterFullscreen(webView)
        applyObscuredInsets(to: webView)
        applyViewportInsets(to: record)
        if #available(iOS 26,*) { (webView as? BrowserPageWebView)?.refreshScrollInsets() }
    }

    /// What was looked for in a private tab is not kept.
    private func rememberFindText(of webView: WKWebView?) {
        guard #available(iOS 16,*), let webView, let text = webView.findInteraction?.searchText, !text.isEmpty,
              let id = idsByWebView[ObjectIdentifier(webView)], records[id]?.isPrivate == false else { return }
        lastFindText = text
    }

    private func createTab(id: String, url: URL, isPrivate: Bool) {
        guard !isShutDown, records[id] == nil else { return }
        // Restoring a workspace must not launch a WebKit page for every saved
        // tab. A selected tab or an explicit navigation creates its view.
        let record = Record(id: id, url: url, isPrivate: isPrivate)
        records[id] = record
        openExtensionTab(record)
        emit(record)
    }

    /// Whether the finished page reads like an article.
    private func checkReaderable(_ record: Record, webView: WKWebView) {
        let generation = record.generation
        webView.callAsyncJavaScript(
            "return window.__openArcPageTools ? __openArcPageTools.isReaderable() : false",
            arguments: [:], in: nil, in: Self.pageToolsWorld,
        ) { [weak self, weak record] result in
            guard let self, let record, records[record.id] === record, record.generation == generation else { return }
            let canRead = (try? result.get()) as? Bool == true
            guard record.state.canRead != canRead else { return }
            record.state.canRead = canRead
            emit(record)
        }
    }

    private func applyTextZoom(_ record: Record) {
        guard let webView = record.webView, record.hasCommittedDialogDocument else { return }
        // A page that never had its size changed keeps the site's own rule.
        guard record.textZoom != 1 || record.hasAppliedTextZoom else { return }
        record.hasAppliedTextZoom = record.textZoom != 1
        let value = record.textZoom == 1 ? "" : "\(Int((record.textZoom * 100).rounded()))%"
        webView.evaluateJavaScript(
            "document.documentElement.style.webkitTextSizeAdjust = '\(value)'", in: nil, in: .defaultClient,
        )
    }

    private func canPresentHTTPAuthentication(_ record: Record) -> Bool {
        guard !isShutDown, isDialogPresentationActive, onEvent != nil,
              records[record.id] === record, selectedRuntimeID == record.id, record.state.error == nil,
              let webView = record.webView, mountedWebView === webView,
              webView.superview === hostView, !hostView.isHidden, !webView.isHidden,
              let window = webView.window, !window.isHidden,
              window.windowScene?.activationState == .foregroundActive
        else { return false }
        return true
    }

    /// `abort` cancels a challenged load that is being replaced or torn down.
    /// Otherwise the load stays wanted and the protection space is declined.
    private func cancelHTTPAuthentication(runtimeID: String? = nil, abort: Bool = true) {
        guard let pending = pendingAuthentication,
              runtimeID == nil || runtimeID == pending.request.runtimeID else { return }
        finishHTTPAuthentication(pending, response: abort ? nil : .cancel)
    }

    /// A nil response aborts the challenged load. Cancel, or credentials that
    /// can no longer be released, reject the protection space instead: WebKit
    /// renders the server's 401 document at the challenged address, as
    /// Chromium does after Cancel, and Reload can prompt again.
    private func finishHTTPAuthentication(
        _ pending: PendingAuthentication, response: BrowserMobileHTTPAuthenticationResponse?,
    ) {
        guard pendingAuthentication?.request.id == pending.request.id else { return }
        pendingAuthentication = nil
        isFinishingAuthentication = true
        defer { isFinishingAuthentication = false }
        onEvent?(.httpAuthenticationFinished(id: pending.request.id))
        // The finished observer may synchronously navigate or detach the scene.
        // Recheck afterwards before releasing any supplied credentials to WK.
        guard let response, !isShutDown,
              let record = records[pending.request.runtimeID], record.generation == pending.generation,
              let webView = record.webView, ObjectIdentifier(webView) == pending.webViewID
        else {
            pending.completion(.cancelAuthenticationChallenge, nil)
            return
        }
        guard case .credentials(let username, let password) = response, canPresentHTTPAuthentication(record) else {
            pending.completion(.rejectProtectionSpace, nil)
            return
        }
        pending.completion(.useCredential, URLCredential(user: username, password: password, persistence: .none))
    }

    /// `byPage` marks a navigation the page started, which leaves an app
    /// question up: its next step is usually the fallback for that question.
    private func cancelJavaScriptDialog(runtimeID: String? = nil, byPage: Bool = false) {
        guard let pending = pendingDialog,
              runtimeID == nil || runtimeID == pending.request.runtimeID,
              !(byPage && pending.request.kind == .openApp) else { return }
        finishJavaScriptDialog(pending, response: .cancel)
    }

    /// Hands an address the browser cannot show to the app that registered
    /// it: a tapped call, mail or message link at once, and any link when
    /// links open in apps; anything else once the person agrees. A hidden or
    /// busy tab drops the request, as a page alert.
    ///
    /// One tap asks once. A page tries its app and, when the app does not
    /// open at once, its App Store page; the question stays up through the
    /// page's own navigation, keeps the later address as a fallback, and Open
    /// goes to the fallback when no app takes the first one.
    private func openInOtherApp(_ url: URL, from record: Record, origin: String, isUserAction: Bool) {
        if BrowserMobileOtherAppAddress.opensWithoutAsking(url, isUserAction: isUserAction) {
            UIApplication.shared.open(url)
            return
        }
        if let pendingOtherApp, pendingDialog?.request.id == pendingOtherApp.id,
           pendingDialog?.request.runtimeID == record.id
        {
            pendingOtherApp.request.fallback = url
            return
        }
        if let opening = record.openingOtherApp {
            opening.fallback = url
            return
        }
        guard !record.links.hasJustLeft(),
              !isShutDown, !isFinishingDialog, !isFinishingAuthentication, isDialogPresentationActive,
              pendingAuthentication == nil, pendingDialog == nil, selectedRuntimeID == record.id, onEvent != nil
        else { return }
        if !record.isPrivate, opensLinksInApps(), record.links.isByPerson() {
            openLinkInOtherApp(OtherAppRequest(url: url), from: record)
            return
        }
        let request = BrowserMobileJavaScriptDialog(
            id: UUID(), runtimeID: record.id, origin: origin,
            message: BrowserMobileOtherAppAddress.question(for: url), kind: .openApp,
        )
        let target = OtherAppRequest(url: url)
        dismissFindInPage()
        pendingOtherApp = (request.id, target)
        pendingDialog = PendingDialog(request: request, generation: record.generation) { [weak self] response in
            if self?.pendingOtherApp?.id == request.id {
                self?.pendingOtherApp = nil
            }
            guard case .accept = response else { return }
            Self.open(target.url, fallback: target.fallback)
        }
        onEvent?(.javaScriptDialogRequested(request))
    }

    /// Opens a link's app without a question, or what the page tried after it
    /// when no app takes the link.
    private func openLinkInOtherApp(_ request: OtherAppRequest, from record: Record) {
        record.openingOtherApp = request
        openAddress(request.url) { [weak self, weak record] isOpened in
            guard let self, let record else { return }
            record.openingOtherApp = nil
            if isOpened {
                record.links.leave()
                // The link made this tab, and no page comes into it now.
                if record.isPopup, record.committedURL == nil { closeTab(id: record.id) }
            } else if let fallback = request.fallback {
                openLinkInOtherApp(OtherAppRequest(url: fallback), from: record)
            }
        }
    }

    private func finishJavaScriptDialog(
        _ pending: PendingDialog, response: BrowserMobileJavaScriptDialogResponse,
    ) {
        guard pendingDialog?.request.id == pending.request.id else { return }
        // Remove ownership before either callback can reenter or answer twice.
        pendingDialog = nil
        isFinishingDialog = true
        defer { isFinishingDialog = false }
        onEvent?(.javaScriptDialogFinished(id: pending.request.id))
        pending.completion(response)
    }

    private func ensureWebView(
        _ record: Record,
        configuration suppliedConfiguration: WKWebViewConfiguration? = nil,
    ) -> WKWebView {
        if let webView = record.webView {
            return webView
        }
        let configuration: WKWebViewConfiguration
        if let suppliedConfiguration {
            configuration = suppliedConfiguration
        } else {
            configuration = WKWebViewConfiguration()
            // A popup's configuration carries its opener's name.
            configuration.applicationNameForUserAgent = Self.mobileApplicationName
            configuration.websiteDataStore = record.isPrivate ? currentPrivateDataStore() : dataStore
            configuration.allowsInlineMediaPlayback = true
            configuration.setURLSchemeHandler(openedFileLoader, forURLScheme: BrowserMobileOpenedFiles.scheme)
            // A popup's configuration carries its opener's controller. Private
            // pages run no extensions.
            if #available(iOS 18.4,*) { configuration.webExtensionController = record.isPrivate
                ? nil
                : extensions?.controller
            }
            // A popup shares its opener's controller, which has these already.
            if !Self.pageToolsSource.isEmpty {
                configuration.userContentController.add(
                    PageToolsMessageProxy(engine: self), contentWorld: Self.pageToolsWorld,
                    name: Self.pageToolsMessageName,
                )
            }
            configuration.userContentController.add(
                AdaptiveDarkModeMessageProxy(engine: self), contentWorld: Self.adaptiveDarkModeWorld,
                name: Self.adaptiveDarkModeMessageName,
            )
            installUserScripts(in: configuration.userContentController)
        }
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = BrowserMobileContentBlocking
            .opensWindowsSomewhere()
        if #available(iOS 26,*) { configuration.showsSystemScreenTimeBlockingView = true }
        BrowserWebKitContentRules.shared.apply(to: configuration.userContentController, urlString: nil)
        let webView = takeLinkPreview(for: record, configuration: configuration)
            ?? BrowserPageWebView(frame: .zero, configuration: configuration)
        #if DEBUG
            // Web Inspector reaches pages and their extensions' scripts in development builds.
            if #available(iOS 16.4,*) { webView.isInspectable = true }
        #endif
        if #available(iOS 16,*) { webView.isFindInteractionEnabled = false }
        applyObscuredInsets(to: webView)
        if #available(iOS 15.4,*) {
            webView.configuration.preferences.isElementFullscreenEnabled = allowsElementFullscreen
        }
        record.webView = webView
        applyViewportInsets(to: record)
        let id = record.id
        idsByWebView[ObjectIdentifier(webView)] = id
        webView.allowsBackForwardNavigationGestures = true
        webView.navigationDelegate = self
        webView.uiDelegate = self
        record.pullToRefresh = BrowserPullToRefresh(scrollView: webView.scrollView, host: webView) { [weak self] in
            self?.reload(id: id)
        }
        record.observations = [
            observe(\.title, webView: webView, id: id),
            observe(\.url, webView: webView, id: id),
            observe(\.isLoading, webView: webView, id: id),
            observe(\.estimatedProgress, webView: webView, id: id),
            observe(\.canGoBack, webView: webView, id: id),
            observe(\.canGoForward, webView: webView, id: id),
            observe(\.themeColor, webView: webView, id: id),
            observe(\.underPageBackgroundColor, webView: webView, id: id),
        ]
        if #available(iOS 16,*) {
            record.observations.append(webView.observe(\.fullscreenState, options: [.new]) { [weak self] _, _ in
                Task { @MainActor [weak self] in
                    guard let self, let record = records[id] else { return }
                    leftFullscreen(record)
                }
            })
        }
        return webView
    }

    /// The preview's page, for the tab its menu opens: same address, website
    /// data and extensions, and, like a popup, the opener's scripts. The tab
    /// still loads the address; the preview's page shows meanwhile.
    private func takeLinkPreview(for record: Record, configuration: WKWebViewConfiguration) -> WKWebView? {
        guard let handoff = linkPreviewHandoff, handoff.url == record.state.url,
              handoff.webView.configuration.websiteDataStore === configuration.websiteDataStore else { return nil }
        if #available(iOS 18.4,*),
           handoff.webView.configuration.webExtensionController !== configuration.webExtensionController { return nil }
        linkPreviewHandoff = nil
        let webView = handoff.webView
        webView.removeFromSuperview()
        webView.autoresizingMask = []
        webView.allowsLinkPreview = true
        return webView
    }

    private func observe(
        _ keyPath: KeyPath<WKWebView, some Any>, webView: WKWebView, id: String,
    ) -> NSKeyValueObservation {
        webView.observe(keyPath, options: [.new]) { [weak self, weak webView] _, _ in
            Task { @MainActor [weak self, weak webView] in
                guard let self, let webView, let record = records[id], record.webView === webView else { return }
                // Read current properties, never a value captured by an older KVO delivery.
                refresh(record)
            }
        }
    }

    private func navigate(record: Record, url: URL) {
        guard Self.isAllowed(url) else {
            record.state.error = BrowserAppLanguage.localized(
                "This address is not supported. Enter an http or https address.", comment: "Unsupported mobile URL.",
            )
            emit(record)
            return
        }
        record.retryLoad = .url(url)
        record.state.isOpeningPopup = false
        let webView = ensureWebView(record)
        begin(record, url: url) { webView.load(URLRequest(url: url)) }
    }

    @discardableResult private func begin(_ record: Record, url: URL?, load: () -> WKNavigation?) -> WKNavigation? {
        // A canceled modal can resume the old document while its replacement
        // is still provisional. Only commit admits the new document's scripts.
        record.isReplacingDialogDocument = !Self.isFragmentNavigation(from: record.dialogDocumentURL, to: url)
        if record.isReplacingDialogDocument, selectedRuntimeID == record.id {
            dismissFindInPage()
        }
        record.generation += 1
        record.links.load(url)
        record.needsReloadAfterTermination = false
        record.isRestoringDownloadedDocument = false
        cancelJavaScriptDialog(runtimeID: record.id)
        cancelHTTPAuthentication(runtimeID: record.id)
        record.allowsPageMetadata = false
        record.hasStartedCurrentNavigation = false
        record.state.url = url
        record.state.title = ""
        record.state.error = nil
        record.state.isLoading = true
        record.state.progress = 0
        let navigation = load()
        record.currentNavigation = navigation
        if let navigation {
            record.navigationGenerations.setObject(NSNumber(value: record.generation), forKey: navigation)
        } else {
            record.state.isLoading = false
        }
        emit(record)
        return navigation
    }

    private func record(for webView: WKWebView) -> Record? {
        guard let id = idsByWebView[ObjectIdentifier(webView)],
              let record = records[id], record.webView === webView
        else { return nil }
        return record
    }

    private func currentRecord(for webView: WKWebView, navigation: WKNavigation?) -> Record? {
        guard let record = record(for: webView), let navigation,
              record.navigationGenerations.object(forKey: navigation)?.intValue == record.generation
        else { return nil }
        return record
    }

    private func refresh(_ record: Record) {
        guard let webView = record.webView else { return }
        if record.isRestoringDownloadedDocument, !webView.isLoading,
           webView.url == record.committedState?.url
        {
            record.isRestoringDownloadedDocument = false
            record.allowsPageMetadata = true
        }
        if record.allowsPageMetadata {
            record.state.url = webView.url ?? record.state.url
            record.state.title = webView.title ?? ""
        }
        if record.state.isLoading, record.hasStartedCurrentNavigation {
            record.state.progress = max(record.state.progress, webView.estimatedProgress)
        }
        record.state.canGoBack = webView.canGoBack
        record.state.canGoForward = webView.canGoForward
        record.state.themeColor = record.awaitsDarkColors ? nil : webView.themeColor
        record.state.backgroundColor = webView.underPageBackgroundColor
        if record.awaitsDarkColors, let color = webView.underPageBackgroundColor,
           BrowserMobileBackdrop.luminance(of: color).map(BrowserMobileBackdrop.isDark) == false
        {
            record.state.backgroundColor = Self.darkCanvas
        }
        if record.allowsPageMetadata {
            record.committedState = record.state
            record.committedRetryLoad = record.retryLoad
        }
        emit(record)
    }

    /// A response becoming a download never replaces the displayed document.
    /// Invalidate only that provisional navigation so its cancellation/error
    /// callbacks cannot publish the attachment URL or a page-load error.
    private func preservePageAfterDownloadConversion(_ record: Record) {
        record.generation += 1
        cancelHTTPAuthentication(runtimeID: record.id)
        record.currentNavigation = nil
        record.allowsPageMetadata = false
        record.hasStartedCurrentNavigation = false
        record.isReplacingDialogDocument = false
        record.isRestoringDownloadedDocument = record.committedState != nil
        record.state = record.committedState ?? BrowserMobilePageState(url: URL(string: "about:blank"))
        record.state.isLoading = false
        record.state.error = nil
        record.state.progress = record.hasCommittedDialogDocument ? 1 : 0
        record.dialogDocumentURL = record.committedState?.url
        if let retryLoad = record.committedRetryLoad {
            record.retryLoad = retryLoad
        }
        emit(record)
    }

    private func adoptDownload(_ download: WKDownload, handoff: DownloadHandoff?, webView: WKWebView) {
        guard !isShutDown, let handoff, let coordinator = handoff.coordinator,
              downloads === coordinator, let record = record(for: webView),
              record.id == handoff.runtimeID, record.generation == handoff.generation
        else {
            download.cancel { _ in }
            return
        }
        // Bind the profile-owned WKDownloadDelegate before returning to WebKit;
        // this preserves the original request's cookies, body and credentials.
        coordinator.adopt(download, sourceURL: handoff.sourceURL, isPrivate: record.isPrivate)
    }

    private func emit(_ record: Record) {
        if record.state.error != nil, selectedRuntimeID == record.id {
            dismissFindInPage()
            cancelHTTPAuthentication(runtimeID: record.id)
        }
        guard records[record.id] === record, record.lastEmitted != record.state else { return }
        let previous = record.lastEmitted
        record.lastEmitted = record.state
        if #available(iOS 18.4,*), let extensions,
           let tab = extensionTabsByID[record.id] as? BrowserWebKitExtensionTab
        {
            var changed = WKWebExtension.TabChangedProperties()
            if previous?.url != record.state.url { changed.insert(.URL) }
            if previous?.title != record.state.title { changed.insert(.title) }
            if previous?.isLoading != record.state.isLoading { changed.insert(.loading) }
            if previous?.isReading != record.state.isReading { changed.insert(.readerMode) }
            if !changed.isEmpty {
                extensions.controller.didChangeTabProperties(changed, for: tab)
            }
        }
        if record.id == selectedRuntimeID, previous?.url != record.state.url {
            updateStoreButton()
        }
        onEvent?(.state(id: record.id, record.state))
    }

    private func openExtensionTab(_ record: Record) {
        // Extensions never see private pages.
        guard !record.isPrivate else { return }
        recordOrder.append(record.id)
        guard #available(iOS 18.4,*), let extensions else { return }
        let tab = BrowserWebKitExtensionTab(engine: self, runtimeID: record.id)
        extensionTabsByID[record.id] = tab
        extensions.controller.didOpenTab(tab)
    }

    private func configureStoreButton() {
        var configuration = UIButton.Configuration.filled()
        configuration.cornerStyle = .capsule
        configuration.image = UIImage(systemName: "puzzlepiece.extension.fill")
        configuration.imagePadding = 8
        configuration.contentInsets = .init(top: 12, leading: 18, bottom: 12, trailing: 18)
        configuration.title = String(mobile: "Add to OpenArc")
        storeButton.configuration = configuration
        storeButton.accessibilityIdentifier = "browser.addExtension"
        storeButton.isHidden = true
        storeButton.layer.shadowColor = UIColor.black.cgColor
        storeButton.layer.shadowOpacity = 0.2
        storeButton.layer.shadowRadius = 12
        storeButton.layer.shadowOffset = CGSize(width: 0, height: 4)
        storeButton.translatesAutoresizingMaskIntoConstraints = false
        storeButton.addAction(UIAction { [weak self] _ in self?.installStoreItem() }, for: .touchUpInside)
        hostView.addSubview(storeButton)
        let bottom = storeButton.bottomAnchor.constraint(equalTo: hostView.bottomAnchor, constant: -16)
        storeButtonBottom = bottom
        NSLayoutConstraint.activate([storeButton.centerXAnchor.constraint(equalTo: hostView.centerXAnchor), bottom])
    }

    /// Shows Add to OpenArc over a store page of an extension that is not installed.
    private func updateStoreButton() {
        guard #available(iOS 18.4,*), let extensions else { return }
        let url = selectedRuntimeID.flatMap { records[$0]?.state.url }
        storeItem = extensions.installableItem(for: url)
        storeButton.isHidden = storeItem == nil
        hostView.bringSubviewToFront(storeButton)
    }

    private func installStoreItem() {
        guard #available(iOS 18.4,*), let extensions, let storeItem else { return }
        extensions.install(storeItem, from: storeButton) { [weak self] in self?.updateStoreButton() }
        updateStoreButton()
    }

    private func fail(_ error: Error, webView: WKWebView, navigation: WKNavigation?) {
        guard let record = currentRecord(for: webView, navigation: navigation) else { return }
        cancelHTTPAuthentication(runtimeID: record.id)
        record.state.isLoading = false
        record.state.isOpeningPopup = false
        // A failed provisional load leaves the previous committed document.
        record.isReplacingDialogDocument = false
        let nsError = error as NSError
        // A redirect to another app's address ends the load at the policy
        // check; the app question replaces the error.
        let wentToOtherApp = nsError.domain == "WebKitErrorDomain"
            && nsError.code == Self.frameLoadInterruptedByPolicyChange
            && BrowserMobileOtherAppAddress.matches(nsError.userInfo[NSURLErrorFailingURLErrorKey] as? URL)
        if !(nsError.domain == NSURLErrorDomain && nsError.code == NSURLErrorCancelled), !wentToOtherApp {
            record.state.error = nsError.localizedDescription
            if let failedURL = nsError.userInfo[NSURLErrorFailingURLErrorKey] as? URL,
               Self.isAllowed(failedURL)
            {
                record.state.url = failedURL
                record.retryLoad = .url(failedURL)
            }
            describeCertificate(nsError, record: record)
        }
        refresh(record)
    }

    private func describeCertificate(_ error: NSError, record: Record) {
        let message = record.state.error
        let url = record.state.url
        BrowserMobileCertificateFailure.describe(error) { [weak self, weak record] details in
            guard let self, let record, records[record.id] === record,
                  record.state.error == message, record.state.url == url
            else { return }
            record.state.errorDetails = details
            emit(record)
        }
    }
}

// MARK: WKNavigationDelegate

extension BrowserWebKitEngine {
    /// The Chrome Web Store shows phones only a note that extensions are for
    /// computers; its desktop site lists them, and their pages get Add to
    /// OpenArc.
    static func wantsDesktopSite(_ url: URL?) -> Bool {
        url?.host?.lowercased() == "chromewebstore.google.com"
    }

    /// Sites tell Safari by `Version/… Safari/…` in the user agent. WebKit
    /// leaves both out of an app's, and Google then serves its basic pages.
    static let mobileApplicationName = "Version/\(safariVersion) Mobile/15E148 Safari/604.1"

    /// Safari's desktop user agent on an iPad. WebKit's own for desktop
    /// sites carries no application name.
    static let desktopUserAgent = "Mozilla/5.0 (Macintosh; Intel Mac OS X 10_15_7) AppleWebKit/605.1.15 "
        + "(KHTML, like Gecko) Version/\(safariVersion) Safari/605.1.15"

    private static var safariVersion: String {
        let version = ProcessInfo.processInfo.operatingSystemVersion
        return "\(version.majorVersion).\(version.minorVersion)"
    }

    static func defaultsToDesktopSite(
        idiom: UIUserInterfaceIdiom,
        traits: UITraitCollection?,
        unfolded: Bool = false,
        defaults: UserDefaults = .standard,
    ) -> Bool {
        if idiom == .phone { return unfolded && defaults.bool(forKey: BrowserMobileTabLayout.desktopKey) }
        return idiom == .pad && traits?.horizontalSizeClass != .compact && traits?.verticalSizeClass != .compact
    }

    private func prefersDesktopSite(_ record: Record) -> Bool {
        if let prefersDesktop = record.prefersDesktop {
            return prefersDesktop
        }
        // A page out of any window, such as a tab loading in the background,
        // takes the traits of the app's frontmost window.
        let scene = record.webView?.window?.windowScene
            ?? UIApplication.shared
            .connectedScenes
            .compactMap { $0 as? UIWindowScene }
            .filter { $0.activationState != .unattached }
            .min { $0.activationState.rawValue < $1.activationState.rawValue }
        let size = scene?.screen.bounds.size ?? .zero
        return Self.defaultsToDesktopSite(
            idiom: UIDevice.current.userInterfaceIdiom,
            traits: scene?.traitCollection,
            unfolded: BrowserMobileTabLayout.isDuo && min(size.width, size.height) >= 600,
        )
    }
}

// MARK: WKNavigationDelegate

extension BrowserWebKitEngine: WKNavigationDelegate {
    func webView(
        _ webView: WKWebView,
        didReceive challenge: URLAuthenticationChallenge,
        completionHandler: @escaping @MainActor (URLSession.AuthChallengeDisposition, URLCredential?) -> Void,
    ) {
        requestHTTPAuthentication(in: webView, challenge: challenge, completion: completionHandler)
    }

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        preferences: WKWebpagePreferences,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy, WKWebpagePreferences) -> Void,
    ) {
        let prefersDesktop = record(for: webView).map(prefersDesktopSite) == true
            || Self.wantsDesktopSite(navigationAction.request.url)
        self.webView(webView, decidePolicyFor: navigationAction) { policy in
            if navigationAction.targetFrame?.isMainFrame != false {
                // Loopback servers run on this device, including local development sites, and so do opened files, which
                // WebKit would refuse as not HTTPS.
                let url = navigationAction.request.url
                let isLocal = ["localhost", "127.0.0.1", "[::1]"].contains(url?.host?.lowercased() ?? "")
                    || url?.scheme?.lowercased() == BrowserMobileOpenedFiles.scheme
                if #available(iOS 18.2,*) {
                    preferences.preferredHTTPSNavigationPolicy = !isLocal && BrowserMobilePrivacy
                        .enabled(BrowserMobilePrivacy.https)
                        ? .errorOnFailure
                        : .keepAsRequested
                }
                preferences.preferredContentMode = prefersDesktop ? .desktop : .mobile
                let userAgent = prefersDesktop ? Self.desktopUserAgent : nil
                if webView.customUserAgent != userAgent {
                    webView.customUserAgent = userAgent
                }
            }
            decisionHandler(policy, preferences)
        }
    }

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void,
    ) {
        guard let record = record(for: webView), !isShutDown else {
            decisionHandler(.cancel)
            return
        }
        if navigationAction.targetFrame?.isMainFrame != false {
            record.links.navigate(
                isUserAction: Self.isUserAction(navigationAction),
                isHistory: navigationAction.navigationType == .backForward,
            )
        }
        let scheme = navigationAction.request.url?.scheme?.lowercased()
        let isGeneratedDownload = scheme == "blob" || scheme == "data"
        if navigationAction.shouldPerformDownload, Self.isAllowed(navigationAction) || isGeneratedDownload {
            if record.state.isOpeningPopup {
                // The popup gets a file and no page.
                record.state.isOpeningPopup = false
                emit(record)
            }
            guard let downloads else {
                decisionHandler(.cancel)
                return
            }
            // Generated files are allowed only through WebKit's explicit
            // download intent. Never retain their payload/token in provenance.
            let sourceURL = isGeneratedDownload ? record.committedState?.url : navigationAction.request.url
            actionDownloads.setObject(
                DownloadHandoff(record: record, coordinator: downloads, sourceURL: sourceURL),
                forKey: navigationAction,
            )
            decisionHandler(.download)
            return
        }
        guard Self.isAllowed(navigationAction)
        else {
            let isMainFrame = navigationAction.targetFrame?.isMainFrame != false
            if isMainFrame, record.state.isOpeningPopup {
                // No page of its own comes to the popup.
                record.state.isOpeningPopup = false
                emit(record)
            }
            if isMainFrame, let url = navigationAction.request.url, BrowserMobileOtherAppAddress.matches(url) {
                // The page keeps showing; the address goes to its app.
                decisionHandler(.cancel)
                openInOtherApp(
                    url, from: record, origin: Self.dialogOrigin(navigationAction.sourceFrame),
                    isUserAction: Self.isUserAction(navigationAction),
                )
                return
            }
            if isMainFrame {
                record.state.error = String(
                    mobile: "This link requires an unsupported app or browser page. Open another web address.",
                )
                emit(record)
            }
            decisionHandler(.cancel)
            return
        }
        if !record.isPrivate, navigationAction.targetFrame?.isMainFrame != false,
           navigationAction.request.httpMethod == "GET", let url = navigationAction.request.url,
           url.host != nil, let onPrivateNavigation
        {
            guard !privacy.isReadingAdultList else {
                // Early in a launch, or as the setting turns on.
                privacy.whenAdultListIsRead { [weak self, weak webView] in
                    guard let self, let webView else { return decisionHandler(.cancel) }
                    self.webView(webView, decidePolicyFor: navigationAction, decisionHandler: decisionHandler)
                }
                return
            }
            if privacy.shouldOpenPrivately(url) {
                decisionHandler(.cancel)
                onPrivateNavigation(url)
                // A popup opened only for this site has nothing left to show.
                if record.isPopup, record.committedURL == nil { closeTab(id: record.id) }
                return
            }
        }
        if let frame = navigationAction.targetFrame, frame.isMainFrame {
            BrowserWebKitContentRules.shared.apply(
                to: webView.configuration.userContentController,
                urlString: navigationAction.request.url?.absoluteString,
            )
            record.isReplacingDialogDocument = !Self.isFragmentNavigation(
                from: record.dialogDocumentURL, to: navigationAction.request.url,
            )
            if record.isReplacingDialogDocument, selectedRuntimeID == record.id {
                dismissFindInPage()
            }
            if record.isReplacingDialogDocument {
                record.allowsPageMetadata = false
            }
            if !record.isReplacingDialogDocument {
                record.dialogDocumentURL = navigationAction.request.url
                if record.isRestoringDownloadedDocument {
                    record.isRestoringDownloadedDocument = false
                    record.allowsPageMetadata = true
                }
            }
            cancelJavaScriptDialog(runtimeID: record.id, byPage: true)
            cancelHTTPAuthentication(runtimeID: record.id)
        }
        // On a plain allow, WebKit hands a main-frame navigation to another
        // site to the app that claims it. Only a tap or another app's link may
        // leave that way, with the redirects after it, and never from
        // Incognito, with the setting off or with a form's fields. After a
        // server's redirect `webView.url` is where that leads already.
        let mayOpenApp = !record.isPrivate && navigationAction.request.httpMethod == "GET"
            && opensLinksInApps()
            && BrowserMobileAppLinksSetting.mayOpenInApp(
                navigationAction.request.url, from: record.committedURL ?? record.openerURL,
                isUserAction: record.links.mayOpenInApp(navigationAction.request.url),
                isMainFrame: navigationAction.targetFrame?.isMainFrame != false,
            )
        let isNewTab = record.committedURL == nil
        guard mayOpenApp, isNewTab || record.links.received != nil, let url = navigationAction.request.url else {
            decisionHandler(mayOpenApp ? .allow : Self.allowWithoutTryingAppLink)
            return
        }
        // WebKit offers no app what an address the browser itself loaded leads
        // to, and does not tell when it leaves a new tab empty.
        UIApplication.shared.open(url, options: [.universalLinksOnly: true]) { [weak self, weak record] isOpened in
            decisionHandler(isOpened ? .cancel : Self.allowWithoutTryingAppLink)
            guard isOpened, let self, let record else { return }
            record.links.leave()
            if isNewTab { closeTab(id: record.id) }
        }
    }

    func webView(
        _ webView: WKWebView,
        decidePolicyFor navigationResponse: WKNavigationResponse,
        decisionHandler: @escaping @MainActor (WKNavigationResponsePolicy) -> Void,
    ) {
        guard let record = record(for: webView), !isShutDown else {
            decisionHandler(.cancel)
            return
        }
        let disposition = (navigationResponse.response as? HTTPURLResponse)?
            .value(forHTTPHeaderField: "Content-Disposition")?
            .split(separator: ";", maxSplits: 1)
            .first?
            .trimmingCharacters(in: .whitespacesAndNewlines)
            .lowercased()
        guard navigationResponse.isForMainFrame,
              disposition == "attachment" || !navigationResponse.canShowMIMEType
        else {
            decisionHandler(.allow)
            return
        }
        preservePageAfterDownloadConversion(record)
        guard let downloads else {
            decisionHandler(.cancel)
            return
        }
        responseDownloads.setObject(
            DownloadHandoff(record: record, coordinator: downloads, sourceURL: navigationResponse.response.url),
            forKey: navigationResponse,
        )
        decisionHandler(.download)
    }

    func webView(_ webView: WKWebView, navigationAction: WKNavigationAction, didBecome download: WKDownload) {
        let handoff = actionDownloads.object(forKey: navigationAction)
        actionDownloads.removeObject(forKey: navigationAction)
        adoptDownload(download, handoff: handoff, webView: webView)
    }

    func webView(_ webView: WKWebView, navigationResponse: WKNavigationResponse, didBecome download: WKDownload) {
        let handoff = responseDownloads.object(forKey: navigationResponse)
        responseDownloads.removeObject(forKey: navigationResponse)
        adoptDownload(download, handoff: handoff, webView: webView)
    }

    func webView(_ webView: WKWebView, didStartProvisionalNavigation navigation: WKNavigation?) {
        guard let record = record(for: webView), let navigation else { return }
        if let generation = record.navigationGenerations.object(forKey: navigation) {
            guard generation.intValue == record.generation else { return }
        } else {
            // Links/forms and WebKit-created popups have no load() return value.
            record.generation += 1
            record.navigationGenerations.setObject(NSNumber(value: record.generation), forKey: navigation)
            record.currentNavigation = navigation
            // The error goes and the document under it shows again, so the
            // failed address, never this document's, goes too.
            if record.state.error != nil {
                record.state.url = record.committedState?.url ?? Self.blankURL
            }
        }
        cancelJavaScriptDialog(runtimeID: record.id, byPage: true)
        cancelHTTPAuthentication(runtimeID: record.id)
        record.isRestoringDownloadedDocument = false
        record.allowsPageMetadata = false
        record.hasStartedCurrentNavigation = true
        record.state.isLoading = true
        record.state.error = nil
        record.state.progress = 0
        refresh(record)
    }

    func webView(_ webView: WKWebView, didReceiveServerRedirectForProvisionalNavigation navigation: WKNavigation?) {
        guard let record = currentRecord(for: webView, navigation: navigation) else { return }
        // Preserve the requested URL until this navigation commits.
        refresh(record)
    }

    func webView(_ webView: WKWebView, didCommit navigation: WKNavigation?) {
        guard let record = currentRecord(for: webView, navigation: navigation) else { return }
        record.hasCommittedDialogDocument = true
        record.isReplacingDialogDocument = false
        record.dialogDocumentURL = webView.url
        record.allowsPageMetadata = true
        if case .url = record.retryLoad, let url = webView.url {
            record.retryLoad = .url(url)
        }
        record.hasAppliedTextZoom = false
        applyTextZoom(record)
        // A new document starts as itself: no reader, no translation, no
        // header pinned until its script finds one. The same page loaded
        // again (pull to refresh, Reload) keeps its header's color until its
        // script reports, so the bar above does not flash the theme color.
        if webView.url == nil || webView.url != record.committedURL {
            record.state.topColor = nil
            record.state.bottomColor = nil
        }
        record.state.edgeColor = nil
        record.endsInFrame = false
        record.committedURL = webView.url
        record.awaitsDarkColors = !Self.adaptiveDarkModeSource.isEmpty
            && webView.url.map { BrowserSiteDarkMode.shared.showsDark(forURLString: $0.absoluteString) } == true
        record.takesPinch = false
        record.state.isOpeningPopup = false
        record.state.canRead = false
        record.state.isReading = false
        record.state.isTranslated = false
        refresh(record)
    }

    func webView(_ webView: WKWebView, didFinish navigation: WKNavigation?) {
        guard let record = currentRecord(for: webView, navigation: navigation) else { return }
        record.allowsPageMetadata = true
        record.state.isLoading = false
        record.state.progress = 1
        refresh(record)
        endWaitWithoutDarkMode(record)
        checkReaderable(record, webView: webView)
    }

    func webView(_ webView: WKWebView, didFail navigation: WKNavigation?, withError error: Error) {
        fail(error, webView: webView, navigation: navigation)
    }

    func webView(_ webView: WKWebView, didFailProvisionalNavigation navigation: WKNavigation?, withError error: Error) {
        fail(error, webView: webView, navigation: navigation)
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        guard let record = record(for: webView) else { return }
        record.generation += 1
        record.hasCommittedDialogDocument = false
        record.isRestoringDownloadedDocument = false
        record.isReplacingDialogDocument = false
        record.dialogDocumentURL = nil
        cancelJavaScriptDialog(runtimeID: record.id)
        cancelHTTPAuthentication(runtimeID: record.id)
        record.allowsPageMetadata = false
        record.hasStartedCurrentNavigation = false
        record.state.isLoading = false
        record.state.isOpeningPopup = false
        // iOS ends the processes of pages out of sight to free memory. Such a
        // page keeps its title and loads again when it shows; one in sight
        // loads again at once, unless it has just done so and failed again.
        let now = DispatchTime.now()
        let failedAgain = record.lastTerminationReload
            .map { $0.elapsed(until: now) < terminationRetryInterval } ?? false
        if failedAgain, isShown(record) {
            record.needsReloadAfterTermination = false
            record.state.error = String(mobile: "The page stopped responding. Tap Reload to try again.")
            emit(record)
            return
        }
        record.needsReloadAfterTermination = true
        emit(record)
        reloadShownPageAfterTermination()
    }

    /// Whether the page is the one on screen in a window the person is using.
    private func isShown(_ record: Record) -> Bool {
        guard !isShutDown, selectedRuntimeID == record.id, let webView = record.webView,
              mountedWebView === webView, let window = webView.window
        else { return false }
        return !window.isHidden && window.windowScene?.activationState == .foregroundActive
    }

    /// Loads the page on screen again if its process ended while it was away.
    private func reloadShownPageAfterTermination() {
        guard let id = selectedRuntimeID, let record = records[id], record.needsReloadAfterTermination,
              isShown(record), let webView = record.webView
        else { return }
        record.needsReloadAfterTermination = false
        record.lastTerminationReload = .now()
        if loadPopupAgain(record) { return }
        switch record.retryLoad {
        case .html(let html, let baseURL):
            loadHTMLString(html, baseURL: baseURL, id: id)
        case .url(let url):
            // Reloading keeps the page's place in its history.
            if webView.url != nil {
                begin(record, url: record.state.url ?? url) { webView.reload() }
            } else {
                navigate(record: record, url: record.state.url ?? url)
            }
        }
    }
}

// MARK: WKUIDelegate

extension BrowserWebKitEngine: WKUIDelegate {
    func webView(
        _ webView: WKWebView,
        runJavaScriptAlertPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor () -> Void,
    ) {
        requestJavaScriptDialog(in: webView, kind: .alert, message: message, origin: Self.dialogOrigin(frame)) { _ in
            completionHandler()
        }
    }

    func webView(
        _ webView: WKWebView,
        runJavaScriptConfirmPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor (Bool) -> Void,
    ) {
        requestJavaScriptDialog(in: webView, kind: .confirm, message: message, origin: Self.dialogOrigin(frame)) {
            response in
            if case .accept = response {
                completionHandler(true)
            } else {
                completionHandler(false)
            }
        }
    }

    func webView(
        _ webView: WKWebView,
        runJavaScriptTextInputPanelWithPrompt prompt: String,
        defaultText: String?,
        initiatedByFrame frame: WKFrameInfo,
        completionHandler: @escaping @MainActor (String?) -> Void,
    ) {
        requestJavaScriptDialog(
            in: webView, kind: .prompt(defaultText: defaultText), message: prompt, origin: Self.dialogOrigin(frame),
        ) { response in
            switch response {
            case .accept(let text): completionHandler(text ?? "")
            case .cancel: completionHandler(nil)
            }
        }
    }

    func webView(
        _ webView: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures _: WKWindowFeatures,
    ) -> WKWebView? {
        guard let record = record(for: webView), navigationAction.targetFrame == nil,
              Self.isUserAction(navigationAction)
              || BrowserMobileContentBlocking.opensWindows(onPage: webView.url?.absoluteString) else { return nil }
        if let url = navigationAction.request.url, BrowserMobileOtherAppAddress.matches(url) {
            // No tab for an address only another app opens.
            openInOtherApp(
                url, from: record, origin: Self.dialogOrigin(navigationAction.sourceFrame),
                isUserAction: Self.isUserAction(navigationAction),
            )
            return nil
        }
        return adoptPopup(configuration: configuration, url: navigationAction.request.url, openerID: record.id)
    }

    func webViewDidClose(_ webView: WKWebView) {
        guard let record = record(for: webView) else { return }
        closeTab(id: record.id)
    }

    /// A link's menu: open it here or in another tab, copy or share it, under
    /// a live preview of the page. Other elements keep WebKit's menu.
    func webView(
        _ webView: WKWebView,
        contextMenuConfigurationForElement elementInfo: WKContextMenuElementInfo,
        completionHandler: @escaping @MainActor (UIContextMenuConfiguration?) -> Void,
    ) {
        guard record(for: webView) != nil, let url = elementInfo.linkURL, Self.isAllowed(url) else {
            completionHandler(UIContextMenuConfiguration(identifier: nil, previewProvider: nil) { suggested in
                UIMenu(children: suggested)
            })
            return
        }
        // The tab's settings, so the preview has the same cookies and blocker.
        // The page starts loading as the press begins, so the preview
        // already shows it when it lifts out of the link.
        let previewController = LinkPreviewController(
            url: url, configuration: webView.configuration,
            prefersDesktop: record(for: webView).map(prefersDesktopSite) == true || Self.wantsDesktopSite(url),
        )
        previewController.loadViewIfNeeded()
        let preview: UIContextMenuContentPreviewProvider = { previewController }
        completionHandler(
            UIContextMenuConfiguration(identifier: nil, previewProvider: preview) { [
                weak self,
                weak webView,
            ] _ in
                let open = UIAction(
                    title: String(mobile: "Open Link"), image: UIImage(systemName: "safari"),
                ) { _ in webView?.load(URLRequest(url: url)) }
                let newTab = UIAction(
                    title: String(mobile: "Open in New Tab"),
                    image: UIImage(systemName: "plus.square.on.square"),
                ) { _ in self?.openInNewTab(url, preview: previewController.webView) }
                let background = UIAction(
                    title: String(mobile: "Open in Background Tab"),
                    image: UIImage(systemName: "square.badge.plus"),
                ) { _ in self?.onEvent?(.openInNewTab(url, inBackground: true)) }
                let copy = UIAction(
                    title: String(mobile: "Copy Link"), image: UIImage(systemName: "link"),
                ) { _ in UIPasteboard.general.url = url }
                let share = UIAction(
                    title: String(mobile: "Share Link"), image: UIImage(systemName: "paperplane"),
                ) { _ in
                    guard let webView, var presenter = webView.window?.rootViewController else { return }
                    while let presented = presenter.presentedViewController {
                        presenter = presented
                    }
                    let sheet = UIActivityViewController(activityItems: [url], applicationActivities: nil)
                    sheet.popoverPresentationController?.sourceView = webView
                    sheet.popoverPresentationController?.sourceRect = CGRect(
                        x: webView.bounds.midX, y: webView.bounds.midY, width: 1, height: 1,
                    )
                    presenter.present(sheet, animated: true)
                }
                return UIMenu(title: Self.menuTitle(for: url), children: [open, newTab, background, copy, share])
            },
        )
    }

    /// A tap on the link's preview opens the link here.
    func webView(
        _ webView: WKWebView,
        contextMenuForElement elementInfo: WKContextMenuElementInfo,
        willCommitWithAnimator animator: any UIContextMenuInteractionCommitAnimating,
    ) {
        guard let url = elementInfo.linkURL, Self.isAllowed(url) else { return }
        animator.addCompletion { [weak webView] in webView?.load(URLRequest(url: url)) }
    }

    /// The link without its scheme, sign-in name and `www.`, as the menu's title. The system shows a title whole,
    /// however long, so it is cut to about two lines: to the start of the address, or to the end of a site's name too
    /// long for the menu, which tells whose it is.
    static func menuTitle(for url: URL) -> String {
        let length = 44
        let link = url.absoluteString
        // A name and password before an `@` can look like a site.
        let start = link.range(
            of: #"^https?://([^/?#\\]*@)?(www\.)?"#, options: [.regularExpression, .caseInsensitive],
        )
        let address = link[(start?.upperBound ?? link.startIndex)...]
        guard address.count > length else { return String(address) }
        let host = address.prefix { !"/?#".contains($0) }
        if start != nil, host.count >= length {
            return "…" + host.suffix(length - 1)
        }
        return address.prefix(length - 1) + "…"
    }
}
