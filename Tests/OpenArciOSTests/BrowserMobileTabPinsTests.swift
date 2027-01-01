// BrowserMobileTabPinsTests.swift

import Foundation
import Testing
import UIKit

// MARK: - BrowserMobileTabPinsTests

@Suite(.serialized)
@MainActor struct BrowserMobileTabPinsTests {
    // MARK: Internal

    @Test func pinnedTabsComeFirstInTheOrderTheyWerePinned() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (workspace, ids) = try await open(f, count: 4)
        workspace.setTabPinned(true, id: ids[2])
        workspace.setTabPinned(true, id: ids[0])
        #expect(workspace.switcherTabs.map(\.id) == [ids[2], ids[0], ids[1], ids[3]])
        workspace.selectTab(id: ids[2])
        #expect(workspace.switcherTabs.map(\.id) == [ids[2], ids[0], ids[1], ids[3]], "selecting does not move it")
        workspace.setTabPinned(false, id: ids[0])
        #expect(workspace.switcherTabs.map(\.id) == [ids[2], ids[0], ids[1], ids[3]], "it goes back to its old place")
        #expect(!workspace.isTabPinned(id: ids[0]))
        workspace.duplicateTab(id: ids[2])
        let copy = try #require(workspace.selectedTabID)
        #expect(!ids.contains(copy) && !workspace.isTabPinned(id: copy))
        #expect(await workspace.shutdown())
    }

    @Test func aTabMovedByHandKeepsItsPlaceAndPinnedTabsStayFirst() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (workspace, ids) = try await open(f, count: 5)
        workspace.moveTab(id: ids[4], before: ids[1], isPinned: false)
        #expect(workspace.switcherTabs.map(\.id) == [ids[0], ids[4], ids[1], ids[2], ids[3]])
        workspace.moveTab(id: ids[0], before: nil, isPinned: false)
        workspace.moveTab(id: ids[1], before: ids[1], isPinned: false)
        workspace.moveTab(id: "gone", before: ids[1], isPinned: true)
        #expect(workspace.switcherTabs.map(\.id) == [ids[4], ids[1], ids[2], ids[3], ids[0]])
        workspace.setTabPinned(true, id: ids[3])
        workspace.moveTab(id: ids[1], before: ids[3], isPinned: true)
        workspace.moveTab(id: ids[2], before: nil, isPinned: true)
        #expect(workspace.switcherTabs.map(\.id) == [ids[1], ids[3], ids[2], ids[4], ids[0]])
        workspace.moveTab(id: ids[2], before: nil, isPinned: false)
        workspace.moveTab(id: ids[0], before: ids[4], isPinned: false)
        let order = [ids[1], ids[3], ids[0], ids[4], ids[2]]
        #expect(workspace.switcherTabs.map(\.id) == order)
        #expect(f.preferences.stringArray(forKey: BrowserMobileTabPins.key) == [ids[1], ids[3]])
        #expect(await workspace.shutdown())

        let relaunched = f.workspace("scene").workspace
        await relaunched.restore()
        #expect(relaunched.switcherTabs.map(\.id) == order)
        #expect(await relaunched.shutdown())
    }

    @Test func pinsAreSharedByWindowsSavedOnTheDeviceAndNeverSynced() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (first, ids) = try await open(f, count: 3)
        let second = f.workspace("second").workspace
        await second.restore()
        var changes = 0
        second.onChange = { changes += 1 }
        f.document.flushMobileTabSync()
        try f.acknowledgeQueue()
        first.setTabPinned(true, id: ids[2])
        #expect(changes > 0 && second.isTabPinned(id: ids[2]))
        #expect(second.switcherTabs.first?.id == ids[2])
        f.document.flushMobileTabSync()
        #expect(try f.queuedOperations().isEmpty, "the server hears nothing of a pin")
        first.setTabPinned(true, id: ids[1])
        first.closeTab(id: ids[2])
        #expect(!second.isTabPinned(id: ids[2]), "closing forgets the pin")

        f.preferences.set(["gone", ids[1]], forKey: BrowserMobileTabPins.key)
        let relaunched = try BrowserMobileProfileDocument(
            store: f.sqlite, initialSnapshot: f.sqlite.loadSnapshotStrict(), preferences: f.preferences,
        )
        #expect(relaunched.tabPins.ids == [ids[1]])
        #expect(await first.shutdown())
        #expect(await second.shutdown())
    }

    @Test func aPrivateTabsPinLivesInMemoryOnly() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (workspace, ids) = try await open(f, count: 2)
        workspace.submitInNewPrivateTab("https://private.example.com")
        let hidden = try #require(workspace.selectedTab)
        try #require(hidden.isPrivate)
        workspace.setTabPinned(true, id: hidden.id)
        workspace.setTabPinned(true, id: ids[0])
        #expect(workspace.switcherTabs.map(\.id) == [hidden.id, ids[0], ids[1]])
        #expect(f.preferences.stringArray(forKey: BrowserMobileTabPins.key) == [ids[0]])
        workspace.selectTab(id: ids[1])
        #expect(workspace.isTabPinned(id: hidden.id), "saving the other tabs keeps it")
        #expect(await workspace.shutdown())
        #expect(f.document.tabPins.ids == [ids[0]], "the window took its private tabs with it")
    }

    @Test func closingOthersAndAllKeepsPinnedTabs() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (workspace, ids) = try await open(f, count: 6)
        workspace.setTabPinned(true, id: ids[1])
        workspace.setTabPinned(true, id: ids[4])
        #expect(workspace.closableTabs(besides: ids[1]) == [ids[0], ids[2], ids[3], ids[5]])
        let others = try #require(workspace.closeOtherTabs(id: ids[2]))
        #expect(others.count == 3 && others.archived.map(\.id) == [ids[0], ids[3], ids[5]])
        #expect(workspace.switcherTabs.map(\.id) == [ids[1], ids[4], ids[2]])
        #expect(workspace.selectedTabID == ids[2])
        let all = try #require(workspace.closeAllTabs(from: ids[1]))
        #expect(all.count == 2)
        #expect(workspace.switcherTabs.map(\.id) == [ids[4]], "only the pinned tab it was asked from closes")
        #expect(workspace.selectedTabID == ids[4])
        #expect(await workspace.shutdown())
    }

    @Test func undoBringsClosedTabsBackInPlacePinnedAndSelected() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (workspace, ids) = try await open(f, count: 5)
        workspace.setTabPinned(true, id: ids[3])
        workspace.setTabPinned(true, id: ids[1])
        workspace.selectTabInPlace(id: ids[2])
        let before = workspace.switcherTabs.map(\.urlString)
        let closed = try #require(workspace.closeAllTabs(from: ids[3]))
        #expect(closed.count == 4)
        #expect(workspace.switcherTabs.map(\.id) == [ids[1]])
        let restored = workspace.restoreClosedTabs(closed)
        #expect(Set(restored.keys) == [ids[0], ids[2], ids[3], ids[4]])
        #expect(workspace.switcherTabs.map(\.urlString) == before)
        #expect(workspace.selectedTabID == restored[ids[2]])
        #expect(try workspace.isTabPinned(id: #require(restored[ids[3]])))
        #expect(workspace.switcherTabs.first?.id == restored[ids[3]], "pinned where it was")
        #expect(try !workspace.isTabPinned(id: #require(restored[ids[0]])))
        #expect(workspace.restoreClosedTabs(closed).isEmpty, "undone once")
        #expect(await workspace.shutdown())
    }

    @Test func undoAfterClosingEveryTabDropsTheBlankOneThatReplacedThem() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (workspace, ids) = try await open(f, count: 3)
        let before = workspace.switcherTabs.map(\.urlString)
        let closed = try #require(workspace.closeAllTabs(from: ids[0]))
        #expect(workspace.tabs.isEmpty)
        while workspace.tabs.isEmpty {
            try await Task.sleep(for: .milliseconds(5))
        }
        #expect(workspace.tabs.map(\.urlString) == ["about:blank"])
        #expect(workspace.restoreClosedTabs(closed).count == 3)
        #expect(workspace.switcherTabs.map(\.urlString) == before)
        #expect(await workspace.shutdown())
    }

    @Test func tabsOpenedBeforeUndoStayTheNewest() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (workspace, ids) = try await open(f, count: 3)
        let closed = try #require(workspace.closeTabs(ids: [ids[0]]))
        workspace.submitInNewTab("https://later.example.com/")
        workspace.restoreClosedTabs(closed)
        #expect(workspace.switcherTabs.map(\.urlString) == [
            "https://0.example.com/", "https://1.example.com/", "https://2.example.com/", "https://later.example.com/",
        ])
        #expect(workspace.selectedTabID == ids[2], "the tab that showed before the closing")
        #expect(await workspace.shutdown())
    }

    @Test func privateTabsCloseForGoodAndApartFromTheOthers() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (workspace, ids) = try await open(f, count: 2)
        workspace.submitInNewPrivateTab("https://one.example.com")
        let one = try #require(workspace.selectedTabID)
        workspace.submitInNewPrivateTab("https://two.example.com")
        #expect(workspace.closableTabs(besides: ids[0]) == [ids[1]])
        #expect(workspace.closeOtherTabs(id: one) == nil, "nothing to undo")
        #expect(workspace.switcherTabs.map(\.id) == ids + [one])
        #expect(workspace.closeAllTabs(from: ids[0]) != nil)
        #expect(workspace.switcherTabs.map(\.id) == [one])
        #expect(await workspace.shutdown())
    }

    /// Auto-Archive looks at the Spaces' Today tabs only: a mobile tab, pinned or not, stays.
    @Test func autoArchiveLeavesPinnedTabs() async throws {
        let f = try MobileTabsFixture(spaces: false)
        defer { f.cleanup() }
        let (workspace, ids) = try await open(f, count: 2)
        workspace.setTabPinned(true, id: ids[0])
        workspace.setSceneAttached(true)
        workspace.setActivityActive(true)
        #expect(workspace.setAutomaticTabArchival(lifetime: .twelveHours))
        f.document.performAutomaticTabArchivalCheck()
        #expect(workspace.switcherTabs.map(\.id) == ids)
        #expect(await workspace.shutdown())
    }

    // MARK: Private

    /// A window with `count` pages, the last one selected.
    private func open(_ f: MobileTabsFixture, count: Int) async throws -> (BrowserMobileWorkspace, [String]) {
        let workspace = f.workspace("scene").workspace
        await workspace.restore()
        workspace.submit("https://0.example.com/")
        for index in 1..<count {
            workspace.submitInNewTab("https://\(index).example.com/")
        }
        let ids = workspace.switcherTabs.map(\.id)
        try #require(ids.count == count && workspace.selectedTabID == ids.last)
        return (workspace, ids)
    }
}

