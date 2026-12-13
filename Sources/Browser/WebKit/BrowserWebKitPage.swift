// BrowserWebKitPage.swift

import AppKit
import Combine
import CryptoKit
import WebKit

// MARK: - BrowserWebKitPageDelegate

/// What a WebKit page tells the tab controller. Every call is on the main thread.
@MainActor @objc protocol BrowserWebKitPageDelegate: AnyObject {
    func webKitPageDidChangeTitle(_ page: BrowserWebKitPage)
    func webKitPageDidChangeURL(_ page: BrowserWebKitPage)
    func webKitPageDidChangeLoading(_ page: BrowserWebKitPage)
    func webKitPageDidChangeNavigationState(_ page: BrowserWebKitPage)
    func webKitPage(_ page: BrowserWebKitPage, didChangeFaviconURLString urlString: String?)
    /// A page opened a window; the new page must use `configuration`. Nil refuses it.
    func webKitPage(
        _ page: BrowserWebKitPage,
        createPageWith configuration: WKWebViewConfiguration,
        urlString: String,
        inBackground: Bool,
    ) -> BrowserWebKitPage?
    /// A Command-click or middle click: the link opens in a new tab, in the background.
    func webKitPage(_ page: BrowserWebKitPage, openURLStringInNewTab urlString: String, inBackground: Bool)
    /// A clicked link of the page that goes to Peek instead (a pinned tab's link to another site, when Settings say
    /// so); true when the delegate took it.
    @objc optional func webKitPage(_ page: BrowserWebKitPage, peeksLinkToURLString urlString: String) -> Bool
    func webKitPageDidRequestClose(_ page: BrowserWebKitPage)
    /// `securityLevel` may have changed: the page loaded insecure content.
    @objc optional func webKitPageDidChangeSecurityState(_ page: BrowserWebKitPage)
    func webKitPage(
        _ page: BrowserWebKitPage,
        didChangeMediaAudible audible: Bool,
        playing: Bool,
        paused: Bool,
        video: Bool,
        title: String,
    )
    func webKitPage(_ page: BrowserWebKitPage, didChangeFullscreen fullscreen: Bool)
    func webKitPage(_ page: BrowserWebKitPage, didChangeCaptureVideo video: Bool, audio: Bool)
    /// A find counted `count` matches; `activeOrdinal` is the selected one, counted from 1, or 0.
    func webKitPage(_ page: BrowserWebKitPage, didFindMatches count: Int, activeOrdinal: Int)
    func webKitPageDidBecomeFocused(_ page: BrowserWebKitPage)
    /// A download the page started, in the dictionary `BrowserChromePageDelegate` reports downloads in. The page
    /// may be closed by then.
    func webKitPage(_ page: BrowserWebKitPage?, didUpdateDownload info: [String: Any])
    @objc optional var privateDownloadHandler: (([String: Any]) -> Void)? { get }
}

// MARK: - BrowserWebKitPage

/// One tab's page in WebKit, for sites that play protected video with FairPlay.
/// Each profile keeps its own persistent website data; a private window keeps none.
@MainActor @objc final class BrowserWebKitPage: NSObject {
    /// `window.print()` posts here: WKWebView has no public delegate call for it.
    static let printMessageName = "openArcPrint"

    /// Each frame's Adaptive Dark Mode says here that it started, so a change reaches every frame.
    fileprivate static let adaptiveDarkModeMessageName = "openArcAdaptiveDarkMode"

    // MARK: Private

    private static let mediaMessageName = "openArcMedia"
    /// Adaptive Dark Mode's world: the page sees its styles, not its globals.
    private static let adaptiveDarkModeWorld = WKContentWorld.world(name: "OpenArcAdaptiveDarkMode")

    /// Hands `window.print()` to the app, which shows the same print panel as File › Print.
    private static let printScript = """
    (() => {
      'use strict';
      if (window.top !== window) return;
      const print = function () { try { window.webkit.messageHandlers.\(
          printMessageName
      ).postMessage(null); } catch (e) {} };
      Object.defineProperty(window, 'print', { value: print, configurable: true, writable: true });
    })();
    """

    private static let ephemeralStore = WKWebsiteDataStore.nonPersistent()

    private static let findSelector = NSSelectorFromString("_findString:options:maxCount:")
    private static let setFindDelegateSelector = NSSelectorFromString("_setFindDelegate:")
    /// `_WKFindOptions`.
    private static let findCaseInsensitive: UInt = 1 << 0
    private static let findBackwards: UInt = 1 << 3
    private static let findWrapAround: UInt = 1 << 4
    private static let findDetermineMatchIndex: UInt = 1 << 9
    /// WebKit counts up to this many matches; past it, the bar shows this many.
    private static let findMaxCount: UInt = 1000
    /// Where find keeps the match it selected, out of the page's sight.
    private static let findWorld = WKContentWorld.world(name: "OpenArcFind")

    private static var dataStores = [UUID: WKWebsiteDataStore]()

    /// The version WebKit pages name in their user agent, as Safari does, so
    /// sites serve them what they serve Safari.
    private static let safariApplicationName: String = {
        let safari = Bundle(path: "/Applications/Safari.app")
        let version = safari?.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String
            ?? ProcessInfo.processInfo.operatingSystemVersion.majorVersion.description + ".0"
        return "Version/\(version) Safari/605.1.15"
    }()

    /// The isolated world of `@inject-into content` scripts: their own globals, the page's DOM.
    private static let userScriptsWorld = WKContentWorld.world(name: "OpenArcUserScripts")

    // MARK: Internal

    @objc weak var delegate: BrowserWebKitPageDelegate?

    fileprivate private(set) var downloadProfileKey: String?

    private let webView: BrowserWebKitWebView
    private let mediaToken: String
    private var observations = [NSKeyValueObservation]()
    private var mediaVolume = 1.0
    private var isClosed = false
    /// The query find steps through, its case, and the number that tells it from earlier ones.
    private var findSession: (text: String, matchCase: Bool, id: Int)?
    private var lastFindSessionID = 0
    /// The selected match, counted from 1, or 0.
    private var findOrdinal = 0
    /// Finds sent to WebKit whose result has not come back, oldest first.
    private var pendingFinds = [(text: String, step: BrowserWebKitFindStep, session: Int)]()
    /// Changes when find stops, so a find still waiting for its script is dropped.
    private var findGeneration = 0
    /// The `view-source:` address whose page this page shows now, loaded from the source the page fetched.
    private var sourceAddress: String?
    private var boostsObservation: AnyCancellable?
    private var userScriptsObservation: AnyCancellable?
    private var contentRulesObservation: AnyCancellable?
    private var darkModeObservation: (any NSObjectProtocol)?
    /// The frames other than the main one whose Adaptive Dark Mode started in the current document.
    private var adaptiveDarkModeFrames = [WKFrameInfo]()
    /// Whether the page runs Boosts and userscripts: a private page does not.
    private let runsBoosts: Bool
    /// The profile's extensions, which run in this page.
    private weak var extensionHost: BrowserWebKitPageExtensions?

    @objc var view: NSView { webView }

    @objc var title: String { webView.title ?? "" }

    @objc var urlString: String { webView.url?.absoluteString ?? "" }

    @objc var isLoading: Bool { webView.isLoading }

    @objc var canGoBack: Bool { webView.canGoBack }

    @objc var canGoForward: Bool { webView.canGoForward }

    @objc var isFullscreen: Bool {
        webView.fullscreenState == .inFullscreen || webView.fullscreenState == .enteringFullscreen
    }

