// BrowserMobileSettingsExtrasTests.swift

import Foundation
import Testing
import UIKit
import WebKit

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

@MainActor @Test func mobileOnboardingShowsEveryMoveAndStaysWithAPickedOne() throws {
    var shown = [BrowserMobileMove]()
    let demo = BrowserMobileMovesDemo { shown.append($0) }
    #expect(demo.following(.switchTabs) == .search)
    #expect(demo.following(.back) == .switchTabs)
    demo.pick(.tabs)
    #expect(demo.move == .tabs)
    #expect(shown == [.tabs])
    #expect(demo.following(.tabs) == .tabs)

    let moves = BrowserMobileMovesView { text, _ in
        let label = UILabel()
        label.text = text
        return label
    }
    #expect(moves.rows.map(\.move) == BrowserMobileMove.allCases)
    #expect(moves.rows.filter(\.isSelected).map(\.move) == [.switchTabs])
    try #require(moves.rows.last).sendActions(for: .touchUpInside)
    #expect(moves.rows.filter(\.isSelected).map(\.move) == [.back])
}

@MainActor @Test func mobileOnboardingWalksItsStepsAndRemembersItWasSeen() throws {
    let defaults = try scratchDefaults()
    let onboarding = BrowserMobileOnboardingViewController(defaults: defaults, canBeDefaultBrowser: false)
    onboarding.loadViewIfNeeded()
    func buttons(in view: UIView) -> [UIView] {
        view is UIButton ? [view] : view.subviews.flatMap(buttons)
    }
    #expect(
        buttons(in: onboarding.view).map(\.accessibilityIdentifier) == ["browser.onboarding.primary"],
        "nothing skips the welcome",
    )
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
    #expect(url.absoluteString == "mailto:support@openarcbrowser.app?subject=OpenArc%200.4.3%20(20),%20iOS%2027.2")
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
        if choice == .off || choice == .openArcChat {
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

@Test func tabLayoutDefaultsToGridOnIPadAndBothDuoDisplays() throws {
    let defaults = try scratchDefaults()
    typealias Layout = BrowserMobileTabLayout
    #expect(Layout.allCases == [.cards, .grid])
    for previous in [nil, "automatic"] {
        defaults.set(previous, forKey: "BrowserMobileSettings.tabLayout")
        #expect(Layout.current(defaults, idiom: .phone, isDuo: false) == .cards)
        #expect(Layout.current(defaults, idiom: .phone, isDuo: true) == .grid)
        #expect(Layout.current(defaults, idiom: .pad, isDuo: false) == .grid)
    }
    Layout.grid.save(in: defaults)
    #expect(Layout.current(defaults, idiom: .phone, isDuo: false) == .grid)
    Layout.cards.save(in: defaults)
    #expect(Layout.current(defaults, idiom: .pad, isDuo: false) == .cards)
    #expect(Layout.current(defaults, idiom: .phone, isDuo: true) == .cards)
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
    #expect(small.frame(at: 0).minY - 29 < 24)
    let single = BrowserMobileTabGrid(size: size, insets: .zero, count: 1)
    #expect(single.frame(at: 0).minY == small.frame(at: 0).minY)
}

@Test func foldedGridKeepsTwoRowsAboveTheBar() {
    let size = CGSize(width: 466, height: 678)
    let grid = BrowserMobileTabGrid(size: size, insets: .init(top: 0, left: 0, bottom: 20, right: 0), count: 3)
    #expect(grid.contentHeight == size.height)
    #expect(grid.frame(at: 2).maxY < size.height - 100)
}

@Test @MainActor func gridReservesCameraSpaceBeforeEnteringTheWindow() throws {
    let size = CGSize(width: 466, height: 678)
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(origin: .zero, size: size))
    switcher.pageInsets = .init(top: 0, left: 0, bottom: 34, right: 84)
    switcher.setGrid(true, animated: false)
    switcher.setEntries((0..<3).map { .init(id: String($0), title: "Page", urlString: "") }, focus: 2)
    switcher.layoutIfNeeded()
    let right = try #require(switcher.card(for: "1"))
    #expect(right.frame.maxX == size.width - 84 - 12)
    #expect(right.frame.maxY == 267)
    let before = right.frame
    switcher.beginPageZoom(at: 2, neighbors: false)
    switcher.placeZoomInSelector()
    switcher.endPageZoom()
    #expect(right.frame == before)
}

