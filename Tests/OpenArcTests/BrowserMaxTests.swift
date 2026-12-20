// BrowserMaxTests.swift

import AppKit
import Foundation
import Testing

// MARK: - BrowserMaxSettingsTests

struct BrowserMaxSettingsTests {
    @Test func everyFeatureStartsOff() throws {
        let defaults =
            try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserMaxSettingsTests.off")))
        let store = BrowserUserPreferencesStore(userDefaults: defaults)
        #expect(store.maxSettings.enabledFeatures.isEmpty)
        #expect(!store.maxSettings.enablesFutureFeatures)
        for feature in BrowserMaxFeature.allCases {
            #expect(!store.maxSettings.isEnabled(feature))
        }
    }

    @Test func turnedOnFeaturesPersist() throws {
        let defaults =
            try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserMaxSettingsTests.persist")))
        let store = BrowserUserPreferencesStore(userDefaults: defaults)
        store.maxSettings.enabledFeatures = [.tidyTabs, .tidyDownloads]
        let reloaded = BrowserUserPreferencesStore(userDefaults: defaults)
        #expect(reloaded.maxSettings.enabledFeatures == [.tidyTabs, .tidyDownloads])
    }

    @Test func aNewFeatureTurnsOnOnlyWhenFutureFeaturesDo() {
        let known = Set(BrowserMaxFeature.allCases.map(\.rawValue)).subtracting(["instantLinks"])
        let off = BrowserMaxSettings(enabledFeatures: [.tidyTabs], knownFeatures: known).addingNewFeatures()
        #expect(off.enabledFeatures == [.tidyTabs])
        #expect(off.knownFeatures.contains("instantLinks"))
        let on = BrowserMaxSettings(enabledFeatures: [.tidyTabs], enablesFutureFeatures: true, knownFeatures: known)
            .addingNewFeatures()
        #expect(on.enabledFeatures == [.tidyTabs, .instantLinks])
        // Known once, a feature the person then turns off stays off.
        var later = on
        later.enabledFeatures.remove(.instantLinks)
        #expect(later.addingNewFeatures().enabledFeatures == [.tidyTabs])
    }

    @Test func unknownFeatureNamesFromANewerVersionAreDropped() throws {
        let json = #"{"enabledFeatures":["tidyTabs","teleport"],"enablesFutureFeatures":true,"knownFeatures":["tidyTabs","teleport"]}"#
        let settings = try JSONDecoder().decode(BrowserMaxSettings.self, from: Data(json.utf8))
        #expect(settings.enabledFeatures == [.tidyTabs])
        #expect(settings.knownFeatures.contains("teleport"))
    }
}

// MARK: - BrowserMaxTextTests

struct BrowserMaxTextTests {
    @Test func pageContentReadsMetadataAndProse() {
        let paragraph = String(repeating: "The tower was built for the 1889 World's Fair in Paris. ", count: 10)
        let html = """
        <html><head><title>Eiffel Tower - Wikipedia</title>
        <meta property="og:title" content="Eiffel Tower &amp; Paris">
        <meta name="description" content="A lattice tower.">
        <meta property="og:image" content="/img/tower.jpg">
        </head><body>
        <nav><ul><li>Afrikaans</li><li>Deutsch</li></ul></nav>
        <script>var x = 1;</script>
        <p>\(paragraph)</p><p>It is <a href="/m">330 metres</a> tall<sup>[9]</sup>.</p>
        </body></html>
        """
        let page = BrowserMaxText.pageContent(fromHTML: html, baseURL: URL(string: "https://en.wikipedia.org/wiki/x"))
        #expect(page.title == "Eiffel Tower & Paris")
        #expect(page.description == "A lattice tower.")
        #expect(page.imageURL?.absoluteString == "https://en.wikipedia.org/img/tower.jpg")
        #expect(page.text.contains("It is 330 metres tall."))
        #expect(!page.text.contains("Afrikaans"))
        #expect(!page.text.contains("var x"))
    }

    @Test func shortPagesKeepAllTheirText() {
        let text = BrowserMaxText.readableText(fromHTML: "<div>Sign in</div><div>Welcome back</div>")
        #expect(text == "Sign in Welcome back" || text == "Sign in\nWelcome back")
    }