    /// Chromium's zoom level: 0 is 100 %, each step is 20 %.
    @objc var zoomLevel: Double {
        get { log(Double(webView.pageZoom)) / log(1.2) }
        set { webView.pageZoom = CGFloat(pow(1.2, newValue)) }
    }

    /// Past and next pages, oldest first, with the current page's index.
    @objc var navigationEntries: [[String: String]] {
        let list = webView.backForwardList
        let items = list.backList + [list.currentItem].compactMap(\.self) + list.forwardList
        return items.map { ["url": $0.url.absoluteString, "title": $0.title ?? ""] }
    }

    @objc var currentNavigationIndex: Int { webView.backForwardList.backList.count }

    /// The certificates of the page's connection, leaf first, as DER.
    @objc var certificateChain: [Data] {
        guard let trust = webView.serverTrust,
              let chain = SecTrustCopyCertificateChain(trust) as? [SecCertificate] else { return [] }
        return chain.map { SecCertificateCopyData($0) as Data }
    }

    /// The page's connection in Chromium's security_state::SecurityLevel numbers, as the Chrome engine reports it:
    /// 3 https with only secure content, 6 plain http or https with insecure content, 0 anything else. WebKit loads
    /// no page whose certificate fails, so it never reports a certificate error (5).
    @objc var securityLevel: Int {
        switch webView.url?.scheme?.lowercased() {
        case "https":
            // The trust object belongs to the last committed page, not necessarily the pending URL.
            guard !webView.isLoading, webView.serverTrust != nil else { return 0 }
            return webView.hasOnlySecureContent ? 3 : 6
        case "http": return 6
        default: return 0
        }
    }

    /// Whether the page keeps no website data.
    var isEphemeral: Bool { !webView.configuration.websiteDataStore.isPersistent }

    /// The web view extensions inject into.
    var extensionWebView: WKWebView { webView }

