// BrowserWhatsNew.swift

import AppKit
import Combine

// MARK: - BrowserWhatsNew

/// The sidebar's "See what's new" card after an update, Help ▸ What's New in OpenArc and its command: the version
/// the card offers and the release notes page. The rules (which launch is an update, the page's address) are the
/// core's (`whats_new`); the two values live in the app's defaults, where the GPUI interface reads them too.
@MainActor final class BrowserWhatsNew: ObservableObject {
    enum Key {
        static let lastRunVersion = "browser.whatsNew.lastRunVersion"
        static let hintVersion = "browser.whatsNew.hintVersion"
    }

    static let shared = BrowserWhatsNew()

    /// The running version, as `0.5.12`.
    static var currentVersion: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleShortVersionString") as? String ?? ""
    }

    static var currentBuild: String {
        Bundle.main.object(forInfoDictionaryKey: "CFBundleVersion") as? String ?? ""
    }

    /// The version the card offers, until it is clicked or closed.
    @Published private(set) var hintVersion: String?

    private let defaults: UserDefaults

    init(defaults: UserDefaults = .standard) {
        self.defaults = defaults
        self.hintVersion = defaults.string(forKey: Key.hintVersion).flatMap { $0.isEmpty ? nil : $0 }
    }

    /// The release notes page at `version`'s entry, or at the running version's.
    static func releaseNotesURL(version: String? = nil) -> URL? {
        URL(string: coreReleaseNotesUrl(version: version ?? currentVersion))
    }

    /// Stores this launch as the last one run and offers the card after an update. `returning`: the welcome was
    /// finished before, so a profile without a stored version comes from a build that did not store it.
    func recordLaunch(
        version: String = BrowserWhatsNew.currentVersion,
        build: String = BrowserWhatsNew.currentBuild,
        returning: Bool,
    ) {
        let launch = coreWhatsNewAfterLaunch(
            version: version,
            build: build,
            lastRun: defaults.string(forKey: Key.lastRunVersion),
            hint: defaults.string(forKey: Key.hintVersion),
            returning: returning,
        )
        defaults.set(launch.lastRunVersion, forKey: Key.lastRunVersion)
        setHint(launch.hintVersion)
    }

    /// The card was clicked or closed.
    func dismiss() {
        setHint(nil)
    }

    /// Opens the release notes in a new tab of `model`'s window and takes the card away.
    func open(in model: BrowserChromeModel?) {
        guard let model, let url = Self.releaseNotesURL(version: hintVersion) else { return }
        model.openURLInNewTab(url)
        dismiss()
    }

    private func setHint(_ version: String?) {
        if let version {
            defaults.set(version, forKey: Key.hintVersion)
        } else {
            defaults.removeObject(forKey: Key.hintVersion)
        }
        if hintVersion != version {
            hintVersion = version
        }
    }
}

extension BrowserStrings {
    static var whatsNewMenu: String { BrowserAppLanguage.localized(
        "browser.menu.whats_new",
        comment: "Help menu item and command: open the release notes page in a new tab.",
    ) }
    static var whatsNewCardTitle: String { BrowserAppLanguage.localized(
        "browser.whats_new.card_title",
        comment: "Sidebar card after an update, first line, beside the app's icon. The argument is the new version, "
            + "such as 0.5.12. Keep it short: the sidebar is narrow.",
    ) }
    static var whatsNewCardAction: String { BrowserAppLanguage.localized(
        "browser.whats_new.card_action",
        comment: "Sidebar card after an update, second line: clicking the card opens the release notes.",
    ) }
    static var whatsNewCardLabel: String { BrowserAppLanguage.localized(
        "browser.whats_new.card_label",
        comment: "Accessibility label of the sidebar card after an update. The argument is the new version.",
    ) }
    static var whatsNewCardClose: String { BrowserAppLanguage.localized(
        "browser.whats_new.card_close",
        comment: "Tooltip and accessibility label of the sidebar card's close button.",
    ) }

    static func whatsNewCardTitle(version: String) -> String {
        String(format: whatsNewCardTitle, version)
    }

    static func whatsNewCardLabel(version: String) -> String {
        String(format: whatsNewCardLabel, version)
    }
}
