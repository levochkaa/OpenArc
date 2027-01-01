// BrowserMobileEngine.swift

import Foundation
import UIKit

// MARK: - BrowserMobilePageState

struct BrowserMobilePageState: Equatable {
    var url: URL?
    var title = ""
    var isLoading = false
    var progress = 0.0
    var canGoBack = false
    var canGoForward = false
    var error: String? {
        didSet { errorDetails = nil }
    }

    /// Lines about a certificate the page failed over. They come a moment
    /// after the error.
    var errorDetails: String?
    /// The color the page asks the browser's chrome to take (`theme-color`).
    var themeColor: UIColor?
    /// The page's own background color.
    var backgroundColor: UIColor?
    /// The background of a header the page pins to its top edge, a fixed
    /// or sticky element, while it is there.
    var topColor: UIColor?
    /// The background of the section under the bar, whatever photo lies on it.
    var bottomColor: UIColor?
    /// The background of a site that scrolls only a part of itself and so ends where the bar begins.
    var edgeColor: UIColor?
    /// The loaded page reads like an article, so Reader Mode can show it.
    var canRead = false
    /// Reader Mode shows the page's article in place of the page.
    var isReading = false
    /// The page's text shows translated.
    var isTranslated = false
    /// A popup's first page is on its way: until it arrives the page that
    /// opened the popup can write into it, so `url` stays about:blank.
    var isOpeningPopup = false

    /// The color of the status bar above the page.
    var statusColor: UIColor? { topColor ?? themeColor ?? backgroundColor }
}

// MARK: - BrowserMobilePageText

/// The page's text for translation, one string per text node.
struct BrowserMobilePageText: Equatable {
    var texts: [String]
    /// The document's declared language, if any.
    var language: String
}

// MARK: - BrowserMobileEngineEvent

enum BrowserMobileEngineEvent {
    case state(id: String, BrowserMobilePageState)
    case closed(id: String)
    case javaScriptDialogRequested(BrowserMobileJavaScriptDialog)
    case javaScriptDialogFinished(id: UUID)
    case httpAuthenticationRequested(BrowserMobileHTTPAuthentication)
    case httpAuthenticationFinished(id: UUID)
    /// The page turned out to use the two fingers on it itself, see `takesPinch(id:)`.
    case pinchTaken(id: String)
    /// The link menu or an extension asked for a link in another tab.
    case openInNewTab(URL, inBackground: Bool)
    /// The link menu opens this link in a new tab on the next pass; the page
    /// still shows, so the phone can start moving it away now.
    case linkWillOpenInNewTab(URL)
    /// An extension asked to show this page's tab.
    case activateRequested(id: String)
    /// An extension sent the person to the browser's page of extensions, or of the one with this ID.
    case extensionSettingsRequested(id: String?)
}

// MARK: - BrowserMobileEngine