    @Test func trimmedCutsAtALineEnd() {
        let text = String(repeating: "a", count: 60) + "\n" + String(repeating: "b", count: 60)
        #expect(BrowserMaxText.trimmed(text, maximumCharacters: 100) == String(repeating: "a", count: 60))
    }

    @Test func cleanedTitleDropsQuotesAndRejectsTheSameTitle() {
        #expect(BrowserMaxText
            .cleanedTitle("\"Swift Forums.\"", original: "Swift Forums - Using Swift") == "Swift Forums")
        #expect(BrowserMaxText.cleanedTitle("Paris", original: "paris") == nil)
        #expect(BrowserMaxText.cleanedTitle("   ", original: "x") == nil)
        #expect(BrowserMaxText.cleanedTitle(String(repeating: "w", count: 61), original: "x") == nil)
    }

    @Test func downloadFileNameKeepsTheExtensionAndIsSafe() {
        #expect(BrowserMaxText
            .downloadFileName(suggested: "Trip to Lisbon", original: "387404876.pdf") == "Trip to Lisbon.pdf")
        #expect(BrowserMaxText
            .downloadFileName(suggested: "Trip to Lisbon.PDF", original: "a.pdf") == "Trip to Lisbon.pdf")
        #expect(BrowserMaxText.downloadFileName(suggested: "a/b:c", original: "x.txt") == "a b c.txt")
        #expect(BrowserMaxText.downloadFileName(suggested: "report", original: "report.pdf") == nil)
        #expect(BrowserMaxText.downloadFileName(suggested: "..", original: "x.pdf") == nil)
        #expect(BrowserMaxText.downloadFileName(suggested: "Notes", original: "README") == "Notes")
    }

    @Test func tidyGroupsDropUnknownRepeatedAndLoneTabs() {
        let groups = BrowserMaxText.tidyGroups(
            [
                (name: "Travel", tabs: [0, 2, 9]),
                (name: "\"Apple\"", tabs: [1, 2, 3]),
                (name: "Solo", tabs: [4]),
                (name: "travel", tabs: [5]),
            ],
            tabCount: 6,
        )
        #expect(groups.map(\.name) == ["Travel", "Apple"])
        #expect(groups[0].tabs == [0, 2])
        #expect(groups[1].tabs == [1, 3])
    }

    @Test func instantLinksPlansDropAddressesAndCapPages() {
        let plan = BrowserMaxText.normalizedInstantLinksPlan(
            BrowserInstantLinksPlan(
                searches: ["https://github.com/x", "weather paris", "weather rome", "weather paris"],
                resultsPerSearch: 5,
                layout: .split,
                folderName: " ",
            ),
            query: "weather paris and rome",
        )
        #expect(plan.searches == ["weather paris", "weather rome"])
        #expect(plan.resultsPerSearch == 2)
        #expect(plan.folderName.isEmpty)
        let empty = BrowserMaxText.normalizedInstantLinksPlan(
            BrowserInstantLinksPlan(searches: [], resultsPerSearch: 0, layout: .tabs, folderName: ""),
            query: " pizza ",
        )
        #expect(empty.searches == ["pizza"])
        #expect(empty.resultsPerSearch == 1)
    }

    @Test func summariesLoseRepeatedPoints() {
        let summary = BrowserMaxText.cleanedSummary(BrowserLinkSummary(
            headline: "Swift is fast.",
            points: ["Swift is fast", "• Memory safe by default.", "Memory-safe by default"],
        ))
        #expect(summary.points == ["Memory safe by default."])
    }
}

// MARK: - BrowserMaxCommandBarTests

@MainActor struct BrowserMaxCommandBarTests {}

// MARK: - BrowserTodayGroupsTests

@MainActor struct BrowserTodayGroupsTests {}

// MARK: - BrowserTodayFoldersTests

@MainActor struct BrowserTodayFoldersTests {}

// MARK: - BrowserMaxDownloadTests

@MainActor struct BrowserMaxDownloadTests {}
