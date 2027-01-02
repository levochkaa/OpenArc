// BrowserMobilePhoneTests.swift

import AVFoundation
import Foundation
import Testing
import UIKit
import WebKit

// MARK: - Search suggestions

@Test func mobileSearchSuggestionsListTabsForAnEmptyQuery() {
    let candidates = [
        BrowserMobileSearchSuggestions.Candidate(
            tabID: "a", title: "", urlString: "https://www.apple.com/", location: nil,
        ),
        .init(tabID: "b", title: "Docs", urlString: "https://docs.example.com/", location: "Pinned in Work"),
    ]
    let suggestions = BrowserMobileSearchSuggestions(query: "  ", candidates: candidates)
    #expect(suggestions.completion == nil)
    #expect(suggestions.items.map(\.kind) == [.tab("a"), .tab("b")])
    #expect(suggestions.items.map(\.title) == ["apple.com", "Docs"], "An untitled tab shows its host")
    #expect(suggestions.items[1].subtitle == nil, "The list of tabs shows titles only")
}

@Test func mobileSearchSuggestionsListAPageOnceAcrossSchemesWWWAndFragments() {
    let candidates = [
        BrowserMobileSearchSuggestions.Candidate(
            tabID: "a", title: "Flag", urlString: "https://en.wikipedia.org/wiki/Flag#History", location: nil,
        ),
        .init(tabID: "b", title: "Flag", urlString: "http://www.en.wikipedia.org/wiki/Flag", location: nil),
        .init(tabID: "c", title: "Flags", urlString: "https://en.wikipedia.org/wiki/Flags", location: nil),
        .init(tabID: "d", title: "", urlString: "https://en.wikipedia.org/", location: nil),
        .init(tabID: "e", title: "", urlString: "https://en.wikipedia.org", location: nil),
    ]
    let empty = BrowserMobileSearchSuggestions(query: "", candidates: candidates)
    #expect(empty.items.map(\.kind) == [.tab("a"), .tab("c"), .tab("d")], "The most recent tab on a page stays")
    let typed = BrowserMobileSearchSuggestions(query: "flag", candidates: candidates)
    #expect(typed.items.map(\.kind) == [.search("flag"), .tab("a"), .tab("c")])
}

@Test func mobileSearchSuggestionsCompleteATypedHostFromOpenTabs() {
    let candidates = [
        BrowserMobileSearchSuggestions.Candidate(
            tabID: "a", title: "Apple", urlString: "https://www.apple.com/iphone", location: nil,
        ),
    ]
    let suggestions = BrowserMobileSearchSuggestions(query: "app", candidates: candidates)
    #expect(suggestions.completion == "apple.com")
    #expect(suggestions.items.map(\.kind) == [.address("apple.com"), .search("app"), .tab("a")])
    #expect(suggestions.items[0].title == "Apple")

    let exact = BrowserMobileSearchSuggestions(query: "apple.com", candidates: candidates)
    #expect(exact.completion == nil, "A host typed in full needs no completion")
    #expect(exact.items.first?.kind == .address("apple.com"))
}

@Test func mobileSearchSuggestionsTreatSpacedTextAsASearch() {
    let suggestions = BrowserMobileSearchSuggestions(query: "apple pie", candidates: [])
    #expect(suggestions.completion == nil)
    #expect(suggestions.items.map(\.kind) == [.search("apple pie")])
    let address = BrowserMobileSearchSuggestions(query: "example.org/path", candidates: [])
    #expect(address.items.map(\.kind) == [.address("example.org/path"), .search("example.org/path")])
    #expect(address.items[0].iconPage == "https://example.org/path")
}

@Test func mobileSearchSuggestionsListTheEnginesSearchesAfterAFewTabs() {
    let candidates = (1...5).map {
        BrowserMobileSearchSuggestions.Candidate(
            tabID: "t\($0)", title: "Weather \($0)", urlString: "https://w\($0).example/", location: nil,
        )
    }
    let suggestions = BrowserMobileSearchSuggestions(
        query: "weather", candidates: candidates, searches: ["Weather", "weather today", "weather tomorrow"],
    )
    #expect(suggestions.items.map(\.kind) == [
        .search("weather"), .tab("t1"), .tab("t2"), .tab("t3"),
        .search("weather today"), .search("weather tomorrow"),
    ], "The typed query is listed once, and the engine's searches follow three tabs")
}

@Test func mobileWebSuggestionsReadTheEnginesAnswer() {
    let data = Data(#"["wea",["weather","weather today"],[],{}]"#.utf8)
    #expect(BrowserMobileWebSuggestions.parse(data) == ["weather", "weather today"])
    #expect(BrowserMobileWebSuggestions.parse(Data("{}".utf8)).isEmpty)
    let url = BrowserMobileWebSuggestions.url(for: "a b&c+d")
    #expect(url?.host() == "suggestqueries.google.com")
    #expect(url?.query()?.contains("q=a%20b%26c%2Bd") == true)
}

@Test func mobileRemovedSuggestionsStayOutOnce() throws {
    let defaults = try #require(UserDefaults(suiteName: "mobileRemovedSuggestions-\(UUID().uuidString)"))
    #expect(BrowserMobileRemovedSuggestions.pages(in: defaults).isEmpty)
    BrowserMobileRemovedSuggestions.remove("https://example.com/", in: defaults)
    BrowserMobileRemovedSuggestions.remove("https://example.com/", in: defaults)
    BrowserMobileRemovedSuggestions.remove("https://apple.com/", in: defaults)
    #expect(BrowserMobileRemovedSuggestions.pages(in: defaults) == ["https://example.com/", "https://apple.com/"])
    #expect(defaults.stringArray(forKey: "BrowserMobileRemovedSuggestions")?.count == 2)
}

@MainActor @Test func mobileSearchSuggestionPutsItsSearchOrAddressInTheField() {
    let search = BrowserMobileSearchSuggestions.Item(
        kind: .search("weather today"), title: "weather today", subtitle: nil, iconPage: nil,
    )
    let address = BrowserMobileSearchSuggestions.Item(
        kind: .address("apple.com"), title: "Apple", subtitle: nil, iconPage: "https://www.apple.com/",
    )
    let tab = BrowserMobileSearchSuggestions.Item(
        kind: .tab("tab-1"), title: "Swift", subtitle: "Tab in Work", iconPage: "https://www.swift.org/blog/",
    )
    let blank = BrowserMobileSearchSuggestions.Item(kind: .tab("tab-2"), title: "Notes", subtitle: nil, iconPage: nil)
    #expect(BrowserMobileSearchPanel.slotText(search) == "weather today")
    #expect(BrowserMobileSearchPanel.slotText(address) == "apple.com")
    #expect(BrowserMobileSearchPanel.slotText(tab) == "www.swift.org/blog/")
    #expect(BrowserMobileSearchPanel.slotText(blank) == "Notes")
}

// MARK: - Tab stack

@MainActor @Test func mobileTabStackPicturesLeaveOutTheStatusBarLikeTheSwitcherCards() {
    let stack = BrowserMobileTabStackButton()
    // A picture of a 400-point-wide page, status bar included.
    let page = UIGraphicsImageRenderer(size: CGSize(width: 400, height: 800)).image { _ in }
    stack.topCrop = 60.0 / 400
    stack.setImages(front: page, back: nil)
    let rect = stack.front.layer.contentsRect
    #expect(abs(rect.minY - 60.0 / 800) < 0.0001, "The strip above the page is left out")
    let visible = 400 * BrowserMobileTabStackButton.cardSize.height / BrowserMobileTabStackButton.cardSize.width
    #expect(abs(rect.height - visible / 800) < 0.0001, "The card shows the page's top below it, at the card's shape")
    #expect(stack.back.layer.contentsRect == CGRect(x: 0, y: 0, width: 1, height: 1), "A blank card is not cropped")
}

// MARK: - Bar backdrop

@MainActor @Test func mobileCompletingFieldReplacesOrKeepsTheFilledInPart() {
    let field = BrowserMobileCompletingField()
    field.showCompletion("hub.com", after: "git")
    #expect(field.text == "github.com")
    #expect(field.typedText == "git")
    #expect(field.completion == "hub.com")

    field.deleteBackward()
    #expect(field.text == "git", "Delete removes only the filled-in part")
    #expect(field.completion == nil)
    #expect(field.lastEditDeleted)

    field.showCompletion("hub.com", after: "git")
    field.keepCompletion()
    #expect(field.text == "github.com")
    #expect(field.typedText == "github.com")

    field.showCompletion("", after: "github.com")
    #expect(field.completion == nil)
}

@MainActor @Test func mobileCompletingFieldKeepsTheFilledInPartWhenTheCaretMoves() throws {
    let field = BrowserMobileCompletingField()
    field.showCompletion("hub.com", after: "git")
    let shown = try #require(field.attributedText)
    var highlighted = false
    shown.enumerateAttribute(.backgroundColor, in: NSRange(location: 0, length: shown.length)) { value, _, _ in
        highlighted = highlighted || value != nil
    }
    #expect(!highlighted, "The highlight is drawn behind the text, so keeping it needs no rewrite")

    field.noteSelectionChange()
    #expect(field.completion == "hub.com", "The caret at the end of the typed text keeps it filled in")

    let inside = try #require(field.position(from: field.beginningOfDocument, offset: 1))
    field.selectedTextRange = field.textRange(from: inside, to: inside)
    field.noteSelectionChange()
    #expect(field.completion == nil, "Moving the caret keeps the filled-in part as text")
    #expect(field.text == "github.com")
    #expect(field.typedText == "github.com")
}

@MainActor @Test func mobileCompletingFieldTypingOverTheCaretDropsTheFilledInPart() throws {
    let field = BrowserMobileCompletingField()
    field.showCompletion("hub.com", after: "git")
    let caret = try #require(field.position(from: field.beginningOfDocument, offset: 3))
    let range = try #require(field.textRange(from: caret, to: caret))
    field.replace(range, withText: "l")
    #expect(field.text == "gitl", "A keystroke sent as a replacement types after the typed part")
    #expect(field.completion == nil)
}

@Test func mobileAutoOpenKeyboardIsOnUntilTurnedOff() throws {
    let suite = "BrowserMobileAutoOpenKeyboardTests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    #expect(BrowserMobileAutoOpenKeyboardSetting.isOn(defaults))
    BrowserMobileAutoOpenKeyboardSetting.set(false, defaults: defaults)
    #expect(!BrowserMobileAutoOpenKeyboardSetting.isOn(defaults))
    BrowserMobileAutoOpenKeyboardSetting.set(true, defaults: defaults)
    #expect(BrowserMobileAutoOpenKeyboardSetting.isOn(defaults))
}

@MainActor @Test func mobileLinkMenuTitleDropsTheSchemeAndWWW() throws {
    let url = try #require(URL(string: "https://www.example.com/a/b?c=1"))
    #expect(BrowserWebKitEngine.menuTitle(for: url) == "example.com/a/b?c=1")
    let plain = try #require(URL(string: "http://wwwexample.org/"))
    #expect(BrowserWebKitEngine.menuTitle(for: plain) == "wwwexample.org/")
    let mail = try #require(URL(string: "mailto:someone@example.com"))
    #expect(BrowserWebKitEngine.menuTitle(for: mail) == "mailto:someone@example.com")
}

@MainActor @Test func mobileLinkMenuTitleIsShortAndKeepsTheSite() throws {
    let path = String(repeating: "a", count: 2000)
    let long = try #require(URL(string: "https://www.example.com/\(path)"))
    #expect(BrowserWebKitEngine.menuTitle(for: long) == "example.com/" + path.prefix(31) + "…")
    let named = try #require(URL(string: "https://bank.example@evil.example/a"))
    #expect(BrowserWebKitEngine.menuTitle(for: named) == "evil.example/a")
    let site = "bank.example." + String(repeating: "a", count: 50) + ".evil.example"
    let hidden = try #require(URL(string: "https://\(site)/a"))
    #expect(BrowserWebKitEngine.menuTitle(for: hidden) == "…" + site.suffix(43))
}

@MainActor @Test func mobileTranslationReadsThePageLanguageFromItsText() {
    let german = BrowserMobilePageText(
        texts: [
            "Die Linden bilden eine Pflanzengattung in der Unterfamilie der Lindengewächse.",
            "",
            "Sie sind in den gemäßigten Gebieten der Nordhalbkugel weit verbreitet.",
        ],
        language: "en",
    )
    #expect(BrowserMobilePageTranslator.sourceLanguage(of: german)?.languageCode == "de")
    let numbers = BrowserMobilePageText(texts: ["42", "7"], language: "fr")
    #expect(BrowserMobilePageTranslator.sourceLanguage(of: numbers)?.languageCode == "fr")
    #expect(BrowserMobilePageTranslator.sourceLanguage(of: .init(texts: ["42"], language: " ")) == nil)
}

@Test func mobileSiteSettingsKeepTheBarPerSite() throws {
    let suite = "BrowserMobileSiteSettingsTests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    #expect(BrowserMobileSiteSettings.collapsesBar(onPage: "https://example.com/a", defaults: defaults))
    BrowserMobileSiteSettings.setCollapsesBar(false, host: "example.com", defaults: defaults)
    #expect(!BrowserMobileSiteSettings.collapsesBar(onPage: "https://www.example.com/b", defaults: defaults))
    #expect(BrowserMobileSiteSettings.collapsesBar(onPage: "https://other.org/", defaults: defaults))
    #expect(BrowserMobileSiteSettings.collapsesBar(onPage: nil, defaults: defaults))
    BrowserMobileSiteSettings.setCollapsesBar(true, host: "example.com", defaults: defaults)
    #expect(BrowserMobileSiteSettings.collapsesBar(onPage: "https://example.com/", defaults: defaults))
}

@Test func mobileBackdropMeasuresLuminanceOfPicturesAndColors() throws {
    func image(white: CGFloat, height: CGFloat = 4) throws -> CGImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        let rendered = UIGraphicsImageRenderer(size: CGSize(width: 4, height: 4), format: format).image { context in
            UIColor(white: white, alpha: 1).setFill()
            context.fill(CGRect(x: 0, y: 0, width: 4, height: height))
        }
        return try #require(rendered.cgImage)
    }
    #expect(try BrowserMobileBackdrop.luminance(of: image(white: 1, height: 2)) == nil)
    let black = try #require(BrowserMobileBackdrop.luminance(of: image(white: 0)))
    let white = try #require(BrowserMobileBackdrop.luminance(of: image(white: 1)))
    #expect(black < 0.01)
    #expect(white > 0.99)
    #expect(BrowserMobileBackdrop.isDark(luminance: black))
    #expect(!BrowserMobileBackdrop.isDark(luminance: white))
    // Pages by background: gray 128 and pure red are light; gray 100, green
    // 128 and a saturated blue are dark.
    func isDark(_ red: CGFloat, _ green: CGFloat, _ blue: CGFloat) throws -> Bool {
        let color = UIColor(red: red / 255, green: green / 255, blue: blue / 255, alpha: 1)
        return try BrowserMobileBackdrop.isDark(luminance: #require(BrowserMobileBackdrop.luminance(of: color)))
    }
    #expect(try !isDark(128, 128, 128))
    #expect(try !isDark(255, 0, 0))
    #expect(try isDark(100, 100, 100))
    #expect(try isDark(0, 128, 0))
    #expect(try isDark(53, 61, 237))
    #expect(BrowserMobileBackdrop.luminance(of: .clear) == nil)
}

@Test func statusIconsFollowThePageAtTheEdgesDespiteContrastingText() throws {
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    let renderer = UIGraphicsImageRenderer(size: CGSize(width: 32, height: 8), format: format)
    for dark in [true, false] {
        let image = renderer.image { context in
            (dark ? UIColor.blue : .white).setFill()
            context.fill(CGRect(x: 0, y: 0, width: 32, height: 8))
            (dark ? UIColor.white : .black).setFill()
            context.fill(CGRect(x: 8, y: 0, width: 16, height: 8))
            context.fill(CGRect(x: 0, y: 2, width: 32, height: 2))
        }
        #expect(try BrowserMobileBackdrop.isDarkUnderStatusIcons(#require(image.cgImage)) == dark)
    }
}

@Test func aMovingPageIsNotReadForItsColors() {
    #expect(!BrowserMobileBackdrop.isMoving(from: 500, to: 500))
    // A slow drag, either way.
    #expect(BrowserMobileBackdrop.isMoving(from: 500, to: 502))
    #expect(BrowserMobileBackdrop.isMoving(from: 500, to: 300))
    // Another page came, or the page has not appeared yet.
    #expect(!BrowserMobileBackdrop.isMoving(from: nil, to: 900))
    #expect(!BrowserMobileBackdrop.isMoving(from: 900, to: nil))
}

// MARK: - Favicons

@Test func mobileFaviconsShareAHostWithAndWithoutWWW() {
    #expect(BrowserMobileFavicons.host(forPage: "https://www.Example.com/a") == "example.com")
    #expect(BrowserMobileFavicons.host(forPage: "http://example.com") == "example.com")
    #expect(BrowserMobileFavicons.host(forPage: "about:blank") == nil)
    #expect(BrowserMobileFavicons.host(forPage: "file:///tmp/a.html") == nil)
}

@Test func mobileFaviconsRankDrawnAndSizedIconsFirstAndFallBackToFaviconICO() {
    let rows = [
        ["https://example.com/icon.svg", "icon", "", "image/svg+xml"],
        ["https://example.com/touch.png", "apple-touch-icon", "180x180", ""],
        ["https://example.com/16.png", "icon", "16x16", "image/png"],
        ["https://example.com/32.png", "icon", "32x32", "image/png"],
        ["data:image/png;base64,AAAA", "icon", "", ""],
        ["javascript:alert(1)", "icon", "", ""],
    ]
    let urls = BrowserMobileFavicons.rankedIconURLs(rows, pageURL: URL(string: "https://example.com/page?q=1"))
    #expect(urls.map(\.absoluteString) == [
        "data:image/png;base64,AAAA",
        "https://example.com/32.png",
        "https://example.com/16.png",
        "https://example.com/touch.png",
        "https://example.com/icon.svg",
        "https://example.com/favicon.ico",
    ])
}