/// The next card lies over the page's card in the row, but the page is on top while fingers hold it.
@Test @MainActor func nextCardOfTheRowSlidesOverThePinchedPage() throws {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 400, height: 800))
    switcher.setEntries((0..<3).map { .init(id: String($0), title: "Page", urlString: "") }, focus: 1)
    switcher.layoutIfNeeded()
    let page = UIView(frame: switcher.bounds)
    switcher.setLivePicture(page, for: "1")
    let current = try #require(switcher.card(for: "1"))
    let next = try #require(switcher.card(for: "2"))
    let rest = next.frame
    #expect(rest.minX < current.frame.maxX)
    switcher.beginPageZoom(at: 1, neighbors: true)
    for progress in [0, 0.3, 0.6, 1] {
        switcher.updatePageZoom(progress, shift: 0.2)
        let held = page.convert(page.bounds, to: switcher)
        #expect(next.frame.minX > held.maxX, "at \(progress)")
    }
    switcher.settleBackground(showingGrid: true)
    #expect(!current.isHidden && current.titleAlpha == 0)
    switcher.placeZoomInSelector()
    #expect(current.titleAlpha == 1)
    let layer = try #require(current.superview)
    let front = try #require(layer.subviews.last as? BrowserMobileTabSwitcherView.Card)
    #expect(front.frame == rest && !page.isDescendant(of: front))
    switcher.endPageZoom()
    #expect(next.frame == rest && next.alpha == 1)
    #expect(!current.isHidden && page.isDescendant(of: current))
}

@Test func tabPinchTracksReversalAndAdjacentPages() {
    let center = CGPoint(x: 200, y: 0)
    var pinch = BrowserMobileTabPinch(origin: .page(index: 2, count: 4), start: center)
    pinch.update(scale: 0.8, center: center, width: 400)
    #expect(pinch.progress > 0 && pinch.progress < 0.4)
    #expect(pinch.pageDestination(cancelled: false) == 2)
    pinch.update(scale: 0.65, center: center, width: 400)
    #expect(pinch.pageDestination(cancelled: false) == nil)
    #expect(pinch.pageDestination(cancelled: true) == 2)
    for direction in [-1, 1] {
        pinch.update(scale: 0.65, center: CGPoint(x: 200 + 150 * direction, y: 0), width: 400)
        #expect(pinch.pageDestination(cancelled: false) == 2 - direction)
    }
    pinch.update(scale: 0.4, center: CGPoint(x: 370, y: 0), width: 400)
    #expect(pinch.pageDestination(cancelled: false) == nil)
    pinch.update(scale: 1, center: center, width: 400)
    #expect(pinch.progress == 0)
    #expect(pinch.pageDestination(cancelled: false) == 2)
    var single = BrowserMobileTabPinch(origin: .page(index: 0, count: 1), start: center)
    single.update(scale: 0.9, center: CGPoint(x: -200, y: 0), width: 400)
    #expect(single.lateralTravel == 0)
    #expect(single.pageDestination(cancelled: false) == 0)
}

@Test func tabLayoutPinchIsContinuousAndReversible() {
    for grid in [true, false] {
        var pinch = BrowserMobileTabPinch(origin: .selector(grid: grid), start: .zero)
        pinch.update(scale: grid ? 1.45 : 0.65, center: .zero, width: 400)
        #expect(pinch.progress > 0.5 && pinch.progress < 1)
        pinch.update(scale: grid ? 1.1 : 0.9, center: .zero, width: 400)
        #expect(pinch.progress > 0 && pinch.progress < 0.5)
        pinch.update(scale: 1, center: .zero, width: 400)
        #expect(pinch.progress == 0)
    }
}

@MainActor @Test func mobileChoiceListsSaveOneSelection() throws {
    let defaults = try scratchDefaults()
    for setting in BrowserMobileChoiceList.Setting.allCases {
        let list = BrowserMobileChoiceList(setting, defaults: defaults)
        list.loadViewIfNeeded()
        let section = setting == .aiSearch ? 1 : 0
        if setting == .aiSearch {
            list.tableView(list.tableView, didSelectRowAt: IndexPath(row: 0, section: 0))
            #expect(BrowserMobileAISearch.current(defaults) == .openArcChat)
        }
        let count = list.tableView(list.tableView, numberOfRowsInSection: section)
        let last = IndexPath(row: count - 1, section: section)
        list.tableView(list.tableView, didSelectRowAt: last)
        for index in 0..<count {
            let path = IndexPath(row: index, section: section)
            let cell = list.tableView(list.tableView, cellForRowAt: path)
            #expect(cell.accessoryType == (path == last ? .checkmark : .none))
        }
    }
    #expect(BrowserMobileAISearch.current(defaults) == .kagi)
}