/// Runtime IDs belong to one scene's engine. The workspace owns stable tab IDs.
/// Creation and navigation may synchronously emit events; callers register the
/// logical identity first. A closed runtime ID cannot be reused.
@MainActor protocol BrowserMobileEngine: AnyObject {
    var hostView: UIView { get }
    var onEvent: ((BrowserMobileEngineEvent) -> Void)? { get set }
    /// The engine has registered a popup using WebKit's supplied configuration.
    /// Adopt its runtime ID before further delegate events are delivered. The
    /// address is the one the popup asks for; the tab shows about:blank until
    /// the engine reports a page there.
    var onPopupCreated: ((String, URL?) -> Void)? { get set }
    func setDownloads(_ downloads: BrowserMobileDownloads?)
    func createTab(id: String, url: URL)
    /// Creates a private tab: its page keeps cookies and other website data
    /// only in memory, in one store shared by this engine's private tabs.
    func createPrivateTab(id: String, url: URL)
    /// Whether the tab's page keeps its website data only in memory. A popup
    /// is private when the page that opened it is.
    func isPrivateTab(id: String) -> Bool
    func selectTab(id: String?)
    func navigate(id: String, url: URL)
    /// Another app sent the address the tab was just told to load: where it
    /// redirects may open in an app, as after a tap.
    func receivedFromApp(id: String, url: URL)
    func goBack(id: String)
    func goForward(id: String)
    func reload(id: String)
    func stop(id: String)
    func closeTab(id: String)
    func canFindInPage(id: String) -> Bool
    @discardableResult func presentFindInPage(id: String) -> Bool
    func dismissFindInPage()
    /// Whether the system's find bar is up over the selected page.
    var isFindInPageVisible: Bool { get }
    func setJavaScriptDialogPresentationActive(_ active: Bool)
    func resolveJavaScriptDialog(id: UUID, response: BrowserMobileJavaScriptDialogResponse)
    func resolveHTTPAuthentication(id: UUID, response: BrowserMobileHTTPAuthenticationResponse)
    func shutdown()
    /// A picture of the page as it last drew, `width` points wide; nil for a
    /// tab without a view. `rect` limits it to part of the view.
    func snapshot(id: String, rect: CGRect?, width: CGFloat, completion: @escaping @MainActor (UIImage?) -> Void)
    /// The scroll view of the tab's page, while it has a view.
    func scrollView(id: String) -> UIScrollView?
    /// Whether the page has its own use for the fingers on it now, as a map that zooms with two of them does.
    func takesPinch(id: String) -> Bool
    /// The tab's page for the share sheet, while it shows `url`: with it the system offers Add to Home Screen.
    func sharedPage(id: String, url: URL) -> Any?
    /// The icons the loaded page declares, best first.
    func iconURLs(id: String, completion: @escaping @MainActor ([URL]) -> Void)
    /// Room the browser's own bars cover at the page's edges.
    func setObscuredInsets(_ insets: UIEdgeInsets)
    /// The least and the most room the browser's bars take, which size the
    /// page's large and small viewport units (`lvh`, `svh`).
    func setViewportInsets(minimum: UIEdgeInsets, maximum: UIEdgeInsets)
    /// Whether a page may fill the screen with its own element, its video
    /// player among them; otherwise its video plays full screen in the
    /// system player.
    func setAllowsElementFullscreen(_ allows: Bool)
    /// Text and layout scale of the tab's page; 1 is the site's own size.
    func pageZoom(id: String) -> CGFloat
    func setPageZoom(id: String, _ zoom: CGFloat)
    /// Whether the tab asks sites for their desktop layout.
    func prefersDesktopSite(id: String) -> Bool
    /// Switches the layout the tab asks for and reloads the page.
    func setPrefersDesktopSite(id: String, _ prefersDesktop: Bool)
    /// Shows the page's article in place of the page, or the page again.
    func setReading(id: String, _ reading: Bool)
    /// The page's text to translate; nil when the page has none.
    func pageText(id: String, completion: @escaping @MainActor (BrowserMobilePageText?) -> Void)
    /// Puts translated strings in place of the text `pageText` returned, from `start` on.
    func applyTranslatedText(id: String, start: Int, texts: [String])
    /// Puts the page's own text back.
    func restoreOriginalText(id: String)
}

extension BrowserMobileEngine {
    func createPrivateTab(id: String, url: URL) { createTab(id: id, url: url) }
    func isPrivateTab(id _: String) -> Bool { false }
    func setDownloads(_: BrowserMobileDownloads?) {}
    func receivedFromApp(id _: String, url _: URL) {}
    func resolveHTTPAuthentication(id _: UUID, response _: BrowserMobileHTTPAuthenticationResponse) {}
    func canFindInPage(id _: String) -> Bool { false }
    @discardableResult func presentFindInPage(id _: String) -> Bool { false }
    func dismissFindInPage() {}
    var isFindInPageVisible: Bool { false }
    func snapshot(
        id _: String, rect _: CGRect?, width _: CGFloat, completion: @escaping @MainActor (UIImage?) -> Void,
    ) {
        completion(nil)
    }

    func scrollView(id _: String) -> UIScrollView? { nil }
    func takesPinch(id _: String) -> Bool { false }
    func sharedPage(id _: String, url _: URL) -> Any? { nil }
    func iconURLs(id _: String, completion: @escaping @MainActor ([URL]) -> Void) { completion([]) }
    func setObscuredInsets(_: UIEdgeInsets) {}
    func setViewportInsets(minimum _: UIEdgeInsets, maximum _: UIEdgeInsets) {}
    func setAllowsElementFullscreen(_: Bool) {}
    func pageZoom(id _: String) -> CGFloat { 1 }
    func setPageZoom(id _: String, _: CGFloat) {}
    func prefersDesktopSite(id _: String) -> Bool { false }
    func setPrefersDesktopSite(id _: String, _: Bool) {}
    func setReading(id _: String, _: Bool) {}
    func pageText(id _: String, completion: @escaping @MainActor (BrowserMobilePageText?) -> Void) { completion(nil) }
    func applyTranslatedText(id _: String, start _: Int, texts _: [String]) {}
    func restoreOriginalText(id _: String) {}
}