    /// A page of its own, with the profile's data store and extensions. A
    /// private page runs only the extensions allowed in incognito.
    @objc convenience init(profileKey: String?, ephemeral: Bool) {
        let configuration = Self.configuration(
            dataStore: ephemeral ? Self.ephemeralStore : Self.dataStore(forProfileKey: profileKey ?? ""),
        )
        if #available(macOS 15.4, *), let profileKey, !profileKey.isEmpty {
            configuration.webExtensionController = BrowserWebKitExtensionHost.host(forProfileKey: profileKey).controller
        }
        self.init(configuration: configuration)
        self.downloadProfileKey = profileKey
    }

    /// A page with WebKit's configuration for a window another page opened.
    @objc init(configuration: WKWebViewConfiguration) {
        let mediaToken = "__openArcMedia" + UUID().uuidString.replacingOccurrences(of: "-", with: "")
        self.mediaToken = mediaToken
        // A popup's configuration carries its opener's controller, whose scripts and messages are the opener's: this
        // page gets its own, or each page's next documents would run the other's media observer and Boosts.
        let controller = WKUserContentController()
        configuration.userContentController = controller
        // Incognito pages, whose store keeps nothing, run no boosts.
        let runsBoosts = configuration.websiteDataStore.isPersistent
        self.runsBoosts = runsBoosts
        Self.installUserScripts(
            in: controller,
            mediaToken: mediaToken,
            allowsProtocolHandlers: runsBoosts,
            boosts: runsBoosts ? BrowserBoostCatalog.shared.boosts : [],
            userScripts: runsBoosts ? BrowserUserScripts.shared.scripts : [],
        )
        configuration.applicationNameForUserAgent = Self.safariApplicationName
        self.webView = BrowserWebKitWebView(frame: .zero, configuration: configuration)
        super.init()
        // Later documents run the new boosts; the window restyles or reloads the open one.
        self.boostsObservation = BrowserBoostCatalog.shared.changes.sink { [weak self] change in
            guard let self, runsBoosts else { return }
            reinstallUserScripts(boosts: change.new)
        }
        // The person's userscripts, from the next document on.
        self.userScriptsObservation = BrowserUserScripts.shared.changes.sink { [weak self] scripts in
            guard let self, runsBoosts else { return }
            reinstallUserScripts(userScripts: scripts)
        }
        // The blocker's lists for the site in the tab; a new page picks them as it navigates.
        BrowserWebKitContentRules.shared.apply(to: controller, urlString: nil)
        self.contentRulesObservation = BrowserWebKitContentRules.shared.changes.sink { [weak self] in
            guard let self else { return }
            BrowserWebKitContentRules.shared.apply(
                to: webView.configuration.userContentController,
                urlString: webView.url?.absoluteString,
            )
        }
        controller.add(BrowserWebKitMessageProxy(page: self), name: Self.mediaMessageName)
        controller.add(BrowserWebKitMessageProxy(page: self), name: Self.printMessageName)
        controller.add(
            BrowserWebKitMessageProxy(page: self),
            contentWorld: Self.adaptiveDarkModeWorld,
            name: Self.adaptiveDarkModeMessageName,
        )
        // Adaptive Dark Mode, its sites or the appearance changed: later documents start with the new state; the
        // chrome model turns the open one through `Emulation.setAutoDarkModeOverride`.
        self.darkModeObservation = NotificationCenter.default.addObserver(
            forName: BrowserSiteDarkMode.didChange,
            object: nil,
            queue: .main,
        ) { [weak self] _ in
            MainActor.assumeIsolated { self?.reinstallUserScripts() }
        }
        webView.page = self
        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.allowsBackForwardNavigationGestures = true
        webView.allowsMagnification = true
        if #available(macOS 13.3, *) {
            webView.isInspectable = true
        } else {
            // Before macOS 13.3 the inspector follows WebKit's developer extras preference.
            webView.configuration.preferences.setValue(true, forKey: "developerExtrasEnabled")
        }
        observe()
        // A popup's configuration carries its opener's controller.
        if #available(macOS 15.4, *) {
            self.extensionHost = BrowserWebKitExtensionHost.host(for: configuration.webExtensionController)
            extensionHost?.register(self)
        }
    }

    /// A UUID made from the profile's data path, the same on every launch.
    static func storeIdentifier(forProfileKey profileKey: String) -> UUID {
        var bytes = Array(SHA256.hash(data: Data("openarc.webkit.\(profileKey)".utf8)).prefix(16))
        bytes[6] = (bytes[6] & 0x0F) | 0x50
        bytes[8] = (bytes[8] & 0x3F) | 0x80
        return UUID(uuid: (
            bytes[0], bytes[1], bytes[2], bytes[3], bytes[4], bytes[5], bytes[6], bytes[7],
            bytes[8], bytes[9], bytes[10], bytes[11], bytes[12], bytes[13], bytes[14], bytes[15],
        ))
    }

    /// Sets cookies another browser's profile gave into the profile's WebKit store, as the Chrome engine's import does
    /// into Chromium's. Returns how many cookies were valid; the store takes them a moment later.
    static func importCookies(_ cookies: [BrowserImportedCookie], profileKey: String?, ephemeral: Bool) -> Int {
        let incoming = cookies.compactMap { cookie -> HTTPCookie? in
            let sameSite: BrowserChromiumCookie.SameSite =
                switch cookie.sameSite {
                case 0: .none
                case 1: .lax
                case 2: .strict
                default: .unspecified
                }
            return BrowserChromiumCookie(
                name: cookie.name,
                value: cookie.value,
                domain: cookie.host,
                path: cookie.path,
                isSecure: cookie.isSecure,
                isHTTPOnly: cookie.isHTTPOnly,
                expires: cookie.expires == 0 ? nil : cookie.expires,
                sameSite: sameSite,
            ).httpCookie()
        }
        let store = (ephemeral ? ephemeralStore : dataStore(forProfileKey: profileKey ?? "")).httpCookieStore
        Task { @MainActor in
            for cookie in incoming {
                await store.setCookie(cookie)
            }
        }
        return incoming.count
    }

    /// `Runtime.evaluate`'s answer for WebKit's result: the value, or the exception's message.
    static func devToolsEvaluationJSON(_ result: Result<Any, any Error>) -> String? {
        let answer: [String: Any]
        switch result {
        case .success(let value):
            let jsonValue: Any =
                switch value {
                case is NSNull: NSNull()
                case _ where JSONSerialization.isValidJSONObject([value]): value
                default: String(describing: value)
                }
            answer = ["result": ["type": jsonType(of: jsonValue), "value": jsonValue]]
        case .failure(let error):
            let message = (error as NSError).userInfo["WKJavaScriptExceptionMessage"] as? String
                ?? error.localizedDescription
            answer = ["exceptionDetails": ["text": message, "exception": ["description": message]]]
        }
        return (try? JSONSerialization.data(withJSONObject: answer)).flatMap { String(data: $0, encoding: .utf8) }
    }

    /// Adaptive Dark Mode in its own world, then the media observer and the boosts' scripts, all at document start
    /// in every frame; then the person's userscripts, each when and where its header asks.
    private static func installUserScripts(
        in controller: WKUserContentController,
        mediaToken: String,
        allowsProtocolHandlers: Bool,
        boosts: [BrowserBoost],
        userScripts: [CoreUserScript],
    ) {
        controller.removeAllUserScripts()
        let darkMode = BrowserSiteDarkMode.shared
        if darkMode.isEnabled {
            controller.addUserScript(WKUserScript(
                source: BrowserPageToolsScript.adaptiveDarkMode
                    + "\n;\nwindow.__openArcAdaptiveDarkMode.boot(\(darkMode.bootConfiguration()));",
                injectionTime: .atDocumentStart,
                forMainFrameOnly: false,
                in: adaptiveDarkModeWorld,
            ))
        }
        if allowsProtocolHandlers {
            controller.addUserScript(WKUserScript(
                source: BrowserProtocolHandlers.pageScript,
                injectionTime: .atDocumentStart,
                forMainFrameOnly: true,
            ))
        }
        let ownScripts = [mediaObserverScript(token: mediaToken), printScript]
        for source in ownScripts + BrowserBoostScript.webKitUserScripts(for: boosts) {
            controller.addUserScript(WKUserScript(
                source: source,
                injectionTime: .atDocumentStart,
                forMainFrameOnly: false,
            ))
        }
        for script in userScripts {
            controller.addUserScript(WKUserScript(
                source: script.webkitSource,
                injectionTime: script.webkitAtDocumentStart ? .atDocumentStart : .atDocumentEnd,
                forMainFrameOnly: script.mainFrameOnly,
                in: script.isolatedWorld ? userScriptsWorld : .page,
            ))
        }
    }

    private static func dataStore(forProfileKey profileKey: String) -> WKWebsiteDataStore {
        let identifier = storeIdentifier(forProfileKey: profileKey)
        if let store = dataStores[identifier] {
            return store
        }
        // macOS 13 keeps one persistent store per app: another profile's pages get their own store for this run, so
        // they never share its cookies, and sign in again after a restart.
        let store =
            if #available(macOS 14.0, *) {
                WKWebsiteDataStore(forIdentifier: identifier)
            } else {
                WKWebsiteDataStore.nonPersistent()
            }
        dataStores[identifier] = store
        return store
    }

    private static func configuration(dataStore: WKWebsiteDataStore) -> WKWebViewConfiguration {
        let configuration = WKWebViewConfiguration()
        configuration.websiteDataStore = dataStore
        configuration.mediaTypesRequiringUserActionForPlayback = []
        configuration.allowsAirPlayForMediaPlayback = true
        configuration.preferences.isElementFullscreenEnabled = true
        configuration.preferences.isFraudulentWebsiteWarningEnabled = true
        configuration.preferences.javaScriptCanOpenWindowsAutomatically = false
        configuration.defaultWebpagePreferences.preferredContentMode = .desktop
        // WKWebView on the Mac turns Picture in Picture off unless asked; without it no video supports the mode, and
        // View › Open Picture in Picture and `requestPictureInPicture()` fail.
        if configuration.preferences.responds(to: NSSelectorFromString("_setAllowsPictureInPictureMediaPlayback:")) {
            configuration.preferences.setValue(true, forKey: "allowsPictureInPictureMediaPlayback")
        }
        // Without Chromium, WebKit serves the app's own pages too. A popup's configuration is a copy of its opener's,
        // handlers included.
        if BrowserUsesWebKitEngine() != 0 {
            for scheme in BrowserWebKitInternalPages.schemes {
                configuration.setURLSchemeHandler(BrowserWebKitInternalPages.shared, forURLScheme: scheme)
            }
        }
        return configuration
    }

    /// Reports the page's media to the sidebar, as the Chromium pages' observer
    /// does, and answers the sidebar's controls through a property only this
    /// app knows the name of.
    private static func mediaObserverScript(token: String) -> String {
        """
        (() => {
          'use strict';
          if (window.top !== window) return;
          const post = (state) => { try { window.webkit.messageHandlers.\(
              mediaMessageName
          ).postMessage(state); } catch (e) {} };
          const proto = HTMLMediaElement.prototype;
          const nativePlay = proto.play;
          const tracked = new Set();
          const attached = new WeakSet();
          let volume = 1;
          let last = '';
          let timer = 0;
          const actions = new Map();
          const session = navigator.mediaSession;
          if (session && typeof session.setActionHandler === 'function') {
            const nativeSet = session.setActionHandler;
            session.setActionHandler = function (action, handler) {
              if (handler) actions.set(action, handler); else actions.delete(action);
              return nativeSet.call(this, action, handler);
            };
          }
          function evaluate() {
            let playing = false, paused = false, audible = false, video = false;
            for (const media of tracked) {
              // Media taken out of the page goes once stopped; media never in it (`new Audio()`) stays.
              if (media.isConnected) attached.add(media);
              else if (media.paused && attached.has(media)) { tracked.delete(media); continue; }
              if (!media.paused && !media.ended) {
                playing = true;
                audible = audible || (!media.muted && media.volume > 0);
                video = video || (media instanceof HTMLVideoElement && media.videoWidth > 0);
              } else if (!media.ended && media.currentTime > 0) {
                paused = true;
              }
            }
            const metadata = session && session.metadata;
            const state = [audible, playing, paused && !playing, video, metadata && metadata.title ? String(metadata.title) : ''];
            const key = JSON.stringify(state);
            if (key !== last) { last = key; post(state); }
            clearTimeout(timer);
            timer = playing ? setTimeout(evaluate, 1000) : 0;
          }
          function track(media) {
            if (!(media instanceof HTMLMediaElement)) return;
            if (!tracked.has(media)) {
              tracked.add(media);
              for (const type of ['play', 'playing', 'pause', 'ended', 'volumechange', 'emptied']) media.addEventListener(type, () => queueMicrotask(evaluate));
              if (volume !== 1) media.volume = Math.min(1, media.volume * volume);
            }
            queueMicrotask(evaluate);
          }
          proto.play = function () { track(this); return nativePlay.apply(this, arguments); };
          addEventListener('play', (event) => track(event.target), true);
          addEventListener('playing', (event) => track(event.target), true);
          Object.defineProperty(window, '\(token)', { value: (action, argument) => {
            if (action === 'volume') {
              volume = argument;
              for (const media of tracked) media.volume = Math.min(1, argument);
              return;
            }
            const handler = actions.get(action);
            if (handler) { handler({ action }); return; }
            for (const media of tracked) {
              if (action === 'pause' && !media.paused) media.pause();
              if (action === 'play' && media.paused && media.currentTime > 0) nativePlay.call(media).catch(() => {});
            }
          } });
        })();
        """
    }

    private static func text(of value: Any?) -> String? {
        switch value {
        case let string as String: string
        case let number as NSNumber: number.stringValue
        case nil, is NSNull: nil
        default:
            (try? JSONSerialization.data(withJSONObject: value as Any, options: [.fragmentsAllowed]))
                .flatMap { String(data: $0, encoding: .utf8) }
        }
    }

    private static func jsonString(_ string: String) -> String? {
        (try? JSONSerialization.data(withJSONObject: string, options: [.fragmentsAllowed]))
            .flatMap { String(data: $0, encoding: .utf8) }
    }

    private static func pngData(_ image: NSImage) -> Data? {
        guard let cgImage = image.cgImage(forProposedRect: nil, context: nil, hints: nil) else { return nil }
        return NSBitmapImageRep(cgImage: cgImage).representation(using: .png, properties: [:])
    }

    private static func jsonType(of value: Any) -> String {
        switch value {
        case is NSNull: "object"
        case let number as NSNumber: CFGetTypeID(number) == CFBooleanGetTypeID() ? "boolean" : "number"
        case is String: "string"
        default: "object"
        }
    }

    /// Before a find: a step selects the match the previous find of `session` selected again and answers true
    /// (true with nothing to select when that match kept no range); a new query, or a step whose match is gone,
    /// as after a navigation, clears the selection so WebKit starts at the top, and answers false.
    private static func findSelectionScript(session: Int, starts: Bool) -> String {
        """
        (() => {
          const kept = window.__openArcFindMatch, selection = getSelection();
          if (!\(starts) && kept && kept.session === \(session)) {
            if (!kept.range) return true;
            if (kept.range.startContainer.isConnected && !kept.range.collapsed) {
              selection.removeAllRanges();
              selection.addRange(kept.range);
              return true;
            }
          }
          window.__openArcFindMatch = { session: \(session), range: null };
          selection.removeAllRanges();
          return false;
        })()
        """
    }

    /// After a find of `session` selected a match: keeps it, unless a later query already took the place. A
    /// match this document's selection does not show as text, in another frame, a shadow tree or a field, keeps
    /// no range: WebKit's selection stays on it.
    private static func findKeepScript(session: Int) -> String {
        """
        (() => {
          const kept = window.__openArcFindMatch;
          if (kept && kept.session > \(session)) return;
          const selection = getSelection();
          const range = selection.rangeCount ? selection.getRangeAt(0) : null;
          const text = range && !range.collapsed && range.startContainer.nodeType === Node.TEXT_NODE
            && range.endContainer.nodeType === Node.TEXT_NODE;
          window.__openArcFindMatch = { session: \(session), range: text ? range.cloneRange() : null };
        })()
        """
    }

    /// An extension asked for a link in a new tab.
    func openInNewTab(url: URL, inBackground: Bool) {
        delegate?.webKitPage(self, openURLStringInNewTab: url.absoluteString, inBackground: inBackground)
    }

    /// An extension asked to close the page's tab.
    func requestCloseForExtension() {
        delegate?.webKitPageDidRequestClose(self)
    }

    @objc func load(urlString: String) {
        guard let url = URL(string: urlString) else { return }
        if url.isFileURL {
            webView.loadFileURL(url, allowingReadAccessTo: url.deletingLastPathComponent())
        } else {
            webView.load(URLRequest(url: url))
        }
    }

    /// Adds Chromium's cookies, as `BrowserTabController` reads them, to this
    /// page's store, keeping the ones the store has. Calls back on the main thread.
    @objc func addChromiumCookies(_ cookies: [[String: Any]], completion: @escaping @MainActor () -> Void) {
        let incoming = cookies.compactMap { BrowserChromiumCookie(dictionary: $0)?.httpCookie() }
        guard !incoming.isEmpty else {
            completion()
            return
        }
        let store = webView.configuration.websiteDataStore.httpCookieStore
        Task { @MainActor in
            let added = await BrowserEngineCookieTransfer.cookiesToAdd(incoming, existing: store.allCookies())
            for cookie in added {
                await store.setCookie(cookie)
            }
            protectedVideoLog.info("Copied \(added.count) of \(incoming.count) cookies to WebKit")
            completion()
        }
    }

    @objc func goBack() { webView.goBack() }
    @objc func goForward() { webView.goForward() }

    @objc func go(toHistoryOffset offset: Int) {
        if let item = webView.backForwardList.item(at: offset) {
            webView.go(to: item)
        }
    }

    @objc func reload(ignoringCache: Bool) {
        if ignoringCache {
            webView.reloadFromOrigin()
        } else {
            webView.reload()
        }
    }

    @objc func stopLoading() { webView.stopLoading() }

    @objc func focus() {
        webView.window?.makeFirstResponder(webView)
    }

    @objc func evaluate(_ script: String, completion: @escaping @MainActor (String?) -> Void) {
        webView.evaluateJavaScript(script) { value, _ in
            completion(Self.text(of: value))
        }
    }

    /// The DevTools protocol methods the agent CLI needs from a WebKit page, answered as Chromium answers them:
    /// `Runtime.evaluate`, whose expression runs in the page's global scope with a returned promise awaited, and
    /// `Page.captureScreenshot` of the visible page as PNG. Other methods answer nil, as a page without DevTools
    /// does.
    @objc func executeDevToolsMethod(
        _ method: String,
        params paramsJSON: String,
        completion: @escaping @MainActor (String?) -> Void,
    ) {
        if method == "Page.captureScreenshot" {
            capturePicture { png in
                let answer = png.map { ["data": $0.base64EncodedString()] }
                completion(answer.flatMap { try? JSONSerialization.data(withJSONObject: $0) }
                    .flatMap { String(data: $0, encoding: .utf8) })
            }
            return
        }
        if method == "Emulation.setEmulatedMedia" {
            // WebKit pages follow the app's appearance, so `prefers-color-scheme` is dark with it already.
            completion("{}")
            return
        }
        if method == "Emulation.setAutoDarkModeOverride" {
            let params = paramsJSON.data(using: .utf8).flatMap { try? JSONSerialization.jsonObject(with: $0) }
            setAdaptiveDarkMode((params as? [String: Any])?["enabled"] as? Bool ?? false)
            completion("{}")
            return
        }
        guard method == "Runtime.evaluate",
              let data = paramsJSON.data(using: .utf8),
              let params = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any],
              let expression = params["expression"] as? String
        else {
            completion(nil)
            return
        }
        webView.callAsyncJavaScript(
            "return await (0, eval)(__openArcExpression);",
            arguments: ["__openArcExpression": expression],
            in: nil,
            in: .page,
        ) { result in
            completion(Self.devToolsEvaluationJSON(result))
        }
    }

    /// WebKit's private find also counts the matches; the public call only says whether one was found. The
    /// index WebKit reports with the count is a counter it moves by one per find and resets only when nothing
    /// matches or its find UI hides, not when the query changes; while the selection is out of view or a caret,
    /// it takes the index of the first match after a selected range, or 0 for a caret. So it drifts from the
    /// selected match as a query is typed, after the bar reopens, and from a selection made before the find.
    /// The page counts the steps itself instead: a new query starts from no selection, so WebKit selects the
    /// first match (the last going back), and a step first selects the match the previous find selected.
    @objc func find(_ text: String, forward: Bool, matchCase: Bool) {
        guard !text.isEmpty else { return }
        let setDelegate = Self.setFindDelegateSelector
        if webView.responds(to: Self.findSelector), webView.responds(to: setDelegate) {
            _ = webView.perform(setDelegate, with: self)
            let starts = findSession.map { $0.text != text || $0.matchCase != matchCase } ?? true
            if starts {
                lastFindSessionID += 1
                findSession = (text, matchCase, lastFindSessionID)
            }
            let session = lastFindSessionID
            let generation = findGeneration
            // Every find waits for its script, so finds reach WebKit in the order they were asked for.
            webView.evaluateJavaScript(
                Self.findSelectionScript(session: session, starts: starts),
                in: nil,
                in: Self.findWorld,
            ) { [weak self] result in
                guard let self, !isClosed, generation == findGeneration else { return }
                // The script answers whether the previous match is selected again; without an answer a step trusts
                // the selection WebKit left.
                let steps = (try? result.get()) as? Bool ?? !starts
                pendingFinds.append((text, steps ? .step(forward: forward) : .start(forward: forward), session))
                sendFind(text, forward: forward, matchCase: matchCase)
            }
            return
        }
        let configuration = WKFindConfiguration()
        configuration.backwards = !forward
        configuration.caseSensitive = matchCase
        configuration.wraps = true
        webView.find(text, configuration: configuration) { [weak self] result in
            guard let self else { return }
            let found = result.matchFound ? 1 : 0
            delegate?.webKitPage(self, didFindMatches: found, activeOrdinal: found)
        }
    }

    /// `_WKFindDelegate`: the matches of `_findString:options:maxCount:`. The index is WebKit's counter, which
    /// `find` explains; the page's own count of steps names the selected match.
    @objc(_webView:didFindMatches:forString:withMatchIndex:)
    func webViewDidFindMatches(_: WKWebView, matches: UInt, for string: String, matchIndex _: Int) {
        guard let find = takePendingFind(for: string) else { return }
        let count = Int(min(matches, Self.findMaxCount))
        findOrdinal = find.step.ordinal(after: findOrdinal, count: count)
        webView.evaluateJavaScript(Self.findKeepScript(session: find.session), in: nil, in: Self.findWorld) { _ in }
        // Past the most WebKit counts, a step can land on a match the bar does not count.
        delegate?.webKitPage(self, didFindMatches: count, activeOrdinal: matches > Self.findMaxCount ? 0 : findOrdinal)
    }

    @objc(_webView:didFailToFindString:) func webViewDidFailToFind(_: WKWebView, string: String) {
        guard let find = takePendingFind(for: string) else { return }
        // WebKit clears the selection when nothing matches, so the next find of this query starts over.
        if findSession?.id == find.session {
            findSession = nil
        }
        findOrdinal = 0
        delegate?.webKitPage(self, didFindMatches: 0, activeOrdinal: 0)
    }

    @objc func stopFinding() {
        findGeneration += 1
        findSession = nil
        pendingFinds.removeAll()
        findOrdinal = 0
        webView.evaluateJavaScript("getSelection().removeAllRanges()", completionHandler: nil)
    }

    @objc func setAudioMuted(_ muted: Bool) {
        // `_setPageMuted:` takes _WKMediaMutedState, whose audio bit is 1.
        let selector = NSSelectorFromString("_setPageMuted:")
        guard webView.responds(to: selector), let method = webView.method(for: selector) else { return }
        typealias SetMuted = @convention(c) (AnyObject, Selector, Int) -> Void
        unsafeBitCast(method, to: SetMuted.self)(webView, selector, muted ? 1 : 0)
    }

    @objc func setMediaVolume(_ volume: Double) {
        mediaVolume = volume
        webView.evaluateJavaScript("window.\(mediaToken)?.('volume', \(volume))", completionHandler: nil)
    }

    /// play, pause, previoustrack or nexttrack.
    @objc func controlMedia(_ action: String) {
        guard let argument = Self.jsonString(action) else { return }
        webView.evaluateJavaScript("window.\(mediaToken)?.(\(argument))", completionHandler: nil)
    }

    @objc func togglePictureInPicture() {
        webView.evaluateJavaScript(
            """
            (() => { const v = [...document.querySelectorAll('video')].find((e) => !e.paused) || document.querySelector('video');
            if (v && v.webkitSupportsPresentationMode && v.webkitSupportsPresentationMode('picture-in-picture'))
            v.webkitSetPresentationMode(v.webkitPresentationMode === 'picture-in-picture' ? 'inline' : 'picture-in-picture'); })()
            """,
            completionHandler: nil,
        )
    }

    @objc func exitFullscreen() {
        webView.evaluateJavaScript("document.fullscreenElement && document.exitFullscreen()", completionHandler: nil)
    }

    @objc func selectedText(completion: @escaping @MainActor (String?) -> Void) {
        evaluate("getSelection().toString()", completion: completion)
    }

    @objc func capturePicture(completion: @escaping @MainActor (Data?) -> Void) {
        webView.takeSnapshot(with: nil) { image, _ in
            completion(image.flatMap(Self.pngData))
        }
    }

    /// The whole page at most `maximumPixelWidth` pixels wide, scaled by WebKit, for the tab switcher.
    @objc func capturePreview(maximumPixelWidth: CGFloat, completion: @escaping @MainActor (Data?) -> Void) {
        let configuration = WKSnapshotConfiguration()
        let scale = webView.window?.backingScaleFactor ?? 2
        configuration.snapshotWidth = NSNumber(value: Double(min(webView.bounds.width, maximumPixelWidth / scale)))
        webView.takeSnapshot(with: configuration) { image, _ in
            completion(image.flatMap(Self.pngData))
        }
    }

    /// The part of the page in `fraction` of its view, y downward.
    @objc func capturePicture(fraction: CGRect, completion: @escaping @MainActor (Data?) -> Void) {
        let bounds = webView.bounds
        let configuration = WKSnapshotConfiguration()
        configuration.rect = CGRect(
            x: bounds.width * fraction.minX,
            y: bounds.height * fraction.minY,
            width: bounds.width * fraction.width,
            height: bounds.height * fraction.height,
        )
        webView.takeSnapshot(with: configuration) { image, _ in
            completion(image.flatMap(Self.pngData))
        }
    }

    @objc func print() {
        guard let window = webView.window else { return }
        let operation = webView.printOperation(with: NSPrintInfo.shared)
        operation.view?.frame = webView.bounds
        operation.runModal(for: window, delegate: nil, didRun: nil, contextInfo: nil)
    }

    /// Stops the page for good: media, scripts and pending loads.
    @objc func close() {
        guard !isClosed else { return }
        isClosed = true
        extensionHost?.unregister(self)
        observations.removeAll()
        boostsObservation = nil
        userScriptsObservation = nil
        darkModeObservation.map(NotificationCenter.default.removeObserver)
        darkModeObservation = nil
        adaptiveDarkModeFrames.removeAll()
        webView.stopLoading()
        webView.pauseAllMediaPlayback(completionHandler: nil)
        webView.configuration.userContentController.removeAllScriptMessageHandlers()
        webView.navigationDelegate = nil
        webView.uiDelegate = nil
        if webView.responds(to: Self.setFindDelegateSelector) {
            _ = webView.perform(Self.setFindDelegateSelector, with: nil)
        }
        webView.removeFromSuperview()
        webView.loadHTMLString("", baseURL: nil)
    }

    // MARK: Fileprivate

    /// A frame's Adaptive Dark Mode started: a new main document forgets the old document's frames.
    fileprivate func adaptiveDarkModeStarted(in frame: WKFrameInfo) {
        if frame.isMainFrame {
            adaptiveDarkModeFrames.removeAll()
        } else if adaptiveDarkModeFrames.count < 64 {
            adaptiveDarkModeFrames.append(frame)
        }
    }

    fileprivate func receiveMediaMessage(_ body: Any) {
        guard let values = body as? [Any], values.count == 5 else { return }
        delegate?.webKitPage(
            self,
            didChangeMediaAudible: values[0] as? Bool ?? false,
            playing: values[1] as? Bool ?? false,
            paused: values[2] as? Bool ?? false,
            video: values[3] as? Bool ?? false,
            title: values[4] as? String ?? "",
        )
    }

    fileprivate func webViewDidBecomeFirstResponder() {
        extensionHost?.focus(self)
        delegate?.webKitPageDidBecomeFocused(self)
    }

    private func sendFind(_ text: String, forward: Bool, matchCase: Bool) {
        guard let method = webView.method(for: Self.findSelector) else { return }
        var options = Self.findWrapAround | Self.findDetermineMatchIndex
        if !forward {
            options |= Self.findBackwards
        }
        if !matchCase {
            options |= Self.findCaseInsensitive
        }
        typealias Find = @convention(c) (AnyObject, Selector, NSString, UInt, UInt) -> Void
        unsafeBitCast(method, to: Find.self)(webView, Self.findSelector, text as NSString, options, Self.findMaxCount)
    }

    /// The oldest find still waiting whose query is `text`, with the ones before it, whose results WebKit
    /// never sent.
    private func takePendingFind(for text: String) -> (text: String, step: BrowserWebKitFindStep, session: Int)? {
        guard let index = pendingFinds.firstIndex(where: { $0.text == text }) else { return nil }
        let find = pendingFinds[index]
        pendingFinds.removeFirst(index + 1)
        return find
    }

    /// The scripts for the next documents, with the Boosts and userscripts given or the current ones.
    private func reinstallUserScripts(boosts: [BrowserBoost]? = nil, userScripts: [CoreUserScript]? = nil) {
        guard !isClosed else { return }
        Self.installUserScripts(
            in: webView.configuration.userContentController,
            mediaToken: mediaToken,
            allowsProtocolHandlers: runsBoosts,
            boosts: runsBoosts ? boosts ?? BrowserBoostCatalog.shared.boosts : [],
            userScripts: runsBoosts ? userScripts ?? BrowserUserScripts.shared.scripts : [],
        )
    }

    // MARK: Adaptive Dark Mode

    /// Turns Adaptive Dark Mode on or off in the shown document: the main frame, which gets the script if it did
    /// not start with it, and each frame that started with it.
    private func setAdaptiveDarkMode(_ on: Bool) {
        let world = Self.adaptiveDarkModeWorld
        webView.evaluateJavaScript(BrowserPageToolsScript.setAdaptiveDarkMode(on), in: nil, in: world) { _ in }
        let call = "window.__openArcAdaptiveDarkMode && window.__openArcAdaptiveDarkMode.set(\(on))"
        for frame in adaptiveDarkModeFrames {
            webView.evaluateJavaScript(call, in: frame, in: world) { _ in }
        }
    }

    private func observe() {
        observations = [
            webView.observe(\.title, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated {
                    self.map {
                        $0.extensionHost?.pageDidChange($0, .title)
                        $0.delegate?.webKitPageDidChangeTitle($0)
                    }
                }
            },
            webView.observe(\.url, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated {
                    self.map {
                        $0.extensionHost?.pageDidChange($0, .url)
                        $0.delegate?.webKitPageDidChangeURL($0)
                    }
                }
            },
            webView.observe(\.isLoading, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated {
                    self.map {
                        $0.extensionHost?.pageDidChange($0, .loading)
                        $0.delegate?.webKitPageDidChangeLoading($0)
                    }
                }
            },
            webView.observe(\.serverTrust, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated { self.map { $0.delegate?.webKitPageDidChangeSecurityState?($0) } }
            },
            webView.observe(\.hasOnlySecureContent, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated { self.map { $0.delegate?.webKitPageDidChangeSecurityState?($0) } }
            },
            webView.observe(\.canGoBack, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated { self.map { $0.delegate?.webKitPageDidChangeNavigationState($0) } }
            },
            webView.observe(\.canGoForward, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated { self.map { $0.delegate?.webKitPageDidChangeNavigationState($0) } }
            },
            webView.observe(\.fullscreenState, options: [.new]) { [weak self] _, _ in
                MainActor
                    .assumeIsolated { self.map { $0.delegate?.webKitPage($0, didChangeFullscreen: $0.isFullscreen) } }
            },
            webView.observe(\.cameraCaptureState, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.reportCapture() }
            },
            webView.observe(\.microphoneCaptureState, options: [.new]) { [weak self] _, _ in
                MainActor.assumeIsolated { self?.reportCapture() }
            },
        ]
    }

    private func reportCapture() {
        delegate?.webKitPage(
            self,
            didChangeCaptureVideo: webView.cameraCaptureState == .active,
            audio: webView.microphoneCaptureState == .active,
        )
    }

    private func reportFavicon() {
        let script = """
        (() => { const link = [...document.querySelectorAll('link[rel~="icon" i]')].pop();
        return link ? link.href : new URL('/favicon.ico', location.href).href; })()
        """
        evaluate(script) { [weak self] urlString in
            guard let self, !isClosed else { return }
            delegate?.webKitPage(self, didChangeFaviconURLString: urlString)
        }
    }
}