// MARK: - Page menu

@MainActor @Test func mobileTextSizeStepsStopAtTheEnds() {
    let steps = BrowserMobilePhoneViewController.zoomSteps
    #expect(BrowserMobilePhoneViewController.nextZoom(from: 1, larger: true) == 1.15)
    #expect(BrowserMobilePhoneViewController.nextZoom(from: 1, larger: false) == 0.85)
    #expect(BrowserMobilePhoneViewController.nextZoom(from: 1.1, larger: false) == 1, "Off-step sizes snap to a step")
    #expect(BrowserMobilePhoneViewController.nextZoom(from: steps[steps.count - 1], larger: true) == steps.last)
    #expect(BrowserMobilePhoneViewController.nextZoom(from: steps[0], larger: false) == steps.first)
}

// MARK: - Tab switcher

@MainActor @Test func mobileSwitcherPagePictureReachesTheCardBottom() throws {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    switcher.pageInsets.top = 62
    let entries = (0..<3).map { BrowserMobileTabSwitcherView.Entry(id: "\($0)", title: "", urlString: "") }
    switcher.setEntries(entries, focus: 1.37)
    let format = UIGraphicsImageRendererFormat()
    format.scale = 3
    let page = UIGraphicsImageRenderer(size: CGSize(width: 402, height: 874), format: format).image { context in
        UIColor.black.setFill()
        context.fill(CGRect(x: 0, y: 0, width: 402, height: 874))
    }
    for entry in entries {
        switcher.setPicture(page, for: entry.id)
        let card = try #require(switcher.card(for: entry.id))
        card.layoutIfNeeded()
        func views(_ view: UIView) -> [UIView] { view.subviews + view.subviews.flatMap(views) }
        let picture = try #require(views(card).compactMap { $0 as? UIImageView }.first { $0.image === page })
        #expect(picture.frame.maxY > card.bounds.height - 0.001, "The picture reaches the card's bottom")
        let white = views(card).filter { $0.backgroundColor == .white && !$0.isHidden && $0.frame.height > 0 }
        #expect(white.isEmpty, "No white shows below a full page's picture")
    }
}

@MainActor @Test func mobileSwitcherCardInTheStackShapeCoversALandscapePage() throws {
    // A landscape iPad: the tab stack's card is taller than the page.
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 1180, height: 820))
    switcher.pageInsets.top = 24
    let entry = BrowserMobileTabSwitcherView.Entry(id: "0", title: "", urlString: "")
    switcher.setEntries([entry], focus: 0)
    let format = UIGraphicsImageRendererFormat()
    format.scale = 2
    let page = UIGraphicsImageRenderer(size: CGSize(width: 1180, height: 820), format: format).image { context in
        UIColor.black.setFill()
        context.fill(CGRect(x: 0, y: 0, width: 1180, height: 820))
    }
    switcher.setPicture(page, for: entry.id)
    let card = try #require(switcher.card(for: entry.id))
    let stack = BrowserMobileTabStackButton.cardSize
    let width = card.bounds.width
    card.bounds.size = CGSize(width: width, height: width * stack.height / stack.width)
    card.layoutIfNeeded()
    func views(_ view: UIView) -> [UIView] { view.subviews + view.subviews.flatMap(views) }
    let picture = try #require(views(card).compactMap { $0 as? UIImageView }.first { $0.image === page })
    #expect(picture.frame.maxY > card.bounds.height - 0.001, "The picture reaches the card's bottom")
    #expect(picture.frame.minX < 0 && picture.frame.maxX > card.bounds.width, "The page loses its sides")
    #expect(abs(picture.frame.midX - card.bounds.width / 2) < 0.001, "Evenly")
    let white = views(card).filter { $0.backgroundColor == .white && !$0.isHidden && $0.frame.height > 0 }
    #expect(white.isEmpty, "No white shows below the picture")
}

@MainActor @Test func mobileSwitcherCardShowsTheStartOfAPageTakenBeforeTheTurn() throws {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    switcher.pageInsets.top = 62
    let entry = BrowserMobileTabSwitcherView.Entry(id: "0", title: "", urlString: "")
    switcher.setEntries([entry], focus: 0)
    let page = UIGraphicsImageRenderer(size: CGSize(width: 874, height: 402)).image { _ in }
    switcher.setPicture(page, for: entry.id)
    let card = try #require(switcher.card(for: entry.id))
    card.layoutIfNeeded()
    func views(_ view: UIView) -> [UIView] { view.subviews + view.subviews.flatMap(views) }
    let picture = try #require(views(card).compactMap { $0 as? UIImageView }.first { $0.image === page })
    #expect(abs(picture.frame.minX) < 0.001 && abs(picture.frame.minY) < 0.001, "The page's corner is the card's")
    #expect(picture.frame.maxX > card.bounds.width && picture.frame.maxY > card.bounds.height - 0.001)
}

