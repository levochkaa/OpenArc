// BrowserMaxTests.swift

import AppKit
import Foundation
import Testing

// MARK: - BrowserMaxSettingsTests

struct BrowserMaxSettingsTests {
    @Test func everyFeatureStartsOff() throws {
        let defaults = try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserMaxSettingsTests.off")))
        let store = BrowserUserPreferencesStore(userDefaults: defaults)
        #expect(store.maxSettings.enabledFeatures.isEmpty)
        #expect(!store.maxSettings.enablesFutureFeatures)
        for feature in BrowserMaxFeature.allCases {
            #expect(!store.maxSettings.isEnabled(feature))
        }
    }

    @Test func turnedOnFeaturesPersist() throws {
        let defaults = try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserMaxSettingsTests.persist")))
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
        #expect(BrowserMaxText.cleanedTitle("\"Swift Forums.\"", original: "Swift Forums - Using Swift") == "Swift Forums")
        #expect(BrowserMaxText.cleanedTitle("Paris", original: "paris") == nil)
        #expect(BrowserMaxText.cleanedTitle("   ", original: "x") == nil)
        #expect(BrowserMaxText.cleanedTitle(String(repeating: "w", count: 61), original: "x") == nil)
    }

    @Test func downloadFileNameKeepsTheExtensionAndIsSafe() {
        #expect(BrowserMaxText.downloadFileName(suggested: "Trip to Lisbon", original: "387404876.pdf") == "Trip to Lisbon.pdf")
        #expect(BrowserMaxText.downloadFileName(suggested: "Trip to Lisbon.PDF", original: "a.pdf") == "Trip to Lisbon.pdf")
        #expect(BrowserMaxText.downloadFileName(suggested: "a/b:c", original: "x.txt") == "a b c.txt")
        #expect(BrowserMaxText.downloadFileName(suggested: "report", original: "report.pdf") == nil)
        #expect(BrowserMaxText.downloadFileName(suggested: "..", original: "x.pdf") == nil)
        #expect(BrowserMaxText.downloadFileName(suggested: "Notes", original: "README") == "Notes")
    }

    @Test func searchResultsSkipAdsAndUnwrapRedirects() {
        let html = """
        <a rel="nofollow" class="result__a" href="https://duckduckgo.com/y.js?ad_domain=x">Ad</a>
        <a rel="nofollow" class="result__a" href="//duckduckgo.com/l/?uddg=https%3A%2F%2Fexample.com%2Fa&amp;rut=1">A</a>
        <a rel="nofollow" class="result__a" href="https://example.org/b">B</a>
        <a rel="nofollow" class="result__a" href="https://example.org/b">B again</a>
        """
        #expect(BrowserMaxText.searchResultURLs(fromDuckDuckGoHTML: html).map(\.absoluteString) == [
            "https://example.com/a",
            "https://example.org/b",
        ])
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

    @MainActor @Test func previewsOnRestOnlyOnSearchResultsAndLinkLists() {
        #expect(BrowserMaxCoordinator.previewsOnRest(pageURL: URL(string: "https://news.ycombinator.com/")))
        #expect(BrowserMaxCoordinator.previewsOnRest(pageURL: URL(string: "https://www.google.com/search?q=a")))
        #expect(!BrowserMaxCoordinator.previewsOnRest(pageURL: URL(string: "https://www.google.com/maps")))
        #expect(!BrowserMaxCoordinator.previewsOnRest(pageURL: URL(string: "https://example.com/")))
    }
}

// MARK: - BrowserMaxCommandBarTests

@MainActor struct BrowserMaxCommandBarTests {
    private func makeModel(answers: Bool, submit: @escaping (String) -> Void = { _ in }) -> BrowserCommandBarModel {
        let model = BrowserCommandBarModel(
            suggestionProvider: FakeSuggestionProvider(),
            suggestionDebounceNanoseconds: 0,
            aiSearchEnabledProvider: { false },
            submitHandler: submit,
        )
        model.answersQuestionsProvider = { answers }
        return model
    }

