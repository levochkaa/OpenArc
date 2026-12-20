// BrowserMobileSettingsExtrasTests.swift

import Foundation
import Testing
import UIKit

/// A throwaway defaults domain for one test.
private func scratchDefaults() throws -> UserDefaults {
    let name = "browser.tests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: name))
    defaults.removePersistentDomain(forName: name)
    return defaults
}

// MARK: - App icons

@Test func mobileAppIconsNameTheirIconSetsAndTheOriginalKeepsTheBundlesOwn() {
    #expect(BrowserMobileAppIcon.original.alternateIconName == nil)
    #expect(BrowserMobileAppIcon.candy.alternateIconName == "AppIcon-Candy")
    #expect(BrowserMobileAppIcon.hologramMonochrome.alternateIconName == "AppIcon-HologramMonochrome")
    let names = BrowserMobileAppIcon.allCases.compactMap(\.alternateIconName)
    #expect(Set(names).count == BrowserMobileAppIcon.allCases.count - 1)
    for icon in BrowserMobileAppIcon.allCases {
        #expect(BrowserMobileAppIcon.icon(alternateIconName: icon.alternateIconName) == icon)
    }
    #expect(BrowserMobileAppIcon.icon(alternateIconName: "AppIcon-Gone") == .original)
}

// MARK: - Widget links

@Test func mobileAppLinksRoundTripThroughTheirURLs() throws {
    for link in BrowserMobileAppLink.allCases {
        #expect(BrowserMobileAppLink(url: link.url) == link)
    }
    #expect(BrowserMobileAppLink.voiceSearch.url.absoluteString == "openarc://voice-search")
    #expect(try BrowserMobileAppLink(url: #require(URL(string: "OpenArc://New-Tab"))) == .newTab)
    #expect(try BrowserMobileAppLink(url: #require(URL(string: "openarc://settings"))) == nil)
    #expect(try BrowserMobileAppLink(url: #require(URL(string: "https://search"))) == nil)
}

@Test func mobileQuickActionsNameTheirAppLinks() {
    // The app's Info.plist lists the quick actions by these types.
    #expect(["search", "voice-search", "app-icon"].map(BrowserMobileAppLink.init(rawValue:)) == [
        .search, .voiceSearch, .appIcon,
    ])
    #expect(BrowserMobileAppLink.appIcon.url.absoluteString == "openarc://app-icon")
}

// MARK: - Voice Search languages

@Test func mobileVoiceSearchFollowsTheKeyboardUntilALanguageIsChosen() throws {
    let defaults = try scratchDefaults()
    #expect(BrowserMobileVoiceSearchLanguages.language(keyboard: "en-US", defaults: defaults) == "en-US")
    BrowserMobileVoiceSearchLanguages.add("ru-RU", defaults: defaults)
    BrowserMobileVoiceSearchLanguages.add("de-DE", defaults: defaults)
    #expect(BrowserMobileVoiceSearchLanguages.list(defaults) == ["ru-RU", "de-DE"])
    #expect(BrowserMobileVoiceSearchLanguages.language(keyboard: "en-US", defaults: defaults) == "de-DE")
    BrowserMobileVoiceSearchLanguages.add("ru-RU", defaults: defaults)
    #expect(BrowserMobileVoiceSearchLanguages.list(defaults) == ["ru-RU", "de-DE"], "Adding again only picks it")
    #expect(BrowserMobileVoiceSearchLanguages.preferred(defaults) == "ru-RU")
    BrowserMobileVoiceSearchLanguages.remove("de-DE", defaults: defaults)
    #expect(BrowserMobileVoiceSearchLanguages.preferred(defaults) == "ru-RU")
    BrowserMobileVoiceSearchLanguages.remove("ru-RU", defaults: defaults)
    #expect(BrowserMobileVoiceSearchLanguages.preferred(defaults) == nil)
    #expect(BrowserMobileVoiceSearchLanguages.language(keyboard: "en-US", defaults: defaults) == "en-US")
    BrowserMobileVoiceSearchLanguages.add("ru-RU", defaults: defaults)
    BrowserMobileVoiceSearchLanguages.setPreferred(nil, defaults: defaults)
    #expect(BrowserMobileVoiceSearchLanguages.language(keyboard: nil, defaults: defaults) == nil)
}