@MainActor @Test func mobileSwitcherCardsBunchOlderTabsLeftAndSpaceTheNewestOut() {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    switcher.pageInsets.top = 62
    let entries = (0..<4).map { BrowserMobileTabSwitcherView.Entry(id: "\($0)", title: "", urlString: "") }
    switcher.setEntries(entries, focus: 2)
    let width: CGFloat = 402
    let focused = switcher.cardFrame(index: 2, position: 2)
    #expect(abs(focused.minX - width * 0.211) < 0.5)
    #expect(abs(focused.height - 874 * BrowserMobileTabSwitcherView.cardHeightShare) < 0.5)
    #expect(abs(focused.height / focused.width - (874 - 62) / width) < 0.01, "Cards show the page below the status bar")

    let newest = switcher.cardFrame(index: 3, position: 2)
    let step = BrowserMobileTabSwitcherView.forwardStep + BrowserMobileTabSwitcherView.newestExtraStep
    #expect(abs(newest.minX - focused.minX - width * step) < 0.5)
    #expect(abs(
        switcher.cardFrame(index: 3, position: 1).minX - switcher.cardFrame(index: 2, position: 1).minX
            - width * step,
    ) < 0.5, "The newest card keeps its extra room once a step away")

    let older = switcher.cardFrame(index: 1, position: 2)
    let oldest = switcher.cardFrame(index: 0, position: 2)
    #expect(abs(focused.minX - older.minX - width * BrowserMobileTabSwitcherView.backwardStep) < 0.5)
    #expect(focused.minX - older.minX > older.minX - oldest.minX, "Older cards bunch up")
    #expect(oldest.minX < older.minX)

    switcher.setEntries([entries[0]], focus: 0)
    let lone = switcher.cardFrame(index: 0, position: 0)
    #expect(abs(lone.midX - width / 2) < 0.5, "A lone card sits in the middle")

    switcher.setEntries(Array(entries[0..<2]), focus: 0)
    let first = switcher.cardFrame(index: 0, position: 0)
    #expect(abs(first.midX - width / 2) < 0.5, "The first card sits in the middle at the row's start")
    #expect(abs(
        switcher.cardFrame(index: 1, position: 0).minX - first.minX
            - width * BrowserMobileTabSwitcherView.forwardStep,
    ) < 0.5)
    let last = switcher.cardFrame(index: 1, position: 1)
    #expect(abs(last.midX - width / 2) < 0.5, "The last card sits in the middle at the row's end")
    #expect(abs(last.height / last.width - (874 - 62) / width) < 0.0001, "No rounding in the card's shape")
    #expect(
        last.minX - switcher.cardFrame(index: 0, position: 1).minX
            < width * BrowserMobileTabSwitcherView.backwardStep,
        "At the row's end the older card comes closer",
    )
}

@MainActor @Test func olderSwitcherCardsFollowTheOneUnderTheFinger() throws {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    switcher.pageInsets.top = 62
    let entries = (0..<4).map { BrowserMobileTabSwitcherView.Entry(id: "\($0)", title: "", urlString: "") }
    switcher.setEntries(entries, focus: 2)
    let cards = try entries.map { try #require(switcher.card(for: $0.id)) }
    let rest = cards.map(\.frame)
    let dim = cards[1].depthDim

    switcher.recede(behind: "2", offset: 175)
    let isStill = UIAccessibility.isReduceMotionEnabled
    #expect(cards[2].frame == rest[2] && cards[3].frame == rest[3], "The newer card stays")
    #expect(isStill || (6...10).contains(rest[1].minX - cards[1].frame.minX))
    #expect(isStill || (0.985...0.995).contains(cards[1].frame.height / rest[1].height))
    #expect(abs(cards[1].frame.midY - rest[1].midY) < 0.01)
    #expect(isStill || cards[1].depthDim > dim)
    #expect(isStill || cards[0].frame.minX < rest[0].minX && cards[0].frame.height < rest[0].height)

    switcher.recede(behind: "2", offset: -120)
    #expect(cards[2].frame == rest[2] && cards[3].frame == rest[3])
    #expect(isStill || (5...12).contains(cards[1].frame.minX - rest[1].minX), "Older cards come forward")
    #expect(isStill || cards[1].frame.height > rest[1].height && cards[1].depthDim < dim)
    #expect(isStill || cards[0].frame.minX > rest[0].minX)
    switcher.recede(behind: "2", offset: -2000)
    #expect(isStill || abs(cards[1].frame.minX - rest[2].minX) < 0.01, "The next card takes the place, and no more")
    #expect(isStill || abs(cards[0].frame.minX - rest[1].minX) < 0.01)
    #expect(isStill || cards[1].depthDim == 0 && cards[1].titleAlpha == 1)

    switcher.recede(behind: "3", offset: 136)
    #expect(isStill || (14...22).contains(rest[2].minX - cards[2].frame.minX), "So does the card in the middle")
    #expect(isStill || (4...8).contains(rest[1].minX - cards[1].frame.minX))
    switcher.recede(behind: "3", offset: -115)
    #expect(isStill || (17...26).contains(cards[2].frame.minX - rest[2].minX))
    #expect(cards[2].frame.size == rest[2].size && cards[3].frame == rest[3])
    switcher.recede(behind: "0", offset: 175)
    #expect(cards.map(\.frame) == rest, "Nothing is behind the oldest card")
    switcher.recede(behind: "gone", offset: 175)
    #expect(cards.map(\.frame) == rest)
}

@MainActor @Test func mobileSwitcherCardsOutrunTheDraggingFinger() {
    let width: CGFloat = 402
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: width, height: 874))
    let entries = (0..<4).map { BrowserMobileTabSwitcherView.Entry(id: "\($0)", title: "", urlString: "") }
    switcher.setEntries(entries, focus: 2)
    let drag = UIScrollView()
    drag.contentOffset.x = width * BrowserMobileTabSwitcherView.scrollStep
    switcher.scrollViewDidScroll(drag)
    #expect(switcher.position == 1, "One scroll step moves the row one card")
    drag.contentOffset.x += 1
    switcher.scrollViewDidScroll(drag)
    #expect(switcher.position > 1, "Scrolling past a card still moves it")
    let travel = switcher.cardFrame(index: 2, position: 1).minX - switcher.cardFrame(index: 2, position: 2).minX
    let ratio = travel / (width * BrowserMobileTabSwitcherView.scrollStep)
    #expect(ratio > 1.3 && ratio < 1.5, "A dragged card moves about 1.4 times as far as the finger")
}

@Test func mobileFaviconsPlateOnlyIconsThatVanishOnDarkBackgrounds() throws {
    func icon(_ color: UIColor, background: UIColor?) throws -> CGImage {
        let format = UIGraphicsImageRendererFormat()
        format.scale = 1
        format.opaque = false
        let rendered = UIGraphicsImageRenderer(size: CGSize(width: 16, height: 16), format: format).image { context in
            if let background {
                background.setFill()
                context.fill(CGRect(x: 0, y: 0, width: 16, height: 16))
            }
            color.setFill()
            context.fill(CGRect(x: 4, y: 4, width: 8, height: 8))
        }
        return try #require(rendered.cgImage)
    }
    #expect(try BrowserMobileFavicons.isTooDarkForDarkBackground(icon(.black, background: nil)))
    #expect(try !BrowserMobileFavicons.isTooDarkForDarkBackground(icon(.black, background: .white)))
    #expect(try !BrowserMobileFavicons.isTooDarkForDarkBackground(icon(.systemRed, background: nil)))
    #expect(try !BrowserMobileFavicons.isTooDarkForDarkBackground(icon(.white, background: nil)))
}

@Test func mobileFaviconsRejectBlankIcons() throws {
    let format = UIGraphicsImageRendererFormat()
    format.scale = 1
    format.opaque = false
    let renderer = UIGraphicsImageRenderer(size: CGSize(width: 16, height: 16), format: format)
    let blank = try #require(renderer.image { _ in }.cgImage)
    let mark = try #require(renderer.image { context in
        UIColor.black.setFill()
        context.fill(CGRect(x: 6, y: 6, width: 4, height: 4))
    }
    .cgImage)
    #expect(BrowserMobileFavicons.isBlank(blank))
    #expect(!BrowserMobileFavicons.isBlank(mark))
}

// MARK: - Bar and panels

@MainActor @Test func mobileBarSwapsItsSideControlsOverTheSwitcher() {
    let bar = BrowserMobilePhoneBarView(frame: CGRect(x: 0, y: 0, width: 402, height: 86))
    bar.layoutIfNeeded()
    #expect(bar.spacesButton.alpha == 0 && !bar.spacesButton.isUserInteractionEnabled)
    #expect(bar.background.effect != nil)
    bar.setShowsSwitcherControls(true)
    #expect(bar.tabStack.alpha == 0 && !bar.tabStack.isUserInteractionEnabled)
    #expect(bar.moreButton.alpha == 0 && bar.settingsButton.alpha == 1 && bar.spacesButton.alpha == 1)
    #expect(bar.plusButton.alpha == 1, "New Tab stays in place")
    #expect(bar.background.effect == nil, "The switcher shows through the bar")
    #expect(bar.settingsButton.frame == bar.moreButton.frame)
    #expect(abs(bar.spacesButton.center.y - bar.plusButton.center.y) < 0.5)
    bar.setShowsSwitcherControls(false)
    #expect(bar.tabStack.alpha == 1 && bar.moreButton.alpha == 1 && bar.settingsButton.alpha == 0)
    #expect(bar.background.effect != nil)
}

/// Scrolls `scrolling` through `offsets` the way the phone shell does, with
/// a bar of `travel` points whose every move makes WebKit report the page's
/// offset again from inside the move, and returns the bar's share hidden.
private func barHidden(
    scrolling: inout BrowserMobileBarScrolling, through offsets: [CGFloat], travel: CGFloat = 44,
    startingAt start: CGFloat = 0,
) -> CGFloat {
    var hidden = start
    func scrolled(to offset: CGFloat) {
        let delta = scrolling.offsetChanged(to: offset)
        let movement = scrolling.barMovement(forPageDelta: delta)
        guard movement != 0 else { return }
        let next = min(max(hidden + movement / travel, 0), 1)
        guard next != hidden else { return }
        hidden = next
        scrolled(to: offset)
    }
    for offset in offsets {
        scrolled(to: offset)
    }
    return hidden
}

@Test func mobileBarSlidesPointForPointWhileThePageReportsItsOffsetAgain() {
    var scrolling = BrowserMobileBarScrolling()
    scrolling.reset(offset: 300)
    let down = barHidden(scrolling: &scrolling, through: [301, 302, 303, 304])
    #expect(abs(down - 4.0 / 44) < 0.0001, "Four points of page move the bar four points, not all the way")
    #expect(scrolling.lastOffset == 304)

    let half = barHidden(
        scrolling: &scrolling,
        through: Array(stride(from: 305, through: 322, by: 1)),
        startingAt: down,
    )
    #expect(abs(half - 0.5) < 0.0001)
}

@Test func mobileBarComesBackOnlyAfterThePageMovesBackSevenPoints() {
    var scrolling = BrowserMobileBarScrolling()
    scrolling.reset(offset: 500)
    let start: CGFloat = 0.5
    let settling = barHidden(scrolling: &scrolling, through: [499, 498, 497, 496, 495, 494, 493], startingAt: start)
    #expect(settling == start, "Seven points back leave the bar where it is")
    let back = barHidden(scrolling: &scrolling, through: [492, 491], startingAt: settling)
    #expect(abs(back - (start - 2.0 / 44)) < 0.0001, "Past seven points it follows the page again")
}

@Test func mobileBarLetGoGoesDownFromTheMiddleOn() {
    func rest(at hidden: CGFloat, pageLeft: CGFloat = 1000) -> CGFloat {
        BrowserMobileBarScrolling.rest(hidden: hidden, barLeft: 44 * (1 - hidden), pageLeft: pageLeft)
    }
    #expect(rest(at: 0.49) == 0)
    #expect(rest(at: 0.5) == 1)
    #expect(rest(at: 0.95) == 1)
    #expect(rest(at: 0.5, pageLeft: 21) == 0, "The page's end would come down with the bar")
}

@Test func mobileBarCalledBackStaysThroughTheRestOfAFlick() {
    var scrolling = BrowserMobileBarScrolling()
    func moves(finger: Bool, flick: Bool) -> Bool { scrolling.carriesBar(isTracking: finger, isDecelerating: flick) }
    let script = moves(finger: false, flick: false)
    let finger = moves(finger: true, flick: false)
    let flick = moves(finger: false, flick: true)
    #expect(!script && finger && flick)
    scrolling.letGo()
    let rest = moves(finger: false, flick: true)
    let nextFinger = moves(finger: true, flick: false)
    let nextFlick = moves(finger: false, flick: true)
    #expect(!rest && nextFinger && nextFlick)
}

@Test func mobileBarScrollingKeepsItsSlackThroughRepeatedOffsets() {
    var scrolling = BrowserMobileBarScrolling()
    scrolling.reset(offset: 100)
    for offset: CGFloat in [97, 97, 94, 94, 94] {
        #expect(scrolling.barMovement(forPageDelta: scrolling.offsetChanged(to: offset)) == 0)
    }
    #expect(
        scrolling.barMovement(forPageDelta: scrolling.offsetChanged(to: 92)) == -2,
        "An offset reported twice does not start the count over",
    )
    #expect(scrolling.barMovement(forPageDelta: scrolling.offsetChanged(to: 93)) == 1, "Down moves it at once")
}

