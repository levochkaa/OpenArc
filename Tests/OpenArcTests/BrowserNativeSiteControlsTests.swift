// BrowserNativeSiteControlsTests.swift

import AppKit
import Testing

// MARK: - BrowserNativeSiteControlsTests

@Suite(.serialized)
@MainActor struct BrowserNativeSiteControlsTests {
    // MARK: Internal

    @Test func navigationIdentifiersBelongOnlyToTheBarWithTheButtons() {
        let model = makeModel()
        let sidebarURL = BrowserSiteControlsNSView(model: model, mode: .sidebar)
        let toolbar = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        for id in ["browser.site.back", "browser.site.forward", "browser.site.reload"] {
            #expect(!sidebarURL.subviews.contains { $0.accessibilityIdentifier() == id })
            #expect(toolbar.subviews.count { $0.accessibilityIdentifier() == id } == 1)
        }
    }

    @Test func pageToolbarKeepsTheAddressCenteredAndThePreviousStyleOptional() {
        let model = makeModel()
        let view = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        view.frame = NSRect(x: 0, y: 0, width: 900, height: 32)
        view.layoutSubtreeIfNeeded()
        #expect(view.pageStyle)
        #expect(view.urlButton.frame.midX == 450)
        #expect(view.splitButton.frame == NSRect(x: 863, y: 4, width: 32, height: 24))
        #expect(view.siteButton.frame == NSRect(x: 827, y: 2, width: 32, height: 28))
        #expect(view.copyButton.frame.width == 24)
        model.userPreferencesStore.openArcToolbar = true
        view.refresh()
        view.layoutSubtreeIfNeeded()
        #expect(!view.pageStyle)
        #expect(view.urlButton.frame.width == BrowserChromeLayout.siteToolbarURLButtonMaximumWidth)
    }

    @Test func translationKeepsItsOwnHitAreaOutsideTheToolbarTitle() throws {
        let model = makeModel()
        let tab = try #require(model.currentTab)
        let view = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        view.frame = NSRect(x: 0, y: 0, width: 900, height: 32)
        view.layoutSubtreeIfNeeded()
        let title = view.urlButton.frame
        let site = view.siteButton.frame
        model.pageLanguages[tab.id] = "th"
        view.refresh()
        view.urlButton.setHovered(true)
        view.layoutSubtreeIfNeeded()
        #expect(view.urlButton.frame == title)
        #expect(view.siteButton.frame == site)
        #expect(!view.translateButton.isHidden)
        #expect(view.translateButton.frame == NSRect(x: site.minX - 36, y: 4, width: 32, height: 24))
        #expect(view.pageAddressHighlight?.intersects(view.translateButton.frame) == false)
        model.pageLanguages[tab.id] = nil
        view.refresh()
        view.layoutSubtreeIfNeeded()
        #expect(view.translateButton.isHidden)
        #expect(view.urlButton.frame == title)
    }