@MainActor @Test func scrubbingBetweenLayoutsKeepsTheOriginalScrollPositionUntilCommit() throws {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    switcher.setGrid(true, animated: false)
    switcher.setEntries((0..<20).map { .init(id: String($0), title: "Page", urlString: "") }, focus: 19)
    let card = try #require(switcher.card(for: "19"))
    let original = card.frame
    let point = card.center
    switcher.beginLayoutPinch(at: point)
    switcher.updateLayoutPinch(0.5)
    let halfway = card.convert(card.bounds, to: switcher)
    #expect(halfway.width > original.width)
    #expect(card.frame == original)
    #expect(card.showsClose)
    switcher.updateLayoutPinch(1)
    let wide = card.convert(card.bounds, to: switcher)
    switcher.updateLayoutPinch(1.6)
    let overshoot = card.convert(card.bounds, to: switcher)
    #expect(overshoot.width > wide.width)
    #expect(overshoot.width < original.width * 1.4)
    #expect(switcher.isGrid)
    switcher.updateLayoutPinch(0)
    #expect(card.frame == original)
    switcher.endLayoutPinch(commit: false)
    #expect(card.frame == original)
    switcher.beginLayoutPinch(at: point)
    switcher.updateLayoutPinch(1)
    switcher.endLayoutPinch(commit: true)
    #expect(!switcher.isGrid)
    #expect(card.frame.width > halfway.width)
    #expect(switcher.position == 19)
    let scroll = try #require(switcher.subviews.compactMap { $0 as? UIScrollView }.first)
    #expect(abs(scroll.contentOffset.x - 19 * switcher.bounds.width * BrowserMobileTabSwitcherView.scrollStep) < 1)
    switcher.scrollViewDidScroll(scroll)
    #expect(switcher.position == 19)
    switcher.beginLayoutPinch(at: card.center)
    switcher.updateLayoutPinch(1)
    switcher.endLayoutPinch(commit: true)
    #expect(switcher.isGrid)
    #expect(card.frame == original)
}

@MainActor @Test func gridZoomMovesTheOriginalPageSnapshotAndKeepsTheTilesStill() throws {
    for size in [CGSize(width: 466, height: 678), CGSize(width: 951, height: 669)] {
        let switcher = BrowserMobileTabSwitcherView(frame: CGRect(origin: .zero, size: size))
        switcher.setGrid(true, animated: false)
        switcher.setEntries((0..<6).map { .init(id: String($0), title: "Page", urlString: "") }, focus: 5)
        let tile = try #require(switcher.card(for: "5"))
        let other = try #require(switcher.card(for: "4"))
        let fixed = other.frame
        let destination = tile.frame
        let page = UIView(frame: switcher.bounds)
        switcher.setLivePicture(page, for: "5")
        switcher.beginPageZoom(at: 5, neighbors: false)
        switcher.updatePageZoom(0)
        #expect(page.isDescendant(of: switcher))
        #expect(!page.isDescendant(of: tile))
        #expect(page.convert(page.bounds, to: switcher) == switcher.bounds)
        switcher.updatePageZoom(0.5)
        let middle = page.convert(page.bounds, to: switcher)
        #expect(middle.width < size.width)
        #expect(middle.width > destination.width)
        #expect(tile.frame == destination)
        #expect(!tile.isHidden && tile.titleAlpha == 1)
        #expect(!other.isHidden && other.frame == fixed)
        switcher.updatePageZoom(1, shift: 0.25, verticalOffset: 30)
        let held = page.convert(page.bounds, to: switcher)
        #expect(abs(held.midY - size.height / 2 - 30) < 1)
        #expect(held.midX > size.width / 2)
        #expect(abs(held.width - size.width * 0.32) < 1)
        switcher.settleBackground(showingGrid: true)
        switcher.placeZoomInSelector()
        #expect(tile.isDetached && !tile.isHidden && tile.titleAlpha == 1)
        #expect(tile.frame == switcher.cardFrame(index: 5, position: switcher.position))
        switcher.endPageZoom()
        #expect(!tile.isHidden)
        #expect(!tile.isDetached && tile.superview === other.superview)
        #expect(tile.livePicture === page)
        #expect(page.isDescendant(of: tile))
        #expect(tile.frame == destination)
    }
}