@MainActor @Test func mobilePageMenuBorrowsAndReturnsTheNewTabCapsule() {
    let bar = BrowserMobilePhoneBarView(frame: CGRect(x: 0, y: 0, width: 402, height: 80))
    bar.layoutIfNeeded()
    let panel = BrowserMobilePagePanel(frame: CGRect(x: 0, y: 0, width: 402, height: 500))
    let capsule = bar.plusCapsule
    for width: CGFloat in [402, 951] {
        bar.frame.size.width = width
        bar.layoutIfNeeded()
        panel.frame.size.width = width
        let start = bar.plusButton.frame
        panel.takeCapsule(from: bar)
        #expect(capsule.superview === panel)
        #expect(capsule.frame == start)
        #expect(bar.plusGlyph.alpha == 1)
        panel.setAddressExpanded(true)
        let expected = min(width - BrowserMobilePagePanel.margin * 2, BrowserMobilePagePanel.maxContentWidth)
        #expect(capsule.frame.width == expected)
        #expect(abs(capsule.frame.midX - width / 2) < 1)
        #expect(capsule.layer.cornerRadius == BrowserMobilePagePanel.rowHeight / 2)
        #expect(bar.plusGlyph.alpha == 0)
        #expect(capsule.hitTest(bar.plusGlyph.center, with: nil)?.accessibilityIdentifier == "browser.address")
        panel.setAddressExpanded(false)
        #expect(capsule.frame == start)
        panel.returnCapsule()
        #expect(capsule.superview === bar.plusButton)
        #expect(bar.plusButton.hitTest(bar.plusGlyph.center, with: nil) === bar.plusButton)
        // Tapping the URL hands off to search without a closing animation.
        panel.takeCapsule(from: bar)
        panel.setAddressExpanded(true)
        panel.returnCapsule()
        #expect(capsule.frame == bar.plusButton.bounds)
        #expect(bar.plusGlyph.alpha == 1)
        #expect(capsule.subviews == [bar.plusGlyph])
    }
}

@MainActor private func descendant<V: UIView>(of view: UIView, _ identifier: String, as _: V.Type = V.self) -> V? {
    if view.accessibilityIdentifier == identifier, let found = view as? V { return found }
    return view.subviews.lazy.compactMap { descendant(of: $0, identifier, as: V.self) }.first
}

@MainActor @Test(arguments: [
    ("a-very-long-name-of-a-site.accounts.example.com", true),
    ("file:///private/var/mobile/Containers/Data/a.html", false),
]) func aLongAddressKeepsThePartThatNamesIt(address: String, isWebHost: Bool) throws {
    let bar = BrowserMobilePhoneBarView(frame: CGRect(x: 0, y: 0, width: 402, height: 80))
    let panel = BrowserMobilePagePanel(frame: CGRect(x: 0, y: 0, width: 402, height: 500))
    panel.takeCapsule(from: bar)
    panel.setAddressExpanded(true)
    panel.update(
        host: address, isWebHost: isWebHost, canGoBack: false, canGoForward: false, isLoading: false,
        canCopy: true, canReload: true, tiles: [], display: nil, siteSettings: nil,
    )
    func label(in view: UIView) -> UILabel? {
        if let label = view as? UILabel, label.text == address { return label }
        return view.subviews.lazy.compactMap(label(in:)).first
    }
    let label = try #require(label(in: panel))
    let clip = try #require(label.superview)
    try #require(label.frame.width > clip.bounds.width, "The address is too long for the row")
    if isWebHost {
        #expect(label.frame.maxX == clip.bounds.maxX, "A site's end names its owner")
    } else {
        #expect(label.frame.minX == 0, "An address without a site shows its start")
    }
}

@MainActor @Test(arguments: [
    (59, nil, false), (60, nil, true), (20, 299, false), (20, 300, true), (0, 900, false), (-80, 900, false),
] as [(CGFloat, CGFloat?, Bool)])
func backSwipeClosesAPageMenuSheetWhenFarOrFastEnough(distance: CGFloat, releaseSpeed: CGFloat?, closes: Bool) {
    #expect(BrowserMobilePageMenuSheet.closes(distance: distance, releaseSpeed: releaseSpeed) == closes)
}

@MainActor @Test func pageMenuEndsWithDownloadsAndAppSettings() throws {
    let panel = BrowserMobilePagePanel(frame: CGRect(x: 0, y: 0, width: 402, height: 900))
    // A file has neither another version of its site nor choices for one; Downloads and App Settings work on any page.
    panel.update(
        host: "a.pdf", isWebHost: false, canGoBack: false, canGoForward: false, isLoading: false, canCopy: false,
        canReload: true, tiles: [],
        display: .init(
            zoomPercent: 100, canZoomOut: true, canZoomIn: true, prefersDesktop: false, canRequestSite: false,
        ),
        siteSettings: nil,
    )
    panel.layoutIfNeeded()
    var opened = 0
    panel.onDownloads = { opened += 1 }
    let row: UIControl = try #require(descendant(of: panel, "browser.downloads"))
    row.sendActions(for: .touchUpInside)
    #expect(opened == 1)
    panel.onAppSettings = { opened += 1 }
    let settings: UIControl = try #require(descendant(of: panel, "browser.appSettings"))
    settings.sendActions(for: .touchUpInside)
    #expect(opened == 2)
    let frame = settings.convert(settings.bounds, to: panel)
    #expect(frame.maxY == panel.contentHeight(width: 402), "It is the menu's last row")
    #expect(row.convert(row.bounds, to: panel).maxY == frame.minY, "In one card with Downloads")
    let desktop: UIControl = try #require(descendant(of: panel, "browser.desktopSite"))
    #expect(!desktop.isEnabled)
}

@MainActor @Test func pageMenuCardsOpenInPlaceOneAtATime() throws {
    let panel = BrowserMobilePagePanel(frame: CGRect(x: 0, y: 0, width: 402, height: 500))
    var turned = [Bool]()
    let site = (0..<3).map { index in
        BrowserMobilePagePanel.Switch(
            title: "\(index)", symbol: "gear", identifier: "switch\(index)", isOn: true, isBlocking: true,
        ) { turned.append($0) }
    }
    panel.update(
        host: "example.com", canGoBack: false, canGoForward: false, isLoading: false, canCopy: true, canReload: true,
        tiles: [], display: .init(zoomPercent: 100, canZoomOut: true, canZoomIn: true, prefersDesktop: false),
        siteSettings: site,
    )
    var openedAppSettings = false
    panel.onAppSettings = { openedAppSettings = true }
    let closed = panel.contentHeight(width: 402)
    #expect(!panel.isExpanded)

    let header = try #require(descendant(of: panel, "browser.blocking", as: UIControl.self))
    header.sendActions(for: .touchUpInside)
    let row = BrowserMobilePagePanel.optionHeight
    #expect(panel.contentHeight(width: 402) == closed + row * 3, "Three switches")
    try #require(descendant(of: panel, "switch1.row", as: UIControl.self)).sendActions(for: .touchUpInside)
    #expect(turned == [false], "A tap on the row turns its switch")
    #expect(try #require(descendant(of: panel, "switch1", as: UISwitch.self)).isOn == false)
    try #require(descendant(of: panel, "browser.appSettings", as: UIControl.self))
        .sendActions(for: .touchUpInside)
    #expect(openedAppSettings)
    #expect(panel.isExpanded, "The card stays open under App Settings")

    try #require(descendant(of: panel, "browser.displayOptions", as: UIControl.self)).sendActions(for: .touchUpInside)
    let options: CGFloat = if #available(iOS 18, *) { 3 } else { 2 }
    #expect(
        panel.contentHeight(width: 402) == closed + row * options,
        "The other card closed, and Reader Mode is only a tile",
    )

    // Too tall for its frame, the rows scroll, and only a drag down from their top moves the panel.
    panel.frame.size.height = 300
    panel.layoutIfNeeded()
    let rows = try #require(panel.subviews.compactMap { $0 as? UIScrollView }.first)
    #expect(rows.contentOffset.y > 0, "The rows scrolled for the card that opened")
    #expect(!panel.dragMovesPanel(at: CGPoint(x: 200, y: 200), downward: true))
    // A little too tall, as the open menu is on a phone: the menu ends with the last card, not in the middle of it.
    panel.frame.size.height = panel.contentHeight(width: 402) - 40
    header.sendActions(for: .touchUpInside)
    #expect(rows.contentOffset.y > 0)
    #expect(abs(rows.contentOffset.y - (rows.contentSize.height - rows.bounds.height)) < 0.5)
    panel.frame.size.height = 300
    panel.layoutIfNeeded()
    rows.contentOffset.y = 0
    #expect(panel.dragMovesPanel(at: CGPoint(x: 200, y: 200), downward: true))
    #expect(!panel.dragMovesPanel(at: CGPoint(x: 200, y: 200), downward: false))
    #expect(panel.dragMovesPanel(at: CGPoint(x: 200, y: 30), downward: false), "The address row holds the panel")
    panel.frame.size.height = 900
    panel.layoutIfNeeded()
    #expect(panel.dragMovesPanel(at: CGPoint(x: 200, y: 200), downward: false))

    // However it was left, the menu opens at its smallest.
    for identifier in ["browser.displayOptions", "browser.blocking"] {
        try #require(descendant(of: panel, identifier, as: UIControl.self)).sendActions(for: .touchUpInside)
        #expect(panel.isExpanded)
        panel.collapse()
        #expect(!panel.isExpanded)
        #expect(panel.contentHeight(width: 402) == closed)
        #expect(rows.contentOffset.y == 0)
    }
}

@MainActor @Test func switchesOfTheSiteStandInTheirCards() throws {
    let panel = BrowserMobilePagePanel(frame: CGRect(x: 0, y: 0, width: 402, height: 900))
    let site = [("block1", true), ("block2", true), ("dark", false)].map { identifier, isBlocking in
        BrowserMobilePagePanel.Switch(
            title: identifier, symbol: "gear", identifier: identifier, isOn: true, isBlocking: isBlocking,
        ) { _ in }
    }
    func update(_ site: [BrowserMobilePagePanel.Switch]?) {
        panel.update(
            host: "example.com", canGoBack: false, canGoForward: false, isLoading: false, canCopy: true,
            canReload: true, tiles: [],
            display: .init(zoomPercent: 100, canZoomOut: true, canZoomIn: true, prefersDesktop: false),
            siteSettings: site,
        )
    }
    update(site)
    let closed = panel.contentHeight(width: 402)
    let row = BrowserMobilePagePanel.optionHeight
    let options: CGFloat = if #available(iOS 18, *) { 3 } else { 2 }
    let blocking = try #require(descendant(of: panel, "browser.blocking", as: UIControl.self))
    let display = try #require(descendant(of: panel, "browser.displayOptions", as: UIControl.self))
    blocking.sendActions(for: .touchUpInside)
    #expect(panel.contentHeight(width: 402) == closed + row * 2)
    #expect(try #require(descendant(of: panel, "block1.row", as: UIControl.self)).alpha == 1)
    display.sendActions(for: .touchUpInside)
    #expect(panel.contentHeight(width: 402) == closed + row * (options + 1))
    #expect(try #require(descendant(of: panel, "dark.row", as: UIControl.self)).alpha == 1)

    // A file has no site to choose for.
    update(nil)
    #expect(panel.contentHeight(width: 402) == closed + row * options)
    #expect(!blocking.isEnabled)
    #expect(display.isEnabled)
}

@MainActor @Test func siteSwitchesOfThePageMenuChangeOnlyTheirSite() throws {
    let suite = "PageMenuSiteSwitches.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    var changes = 0
    func item(_ identifier: String, host: String = "example.com") throws -> BrowserMobilePagePanel.Switch {
        try #require(BrowserMobileSiteSettings.switches(host: host, defaults: defaults) { changes += 1 }
            .first { $0.identifier == "browser.siteSettings." + identifier })
    }
    try item("collapseBar").action(false)
    #expect(changes == 0, "The page need not load again for the bar")
    #expect(try !item("collapseBar").isOn)
    for block in ["block.popups", "block.annoyances", "block.ads"] {
        #expect(try item(block).isOn)
        try item(block).action(false)
        #expect(try !item(block).isOn)
        #expect(try item(block, host: "other.org").isOn)
    }
    #expect(changes == 3)
}

