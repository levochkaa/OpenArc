// BrowserMobileDefaultFilterTests.swift

import Foundation
import Testing
import UIKit

// MARK: - BrowserMobileDefaultFilterTests

@Suite(.serialized)
@MainActor struct BrowserMobileDefaultFilterTests {
    // MARK: Internal

    @Test func theDefaultListDownloadsOnAFreshInstallAndTriesAgainAfterAFailure() async throws {
        let suite = "DefaultFilter." + UUID().uuidString
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let source = BrowserMobileFilter.annoyances.source
        var requests = [URL?]()
        let list = (0..<80).map { "||widget\($0).example.com^" }.joined(separator: "\n")
        let privacy = BrowserMobilePrivacy(retryDelay: 0.05) { request in
            requests.append(request.url)
            if requests.count == 1 { throw URLError(.notConnectedToInternet) }
            let response = HTTPURLResponse(url: source, statusCode: 200, httpVersion: nil, headerFields: nil)!
            return (Data(list.utf8), response)
        }
        privacy.start(defaults)
        try await until { privacy.failed.contains(.annoyances) }
        #expect(!privacy.isApplied(.annoyances))
        try await until { privacy.isApplied(.annoyances) }
        #expect(requests == [source, source], "only the list that is on by default loads")
        #expect(privacy.failed.isEmpty)
        try await until { !privacy.loading(.annoyances) }
        NotificationCenter.default.post(name: UIApplication.willEnterForegroundNotification, object: nil)
        #expect(!privacy.loading(.annoyances), "a fresh list stays as it is")
        defaults.set(Date(timeIntervalSinceNow: -90000), forKey: "openarc.mobile.2.annoyances")
        NotificationCenter.default.post(name: UIApplication.willEnterForegroundNotification, object: nil)
        try await until { requests.count == 3 && !privacy.loading(.annoyances) }
        defaults.set("rules of an earlier version", forKey: "openarc.mobile.2.annoyances.fixes")
        privacy.start(defaults)
        try await until { requests.count == 4 && !privacy.loading(.annoyances) }

        privacy.set(.annoyances, on: false, defaults: defaults)
        #expect(!privacy.isApplied(.annoyances))
        privacy.start(defaults)
        #expect(!privacy.loading(.annoyances), "turned off, it stays off")
    }

    @Test func retriesSlowDownToAnHour() {
        #expect([1, 2, 3, 10].map { BrowserMobilePrivacy.retryInterval(first: 60, failures: $0) } == [
            60,
            120,
            240,
            3600,
        ])
    }

    @Test func onboardingSwitchesTheListOnAndOff() throws {
        let suite = "OnboardingFilter." + UUID().uuidString
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let onboarding = BrowserMobileOnboardingViewController(defaults: defaults, canBeDefaultBrowser: false)
        onboarding.loadViewIfNeeded()
        while onboarding.step != .blocking {
            onboarding.advance()
        }
        let id = "browser.onboarding.blocking.annoyances"
        let toggle = try #require(view(id, in: onboarding.view) as? UISwitch)
        #expect(toggle.isOn)
        toggle.isOn = false
        toggle.sendActions(for: .valueChanged)
        #expect(!BrowserMobileFilter.annoyances.enabled(defaults))
    }

    @Test func aSiteLetsPopupsAndWidgetsThroughByItself() throws {
        let page = "https://www.shop.example/a"
        var settings = BrowserContentBlockingSettings()
        settings.setAnnoyancesAllowed(true, urlString: page)
        #expect(!settings.blocksAnnoyances(urlString: page))
        #expect(settings.blocksAnnoyances(urlString: "https://other.example/"))
        #expect(settings.enabledKinds(forURLString: page) == BrowserFilterListKind.allCases)
        settings = try JSONDecoder().decode(
            BrowserContentBlockingSettings.self, from: JSONEncoder().encode(settings),
        )
        #expect(settings.allowedSitesByKind == ["annoyances": ["shop.example"]])

        let suite = "SiteAnnoyances." + UUID().uuidString
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        BrowserMobileContentBlocking.update(defaults, applies: false) {
            $0.setAnnoyancesAllowed(true, urlString: page)
            $0.setAllowed(true, kind: .cookieBanners, urlString: page)
            $0.setAllowed(true, urlString: "https://free.example/")
        }
        let screen = BrowserMobilePrivacySettings(style: .insetGrouped)
        screen.defaults = defaults
        screen.loadViewIfNeeded()
        screen.viewWillAppear(false)
        let details = (0..<screen.tableView(screen.tableView, numberOfRowsInSection: 3)).map {
            screen.tableView(screen.tableView, cellForRowAt: IndexPath(row: $0, section: 3)).detailTextLabel?.text
        }
        #expect(details == [
            String(mobile: "Nothing blocked"),
            String(mobile: "Cookie banners allowed") + ", " + String(mobile: "Overlays and widgets allowed"),
        ])
    }

    @Test func aSiteOpensWindowsByItself() throws {
        let page = "https://www.shop.example/a"
        let suite = "SitePopups." + UUID().uuidString
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        typealias Blocking = BrowserMobileContentBlocking
        #expect(!Blocking.opensWindowsSomewhere(defaults: defaults))
        #expect(!Blocking.opensWindows(onPage: page, defaults: defaults))
        Blocking.update(defaults, applies: false) { $0.setPopupsAllowed(true, urlString: page) }
        #expect(Blocking.settings(defaults).allowedSitesByKind == [Blocking.popups: ["shop.example"]])
        #expect(Blocking.opensWindowsSomewhere(defaults: defaults))
        #expect(Blocking.opensWindows(onPage: page, defaults: defaults))
        #expect(!Blocking.opensWindows(onPage: "https://other.example/", defaults: defaults))
        #expect(!Blocking.opensWindows(onPage: nil, defaults: defaults))
        Blocking.update(defaults, applies: false) { $0.setPopupsAllowed(false, urlString: page) }
        #expect(!Blocking.opensWindowsSomewhere(defaults: defaults))
        defaults.set(false, forKey: BrowserMobilePrivacy.popups)
        #expect(Blocking.opensWindows(onPage: nil, defaults: defaults))
    }

    // MARK: Private

    private func view(_ id: String, in root: UIView) -> UIView? {
        root.accessibilityIdentifier == id ? root : root.subviews.lazy.compactMap { view(id, in: $0) }.first
    }

    private func until(_ condition: () -> Bool) async throws {
        for _ in 0..<1000 where !condition() {
            try await Task.sleep(for: .milliseconds(10))
        }
        try #require(condition())
    }
}