    @Test func sidebarOffersTranslationOnItsOwnLineAndKeepsTheAction() throws {
        let driver = FakeBrowserTabDriver()
        let model = makeModel(driver: driver)
        let tab = try #require(model.currentTab)
        model.pageLanguages[tab.id] = "th"
        let view = BrowserSiteControlsNSView(model: model, mode: .sidebar)
        view.frame = NSRect(x: 0, y: 0, width: 212, height: 36)
        let parent = NSView(frame: view.frame)
        parent.addSubview(view)
        view.layoutSubtreeIfNeeded()
        let button = try #require(view.subviews.first { $0.accessibilityIdentifier() == "browser.site.translate" })
        #expect(!button.isHidden)
        let caption = try #require(button.subviews.compactMap { $0 as? NSTextField }.first)
        let cell = try #require(caption.cell)
        #expect(caption.frame.width >= cell.cellSize.width)

        // Hover actions take priority over a long caption, including a missing localization's key.
        view.isSidebarHovered = true
        view.layoutSubtreeIfNeeded()
        let available = view.copyButton.frame.minX - button.frame.minX
        #expect(caption.frame.width == min(ceil(cell.cellSize.width), available))
        let label = try #require(view.urlButton.subviews.flatMap(\.subviews).compactMap { $0 as? NSTextField }.first)
        let address = view.convert(label.bounds, from: label)
        #expect(address.height > 0)
        #expect(address.maxY <= button.frame.minY)
        #expect(button.frame.minY == view.bounds.midY)
        #expect(button.frame.maxX <= view.copyButton.frame.minX)
        let center = button.convert(NSPoint(x: button.bounds.midX, y: button.bounds.midY), to: parent)
        #expect(view.hitTest(center) === button)
        #expect(view.hitTest(view.convert(NSPoint(x: address.midX, y: address.midY), to: parent)) === view.urlButton)
        driver.nextTranslationStart = .started
        #expect(button.accessibilityPerformPress())
        #expect(driver.translationRequests.map(\.tabID) == [tab.id])
        model.forgetPageLanguage(tabID: tab.id)
    }

    @Test func pageAddressHoverPadsOnlyTheBackground() {
        let model = makeModel()
        let view = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        view.frame = NSRect(x: 0, y: 0, width: 900, height: 32)
        view.layoutSubtreeIfNeeded()
        let title = view.urlButton.frame
        let copy = view.copyButton.frame
        #expect(view.pageAddressHighlight == nil)
        view.urlButton.setHovered(true)
        view.layoutSubtreeIfNeeded()
        #expect(view.pageAddressHighlight == title.insetBy(dx: -6, dy: 0))
        #expect(title.height == 24)
        #expect(view.urlButton.frame == title)
        #expect(view.copyButton.frame == copy)
        #expect(view.urlButton.fillColor == .clear)
        view.urlButton.setHovered(false)
        #expect(view.pageAddressHighlight == nil)
        model.userPreferencesStore.openArcToolbar = true
        view.refresh()
        view.urlButton.setHovered(true)
        #expect(view.pageAddressHighlight == nil)
    }