// MARK: - Switcher, toast and offers

@MainActor @Test func pinnedCardShowsAndSaysItsPin() {
    let view = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    view.setGrid(true, animated: false)
    view.setEntries([
        .init(id: "pinned", title: "Page", urlString: "", isPinned: true), .init(id: "other", title: "", urlString: ""),
    ], focus: 0)
    #expect(view.card(for: "pinned")?.accessibilityValue == String(mobile: "Pinned"))
    #expect(view.card(for: "other")?.accessibilityValue == nil)
    #expect(view.cardFrame(for: "pinned")?.size == view.cardFrame(for: "other")?.size)
    view.setEntries([
        .init(id: "other", title: "", urlString: ""), .init(id: "pinned", title: "Page", urlString: ""),
    ], focus: 0, animated: true)
    #expect(view.card(for: "pinned")?.accessibilityValue == nil)
}

@MainActor @Test func theNearestPlacePinsAMovedTile() {
    func pinned(at place: Int, was: Bool, now: Bool) -> Bool {
        BrowserMobileTabSwitcherView.isPinned(at: place, pins: 2, wasPinned: was, isPinned: now)
    }
    #expect(pinned(at: 0, was: false, now: false) && pinned(at: 1, was: false, now: false))
    #expect(!pinned(at: 3, was: true, now: true))
    #expect(!pinned(at: 2, was: false, now: false), "an unpinned tab may stand right after them")
    #expect(pinned(at: 2, was: false, now: true), "it goes on to the last place among them")
    #expect(pinned(at: 2, was: true, now: false), "a pinned one is back where it was")
}