@Test func mobileAddLanguageListsTheRecognizersLanguagesByNameLeavingOutAddedOnes() {
    let names = ["ru-RU": "Russian", "de-DE": "German", "en-US": "English", "fr-FR": "French"]
    let choices = BrowserMobileAddLanguageViewController.choices(
        supported: Set(names.keys.map { Locale(identifier: $0) }), added: ["fr-FR"], name: { names[$0] ?? $0 },
    )
    #expect(choices == ["en-US", "de-DE", "ru-RU"])
    #expect(BrowserMobileAddLanguageViewController.matches(
        "ru-RU",
        query: "рус",
        name: "Russian",
        nativeName: "русский",
    ))
    #expect(BrowserMobileAddLanguageViewController.matches(
        "ru-RU",
        query: " rus ",
        name: "Russian",
        nativeName: "русский",
    ))
    #expect(!BrowserMobileAddLanguageViewController.matches(
        "ru-RU",
        query: "germ",
        name: "Russian",
        nativeName: "русский",
    ))
    #expect(BrowserMobileAddLanguageViewController.matches("ru-RU", query: "", name: "Russian", nativeName: "русский"))
}

// MARK: - Onboarding

@Test func mobileOnboardingShowsOnceAndAsksForTheDefaultBrowserOnlyWhenItCanBeOne() throws {
    let defaults = try scratchDefaults()
    #expect(BrowserMobileOnboarding.isNeeded(defaults))
    BrowserMobileOnboarding.markDone(defaults)
    #expect(!BrowserMobileOnboarding.isNeeded(defaults))
    #expect(BrowserMobileOnboarding.steps(canBeDefaultBrowser: false) == [
        .welcome,
        .tour,
        .search,
        .icon,
        .blocking,
        .done,
    ])
    #expect(
        BrowserMobileOnboarding.steps(canBeDefaultBrowser: true)
            == [.welcome, .tour, .search, .icon, .blocking, .defaultBrowser, .done],
    )
}

@MainActor @Test func mobileOnboardingWalksItsStepsAndRemembersItWasSeen() throws {
    let defaults = try scratchDefaults()
    let onboarding = BrowserMobileOnboardingViewController(defaults: defaults, canBeDefaultBrowser: false)
    onboarding.loadViewIfNeeded()
    var seen = [onboarding.step]
    while onboarding.step != .done {
        onboarding.advance()
        seen.append(onboarding.step)
    }
    #expect(seen == [.welcome, .tour, .search, .icon, .blocking, .done])
    #expect(BrowserMobileOnboarding.isNeeded(defaults))
    onboarding.advance()
    #expect(!BrowserMobileOnboarding.isNeeded(defaults), "Start Browsing on the last step ends it")
}

// MARK: - Contact and legal pages

@MainActor @Test func mobileContactWritesToSupportNamingTheVersionAndSystem() {
    let url = BrowserMobileSupport.contactURL(version: "0.4.3", build: "20", system: "iOS 27.2")
    #expect(url.scheme == "mailto")
    #expect(url.absoluteString == "mailto:support@openarc.su?subject=OpenArc%200.4.3%20(20),%20iOS%2027.2")
    #expect(BrowserMobileSupport.privacyPolicyURL.absoluteString == "https://openarcbrowser.app/privacy/")
    #expect(BrowserMobileSupport.termsURL.absoluteString == "https://openarcbrowser.app/terms/")
}

// MARK: - App Store reviews

@MainActor @Test func mobileReviewCountsDistinctDaysAcrossWindowsAndLimitsRequests() throws {
    let defaults = try scratchDefaults()
    let first = BrowserMobileReview(defaults: defaults, version: "1.0")
    let otherWindow = BrowserMobileReview(defaults: defaults, version: "1.0")
    let start = Date(timeIntervalSince1970: 1_800_000_000)
    let day: TimeInterval = 86400
    first.recordActiveDay(now: start)
    otherWindow.recordActiveDay(now: start)
    first.recordActiveDay(now: start + day)
    #expect(!first.claimRequest(now: start + day))

    let third = start + 4 * day
    otherWindow.recordActiveDay(now: third)
    #expect(first.claimRequest(now: third))
    #expect(!otherWindow.claimRequest(now: third))
    #expect(!first.claimRequest(now: third + 200 * day))
    let update = BrowserMobileReview(defaults: defaults, version: "1.1")
    #expect(!update.claimRequest(now: third + 124 * day))
    #expect(update.claimRequest(now: third + 125 * day))
}