// MARK: WKNavigationDelegate

extension BrowserWebKitPage: WKNavigationDelegate {
    func webView(
        _: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void,
    ) {
        decisionHandler(policy(for: navigationAction))
    }

    func webView(
        _: WKWebView,
        decidePolicyFor navigationResponse: WKNavigationResponse,
        decisionHandler: @escaping @MainActor (WKNavigationResponsePolicy) -> Void,
    ) {
        decisionHandler(navigationResponse.canShowMIMEType || !navigationResponse.isForMainFrame ? .allow : .download)
    }

    private func policy(for navigationAction: WKNavigationAction) -> WKNavigationActionPolicy {
        let request = navigationAction.request
        guard let url = request.url else { return .cancel }
        let scheme = url.scheme?.lowercased() ?? ""
        // View Source: WebKit has no source page of its own, so the page shows the source text itself.
        if scheme == "view-source" {
            if url.absoluteString == sourceAddress {
                return .allow
            }
            if navigationAction.targetFrame?.isMainFrame != false {
                showSource(of: url)
            }
            return .cancel
        }
        // Consume even malformed and private share links here. A system handoff would lose their source window.
        if scheme == BrowserShareLink.scheme, url.host?.lowercased() == BrowserShareLink.host {
            if BrowserShareLink.canOpenFromPage(
                isPrivate: isEphemeral, clicked: navigationAction.navigationType == .linkActivated,
                mainFrame: navigationAction.sourceFrame.isMainFrame,
                targetMainFrame: navigationAction.targetFrame?.isMainFrame,
            ), !isClosed, let window = webView.window, BrowserShareLink.id(from: url) != nil {
                NotificationCenter.default.post(
                    name: BrowserShareLinkEvents.open,
                    object: window,
                    userInfo: [BrowserShareLinkEvents.urlKey: url.absoluteString],
                )
            }
            return .cancel
        }
        let servesInternalPages = BrowserUsesWebKitEngine() != 0 && BrowserWebKitInternalPages.schemes.contains(scheme)
        // A page's registerProtocolHandler call, handed over by its page script.
        if scheme == "openarc", url.host?.lowercased() == "protocol-handler" {
            if !isEphemeral {
                _ = BrowserProtocolHandlers.takeHandoff(url.absoluteString)
            }
            return .cancel
        }
        if !["http", "https", "about", "blob", "data", "file", "javascript"].contains(scheme), !servesInternalPages {
            // Another app's link, such as mailto: or an app's own scheme; a site the person chose for the scheme
            // takes it first.
            if navigationAction.navigationType == .linkActivated || navigationAction.targetFrame?.isMainFrame != false {
                let privatePage: ((URL) -> Void)? = isEphemeral
                    ? { [weak self] target in self?.openInNewTab(url: target, inBackground: false) }
                    : nil
                if !BrowserProtocolHandlers.shared.openWithHandler(url.absoluteString, privatePage: privatePage) {
                    NSWorkspace.shared.open(url)
                }
            }
            return .cancel
        }
        if navigationAction.targetFrame?.isMainFrame == true {
            BrowserWebKitContentRules.shared.apply(
                to: webView.configuration.userContentController,
                urlString: url.absoluteString,
            )
        }
        // A Command- or middle click opens a tab; the first load of a window the page opened (a context menu's Open
        // Link in New Window carries its click) stays in that window.
        if navigationAction.navigationType == .linkActivated, navigationAction.targetFrame?.isMainFrame != false,
           webView.backForwardList.currentItem != nil
        {
            let flags = navigationAction.modifierFlags
            if flags.contains(.command) || navigationAction.buttonNumber == 2 {
                delegate?.webKitPage(
                    self,
                    openURLStringInNewTab: url.absoluteString,
                    inBackground: !flags.contains(.shift),
                )
                return .cancel
            }
            // A pinned tab's link to another site opens in Peek when Settings say so, the tab keeping its page.
            if navigationAction.targetFrame?.isMainFrame != false,
               delegate?.webKitPage?(self, peeksLinkToURLString: url.absoluteString) == true
            {
                return .cancel
            }
        }
        return navigationAction.shouldPerformDownload ? .download : .allow
    }