@MainActor @Test func mobileSearchPanelMovesOnlyWhenTheSuggestionsAreAtTheTop() {
    let panel = BrowserMobileSearchPanel(frame: CGRect(x: 0, y: 0, width: 402, height: 400))
    panel.prepare(text: "")
    panel.setFieldExpanded(false)
    #expect(!panel.isFieldExpanded)
    #expect(!panel.field.isFirstResponder, "Preparing does not bring up the keyboard")
    panel.setFieldExpanded(true)
    #expect(panel.isFieldExpanded)
    #expect(panel.dragMovesPanel(at: CGPoint(x: 200, y: 20), downward: false), "The field area always moves it")
    #expect(panel.dragMovesPanel(at: CGPoint(x: 200, y: 200), downward: true))
    #expect(!panel.dragMovesPanel(at: CGPoint(x: 200, y: 200), downward: false), "Up over suggestions scrolls")
}

@MainActor @Test func mobileSearchFieldStaysACenteredColumnOnWideScreens() throws {
    for width: CGFloat in [402, 951] {
        let panel = BrowserMobileSearchPanel(frame: CGRect(x: 0, y: 0, width: width, height: 400))
        panel.prepare(text: "")
        panel.setFieldExpanded(true)
        panel.layoutIfNeeded()
        let holder = try #require(panel.field.superview)
        let capsule = holder.convert(holder.bounds, to: panel)
        let expected = min(width - BrowserMobileSearchPanel.margin * 2, BrowserMobileSearchPanel.maxFieldWidth)
        #expect(abs(capsule.width - expected) < 0.5)
        #expect(abs(capsule.midX - width / 2) < 1, "The field sits in the middle")
    }
}

@MainActor @Test func mobileSearchFieldHandlesKeystrokesThatLandBeforeTheFilledInPart() {
    let panel = BrowserMobileSearchPanel(frame: CGRect(x: 0, y: 0, width: 402, height: 400))
    // Incognito asks the web for nothing.
    panel.isIncognito = true
    panel.candidates = [.init(tabID: "a", title: "Google", urlString: "https://google.com/", location: nil)]
    let field = panel.field
    field.text = "google.co"
    field.sendActions(for: .editingChanged)
    #expect(field.text == "google.com")
    #expect(field.completion == "m")

    // The last letter arrives in place, before the highlighted one.
    field.text = "google.comm"
    field.sendActions(for: .editingChanged)
    #expect(field.text == "google.com", "The typed host is whole, with nothing left filled in")
    #expect(field.completion == nil)

    panel.prepare(text: "")
    field.text = "g"
    field.sendActions(for: .editingChanged)
    #expect(field.text == "google.com")
    // Delete arrives in place too, taking the typed letter.
    field.text = "oogle.com"
    field.sendActions(for: .editingChanged)
    #expect(field.text == "g", "Delete takes away the filled-in part")
    #expect(field.completion == nil)
    #expect(field.lastEditDeleted)
}

// MARK: - Settings

@Test func mobileSearchEngineSettingDefaultsToGoogleAndKeepsTheChoice() throws {
    let suite = "BrowserMobileSearchEngineTests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    #expect(BrowserMobileSearchEngineSetting.current(defaults) == .google)
    BrowserMobileSearchEngineSetting.set(.duckDuckGo, defaults: defaults)
    #expect(BrowserMobileSearchEngineSetting.current(defaults) == .duckDuckGo)
    let resolver = BrowserNavigationResolver { BrowserMobileSearchEngineSetting.current(defaults) }
    #expect(resolver.resolve("open arc")?.resolvedURLString.hasPrefix("https://duckduckgo.com/") == true)
}

// MARK: - Content blocking

@MainActor @Test func mobileContentBlockingKeepsPerSiteListsUnderTheSharedKey() throws {
    let name = "BrowserMobileContentBlockingTests.\(UUID().uuidString)"
    let defaults = try #require(UserDefaults(suiteName: name))
    defer { defaults.removePersistentDomain(forName: name) }
    let page = "https://www.news.example/story"
    #expect(BrowserMobileContentBlocking.blocks(.ads, onPage: page, defaults: defaults))

    BrowserMobileContentBlocking.setBlocks(.ads, false, onPage: page, defaults: defaults, applies: false)
    #expect(!BrowserMobileContentBlocking.blocks(.ads, onPage: "https://news.example/", defaults: defaults))
    #expect(BrowserMobileContentBlocking.blocks(.trackers, onPage: page, defaults: defaults))
    #expect(BrowserMobileContentBlocking.blocks(.ads, onPage: "https://other.example/", defaults: defaults))
    #expect(defaults.data(forKey: "browser.settings.contentBlocking") != nil)

    BrowserMobileContentBlocking.update(defaults, applies: false) { $0.blocksTrackers = false }
    #expect(!BrowserMobileContentBlocking.blocks(.trackers, onPage: "https://other.example/", defaults: defaults))
}

// MARK: - Load error

@MainActor @Test func mobileLoadErrorCentersItsFaceAndWordsAboveTheBar() throws {
    let view = BrowserMobileLoadErrorView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    view.contentInsets = UIEdgeInsets(top: 62, left: 0, bottom: 76, right: 0)
    view.setMessage("A server with the specified hostname could not be found.")
    view.layoutIfNeeded()
    let labels = view.subviews.compactMap { $0 as? UILabel }
    let face = try #require(view.subviews.first)
    let message = try #require(labels.last { !$0.isHidden })
    #expect(abs(face.frame.midX - 201) < 1)
    let middle = (face.frame.minY + message.frame.maxY) / 2
    #expect(abs(middle - (62 + 874 - 76) / 2) < 1, "The face and the words center between the status bar and the bar")
    #expect(!view.subviews.contains { $0 is UIButton }, "Reloading stays in the page menu")

    view.setMessage(nil)
    #expect(message.isHidden)
}

@MainActor @Test func mobileLoadErrorGivesTheFacesRoomToTheWordsOnAShortWindow() throws {
    let view = BrowserMobileLoadErrorView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    let text = "The certificate for this server is invalid."
    view.setMessage(text, details: "www.example.com\nCN: other.example\nCA: Test Issuer")
    view.layoutIfNeeded()
    let face = try #require(view.subviews.first)
    let details = try #require(view.subviews.compactMap { $0 as? UILabel }.last)
    #expect(!face.isHidden && !details.isHidden)
    view.frame = CGRect(x: 0, y: 0, width: 874, height: 320)
    view.layoutIfNeeded()
    #expect(face.isHidden)
    #expect(details.frame.maxY <= 320)
    view.setMessage(text)
    view.layoutIfNeeded()
    #expect(!face.isHidden && details.isHidden)
}

@MainActor @Test func mobileLoadErrorCentersOnTheScreenBesideACameraColumn() throws {
    let view = BrowserMobileLoadErrorView(frame: CGRect(x: 0, y: 0, width: 466, height: 678))
    view.contentInsets = UIEdgeInsets(top: 0, left: 0, bottom: 76, right: 84)
    view.setMessage("A server with the specified hostname could not be found.")
    view.layoutIfNeeded()
    let face = try #require(view.subviews.first)
    let message = try #require(view.subviews.compactMap { $0 as? UILabel }.last { !$0.isHidden })
    #expect(abs(face.frame.midX - 233) < 1, "The face centers on the screen, not beside the camera")
    #expect(message.frame.maxX <= 466 - 84 - 16, "The words stay clear of the camera column")
}

// MARK: - Home logo

@MainActor @Test func mobileHomeLogoTurnsByTheAngleTheFingerPasses() {
    let center = CGPoint(x: 200, y: 400)
    func point(_ degrees: CGFloat, _ distance: CGFloat) -> CGPoint {
        CGPoint(
            x: center.x + distance * cos(degrees * .pi / 180), y: center.y + distance * sin(degrees * .pi / 180),
        )
    }
    for distance in [40, 100, 180] as [CGFloat] {
        let turn = stride(from: 0, to: 90, by: 5).reduce(CGFloat(0)) { turn, degrees in
            turn + BrowserMobileHomeLogo.wheelTurn(
                from: point(CGFloat(degrees), distance), to: point(CGFloat(degrees) + 5, distance), around: center,
            )
        }
        #expect(abs(turn - .pi / 2) < 0.0001, "A quarter circle turns it a quarter, however far the finger is")
    }
    let across = BrowserMobileHomeLogo.wheelTurn(from: point(170, 90), to: point(-170, 90), around: center)
    #expect(abs(across - 20 * .pi / 180) < 0.0001, "It goes on past the half turn")
    #expect(
        BrowserMobileHomeLogo.wheelTurn(from: point(0, 140), to: point(0, 155), around: center) == 0,
        "Moving away from the center does not turn it",
    )
    #expect(BrowserMobileHomeLogo.wheelTurn(from: point(0, 2), to: point(90, 15), around: center) == 0)
    for distance in [60, 200] as [CGFloat] {
        let speed = BrowserMobileHomeLogo.flingSpeed(
            at: point(0, distance), velocity: CGPoint(x: 300, y: 480), around: center,
        )
        #expect(abs(speed - 10) < 0.0001, "A fling is as strong however far from the center the finger is")
    }
}

@MainActor @Test func mobileHomeLogoFliesOnToAnUprightTurnAheadOrRollsToTheNearest() {
    func turns(_ degrees: CGFloat, _ velocity: CGFloat) -> CGFloat {
        BrowserMobileHomeLogo.landing(spin: degrees * .pi / 180, velocity: velocity) / (2 * .pi)
    }
    #expect(turns(90, 34) == 3, "A strong fling lands turns ahead")
    #expect(turns(-90, -34) == -3)
    #expect(turns(64, 3.7) == 1, "Let go moving slowly, it still goes on, not back")
    #expect(turns(-64, -3.7) == -1)
    #expect(turns(64, -3.7) == 0, "Moving back, it goes back")
    #expect(turns(400, 3.7) == 2)
    #expect(turns(23, 1) == 0, "At rest it rolls to the nearest")
    #expect(turns(183, 0) == 1)
}

@Test func mobileHomeLogoTicksFiveTimesAQuarterTurn() {
    var time = 0.0
    // Turns from `start` to `end` in steps of a degree, `seconds` each.
    func count(
        _ ticks: inout BrowserMobileHomeLogoTicks,
        from start: Int,
        to end: Int,
        every seconds: Double = 1,
    ) -> Int {
        var count = 0
        for degrees in stride(from: start, through: end, by: start < end ? 1 : -1) {
            time += seconds
            if ticks.pass(CGFloat(degrees) * .pi / 180, at: time) { count += 1 }
        }
        return count
    }
    var ticks = BrowserMobileHomeLogoTicks()
    #expect(count(&ticks, from: 0, to: 90) == 5)
    #expect(count(&ticks, from: 90, to: 0) == 5, "Back over the same quarter")
    #expect(count(&ticks, from: 0, to: 720) == 40, "Whole turns keep the count")
    #expect(count(&ticks, from: 0, to: -90) == 5, "A jump by whole turns is no turn")
    var resting = BrowserMobileHomeLogoTicks()
    var rattles = 0
    for degrees in [8.5, 10.5, 8.5, 10.5, 8.5] {
        time += 1
        if resting.pass(degrees * .pi / 180, at: time) { rattles += 1 }
    }
    #expect(rattles == 1, "A finger resting between two stops does not rattle")
    var flung = BrowserMobileHomeLogoTicks()
    #expect(count(&flung, from: 0, to: 720, every: 0.0005) <= 12, "A fast spin stays under 34 ticks a second")
}

@MainActor @Test func mobileHomeLogoMarkFillsItsWidth() {
    let size = BrowserMobileHomeLogoMark.size
    #expect(size.width == 150)
    #expect((85...100).contains(size.height))
    let path = BrowserMobileHomeLogoMark.path("M 0,0 L 10,0 Q 10,10 0,10 C 0,8 0,4 0,0 Z")
    #expect(path.boundingBoxOfPath == CGRect(x: 0, y: 0, width: 10, height: 10))
}

