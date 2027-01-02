// BrowserWebKitEngineTests.swift

import BrowserMobileTestHost
import Foundation
import Network
import Testing
import UIKit
import WebKit

// MARK: - BrowserWebKitEngineTests

@Suite(.serialized)
@MainActor struct BrowserWebKitEngineTests {
    @Test func sharedSQLiteProfileKeepsLiveWebKitHistoryAcrossSpaceEditsAndScenes() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        let databaseURL = directory.appendingPathComponent("session.sqlite")
        let store = try BrowserSQLiteSessionStore(databaseURL: databaseURL)
        let initial = BrowserTabSessionSnapshot(
            spaces: [
                .init(id: "source", title: "Source", systemImageName: "globe"),
                .init(id: "target", title: "Target", systemImageName: "folder"),
            ],
            tabs: [.init(id: "space-tab", urlString: "about:blank", spaceID: "source")],
        )
        try store.writeSessionBatch([.init(snapshot: initial, origin: .local(syncMove: nil))])
        let created = Date(timeIntervalSince1970: 1_800_000_000)
        try store.saveMobileTabs([
            .init(id: "browsing", record: .init(urlString: "about:blank", createdAt: created)),
            .init(id: "retained", record: .init(urlString: "about:blank", createdAt: created.addingTimeInterval(1))),
        ])
        let document = try BrowserMobileProfileDocument(store: store, loadSnapshot: { try store.loadSnapshotStrict() })
        let preferencesName = "WebKitSharedProfile." + UUID().uuidString
        let preferences = try #require(UserDefaults(suiteName: preferencesName))
        let firstEngine = BrowserWebKitEngine(dataStore: .nonPersistent())
        let secondEngine = BrowserWebKitEngine(dataStore: .nonPersistent())
        let reopenedEngine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer {
            firstEngine.shutdown()
            secondEngine.shutdown()
            reopenedEngine.shutdown()
            preferences.removePersistentDomain(forName: preferencesName)
            try? FileManager.default.removeItem(at: directory)
        }
        let first = BrowserMobileWorkspace(
            engine: firstEngine, sceneID: "first", profileLoader: { document }, preferences: preferences,
        )
        let second = BrowserMobileWorkspace(
            engine: secondEngine, sceneID: "second", profileLoader: { document }, preferences: preferences,
        )
        await first.restore()
        try #require(first.isReady)
        // The window's browser, so its page is mounted as in the app.
        let page = BrowserMobilePhoneViewController(workspace: first, contentView: firstEngine.hostView)
        page.loadViewIfNeeded()
        page.view.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
        page.view.layoutIfNeeded()
        first.selectTab(id: "browsing")
        let firstURL = try fixture.url(path: "first")
        let secondURL = try fixture.url(path: "second")
        first.submit(firstURL.absoluteString)
        try #require(await eventually {
            first.selectedTab?.title == "First" && first.selectedTab?.state.isLoading == false
        })
        let firstRuntime = try #require(first.selectedTab?.runtimeID)
        let liveView = try #require(firstEngine.webView(for: firstRuntime))
        _ = try await liveView.evaluateJavaScript("document.getElementById('next').click()")
        try #require(await eventually {
            first.selectedTab?.title == "Second" && first.selectedTab?.state.isLoading == false
        })
        #expect(first.selectedTab?.urlString == secondURL.absoluteString)
        #expect(try store.loadMobileTabs()?.first { $0.id == "browsing" }?.record.urlString == secondURL
            .absoluteString)
        let backURLs = liveView.backForwardList.backList.map(\.url)
        try #require(backURLs.contains(firstURL))

        // Space edits leave the window's pages alone.
        #expect(document.renameTab(id: "space-tab", title: "Named tab"))
        let folder = try #require(document.createFolder(spaceID: "source", title: "Carried folder"))
        #expect(document.setPlacement(tabID: "space-tab", placement: .spacePinned, pinnedFolderID: folder))
        #expect(document.move(
            items: [.init(entityType: .folder, entityID: folder)],
            destination: .tabs(spaceID: "target", placement: .spacePinned, pinnedFolderID: nil),
        ))
        #expect(first.selectedTab?.runtimeID == firstRuntime)
        #expect(firstEngine.webView(for: firstRuntime) === liveView)
        #expect(liveView.backForwardList.backList.map(\.url) == backURLs)
        first.goBack()
        try #require(await eventually {
            first.selectedTab?.title == "First" && first.selectedTab?.state.isLoading == false
        })
        #expect(first.selectedTab?.state.canGoForward == true)
        first.goForward()
        try #require(await eventually {
            first.selectedTab?.title == "Second" && first.selectedTab?.state.isLoading == false
        })

        await second.restore()
        try #require(second.isReady)
        #expect(second.selectedTabID == "retained")
        #expect(first.selectedTabID == "browsing")
        second.selectTab(id: "browsing")
        try #require(await eventually {
            second.selectedTab?.title == "Second" && second.selectedTab?.state.isLoading == false
        })
        let secondRuntime = try #require(second.selectedTab?.runtimeID)
        let secondView = try #require(secondEngine.webView(for: secondRuntime))
        #expect(secondRuntime != firstRuntime && secondView !== liveView)
        #expect(firstEngine.webView(for: firstRuntime) === liveView)
        #expect(liveView.backForwardList.backList.map(\.url) == backURLs)

        document.closeMobileTab(id: "browsing", archives: false)
        #expect(firstEngine.webView(for: firstRuntime) == nil)
        #expect(secondEngine.webView(for: secondRuntime) == nil)
        #expect(liveView.navigationDelegate == nil && secondView.navigationDelegate == nil)
        #expect(first.tabs.map(\.id) == ["retained"] && second.tabs.map(\.id) == ["retained"])
        first.selectTab(id: "retained")
        let saved = try #require(try store.loadMobileTabs())
        #expect(saved == document.mobileTabs)
        try #require(await first.shutdown())
        try #require(await second.shutdown())

        let reopenedStore = try BrowserSQLiteSessionStore(databaseURL: databaseURL)
        let reopenedDocument = try BrowserMobileProfileDocument(
            store: reopenedStore, loadSnapshot: { try reopenedStore.loadSnapshotStrict() },
        )
        let reopened = BrowserMobileWorkspace(
            engine: reopenedEngine, sceneID: "first", profileLoader: { reopenedDocument }, preferences: preferences,
        )
        await reopened.restore()
        #expect(reopened.isReady && reopened.selectedTabID == "retained")
        #expect(reopened.tabs.map(\.id) == saved.map(\.id))
        #expect(reopened.tabs.map(\.urlString) == saved.map(\.record.urlString))
        #expect(reopenedDocument.mobileTabs == saved)
        #expect(reopened.tabs.allSatisfy { $0.runtimeID != firstRuntime && $0.runtimeID != secondRuntime })
        try #require(await reopened.shutdown())
    }

    @Test func composedUIKitWebKitWorkspacePersistsAndRestoresStableTabs() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let directory = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString)
        let fileURL = directory.appendingPathComponent("session.json")
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        let workspace = BrowserMobileWorkspace(
            engine: engine, store: BrowserMobileFileSessionStore(fileURL: fileURL),
        )
        var reopenedWorkspace: BrowserMobileWorkspace?
        var reopenedEngine: BrowserWebKitEngine?
        defer {
            engine.shutdown()
            reopenedEngine?.shutdown()
            try? FileManager.default.removeItem(at: directory)
        }

        do {
            await workspace.restore()
            try #require(workspace.isReady)
            // The window's browser, so its page is mounted as in the app.
            let page = BrowserMobilePhoneViewController(workspace: workspace, contentView: engine.hostView)
            page.loadViewIfNeeded()
            page.view.frame = CGRect(x: 0, y: 0, width: 390, height: 844)
            page.view.layoutIfNeeded()
            let originalID = try #require(workspace.selectedTabID)
            let firstURL = try fixture.url(path: "first")
            let secondURL = try fixture.url(path: "second")
            workspace.submit(firstURL.absoluteString)
            try #require(await eventually {
                workspace.selectedTab?.title == "First" && workspace.selectedTab?.state.isLoading == false
            })
            #expect(workspace.selectedTab?.urlString == firstURL.absoluteString)

            let originalRuntime = try #require(workspace.selectedTab?.runtimeID)
            let webView = try #require(engine.webView(for: originalRuntime))
            // Follow a real document link, exercising WKNavigationDelegate's
            // page-originated path rather than issuing a second model command.
            _ = try await webView.evaluateJavaScript("document.getElementById('next').click()")
            try #require(await eventually {
                workspace.selectedTab?.title == "Second" && workspace.selectedTab?.state.isLoading == false
            })
            #expect(workspace.selectedTab?.urlString == secondURL.absoluteString)
            #expect(workspace.selectedTab?.state.canGoBack == true)
            workspace.goBack()
            try #require(await eventually {
                workspace.selectedTab?.title == "First" && workspace.selectedTab?.state.isLoading == false
            })
            #expect(workspace.selectedTab?.state.canGoForward == true)
            workspace.goForward()
            try #require(await eventually {
                workspace.selectedTab?.title == "Second" && workspace.selectedTab?.state.isLoading == false
            })

            workspace.newTab()
            let retainedID = try #require(workspace.selectedTabID)
            workspace.submit(firstURL.absoluteString)
            try #require(await eventually {
                workspace.selectedTab?.title == "First" && workspace.selectedTab?.state.isLoading == false
            })
            workspace.newTab()
            let closedID = try #require(workspace.selectedTabID)
            workspace.closeTab(id: closedID)
            #expect(workspace.selectedTabID == retainedID)
            workspace.selectTab(id: originalID)
            #expect(workspace.selectedTab?.urlString == secondURL.absoluteString)
            #expect(workspace.tabs.map(\.id) == [originalID, retainedID])
            try #require(await workspace.flushPersistence())
            let saved = try JSONDecoder().decode(BrowserMobileSession.self, from: Data(contentsOf: fileURL))
            try saved.validate()
            #expect(saved.tabs.map(\.id) == [originalID, retainedID])
            #expect(saved.tabs.map(\.urlString) == [secondURL.absoluteString, firstURL.absoluteString])
            #expect(saved.tabs.map(\.title) == ["Second", "First"])
            #expect(saved.selectedTabID == originalID)
            let oldRuntimeIDs = Set(workspace.tabs.map(\.runtimeID))
            try #require(await workspace.shutdown())

            let nextEngine = BrowserWebKitEngine(dataStore: .nonPersistent())
            reopenedEngine = nextEngine
            let reopened = BrowserMobileWorkspace(
                engine: nextEngine, store: BrowserMobileFileSessionStore(fileURL: fileURL),
            )
            reopenedWorkspace = reopened
            await reopened.restore()
            try #require(reopened.isReady)
            #expect(reopened.tabs.map(\.id) == saved.tabs.map(\.id))
            #expect(reopened.tabs.map(\.urlString) == saved.tabs.map(\.urlString))
            #expect(reopened.selectedTabID == originalID)
            #expect(oldRuntimeIDs.isDisjoint(with: reopened.tabs.map(\.runtimeID)))
            let backgroundRuntime = try #require(reopened.tabs.last?.runtimeID)
            #expect(nextEngine.webView(for: backgroundRuntime) == nil)
            try #require(await eventually {
                reopened.selectedTab?.title == "Second" && reopened.selectedTab?.state.isLoading == false
            })
            #expect(reopened.selectedTab?.urlString == secondURL.absoluteString)
            try #require(await reopened.shutdown())
        } catch {
            // Await every file worker before deleting the fixture directory.
            await workspace.shutdown()
            await reopenedWorkspace?.shutdown()
            throw error
        }
    }

    /// Side insets (a status corner block on iPhone Duo) reached a page made
    /// at size zero, and WebKit threw at launch.
    @Test func pageTakesSideViewportInsetsOnceItHasASize() throws {
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let minimum = UIEdgeInsets(top: 0, left: 0, bottom: 21, right: 40)
        let maximum = UIEdgeInsets(top: 0, left: 0, bottom: 73, right: 40)
        engine.setViewportInsets(minimum: minimum, maximum: maximum)
        try engine.createTab(id: "one", url: #require(URL(string: "about:blank")))
        engine.selectTab(id: "one")
        let webView = try #require(engine.webView(for: "one"))
        #expect(webView.maximumViewportInset == .zero)

        engine.hostView.frame = CGRect(x: 0, y: 0, width: 466, height: 678)
        engine.hostView.layoutIfNeeded()
        #expect(webView.minimumViewportInset == minimum)
        #expect(webView.maximumViewportInset == maximum)

        #expect(BrowserWebKitEngine.viewportInsets(maximum, fit: .zero) == false)
        #expect(BrowserWebKitEngine.viewportInsets(UIEdgeInsets(top: 0, left: 0, bottom: 73, right: 0), fit: .zero))
        #expect(BrowserWebKitEngine.viewportInsets(maximum, fit: CGSize(width: 466, height: 678)))
    }

    @Test func clearingHistoryResetsOnlyTheChosenStoreAndKeepsThePage() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let store = WKWebsiteDataStore.nonPersistent()
        let engine = BrowserWebKitEngine(dataStore: store)
        defer { engine.shutdown() }
        let recorder = MobileWebKitRecorder(engine: engine)
        let second = try fixture.url(path: "second")
        try engine.createTab(id: "one", url: fixture.url(path: "first"))
        engine.selectTab(id: "one")
        try #require(await eventually { recorder.finished("one", title: "First") })
        engine.navigate(id: "one", url: second)
        try #require(await eventually { recorder.finished("one", title: "Second") })
        let original = try #require(engine.webView(for: "one"))
        BrowserWebKitEngine.clearHistory(in: .nonPersistent())
        #expect(original.canGoBack && original === engine.webView(for: "one"))
        BrowserWebKitEngine.clearHistory(in: store)
        let current = try #require(engine.webView(for: "one"))
        #expect(current !== original && current.superview === engine.hostView)
        #expect(await eventually { current.url == second && !current.isLoading })
        #expect(!current.canGoBack && !current.canGoForward)
    }

    @Test func localHTTPNavigationBackForwardAndSingleMountedTab() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let recorder = MobileWebKitRecorder(engine: engine)
        let first = try fixture.url(path: "first")
        let second = try fixture.url(path: "second")
        engine.createTab(id: "one", url: first)
        engine.selectTab(id: "one")
        #expect(await eventually { recorder.finished("one", title: "First") })
        #expect(recorder.states["one"]?.url == first)
        #expect(engine.hostView.subviews.count == 1)

        engine.navigate(id: "one", url: second)
        #expect(await eventually { recorder.finished("one", title: "Second") })
        #expect(recorder.states["one"]?.canGoBack == true)
        engine.goBack(id: "one")
        #expect(await eventually { recorder.finished("one", title: "First") })
        #expect(recorder.states["one"]?.canGoForward == true)
        engine.goForward(id: "one")
        #expect(await eventually { recorder.finished("one", title: "Second") })
        #expect(recorder.states["one"]?.progress == 1)

        try engine.createTab(id: "two", url: #require(URL(string: "about:blank")))
        let firstView = try #require(engine.webView(for: "one"))
        engine.selectTab(id: "two")
        #expect(firstView.superview == nil)
        #expect(engine.hostView.subviews.count == 1)
        #expect(engine.hostView.subviews.first === engine.webView(for: "two"))
        engine.selectTab(id: "one")
        #expect(engine.hostView.subviews.first === firstView)
        #expect(firstView.canGoBack)
    }

    @Test func readerModeAndPageTextLeaveThePageAsItWas() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "one", url: fixture.url(path: "article"))
        engine.selectTab(id: "one")
        #expect(await eventually { recorder.finished("one", title: "Linden") && recorder.states["one"]?.canRead == true
        })
        let webView = try #require(engine.webView(for: "one"))

        let text = try #require(await pageText(engine, id: "one"))
        #expect(text.language == "de")
        #expect(text.texts.contains("Erste Zeile"))
        #expect(!text.texts.contains("let code = 1"), "Code stays as it is")
        #expect(!text.texts.contains("OpenArc"), "translate=no stays as it is")
        let index = try #require(text.texts.firstIndex(of: "Erste Zeile"))
        engine.applyTranslatedText(id: "one", start: index, texts: ["First line"])
        #expect(await eventually { recorder.states["one"]?.isTranslated == true })
        #expect(await bodyText(webView).contains("First line"))
        engine.restoreOriginalText(id: "one")
        #expect(await eventually { recorder.states["one"]?.isTranslated == false })
        #expect(await bodyText(webView).contains("Erste Zeile"))

        engine.setReading(id: "one", true)
        #expect(await eventually { recorder.states["one"]?.isReading == true })
        #expect(await bodyText(webView).contains("View Normal Page"))
        #expect(await !(bodyText(webView).contains("Navigation")), "The reader leaves the page's menus out")
        engine.setReading(id: "one", false)
        #expect(await eventually { recorder.states["one"]?.isReading == false })
        let restored = await bodyText(webView)
        #expect(restored.contains("Navigation"))
        #expect(!restored.contains("View Normal Page"))
    }

    @Test func statusColorTakesAPinnedHeaderOverThemeColor() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "one", url: fixture.url(path: "pinned"))
        engine.selectTab(id: "one")
        #expect(await eventually {
            recorder.finished("one", title: "Pinned") && recorder.states["one"]?.topColor != nil
                && recorder.states["one"]?.themeColor != nil
        })
        let pinned = try #require(recorder.states["one"])
        #expect(pinned.themeColor.map(rgb) == [64, 64, 64])
        #expect(pinned.statusColor.map(rgb) == [0, 0, 0], "The black header, not the gray theme-color")

        try engine.navigate(id: "one", url: fixture.url(path: "unpinned"))
        #expect(await eventually {
            recorder.finished("one", title: "Unpinned") && recorder.states["one"]?.themeColor != nil
        })
        try? await Task.sleep(for: .milliseconds(400))
        let unpinned = try #require(recorder.states["one"])
        #expect(unpinned.topColor == nil, "A header that scrolls away is not pinned")
        #expect(unpinned.statusColor.map(rgb) == [64, 64, 64])

        try engine.navigate(id: "one", url: fixture.url(path: "line"))
        #expect(await eventually {
            recorder.finished("one", title: "Line") && recorder.states["one"]?.themeColor != nil
        })
        try? await Task.sleep(for: .milliseconds(400))
        let line = try #require(recorder.states["one"])
        #expect(line.topColor == nil, "A loading bar along the top edge is not a header")
        #expect(line.statusColor.map(rgb) == [64, 64, 64])

        for (path, title, expected) in [("translucent", "Translucent", 0), ("faint", "Faint", 153)] {
            try engine.navigate(id: "one", url: fixture.url(path: path))
            #expect(await eventually {
                recorder.finished("one", title: title)
                    && recorder.states["one"]?.topColor.map(rgb) == [expected, expected, expected]
            }, "A translucent header's color, solid or over the white page")
        }
    }

    /// The bar goes by the section under it: not by the page's own background, a photo, or a gap between cards.
    @Test func sectionUnderTheBarGivesItsColor() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "one", url: fixture.url(path: "sections"))
        engine.selectTab(id: "one")
        func shows(_ color: [Int]) async -> Bool {
            await eventually { recorder.states["one"]?.bottomColor.map(rgb) == color }
        }
        let page = try #require(engine.webView(for: "one"))
        func run(_ script: String) async throws { _ = try await page.evaluateJavaScript(script + "; 0") }
        #expect(await eventually { recorder.finished("one", title: "Sections") })
        #expect(await shows([255, 255, 255]), "The white body, not the blue root")
        try await run("scrollTo(0, 1600)")
        #expect(await shows([16, 17, 20]), "The dark section")
        try await run("scrollTo(0, 3200)")
        #expect(await shows([255, 255, 255]), "A dark photo on the white page")
        try await run("scrollTo(0, 4800)")
        #expect(await shows([240, 240, 240]), "A light card")
        try await run(
            "document.querySelectorAll('article').forEach((card) => card.style.background = '#000'); document.body.click()",
        )
        #expect(await shows([0, 0, 0]), "The cards turned dark after a tap")
        try engine.navigate(id: "one", url: fixture.url(path: "bare"))
        #expect(await eventually { recorder.finished("one", title: "Bare") })
        #expect(await shows([255, 255, 255]), "A dark photo on a page that sets no background")
        try engine.navigate(id: "one", url: fixture.url(path: "baredark"))
        #expect(await eventually { recorder.finished("one", title: "Bare Dark") })
        #expect(await shows([18, 18, 18]), "The same page asking for the dark scheme")
        try engine.navigate(id: "one", url: fixture.url(path: "heldbar"))
        #expect(await eventually { recorder.finished("one", title: "Held Bar") })
        #expect(await shows([255, 255, 255]), "A site's low white bar at the edge of a black page")
        try engine.navigate(id: "one", url: fixture.url(path: "heldbutton"))
        #expect(await eventually { recorder.finished("one", title: "Held Button") })
        #expect(await shows([0, 0, 0]), "A white button in a sheet held at the edge of a black page")
    }

    /// A site that scrolls only a part of itself ends above the bar, where its own background would show.
    @Test func aPageThatEndsAboveTheBarGivesItsLowerEdge() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        let recorder = MobileWebKitRecorder(engine: engine)
        let covered = UIEdgeInsets(top: window.safeAreaInsets.top, left: 0, bottom: 100, right: 0)
        engine.setViewportInsets(minimum: covered, maximum: covered)
        engine.setObscuredInsets(covered)
        try engine.createTab(id: "one", url: fixture.url(path: "shell"))
        engine.selectTab(id: "one")
        func shows(_ color: [Int]?) async -> Bool {
            await eventually { recorder.states["one"]?.edgeColor.map(rgb) == color }
        }
        #expect(await eventually { recorder.finished("one", title: "Shell") })
        #expect(await shows([18, 18, 43]), "The part that scrolls, not the black page")
        let strip = CGRect(x: 0, y: 720, width: 390, height: 60)
        let picture = await withCheckedContinuation { done in
            engine.snapshot(id: "one", rect: strip, width: 64) { done.resume(returning: $0) }
        }
        #expect(picture?.cgImage.flatMap(BrowserMobileBackdrop.mainColor(of:)).map(rgb) == [18, 18, 43])

        try engine.navigate(id: "one", url: fixture.url(path: "chat"))
        #expect(await eventually { recorder.finished("one", title: "Chat") })
        #expect(await shows([38, 38, 74]), "The low row of a chat's field")

        try engine.navigate(id: "one", url: fixture.url(path: "framed"))
        #expect(await eventually { recorder.finished("one", title: "Framed") })
        #expect(await shows([18, 18, 43]), "Read from the picture of a frame")

        try engine.navigate(id: "one", url: fixture.url(path: "sections"))
        #expect(await eventually { recorder.finished("one", title: "Sections") })
        #expect(await shows(nil), "A page that scrolls goes on under the bar by itself")
    }

    /// A page that asks for the whole screen (Google's results) rests below
    /// the status bar and ends above the browser's bar like any other.
    @Test(arguments: ["cover", "tall"]) func aPageRestsBetweenTheStatusBarAndTheBar(path: String) async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        let top = window.safeAreaInsets.top
        try #require(top > 0)
        let recorder = MobileWebKitRecorder(engine: engine)
        engine.setObscuredInsets(UIEdgeInsets(top: top, left: 0, bottom: 34, right: 0))
        try engine.createTab(id: "one", url: fixture.url(path: path))
        engine.selectTab(id: "one")
        let scrollView = try #require(engine.webView(for: "one")).scrollView
        // All of the page: its first layout can be shorter.
        #expect(await eventually {
            recorder.finished("one", title: path.capitalized) && scrollView.contentSize.height == 3000
        })
        #expect(await eventually { scrollView.contentOffset.y == -top })
        #expect(scrollView.adjustedContentInset == UIEdgeInsets(top: top, left: 0, bottom: 34, right: 0))

        // In the middle of the page the bar moves alone; at the end it takes the page along.
        scrollView.contentOffset.y = 500
        engine.setObscuredInsets(UIEdgeInsets(top: top, left: 0, bottom: 76, right: 0))
        #expect(scrollView.contentOffset.y == 500)
        engine.setObscuredInsets(UIEdgeInsets(top: top, left: 0, bottom: 34, right: 0))
        let end = scrollView.contentSize.height - scrollView.bounds.height
        scrollView.contentOffset.y = end + 34
        engine.setObscuredInsets(UIEdgeInsets(top: top, left: 0, bottom: 76, right: 0))
        #expect(await eventually { abs(scrollView.contentOffset.y - end - 76) < 1 })
    }

    /// The bar moves with every frame of a scroll, and only the page on the screen moves with it.
    @Test func anotherTabsPageTakesTheBarsPlaceAsItIsShown() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        let top = window.safeAreaInsets.top
        engine.setObscuredInsets(UIEdgeInsets(top: top, left: 0, bottom: 76, right: 0))
        for id in ["one", "two"] {
            try engine.createTab(id: id, url: fixture.url(path: "tall"))
            engine.selectTab(id: id)
        }
        let first = try #require(engine.webView(for: "one")).scrollView
        let second = try #require(engine.webView(for: "two")).scrollView
        #expect(await eventually { first.adjustedContentInset.bottom == 76 && second.adjustedContentInset.bottom == 76
        })

        engine.setObscuredInsets(UIEdgeInsets(top: top, left: 0, bottom: 34, right: 0))
        #expect(await eventually { second.adjustedContentInset.bottom == 34 })
        #expect(first.contentInset.bottom > second.contentInset.bottom)
        engine.selectTab(id: "one")
        #expect(await eventually { first.adjustedContentInset == UIEdgeInsets(top: top, left: 0, bottom: 34, right: 0)
        })
    }

    /// Reading the colors at the page's edges lays the page out, which a scroll has no time for in every frame.
    @Test func aScrollReadsThePagesColorsTenTimesASecond() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "one", url: fixture.url(path: "tall"))
        engine.selectTab(id: "one")
        #expect(await eventually { recorder.finished("one", title: "Tall") })
        let page = try #require(engine.webView(for: "one"))
        let looks = try await page.callAsyncJavaScript("""
        const read = document.elementsFromPoint;
        const times = new Set();
        document.elementsFromPoint = function (...point) {
            times.add(document.timeline.currentTime);
            return read.apply(this, point);
        };
        const start = performance.now();
        while (performance.now() - start < 1000) {
            document.dispatchEvent(new Event("scroll"));
            await new Promise(requestAnimationFrame);
        }
        const during = times.size;
        await new Promise((done) => setTimeout(done, 400));
        return [during, times.size];
        """, contentWorld: BrowserWebKitEngine.pageToolsWorld)
        let counts = try #require(looks as? [Int])
        #expect((3...11).contains(counts[0]))
        #expect(counts[1] > counts[0], "And once more as it comes to rest")
    }

    /// The frames iPhone Duo sends last as it unfolds and folds with the
    /// keyboard up, against those of a real keyboard and its shortcuts bar.
    @Test func aKeyboardOnItsSideIsToldFromARealOne() {
        for frame in [CGRect(x: 0, y: 0, width: 61, height: 669), CGRect(x: 0, y: 144, width: 304, height: 534)] {
            #expect(BrowserPageWebView.isKeyboardOnItsSide(frame))
        }
        for frame in [
            CGRect(x: 0, y: 306, width: 466, height: 372), CGRect(x: 0, y: 337, width: 951, height: 332),
            CGRect(x: 0, y: 601, width: 951, height: 68), .zero,
        ] {
            #expect(!BrowserPageWebView.isKeyboardOnItsSide(frame))
        }
    }

    /// Pulled down past its top for pull to refresh, and loaded again, a
    /// page keeps its pinned header's color in the bar above it, as Safari
    /// does, instead of falling back to its theme-color meanwhile.
    @Test func pullToRefreshKeepsThePinnedHeaderColor() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "one", url: fixture.url(path: "pinned"))
        engine.selectTab(id: "one")
        #expect(await eventually {
            recorder.finished("one", title: "Pinned") && recorder.states["one"]?.topColor != nil
        })
        let view = try #require(engine.webView(for: "one"))
        let scrollView = view.scrollView
        // While WebKit rubber-bands the page, its pinned header no longer reads as pinned.
        let reportNoHeader = "window.webkit.messageHandlers.openArcPageTools.postMessage({ topColor: null }); 0"
        let pulled = -scrollView.adjustedContentInset.top - 120
        scrollView.contentOffset.y = pulled
        // A finger holds the page there; without one WebKit's next frame may put it back.
        let hold = scrollView.observe(\.contentOffset) { view, _ in
            MainActor.assumeIsolated {
                if view.contentOffset.y != pulled { view.contentOffset.y = pulled }
            }
        }
        #expect(BrowserWebKitEngine.isPulledPastTop(scrollView))
        _ = try await view.evaluateJavaScript(reportNoHeader, in: nil, contentWorld: BrowserWebKitEngine.pageToolsWorld)
        try? await Task.sleep(for: .milliseconds(200))
        #expect(recorder.states["one"]?.statusColor.map(rgb) == [0, 0, 0], "Pulled, the bar keeps the header's black")
        hold.invalidate()
        scrollView.contentOffset.y = -scrollView.adjustedContentInset.top
        #expect(!BrowserWebKitEngine.isPulledPastTop(scrollView))

        let before = recorder.history["one"]?.count ?? 0
        engine.reload(id: "one")
        #expect(await eventually {
            (recorder.history["one"]?.count ?? 0) > before && recorder.finished("one", title: "Pinned")
        })
        try? await Task.sleep(for: .milliseconds(400))
        let reloading = recorder.history["one"]?.dropFirst(before) ?? []
        #expect(
            reloading.allSatisfy { $0.statusColor.map(rgb) == [0, 0, 0] },
            "Loading the same page again keeps the header's black",
        )
        #expect(recorder.states["one"]?.statusColor.map(rgb) == [0, 0, 0])
    }

    /// A light page never shows before it is dark: until its late style sheet is
    /// recolored it stays hidden, and its light colors do not reach the status bar.
    @Test func adaptiveDarkModeNeverShowsTheLightPageFirst() async throws {
        let darkMode = BrowserSiteDarkMode.shared
        let wasEnabled = darkMode.isEnabled
        let appearance = darkMode.isAppearanceDark
        darkMode.isAppearanceDark = { true }
        darkMode.isEnabled = true
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer {
            darkMode.isEnabled = wasEnabled
            darkMode.isAppearanceDark = appearance
            engine.shutdown()
            fixture.stop()
        }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        window.overrideUserInterfaceStyle = .dark
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "one", url: fixture.url(path: "late"))
        engine.selectTab(id: "one")
        let view = try #require(engine.webView(for: "one"))
        // What a person would see at each moment: nothing while the body is hidden, else the header's color.
        let look = """
        (() => {
          const header = document.querySelector("header");
          if (!header || getComputedStyle(document.body).opacity === "0") return "hidden";
          return getComputedStyle(header).backgroundColor;
        })()
        """
        var looks = [String]()
        let clock = ContinuousClock()
        let deadline = clock.now.advanced(by: .seconds(8))
        while clock.now < deadline {
            if let seen = try? await view.evaluateJavaScript(look) as? String, looks.last != seen {
                looks.append(seen)
            }
            if recorder.finished("one", title: "Late"), recorder.states["one"]?.topColor != nil {
                break
            }
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(looks.contains("hidden"), "The page waits for its sheet")
        #expect(!looks.contains("rgb(250, 250, 250)"), "The header never shows light: \(looks)")
        let states = recorder.history["one"] ?? []
        let light = states.flatMap { [$0.topColor, $0.themeColor] }.compactMap(\.self).map(rgb).filter { $0[1] > 100 }
        #expect(light.isEmpty, "No light color for the status bar: \(light)")
        #expect(states.last?.topColor != nil)
    }

    /// Adaptive Dark Mode, the Mac's script, turns a light page dark from the
    /// start of the document, theme-color and pinned header included, so the
    /// status bar's band turns with it; a site turned off goes back at once.
    @Test func adaptiveDarkModeTurnsALightPageAndItsChromeColorsDark() async throws {
        let darkMode = BrowserSiteDarkMode.shared
        let wasEnabled = darkMode.isEnabled
        let appearance = darkMode.isAppearanceDark
        darkMode.isAppearanceDark = { true }
        darkMode.isEnabled = true
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        let url = try fixture.url(path: "light")
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer {
            if !darkMode.isOn(forURLString: url.absoluteString) { darkMode.toggle(forURLString: url.absoluteString) }
            darkMode.isEnabled = wasEnabled
            darkMode.isAppearanceDark = appearance
            engine.shutdown()
            fixture.stop()
        }
        #expect(!BrowserWebKitEngine.adaptiveDarkModeSource.isEmpty, "The app carries the script")
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        window.overrideUserInterfaceStyle = .dark
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        let recorder = MobileWebKitRecorder(engine: engine)
        engine.createTab(id: "one", url: url)
        engine.selectTab(id: "one")
        let view = try #require(engine.webView(for: "one"))
        let luminance = { (color: UIColor?) -> Double in
            guard let color else { return -1 }
            let channels = rgb(color).map { Double($0) / 255 }
            return 0.2126 * channels[0] + 0.7152 * channels[1] + 0.0722 * channels[2]
        }
        #expect(await eventually {
            guard let state = recorder.states["one"], recorder.finished("one", title: "Light") else { return false }
            return (0..<0.2).contains(luminance(state.themeColor)) && (0..<0.2).contains(luminance(state.topColor))
        }, "theme-color and the pinned header turn dark")
        let verdict = try await view.evaluateJavaScript(
            "window.__openArcAdaptiveDarkMode.state()", in: nil,
            contentWorld: BrowserWebKitEngine.adaptiveDarkModeWorld,
        ) as? String
        #expect(verdict == "on")
        let page = try await view.evaluateJavaScript(
            "getComputedStyle(document.body).backgroundColor",
        ) as? String
        #expect(page != "rgb(255, 255, 255)", "The page's script sees the moved colors, as the CSS does")

        // Turned off for the site: the page, its theme-color and the band go back.
        darkMode.toggle(forURLString: url.absoluteString)
        #expect(await eventually {
            luminance(recorder.states["one"]?.themeColor) > 0.9 && luminance(recorder.states["one"]?.topColor) > 0.9
        })
        let off = try await view.evaluateJavaScript(
            "window.__openArcAdaptiveDarkMode.state()", in: nil,
            contentWorld: BrowserWebKitEngine.adaptiveDarkModeWorld,
        ) as? String
        #expect(off == "off")
    }

    /// Full screen moves the page into its own window by frame and
    /// autoresizing mask; a page held by constraints sizes to nothing there.
    @Test func theShownPageFillsItsHostByFrameSoFullScreenCanResizeIt() throws {
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        engine.hostView.frame = CGRect(x: 0, y: 0, width: 400, height: 800)
        try engine.createTab(id: "tab", url: #require(URL(string: "about:blank")))
        engine.selectTab(id: "tab")
        let view = try #require(engine.webView(for: "tab"))
        #expect(view.superview === engine.hostView)
        #expect(view.translatesAutoresizingMaskIntoConstraints)
        #expect(view.frame == engine.hostView.bounds)
        #expect(!engine.hostView.constraints.contains { $0.firstItem === view || $0.secondItem === view })

        // What full screen does to the page's window, turned to landscape.
        let fullScreenWindow = UIView(frame: CGRect(x: 0, y: 0, width: 1376, height: 1032))
        fullScreenWindow.addSubview(view)
        view.frame = fullScreenWindow.bounds
        fullScreenWindow.layoutIfNeeded()
        #expect(view.frame.size == CGSize(width: 1376, height: 1032))
    }

    /// WebKit fills what the bar covers with the color of a header that sticks to the top and only passes the edge.
    @Test @available(iOS 26,*) func webKitFillsOnlyTheStripUnderTheBarAndOnlyForAPinnedBottom() async throws {
        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        engine.setObscuredInsets(UIEdgeInsets(top: 50, left: 0, bottom: 90, right: 0))
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "one", url: fixture.url(path: "passing"))
        engine.selectTab(id: "one")
        #expect(await eventually { recorder.finished("one", title: "Passing") })
        let page = try #require(engine.webView(for: "one") as? BrowserPageWebView)
        func fill() -> UIView? {
            page.scrollView.subviews.first {
                NSStringFromClass(type(of: $0)) == "WKColorExtensionView" && !$0.isHidden
                    && $0.frame.minY > page.scrollView.contentOffset.y + 400
            }
        }
        func topFill() -> UIView? {
            page.scrollView.subviews.first {
                NSStringFromClass(type(of: $0)) == "WKColorExtensionView" && !$0.isHidden && !$0.frame.isEmpty
                    && $0.frame.minY < page.scrollView.contentOffset.y + 100
            }
        }
        _ = try await page.evaluateJavaScript("scrollTo(0, header.offsetTop - innerHeight + 20); 0")
        #expect(await eventually { fill() != nil }, "WebKit takes the passing header for a pinned one")
        #expect(await eventually { fill()?.layer.mask != nil })
        #expect(!page.hasPinnedBottom)

        _ = try await page.evaluateJavaScript("scrollTo(0, header.offsetTop + 100); 0")
        #expect(await eventually { topFill() != nil }, "WebKit colors the strip over a stuck header")
        #expect(await eventually { topFill()?.layer.mask != nil }, "The browser draws that strip itself")

        _ = try await page.evaluateJavaScript(
            "header.style.cssText = 'position:fixed;left:0;right:0;bottom:0;height:40px;background:red'; scrollBy(0, 5); 0",
        )
        #expect(await eventually { page.hasPinnedBottom })
        #expect(await eventually { fill().map { $0.layer.mask == nil } == true })
    }

    /// WebKit lays a page out clear of the insets the system adjusts for, which left a strip beside the camera.
    @Test @available(iOS 26,*) func fullWidthPagesReachTheEdgesAndMakeRoomForTheKeyboard() async throws {
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        let root = UIViewController()
        root.additionalSafeAreaInsets.right = 84
        window.rootViewController = root
        window.isHidden = false
        defer { window.isHidden = true }
        let page = BrowserPageWebView(frame: root.view.bounds, configuration: WKWebViewConfiguration())
        var isFullWidth = false
        page.isFullWidth = { isFullWidth }
        root.view.addSubview(page)
        window.layoutIfNeeded()
        let safe = root.view.safeAreaInsets
        try #require(safe.right >= 84 && safe.bottom > 0)
        page.obscuredContentInsets = safe
        page.coveredInsets = safe
        page.loadHTMLString("<meta name=viewport content='width=device-width'><p>Page</p>", baseURL: nil)
        func width() async -> CGFloat? {
            await (try? page.evaluateJavaScript("document.body ? innerWidth : 0") as? Double).map { CGFloat($0) }
        }
        func hasWidth(_ expected: CGFloat) async -> Bool {
            for _ in 0..<100 {
                if let width = await width(), abs(width - expected) <= 1 { return true }
                try? await Task.sleep(nanoseconds: 50_000_000)
            }
            return false
        }
        #expect(await hasWidth(page.bounds.width - safe.right))

        isFullWidth = true
        let bar = UIEdgeInsets(top: 0, left: 0, bottom: 76, right: 0)
        page.obscuredContentInsets = bar
        page.coveredInsets = bar
        #expect(await hasWidth(page.bounds.width))
        #expect(page.scrollView.adjustedContentInset == bar)

        func moveKeyboard(top: CGFloat) {
            let screen = window.screen.bounds
            let frame = CGRect(x: 0, y: top, width: screen.width, height: 300)
            NotificationCenter.default.post(
                name: UIResponder.keyboardWillChangeFrameNotification, object: nil,
                userInfo: [UIResponder.keyboardFrameEndUserInfoKey: frame],
            )
        }
        moveKeyboard(top: window.screen.bounds.height - 300)
        #expect(page.scrollView.adjustedContentInset.bottom == 300)
        moveKeyboard(top: window.screen.bounds.height)
        #expect(page.scrollView.adjustedContentInset == bar)

        isFullWidth = false
        page.obscuredContentInsets = safe
        page.coveredInsets = safe
        #expect(await hasWidth(page.bounds.width - safe.right))
        #expect(page.scrollView.adjustedContentInset == safe)
    }

    /// Every touch in full screen brings the clock back and changes the
    /// browser's insets; a page moved by them answers beside its buttons.
    @Test @available(iOS 26,*) func fullScreenKeepsTheBrowsersInsetsOffThePageUntilItEnds() async throws {
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.rootViewController = UIViewController()
        window.isHidden = false
        defer { window.isHidden = true }
        let root = try #require(window.rootViewController?.view)
        engine.hostView.frame = root.bounds
        root.addSubview(engine.hostView)
        let recorder = MobileWebKitRecorder(engine: engine)
        engine.setAllowsElementFullscreen(true)
        let before = UIEdgeInsets(top: 32, left: 0, bottom: 64, right: 0)
        engine.setObscuredInsets(before)
        try engine.createTab(id: "tab", url: #require(URL(string: "about:blank")))
        engine.selectTab(id: "tab")
        engine.loadHTMLString("<title>Player</title><div id=player>Player</div>", baseURL: nil, id: "tab")
        #expect(await eventually { recorder.finished("tab", title: "Player") })
        let view = try #require(engine.webView(for: "tab"))
        #expect(view.obscuredContentInsets == before)

        _ = try await view.evaluateJavaScript("document.getElementById('player').requestFullscreen(); 0")
        try #require(await eventually { view.fullscreenState == .inFullscreen })
        let own = (view.obscuredContentInsets, view.scrollView.contentInset)
        let after = UIEdgeInsets(top: 0, left: 0, bottom: 20, right: 0)
        engine.setObscuredInsets(after)
        #expect(view.obscuredContentInsets == own.0)
        #expect(view.scrollView.contentInset == own.1)

        _ = try await view.evaluateJavaScript("document.exitFullscreen(); 0")
        #expect(await eventually {
            view.fullscreenState == .notInFullscreen && view.superview === engine.hostView
                && view.obscuredContentInsets == after
                && view.scrollView.contentInset.bottom == max(0, after.bottom - view.safeAreaInsets.bottom)
        })
    }

    @Test func wideIPadWindowsGetDesktopSitesUntilThePageMenuAsksForMobile() async throws {
        func traits(_ width: UIUserInterfaceSizeClass, _ height: UIUserInterfaceSizeClass) -> UITraitCollection {
            UITraitCollection {
                $0.horizontalSizeClass = width
                $0.verticalSizeClass = height
            }
        }
        #expect(BrowserWebKitEngine.defaultsToDesktopSite(idiom: .pad, traits: traits(.regular, .regular)))
        #expect(BrowserWebKitEngine.defaultsToDesktopSite(idiom: .pad, traits: nil))
        #expect(!BrowserWebKitEngine.defaultsToDesktopSite(idiom: .pad, traits: traits(.compact, .regular)))
        #expect(!BrowserWebKitEngine.defaultsToDesktopSite(idiom: .pad, traits: traits(.regular, .compact)))
        // Unfolded Duo, folded Duo or portrait iPhone, and landscape iPhone.
        #expect(!BrowserWebKitEngine.defaultsToDesktopSite(idiom: .phone, traits: traits(.regular, .regular)))
        #expect(!BrowserWebKitEngine.defaultsToDesktopSite(idiom: .phone, traits: traits(.compact, .regular)))
        #expect(!BrowserWebKitEngine.defaultsToDesktopSite(idiom: .phone, traits: traits(.regular, .compact)))
        #expect(!BrowserWebKitEngine.defaultsToDesktopSite(idiom: .phone, traits: nil))

        let fixture = try LocalBrowserHTTPFixture()
        try await fixture.start()
        defer { fixture.stop() }
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "tab", url: fixture.url(path: "agent"))
        engine.selectTab(id: "tab")
        let windowTraits = try #require(BrowserMobileTestScene.windowScene).traitCollection
        let expectsDesktop = UIDevice.current.userInterfaceIdiom == .pad
            && windowTraits.horizontalSizeClass == .regular && windowTraits.verticalSizeClass == .regular
        #expect(await eventually { recorder.states["tab"]?.title.contains("Mozilla") == true })
        let defaultAgent = try #require(recorder.states["tab"]?.title)
        #expect(defaultAgent.contains("Macintosh") == expectsDesktop)
        // Without Safari's tokens Google serves its basic pages.
        #expect(defaultAgent.contains(" Version/") && defaultAgent.contains(" Safari/"))
        #expect(engine.prefersDesktopSite(id: "tab") == expectsDesktop)

        engine.setPrefersDesktopSite(id: "tab", !expectsDesktop)
        #expect(engine.prefersDesktopSite(id: "tab") == !expectsDesktop)
        #expect(await eventually {
            recorder.states["tab"]?.title.contains("Macintosh") == !expectsDesktop
                && recorder.states["tab"]?.isLoading == false
        })
        let pickedAgent = try #require(recorder.states["tab"]?.title)
        #expect(pickedAgent.contains(" Version/") && pickedAgent.contains(" Safari/"))
        #expect(pickedAgent.contains("Mobile/") == expectsDesktop)
    }

    @Test func sitePlayersFillTheScreenOnlyInAWideWindowUnlessSettingsKeepTheSystemPlayer() async throws {
        let defaults = try #require(UserDefaults(suiteName: "BrowserMobileSystemPlayer.\(UUID().uuidString)"))
        #expect(BrowserMobileSystemPlayerSetting.allowsSitePlayer(horizontalSizeClass: .regular, defaults: defaults))
        #expect(!BrowserMobileSystemPlayerSetting.allowsSitePlayer(horizontalSizeClass: .compact, defaults: defaults))
        BrowserMobileSystemPlayerSetting.set(true, defaults: defaults)
        #expect(!BrowserMobileSystemPlayerSetting.allowsSitePlayer(horizontalSizeClass: .regular, defaults: defaults))

        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "tab", url: #require(URL(string: "about:blank")))
        engine.loadHTMLString("<title>Player</title>", baseURL: nil, id: "tab")
        let view = try #require(engine.webView(for: "tab"))
        #expect(await eventually { recorder.finished("tab", title: "Player") })
        #expect(try await view.evaluateJavaScript(fullscreenProbe) as? String == "false false")
        // WebKit gives a document the fullscreen API as it creates it: the next page has it.
        engine.setAllowsElementFullscreen(true)
        engine.loadHTMLString("<title>Player 2</title>", baseURL: nil, id: "tab")
        #expect(await eventually { recorder.finished("tab", title: "Player 2") })
        #expect(try await view.evaluateJavaScript(fullscreenProbe) as? String == "true true")
        try engine.createTab(id: "next", url: #require(URL(string: "about:blank")))
        engine.loadHTMLString("<title>Next</title>", baseURL: nil, id: "next")
        #expect(engine.webView(for: "next")?.configuration.preferences.isElementFullscreenEnabled == true)
        engine.setAllowsElementFullscreen(false)
        engine.loadHTMLString("<title>Player 3</title>", baseURL: nil, id: "tab")
        #expect(await eventually { recorder.finished("tab", title: "Player 3") })
        #expect(try await view.evaluateJavaScript(fullscreenProbe) as? String == "false false")
    }

    @Test func restoringManyTabsCreatesOnlySelectedWebView() throws {
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let url = try #require(URL(string: "about:blank"))
        for index in 0..<1000 {
            engine.createTab(id: "saved-\(index)", url: url)
        }
        #expect((0..<1000).allSatisfy { engine.webView(for: "saved-\($0)") == nil })
        engine.selectTab(id: "saved-500")
        #expect(engine.webView(for: "saved-500") != nil)
        #expect((0..<1000).count(where: { engine.webView(for: "saved-\($0)") != nil }) == 1)
        engine.closeTab(id: "saved-999")
        #expect(engine.webView(for: "saved-999") == nil)
        engine.navigate(id: "saved-100", url: url)
        #expect(engine.webView(for: "saved-100") != nil)
        #expect(engine.hostView.subviews.first === engine.webView(for: "saved-500"))
    }

    @Test func newerNavigationRejectsOldFailureAndCompletion() async throws {
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "tab", url: #require(URL(string: "about:blank")))
        engine.selectTab(id: "tab")
        let view = try #require(engine.webView(for: "tab"))
        let first = try #require(engine.loadHTMLString(
            "<title>Old</title>", baseURL: URL(string: "https://fixture.invalid/old"), id: "tab",
        ))
        let secondURL = try #require(URL(string: "https://fixture.invalid/new"))
        engine.loadHTMLString("<title>New</title>", baseURL: secondURL, id: "tab")
        engine.webView(view, didFailProvisionalNavigation: first, withError: URLError(.timedOut))
        engine.webView(view, didFinish: first)
        #expect(recorder.states["tab"]?.url == secondURL)
        #expect(recorder.states["tab"]?.error == nil)
        #expect(recorder.states["tab"]?.isLoading == true)
        #expect(await eventually { recorder.finished("tab", title: "New") })
        #expect(recorder.states["tab"]?.url == secondURL)
    }

    @Test func closeAndShutdownRejectLateDelegatesAndReleaseViews() async throws {
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "tab", url: #require(URL(string: "about:blank")))
        engine.selectTab(id: "tab")
        let releasedView = WeakMobileWebView()
        do {
            let view = try #require(engine.webView(for: "tab"))
            releasedView.value = view
            let navigation = engine.loadHTMLString("<title>Closing</title>", baseURL: nil, id: "tab")
            engine.selectTab(id: "tab")
            engine.closeTab(id: "tab")
            let countAfterClose = recorder.eventCount
            engine.webViewWebContentProcessDidTerminate(view)
            engine.webView(view, didFinish: navigation)
            engine.webView(view, didFail: navigation, withError: URLError(.timedOut))
            #expect(recorder.eventCount == countAfterClose)
            #expect(recorder.closedIDs == ["tab"])
            #expect(view.navigationDelegate == nil)
            #expect(view.uiDelegate == nil)
            #expect(engine.hostView.subviews.isEmpty)
            #expect(engine.webView(for: "tab") == nil)
        }
        #expect(await eventually { releasedView.value == nil })

        try engine.createTab(id: "next", url: #require(URL(string: "about:blank")))
        engine.selectTab(id: "next")
        let next = try #require(engine.webView(for: "next"))
        engine.shutdown()
        engine.webViewWebContentProcessDidTerminate(next)
        try engine.createTab(id: "after-shutdown", url: #require(URL(string: "about:blank")))
        #expect(engine.webView(for: "next") == nil)
        #expect(engine.webView(for: "after-shutdown") == nil)
        #expect(engine.onEvent == nil)
        #expect(engine.onPopupCreated == nil)
    }

    @Test func popupUsesSuppliedConfigurationAndSynchronousAdoptionWithoutLoadingTwice() throws {
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let configuration = WKWebViewConfiguration()
        let popupStore = WKWebsiteDataStore.nonPersistent()
        let userContent = WKUserContentController()
        configuration.websiteDataStore = popupStore
        configuration.userContentController = userContent
        configuration.defaultWebpagePreferences.allowsContentJavaScript = false
        var adoptedID: String?
        var registeredBeforeCallback = false
        engine.onPopupCreated = { id, url in
            adoptedID = id
            registeredBeforeCallback = engine.webView(for: id) != nil
            #expect(url?.absoluteString == "https://fixture.invalid/popup")
            engine.selectTab(id: id)
        }
        let popup = try #require(engine.adoptPopup(
            configuration: configuration, url: URL(string: "https://fixture.invalid/popup"),
        ))
        let id = try #require(adoptedID)
        #expect(registeredBeforeCallback)
        #expect(engine.webView(for: id) === popup)
        #expect(popup.configuration.websiteDataStore === popupStore)
        #expect(popup.configuration.userContentController === userContent)
        #expect(popup.configuration.defaultWebpagePreferences.allowsContentJavaScript == false)
        #expect(popup.url == nil)
        #expect(popup.isLoading == false)
        #expect(engine.hostView.subviews.first === popup)

        engine.onPopupCreated = { id, _ in engine.closeTab(id: id) }
        #expect(engine.adoptPopup(configuration: configuration, url: nil) == nil)
        engine.onPopupCreated = nil
        #expect(engine.adoptPopup(configuration: configuration, url: nil) == nil)
    }

    @Test func linkMenuNewTabShowsAndTakesOverThePreviewPage() async throws {
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let url = try #require(URL(string: "https://fixture.invalid/linked"))
        try engine.createTab(id: "one", url: #require(URL(string: "about:blank")))
        engine.selectTab(id: "one")
        let opener = try #require(engine.webView(for: "one"))
        var events = [String]()
        var opensTab = true
        engine.onEvent = { event in
            switch event {
            case .linkWillOpenInNewTab(let link): events.append("will \(link.absoluteString)")
            case .openInNewTab(let link, let inBackground):
                events.append("open \(link.absoluteString) \(inBackground)")
                guard opensTab else { return }
                engine.createTab(id: "two", url: link)
                engine.selectTab(id: "two")
            default: break
            }
        }
        let preview = WKWebView(frame: .zero, configuration: opener.configuration)
        preview.allowsLinkPreview = false
        engine.openInNewTab(url, preview: preview)
        #expect(events == ["will https://fixture.invalid/linked"], "The page moves away before the tab opens")
        #expect(preview.superview === engine.hostView, "The preview's page takes the page's place at once")
        #expect(await eventually { events.count == 2 })
        #expect(events.last == "open https://fixture.invalid/linked false")
        #expect(engine.webView(for: "two") === preview)
        #expect(preview.superview === engine.hostView && opener.superview == nil)
        #expect(preview.allowsLinkPreview && preview.allowsBackForwardNavigationGestures)

        opensTab = false
        let unused = WKWebView(frame: .zero, configuration: opener.configuration)
        engine.openInNewTab(url, preview: unused)
        #expect(unused.superview === engine.hostView)
        #expect(await eventually { events.count == 4 })
        #expect(unused.superview == nil, "A preview no tab took leaves the page")
    }

    @Test func processTerminationReloadsAsThePageShowsAndLoadFailureExposesRetry() async throws {
        let engine = BrowserWebKitEngine(dataStore: .nonPersistent())
        defer { engine.shutdown() }
        let recorder = MobileWebKitRecorder(engine: engine)
        try engine.createTab(id: "tab", url: #require(URL(string: "about:blank")))
        let navigation = try #require(engine.loadHTMLString("<title>Recovered</title>", baseURL: nil, id: "tab"))
        let view = try #require(engine.webView(for: "tab"))
        #expect(await eventually { recorder.finished("tab", title: "Recovered") })

        // Out of sight, the page keeps its title and waits to be shown.
        // Exercise the real delegate entry point without killing a system process.
        engine.webViewWebContentProcessDidTerminate(view)
        #expect(recorder.states["tab"]?.error == nil)
        #expect(recorder.states["tab"]?.title == "Recovered")
        #expect(recorder.states["tab"]?.isLoading == false)
        engine.webView(view, didFinish: navigation)
        #expect(recorder.states["tab"]?.isLoading == false, "The ended document's callbacks are stale")

        let window = try UIWindow(windowScene: #require(BrowserMobileTestScene.windowScene))
        window.frame = CGRect(x: 0, y: 0, width: 390, height: 800)
        engine.hostView.frame = window.bounds
        window.addSubview(engine.hostView)
        window.isHidden = false
        defer { window.isHidden = true }
        engine.selectTab(id: "tab")
        #expect(recorder.states["tab"]?.isLoading == true, "Showing the page loads it again")
        #expect(await eventually { recorder.finished("tab", title: "Recovered") })

        // A page in sight loads again at once; failing again right away shows the error.
        engine.terminationRetryInterval = .zero
        engine.webViewWebContentProcessDidTerminate(view)
        #expect(recorder.states["tab"]?.isLoading == true)
        #expect(recorder.states["tab"]?.error == nil)
        #expect(await eventually { recorder.finished("tab", title: "Recovered") })
        engine.terminationRetryInterval = .seconds(60)
        engine.webViewWebContentProcessDidTerminate(view)
        #expect(recorder.states["tab"]?.error != nil)
        #expect(recorder.states["tab"]?.isLoading == false)
        engine.reload(id: "tab")
        #expect(await eventually { recorder.finished("tab", title: "Recovered") })

        let failed = try #require(engine.loadHTMLString("<title>Retried</title>", baseURL: nil, id: "tab"))
        engine.webView(view, didFailProvisionalNavigation: failed, withError: URLError(.cannotConnectToHost))
        #expect(recorder.states["tab"]?.error != nil)
        engine.reload(id: "tab")
        #expect(await eventually { recorder.finished("tab", title: "Retried") })
    }

    @Test func isolatedDataStoresAndUnsupportedAddress() async throws {
        let firstStore = WKWebsiteDataStore.nonPersistent()
        let secondStore = WKWebsiteDataStore.nonPersistent()
        let first = BrowserWebKitEngine(dataStore: firstStore)
        let second = BrowserWebKitEngine(dataStore: secondStore)
        defer { first.shutdown()
            second.shutdown()
        }
        let recorder = MobileWebKitRecorder(engine: first)
        try first.createTab(id: "one", url: #require(URL(string: "about:blank")))
        try second.createTab(id: "two", url: #require(URL(string: "about:blank")))
        first.selectTab(id: "one")
        second.selectTab(id: "two")
        #expect(first.webView(for: "one")?.configuration.websiteDataStore === firstStore)
        #expect(second.webView(for: "two")?.configuration.websiteDataStore === secondStore)
        let cookie = try #require(HTTPCookie(properties: [
            .domain: "fixture.invalid", .path: "/", .name: "isolated", .value: "one",
        ]))
        await firstStore.httpCookieStore.setCookie(cookie)
        #expect(await firstStore.httpCookieStore.allCookies().contains { $0.name == "isolated" })
        #expect(await secondStore.httpCookieStore.allCookies().isEmpty)
        #expect(await eventually { recorder.states["one"]?.isLoading == false })
        try first.navigate(id: "one", url: #require(URL(string: "openarc://settings")))
        #expect(recorder.states["one"]?.error != nil)
        #expect(recorder.states["one"]?.url?.absoluteString == "about:blank")
    }
}

// MARK: - WeakMobileWebView

@MainActor private final class WeakMobileWebView {
    weak var value: WKWebView?
}

// MARK: - MobileWebKitRecorder

@MainActor private final class MobileWebKitRecorder {
    // MARK: Internal

    var states = [String: BrowserMobilePageState]()
    /// Every state each page reported, in order.
    var history = [String: [BrowserMobilePageState]]()
    var closedIDs = [String]()
    var eventCount = 0

    init(engine: BrowserWebKitEngine) {
        engine.onEvent = { [weak self] event in
            guard let self else { return }
            eventCount += 1
            switch event {
            case .state(let id, let state):
                states[id] = state
                history[id, default: []].append(state)
            case .closed(let id): closedIDs.append(id)
            case .activateRequested, .extensionSettingsRequested,
                 .httpAuthenticationFinished,
                 .httpAuthenticationRequested,
                 .javaScriptDialogFinished,
                 .javaScriptDialogRequested,
                 .linkWillOpenInNewTab,
                 .openInNewTab,
                 .pinchTaken: break
            }
        }
    }

    func finished(_ id: String, title: String) -> Bool {
        states[id]?.title == title && states[id]?.isLoading == false && states[id]?.error == nil
    }
}

@MainActor private func eventually(
    timeout: Duration = .seconds(8), condition: () -> Bool,
) async -> Bool {
    let clock = ContinuousClock()
    let deadline = clock.now.advanced(by: timeout)
    while clock.now < deadline {
        if condition() {
            return true
        }
        try? await Task.sleep(for: .milliseconds(20))
    }
    return condition()
}

@MainActor private func pageText(_ engine: BrowserWebKitEngine, id: String) async -> BrowserMobilePageText? {
    await withCheckedContinuation { continuation in
        engine.pageText(id: id) { continuation.resume(returning: $0) }
    }
}

@MainActor private func bodyText(_ webView: WKWebView) async -> String {
    await (try? webView.evaluateJavaScript("document.body.innerText") as? String) ?? ""
}

/// What a page's player asks before it fills the screen with itself.
private let fullscreenProbe = "String(!!document.fullscreenEnabled) + ' ' + String(!!document.webkitFullscreenEnabled)"

@MainActor private func rgb(_ color: UIColor) -> [Int] {
    var red: CGFloat = 0, green: CGFloat = 0, blue: CGFloat = 0, alpha: CGFloat = 0
    color.getRed(&red, green: &green, blue: &blue, alpha: &alpha)
    return [red, green, blue].map { Int(($0 * 255).rounded()) }
}

/// A black header over a white page whose theme-color is gray; `position`
/// pins it to the top edge or lets it scroll.
private func tallPageHTML(title: String, viewport: String) -> String {
    """
    <html><head><title>\(title)</title><meta name="viewport" content="\(viewport)"></head>
    <body style="margin: 0"><div style="height: 3000px"></div></body></html>
    """
}

private func headerPageHTML(
    title: String, position: String, color: String = "#000", height: Int = 55,
) -> String {
    """
    <html><head><title>\(title)</title><meta name="viewport" content="width=device-width">
    <meta name="theme-color" content="#404040"><style>
    body { margin: 55px 0 0; background: #fff; }
    header { position: \(position); top: 0; left: 0; right: 0; height: \(height)px; background: \(color); }
    header a { display: inline-block; margin: 10px; padding: 8px; background: #c33; color: #fff; }
    </style></head><body><header><a href="/first">Logo</a></header><p>Page</p></body></html>
    """
}

/// Four tall sections: the page's own white, a dark one, a dark photo, and cards with narrow gaps over a dark one.
private let sectionsPageHTML = """
<html><head><title>Sections</title><meta name="viewport" content="width=device-width"><style>
html { background: #14208c; } body { margin: 0; background: #fff; }
section { height: 1600px; } .dark { background: #101114; }
img { display: block; width: 100%; height: 1600px; background: #000; }
article { height: 300px; margin-bottom: 12px; background: #f0f0f0; }
</style></head><body><section></section><section class="dark"></section>
<section><img alt="" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"></section>
<section class="dark"><article></article><article></article><article></article><article></article></section>
</body></html>
"""

/// A dark photo on a page that leaves its background to the engine.
private func barePageHTML(title: String, head: String = "") -> String {
    """
    <html><head><title>\(title)</title><meta name="viewport" content="width=device-width">\(head)
    <style>body { margin: 0; } img { display: block; width: 100%; height: 1600px; background: #000; }</style></head>
    <body><img alt="" src="data:image/gif;base64,R0lGODlhAQABAIAAAAAAAP///yH5BAEAAAAALAAAAAABAAEAAAIBRAA7"></body></html>
    """
}

/// A long black page that holds a clear sheet at its lower edge, with a low white row in it.
private func heldPageHTML(title: String, padding: Int) -> String {
    """
    <!doctype html><html><head><title>\(title)</title><meta name="viewport" content="width=device-width"><style>
    body { margin: 0; height: 3000px; background: #000; }
    div { position: fixed; left: 0; right: 0; bottom: 0; padding: \(padding)px; }
    button { display: block; width: 100%; height: 60px; border: 0; background: #fff; }
    </style></head><body><div><button></button></div></body></html>
    """
}

/// A light page with a light theme-color and a light header pinned to its top edge.
private let lightPageHTML = """
<html><head><title>Light</title><meta name="viewport" content="width=device-width">
<meta name="theme-color" content="#f8f8f8"><style>
body { margin: 55px 0 0; background: #fff; color: #222; }
header { position: fixed; top: 0; left: 0; right: 0; height: 55px; background: #fafafa; }
</style></head><body><header>Header</header><p>Page</p></body></html>
"""

/// The same page with its styles in a sheet that arrives after the document.
private let lateStylesPageHTML = """
<html><head><title>Late</title><meta name="viewport" content="width=device-width">
<meta name="theme-color" content="#f8f8f8"><link rel="stylesheet" href="/late.css">
</head><body><header>Header</header><p>Page</p></body></html>
"""

private let lateStyles = """
body { margin: 55px 0 0; background: #fff; color: #222; }
header { position: fixed; top: 0; left: 0; right: 0; height: 55px; background: #fafafa; }
"""

/// An article long enough to read in Reader Mode, with code and an untranslatable name.
private let mobileArticleHTML = """
<html lang="de"><head><title>Linden</title><meta name="viewport" content="width=device-width"></head>
<body><nav><a href="/first">Navigation</a></nav><article><h1>Linden</h1>
<p>Erste Zeile</p>
<p>Die Linden bilden eine Pflanzengattung in der Unterfamilie der Lindengewächse innerhalb der Familie der Malvengewächse. Die etwa 45 Arten sind in den gemäßigten Gebieten der Nordhalbkugel verbreitet.</p>
<p>Lindenarten sind sommergrüne Bäume, die Wuchshöhen von bis zu 40 Metern erreichen können. Sie bilden oft eine breite, gewölbte Krone, und ihre Rinde ist in der Jugend glatt und später längsrissig.</p>
<p>Die wechselständig angeordneten Laubblätter sind meist herzförmig und am Rand gesägt. Die Blüten stehen in Trugdolden, deren Stiel mit einem flügelartigen Hochblatt verwachsen ist, das beim Fruchtflug hilft.</p>
<p>Lindenholz ist weich und leicht zu bearbeiten, weshalb es seit Jahrhunderten für Schnitzereien verwendet wird. Die Blüten werden als Tee getrunken, und Bienen sammeln von ihnen einen begehrten Honig.</p>
<pre><code>let code = 1</code></pre><p><span translate="no">OpenArc</span></p>
</article></body></html>
"""

// MARK: - LocalBrowserHTTPFixture

/// Disposable loopback HTTP documents; no internet requests or shared cookies.
@MainActor private final class LocalBrowserHTTPFixture {
    // MARK: Private

    private let listener: NWListener
    private var startContinuation: CheckedContinuation<Void, Error>?
    private var startTimeout: Task<Void, Never>?

    init() throws {
        let parameters = NWParameters.tcp
        parameters.requiredLocalEndpoint = .hostPort(host: "127.0.0.1", port: .any)
        self.listener = try NWListener(using: parameters)
    }

    // MARK: Internal

    func start() async throws {
        try await withCheckedThrowingContinuation { continuation in
            startContinuation = continuation
            listener.stateUpdateHandler = { [weak self] state in
                Task { @MainActor [weak self] in
                    guard let self else { return }
                    switch state {
                    case .ready:
                        startTimeout?.cancel()
                        startContinuation?.resume()
                        startContinuation = nil
                    case .failed(let error),
                         .waiting(let error):
                        startTimeout?.cancel()
                        startContinuation?.resume(throwing: error)
                        startContinuation = nil
                    default: break
                    }
                }
            }
            listener.newConnectionHandler = { connection in
                connection.start(queue: .main)
                connection.receive(minimumIncompleteLength: 1, maximumLength: 8192) { data, _, _, _ in
                    let request = data.flatMap { String(data: $0, encoding: .utf8) } ?? ""
                    let title = request.hasPrefix("GET /second ") ? "Second" : "First"
                    let path = request.split(separator: " ").dropFirst().first
                    let body =
                        switch path {
                        case "/agent": "<html><head><script>document.title = navigator.userAgent</script></head></html>"
                        case "/article": mobileArticleHTML
                        case "/light": lightPageHTML
                        case "/sections": sectionsPageHTML
                        case "/bare": barePageHTML(title: "Bare")
                        case "/baredark":
                            barePageHTML(title: "Bare Dark", head: "<meta name='color-scheme' content='dark'>")
                        case "/heldbar": heldPageHTML(title: "Held Bar", padding: 0)
                        case "/heldbutton": heldPageHTML(title: "Held Button", padding: 16)
                        case "/shell":
                            "<title>Shell</title><meta name=viewport content='width=device-width'><style>html,body{margin:0;"
                                + "height:100%;background:#0b0b0b;overflow:hidden}</style><div style='height:100%;"
                                + "overflow:auto;background:#12122b'><div style='height:3000px'></div></div>"
                        case "/chat":
                            "<!doctype html><title>Chat</title><meta name=viewport content='width=device-width'>"
                                + "<style>html,body{margin:0;"
                                + "height:100%;background:#0b0b0b;overflow:hidden}</style><div style='height:100%;display:flex;"
                                + "flex-direction:column'><div style='flex:1;overflow:auto;background:#12122b'><div "
                                + "style='height:3000px'></div></div><div style='height:60px;background:#26264a'></div></div>"
                        case "/framed":
                            "<!doctype html><title>Framed</title><meta name=viewport content='width=device-width'>"
                                + "<style>html,body{margin:0;"
                                + "height:100%;background:#0b0b0b;overflow:hidden}iframe{display:block;border:0;width:100%;"
                                + "height:100%}</style><iframe src='/shell'></iframe>"
                        case "/pinned": headerPageHTML(title: "Pinned", position: "fixed")
                        case "/translucent":
                            headerPageHTML(title: "Translucent", position: "fixed", color: "rgba(0, 0, 0, 0.9)")
                        case "/faint":
                            headerPageHTML(title: "Faint", position: "fixed", color: "rgba(0, 0, 0, 0.4)")
                        case "/cover": tallPageHTML(title: "Cover", viewport: "width=device-width, viewport-fit=cover")
                        case "/tall": tallPageHTML(title: "Tall", viewport: "width=device-width")
                        case "/unpinned": headerPageHTML(title: "Unpinned", position: "absolute")
                        case "/passing":
                            "<title>Passing</title><meta name=viewport content='width=device-width'><body style='margin:0'>"
                                + "<div style='height:2000px'></div><div id=header style='position:sticky;top:0;"
                                + "height:40px;background:red'></div><div style='height:2000px'></div>"
                        case "/line": headerPageHTML(title: "Line", position: "fixed", color: "#06f", height: 3)
                        case "/late": lateStylesPageHTML
                        case "/late.css": lateStyles
                        default: "<html><head><title>\(title)</title></head><body>\(title)<a id='next' href='/second'>Next</a></body></html>"
                        }
                    let isSheet = path?.hasSuffix(".css") == true
                    let type = isSheet ? "text/css" : "text/html"
                    let response = "HTTP/1.1 200 OK\r\nContent-Type: \(type); charset=utf-8\r\nContent-Length: \(body.utf8.count)\r\nConnection: close\r\n\r\n\(body)"
                    DispatchQueue.main.asyncAfter(deadline: .now() + (isSheet ? 0.4 : 0)) {
                        connection.send(content: Data(response.utf8), completion: .contentProcessed { _ in
                            connection.cancel()
                        })
                    }
                }
            }
            listener.start(queue: .main)
            startTimeout = Task { @MainActor [weak self] in
                try? await Task.sleep(for: .seconds(5))
                guard !Task.isCancelled, let self else { return }
                startContinuation?.resume(throwing: URLError(.timedOut))
                startContinuation = nil
                listener.cancel()
            }
        }
    }

    func url(path: String) throws -> URL {
        let port = try #require(listener.port)
        return try #require(URL(string: "http://127.0.0.1:\(port.rawValue)/\(path)"))
    }

    func stop() {
        startTimeout?.cancel()
        startContinuation?.resume(throwing: URLError(.cancelled))
        startContinuation = nil
        listener.cancel()
    }
}