    @Test func theAnswerRowFollowsTheSearchWhenOn() async {
        let model = makeModel(answers: true)
        model.present()
        model.query = "why is the sky blue"
        await model.waitForPendingSuggestionLoad()
        #expect(model.suggestions.count >= 2)
        #expect(model.suggestions[1].isIntelligenceAnswer)
        #expect(model.suggestions[1].detailText == "why is the sky blue")
    }

    @Test func noAnswerRowWhenOffOrForAnAddress() async {
        let off = makeModel(answers: false)
        off.present()
        off.query = "why is the sky blue"
        await off.waitForPendingSuggestionLoad()
        #expect(!off.suggestions.contains { $0.isIntelligenceAnswer })
        let address = makeModel(answers: true)
        address.present()
        address.query = "example.com"
        await address.waitForPendingSuggestionLoad()
        #expect(!address.suggestions.contains { $0.isIntelligenceAnswer })
    }

    @Test func choosingTheAnswerRowKeepsTheBarOpen() async {
        var submitted = [String]()
        let model = makeModel(answers: true) { submitted.append($0) }
        model.present()
        model.query = "why is the sky blue"
        await model.waitForPendingSuggestionLoad()
        model.moveSelection(by: 1)
        model.submitSelection()
        #expect(model.isPresented)
        #expect(submitted.isEmpty)
        #expect(model.intelligenceAnswer?.question == "why is the sky blue")
        model.query = "something else"
        #expect(model.intelligenceAnswer == nil)
    }

    @Test func shiftReturnSendsASearchToInstantLinks() async {
        var submitted = [String]()
        var instant = [String]()
        let model = makeModel(answers: false) { submitted.append($0) }
        model.instantLinksHandler = { query in
            instant.append(query)
            return true
        }
        model.present()
        model.query = "best pizza in rome"
        await model.waitForPendingSuggestionLoad()
        model.submitSelectionWithInstantLinks()
        #expect(instant == ["best pizza in rome"])
        #expect(submitted.isEmpty)
        #expect(!model.isPresented)
    }

    @Test func shiftReturnIsAPlainReturnForAddressesOrWhenOff() async {
        var submitted = [String]()
        let model = makeModel(answers: false) { submitted.append($0) }
        model.instantLinksHandler = { _ in false }
        model.present()
        model.query = "best pizza in rome"
        await model.waitForPendingSuggestionLoad()
        model.submitSelectionWithInstantLinks()
        #expect(submitted.count == 1)

        var addressInstant = [String]()
        let address = makeModel(answers: false) { submitted.append($0) }
        address.instantLinksHandler = { addressInstant.append($0)
            return true
        }
        address.present()
        address.query = "example.com"
        await address.waitForPendingSuggestionLoad()
        address.submitSelectionWithInstantLinks()
        #expect(addressInstant.isEmpty)
        #expect(submitted.count == 2)
    }
}

// MARK: - BrowserTodayGroupsTests

