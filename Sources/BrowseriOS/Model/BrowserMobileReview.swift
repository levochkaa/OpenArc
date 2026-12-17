// BrowserMobileReview.swift

import Foundation

/// All windows share the same review budget. StoreKit doesn't report whether it showed a prompt.
@MainActor struct BrowserMobileReview {
    static let url = URL(string: "https://apps.apple.com/app/id6832347016?action=write-review")!

    private let defaults: UserDefaults
    private let version: String
    private let calendar: Calendar

    init(
        defaults: UserDefaults = .standard,
        version: String = Bundle.main.infoDictionary?["CFBundleShortVersionString"] as? String ?? "",
        calendar: Calendar = .current,
    ) {
        self.defaults = defaults
        self.version = version
        self.calendar = calendar
    }

    func recordActiveDay(now: Date = Date()) {
        let days = defaults.integer(forKey: "browser.review.days")
        guard days < 3 else { return }
        if let last = defaults.object(forKey: "browser.review.lastDay") as? Date,
           calendar.isDate(last, inSameDayAs: now) { return }
        defaults.set(now, forKey: "browser.review.lastDay")
        defaults.set(days + 1, forKey: "browser.review.days")
    }

    /// Claim the opportunity only when the scene is ready to present.
    func claimRequest(now: Date = Date()) -> Bool {
        guard defaults.integer(forKey: "browser.review.days") >= 3,
              !version.isEmpty, defaults.string(forKey: "browser.review.version") != version else { return false }
        if let last = defaults.object(forKey: "browser.review.lastRequest") as? Date,
           now.timeIntervalSince(last) < 125 * 86400 { return false }
        recordRequest(now: now)
        return true
    }

    func recordRequest(now: Date = Date()) {
        defaults.set(version, forKey: "browser.review.version")
        defaults.set(now, forKey: "browser.review.lastRequest")
    }
}