@Test func mobileHomeLogoHasColorsOfItsOwnForEveryAppIcon() {
    let looks = BrowserMobileAppIcon.allCases.map { BrowserMobileHomeLogoLook(icon: $0) }
    for (index, look) in looks.enumerated() {
        #expect(!look.outline.isEmpty && !look.leg.isEmpty && !look.arch.isEmpty)
        #expect(looks.firstIndex(of: look) == index, "No two icons look the same on the home")
    }
}

@MainActor @Test func mobileSettingsExportListsOpenTabsWithoutPrivateOrBlankOnes() {
    func tab(_ id: String, _ url: String, isPrivate: Bool = false) -> BrowserMobileTab {
        var tab = BrowserMobileTab(
            id: id,
            runtimeID: id,
            urlString: url,
            title: "",
            state: .init(url: URL(string: url)),
        )
        tab.isPrivate = isPrivate
        return tab
    }
    #expect(BrowserMobilePhoneSettingsViewController.exportedURLs([
        tab("a", "https://example.com/"), tab("b", "about:blank"),
        tab("c", "https://private.example/", isPrivate: true), tab("d", "https://en.wikipedia.org/"),
    ]) == "https://example.com/\nhttps://en.wikipedia.org/")
    #expect(BrowserMobilePhoneSettingsViewController.exportedURLs([tab("b", "about:blank")]) == nil)
}

@Test func mobileAppLinksOpenOnlyFromATapThatLeavesTheSite() throws {
    let page = URL(string: "https://news.example/story")
    let other = URL(string: "https://www.youtube.com/watch?v=1")
    #expect(BrowserMobileAppLinksSetting.mayOpenInApp(other, from: page, isUserAction: true, isMainFrame: true))
    #expect(!BrowserMobileAppLinksSetting.mayOpenInApp(other, from: page, isUserAction: false, isMainFrame: true))
    #expect(!BrowserMobileAppLinksSetting.mayOpenInApp(other, from: page, isUserAction: true, isMainFrame: false))
    #expect(!BrowserMobileAppLinksSetting.mayOpenInApp(
        URL(string: "https://news.example/next"), from: page, isUserAction: true, isMainFrame: true,
    ))
    #expect(!BrowserMobileAppLinksSetting.mayOpenInApp(
        URL(string: "http://plain.example/"), from: page, isUserAction: true, isMainFrame: true,
    ))
    let defaults = try #require(UserDefaults(suiteName: "app-links-\(UUID())"))
    #expect(BrowserMobileAppLinksSetting.opensInApps(defaults))
    BrowserMobileAppLinksSetting.set(false, defaults: defaults)
    #expect(!BrowserMobileAppLinksSetting.opensInApps(defaults))
}

@Test func mobileLinkChainCoversTheRedirectsOfATapAndOfAnotherAppsLink() throws {
    let short = try #require(URL(string: "https://short.example/1"))
    let video = URL(string: "https://www.youtube.com/watch?v=1")
    let begin = DispatchTime.now()
    var chain = BrowserMobileLinkChain()
    #expect(!chain.mayOpenInApp(video, now: begin))
    chain.navigate(isUserAction: true, now: begin)
    chain.navigate(isUserAction: false, now: begin + .seconds(3))
    #expect(chain.mayOpenInApp(video, now: begin + .seconds(15)))
    #expect(!chain.mayOpenInApp(video, now: begin + .seconds(16)), "A page left alone goes by itself.")
    chain.leave(now: begin)
    #expect(!chain.mayOpenInApp(video, now: begin), "An app has opened already.")
    chain.navigate(isUserAction: true, now: begin + .seconds(1))
    #expect(chain.hasJustLeft(now: begin), "The page's script still counts as the person.")
    chain.navigate(isUserAction: true, now: begin + .seconds(3))
    #expect(!chain.hasJustLeft(now: begin + .seconds(3)))
    chain.navigate(isUserAction: true, isHistory: true, now: begin)
    #expect(!chain.mayOpenInApp(video, now: begin))

    for isLoading in [true, false] {
        chain.load(nil)
        chain.receive(short, isLoading: isLoading, now: begin)
        if !isLoading { chain.load(short, now: begin) }
        chain.navigate(isUserAction: false, now: begin)
        #expect(chain.mayOpenInApp(video, now: begin))
        #expect(!chain.mayOpenInApp(URL(string: "https://Short.example/2"), now: begin), "Its own app was passed over.")
    }
    chain.navigate(isUserAction: true, now: begin)
    #expect(chain.mayOpenInApp(short, now: begin), "The person went on from there.")
    chain.receive(short, isLoading: false, now: begin)
    chain.load(video, now: begin)
    #expect(!chain.mayOpenInApp(short, now: begin), "The person typed another address.")
}

@Test func mobileOtherAppAddressesGoToTheirAppsAndOnlyTappedCallsSkipTheQuestion() throws {
    func url(_ string: String) throws -> URL { try #require(URL(string: string)) }
    for address in ["instagram://media?id=1", "itms-appss://apps.apple.com/app/id1", "tel:+100", "mailto:a@b.c"] {
        #expect(try BrowserMobileOtherAppAddress.matches(url(address)))
    }
    for address in ["https://a.example/", "http://a.example/", "about:blank", "data:text/plain,a", "blob:https://a"] {
        #expect(try !BrowserMobileOtherAppAddress.matches(url(address)))
    }
    #expect(try BrowserMobileOtherAppAddress.opensWithoutAsking(url("tel:+100"), isUserAction: true))
    #expect(try !BrowserMobileOtherAppAddress.opensWithoutAsking(url("tel:+100"), isUserAction: false))
    #expect(try !BrowserMobileOtherAppAddress.opensWithoutAsking(url("instagram://media"), isUserAction: true))
    #expect(try BrowserMobileOtherAppAddress.question(for: url("itms-apps://x")) == "Open this page in “App Store”?")
    #expect(try BrowserMobileOtherAppAddress.question(for: url("instagram://x")) == "Open this page in another app?")
}

@MainActor @Test func mobileStatusBandOnlyFillsTheExposedInset() throws {
    let band = BrowserMobileStatusBand(frame: CGRect(x: 0, y: 0, width: 402, height: 62))
    band.layoutIfNeeded()
    let blur = try #require(band.subviews.compactMap { $0 as? UIVisualEffectView }.first)
    let gap = try #require(band.subviews.first)
    band.setColor(.white)
    band.setScrollDistance(0)
    #expect(blur.isHidden && gap.frame == band.bounds)
    #expect(!band.isUserInteractionEnabled && !band.pageUnderClock)
    band.setScrollDistance(31)
    #expect(!blur.isHidden && gap.frame.height == 31 && gap.alpha == 1)
    band.setScrollDistance(600)
    #expect(gap.frame.isEmpty && band.pageUnderClock)
    #expect(blur.mask?.bounds == band.bounds)
    band.setColor(.black)
    #expect(gap.frame.isEmpty && blur.contentView.backgroundColor == nil)
    band.setScrollDistance(-20)
    #expect(blur.isHidden && gap.frame == band.bounds && gap.backgroundColor == .black)
    band.frame.size.height = 0
    band.setScrollDistance(300)
    #expect(blur.isHidden && !band.pageUnderClock)
}

@MainActor @Test func mobileStatusBandStaysSolidOverAPinnedHeader() throws {
    let band = BrowserMobileStatusBand(frame: CGRect(x: 0, y: 0, width: 820, height: 32))
    let blur = try #require(band.subviews.compactMap { $0 as? UIVisualEffectView }.first)
    let gap = try #require(band.subviews.first)
    band.isPinned = true
    band.setScrollDistance(600)
    #expect(blur.isHidden && gap.frame == band.bounds && !band.pageUnderClock)
    band.isPinned = false
    #expect(!blur.isHidden && gap.frame.isEmpty, "Without the header the page shows under the clock at once")
}

@MainActor @Test func mobileStatusBandHoldsItsBlurAfterTheAppComesBack() throws {
    let scene = try #require(UIApplication.shared.connectedScenes.lazy.compactMap { $0 as? UIWindowScene }.first)
    let window = UIWindow(windowScene: scene)
    let band = BrowserMobileStatusBand(frame: CGRect(x: 0, y: 0, width: 820, height: 32))
    window.addSubview(band)
    band.setScrollDistance(600)
    let held = try #require(band.animator).fractionComplete
    #expect(held < 0.2)
    // The system runs the held animation out while the app is away.
    band.animator?.fractionComplete = 1
    NotificationCenter.default.post(name: UIScene.willEnterForegroundNotification, object: nil)
    #expect(band.animator?.fractionComplete == held)
    band.removeFromSuperview()
    #expect(band.animator == nil)
}

// MARK: - Pull to refresh

@MainActor @Test func pullToRefreshRingFillsBetweenItsStartAndTheReloadThreshold() {
    #expect(BrowserPullToRefresh.progress(pull: 0) == 0)
    #expect(BrowserPullToRefresh.progress(pull: BrowserPullToRefresh.ringStart) == 0)
    let halfway = (BrowserPullToRefresh.ringStart + BrowserPullToRefresh.threshold) / 2
    #expect(abs(BrowserPullToRefresh.progress(pull: halfway) - 0.5) < 0.001)
    #expect(BrowserPullToRefresh.progress(pull: BrowserPullToRefresh.threshold) == 1)
    #expect(BrowserPullToRefresh.progress(pull: 400) == 1, "A longer pull keeps the ring whole")
}

// MARK: - Download toasts

@MainActor @Test func downloadToastSaysWhatItsDownloadIsDoing() {
    var download = BrowserMobileDownload(
        id: UUID(), filename: "sample.zip", sourceURL: nil, status: .downloading,
        receivedBytes: 1_300_000, totalBytes: 3_000_000, error: nil,
    )
    let received = ByteCountFormatter.string(fromByteCount: 1_300_000, countStyle: .file)
    let total = ByteCountFormatter.string(fromByteCount: 3_000_000, countStyle: .file)
    let progress = String(format: String(localized: "downloads.toast.progress", table: "Mobile"), received, total)
    #expect(BrowserMobileDownloadToasts.subtitle(for: download) == progress)
    download.totalBytes = nil
    #expect(BrowserMobileDownloadToasts.subtitle(for: download) == received, "An unknown size shows what arrived")
    download.status = .completed
    let open = BrowserMobileDownloadToasts.subtitle(for: download)
    download.status = .saving
    #expect(BrowserMobileDownloadToasts.subtitle(for: download) == open, "Saving already reads as done")
    download.status = .cancelled
    #expect(BrowserMobileDownloadToasts.subtitle(for: download) != open)
    download.status = .failed
    download.error = "The download failed."
    #expect(BrowserMobileDownloadToasts.subtitle(for: download) == "The download failed.")
}

@MainActor @Test func downloadQuestionOffersTheFilesLinkAndKeepsDownloadTheMainButton() throws {
    let link = try #require(URL(string: "https://files.example.com/movie.mkv?token=1"))
    var download = BrowserMobileDownload(
        id: UUID(), filename: "movie.mkv", sourceURL: link, status: .downloading,
        receivedBytes: 0, totalBytes: 3_700_000_000, error: nil,
    )
    let start = String(localized: "downloads.confirm.download", table: "Mobile")
    let copy = String(localized: "Copy Link", table: "Mobile")
    let cancel = String(localized: "Cancel", table: "Mobile")
    let alert = BrowserMobilePhoneViewController.downloadAlert(for: download) { _ in }
    #expect(alert.actions.map(\.title) == [start, copy, cancel])
    #expect(alert.preferredAction?.title == start)
    #expect(alert.actions.last?.style == .cancel)
    #expect(download.linkURL == link)

    download.isGenerated = true
    let generated = BrowserMobilePhoneViewController.downloadAlert(for: download) { _ in }
    #expect(generated.actions.map(\.title) == [start, cancel], "The page's address is not the file's")
    #expect(generated.preferredAction?.title == start)
}

@Test func switcherCardPulledDownGivesHarderAndHarder() {
    #expect(BrowserMobileTabSwitcherView.liftedOffset(translation: -120) == -120)
    #expect(BrowserMobileTabSwitcherView.liftedOffset(translation: 0) == 0)
    #expect(BrowserMobileTabSwitcherView.liftedOffset(translation: 25) == 50)
    #expect(BrowserMobileTabSwitcherView.liftedOffset(translation: 100) == 100)
    #expect(BrowserMobileTabSwitcherView.liftedOffset(translation: 400) == 200)
}

@Test func shortLiftOutOfTheBarOpensSearchUnlessTheFingerHeadsDown() {
    #expect(BrowserMobilePhoneViewController.barLiftOpensSearch(travel: 40, velocity: -170))
    #expect(BrowserMobilePhoneViewController.barLiftOpensSearch(travel: 4, velocity: -900))
    #expect(BrowserMobilePhoneViewController.barLiftOpensSearch(travel: 120, velocity: 0))
    #expect(!BrowserMobilePhoneViewController.barLiftOpensSearch(travel: 120, velocity: 300))
    #expect(!BrowserMobilePhoneViewController.barLiftOpensSearch(travel: 30, velocity: 0))
    #expect(!BrowserMobilePhoneViewController.barLiftOpensSearch(travel: 8, velocity: -200))
}

@Test func edgeSwipeLandsOnlyPastTheMiddleOfTheScreen() {
    typealias Phone = BrowserMobilePhoneViewController
    #expect(Phone.edgeSwipeLands(isRow: true, travel: 300, width: 402, velocity: 200), "A slow swipe across lands")
    #expect(
        !Phone.edgeSwipeLands(isRow: true, travel: 140, width: 402, velocity: 1500),
        "A quick flick let go near the edge springs back",
    )
    #expect(!Phone.edgeSwipeLands(isRow: true, travel: 300, width: 402, velocity: -600), "A flick back cancels")
    #expect(!Phone.edgeSwipeLands(isRow: false, travel: 300, width: 402, velocity: 0))
}