    /// Fetches the source of the page `view-source:<address>` names and shows it as text at that address.
    private func showSource(of url: URL) {
        let address = url.absoluteString
        guard let inner = URL(string: String(address.dropFirst("view-source:".count))),
              ["http", "https"].contains(inner.scheme?.lowercased() ?? "")
        else { return }
        Task { @MainActor [weak self] in
            let text: String
            do {
                let (data, _) = try await URLSession.shared.data(from: inner)
                text = String(data: data, encoding: .utf8) ?? String(decoding: data, as: UTF8.self)
            } catch {
                text = error.localizedDescription
            }
            guard let self, !isClosed else { return }
            let escape = { (value: String) in
                value.replacingOccurrences(of: "&", with: "&amp;")
                    .replacingOccurrences(of: "<", with: "&lt;")
                    .replacingOccurrences(of: ">", with: "&gt;")
            }
            let html = """
            <!doctype html><meta charset="utf-8"><title>\(escape(address))</title>\
            <meta name="color-scheme" content="light dark">\
            <pre style="white-space: pre-wrap; word-break: break-all; font: 12px ui-monospace, monospace; \
            margin: 8px">\(escape(text))</pre>
            """
            sourceAddress = address
            webView.loadSimulatedRequest(URLRequest(url: url), responseHTML: html)
        }
    }