@MainActor @Test func pinchKeepsTheFocusedTabWhenReturningFromTheEdgeOfTheStack() throws {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 951, height: 669))
    switcher.setGrid(true, animated: false)
    switcher.setEntries((0..<18).map { .init(id: String($0), title: "Page", urlString: "") }, focus: 0)
    let scroll = try #require(switcher.subviews.compactMap { $0 as? UIScrollView }.first)
    scroll.contentOffset.y = scroll.contentSize.height - scroll.bounds.height
    switcher.scrollViewDidScroll(scroll)
    let card = try #require(switcher.card(for: "12"))
    let initial = switcher.convert(card.bounds, from: card)
    let touch = CGPoint(x: initial.midX, y: initial.midY)
    #expect(switcher.bounds.contains(touch))
    switcher.beginLayoutPinch(at: touch)
    switcher.updateLayoutPinch(1.5)
    switcher.endLayoutPinch(commit: true)
    #expect(switcher.position == 12)
    scroll.contentOffset.x += 8
    switcher.scrollViewDidScroll(scroll)
    #expect(switcher.position.rounded() == 12)
    switcher.beginLayoutPinch(at: CGPoint(x: 895, y: 324))
    switcher.updateLayoutPinch(0.7)
    #expect(!card.showsClose)
    switcher.endLayoutPinch(commit: true)
    #expect(switcher.isGrid)
    #expect(switcher.position == 12)
    #expect(abs(switcher.convert(card.bounds, from: card).midY - initial.midY) < 1)
}

@Test func quickPinchBypassesNeighborsWhileHoldingAndSlidingRevealThem() {
    var pinch = BrowserMobileTabPinch(origin: .page(index: 2, count: 5), start: .zero)
    var quick = BrowserMobilePageZoom()
    for frame in 0...24 {
        pinch.update(scale: 1 - CGFloat(frame) / 36, center: .zero, width: 400)
        quick.follow(pinch, at: Double(frame) / 60)
        #expect(quick.neighbors == 0)
    }
    #expect(pinch.pageDestination(cancelled: false) == nil)

    var diagonal = BrowserMobilePageZoom()
    for frame in 0...48 {
        let t = CGFloat(frame) / 48
        pinch.update(scale: 1 - 0.74 * t, center: CGPoint(x: t * 76, y: 0), width: 400)
        diagonal.follow(pinch, at: Double(t))
        #expect(diagonal.neighbors == 0)
    }

    var hold = BrowserMobilePageZoom()
    pinch.update(scale: 0.69, center: .zero, width: 400)
    hold.follow(pinch, at: 0)
    hold.follow(pinch, at: 0.1)
    #expect(hold.neighbors == 0)
    #expect(hold.progress > 0 && hold.progress < pinch.progress)
    hold.follow(pinch, at: 0.45)
    #expect(hold.neighbors == 0)
    hold.follow(pinch, at: 0.5)
    hold.follow(pinch, at: 0.58)
    #expect((0.29...0.32).contains(hold.neighbors))
    hold.follow(pinch, at: 0.62)
    #expect((0.49...0.51).contains(hold.neighbors))
    hold.follow(pinch, at: 1)
    #expect(hold.neighbors > 0.99)
    pinch.update(scale: 0.54, center: .zero, width: 400)
    hold.follow(pinch, at: 1.05)
    #expect(hold.neighbors > 0.99)
    hold.follow(pinch, at: 1.15)
    #expect(hold.neighbors > 0 && hold.neighbors < 0.3)
    hold.follow(pinch, at: 1.5)
    #expect(hold.neighbors == 0)

    var slide = BrowserMobilePageZoom()
    pinch.update(scale: 0.68, center: CGPoint(x: -120, y: 0), width: 400)
    slide.follow(pinch, at: 0)
    slide.follow(pinch, at: 0.08)
    #expect(slide.neighbors > 0)
    #expect(slide.shift > pinch.shift && slide.shift < 0)
    #expect(pinch.pageDestination(cancelled: false) == 3)
    pinch.update(scale: 1, center: .zero, width: 400)
    slide.follow(pinch, at: 0.5)
    #expect(abs(slide.shift) < 0.001)
    #expect(pinch.pageDestination(cancelled: false) == 2)
}

