// BrowserChatHTMLView.swift

import AppKit
import WebKit

// MARK: - BrowserChatHTMLDocument

/// The page `show_html` gives the chat, made safe to show inline: a content security policy that lets it reach no
/// network but a few script CDNs and images, colors for both appearances, and no margin of its own.
enum BrowserChatHTMLDocument {
    /// Where its scripts, styles and fonts may come from.
    static let allowedSources = [
        "https://cdn.jsdelivr.net",
        "https://unpkg.com",
        "https://cdnjs.cloudflare.com",
    ]

    static var contentSecurityPolicy: String {
        let sources = allowedSources.joined(separator: " ")
        return [
            "default-src 'none'",
            "script-src 'unsafe-inline' 'unsafe-eval' \(sources)",
            "style-src 'unsafe-inline' \(sources) https://fonts.googleapis.com",
            "font-src data: \(sources) https://fonts.gstatic.com",
            "img-src data: blob: https:",
            "media-src data: blob:",
            "connect-src 'none'",
            "frame-src 'none'",
            "form-action 'none'",
            "base-uri 'none'",
        ].joined(separator: "; ")
    }

    /// `html` with the policy and base styles first in its head; a fragment becomes the body of a whole document.
    static func prepared(_ html: String) -> String {
        let head = """
        <meta charset="utf-8">
        <meta http-equiv="Content-Security-Policy" content="\(contentSecurityPolicy)">
        <meta name="color-scheme" content="light dark">
        <style>html,body{margin:0;background:transparent;font:13px -apple-system,system-ui,sans-serif;color:CanvasText}body{padding:4px 12px 12px}</style>
        """
        // The policy goes before anything of the page's own, so no script or meta of its runs first.
        if let range = html.range(of: "<head[^>]*>", options: [.regularExpression, .caseInsensitive]) {
            return html.replacingCharacters(in: range.upperBound..<range.upperBound, with: head)
        }
        if let range = html.range(of: "<html[^>]*>", options: [.regularExpression, .caseInsensitive]) {
            return html.replacingCharacters(in: range.upperBound..<range.upperBound, with: "<head>\(head)</head>")
        }
        return "<!doctype html><html><head>\(head)</head><body>\(html)</body></html>"
    }

    /// A file name for the page, from its title.
    static func fileName(title: String) -> String {
        let allowed = CharacterSet.alphanumerics.union(CharacterSet(charactersIn: " -_"))
        let cleaned = String(title.unicodeScalars.filter { allowed.contains($0) })
            .trimmingCharacters(in: .whitespaces)
        return (cleaned.isEmpty ? "Chat" : String(cleaned.prefix(60))) + ".html"
    }
}

// MARK: - BrowserChatHTMLView

/// A page the assistant showed with `show_html`, inline in the conversation: its title with Open in Tab and Save
/// above it, and the page as tall as its content. The page runs in its own web view, with no cookies, storage or
/// tabs of the browser's, and links it follows open in a tab.
final class BrowserChatHTMLView: NSView, WKNavigationDelegate, WKUIDelegate {
    // MARK: Internal

    static let headerHeight: CGFloat = 30
    static let maximumPageHeight: CGFloat = 1600

    private static let heightMessage = "openarcHeight"

    /// Reports the page's height whenever it changes.
    private static let heightScript = """
    (() => {
      let last = 0;
      const post = () => {
        const height = Math.ceil(document.documentElement.getBoundingClientRect().height);
        if (height !== last) {
          last = height;
          window.webkit.messageHandlers.\(heightMessage).postMessage(height);
        }
      };
      new ResizeObserver(post).observe(document.documentElement);
      window.addEventListener("load", post);
      post();
    })();
    """

    override var isFlipped: Bool { true }

    var onOpenLink: (URL) -> Void = { _ in }
    /// Asked to open the page in a tab, with its document and title.
    var onOpenInTab: (String, String) -> Void = { _, _ in }
    /// The page changed its height.
    var onHeightChange: () -> Void = {}

    /// The page's height as it reported it, before it loads a guess.
    private(set) var pageHeight: CGFloat = 160

    // MARK: Private

    private let surface = BrowserNativeSurface()
    private let titleLabel = BrowserNativeControls.label(
        "",
        size: 12,
        weight: .semibold,
        color: BrowserChromeColors.secondaryText,
    )
    private lazy var openButton = BrowserNativeChromeButton(
        symbol: "arrow.up.forward.square",
        title: BrowserStrings.chatHTMLOpenInTab,
    ) { [weak self] in
        guard let self else { return }
        onOpenInTab(html, title)
    }

    private lazy var saveButton = BrowserNativeChromeButton(
        symbol: "square.and.arrow.down",
        title: BrowserStrings.chatHTMLSave,
    ) { [weak self] in self?.save() }

    private var webView: BrowserChatWebView?
    private var html = ""
    private var title = ""

    var height: CGFloat {
        Self.headerHeight + pageHeight
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        surface.fillColor = BrowserChromeColors.contentBackground
        surface.strokeColor = BrowserChromeColors.buttonBorder
        surface.cornerRadius = 12
        addSubview(surface)
        titleLabel.lineBreakMode = .byTruncatingTail
        for view in [titleLabel, openButton, saveButton] as [NSView] {
            addSubview(view)
        }
        openButton.setAccessibilityIdentifier("browser.chat.html.open")
        saveButton.setAccessibilityIdentifier("browser.chat.html.save")
        setAccessibilityElement(true)
        setAccessibilityRole(.group)
        setAccessibilityIdentifier("browser.chat.html")
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError("init(coder:) has not been implemented") }