    func webView(_: WKWebView, navigationAction _: WKNavigationAction, didBecome download: WKDownload) {
        BrowserWebKitDownloads.shared.start(download, page: self)
    }

    func webView(_: WKWebView, navigationResponse _: WKNavigationResponse, didBecome download: WKDownload) {
        BrowserWebKitDownloads.shared.start(download, page: self)
    }

    func webView(_: WKWebView, didFinish _: WKNavigation!) {
        reportFavicon()
    }

    func webViewWebContentProcessDidTerminate(_ webView: WKWebView) {
        guard !isClosed else { return }
        webView.reload()
    }
}

// MARK: WKUIDelegate

extension BrowserWebKitPage: WKUIDelegate {
    func webView(
        _: WKWebView,
        createWebViewWith configuration: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures _: WKWindowFeatures,
    ) -> WKWebView? {
        let urlString = navigationAction.request.url?.absoluteString ?? ""
        let background = navigationAction.modifierFlags.contains(.command) &&
            !navigationAction.modifierFlags.contains(.shift)
        let opened = delegate?.webKitPage(
            self,
            createPageWith: configuration,
            urlString: urlString,
            inBackground: background,
        )
        opened?.downloadProfileKey = downloadProfileKey
        return opened?.webView
    }

    func webViewDidClose(_: WKWebView) {
        delegate?.webKitPageDidRequestClose(self)
    }