@MainActor @Test func neighboringPagesShrinkFromBeyondBothScreenEdges() {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 1376, height: 1032))
    switcher.setGrid(true, animated: false)
    switcher.setEntries((0..<3).map { .init(id: String($0), title: "Page", urlString: "") }, focus: 1)
    let pages = (0..<3).map { _ in UIView(frame: switcher.bounds) }
    for (index, page) in pages.enumerated() {
        switcher.setLivePicture(page, for: String(index))
    }
    switcher.beginPageZoom(at: 1, neighbors: true)
    for reveal: CGFloat in [0, 0.3, 0.5, 1] {
        switcher.updatePageZoom(0.46, shift: 0.07, neighbors: reveal, verticalOffset: 20)
        let frames = pages.map { $0.convert($0.bounds, to: switcher) }
        let active = frames[1]
        #expect(abs(active.height - 709) < 1)
        for frame in [frames[0], frames[2]] {
            #expect(abs(frame.height - (1032 - 323 * reveal)) < 1)
            #expect(abs(frame.midY - (516 + 20 * reveal)) < 1)
        }
        #expect(abs(frames[0].maxX - (active.minX * reveal - 27.52)) < 1)
        #expect(abs(frames[2].minX - (1376 + 27.52 - (1376 - active.maxX) * reveal)) < 1)
    }
    switcher.endPageZoom()
}

@MainActor @Test func pagePinchKeepsTheTouchedPointAndNeighborSpacing() throws {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 1376, height: 1032))
    switcher.setGrid(true, animated: false)
    switcher.setEntries((0..<2).map { .init(id: String($0), title: "Page", urlString: "") }, focus: 1)
    let page = UIView(frame: switcher.bounds)
    let other = UIView(frame: switcher.bounds)
    switcher.setLivePicture(page, for: "1")
    switcher.setLivePicture(other, for: "0")
    let tile = try #require(switcher.card(for: "1"))
    let neighbor = try #require(switcher.card(for: "0"))
    switcher.beginPageZoom(at: 1, neighbors: true)
    var motion = BrowserMobileTabPinch(origin: .page(index: 1, count: 2), start: CGPoint(x: 425, y: 516))
    for x in [650, 1090, 425] {
        let point = CGPoint(x: x, y: 554)
        motion.update(scale: 0.67, center: point, width: 1376, height: 1032)
        switcher.updatePageZoom(
            motion.progress,
            shift: motion.shift,
            neighbors: 1,
            verticalOffset: motion.verticalOffset,
        )
        let touched = page.convert(motion.start, to: switcher)
        #expect(abs(touched.x - point.x) < 1)
        #expect(abs(touched.y - point.y) < 1)
        let visible = page.convert(page.bounds, to: switcher)
        let previous = other.convert(other.bounds, to: switcher)
        #expect(abs(visible.width - 0.67 * 1376) < 1)
        #expect(abs(visible.minX - previous.maxX - 27.52) < 1)
        #expect(!tile.isHidden && tile.titleAlpha == 1 && !neighbor.isHidden)
    }
    let far = CGPoint(x: 1260, y: 360)
    motion.update(scale: 0.32, center: far, width: 1376, height: 1032)
    switcher.updatePageZoom(motion.progress, shift: motion.shift, verticalOffset: motion.verticalOffset)
    let held = page.convert(motion.start, to: switcher)
    #expect(abs(held.x - far.x) < 1 && abs(held.y - far.y) < 1)
    switcher.endPageZoom()
    #expect(!tile.isHidden && !neighbor.isHidden)
}

@Test func duoChangesGridCapacityOnFold() {
    let cover = BrowserMobileTabGrid(
        size: CGSize(width: 466, height: 678),
        insets: .init(top: 0, left: 0, bottom: 34, right: 84),
        count: 5,
        isDuo: true,
    )
    let inside = BrowserMobileTabGrid(size: CGSize(width: 951, height: 669), insets: .zero, count: 5, isDuo: true)
    #expect(cover.columns == 2)
    #expect(cover.frame(at: 1).maxX == 370)
    #expect(inside.columns == 3)
    #expect(inside.frame(at: 2).maxX == 927)
    #expect(inside.frame(at: 2).minY == inside.frame(at: 0).minY)
}

@MainActor @Test func summaryCacheIsolatedByPageContentAndProviderAndSkipsPrivateTabs() throws {
    typealias Service = BrowserMobileSummaries
    let url = "https://example.com/\(UUID())"
    let key = try #require(Service.cacheKey(url: url, text: "page", cloud: false, isPrivate: false))
    Service.remember("Lead\n## Topic\nDetail", for: key)
    let summary = try #require(Service.cached(key))
    let output = BrowserMobileSummaryViewController.formatted(summary)
    #expect(output.string == "Lead\nTopic\nDetail")
    #expect(Service.cached(Service.cacheKey(url: url, text: "new", cloud: false, isPrivate: false)) == nil)
    #expect(Service.cached(Service.cacheKey(url: url, text: "page", cloud: true, isPrivate: false)) == nil)
    #expect(Service.cacheKey(url: url, text: "page", cloud: false, isPrivate: true) == nil)
}

