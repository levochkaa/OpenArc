// BrowserPageToolsTests.swift

import Foundation
import Testing

// MARK: - BrowserPageToolsTests

@MainActor struct BrowserPageToolsTests {
    private static func defaults() -> UserDefaults {
        let name = "BrowserPageToolsTests.\(UUID().uuidString)"
        let defaults = UserDefaults(suiteName: name) ?? .standard
        defaults.removePersistentDomain(forName: name)
        return defaults
    }

    // MARK: Search results

    @Test func searchedTextReadsTheEnginesQuery() {
        #expect(BrowserSearchEngine.google.searchedText(in: "https://www.google.com/search?q=meteor+shower")
            == "meteor shower")
        #expect(BrowserSearchEngine.google.searchedText(in: "https://www.google.de/search?q=wetter") == "wetter")
        #expect(BrowserSearchEngine.duckDuckGo.searchedText(in: "https://duckduckgo.com/?q=swift") == "swift")
        #expect(BrowserSearchEngine.google.searchedText(in: "https://www.google.com/search?q=caf%C3%A9%20au+lait")
            == "café au lait")
    }

    @Test func searchedTextIgnoresOtherPages() {
        #expect(BrowserSearchEngine.google.searchedText(in: "https://www.google.com/maps?q=paris") == nil)
        #expect(BrowserSearchEngine.google.searchedText(in: "https://example.com/search?q=paris") == nil)
        #expect(BrowserSearchEngine.google.searchedText(in: "https://www.google.com/search?q=") == nil)
    }

    @Test func resultsPageNamesItsEngine() {
        let match = BrowserSearchEngine.engine(ofResultsPage: "https://www.bing.com/search?q=tides")
        #expect(match?.engine == .microsoftBing)
        #expect(match?.text == "tides")
        #expect(BrowserSearchEngine.engine(ofResultsPage: "https://en.wikipedia.org/wiki/Tide") == nil)
    }

    @Test func summariesLoseTheModelsLeadIn() {
        #expect(BrowserPageSummary.cleaned("**Here is a summary of the page:**\n\nThe Hoba meteorite weighs 60 tonnes.")
            == "The Hoba meteorite weighs 60 tonnes.")
        #expect(BrowserPageSummary.cleaned("Here's a summary:\nIt fell slowly.") == "It fell slowly.")
        #expect(BrowserPageSummary.cleaned("The **largest** one: Hoba.") == "The largest one: Hoba.")
        #expect(BrowserPageSummary.cleaned("Summary of events:\nA, then B.") == "A, then B.")
    }

    // MARK: Reader settings

    @Test func readerSettingsRoundTripAndClamp() {
        let defaults = Self.defaults()
        #expect(BrowserReaderSettings.load(from: defaults) == BrowserReaderSettings())
        BrowserReaderSettings(theme: "sepia", font: "Charter", size: 22).save(to: defaults)
        #expect(BrowserReaderSettings.load(from: defaults) == BrowserReaderSettings(
            theme: "sepia",
            font: "Charter",
            size: 22,
        ))
        BrowserReaderSettings(theme: "neon", font: "Comic", size: 90).save(to: defaults)
        #expect(BrowserReaderSettings.load(from: defaults) == BrowserReaderSettings(
            theme: "light",
            font: "San Francisco",
            size: 32,
        ))
    }

    @Test func pollDecodesThePagesAnswer() {
        let poll = BrowserPageToolsPoll.decode("""
        {"reader":true,"video":false,"summaryRequested":true,"readerClosed":false,"videoClosed":false,
         "settings":{"theme":"dark","font":"Georgia","size":20}}
        """)
        #expect(poll?.reader == true)
        #expect(poll?.summaryRequested == true)
        #expect(poll?.settings == .init(theme: "dark", font: "Georgia", size: 20))
        #expect(BrowserPageToolsPoll.decode("not json") == nil)
        #expect(BrowserPageToolsPoll.decode(nil) == nil)
    }

    // MARK: Highlights

    @Test func highlightsBelongToThePageWithoutItsFragment() {
        let defaults = Self.defaults()
        let highlights = BrowserPageHighlights(defaults: defaults)
        highlights.add("first", urlString: "https://example.com/a#intro", noteID: "note-1")
        highlights.add("second", urlString: "https://example.com/a", noteID: nil)
        highlights.add("first", urlString: "https://example.com/a#:~:text=first", noteID: nil)
        #expect(highlights.texts(forURLString: "https://example.com/a") == ["first", "second"])
        #expect(highlights.noteID(forURLString: "https://example.com/a#end") == "note-1")
        #expect(highlights.texts(forURLString: "https://example.com/b").isEmpty)
        // Kept for the next launch.
        #expect(BrowserPageHighlights(defaults: defaults).texts(forURLString: "https://example.com/a").count == 2)
    }

    // MARK: Notify Me

    @Test func watchesCheckOnTheirSchedule() throws {
        var calendar = Calendar(identifier: .gregorian)
        calendar.timeZone = try #require(TimeZone(identifier: "UTC"))
        let created = try #require(calendar.date(from: DateComponents(year: 2026, month: 12, day: 6, hour: 10)))
        var watch = BrowserPageWatch(
            id: "w",
            urlString: "https://example.com/item",
            title: "Item",
            condition: "the price drops below $60",
            frequency: .hourly,
            dailyMinute: 16 * 60 + 10,
            createdAt: created,
        )
        #expect(watch.nextCheck(calendar: calendar) == created.addingTimeInterval(3600))
        watch.frequency = .everySixHours
        #expect(watch.nextCheck(calendar: calendar) == created.addingTimeInterval(6 * 3600))
        watch.frequency = .daily
        #expect(watch.nextCheck(calendar: calendar) == created.addingTimeInterval(6 * 3600 + 600))
        watch.lastChecked = created.addingTimeInterval(7 * 3600)
        #expect(watch.nextCheck(calendar: calendar) == created.addingTimeInterval(30 * 3600 + 600))
    }

    @Test func watchStoreFindsAPageByItsAddress() {
        let store = BrowserPageWatchStore(defaults: Self.defaults())
        let watch = BrowserPageWatch(
            id: "w",
            urlString: "https://example.com/item#reviews",
            title: "Item",
            condition: "back in stock",
            frequency: .daily,
            dailyMinute: 600,
            createdAt: Date(),
        )
        store.save(watch)
        #expect(store.watch(forURLString: "https://example.com/item")?.id == "w")
        var changed = watch
        changed.condition = "on sale"
        store.save(changed)
        #expect(store.watches.count == 1)
        #expect(store.watches.first?.condition == "on sale")
        store.remove(id: "w")
        #expect(store.watch(forURLString: "https://example.com/item") == nil)
    }

    // MARK: Boost writer

    @Test func boostWriterCleansTheModelsAnswer() {
        #expect(BrowserBoostWriter.code("(empty)") == "")
        #expect(BrowserBoostWriter.code("/* BrowserGeneratedBoost */\nhtml { filter: grayscale(1); }")
            == "html { filter: grayscale(1); }")
        #expect(BrowserBoostWriter.name("Grayscale", request: "Make the site grayscale") == "Grayscale")
        #expect(BrowserBoostWriter.name("BrowserGeneratedBoost", request: "make the site grayscale")
            == "Make the site grayscale")
        #expect(BrowserBoostWriter.name("  ", request: "hide comments.") == "Hide comments")
        #expect(BrowserBoostWriter.name("", request: "show a small badge with the reading time on every article")
            == "Show a small badge with the reading time")
    }

    // MARK: Handoff

    @Test func handoffOffersOnlyWebPagesOutsideIncognito() {
        #expect(BrowserHandoff.offeredURL(urlString: "https://example.com/a", isIncognito: false)?.absoluteString
            == "https://example.com/a")
        #expect(BrowserHandoff.offeredURL(urlString: "https://example.com/a", isIncognito: true) == nil)
        #expect(BrowserHandoff.offeredURL(urlString: "about:blank", isIncognito: false) == nil)
        #expect(BrowserHandoff.offeredURL(urlString: "file:///Users/me/a.html", isIncognito: false) == nil)
        #expect(BrowserHandoff.offeredURL(urlString: nil, isIncognito: false) == nil)
    }

    @Test func handoffOpensPagesFromOtherDevices() {
        let activity = NSUserActivity(activityType: NSUserActivityTypeBrowsingWeb)
        activity.webpageURL = URL(string: "https://example.com/from-iphone")
        #expect(BrowserHandoff.handedOverURL(activity)?.host() == "example.com")
        let other = NSUserActivity(activityType: "com.example.other")
        other.webpageURL = activity.webpageURL
        #expect(BrowserHandoff.handedOverURL(other) == nil)
    }

    // MARK: Siri and Shortcuts

    @Test func siriReadsTheShownPageAndFindsPagesByTab() async throws {
        let bridge = BrowserAppIntentsBridge.shared
        let saved = (bridge.pages, bridge.readText)
        defer { (bridge.pages, bridge.readText) = saved }
        let shown = try #require(URL(string: "https://example.com/recipe"))
        let other = try #require(URL(string: "https://example.com/news"))
        bridge.pages = {
            [.init(tabID: "shown", title: "Recipe", url: shown), .init(tabID: "other", title: "News", url: other)]
        }
        bridge.readText = { tabID, completion in completion(tabID == "shown" ? "Flour, water, salt." : nil) }

        let pages = try await BrowserPageQuery().entities(for: ["other", "gone"])
        #expect(pages.map(\.id) == ["other"])
        let suggested = try await BrowserPageQuery().suggestedEntities()
        #expect(suggested.first?.id == "shown")
        let recipe = try #require(suggested.first)
        #expect(await recipe.text() == "Recipe\nhttps://example.com/recipe\n\nFlour, water, salt.")
        // A page without loaded text still names itself.
        #expect(await pages[0].text() == "News\nhttps://example.com/news")
    }

    // MARK: Shared links

    @Test func sharedLinkFingerprintFollowsWhatViewersSee() {
        let collection = BrowserShareCollection(
            sourceID: "space",
            title: "Piano",
            icon: "music.note",
            iconPNG: Data([1]),
            colors: ["#112233"],
            items: [.folder(title: "Reviews"), .tab(title: "A", urlString: "https://a.example", parent: 0)],
        )
        var pictureOnly = collection
        pictureOnly.iconPNG = Data([2])
        pictureOnly.items[1].faviconPNG = Data([3])
        #expect(BrowserShareStore.fingerprint(collection) == BrowserShareStore.fingerprint(pictureOnly))
        var added = collection
        added.items.append(.tab(title: "B", urlString: "https://b.example"))
        #expect(BrowserShareStore.fingerprint(collection) != BrowserShareStore.fingerprint(added))
        var renamed = collection
        renamed.title = "Grand Piano"
        #expect(BrowserShareStore.fingerprint(collection) != BrowserShareStore.fingerprint(renamed))
    }

    @Test func followedLinksTakeTheOwnersChangesOnly() {
        let shared: [BrowserShareItem] = [
            .tab(title: "A", urlString: "https://a.example"),
            .tab(title: "C", urlString: "https://c.example"),
            .tab(title: "C again", urlString: "https://c.example"),
            .tab(title: "D", urlString: "https://d.example"),
        ]
        let changes = BrowserSharedLinkFollows.changes(
            known: ["https://a.example", "https://b.example"],
            shared: shared,
            // The person already opened D in the copy.
            local: ["https://a.example", "https://d.example", "https://mine.example"],
        )
        #expect(changes.added.map(\.urlString) == ["https://c.example"])
        #expect(changes.removedURLStrings == ["https://b.example"])
    }

    @Test func followsAreKeptPerCopy() {
        let defaults = Self.defaults()
        let follows = BrowserSharedLinkFollows(defaults: defaults)
        let content = BrowserSharedContent(
            id: "share",
            kind: .folder,
            title: "Piano",
            icon: nil,
            colors: [],
            items: [.folder(title: "Reviews"), .tab(title: "A", urlString: "https://a.example", parent: 0)],
            updatedAt: Date(),
        )
        follows.follow(shareID: "share", spaceID: "space", folderID: "folder", content: content)
        follows.follow(shareID: "share", spaceID: "space", folderID: "folder", content: content)
        let reloaded = BrowserSharedLinkFollows(defaults: defaults).follows
        #expect(reloaded == [BrowserSharedLinkFollow(
            shareID: "share",
            spaceID: "space",
            folderID: "folder",
            urlStrings: ["https://a.example"],
        )])
    }

    // MARK: Group Tabs by Topic

    @Test func topicGroupsWaitForEnoughLooseTabs() {
        let now = Date()
        #expect(BrowserMaxCoordinator.wantsAutomaticTidy(todayCount: 6, ungroupedCount: 3, lastTidy: nil, now: now))
        #expect(!BrowserMaxCoordinator.wantsAutomaticTidy(todayCount: 5, ungroupedCount: 5, lastTidy: nil, now: now))
        #expect(!BrowserMaxCoordinator.wantsAutomaticTidy(todayCount: 9, ungroupedCount: 2, lastTidy: nil, now: now))
        #expect(!BrowserMaxCoordinator.wantsAutomaticTidy(
            todayCount: 9,
            ungroupedCount: 4,
            lastTidy: now.addingTimeInterval(-60),
            now: now,
        ))
        #expect(BrowserMaxCoordinator.wantsAutomaticTidy(
            todayCount: 9,
            ungroupedCount: 4,
            lastTidy: now.addingTimeInterval(-301),
            now: now,
        ))
    }
}