@Test(arguments: [744, 874, 1032, 1376] as [CGFloat])
func edgeSwipeOnAWideScreenTakesNoMoreThanAPagesOwn(width: CGFloat) {
    typealias Phone = BrowserMobilePhoneViewController
    #expect(Phone.edgeSwipeLands(isRow: true, travel: 200, width: width, velocity: 0), "A slow swipe")
    #expect(!Phone.edgeSwipeLands(isRow: true, travel: 170, width: width, velocity: 300), "Short and slow")
    #expect(Phone.edgeSwipeLands(isRow: true, travel: 90, width: width, velocity: 600), "A flick")
    #expect(!Phone.edgeSwipeLands(isRow: true, travel: 400, width: width, velocity: -600), "A flick back cancels")
    #expect(!Phone.edgeSwipeLands(isRow: false, travel: 60, width: width, velocity: 900))
}

@Test func leftEdgeClosesATabWithAPreviousOneOrTheOnlyTab() {
    typealias Phone = BrowserMobilePhoneViewController
    #expect(Phone.leftEdgeCloses(index: 0, count: 1), "The only tab closes onto the home")
    #expect(Phone.leftEdgeCloses(index: 2, count: 3), "A tab with a previous one closes into it")
    #expect(!Phone.leftEdgeCloses(index: 0, count: 3), "The oldest of several stays")
}

@Test func barSwipePageTrailsTheFingerOnACriticallyDampedSpring() {
    // A finger moving at a steady 233 points a second: the page settles
    // 2v/ω behind it, about 33 points, and never passes it.
    var state: (position: CGFloat, velocity: CGFloat) = (0, 0)
    var finger: CGFloat = 0
    for _ in 0..<54 {
        finger += 233.0 / 60
        state = BrowserMobilePhoneViewController.followStep(
            position: state.position, velocity: state.velocity, target: finger, time: 1.0 / 60,
        )
        #expect(state.position <= finger)
    }
    let lag = finger - state.position
    #expect(abs(lag - 2 * 233 / BrowserMobilePhoneViewController.followStiffness) < 2)

    // Held still, it closes the gap without going past.
    for _ in 0..<60 {
        state = BrowserMobilePhoneViewController.followStep(
            position: state.position, velocity: state.velocity, target: finger, time: 1.0 / 60,
        )
        #expect(state.position <= finger + 0.001)
    }
    #expect(abs(state.position - finger) < 0.5)
}

@MainActor @Test func mobileSwitcherKeepsTheMiddleCardWhenTheScreenTurns() {
    let switcher = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    let entries = (0..<6).map { BrowserMobileTabSwitcherView.Entry(id: "\($0)", title: "", urlString: "") }
    switcher.setEntries(entries, focus: 2)
    switcher.layoutIfNeeded()
    #expect(switcher.position == 2)
    switcher.frame = CGRect(x: 0, y: 0, width: 874, height: 402)
    switcher.layoutIfNeeded()
    #expect(switcher.position == 2, "Landscape keeps the same card in the middle")
    switcher.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
    switcher.layoutIfNeeded()
    #expect(switcher.position == 2, "So does turning back")
}

@MainActor @Test func pullToRefreshStretchFollowsTheFingerThenGives() {
    #expect(BrowserPullToRefresh.stretch(0) == 0)
    #expect(abs(BrowserPullToRefresh.stretch(10) - 10) < 0.2, "One to one at first")
    #expect(abs(BrowserPullToRefresh.stretch(175) - 145) < 2)
    #expect(abs(BrowserPullToRefresh.stretch(350) - 248) < 2)
    #expect(BrowserPullToRefresh.stretch(5000) < 850)
    for travel in [20.0, 175, 350] {
        let back = BrowserPullToRefresh.travel(forStretch: BrowserPullToRefresh.stretch(travel))
        #expect(abs(back - travel) < 0.01)
    }
}

@Test func loadingLineHeadSettlesOnTheProgressWithoutPassingIt() {
    var position: CGFloat = 0
    var velocity: CGFloat = 0
    var farthest: CGFloat = 0
    for _ in 0..<60 {
        (position, velocity) = BrowserMobileLoadingLine.headStep(
            position: position, velocity: velocity, target: 402, time: 1.0 / 60,
        )
        farthest = max(farthest, position)
    }
    #expect(farthest <= 402.5, "Critically damped: the head never runs past the progress")
    #expect(abs(position - 402) < 2, "It gets there within a second")
}

@MainActor @Test func loadingLineShowsWhileAPageLoadsAndStartsOverForAnotherPage() {
    let line = BrowserMobileLoadingLine(frame: CGRect(x: 0, y: 0, width: 402, height: 20))
    #expect(line.alpha == 0)
    line.update(pageID: "a", isLoading: true, progress: 0.3)
    #expect(line.alpha == 1)
    line.update(pageID: "b", isLoading: false, progress: 1)
    #expect(line.alpha == 0, "Another page that is not loading shows no line")
}

@MainActor @Test func barControlsFadeWithItsSlideAndTheStripExpandsItOnlyWhenAllTheWayDown() {
    let bar = BrowserMobilePhoneBarView()
    bar.setCollapseProgress(0.4)
    #expect(abs(bar.plusButton.alpha - 0.6) < 0.001)
    #expect(!bar.isCollapsed)
    bar.setCollapseProgress(1)
    #expect(bar.plusButton.alpha == 0)
    #expect(bar.isCollapsed)
    bar.setCollapseProgress(0)
    #expect(bar.plusButton.alpha == 1 && !bar.isCollapsed)
}

// MARK: - Voice assistant

@Test func voiceAssistantBarsRestAsDotsAndRiseWithTheVoiceMostInTheMiddle() {
    typealias View = BrowserMobileVoiceAssistantView
    let quiet = View.barHeight(index: 5, count: 11, phase: .listening, level: 0, time: 0)
    #expect(quiet == View.restingBarHeight, "Silence leaves dots")
    let middle = View.barHeight(index: 5, count: 11, phase: .listening, level: 1, time: 0)
    let edge = View.barHeight(index: 0, count: 11, phase: .listening, level: 1, time: 0)
    #expect(middle > edge, "The voice raises the middle bars most")
    for index in 0..<11 {
        for phase in [BrowserMobileVoiceAssistant.Phase.listening, .thinking, .speaking] {
            let height = View.barHeight(index: index, count: 11, phase: phase, level: 1, time: 0.37)
            #expect(height >= View.restingBarHeight && height <= View.tallestBar)
        }
    }
}

@Test func voiceAssistantInstructionsCarryThePageAndKeepAnswersShort() {
    typealias Assistant = BrowserMobileVoiceAssistant
    let long = String(repeating: "a", count: Assistant.pageTextLimit + 500)
    let text = Assistant.instructions(
        page: .init(title: "Linden", url: "https://example.com/linden", text: long),
        language: "Turkish",
    )
    #expect(text.contains("Always answer in Turkish."))
    #expect(text.contains("\"Linden\" at https://example.com/linden"))
    #expect(text.contains("short spoken sentences"))
    #expect(!text.contains(String(repeating: "a", count: Assistant.pageTextLimit + 1)), "The page text is cut")
    #expect(!Assistant.instructions(page: nil, language: nil).contains("web page"), "No page, no page context")
}

@Test func dictationLevelMapsSilenceToZeroAndFullScaleToOne() throws {
    let format = try #require(AVAudioFormat(standardFormatWithSampleRate: 48000, channels: 1))
    let buffer = try #require(AVAudioPCMBuffer(pcmFormat: format, frameCapacity: 256))
    buffer.frameLength = 256
    #expect(BrowserMobileDictation.level(of: buffer) == 0)
    for index in 0..<256 {
        buffer.floatChannelData?[0][index] = 1
    }
    #expect(BrowserMobileDictation.level(of: buffer) == 1)
}

@Test func tipsShowOnceInOrderAFewPagesApart() {
    typealias Tips = BrowserMobileTips
    let between = Tips.pagesBetweenTips
    #expect(Tips.nextTip(shown: 0, pagesSinceTip: between, count: 6) == 0)
    #expect(Tips.nextTip(shown: 2, pagesSinceTip: between + 3, count: 6) == 2)
    #expect(Tips.nextTip(shown: 2, pagesSinceTip: between - 1, count: 6) == nil, "Too soon after the last one")
    #expect(Tips.nextTip(shown: 6, pagesSinceTip: between, count: 6) == nil, "Every tip has shown")
    #expect(Tips.counter(index: 2, count: 6) == "TIP 3/6")
}

@MainActor @Test func tipsStoreTheirProgressAndPutTheGlyphInTheLine() throws {
    let defaults = try #require(UserDefaults(suiteName: "BrowserMobileTipsTests"))
    defaults.removePersistentDomain(forName: "BrowserMobileTipsTests")
    #expect(BrowserMobileTips.shownCount(defaults) == 0)
    BrowserMobileTips.setShownCount(3, defaults: defaults)
    #expect(BrowserMobileTips.shownCount(defaults) == 3)
    defaults.removePersistentDomain(forName: "BrowserMobileTipsTests")

    let tips = BrowserMobileTips.all
    #expect(tips.count == 6)
    #expect(tips.allSatisfy { $0.subtitle.components(separatedBy: "%@").count == 2 }, "One glyph in each line")
    let line = BrowserMobileTipView.subtitle("Tap the %@ to create a shortcut", symbol: "pin")
    #expect(line.string.hasPrefix("Tap the "))
    #expect(line.string.hasSuffix(" to create a shortcut"))
    #expect(line.attribute(.attachment, at: 8, effectiveRange: nil) is NSTextAttachment)
}

@MainActor @Test func tipCardStaysClearOfTheBarAndOfItsOwnTitle() throws {
    /// The card's frame, and the gap between the title and the line under it.
    func layOut(_ subtitle: String) throws -> (card: CGRect, gap: CGFloat, line: CGFloat) {
        let tip = BrowserMobileTips.Tip(title: "Title", subtitle: subtitle, symbol: "plus", target: .plus)
        let view = BrowserMobileTipView(tip: tip, index: 0, count: 6)
        view.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
        view.controlsMiddle = 800
        view.layoutIfNeeded()
        let card = try #require(view.subviews.first { $0.accessibilityIdentifier == "browser.tip.card" })
        let labels = card.subviews.compactMap { $0 as? UILabel }
        try #require(labels.count == 2)
        return (card.frame, labels[1].frame.minY - labels[0].frame.maxY, labels[1].frame.height)
    }
    let short = try layOut("Tap the %@")
    let long = try layOut("Swipe the %@ sideways, to the left or to the right, to come back to your last tab")
    let barTop = 800 - BrowserMobilePhoneBarView.controlTopInset - BrowserMobilePhoneBarView.controlHeight / 2
    #expect(short.card.maxY == barTop - 8)
    #expect(long.card.maxY == short.card.maxY)
    #expect(long.line > short.line * 1.5, "The long line wraps")
    #expect(abs(long.gap - short.gap) < 1.5, "A wrapped line keeps its distance from the title")
    #expect(abs(long.card.height - short.card.height - (long.line - short.line)) < 1.5)
}