    func webView(
        _: WKWebView,
        runJavaScriptAlertPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
    ) async {
        _ = await presentDialog(message: message, frame: frame, buttons: [BrowserStrings.webKitDialogOK], field: nil)
    }

    func webView(
        _: WKWebView,
        runJavaScriptConfirmPanelWithMessage message: String,
        initiatedByFrame frame: WKFrameInfo,
    ) async -> Bool {
        let answer = await presentDialog(
            message: message,
            frame: frame,
            buttons: [BrowserStrings.webKitDialogOK, BrowserStrings.webKitDialogCancel],
            field: nil,
        )
        return answer.button == .alertFirstButtonReturn
    }

    func webView(
        _: WKWebView,
        runJavaScriptTextInputPanelWithPrompt prompt: String,
        defaultText: String?,
        initiatedByFrame frame: WKFrameInfo,
    ) async -> String? {
        let answer = await presentDialog(
            message: prompt,
            frame: frame,
            buttons: [BrowserStrings.webKitDialogOK, BrowserStrings.webKitDialogCancel],
            field: defaultText ?? "",
        )
        return answer.button == .alertFirstButtonReturn ? answer.text : nil
    }

    func webView(
        _: WKWebView,
        runOpenPanelWith parameters: WKOpenPanelParameters,
        initiatedByFrame _: WKFrameInfo,
    ) async -> [URL]? {
        let panel = NSOpenPanel()
        panel.allowsMultipleSelection = parameters.allowsMultipleSelection
        panel.canChooseDirectories = parameters.allowsDirectories
        panel.canChooseFiles = true
        guard let window = webView.window else {
            return panel.runModal() == .OK ? panel.urls : nil
        }
        let response = await panel.beginSheetModal(for: window)
        return response == .OK ? panel.urls : nil
    }

    private func presentDialog(
        message: String,
        frame: WKFrameInfo,
        buttons: [String],
        field: String?,
    ) async -> (button: NSApplication.ModalResponse, text: String) {
        let alert = NSAlert()
        alert.messageText = frame.securityOrigin.host.isEmpty
            ? BrowserStrings.webKitDialogTitle
            : frame.securityOrigin.host
        alert.informativeText = message
        for title in buttons {
            alert.addButton(withTitle: title)
        }
        var input: NSTextField?
        if let field {
            let textField = NSTextField(string: field)
            textField.frame = NSRect(x: 0, y: 0, width: 260, height: 24)
            alert.accessoryView = textField
            input = textField
        }
        guard let window = webView.window else {
            let response = alert.runModal()
            return (response, input?.stringValue ?? "")
        }
        let response = await alert.beginSheetModal(for: window)
        return (response, input?.stringValue ?? "")
    }
}