@MainActor @Test func mobileManualReviewLinksToTheEditorAndSuppressesTheAutomaticRequest() throws {
    #expect(BrowserMobileReview.url.absoluteString == "https://apps.apple.com/app/id6832347016?action=write-review")
    let review = try BrowserMobileReview(defaults: scratchDefaults(), version: "1.0")
    let start = Date(timeIntervalSince1970: 1_800_000_000)
    review.recordRequest(now: start)
    for day in 0...2 {
        review.recordActiveDay(now: start + Double(day) * 86400)
    }
    #expect(!review.claimRequest(now: start + 3 * 86400))
}

@Test @MainActor func appLanguageCanReturnToSystemWithoutChangingVoiceSearch() throws {
    let defaults = try scratchDefaults()
    BrowserMobileVoiceSearchLanguages.add("de-DE", defaults: defaults)
    #expect(BrowserAppLanguage.selected(defaults).isEmpty)
    BrowserAppLanguage.select("zh-Hant", in: defaults)
    #expect(BrowserAppLanguage.selected(defaults) == "zh-Hant")
    #expect(defaults.stringArray(forKey: "AppleLanguages") == ["zh-Hant"])
    BrowserAppLanguage.select("", in: defaults)
    #expect(BrowserAppLanguage.selected(defaults).isEmpty)
    #expect(BrowserMobileVoiceSearchLanguages.preferred(defaults) == "de-DE")
}

@Test func systemLanguageMatchesTheAvailableRegionOrFallsBackToEnglish() {
    let available = ["Base", "en", "en-GB", "zh-Hant", "ru"]
    #expect(BrowserAppLanguage.systemLanguage(preferences: ["en-GB"], available: available) == "en-GB")
    #expect(BrowserAppLanguage.systemLanguage(preferences: ["xx", "ru-RU"], available: available) == "ru")
    #expect(BrowserAppLanguage.systemLanguage(preferences: ["zh-TW"], available: available) == "zh-Hant")
    #expect(BrowserAppLanguage.systemLanguage(preferences: ["xx"], available: available) == "en")
}

@Test func appLanguageSearchMatchesNativeNamesEnglishAndRegionCodes() {
    let languages = ["de", "es", "ru", "fr-CA", "fr"]
    #expect(BrowserAppLanguage.filtered("  РУС ", options: languages) == ["ru"])
    #expect(BrowserAppLanguage.filtered("german", options: languages) == ["de"])
    #expect(BrowserAppLanguage.filtered("espanol", options: languages) == ["es"])
    #expect(BrowserAppLanguage.filtered("FR-ca", options: languages) == ["fr-CA"])
    #expect(BrowserAppLanguage.filtered("zzzz", options: languages).isEmpty)
    #expect(BrowserAppLanguage.filtered(" ", options: languages) == languages)
}

@Test func appLanguageResolvesBothTablesWithoutRelaunch() throws {
    for (code, title, settings) in [("ru", "Язык приложения", "Настройки"), ("en", "App Language", "Settings")] {
        let bundle = try #require(BrowserAppLanguage.languageBundle(for: code))
        #expect(bundle.localizedString(forKey: "browser.settings.app_language", value: nil, table: nil) == title)
        #expect(String(localized: "Settings", table: "Mobile", bundle: bundle) == settings)
    }
    #expect(BrowserAppLanguage.languageBundle(for: "invalid") == nil)
}

