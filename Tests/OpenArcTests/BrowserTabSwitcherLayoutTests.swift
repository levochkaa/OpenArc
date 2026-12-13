// BrowserTabSwitcherLayoutTests.swift

import AppKit
import Testing

// MARK: - BrowserTabSwitcherLayoutTests

struct BrowserTabSwitcherLayoutTests {
    @Test func cardsKeepTheirSizeAndThePanelFitsThem() {
        let layout = BrowserTabSwitcherLayout(containerSize: CGSize(width: 2400, height: 1300), entryCount: 4)
        #expect(layout.cardWidth == 180 && layout.cardHeight == 156)
        #expect(layout.panelWidth == CGFloat(4 * 180 + 3 * 2 + 32))
        #expect(layout.panelHeight == CGFloat(156 + 32))
    }

    @Test func aNarrowWindowScrollsTheCardsInsteadOfShrinkingThem() {
        let layout = BrowserTabSwitcherLayout(containerSize: CGSize(width: 600, height: 800), entryCount: 8)
        #expect(layout.panelWidth == CGFloat(600 - 32))
        #expect(layout.cardWidth == 180)
        #expect(layout.contentWidth > layout.panelWidth)
    }
}

// MARK: - BrowserTabSwitcherSplitTests

@Suite(.serialized)
@MainActor struct BrowserTabSwitcherSplitTests {
    @Test func aSplitViewIsOneCardWithEveryPane() {
        let f = SidebarDragFixture(pinned: [], temporary: ["x", "y", "z"])
        f.model.selectTab(id: f.id("x"))
        #expect(f.model.openInSplitView(tabID: f.id("y")))
        #expect(f.model.advanceTabSwitcher())
        let entries = f.model.tabSwitcherState?.entries ?? []
        let ids = entries.map(\.id)
        #expect(Set(ids).intersection([f.id("x"), f.id("y")]).count == 1, "The split is listed once")
        #expect(ids.contains(f.id("z")))
        let split = entries.first { !$0.splitPanes.isEmpty }
        #expect(Set(split?.splitPanes.map(\.tab.id) ?? []) == [f.id("x"), f.id("y")])
        #expect(entries.first { $0.id == f.id("z") }?.splitPanes.isEmpty == true)
    }

    @Test func aClosedBackgroundTabLeavesTheOpenSwitcher() throws {
        let f = SidebarDragFixture(pinned: [], temporary: ["x", "y", "z"])
        let (x, y, z) = (f.id("x"), f.id("y"), f.id("z"))
        f.model.selectTab(id: x)
        f.model.selectTab(id: y)
        f.model.selectTab(id: z)
        #expect(f.model.advanceTabSwitcher())
        #expect(f.model.tabSwitcherState?.selectedTabID == y)

        f.driver.emitClose(id: x)
        let state = try #require(f.model.tabSwitcherState)
        #expect(state.entries.map(\.id) == [z, y])
        #expect(state.selectedTabID == y)
        #expect(f.model.advanceTabSwitcher())
        #expect(f.model.tabSwitcherState?.selectedTabID == z)
    }

    @Test(arguments: [false, true])
    func closingEitherPaneLeavesTheOtherTabInTheSameCard(closeRepresentative: Bool) throws {
        let f = SidebarDragFixture(pinned: [], temporary: ["x", "y", "z"])
        let (x, y, z) = (f.id("x"), f.id("y"), f.id("z"))
        f.model.selectTab(id: x)
        #expect(f.model.openInSplitView(tabID: y))
        f.model.selectTab(id: z)
        #expect(f.model.advanceTabSwitcher())
        #expect(f.model.tabSwitcherState?.selectedTabID == y)

        f.driver.emitClose(id: closeRepresentative ? y : x)
        let remaining = closeRepresentative ? x : y
        let state = try #require(f.model.tabSwitcherState)
        #expect(state.entries.map(\.id) == [z, remaining])
        #expect(state.entries.map(\.splitPanes.count) == [0, 0])
        #expect(state.selectedTabID == remaining)
        #expect(f.model.commitTabSwitcher())
        #expect(f.model.selectedTabID == remaining)
    }

    @Test func closingTheMiddlePaneKeepsTheSelectedSplitAndItsPaneOrder() throws {
        let f = SidebarDragFixture(pinned: [], temporary: ["x", "y", "z", "other"])
        let (x, y, z) = (f.id("x"), f.id("y"), f.id("z"))
        f.model.selectTab(id: x)
        #expect(f.model.openInSplitView(tabID: y))
        #expect(f.model.openInSplitView(tabID: z))
        f.model.selectTab(id: y)
        f.model.selectTab(id: f.id("other"))
        #expect(f.model.advanceTabSwitcher())
        #expect(f.model.tabSwitcherState?.selectedTabID == y)

        f.driver.emitClose(id: y)
        let state = try #require(f.model.tabSwitcherState)
        #expect(state.selectedTabID == z)
        let split = try #require(state.entries.first { $0.id == z })
        #expect(split.splitPanes.map(\.tab.id) == [x, z])
    }
}