@MainActor @Test func summariesComeInTheAppsLanguage() {
    typealias Service = BrowserMobileSummaries
    #expect(BrowserAppLanguage.options.contains(BrowserAppLanguage.code))
    #expect(BrowserAppLanguage.englishName("ru") == "Russian")
    #expect(Service.instructions(language: "Russian").hasSuffix("in Russian, whatever language the page is in."))
    #expect(Service.instructions(language: nil).hasSuffix("answer in the page's language."))
    let keys = ["en", "ru"].map {
        Service.cacheKey(url: "https://example.com", text: "page", cloud: true, isPrivate: false, language: $0)
    }
    #expect(keys[0] != keys[1], "A new language writes the summary again")
}

@MainActor @Test func gridScrollKeepsCardContentCoordinatesAndMovesHitTargets() throws {
    let view = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 466, height: 678))
    view.setGrid(true, animated: false)
    view.setEntries((0..<24).map { .init(id: String($0), title: "Tab", urlString: "") }, focus: 0)
    view.layoutIfNeeded()
    let scroll = try #require(view.subviews.compactMap { $0 as? UIScrollView }.first)
    let card = try #require(view.card(for: "4"))
    let before = card.frame
    scroll.contentOffset.y = 320
    #expect(card.frame == before)
    let position = try #require(view.cardFrame(for: "4"))
    #expect(position == before.offsetBy(dx: 0, dy: -320))
    #expect(view.convert(card.bounds, from: card) == position)
    let menu = try #require(scroll.interactions.compactMap { $0 as? UIContextMenuInteraction }.first)
    view.menuForTab = { _, _ in UIMenu(children: []) }
    let header = CGPoint(x: position.midX, y: position.minY - 14)
    let body = CGPoint(x: position.midX, y: position.midY)
    #expect(view
        .contextMenuInteraction(menu, configurationForMenuAtLocation: scroll.convert(header, from: view)) == nil)
    #expect(view.contextMenuInteraction(menu, configurationForMenuAtLocation: scroll.convert(body, from: view)) != nil)
}

@MainActor @Test func widgetGuideKeepsBothPreviewsWithinTheirPages() throws {
    let guide = BrowserMobileHomeScreenViewController()
    func resize(to width: CGFloat) {
        guide.view.frame = CGRect(x: 0, y: 0, width: width, height: 678)
        guide.view.layoutIfNeeded()
    }
    resize(to: 374)
    let scroll = try #require(guide.view.subviews.compactMap { $0 as? UIScrollView }.first)
    let column = try #require(scroll.subviews.compactMap { $0 as? UIStackView }.first)
    let pages = try #require(column.arrangedSubviews.compactMap { $0 as? UIScrollView }.first)
    let row = try #require(pages.subviews.compactMap { $0 as? UIStackView }.first)
    #expect(row.arrangedSubviews.count == 2)
    #expect(pages.bounds.width > 0 && pages.bounds.width < 338)
    for page in row.arrangedSubviews {
        let preview = try #require(page.subviews.first)
        #expect(page.bounds.contains(preview.frame))
        #expect(preview.frame.midX == page.bounds.midX)
    }
    let indicator = try #require(column.arrangedSubviews.compactMap { $0 as? UIPageControl }.first)
    indicator.currentPage = 1
    UIView.performWithoutAnimation { indicator.sendActions(for: .valueChanged) }
    let narrowWidth = pages.bounds.width
    resize(to: 700)
    #expect(pages.bounds.width > narrowWidth)
    #expect(pages.contentOffset.x == pages.bounds.width)
    resize(to: 374)
    #expect(indicator.currentPage == 1)
    #expect(pages.contentOffset.x == narrowWidth)
}

@MainActor @Test func preferredLanguagesFollowSystemChangesWithoutOverwritingManualChoices() throws {
    let defaults = try scratchDefaults()
    typealias Translator = BrowserMobilePageTranslator
    Translator.setExcluded("de", true, in: defaults)
    #expect(Translator.excluded(defaults, preferred: ["ru-RU", "en-GB", "en-US"]) == ["ru", "en", "de"])
    Translator.setExcluded("en", false, in: defaults)
    #expect(Translator.excluded(defaults, preferred: ["en-US"]) == ["de"])
    Translator.setExcluded("en", true, in: defaults)
    #expect(Translator.excluded(defaults, preferred: []) == ["en", "de"])
}

