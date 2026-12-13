// BrowserDefaultBrowserService.swift

import AppKit
import CoreServices
import Foundation
import UniformTypeIdentifiers

struct BrowserDefaultBrowserService {
    // MARK: Internal

    typealias DefaultHandlerLookup = (_ scheme: String) -> String?
    typealias DefaultHandlerSetter = (_ scheme: String, _ bundleIdentifier: String) -> OSStatus
    typealias DefaultViewerSetter = (_ contentType: UTType) -> Void

    static let defaultBundleIdentifier = "com.levochkaa.OpenArc"
    static let webURLSchemes = ["http", "https"]
    /// Pages saved to disk open in the default browser too, as the system's own browser picker sets them.
    static let webPageContentTypes: [UTType] = [.html, UTType("public.xhtml")].compactMap(\.self)

    let bundleIdentifier: String

    // MARK: Private

    private let schemes: [String]
    private let defaultHandlerLookup: DefaultHandlerLookup
    private let defaultHandlerSetter: DefaultHandlerSetter
    private let defaultViewerSetter: DefaultViewerSetter

    var isDefaultBrowser: Bool {
        schemes.allSatisfy { scheme in
            defaultHandlerLookup(scheme)?.caseInsensitiveCompare(bundleIdentifier) == .orderedSame
        }
    }

    /// The app that opens web links now, by its bundle identifier.
    var currentDefaultBrowser: String? {
        guard let first = schemes.first, let browser = defaultHandlerLookup(first), !browser.isEmpty,
              schemes.dropFirst()
                .allSatisfy({ defaultHandlerLookup($0)?.caseInsensitiveCompare(browser) == .orderedSame })
        else { return nil }
        return browser
    }

    init(
        bundleIdentifier: String = Bundle.main.bundleIdentifier ?? BrowserDefaultBrowserService.defaultBundleIdentifier,
        schemes: [String] = BrowserDefaultBrowserService.webURLSchemes,
        defaultHandlerLookup: @escaping DefaultHandlerLookup = BrowserDefaultBrowserService
            .defaultHandlerBundleIdentifier(for:),
        defaultHandlerSetter: @escaping DefaultHandlerSetter = BrowserDefaultBrowserService
            .setDefaultHandler(for:bundleIdentifier:),
        defaultViewerSetter: @escaping DefaultViewerSetter = BrowserDefaultBrowserService.setDefaultViewer(for:),
    ) {
        self.bundleIdentifier = bundleIdentifier
        self.schemes = schemes
        self.defaultHandlerLookup = defaultHandlerLookup
        self.defaultHandlerSetter = defaultHandlerSetter
        self.defaultViewerSetter = defaultViewerSetter
    }

    private static func defaultHandlerBundleIdentifier(for scheme: String) -> String? {
        guard
            let url = URL(string: "\(scheme)://openarc.default-handler-check"),
            let applicationURL = NSWorkspace.shared.urlForApplication(toOpen: url)
        else {
            return nil
        }

        return Bundle(url: applicationURL)?.bundleIdentifier
    }

    private static func setDefaultHandler(for scheme: String, bundleIdentifier: String) -> OSStatus {
        // A copy an automated check started with `--no-activate` never changes the owner's default browser;
        // Chromium's shell integration refuses the same way for the engines' own Make Default.
        guard BrowserWindowPresentation.mayChangeSystemHandlers() else {
            return OSStatus(permErr)
        }
        return LSSetDefaultHandlerForURLScheme(scheme as CFString, bundleIdentifier as CFString)
    }

    private static func setDefaultViewer(for contentType: UTType) {
        guard BrowserWindowPresentation.mayChangeSystemHandlers() else { return }
        NSWorkspace.shared.setDefaultApplication(at: Bundle.main.bundleURL, toOpen: contentType) { _ in }
    }

    @discardableResult func setAsDefaultBrowser() -> Bool {
        guard setDefaultBrowser(bundleIdentifier) else { return false }
        Self.webPageContentTypes.forEach(defaultViewerSetter)
        return true
    }

    /// A trial remembers the previous web schemes only. Leave the saved page viewers alone in both directions.
    @discardableResult func setDefaultBrowser(_ browser: String) -> Bool {
        var didSetEveryScheme = true

        for scheme in schemes {
            let status = defaultHandlerSetter(scheme, browser)
            if status != noErr {
                didSetEveryScheme = false
            }
        }

        return didSetEveryScheme
    }
}