@MainActor @Test func aHeldTileShowsThePagesPictureInsteadOfWebKitsLayer() {
    let view = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    view.setEntries([.init(id: "a", title: "", urlString: "")], focus: 0)
    let page = UIView(), picture = UIImage()
    view.setLivePicture(page, for: "a")
    view.replaceLivePicture(for: "a")
    #expect(view.card(for: "a")?.livePicture === page, "without a picture the layer is better than nothing")
    view.pictureForTab = { $0 == "a" ? picture : nil }
    view.replaceLivePicture(for: "a")
    #expect(view.card(for: "a")?.livePicture == nil)
    #expect(view.card(for: "a")?.picture === picture)
}

@MainActor @Test func aScreenReaderMovesATileAmongItsKind() throws {
    let view = BrowserMobileTabSwitcherView(frame: CGRect(x: 0, y: 0, width: 402, height: 874))
    view.setEntries([
        .init(id: "pinned", title: "", urlString: "", isPinned: true), .init(id: "a", title: "", urlString: ""),
        .init(id: "b", title: "", urlString: ""), .init(id: "c", title: "", urlString: ""),
    ], focus: 0)
    func names(_ id: String) -> [String]? { view.card(for: id)?.accessibilityCustomActions?.map(\.name) }
    let close = String(mobile: "Close Tab"), left = String(mobile: "Move Left"), right = String(mobile: "Move Right")
    #expect(names("b") == [close], "the cards come in the order of their use")
    view.setGrid(true, animated: false)
    #expect(names("pinned") == [close])
    #expect(names("a") == [close, right])
    #expect(names("b") == [close, left, right])
    #expect(names("c") == [close, left])
    var moves = [[String?]]()
    view.onMove = { id, other, isPinned in
        moves.append([id, other])
        #expect(!isPinned)
    }
    for action in try #require(view.card(for: "b")?.accessibilityCustomActions).dropFirst() {
        _ = action.actionHandler?(action)
    }
    #expect(moves == [["b", "a"], ["b", nil]])
}