// MARK: - BrowserWebKitWebView

/// Tells its page when it takes the keyboard, so a click in a Split View pane focuses it.
final class BrowserWebKitWebView: WKWebView {
    override var undoManager: UndoManager? { pageUndoManager }

    weak var page: BrowserWebKitPage?

    /// Text edits in the page undo on their own. The window's manager holds tab actions and never groups by
    /// event, and WebKit registers an edit outside any group, which that manager refuses with an exception.
    private let pageUndoManager = UndoManager()

    override func becomeFirstResponder() -> Bool {
        let accepted = super.becomeFirstResponder()
        if accepted {
            page?.webViewDidBecomeFirstResponder()
        }
        return accepted
    }
}

// MARK: - BrowserWebKitMessageProxy

/// Holds the page weakly: WebKit keeps its message handlers alive.
private final class BrowserWebKitMessageProxy: NSObject, WKScriptMessageHandler {
    // MARK: Private

    private weak var page: BrowserWebKitPage?

    init(page: BrowserWebKitPage) {
        self.page = page
    }

    // MARK: Internal

    func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) {
        MainActor.assumeIsolated {
            if message.name == BrowserWebKitPage.adaptiveDarkModeMessageName {
                // "settled" says a change reached the page's elements; the Mac reads nothing back.
                if message.body as? String == "ready" {
                    page?.adaptiveDarkModeStarted(in: message.frameInfo)
                }
                return
            }
            guard message.frameInfo.isMainFrame else { return }
            if message.name == BrowserWebKitPage.printMessageName {
                page?.print()
            } else {
                page?.receiveMediaMessage(message.body)
            }
        }
    }
}

// MARK: - BrowserWebKitDownloads

/// Saves files WebKit pages download into the download folder, under a name not yet taken, and reports them to
/// the tab controller of the page that started them, which lists them with Chromium's downloads.
@MainActor @objc final class BrowserWebKitDownloads: NSObject, WKDownloadDelegate {
    // MARK: Private

    @MainActor private final class Tracked {
        let id: String
        weak var page: BrowserWebKitPage?
        // A download may outlive its page, including a popup which closes immediately.
        let profileKey: String?
        weak var delegate: BrowserWebKitPageDelegate?
        let privateDownloadHandler: (([String: Any]) -> Void)?
        var urlString = ""
        var fileName = ""
        var destination: URL?
        var progressObservation: NSKeyValueObservation?
        var lastBytes: Int64 = 0
        var lastReport = Date()
        var speed: Int64 = 0

        init(id: String, page: BrowserWebKitPage, delegate: BrowserWebKitPageDelegate?) {
            self.id = id
            self.page = page
            self.profileKey = page.downloadProfileKey
            self.delegate = delegate
            self.privateDownloadHandler = page.isEphemeral ? delegate?.privateDownloadHandler ?? nil : nil
        }
    }

    // MARK: Internal

    @objc static let shared = BrowserWebKitDownloads()

    private var downloads = [ObjectIdentifier: Tracked]()
    private var byID = [String: WKDownload]()
    private var nextID = 0

    /// Takes over a download a page started.
    func start(_ download: WKDownload, page: BrowserWebKitPage) {
        nextID += 1
        let tracked = Tracked(id: "webkit-\(nextID)", page: page, delegate: page.delegate)
        tracked.urlString = download.originalRequest?.url?.absoluteString ?? ""
        downloads[ObjectIdentifier(download)] = tracked
        byID[tracked.id] = download
        download.delegate = self
        tracked.progressObservation = download.progress.observe(\.completedUnitCount) { [weak self] _, _ in
            MainActor.assumeIsolated { self?.report(download, state: "inProgress") }
        }
    }

    /// Stops a download `start` took over; false for an ID this object never gave.
    @objc(cancelWithID:) @discardableResult func cancel(id: String) -> Bool {
        guard let download = byID[id] else { return false }
        download.cancel { _ in }
        report(download, state: "canceled")
        forget(download)
        return true
    }

    func download(
        _ download: WKDownload,
        decideDestinationUsing _: URLResponse,
        suggestedFilename: String,
        completionHandler: @escaping @MainActor (URL?) -> Void,
    ) {
        guard let tracked = downloads[ObjectIdentifier(download)] else {
            completionHandler(nil)
            return
        }
        let destination = destination(suggestedFilename: suggestedFilename, profileKey: tracked.profileKey)
        tracked.destination = destination
        tracked.fileName = destination?.lastPathComponent ?? suggestedFilename
        completionHandler(destination)
        report(download, state: "inProgress", initial: true)
    }

    func downloadDidFinish(_ download: WKDownload) {
        report(download, state: "completed")
        forget(download)
    }

    func download(_ download: WKDownload, didFailWithError _: any Error, resumeData _: Data?) {
        report(download, state: "interrupted")
        forget(download)
    }

    private func report(_ download: WKDownload, state: String, initial: Bool = false) {
        guard let tracked = downloads[ObjectIdentifier(download)] else { return }
        let received = download.progress.completedUnitCount
        let total = download.progress.totalUnitCount
        let now = Date()
        let elapsed = now.timeIntervalSince(tracked.lastReport)
        if elapsed >= 0.5 {
            tracked.speed = Int64(Double(max(0, received - tracked.lastBytes)) / elapsed)
            tracked.lastBytes = received
            tracked.lastReport = now
        } else if !initial, state == "inProgress", received != total {
            // KVO fires for every chunk; the list needs a few updates a second.
            return
        }
        let info: [String: Any] = [
            "id": tracked.id,
            "fileName": tracked.fileName,
            "url": tracked.urlString,
            "fullPath": tracked.destination?.path ?? "",
            "receivedBytes": NSNumber(value: received),
            "totalBytes": NSNumber(value: max(total, 0)),
            "currentSpeed": NSNumber(value: state == "inProgress" ? tracked.speed : 0),
            "state": state,
        ]
        if let handler = tracked.privateDownloadHandler, tracked.page?.delegate == nil || tracked.delegate == nil {
            handler(info)
        } else {
            tracked.delegate?.webKitPage(tracked.page, didUpdateDownload: info)
        }
    }

    private func forget(_ download: WKDownload) {
        guard let tracked = downloads.removeValue(forKey: ObjectIdentifier(download)) else { return }
        tracked.progressObservation = nil
        byID[tracked.id] = nil
    }

    private func destination(suggestedFilename: String, profileKey: String?) -> URL? {
        let path = BrowserDownloadLocation.directoryPath(forProfilePath: profileKey)
        let folder = URL(fileURLWithPath: path, isDirectory: true)
        let name = suggestedFilename.isEmpty ? "download" : suggestedFilename
        let base = (name as NSString).deletingPathExtension
        let pathExtension = (name as NSString).pathExtension
        var candidate = folder.appendingPathComponent(name)
        var index = 1
        while FileManager.default.fileExists(atPath: candidate.path) {
            let numbered = pathExtension.isEmpty ? "\(base) (\(index))" : "\(base) (\(index)).\(pathExtension)"
            candidate = folder.appendingPathComponent(numbered)
            index += 1
        }
        return candidate
    }
}
