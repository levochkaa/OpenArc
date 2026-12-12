// BrowserDownloadViewerChromeController.swift

import AppKit

// MARK: - BrowserDownloadViewerChromeController

/// The file viewer's page on the Chrome engine (`BrowserDownloadViewerChromePage`): an
/// off-the-record page with no extensions. `install()` tells the viewer which engine new
/// pages open in and how to make this page.
@MainActor final class BrowserDownloadViewerChromeController: BrowserDownloadViewerPage {
    private let page: BrowserDownloadViewerChromePage

    var view: NSView { page.view }

    private init?(
        url: URL,
        onClose: @escaping () -> Void,
        onStep: @escaping (Int) -> Void,
        onOpenLink: @escaping (URL) -> Void,
    ) {
        guard let page = BrowserDownloadViewerChromePage(fileURL: url) else { return nil }
        self.page = page
        page.onClose = onClose
        page.onStep = { onStep($0) }
        page.onOpenLink = { string in
            if let link = URL(string: string) {
                onOpenLink(link)
            }
        }
    }

    /// At launch: the viewer follows the engine new pages open in, and uses this page on Chrome.
    static func install() {
        BrowserDownloadOpening.engine = {
            if BrowserUsesLadybirdEngine() != 0 {
                return .ladybird
            }
            if BrowserUsesChromium() != 0, BrowserUsesWebKitEngine() == 0 {
                return .chromium
            }
            return .webKit
        }
        BrowserDownloadViewer.chromePage = { url, onClose, onStep, onOpenLink in
            BrowserDownloadViewerChromeController(url: url, onClose: onClose, onStep: onStep, onOpenLink: onOpenLink)
        }
    }

    func show(_ url: URL) { page.showFileURL(url) }

    func focus() { page.focus() }

    func close() { page.close() }
}