@MainActor @Test func shortGridLayoutPreservesRubberBandOffset() throws {
    let view = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 466, height: 678))
    view.setGrid(true, animated: false)
    view.setEntries([.init(id: "a", title: "Tab", urlString: "")], focus: 0)
    view.layoutIfNeeded()
    let scroll = try #require(view.subviews.compactMap { $0 as? UIScrollView }.first)
    #expect(scroll.alwaysBounceVertical)
    for y: CGFloat in [-32, 32] {
        scroll.contentOffset.y = y
        view.setNeedsLayout()
        view.layoutIfNeeded()
        #expect(scroll.contentOffset.y == y)
    }
}

@MainActor @Test func chatChoosesAvailableLightTextModels() {
    let list = Data(
        #"{"models":[{"slug":"gpt-6-image"},{"slug":"gpt-6-mini"},{"slug":"gpt-6-luna"},{"slug":"gpt-6-nano","visibility":"hide"}]}"#
            .utf8,
    )
    #expect(BrowserMobileSummaries.models(from: list) == ["gpt-6-luna", "gpt-6-mini"])
    #expect(BrowserMobileSummaries.models(from: Data(#"{"data":[{"id":"gpt-6-mini"}]}"#.utf8)) == ["gpt-6-mini"])
}

@MainActor @Test func clearDataSwitchesPartitionWebKitStorage() {
    typealias Clear = BrowserMobileClearDataViewController
    let cache = Clear.types(for: [.cache])
    let history = Clear.types(for: [.history])
    let sites = Clear.types(for: [.sites])
    #expect(cache.contains(WKWebsiteDataTypeDiskCache))
    #expect(sites.contains(WKWebsiteDataTypeCookies))
    #expect(sites.contains(WKWebsiteDataTypeLocalStorage))
    #expect(cache.isDisjoint(with: sites) && cache.isDisjoint(with: history) && sites.isDisjoint(with: history))
    #expect(Clear.types(for: Set(Clear.Category.allCases)) == WKWebsiteDataStore.allWebsiteDataTypes())
    #expect(Clear.types(for: []).isEmpty)
}

@MainActor @Test func groupedArchiveRetainsOrderAcrossSections() {
    let now = Date()
    let entries = [0, 0, 1, 8, 10, 16, 75].enumerated().map { index, days in
        BrowserTabArchiveEntry(
            id: String(index),
            tab: .init(id: String(index), urlString: "https://example.com", spaceID: "a"),
            archivedAt: Calendar.current.date(byAdding: .day, value: -days, to: now)!.timeIntervalSince1970,
        )
    }
    let groups = BrowserMobileArchiveViewController.Section.group(entries, now: now)
    #expect(groups.map(\.entries.count) == [2, 1, 2, 1, 1])
    #expect(groups.flatMap(\.entries) == entries)
}

@MainActor @Test func licenseListPreservesEachProjectsNotice() {
    let notices = BrowserMobileLicensesViewController.notices(in: """
    <html><head><style>pre{color:red}</style></head><body>
    <h1>Credits</h1>Intro<h2>Zebra</h2><pre>Last</pre><h2>Alpha</h2>First</body></html>
    """)
    #expect(notices.map(\.name) == ["Alpha", "OpenArc", "Zebra"])
    #expect(notices[1].html.contains("Intro") && !notices[1].html.contains("First"))
    #expect(notices[2].html.contains("<pre>Last</pre>"))
    #expect(notices.allSatisfy { $0.html.contains("<style>") && $0.html.hasSuffix("</body></html>") })
}

@MainActor @Test func chatAccountShowsStatusAndSeparatesSignOutFromSignIn() {
    typealias Screen = BrowserMobileSummarySettings
    #expect(Screen.sections(accountOnly: true, signedIn: true, registered: true) == [
        [.status(connected: true)], [.switchAccount, .signOut],
    ])
    #expect(Screen.sections(accountOnly: true, signedIn: false, registered: false) == [
        [.status(connected: false)], [.signIn],
    ])
    #expect(Screen.sections(accountOnly: false, signedIn: false, registered: true) == [
        [.apple, .cloud], [.signIn, .switchAccount],
    ])
}

