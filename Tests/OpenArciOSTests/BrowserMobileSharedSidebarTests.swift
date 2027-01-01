// BrowserMobileSharedSidebarTests.swift

import Foundation
import Testing
import UIKit

extension BrowserMobileUITests {
    @Test func sharedSidebarRendersMixedFoldersAndPersistsDisclosure() async throws {
        let f = try SharedSidebarFixture()
        defer { f.cleanup() }
        await f.workspace.restore()
        f.loadSidebar()

        #expect(f.sidebar.numberOfSections(in: f.table) == 3)
        #expect(f.rowIDs(section: 0) == ["browser.tab.favorite"])
        #expect(f.rowIDs(section: 1) == [
            "browser.folder.folder", "browser.tab.child", "browser.folder.nested",
            "browser.tab.nested-child", "browser.tab.loose", "browser.folder.empty",
        ])
        #expect(f.rowIDs(section: 2) == ["browser.tab.today"])
        // Rows in a folder step in 20 points per level.
        #expect(f.cells(section: 1).map(f.leadingMargin) == [28, 48, 48, 68, 28, 28])

        f.sidebar.tableView(f.table, didSelectRowAt: .init(row: 0, section: 1))
        #expect(f.rowIDs(section: 1) == ["browser.folder.folder", "browser.tab.loose", "browser.folder.empty"])
        #expect(f.document.snapshot.pinnedTabFolders?.first { $0.id == "folder" }?.isExpanded == false)
        #expect(try f.store.loadSnapshotStrict()?.pinnedTabFolders?.first { $0.id == "folder" }?.isExpanded == false)
        f.sidebar.tableView(f.table, didSelectRowAt: .init(row: 0, section: 1))
        #expect(f.rowIDs(section: 1).count == 6)

        // A Space tab opens as a mobile tab, and its row shows it is open.
        f.sidebar.tableView(f.table, didSelectRowAt: .init(row: 3, section: 1))
        #expect(f.workspace.selectedTab?.urlString == "https://example.com/nested")
        #expect(f.document.mobileTab(id: f.workspace.selectedTabID ?? "") != nil)
        #expect(f.engine.selectedID == f.workspace.selectedTab?.runtimeID)
        #expect(f.cells(section: 1)[3].accessibilityTraits.contains(.selected))
        #expect(await f.workspace.shutdown())
    }

    @Test func spacePickerKeepsFavoritesAndUsesLatestSpaceIdentity() async throws {
        let f = try SharedSidebarFixture()
        defer { f.cleanup() }
        await f.workspace.restore()
        f.loadSidebar()
        let picker = try #require(f.sidebar
            .navigationItem
            .leftBarButtonItems?
            .compactMap {
                $0.customView as? UIButton
            }
            .first { $0.accessibilityIdentifier == "browser.spaces" })
        let menu = try #require(picker.menu)
        let target = try #require(menu.children.compactMap { $0 as? UIAction }.first { $0.title == "Second" })
        #expect(menu.children.compactMap { $0 as? UIAction }.first { $0.title == "First" }?.state == .on)
        #expect(menu.children.compactMap { $0 as? UIMenu }.flatMap(\.children).contains { $0.title == "New Space" })

        // Keep the action captured before another scene renames this Space.
        #expect(f.document.renameSpace(id: "second", title: "Renamed Space"))
        performSidebarAction(target)
        #expect(f.workspace.selectedSpaceID == "second")
        #expect(picker.configuration?.attributedTitle.map { String($0.characters) } == "Renamed Space")
        #expect(f.rowIDs(section: 0) == ["browser.tab.favorite"])
        #expect(f.rowIDs(section: 1).isEmpty)
        #expect(f.rowIDs(section: 2) == ["browser.tab.other"])
        #expect(f.workspace.spaceTabs.count == 6)
        #expect(try f.store.loadSnapshotStrict()?.tabs.count == 6)
        #expect(await f.workspace.shutdown())
    }

    @Test func bottomBarListsSpacesAndSwitchesBetweenThem() async throws {
        let f = try SharedSidebarFixture()
        defer { f.cleanup() }
        await f.workspace.restore()
        f.loadSidebar()
        let bar = f.sidebar.spaceBar
        bar.frame = CGRect(x: 0, y: 0, width: 380, height: BrowserMobileSpaceBar.horizontalHeight)
        bar.layoutIfNeeded()
        let first = try #require(bar.buttons.first { $0.accessibilityIdentifier == "browser.space.first" })
        let second = try #require(bar.buttons.first { $0.accessibilityIdentifier == "browser.space.second" })
        #expect(first.accessibilityTraits.contains(.selected))
        #expect(!second.accessibilityTraits.contains(.selected))
        #expect(bar.more.isHidden)
        second.sendActions(for: .primaryActionTriggered)
        #expect(f.workspace.selectedSpaceID == "second")
        bar.layoutIfNeeded()
        let selected = bar.buttons.filter { $0.accessibilityTraits.contains(.selected) }
        #expect(selected.map(\.accessibilityIdentifier) == ["browser.space.second"])
        first.sendActions(for: .primaryActionTriggered)
        #expect(f.workspace.selectedSpaceID == "first")
        #expect(await f.workspace.shutdown())
    }

    @Test func settingsShowsPopupChoicesAndCurrentLanguage() async throws {
        let f = try SharedSidebarFixture()
        defer { f.cleanup() }
        await f.workspace.restore()
        let settings = BrowserMobilePhoneSettingsViewController(workspace: f.workspace)
        settings.defaults = f.preferences
        BrowserMobileTabLayout.grid.save(in: f.preferences)
        BrowserMobileAppLinksSetting.set(false, defaults: f.preferences)
        settings.loadViewIfNeeded()
        let table = try #require(settings.tableView)
        let rows = (0..<table.numberOfSections).flatMap { section in
            (0..<table.numberOfRows(inSection: section)).map {
                settings.tableView(table, cellForRowAt: IndexPath(row: $0, section: section))
            }
        }
        func row(_ id: String) throws -> UITableViewCell {
            try #require(rows.first { $0.accessibilityIdentifier == "browser.settings." + id })
        }
        for id in ["tabLayout", "appLinks"] {
            let button = try #require(row(id).accessoryView?.subviews.first as? UIButton)
            #expect(button.showsMenuAsPrimaryAction && button.changesSelectionAsPrimaryAction)
            let actions = try #require(button.menu?.children.compactMap { $0 as? UIAction })
            #expect(actions.count == 2)
            #expect(actions.filter { $0.state == .on }.count == 1)
            try performSidebarAction(#require(actions.first { $0.state == .off }))
        }
        #expect(BrowserMobileTabLayout.current(f.preferences) == .cards)
        #expect(BrowserMobileAppLinksSetting.opensInApps(f.preferences))
        let language = try #require(row("app-language").contentConfiguration as? UIListContentConfiguration)
        #expect(language.secondaryText == BrowserAppLanguage.name(BrowserAppLanguage.selected(f.preferences)))
        #expect(await f.workspace.shutdown())
    }

    @Test func oneFingerPagesBetweenSpaces() async throws {
        let f = try SharedSidebarFixture()
        defer { f.cleanup() }
        await f.workspace.restore()
        f.loadSidebar()
        let pans = (f.sidebar.tableView.gestureRecognizers ?? []).compactMap { $0 as? UIPanGestureRecognizer }
        let spacePan = try #require(pans.first { $0.delegate === f.sidebar })
        #expect(spacePan.minimumNumberOfTouches == 1)
        #expect(await f.workspace.shutdown())
    }

    @Test func sheetHasNoSelectButtonAndStartsRowsUnderTheName() async throws {
        let f = try SharedSidebarFixture()
        defer { f.cleanup() }
        await f.workspace.restore()
        let sheet = BrowserMobileTabsViewController(workspace: f.workspace)
        let close = UIBarButtonItem(systemItem: .close)
        sheet.navigationItem.rightBarButtonItem = close
        sheet.loadViewIfNeeded()
        sheet.render()
        #expect(sheet.navigationItem.rightBarButtonItems == [close], "Rows close from their own menu")
        #expect((sheet.tableView.tableHeaderView?.bounds.height ?? 1) < 1)
        #expect(sheet.tableView.estimatedSectionHeaderHeight == 0)
        #expect(await f.workspace.shutdown())
    }

    /// The pages have brought the new name already when the button takes over, so it must not fade to it once more.
    @Test func theNameOfAnotherSpaceStandsAtOnce() async throws {
        let f = try SharedSidebarFixture()
        defer { f.cleanup() }
        await f.workspace.restore()
        let window = UIWindow(frame: CGRect(x: 0, y: 0, width: 390, height: 844))
        window.rootViewController = UINavigationController(rootViewController: f.sidebar)
        window.isHidden = false
        defer { window.isHidden = true }
        f.workspace.selectSpace(id: "first")
        f.sidebar.render()
        window.layoutIfNeeded()
        let button = try #require(f.sidebar.navigationItem.leftBarButtonItems?.first?.customView as? UIButton)
        #expect(button.titleLabel?.text == "First")
        try await Task.sleep(for: .milliseconds(50))

        f.workspace.selectSpace(id: "second")
        f.sidebar.render()
        #expect(button.titleLabel?.text == "Second")
        func fades(_ layer: CALayer) -> Bool {
            layer.animationKeys()?.isEmpty == false || (layer.sublayers ?? []).contains(where: fades)
        }
        #expect(!fades(button.layer))
        #expect(await f.workspace.shutdown())
    }

    @Test func contextActionsPinFavoriteAndMoveTheSameStableTab() async throws {
        let f = try SharedSidebarFixture()
        defer { f.cleanup() }
        await f.workspace.restore()
        f.loadSidebar()
        let pin = try sidebarAction(in: #require(f.sidebar.tabMenu(id: "today")), path: ["Pin"])
        performSidebarAction(pin)
        #expect(f.document.snapshot.tabs.first { $0.id == "today" }?.placement == .spacePinned)
        #expect(f.document.snapshot.tabs.first { $0.id == "today" }?.pinnedURLString == "https://example.com/today")

        let favorite = try sidebarAction(in: #require(f.sidebar.tabMenu(id: "today")), path: ["Add to Favorites"])
        performSidebarAction(favorite)
        #expect(f.document.snapshot.tabs.first { $0.id == "today" }?.placement == .app)
        #expect(f.rowIDs(section: 0).contains("browser.tab.today"))

        let move = try sidebarAction(in: #require(f.sidebar.tabMenu(id: "today")), path: ["Move To", "Second", "Today"])
        performSidebarAction(move)
        #expect(f.document.snapshot.tabs.first { $0.id == "today" }?.placement == .temporary)
        #expect(f.document.snapshot.tabs.first { $0.id == "today" }?.spaceID == "second")
        #expect(!f.rowIDs(section: 0).contains("browser.tab.today"))
        #expect(!f.rowIDs(section: 2).contains("browser.tab.today"))
        #expect(f.engine.closedIDs.isEmpty)
        #expect(try f.store.loadSnapshotStrict() == f.document.snapshot)
        #expect(await f.workspace.shutdown())
    }

    @Test func pinnedRemoveAndFolderMoveMenusPreserveIdentityAcrossTreeChanges() async throws {
        let f = try SharedSidebarFixture()
        defer { f.cleanup() }
        await f.workspace.restore()
        f.loadSidebar()
        // The row's menu, taken before another scene changes the tree, still
        // removes the same tab.
        let remove = try sidebarAction(in: #require(f.sidebar.tabMenu(id: "loose")), path: ["Remove"])
        #expect(f.document.removeTab(id: "child"))
        performSidebarAction(remove)
        #expect(!f.document.snapshot.tabs.contains { $0.id == "loose" })
        #expect(f.document.snapshot.tabs.contains { $0.id == "nested-child" })
        #expect(f.document.snapshot.tabs.contains { $0.id == "favorite" })

        let menu = try #require(f.sidebar.folderMenu(id: "folder"))
        let destinations = try #require(menu.children.compactMap { $0 as? UIMenu }.first { $0.title == "Move To" })
        let source = try #require(destinations.children.compactMap { $0 as? UIMenu }.first { $0.title == "First" })
        #expect(!source.children.contains { $0.title == "Folder" || $0.title == "Folder / Nested" })
        let move = try sidebarAction(in: menu, path: ["Move To", "Second", "Pinned"])
        performSidebarAction(move)
        #expect(f.document.snapshot.pinnedTabFolders?.first { $0.id == "folder" }?.spaceID == "second")
        #expect(f.document.snapshot.pinnedTabFolders?.first { $0.id == "nested" }?.spaceID == "second")
        #expect(f.document.snapshot.tabs.first { $0.id == "nested-child" }?.spaceID == "second")
        #expect(f.rowIDs(section: 1) == ["browser.folder.empty"])
        #expect(try f.store.loadSnapshotStrict() == f.document.snapshot)
        #expect(await f.workspace.shutdown())
    }
}

@Test func aJumpOverSpacesShowsOnlyTheNamesAtItsEnds() {
    let jump = BrowserMobileTitleHandover(leaving: "one", coming: "four", lead: 0, start: 0, target: 3)
    #expect(jump.distance(of: "one", at: 0) == 0)
    #expect(jump.distance(of: "four", at: 0) == 1)
    // Half way one name is gone and the other has not begun to show.
    #expect(jump.distance(of: "one", at: 1.5) == -0.5)
    #expect(jump.distance(of: "four", at: 1.5) == 0.5)
    #expect(jump.distance(of: "four", at: 3) == 0)
    #expect(jump.distance(of: "two", at: 1) == nil)

    let back = BrowserMobileTitleHandover(leaving: "three", coming: "one", lead: 0, start: 2, target: 0)
    #expect(back.distance(of: "three", at: 1) == 0.5)
    #expect(back.distance(of: "one", at: 1) == -0.5)

    // A page let go half way takes its name back from where it is.
    let returned = BrowserMobileTitleHandover(leaving: "one", coming: "one", lead: -0.25, start: 0.25, target: 0)
    #expect(returned.distance(of: "one", at: 0.25) == -0.25)
    #expect(returned.distance(of: "one", at: 0) == 0)
}

@MainActor private func performSidebarAction(_ action: UIAction) {
    // Exercise the UIKit action handler without presenting a context menu or
    // relying on private APIs. The action is the one returned by the sidebar.
    let control = UIButton(type: .system)
    control.addAction(action, for: .touchUpInside)
    control.sendActions(for: .touchUpInside)
}

@MainActor private func sidebarAction(in menu: UIMenu, path: [String]) throws -> UIAction {
    let first = try #require(path.first)
    let child = try #require(menu.children.first { $0.title == first })
    if path.count == 1 {
        return try #require(child as? UIAction)
    }
    return try sidebarAction(in: #require(child as? UIMenu), path: Array(path.dropFirst()))
}

// MARK: - SharedSidebarFixture

@MainActor private final class SharedSidebarFixture {
    // MARK: Internal

    let store: BrowserSQLiteSessionStore
    let document: BrowserMobileProfileDocument
    let workspace: BrowserMobileWorkspace
    let engine = SharedSidebarEngine()
    let directory: URL
    let preferences: UserDefaults
    let preferencesName: String

    /// The Spaces picker, where Space tabs, folders and Spaces are edited.
    lazy var sidebar = BrowserMobileTabsViewController(workspace: workspace)

    var table: UITableView { sidebar.tableView }

    init() throws {
        self.directory = FileManager.default.temporaryDirectory.appendingPathComponent(
            UUID().uuidString,
            isDirectory: true,
        )
        try FileManager.default.createDirectory(at: directory, withIntermediateDirectories: true)
        self.store = try BrowserSQLiteSessionStore(databaseURL: directory.appendingPathComponent("session.sqlite"))
        let snapshot = BrowserTabSessionSnapshot(
            spaces: [
                .init(id: "first", title: "First", systemImageName: "globe"),
                .init(id: "second", title: "Second", systemImageName: "moon"),
            ],
            pinnedTabFolders: [
                .init(id: "folder", spaceID: "first", title: "Folder", pinnedSiblingRank: 0),
                .init(id: "nested", spaceID: "first", parentFolderID: "folder", title: "Nested", pinnedSiblingRank: 1),
                .init(id: "empty", spaceID: "first", title: "Empty", pinnedSiblingRank: 2),
            ],
            tabs: [
                .init(id: "favorite", urlString: "https://example.com/favorite", placement: .app, spaceID: "first"),
                .init(
                    id: "child",
                    urlString: "https://example.com/child",
                    placement: .spacePinned,
                    spaceID: "first",
                    pinnedFolderID: "folder",
                    pinnedSiblingRank: 0,
                ),
                .init(
                    id: "nested-child",
                    urlString: "https://example.com/nested",
                    placement: .spacePinned,
                    spaceID: "first",
                    pinnedFolderID: "nested",
                    pinnedSiblingRank: 0,
                ),
                .init(
                    id: "loose",
                    urlString: "https://example.com/loose",
                    placement: .spacePinned,
                    spaceID: "first",
                    pinnedSiblingRank: 1,
                ),
                .init(id: "today", urlString: "https://example.com/today", spaceID: "first"),
                .init(id: "other", urlString: "https://example.com/other", spaceID: "second"),
            ],
        )
        try store.writeSessionBatch([.init(snapshot: snapshot, origin: .local(syncMove: nil))])
        let document = try BrowserMobileProfileDocument(store: store, initialSnapshot: snapshot)
        self.document = document
        self.preferencesName = "SharedSidebarTests." + UUID().uuidString
        self.preferences = try #require(UserDefaults(suiteName: preferencesName))
        self.workspace = BrowserMobileWorkspace(
            engine: engine, sceneID: "sidebar", profileLoader: { document }, preferences: preferences,
        )
    }

    func loadSidebar() {
        workspace.onChange = { [weak sidebar] in sidebar?.render() }
        sidebar.loadViewIfNeeded()
        sidebar.render()
    }

    func cells(section: Int) -> [UITableViewCell] {
        (0..<sidebar.tableView(table, numberOfRowsInSection: section)).map {
            sidebar.tableView(table, cellForRowAt: .init(row: $0, section: section))
        }
    }

    func rowIDs(section: Int) -> [String] { cells(section: section).compactMap(\.accessibilityIdentifier) }

    func leadingMargin(_ cell: UITableViewCell) -> CGFloat {
        (cell.contentConfiguration as? UIListContentConfiguration)?.directionalLayoutMargins.leading ?? -1
    }

    func cleanup() {
        engine.shutdown()
        preferences.removePersistentDomain(forName: preferencesName)
        try? FileManager.default.removeItem(at: directory)
    }
}

// MARK: - SharedSidebarEngine

@MainActor private final class SharedSidebarEngine: BrowserMobileEngine {
    let hostView = UIView()
    var onEvent: ((BrowserMobileEngineEvent) -> Void)?
    var onPopupCreated: ((String, URL?) -> Void)?
    var selectedID: String?
    var closedIDs = [String]()

    func createTab(id _: String, url _: URL) {}
    func selectTab(id: String?) { selectedID = id }
    func navigate(id _: String, url _: URL) {}
    func goBack(id _: String) {}
    func goForward(id _: String) {}
    func reload(id _: String) {}
    func stop(id _: String) {}
    func closeTab(id: String) { closedIDs.append(id) }
    func setJavaScriptDialogPresentationActive(_: Bool) {}
    func resolveJavaScriptDialog(id _: UUID, response _: BrowserMobileJavaScriptDialogResponse) {}
    func shutdown() { onEvent = nil
        onPopupCreated = nil
    }
}

@MainActor @Test func mobileSpaceBarFitsSpacesBeforeOfferingMore() throws {
    let spaces = (0..<10).map { BrowserSpaceSessionSnapshot(
        id: String($0),
        title: "Space \($0)",
        systemImageName: "globe",
    ) }
    let bar = BrowserMobileSpaceBar(frame: CGRect(x: 0, y: 0, width: 80, height: 422))
    var choice: String?
    bar.onSelect = { choice = $0 }
    bar.update(spaces, selectedID: "8")
    bar.layoutIfNeeded()
    if #available(iOS 26, *) {
        for button in [bar.buttons[0] as UIView, bar.more] {
            let ancestors = sequence(first: button, next: { $0.superview })
            let glass = ancestors.compactMap { ($0 as? UIVisualEffectView)?.effect as? UIGlassEffect }.first
            #expect(try #require(glass).isInteractive)
        }
    }
    #expect(bar.buttons.count == 7)
    #expect(!bar.more.isHidden)
    let menu = try #require(bar.more.menu).children.compactMap { $0 as? UIAction }
    #expect(menu.map(\.title) == ["Space 7", "Space 8", "Space 9"])
    #expect(menu[1].state == .on)
    performSidebarAction(menu[2])
    #expect(choice == "9")
    bar.frame.size = CGSize(width: 552, height: BrowserMobileSpaceBar.horizontalHeight)
    bar.layoutIfNeeded()
    #expect(bar.buttons.count == 10)
    #expect(bar.buttons[8].accessibilityTraits.contains(.selected))
    #expect(bar.more.isHidden)
}

@available(iOS 26, *)
@MainActor @Test(arguments: [CGSize(width: 404, height: 62), CGSize(width: 80, height: 422)])
func moreStaysSeparateFromTheSpaceStrip(size: CGSize) throws {
    let bar = BrowserMobileSpaceBar(frame: CGRect(origin: .zero, size: size))
    let spaces = (0..<10).map { BrowserSpaceSessionSnapshot(
        id: String($0), title: "Space \($0)", systemImageName: "globe",
    ) }
    bar.update(spaces, selectedID: "0")
    bar.layoutIfNeeded()
    #expect(!bar.more.isHidden)
    let ancestors = sequence(first: bar.more as UIView, next: { $0.superview })
    let effects = ancestors.compactMap { ($0 as? UIVisualEffectView)?.effect as? UIGlassContainerEffect }
    let container = try #require(effects.first)
    #expect(container.spacing == 0)
}

@MainActor @Test func horizontalSpacesShowTitlesAcrossSizes() {
    let spaces = (0..<5).map { BrowserSpaceSessionSnapshot(
        id: String($0),
        title: "Space \($0)",
        systemImageName: "globe",
    ) }
    let bar = BrowserMobileSpaceBar()
    bar.update(spaces, selectedID: "2")
    for width: CGFloat in [400, 1000, 1344] {
        bar.frame = CGRect(x: 0, y: 0, width: width, height: 62)
        bar.layoutIfNeeded()
        #expect(bar.buttons.count == spaces.count)
        for (button, space) in zip(bar.buttons, spaces) {
            #expect(button.caption.text == space.title)
            #expect(button.caption.alpha == 1)
            #expect(button.bounds.contains(button.caption.frame))
            #expect(button.bounds.height == 62)
        }
    }
    bar.frame.size = CGSize(width: 80, height: 422)
    bar.layoutIfNeeded()
    #expect(bar.buttons.allSatisfy { $0.caption.alpha == 0 })
}

/// Without Liquid Glass the lifted mark is a plate that leaves the bar on all sides, clipped by nothing.
@MainActor @Test func plainSpaceMarkLeavesTheBar() throws {
    let defaults = UserDefaults.standard
    let before = defaults.object(forKey: BrowserMobileGlass.key)
    defaults.set(false, forKey: BrowserMobileGlass.key)
    defer { defaults.set(before, forKey: BrowserMobileGlass.key) }
    let bar = BrowserMobileSpaceBar(frame: CGRect(x: 0, y: 0, width: 400, height: 62))
    bar.update((0..<4).map { BrowserSpaceSessionSnapshot(
        id: String($0), title: "Page \($0)", systemImageName: "globe",
    ) }, selectedID: "3")
    bar.layoutIfNeeded()
    #expect(!bar.usesSystemLens)
    let first = try #require(bar.buttons.first)
    bar.trackTouch(.began, at: first.convert(CGPoint(x: first.bounds.midX, y: first.bounds.midY), to: bar))
    bar.layoutIfNeeded()
    #expect(bar.plainMark.convert(bar.plainMark.bounds, to: bar).minY < 0)
    #expect(first.tintColor == .systemBlue)
    var parent = bar.plainMark.superview
    while let view = parent, view !== bar {
        #expect(!view.clipsToBounds)
        parent = view.superview
    }
    bar.trackTouch(.cancelled, at: .zero)
}

@MainActor @Test func mobileSpaceLensTracksAndCancels() {
    let bar = BrowserMobileSpaceBar(frame: CGRect(x: 0, y: 0, width: 80, height: 422))
    let spaces = (0..<8)
        .map { BrowserSpaceSessionSnapshot(id: String($0), title: "Page \($0)", systemImageName: "globe") }
    bar.update(spaces, selectedID: "0")
    bar.layoutIfNeeded()
    var choice: String?
    bar.onSelect = { choice = $0 }
    if #available(iOS 27.2, *) { #expect(bar.usesSystemLens) }
    let first = CGPoint(x: 40, y: 41)
    let fourth = CGPoint(x: 40, y: 191)
    bar.trackTouch(.began, at: first)
    bar.trackTouch(.changed, at: fourth)
    #expect(choice == nil)
    bar.trackTouch(.cancelled, at: fourth)
    #expect(choice == nil)
    bar.trackTouch(.began, at: first)
    bar.trackTouch(.changed, at: fourth)
    bar.trackTouch(.ended, at: fourth)
    #expect(choice == "3")
}

@MainActor @Test func heldSpaceRailKeepsEveryButtonFixedWhileScrubbing() async throws {
    let bar = BrowserMobileSpaceBar(frame: CGRect(x: 0, y: 0, width: 80, height: 432))
    let spaces = (0..<10)
        .map { BrowserSpaceSessionSnapshot(id: String($0), title: "Page \($0)", systemImageName: "globe") }
    bar.update(spaces, selectedID: "3")
    bar.layoutIfNeeded()
    let middle = try #require(bar.buttons.first { $0.accessibilityTraits.contains(.selected) })
    let start = middle.convert(CGPoint(x: middle.bounds.midX, y: middle.bounds.midY), to: bar)
    bar.trackTouch(.began, at: start)
    bar.trackTouch(.changed, at: CGPoint(x: start.x, y: start.y + 5))
    defer { bar.trackTouch(.cancelled, at: start) }
    #expect(middle.bounds.width < 75)
    for _ in 0..<200 where middle.bounds.width != 75 {
        try await Task.browserSleep(for: .milliseconds(20))
    }
    #expect(middle.bounds.width == 75)
    let frames = bar.buttons.map { $0.convert($0.bounds, to: bar) }
    for dy: CGFloat in [-148, -35, 78, 150] {
        bar.trackTouch(.changed, at: CGPoint(x: start.x, y: start.y + dy))
        #expect(bar.buttons.map { $0.convert($0.bounds, to: bar) } == frames)
        #expect(middle.accessibilityTraits.contains(.selected))
    }
    #expect(bar.buttons[0].frame.minY >= 0)
    let strip = try #require(middle.superview)
    #expect(bar.buttons[6].frame.maxY <= strip.bounds.height)
}