@MainActor @Test func reorderedCardsMoveAndNewOnesStartInPlace() throws {
    let scene = try #require(UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }.first)
    let window = UIWindow(windowScene: scene)
    window.frame = CGRect(x: 0, y: 0, width: 402, height: 874)
    let view = BrowserMobileTabSwitcherView(frame: window.bounds)
    window.addSubview(view)
    window.isHidden = false
    defer { window.isHidden = true }
    func entry(_ id: String) -> BrowserMobileTabSwitcherView.Entry { .init(id: id, title: id, urlString: "") }
    view.setGrid(true, animated: false)
    view.setEntries(["a", "b", "c", "d"].map(entry), focus: 3)
    let kept = try #require(view.card(for: "d"))
    view.setEntries(["d", "a", "new"].map(entry), focus: 0, animated: true)
    #expect(view.card(for: "d") === kept && view.card(for: "b") == nil)
    for id in ["d", "a", "new"] {
        let card = try #require(view.card(for: id))
        let frame = try #require(view.cardFrame(for: id))
        #expect(abs(card.bounds.width - frame.width) < 0.5 && card.alpha == 1)
    }
    var ran = false
    view.afterMenu { ran = true }
    #expect(ran, "without a menu it runs at once")
}

@MainActor @Test func toastWithAButtonFitsNarrowScreensAndActsOnce() throws {
    let host = UIView(frame: CGRect(x: 0, y: 0, width: 320, height: 568))
    var actions = 0
    BrowserMobileToast.show(
        "Sign in to pin pages to your Spaces from this phone and from every other one.",
        action: .init(title: "Sign In") { actions += 1 }, in: host, barTop: 480,
    )
    let toast = try #require(host.subviews.compactMap { $0 as? BrowserMobileToast }.first)
    #expect(toast.isUserInteractionEnabled)
    #expect(toast.bounds.width <= 280 && toast.bounds.height > 49)
    #expect(abs(toast.center.y + toast.bounds.height / 2 - 455.5) < 0.5)
    toast.performAction()
    toast.performAction()
    #expect(actions == 1)
    let short = UIView(frame: CGRect(x: 0, y: 0, width: 800, height: 300))
    BrowserMobileToast.show("Text", action: .init(title: "Undo") {}, in: short, barTop: 0)
    let top = try #require(short.subviews.compactMap { $0 as? BrowserMobileToast }.first)
    #expect(top.center.y - top.bounds.height / 2 >= 0, "it stays on the screen over a full-height panel")
}

@MainActor @Test func toastRisesWithWhatOpensUnderItAndNeverComesDown() {
    let host = UIView(frame: CGRect(x: 0, y: 0, width: 400, height: 800))
    let toast = BrowserMobileToast.show("Copied URL", in: host, barTop: 720)
    func bottom() -> CGFloat { toast.center.y + toast.bounds.height / 2 }
    #expect(abs(bottom() - 695.5) < 0.5)
    BrowserMobileToast.rise(in: host, barTop: 300)
    #expect(abs(bottom() - 275.5) < 0.5)
    BrowserMobileToast.rise(in: host, barTop: 720)
    #expect(abs(bottom() - 275.5) < 0.5)
    BrowserMobileToast.rise(in: host, barTop: 20)
    #expect(toast.center.y - toast.bounds.height / 2 >= 0)
}

@MainActor @Test func pinOffersWhatBringsASpace() {
    #expect(BrowserMobileSpaceOffer(isSignedIn: false, isSyncing: false) == .signIn)
    #expect(BrowserMobileSpaceOffer(isSignedIn: true, isSyncing: false) == .enableSync)
    #expect(BrowserMobileSpaceOffer(isSignedIn: true, isSyncing: true) == .newSpace)
}