@MainActor struct BrowserTodayGroupsTests {
    private static func makeModel(urls: [String]) -> (BrowserChromeModel, FakeBrowserTabDriver) {
        let driver = FakeBrowserTabDriver()
        let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserTodayGroupsTests"))!
        let model = BrowserChromeModel(
            tabDriver: driver,
            sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(
                tabs: urls.map { .init(urlString: $0) },
            )),
            sessionPreferencesStore: InMemorySessionPreferencesStore(storedSelectedTabIndex: 0),
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
            shortcutStore: BrowserShortcutStore(userDefaults: defaults),
            extensionManager: FakeBrowserExtensionManager(),
            windowTitleHandler: { _ in },
            allTabsClosedHandler: {},
        )
        model.handleContextReady()
        driver.flushPendingCreateEvents()
        for tab in model.tabs {
            driver.emitTabCreationState(id: tab.id, state: .ready)
        }
        return (model, driver)
    }

    @Test func groupsGoBelowTheUngroupedTabsInTheirOrder() throws {
        let (model, _) = Self.makeModel(urls: [
            "https://a.example/", "https://b.example/", "https://c.example/", "https://d.example/",
        ])
        let spaceID = try #require(model.selectedSpaceID)
        let ids = model.todayTabs(inSpaceID: spaceID).map(\.id)
        model.applyTodayGroups(
            [(title: "Second", tabIDs: [ids[3], ids[1]]), (title: "Third", tabIDs: [ids[2]])],
            inSpaceID: spaceID,
        )
        #expect(model.todayTabs(inSpaceID: spaceID).map(\.id) == [ids[0], ids[3], ids[1], ids[2]])
        let groups = model.todayGroupsByTabID(inSpaceID: spaceID)
        #expect(groups[ids[0]] == nil)
        #expect(groups[ids[3]]?.title == "Second")
        #expect(groups[ids[1]]?.title == "Second")
        #expect(groups[ids[2]]?.title == "Third")
    }

    @Test func aClosedTabLeavesItsGroupAndAnEmptyGroupGoes() throws {
        let (model, driver) = Self.makeModel(urls: ["https://a.example/", "https://b.example/", "https://c.example/"])
        let spaceID = try #require(model.selectedSpaceID)
        let ids = model.todayTabs(inSpaceID: spaceID).map(\.id)
        model.applyTodayGroups([(title: "Pair", tabIDs: [ids[1], ids[2]])], inSpaceID: spaceID)
        #expect(model.todayGroups.count == 1)
        model.closeTab(id: ids[1], forceClose: true)
        driver.flushPendingCreateEvents()
        #expect(model.todayGroups.first?.tabSyncIDs.count == 1)
        model.closeTab(id: ids[2], forceClose: true)
        #expect(model.todayGroups.isEmpty)
    }

    @Test func ungroupKeepsTheTabs() throws {
        let (model, _) = Self.makeModel(urls: ["https://a.example/", "https://b.example/"])
        let spaceID = try #require(model.selectedSpaceID)
        let ids = model.todayTabs(inSpaceID: spaceID).map(\.id)
        model.applyTodayGroups([(title: "Both", tabIDs: ids)], inSpaceID: spaceID)
        let group = try #require(model.todayGroups.first)
        model.ungroupTodayGroup(id: group.id)
        #expect(model.todayGroups.isEmpty)
        #expect(model.todayTabs(inSpaceID: spaceID).count == 2)
    }

    @Test func tidyIsOffUntilTurnedOn() throws {
        let (model, _) = Self.makeModel(urls: (0 ..< 7).map { "https://\($0).example/" })
        let spaceID = try #require(model.selectedSpaceID)
        #expect(!model.maxFeatures.canTidyTabs(inSpaceID: spaceID))
        #expect(!model.isCommandBarActionAvailable(.tidyTodayTabs))
    }
}

// MARK: - BrowserMaxDownloadTests

@MainActor struct BrowserMaxDownloadTests {
    @Test func movingAFinishedDownloadFollowsItsFile() throws {
        let folder = FileManager.default.temporaryDirectory.appendingPathComponent("max-\(UUID().uuidString)")
        try FileManager.default.createDirectory(at: folder, withIntermediateDirectories: true)
        defer { try? FileManager.default.removeItem(at: folder) }
        let old = folder.appendingPathComponent("387404876.pdf")
        try Data("pdf".utf8).write(to: old)
        let model = BrowserDownloadsModel(dateProvider: { Date(timeIntervalSince1970: 100) })
        model.apply(BrowserDownloadUpdate(
            id: "d1",
            fileName: "387404876.pdf",
            urlString: "https://example.com/387404876.pdf",
            fullPath: old.path,
            receivedBytes: 3,
            totalBytes: 3,
            currentSpeedBytesPerSecond: 0,
            state: .completed,
        ))
        let renamed = folder.appendingPathComponent("Trip to Lisbon.pdf")
        #expect(model.moveFile(id: "d1", from: old, to: renamed))
        #expect(model.items[0].fileName == "Trip to Lisbon.pdf")
        #expect(FileManager.default.fileExists(atPath: renamed.path))
        #expect(model.moveFile(id: "d1", from: renamed, to: old))
        #expect(model.items[0].fullPath == old.path)
        #expect(!model.moveFile(id: "missing", from: old, to: renamed))
    }
}
