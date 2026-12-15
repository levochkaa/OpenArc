// BrowserPageToolsTests.swift

import Foundation
import Testing
import WebKit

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

    @Test func toolbarSamplesTheVisibleHeaderOverThePage() async throws {
        let webView = WKWebView(frame: CGRect(x: 0, y: 0, width: 800, height: 600))
        webView.loadHTMLString(
            "<body style='margin:0;background:white'><header style='height:60px'></header></body>",
            baseURL: nil,
        )
        for _ in 0..<100
            where try await webView.evaluateJavaScript("!!document.querySelector('header')") as? Bool != true
        {
            try await Task.sleep(for: .milliseconds(50))
        }
        func sample(_ color: String) async throws -> Int? {
            let set = "document.querySelector('header').style.backgroundColor = '\(color)';"
            return try await webView.evaluateJavaScript(set + BrowserPageToolsScript.toolbarColor) as? Int
        }
        #expect(try await sample("transparent") == 0xFFFFFF)
        #expect(try await sample("#292831") == 0x1292831)
        #expect(try await sample("rgba(0,0,0,0.5)") == 0x1808080)
    }

    @Test func readerChangesItsTypefaceInPlace() async throws {
        /// The page tools the app ships, which the test bundle carries too.
        func script(_ name: String) throws -> String {
            let url = try #require(Bundle(for: PageToolsBundleToken.self).url(forResource: name, withExtension: "js"))
            return try String(contentsOf: url, encoding: .utf8)
        }
        let tools = try [script("Readability"), script("Readability-readerable"), script("OpenArcPageTools")]
            .joined(separator: "\n;\n")
        let paragraph = "<p>" + String(repeating: "Reader keeps the article while its type changes. ", count: 20) + "</p>"
        let webView = WKWebView(frame: CGRect(x: 0, y: 0, width: 800, height: 600))
        webView.loadHTMLString(
            "<title>Article</title><article><h1>Article</h1>" + String(repeating: paragraph, count: 6) + "</article>",
            baseURL: URL(string: "https://reader.example/article"),
        )
        func evaluate(_ expression: String) async throws -> String? {
            try await webView.evaluateJavaScript(tools + "\n;\n(function () { return \(expression); })()") as? String
        }
        for _ in 0..<100 where try await evaluate("document.readyState") != "complete" {
            try await Task.sleep(for: .milliseconds(50))
        }
        let options = BrowserPageToolsOptions(settings: BrowserReaderSettings(), canSummarize: false)
        #expect(try await evaluate(
            "window.__openArcMacTools.openReader(\(BrowserPageToolsScript.literal(options)))",
        ) == "opened")

        let answer = try await evaluate("""
        (() => {
          const shadow = document.getElementById("openarc-reader").shadowRoot;
          shadow.querySelector(".oa-page").dataset.shown = "yes";
          [...shadow.querySelectorAll(".oa-font")].find((row) => row.dataset.font === "Georgia").click();
          const page = shadow.querySelector(".oa-page");
          return [page.dataset.shown, getComputedStyle(page).fontFamily, shadow.querySelector(".oa-font.oa-on").dataset.font]
            .join("|");
        })()
        """)
        let parts = try #require(answer).split(separator: "|").map(String.init)
        #expect(parts.first == "yes", "The article stays: no new page fades in over the site")
        #expect(parts.dropFirst().first?.hasPrefix("Georgia") == true)
        #expect(parts.last == "Georgia")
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

    // MARK: Adaptive Dark Mode

    @Test func adaptiveDarkModeFollowsTheAppearanceAndSkipsExceptions() {
        let defaults = Self.defaults()
        var dark = false
        let darkMode = BrowserSiteDarkMode(defaults: defaults)
        darkMode.isAppearanceDark = { dark }
        #expect(!darkMode.isEnabled)
        #expect(!darkMode.isOn(forURLString: "https://example.com/a"))

        // The site's moon turns it on everywhere at first.
        darkMode.toggle(forURLString: "https://www.example.com/a")
        #expect(darkMode.isEnabled)
        #expect(darkMode.isOn(forURLString: "https://other.org/"))
        #expect(!darkMode.showsDark(forURLString: "https://other.org/"))
        dark = true
        #expect(darkMode.showsDark(forURLString: "https://other.org/"))

        // Then it turns the site off, and back.
        darkMode.toggle(forURLString: "https://example.com/b")
        #expect(!darkMode.showsDark(forURLString: "https://www.example.com/c"))
        #expect(darkMode.showsDark(forURLString: "https://other.org/"))
        #expect(!BrowserSiteDarkMode(defaults: defaults).isOn(forURLString: "https://example.com/"))
        darkMode.toggle(forURLString: "https://example.com/")
        #expect(darkMode.showsDark(forURLString: "https://example.com/"))

        darkMode.isEnabled = false
        #expect(!darkMode.showsDark(forURLString: "https://other.org/"))
        #expect(!BrowserSiteDarkMode(defaults: defaults).isEnabled)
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
        for address in ["https:/missing-host", "http:without-host", "https:///path"] {
            activity.webpageURL = URL(string: address)
            #expect(BrowserHandoff.handedOverURL(activity) == nil)
        }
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
        bridge.readText = { page, completion in completion(page.tabID == "shown" ? "Flour, water, salt." : nil) }

        let pages = await BrowserPageQuery().entities(for: ["other", "gone"])
        #expect(pages.map(\.id) == ["other"])
        let suggested = await BrowserPageQuery().suggestedEntities()
        #expect(suggested.first?.id == "shown")
        let recipe = try #require(suggested.first)
        #expect(await recipe.text() == "Recipe\nhttps://example.com/recipe\n\nFlour, water, salt.")
        // An existing entity keeps the address it named. A new query resolves its stable ID again.
        bridge.pages = { [.init(tabID: "shown", title: "News", url: other)] }
        var requested = [URL]()
        bridge.readText = { page, completion in
            requested.append(page.url)
            completion(nil)
        }
        #expect(await recipe.text() == "Recipe\nhttps://example.com/recipe")
        let refreshed = await BrowserPageQuery().entities(for: ["shown"])
        let news = try #require(refreshed.first)
        #expect(await news.text() == "News\nhttps://example.com/news")
        #expect(requested == [shown, other])
        // A page without loaded text still names itself.
        #expect(await pages[0].text() == "News\nhttps://example.com/news")
    }
}

// MARK: - PageToolsBundleToken

private final class PageToolsBundleToken {}