    @Test func pageToolbarKeepsItsColorDuringNavigationAndResamplesDarkMode() throws {
        let driver = FakeBrowserTabDriver()
        let model = makeModel(driver: driver)
        let id = try #require(model.currentTab?.id)
        model.userPreferencesStore.siteURLToolbarEnabled = true
        driver.emitLoadingStateChange(id: id, isLoading: false)
        driver.javaScriptAnswer = { _ in String(0x10D1120) }
        let view = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        view.refresh()
        let navy = NSColor(srgbRed: 13 / 255, green: 17 / 255, blue: 32 / 255, alpha: 1)
        #expect(view.pageBackground.fillColor == navy)
        driver.emitLoadingStateChange(id: id, isLoading: true)
        view.refresh()
        #expect(view.pageBackground.fillColor == navy)
        driver.javaScriptAnswer = { _ in String(0xFFFFFF) }
        driver.emitLoadingStateChange(id: id, isLoading: false)
        view.refresh()
        #expect(view.pageBackground.fillColor == navy)
        let pixel = try #require(NSBitmapImageRep(
            bitmapDataPlanes: nil, pixelsWide: 1, pixelsHigh: 1, bitsPerSample: 8, samplesPerPixel: 4,
            hasAlpha: true, isPlanar: false, colorSpaceName: .deviceRGB, bytesPerRow: 0, bitsPerPixel: 0,
        ))
        var rgb = [41, 40, 49, 255]
        pixel.setPixel(&rgb, atX: 0, y: 0)
        driver.tabRegionPNG = pixel.representation(using: .png, properties: [:])
        model.pageTools.darkTabIDs.insert(id)
        view.refresh()
        #expect(driver.capturedTabRegions.last?.0 == id)
        #expect(view.pageBackground.fillColor == NSColor(srgbRed: 41 / 255, green: 40 / 255, blue: 49 / 255, alpha: 1))
        model.pageTools.darkTabIDs.remove(id)
        driver.javaScriptAnswer = { _ in String(0x10D1120) }
        view.refresh()
        #expect(view.pageBackground.fillColor == navy)
    }

    @Test func pageToolbarTouchesThePageEvenWithBookmarks() {
        var layout = BrowserWindowChromeLayout(
            windowSize: CGSize(width: 2560, height: 1410),
            sidebarWidth: 228,
            isSidebarVisible: true,
            isHoverSidebarPresented: false,
            isOverlayChromeVisible: false,
            isFullscreen: false,
            showsSiteToolbar: true,
            showsBookmarksBar: false,
            extensionSidePanelWidth: nil,
            pageToolbar: true,
        )
        #expect(layout.toolbarFrame == CGRect(x: 228, y: 10, width: 2322, height: 32))
        #expect(layout.contentFrame.minY == layout.toolbarFrame.maxY)
        layout.pageToolbar = false
        #expect(layout.contentFrame.minY - layout.toolbarFrame.maxY == BrowserChromeLayout.bookmarksBarContentGap)
        let bookmarks = BrowserWindowChromeLayout(
            windowSize: layout.windowSize,
            sidebarWidth: 228,
            isSidebarVisible: true,
            isHoverSidebarPresented: false,
            isOverlayChromeVisible: false,
            isFullscreen: false,
            showsSiteToolbar: true,
            showsBookmarksBar: true,
            extensionSidePanelWidth: 260,
            pageToolbar: true,
        )
        #expect(bookmarks.bookmarksFrame.maxY < bookmarks.toolbarFrame.minY)
        #expect(bookmarks.toolbarFrame.maxY == bookmarks.contentFrame.minY)
        #expect(bookmarks.toolbarFrame.width == bookmarks.contentFrame.width)
    }

    @Test func splitMenuPicksTheDirectionBeforeOpeningSearch() {
        for (index, title, insertion, orientation) in [
            (0, BrowserStrings.splitAddRight, CoreSplitInsertion.after, BrowserTabSplitOrientation.horizontal),
            (1, BrowserStrings.splitAddLeft, .before, .horizontal),
            (3, BrowserStrings.splitAddTop, .before, .vertical),
            (4, BrowserStrings.splitAddBottom, .after, .vertical),
        ] {
            let model = makeModel()
            let menu = BrowserSiteControlsNSView.splitMenu(for: model)
            #expect(menu.items.count == 5)
            #expect(menu.items[2].isSeparatorItem)
            #expect(menu.items[index].title == title)
            #expect(menu.items[index].image != nil)
            menu.performActionForItem(at: index)
            #expect(model.pendingSplitInsertion == insertion)
            #expect(model.pendingSplitOrientation == orientation)
        }
    }

    @Test func theToolbarFollowsItsConfiguration() throws {
        let model = makeModel()
        let preferences = model.userPreferencesStore
        let view = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        view.frame = NSRect(x: 0, y: 0, width: 900, height: BrowserChromeLayout.siteToolbarHeight)
        preferences.toolbarConfiguration = .init(items: [.siteControls, .address, .command(.toggleBookmark), .back])
        view.refresh()
        view.layoutSubtreeIfNeeded()
        #expect(view.siteButton.frame.maxX < view.urlButton.frame.minX, "Order comes from the configuration")
        #expect(!view.urlButton.isHidden)
        #expect(
            view.urlButton.frame.width > BrowserChromeLayout.siteToolbarURLButtonMaximumWidth,
            "With no space, the address fills the bar",
        )
        let star = try #require(view.subviews
            .first { $0.accessibilityIdentifier() == "browser.toolbar.command.toggleBookmark" })
        #expect(view.urlButton.frame.maxX < star.frame.minX)
        preferences.toolbarConfiguration = .init(items: [.back])
        view.refresh()
        #expect(view.urlButton.isHidden)
        #expect(!view.subviews.contains { $0.accessibilityIdentifier() == "browser.toolbar.command.toggleBookmark" })
    }

    @Test func toolbarKeepsURLWithinChromeAndHonorsFullURLPreference() throws {
        let model = makeModel()
        let view = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        view.frame = NSRect(x: 0, y: 0, width: 700, height: BrowserChromeLayout.siteToolbarHeight)
        view.layoutSubtreeIfNeeded()
        #expect(view.urlButton.frame.width <= BrowserChromeLayout.siteToolbarURLButtonMaximumWidth)
        #expect(view.bounds.contains(view.urlButton.frame))
        #expect(view.copyButton.frame.maxX < view.urlButton.frame.minX)
        #expect(view.urlButton.frame.maxX < view.siteButton.frame.minX)
        model.userPreferencesStore.siteToolbarShowsFullURL = true
        view.refresh()
        #expect(try view.urlButton.accessibilityLabel() == BrowserURLDisplayFormatter
            .fullDisplayString(for: #require(model.currentTab?.urlString)))
        model.userPreferencesStore.siteToolbarShowsFullURL = false
        view.refresh()
        #expect(try view.urlButton.accessibilityLabel() == BrowserURLDisplayFormatter
            .displayString(for: #require(model.currentTab?.urlString)))
    }

    @Test func toolbarContextMenuChangesOnlyRequestedPreferences() throws {
        let model = makeModel()
        let view = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        let wasToolbar = model.userPreferencesStore.siteURLToolbarEnabled
        let wasBookmarks = model.userPreferencesStore.bookmarksBarVisible
        let menu = view.urlMenu()
        let title = wasToolbar ? BrowserStrings.siteShowInSidebarAction : BrowserStrings.siteShowAsToolbarAction
        let index = try #require(menu.items.firstIndex { $0.title == title })
        menu.performActionForItem(at: index)
        #expect(model.userPreferencesStore.siteURLToolbarEnabled != wasToolbar)
        #expect(model.userPreferencesStore.bookmarksBarVisible == wasBookmarks)
    }

    @Test func pinnedExtensionButtonsFollowPinnedOrderAndExcludeDisabledExtensions() {
        let a = browserExtension("a")
        let b = browserExtension("b")
        let disabled = browserExtension("disabled", enabled: false)
        let model = makeModel(extensions: [a, b, disabled])
        model.setExtension(id: b.id, isPinned: true)
        model.setExtension(id: disabled.id, isPinned: true)
        model.setExtension(id: a.id, isPinned: true)
        let view = BrowserSiteControlsNSView(model: model, mode: .toolbar)
        view.frame = NSRect(x: 0, y: 0, width: 900, height: 28)
        view.layoutSubtreeIfNeeded()
        let buttons = view.subviews
            .compactMap { $0 as? BrowserNativeExtensionButton }
            .sorted { $0.frame.minX < $1.frame.minX }
        #expect(buttons.map { $0.accessibilityIdentifier() } == [
            "browser.extensions.pinned.b",
            "browser.extensions.pinned.a",
        ])
    }

    @Test func extensionMenuPreservesPinActionAndDisabledInspector() throws {
        let model = makeModel(extensions: [browserExtension("a")])
        let presenter = BrowserNativeExtensionPopoverPresenter(model: model)
        let menu = presenter.menu(for: browserExtension("a"))
        let pin = try #require(menu.items.firstIndex { $0.title == BrowserStrings.extensionsPinAction })
        menu.performActionForItem(at: pin)
        #expect(model.isExtensionPinned(id: "a"))
        let inspector = try #require(menu.items.first { $0.title == BrowserStrings.extensionsInspectPopup })
        #expect(!inspector.isEnabled)
    }

    @Test func extensionPopupClosesEngineOnceAcrossBothCloseAndDisappear() {
        var closes = 0
        let host = NSView()
        let popup = BrowserExtensionActionPopup(
            id: "popup",
            extensionID: "extension",
            title: "Extension",
            hostView: host,
        ) { closes += 1 }
        let controller = BrowserExtensionActionPopupViewController(popup: popup)
        _ = controller.view
        #expect(host.superview === controller.view)
        #expect(controller.preferredContentSize == NSSize(
            width: BrowserChromeLayout.extensionActionPopupWidth,
            height: BrowserChromeLayout.extensionActionPopupHeight,
        ))
        controller.close()
        controller.viewDidDisappear()
        controller.close()
        #expect(closes == 1)
    }

    @Test func sidebarURLActionsAreHiddenUntilHoverAndDisabledWhileResizing() throws {
        let view = BrowserSiteControlsNSView(model: makeModel(), mode: .sidebar)
        view.frame = NSRect(x: 0, y: 0, width: 240, height: 36)
        view.layoutSubtreeIfNeeded()
        #expect(view.copyButton.isHidden)
        let event = try #require(NSEvent.mouseEvent(
            with: .mouseMoved,
            location: .zero,
            modifierFlags: [],
            timestamp: 1,
            windowNumber: 0,
            context: nil,
            eventNumber: 1,
            clickCount: 0,
            pressure: 0,
        ))
        view.mouseEntered(with: event)
        view.layoutSubtreeIfNeeded()
        #expect(!view.copyButton.isHidden)
        #expect(view.urlButton.maskedTrailingWidth == 61, "The address makes room for the actions at once")
        view.isSidebarResizing = true
        #expect(view.copyButton.isHidden)
        #expect(!view.copyButton.isEnabled)
        #expect(view.urlButton.maskedTrailingWidth == BrowserChromeLayout.sidebarCurrentURLRestingTrailingWidth)
    }

    // MARK: Private

    private func browserExtension(_ id: String, enabled: Bool = true) -> BrowserExtension {
        .init(id: id, name: id.uppercased(), version: "1.0", isEnabled: enabled, iconData: nil, sidePanelURLString: nil)
    }

    private func makeModel(
        extensions: [BrowserExtension] = [],
        driver: FakeBrowserTabDriver = FakeBrowserTabDriver(),
    ) -> BrowserChromeModel {
        let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("OpenArcNativeSiteTests"))!
        let model = BrowserChromeModel(
            tabDriver: driver,
            sessionSnapshotStore: InMemorySessionSnapshotStore(
                loadedSnapshot: .init(tabURLStrings: ["https://example.com/path?query=value"]),
            ),
            sessionPreferencesStore: InMemorySessionPreferencesStore(),
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
            shortcutStore: BrowserShortcutStore(userDefaults: defaults),
            extensionManager: FakeBrowserExtensionManager(extensions: extensions),
            windowTitleHandler: { _ in },
            allTabsClosedHandler: {},
        )
        model.handleContextReady()
        driver.flushPendingCreateEvents()
        model.refreshBrowserExtensions()
        return model
    }
}

@Test func navigationListRunsFromTheNearestPageOutward() {
    let pages = ["a", "b", "c", "d"].map { BrowserNavigationEntry(urlString: "https://\($0).example/", title: $0) }
    let back = BrowserNavigationEntry.list(pages, currentIndex: 2, goingBack: true)
    #expect(back.map(\.title) == ["b", "a"])
    #expect(back.map(\.offset) == [-1, -2])
    let forward = BrowserNavigationEntry.list(pages, currentIndex: 2, goingBack: false)
    #expect(forward.map(\.title) == ["d"])
    #expect(forward.map(\.offset) == [1])
    #expect(BrowserNavigationEntry.list([], currentIndex: 0, goingBack: true).isEmpty)
    #expect(BrowserNavigationEntry.list([], currentIndex: 0, goingBack: false).isEmpty)
    #expect(pages[0].faviconURL?.absoluteString == "https://a.example/favicon.ico")
}