@Test func mobileSearchChoicesAreIndependent() throws {
    let defaults = try scratchDefaults()
    #expect(BrowserMobileAISearch.current(defaults) == .googleAI)
    BrowserMobileSearchEngineSetting.set(.duckDuckGo, defaults: defaults)
    for choice in BrowserMobileAISearch.allCases {
        choice.save(in: defaults)
        #expect(BrowserMobileAISearch.current(defaults) == choice)
        #expect(BrowserMobileSearchEngineSetting.current(defaults) == .duckDuckGo)
        let query = "C++ & Swift #1"
        if choice == .off {
            #expect(choice.address(for: query) == nil)
            continue
        }
        let address = try #require(choice.address(for: query))
        #expect(address.contains("C%2B%2B"))
        let parts = try #require(URLComponents(string: address))
        #expect(parts.scheme == "https")
        #expect(parts.queryItems?.first { $0.name == "q" }?.value == query)
        if choice == .googleAI {
            #expect(parts.host == "www.google.com")
            #expect(parts.queryItems?.contains(URLQueryItem(name: "udm", value: "50")) == true)
        }
    }
}

@Test func mobileAIIsAnExplicitAlternativeToWebSearch() {
    let results = BrowserMobileSearchSuggestions(query: "  lisbon trip ", candidates: [], ai: .claude)
    #expect(results.items.map(\.kind) == [.search("lisbon trip")])
    #expect(results.assistant == .claude)
    for query in ["", " ", "example.com", "https://example.org/path"] {
        let panel = BrowserMobileSearchSuggestions(query: query, candidates: [], ai: .googleAI)
        #expect(panel.assistant == nil)
    }
    #expect(BrowserMobileSearchSuggestions(query: "coffee", candidates: [], ai: .off).assistant == nil)
    #expect(BrowserMobileSearchSuggestions(query: "coffee", candidates: [], ai: .claude, limit: 1).items.count == 1)
}

@Test func tabLayoutFollowsTheDeviceUntilOverridden() throws {
    let defaults = try scratchDefaults()
    let layout = BrowserMobileTabLayout.current(defaults)
    let open = CGSize(width: 951, height: 669)
    let folded = CGSize(width: 466, height: 678)
    #expect(layout == .automatic)
    #expect(layout.usesGrid(idiom: .pad, size: folded))
    #expect(layout.usesGrid(idiom: .phone, size: open))
    #expect(!layout.usesGrid(idiom: .phone, size: folded))
    #expect(!layout.usesGrid(idiom: .phone, size: CGSize(width: 956, height: 440)))
    BrowserMobileTabLayout.grid.save(in: defaults)
    #expect(BrowserMobileTabLayout.current(defaults).usesGrid(idiom: .phone, size: folded))
    BrowserMobileTabLayout.cards.save(in: defaults)
    #expect(!BrowserMobileTabLayout.current(defaults).usesGrid(idiom: .pad, size: open))
}

@MainActor @Test func tabGridStartsAtTopScrollsToSelectionAndReturnsToCards() throws {
    let size = CGSize(width: 402, height: 874)
    let entries = (0..<18).map { BrowserMobileTabSwitcherView.Entry(id: String($0), title: "Page", urlString: "") }
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(origin: .zero, size: size))
    switcher.setGrid(true, animated: false)
    switcher.setEntries(entries, focus: 17)
    let last = try #require(switcher.cardFrame(for: "17"))
    #expect(last.maxY < size.height - 80)
    #expect(last.minY > 0)
    let first = try #require(switcher.cardFrame(for: "0"))
    #expect(first.minY < 0)
    switcher.setGrid(false, animated: false)
    #expect(switcher.card(for: "17")?.showsClose == false)
    let small = BrowserMobileTabGrid(size: size, insets: .zero, count: 2)
    #expect(small.frame(at: 0).minY == small.frame(at: 1).minY)
    #expect(small.frame(at: 0).maxX < small.frame(at: 1).minX)
    #expect(small.frame(at: 0).minY < 24)
    let single = BrowserMobileTabGrid(size: size, insets: .zero, count: 1)
    #expect(single.frame(at: 0).minY == small.frame(at: 0).minY)
}

@Test func foldedGridKeepsTwoRowsAboveTheBar() {
    let size = CGSize(width: 466, height: 678)
    let grid = BrowserMobileTabGrid(size: size, insets: .init(top: 0, left: 0, bottom: 20, right: 0), count: 3)
    #expect(grid.contentHeight == size.height)
    #expect(grid.frame(at: 2).maxY + 36 < size.height - 80)
}