@Test func gridSwipeResistsOnlyTheRightwardPull() {
    let offset = BrowserMobileTabSwitcherView.gridSwipeOffset(translation:)
    #expect(offset(-265) == -265)
    #expect(offset(0) == 0)
    #expect(abs(offset(1) - 1) < 0.01)
    #expect(abs(offset(265) - 101) < 2)
    #expect(offset(530) > offset(265))
    #expect(offset(530) - offset(265) < offset(265))
}

@MainActor @Test func gridSwipeClosesOnlyOnLeftwardIntent() {
    func commits(_ dx: CGFloat, _ velocity: CGFloat) -> Bool {
        BrowserMobileTabSwitcherView.commitsGridSwipe(translation: dx, velocity: velocity, width: 200)
    }
    #expect(commits(-86, 0))
    #expect(commits(-18, -810))
    #expect(!commits(-23, -50))
    #expect(!commits(-100, 620))
    #expect(!commits(115, 810))
}

@MainActor @Test func tabMenuBelongsOnlyToTheGridAndKeepsItsCloseGlyph() throws {
    let view = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    view.setEntries([.init(id: "one", title: "Page", urlString: "")], focus: 0)
    let scroll = try #require(view.subviews.compactMap { $0 as? UIScrollView }.first)
    func menus() -> [UIContextMenuInteraction] { scroll.interactions.compactMap { $0 as? UIContextMenuInteraction } }
    #expect(menus().isEmpty)
    view.setGrid(true, animated: false)
    #expect(menus().count == 1)
    let card = try #require(view.card(for: "one"))
    let preview = card.previewCopy()
    #expect(preview.showsClose)
    #expect(!card.previewCopy(movingLivePicture: true).showsClose)
    view.setGrid(false, animated: false)
    #expect(menus().isEmpty)
    view.setGrid(true, animated: false)
    #expect(menus().count == 1)
}

@MainActor @Test func gridCloseRetainsSurvivingPreviewsAndFillsTheGap() throws {
    let view = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    let entries = (0..<5).map { BrowserMobileTabSwitcherView.Entry(id: String($0), title: "", urlString: "") }
    view.setGrid(true, animated: false)
    view.setEntries(entries, focus: 0)
    let survivor = try #require(view.card(for: "2"))
    let target = try #require(view.cardFrame(for: "1"))
    var closed = [String]()
    view.onClose = { closed.append($0) }
    view.requestClose("1")
    view.requestClose("1")
    #expect(closed == ["1"])
    #expect(view.card(for: "1") == nil)
    #expect(view.card(for: "2") === survivor)
    #expect(view.cardFrame(for: "2") == target)
    #expect(view.entries.map(\.id) == ["0", "2", "3", "4"])
}

@Test func siteSearchKeepsQueriesInTheSelectedSite() throws {
    let sites = BrowserMobileSiteSearch.catalog
    let github = try #require(BrowserMobileSiteSearch.match("GITHUB  ", sites: sites))
    #expect(github.keyword == "github.com")
    #expect(Set(sites.map(\.keyword)).count == sites.count)
    #expect(sites.allSatisfy { coreSiteSearchIsUsable(keyword: $0.keyword, urlTemplate: $0.urlTemplate) })
    let panel = BrowserMobileSearchSuggestions(
        query: "a & b",
        candidates: [],
        searches: ["unrelated"],
        ai: .chatGPT,
        scope: github,
    )
    #expect(panel.items.map(\.kind) == [.address("https://github.com/search?q=a+%26+b")])
    #expect(panel.completion == nil && panel.assistant == nil)
    #expect(BrowserMobileSearchSuggestions(query: "", candidates: [], scope: github).items.isEmpty)
    let url = BrowserMobileSearchSuggestions(query: "https://example.org", candidates: [], ai: .chatGPT)
    #expect(url.assistant == nil)
}

@Test(.enabled(if: keychainIsAvailable())) func customSiteSearchSurvivesEditsInKeychain() throws {
    let id = UUID().uuidString
    var entry = CoreSiteSearch(
        id: id,
        name: "Example",
        keyword: "ex",
        urlTemplate: "https://example.com/?q=%s",
        colorHex: nil,
    )
    defer { _ = BrowserMobileSiteSearch.remove(entry) }
    try #require(BrowserMobileSiteSearch.save(entry))
    #expect(BrowserMobileSiteSearch.custom().first { $0.id == id }?.keyword == "ex")
    entry.keyword = "ex2"
    #expect(BrowserMobileSiteSearch.save(entry))
    #expect(BrowserMobileSiteSearch.custom().filter { $0.id == id }.map(\.keyword) == ["ex2"])
    #expect(BrowserMobileSiteSearch.remove(entry))
    #expect(!BrowserMobileSiteSearch.custom().contains { $0.id == id })
}

@MainActor @Test func mobilePrivacyAndLayoutDefaults() throws {
    let suite = "PrivacyTests." + UUID().uuidString
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    #expect(BrowserMobilePrivacy.enabled(BrowserMobilePrivacy.https, defaults: defaults))
    #expect(BrowserMobilePrivacy.enabled(BrowserMobilePrivacy.popups, defaults: defaults))
    #expect(!BrowserMobileFilter.adult.enabled(defaults))
    #expect(!BrowserWebKitEngine.defaultsToDesktopSite(idiom: .phone, traits: nil, unfolded: true, defaults: defaults))
    defaults.set(true, forKey: BrowserMobileTabLayout.desktopKey)
    #expect(BrowserWebKitEngine.defaultsToDesktopSite(idiom: .phone, traits: nil, unfolded: true, defaults: defaults))
    #expect(!BrowserWebKitEngine.defaultsToDesktopSite(idiom: .phone, traits: nil, unfolded: false, defaults: defaults))
    BrowserMobileTabLayout.grid.save(in: defaults)
    #expect(!BrowserMobileTabLayout.movesRecent(defaults))
    BrowserMobileTabLayout.cards.save(in: defaults)
    #expect(BrowserMobileTabLayout.movesRecent(defaults))
    defaults.set(false, forKey: BrowserMobileTabLayout.recentKey)
    #expect(!BrowserMobileTabLayout.movesRecent(defaults))
    #expect(BrowserMobileTabLayout.fullWidth(defaults), "iPhone Duo's pages take the whole screen from the start")
    defaults.set(false, forKey: BrowserMobileTabLayout.fullWidthKey)
    #expect(!BrowserMobileTabLayout.fullWidth(defaults))
    #expect(!BrowserMobileTabLayout.hidesBar(defaults), "The bar leaves its strip until the person chooses otherwise")
    defaults.set(true, forKey: BrowserMobileTabLayout.hidesBarKey)
    #expect(BrowserMobileTabLayout.hidesBar(defaults))
    defaults.set("es", forKey: BrowserMobilePageTranslator.targetKey)
    #expect(BrowserMobilePageTranslator.target(defaults).languageCode?.identifier == "es")
    defaults.set(["ru"], forKey: BrowserMobilePageTranslator.excludedKey)
    #expect(BrowserMobilePageTranslator.excluded(defaults, preferred: []) == ["ru"])
}

@Test func mobilePrivacyUsesWholeDomainLabels() {
    let domains = BrowserMobilePrivacy.hosts("# notice\n0.0.0.0 example.org\n127.0.0.1 localhost\n0.0.0.0 0.0.0.0")
    #expect(domains == ["example.org"])
    #expect(BrowserMobilePrivacy.matches("news.EXAMPLE.org.", domains: domains))
    #expect(!BrowserMobilePrivacy.matches("myexample.org", domains: domains))
    #expect(!BrowserMobilePrivacy.matches("example.org.invalid", domains: domains))
}

@Test func largeListsPreserveExceptionsInEachPart() {
    let parts = BrowserMobilePrivacy.parts(
        "! list\n||one.com^\r\n@@||allowed.com^\n||two.com^\nexample.org#@#.ad",
        limit: 1,
    )
    #expect(parts == [
        "||one.com^\n@@||allowed.com^\nexample.org#@#.ad",
        "||two.com^\n@@||allowed.com^\nexample.org#@#.ad",
    ])
}

/// The share sheet gets the page itself, which the system needs to offer Add to Home Screen, only while it is the page
/// shared.
@MainActor @Test func theShareSheetGetsThePageOnlyAtItsOwnAddress() async throws {
    let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
    defer { engine.shutdown() }
    let blank = try #require(URL(string: "about:blank"))
    let address = try #require(URL(string: "https://example.com/page"))
    engine.createTab(id: "tab", url: blank)
    engine.selectTab(id: "tab")
    #expect(engine.sharedPage(id: "tab", url: address) == nil)

    engine.loadHTMLString("<p>Page</p>", baseURL: address, id: "tab")
    for _ in 0..<100 where engine.sharedPage(id: "tab", url: address) == nil {
        try await Task.sleep(for: .milliseconds(50))
    }
    #expect(engine.sharedPage(id: "tab", url: address) is WKWebView)
    #expect(try engine.sharedPage(id: "tab", url: #require(URL(string: "https://example.com/other"))) == nil)
    #expect(engine.sharedPage(id: "gone", url: address) == nil)
}

/// The tab's own pin comes first. A Space with folders opens a submenu with itself and them; one without is a button.
@MainActor @Test func thePinMenuPinsTheTabOrOpensFoldersUnderTheirSpace() throws {
    let spaces = [
        BrowserSpaceSessionSnapshot(id: "work", title: "Work", systemImageName: "briefcase"),
        BrowserSpaceSessionSnapshot(id: "home", title: "Home", systemImageName: "house"),
    ]
    let folders = [
        BrowserPinnedTabFolderSessionSnapshot(id: "docs", spaceID: "work", title: "Docs"),
        BrowserPinnedTabFolderSessionSnapshot(id: "old", spaceID: "work", parentFolderID: "docs", title: "Old"),
    ]
    var chosen = [BrowserMobilePhoneViewController.PinChoice]()
    func sections(
        isTabPinned: Bool = false, isInSpace: Bool = false, spaces: [BrowserSpaceSessionSnapshot],
    ) throws -> [[UIMenuElement]] {
        try BrowserMobilePhoneViewController.pinMenu(
            isTabPinned: isTabPinned, isInSpace: isInSpace, spaces: spaces, folders: folders,
        ) { chosen.append($0) }.children.map { try #require($0 as? UIMenu).children }
    }
    func press(_ element: UIMenuElement?) throws {
        try #require(element as? UIAction).performWithSender(nil, target: nil)
    }
    let menu = try sections(spaces: spaces)
    #expect(menu.count == 2)
    #expect(menu[0].map(\.title) == ["Pin Tab"])
    try press(menu[0].first)
    #expect(menu[1].map(\.title) == ["Work", "Home"])
    let work = try #require(menu[1][0] as? UIMenu).children
    try press(work.first)
    let inside = try #require(work.last as? UIMenu).children
    #expect(inside.map(\.title) == ["Docs", "Docs / Old"])
    try press(inside.last)
    try press(menu[1][1])
    #expect(chosen == [
        .tab(isPinned: true), .space("work", folder: nil), .space("work", folder: "old"), .space("home", folder: nil),
    ])

    chosen = []
    let pinned = try sections(isTabPinned: true, isInSpace: true, spaces: spaces)
    #expect(pinned.map { $0.map(\.title) } == [["Unpin Tab"], ["Unpin from Space"]])
    try press(pinned[0].first)
    try press(pinned[1].first)
    let none = try sections(spaces: [])
    #expect(none.map { $0.map(\.title) } == [["Pin Tab"], ["Pin to Space"]])
    try press(none[1].first)
    #expect(chosen == [.tab(isPinned: false), .leaveSpace, .offerSpaces])
}