@MainActor @Test func pagePanelReservesSpaceOnlyForVisibleAccessories() throws {
    let row = BrowserMobilePagePanelRow(frame: CGRect(x: 0, y: 0, width: 320, height: 48))
    row.configure(title: "Desktop-Website anfordern", symbol: "desktopcomputer", identifier: "test")
    row.layoutIfNeeded()
    let label = try #require(row.subviews.compactMap { $0 as? UILabel }.first)
    #expect(label.frame.maxX == 304)
    row.trailingInset = 110
    row.layoutIfNeeded()
    #expect(label.frame.maxX == 210)
}

// MARK: - KeptSettings

/// The Keychain's stand-in: it stays when an installation's defaults go.
@MainActor private final class KeptSettings {
    var data: Data?
    var isLocked = false
    var writes = 0

    /// A copy of the app: its own defaults, this Keychain.
    func install() throws -> (defaults: UserDefaults, backup: BrowserMobileSettingsBackup) {
        let name = "browser.tests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defaults.removePersistentDomain(forName: name)
        return (defaults, BrowserMobileSettingsBackup(defaults: defaults, domain: name, storage: .init(
            read: { [self] in
                if isLocked { throw BrowserAuthSessionStoreError.keychain(errSecInteractionNotAllowed) }
                return data
            },
            write: { [self] in
                data = $0
                writes += 1
            },
        )))
    }
}

@MainActor @Test func mobileSettingsComeBackInANewInstallation() throws {
    let keychain = KeptSettings()
    let old = try keychain.install()
    #expect(old.backup.restore())
    old.defaults.set(true, forKey: BrowserMobileTabLayout.hidesBarKey)
    BrowserMobileAppLinksSetting.set(false, defaults: old.defaults)
    BrowserMobileContentBlocking.update(old.defaults, applies: false) { $0.blocksAds = false }
    old.defaults.set("device", forKey: "BrowserMobileSettings.summaryDeviceID")
    old.defaults.set(["tip"], forKey: "BrowserMobileTips.shown")
    old.backup.save()
    old.backup.save()
    #expect(keychain.writes == 1, "Unchanged settings are not written again")

    let new = try keychain.install()
    #expect(new.backup.restore())
    #expect(new.defaults.bool(forKey: BrowserMobileTabLayout.hidesBarKey))
    #expect(!BrowserMobileAppLinksSetting.opensInApps(new.defaults))
    #expect(!BrowserMobileContentBlocking.settings(new.defaults).blocks(.ads))
    #expect(new.defaults.object(forKey: "BrowserMobileSettings.summaryDeviceID") == nil)
    #expect(new.defaults.object(forKey: "BrowserMobileTips.shown") == nil)

    // The copy is for new installations: a setting taken back stays so at the next launch.
    new.defaults.removeObject(forKey: BrowserMobileTabLayout.hidesBarKey)
    #expect(new.backup.restore())
    #expect(new.defaults.object(forKey: BrowserMobileTabLayout.hidesBarKey) == nil)
}

@MainActor @Test func mobileSettingsWaitForAKeychainThatCannotBeRead() throws {
    let keychain = KeptSettings()
    let old = try keychain.install()
    old.backup.restore()
    old.defaults.set(true, forKey: BrowserMobileTabLayout.hidesBarKey)
    old.backup.save()

    let new = try keychain.install()
    keychain.isLocked = true
    #expect(!new.backup.restore())
    keychain.isLocked = false
    #expect(new.backup.restore())
    #expect(new.defaults.bool(forKey: BrowserMobileTabLayout.hidesBarKey))
}

@MainActor @Test func mobileAutoArchiveComesBackInANewInstallation() throws {
    let keychain = KeptSettings()
    func document(_ defaults: UserDefaults) throws -> BrowserMobileProfileDocument {
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let store = try BrowserSQLiteSessionStore(databaseURL: directory.appendingPathComponent("profile.sqlite"))
        return try .init(store: store, initialSnapshot: nil, preferences: defaults)
    }
    let old = try keychain.install()
    old.backup.restore()
    #expect(try document(old.defaults).setAutomaticTabArchival(lifetime: .threeDays))
    old.backup.save()

    let new = try keychain.install()
    new.backup.restore()
    let restored = try document(new.defaults)
    #expect(restored.automaticTabArchivalEnabled && restored.temporaryTabLifetime == .threeDays)
    // Once: another profile's database keeps its own choice.
    #expect(try !document(new.defaults).automaticTabArchivalEnabled)
}