    isolated deinit {
        webView?.configuration.userContentController.removeScriptMessageHandler(forName: Self.heightMessage)
    }

    override func layout() {
        super.layout()
        surface.frame = bounds
        let size: CGFloat = 24
        saveButton.frame = NSRect(
            x: bounds.width - 6 - size,
            y: (Self.headerHeight - size) / 2 + 2,
            width: size,
            height: size,
        )
        openButton.frame = saveButton.frame.offsetBy(dx: -(size + 2), dy: 0)
        titleLabel.frame = NSRect(
            x: 12,
            y: (Self.headerHeight - 16) / 2 + 2,
            width: max(openButton.frame.minX - 18, 0),
            height: 16,
        )
        webView?.frame = NSRect(x: 1, y: Self.headerHeight, width: max(bounds.width - 2, 0), height: pageHeight)
    }

    /// Shows `html`; the same page again leaves the web view as it is.
    func show(html: String, title: String) {
        self.title = title
        titleLabel.stringValue = title.isEmpty ? BrowserStrings.chatHTMLUntitled : title
        setAccessibilityLabel(titleLabel.stringValue)
        guard html != self.html else { return }
        self.html = html
        let webView = webView ?? makeWebView()
        webView.loadHTMLString(BrowserChatHTMLDocument.prepared(html), baseURL: nil)
        needsLayout = true
    }

    // MARK: WKNavigationDelegate

    /// The page itself loads; a link it follows opens in a tab instead.
    func webView(
        _: WKWebView,
        decidePolicyFor navigationAction: WKNavigationAction,
        decisionHandler: @escaping @MainActor (WKNavigationActionPolicy) -> Void,
    ) {
        guard navigationAction.navigationType == .linkActivated || navigationAction.targetFrame == nil,
              let url = navigationAction.request.url, ["http", "https", "mailto"].contains(url.scheme ?? "")
        else {
            decisionHandler(navigationAction.navigationType == .other ? .allow : .cancel)
            return
        }
        decisionHandler(.cancel)
        onOpenLink(url)
    }

    // MARK: WKUIDelegate

    func webView(
        _: WKWebView,
        createWebViewWith _: WKWebViewConfiguration,
        for navigationAction: WKNavigationAction,
        windowFeatures _: WKWindowFeatures,
    ) -> WKWebView? {
        if let url = navigationAction.request.url, ["http", "https"].contains(url.scheme ?? "") {
            onOpenLink(url)
        }
        return nil
    }

    private func makeWebView() -> BrowserChatWebView {
        let configuration = WKWebViewConfiguration()
        // Nothing of the browser's: no cookies, storage or cache shared with it, and none kept.
        configuration.websiteDataStore = .nonPersistent()
        configuration.userContentController.addUserScript(WKUserScript(
            source: Self.heightScript,
            injectionTime: .atDocumentEnd,
            forMainFrameOnly: true,
        ))
        configuration.userContentController.add(
            BrowserChatHTMLMessages { [weak self] height in self?.pageHeightChanged(height) },
            name: Self.heightMessage,
        )
        let webView = BrowserChatWebView(frame: .zero, configuration: configuration)
        webView.navigationDelegate = self
        webView.uiDelegate = self
        webView.setValue(false, forKey: "drawsBackground")
        webView.allowsMagnification = false
        webView.allowsBackForwardNavigationGestures = false
        addSubview(webView)
        self.webView = webView
        return webView
    }

    private func pageHeightChanged(_ height: CGFloat) {
        let height = min(max(height, 24), Self.maximumPageHeight)
        guard abs(height - pageHeight) >= 1 else { return }
        pageHeight = height
        needsLayout = true
        onHeightChange()
    }

    private func save() {
        guard let window else { return }
        let panel = NSSavePanel()
        panel.nameFieldStringValue = BrowserChatHTMLDocument.fileName(title: title)
        panel.allowedContentTypes = [.html]
        let html = html
        panel.beginSheetModal(for: window) { response in
            guard response == .OK, let url = panel.url else { return }
            try? Data(html.utf8).write(to: url, options: .atomic)
        }
    }
}

// MARK: - BrowserChatWebView

/// The page's web view: as tall as its content, so the conversation scrolls, not the page.
final class BrowserChatWebView: WKWebView {
    override func scrollWheel(with event: NSEvent) {
        if let scrollView = enclosingScrollView {
            scrollView.scrollWheel(with: event)
        } else {
            super.scrollWheel(with: event)
        }
    }
}

// MARK: - BrowserChatHTMLMessages

/// Passes the page's height to its view without the web view keeping the view alive.
private final class BrowserChatHTMLMessages: NSObject, WKScriptMessageHandler {
    private let onHeight: (CGFloat) -> Void

    init(onHeight: @escaping (CGFloat) -> Void) {
        self.onHeight = onHeight
    }

    func userContentController(_: WKUserContentController, didReceive message: WKScriptMessage) {
        if let height = message.body as? NSNumber {
            onHeight(CGFloat(height.doubleValue))
        }
    }
}
