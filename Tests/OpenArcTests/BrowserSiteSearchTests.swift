// BrowserSiteSearchTests.swift

import AppKit
import Foundation
import GRDB
import Testing

private let youTube = BrowserSiteSearch(
    name: "YouTube",
    keyword: "@y",
    urlTemplate: "https://www.youtube.com/results?search_query=%s",
    colorHex: "FF0000",
)
private let translate = BrowserSiteSearch(
    name: "Google Translate",
    keyword: "@t",
    urlTemplate: "https://translate.google.com/?q=%s",
)
private let gitHub = BrowserSiteSearch(
    name: "GitHub",
    keyword: "github.com",
    urlTemplate: "https://github.com/search?q=%s",
)
private let gitLab = BrowserSiteSearch(
    name: "GitLab",
    keyword: "gitlab.example.com",
    urlTemplate: "https://gitlab.example.com/search?search=%s",
)

@Test func siteSearchMatchesAKeywordOrTheShortestKeywordStartingWithTheText() {
    let searches = [gitLab, gitHub, youTube, translate]
    #expect(BrowserSiteSearch.match(for: "@y", in: searches) == youTube)
    #expect(BrowserSiteSearch.match(for: "@T", in: searches) == translate)
    #expect(BrowserSiteSearch.match(for: "git", in: searches) == gitHub)
    #expect(BrowserSiteSearch.match(for: "gitl", in: searches) == gitLab)
    // One character only matches a whole keyword; spaces never match.
    #expect(BrowserSiteSearch.match(for: "g", in: searches) == nil)
    #expect(BrowserSiteSearch.match(for: "@", in: searches) == nil)
    #expect(BrowserSiteSearch.match(for: "git hub", in: searches) == nil)
    #expect(BrowserSiteSearch.match(for: "you", in: searches) == nil)
    // A one-letter keyword matches exactly.
    let t = BrowserSiteSearch(name: "Translate", keyword: "t", urlTemplate: translate.urlTemplate)
    #expect(BrowserSiteSearch.match(for: "t", in: [t]) == t)
    // Unusable entries, such as a half-edited one, are skipped.
    let unfinished = BrowserSiteSearch(name: "", keyword: "gi", urlTemplate: "https://example.com/")
    #expect(BrowserSiteSearch.match(for: "gi", in: [unfinished, gitHub]) == gitHub)
}

@Test func siteSearchEncodesTheQueryLikeChromium() {
    #expect(youTube.searchURLString(for: "lofi beats") == "https://www.youtube.com/results?search_query=lofi+beats")
    #expect(youTube.searchURLString(for: "c++ & go?") ==
        "https://www.youtube.com/results?search_query=c%2B%2B+%26+go%3F")
    #expect(translate
        .searchURLString(for: "привет") == "https://translate.google.com/?q=%D0%BF%D1%80%D0%B8%D0%B2%D0%B5%D1%82")
    let spotify = BrowserSiteSearch(
        name: "Spotify",
        keyword: "spotify.com",
        urlTemplate: "https://open.spotify.com/search/%s",
    )
    #expect(spotify.searchURLString(for: "daft punk") == "https://open.spotify.com/search/daft%20punk")
    let gmail = BrowserSiteSearch(
        name: "Gmail",
        keyword: "mail.google.com",
        urlTemplate: "https://mail.google.com/mail/#apps/%s",
    )
    #expect(gmail.searchURLString(for: "a b") == "https://mail.google.com/mail/#apps/a%20b")
    #expect(BrowserSiteSearch(name: "", keyword: "x", urlTemplate: "https://example.com/")
        .searchURLString(for: "a") == nil)
    #expect(BrowserSiteSearch(name: "", keyword: "x", urlTemplate: "javascript:%s").searchURLString(for: "a") == nil)
    #expect(BrowserSiteSearch.arcDefaults.contains { !$0.isUsable } == false)
    #expect(Set(BrowserSiteSearch.arcDefaults.map(\.normalizedKeyword)).count == BrowserSiteSearch.arcDefaults.count)
}

@Test func siteSearchesStartWithTheDefaultSetAndPersist() throws {
    let suite = BrowserTestDefaults.suiteName("BrowserSiteSearchTests")
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let preferences = BrowserUserPreferencesStore(userDefaults: defaults)
    #expect(preferences.siteSearches == BrowserSiteSearch.arcDefaults)
    preferences.siteSearches = [youTube]
    #expect(BrowserUserPreferencesStore(userDefaults: defaults).siteSearches == [youTube])
    preferences.siteSearches = []
    #expect(BrowserUserPreferencesStore(userDefaults: defaults).siteSearches.isEmpty)
}

@Test func aResultsTitleDropsOnlyTheSitesNameAtItsEnd() {
    #expect(youTube.resultsTitle("(1) theo - YouTube") == "(1) theo")
    #expect(gitHub.resultsTitle("Code search results · GitHub") == "Code search results")
    #expect(gitHub.resultsTitle("GitHub") == "GitHub", "A title that is only the name stays")
    let x = BrowserSiteSearch(name: "X", keyword: "x.com", urlTemplate: "https://x.com/search?q=%s")
    #expect(x.resultsTitle("aside - Search / X") == "aside - Search / X")
}

@Test func builtInSitesOnAnEarlierColorTakeTheCurrentOne() throws {
    let suite = BrowserTestDefaults.suiteName("BrowserSiteSearchColorTests")
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    var builtIn = try #require(BrowserSiteSearch.arcDefaults.first { $0.name == "GitHub" })
    builtIn.colorHex = "8859D1"
    var picked = builtIn
    picked.keyword = "gh"
    picked.colorHex = "123456"
    var elsewhere = youTube
    elsewhere.urlTemplate = "https://example.com/?q=%s"
    elsewhere.colorHex = "8859D1"
    try defaults.set(JSONEncoder().encode([builtIn, picked, elsewhere]), forKey: "browser.settings.siteSearches")
    let loaded = BrowserUserPreferencesStore(userDefaults: defaults).siteSearches
    #expect(loaded.map(\.colorHex) == ["743FC7", "123456", "8859D1"])
    #expect(loaded.first?.id == builtIn.id)
}

@MainActor private func siteSearchView(_ identifier: String, in view: NSView) -> NSView? {
    if view.accessibilityIdentifier() == identifier {
        return view
    }
    for subview in view.subviews {
        if let match = siteSearchView(identifier, in: subview) {
            return match
        }
    }
    return nil
}
