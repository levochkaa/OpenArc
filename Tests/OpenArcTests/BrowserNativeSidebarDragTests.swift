// BrowserNativeSidebarDragTests.swift

import AppKit
import Testing

// MARK: - BrowserNativeSidebarDragTests

@Suite(.serialized)
@MainActor struct BrowserNativeSidebarDragTests {
    @Test func nativeLayoutGapMatchesDropAndPreviewLandsBeforeRevealingTheMovedRow() async throws {
        let f = SidebarDragFixture()
        let h = SidebarDragHarness(f)
        defer { h.close() }
        let original = f.model.tabs
        try h.begin("x")
        let geometry = try #require(h.state.drag.geometry)
        let destination = BrowserSidebarDropDestination(container: .pinned("s"), beforeItem: f.item("b"))
        let slot = try #require(geometry.slots.first { $0.proposal.destination == destination })
        h.move(slot.hitFrame.center)
        #expect(f.model.tabs == original, "Hover must never mutate model order")
        #expect(try #require(h.row(f.item("x"))).dragOpacity == 1, "The dragged row stays in place until the drop")
        let proposal = try #require(h.state.drag.proposal)
        guard case .line(let line) = proposal.feedback else { Issue.record("Expected line")
            return
        }
        #expect(geometry.rows.allSatisfy { !$0.frame.intersects(line) })
        let indicator = try #require(h.named("browser.sidebar.drop-indicator") as? BrowserSidebarInsertionIndicator)
        #expect(indicator.lineFrame == line)
        let floating = try #require(h.named("browser.sidebar.drag-preview"))
        #expect(indicator.visibleLineSegments.allSatisfy { !$0.intersects(floating.frame) })
        #expect(!indicator.visibleLineSegments.isEmpty)
        try h.snapshot("/tmp/openarc-drag-gap.png")
        h.release(slot.hitFrame.center)
        #expect(f.pinnedNames() == ["a", "x", "b"])
        if !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion {
            #expect(h.state.drag.phase == .settling)
            #expect(try #require(h.row(f.item("x"))).dragOpacity == 0)
        }
        let target = try #require(h.view.restingFrame(for: f.item("x")))
        try await Task.sleep(for: .milliseconds(500))
        #expect(h.state.drag.phase == .idle)
        let preview = try #require(h.named("browser.sidebar.drag-preview"))
        #expect(preview.isHidden)
        #expect(preview.frame == target)
        #expect(try #require(h.row(f.item("x"))).dragOpacity == 1)
        #expect(!h.window.isVisible)
    }

    @Test func appGridExpansionRebuildsListCoordinatesWithoutReorderingListRows() throws {
        let f = SidebarDragFixture(apps: ["app1", "app2", "app3", "app4"])
        let h = SidebarDragHarness(f)
        defer { h.close() }
        try h.begin("x")
        let before = try #require(h.state.drag.geometry)
        let appSlot = try #require(before.slots.first { $0.proposal.destination.container == .app })
        h.move(appSlot.hitFrame.center)
        h.view.refresh()
        h.view.layoutSubtreeIfNeeded()
        let expanded = try #require(h.state.drag.geometry)
        #expect(f.names(f.model.temporaryTabs) == ["x", "y"])
        #expect(expanded.rows.map(\.item) == before.rows.map(\.item))
        #expect(try #require(expanded.rows.first).frame.minY > #require(before.rows.first).frame.minY + 30)
        let temp = try #require(expanded.rows.first { $0.item == f.item("y") })
        h.move(CGPoint(x: temp.frame.midX, y: temp.frame.maxY - 5))
        h.view.refresh()
        let current = try #require(h.state.drag.geometry)
        let proposal = try #require(h.state.drag.proposal)
        guard case .line(let line) = proposal.feedback else { Issue.record("Expected temporary insertion line")
            return
        }
        #expect(current.rows.allSatisfy { !$0.frame.intersects(line) })
        #expect(proposal.destination.container.section == .temporary)
        #expect(
            current.rows.map(\.frame) == expanded.rows.map(\.frame),
            "Leaving the expanded grid must not pull the list out from under the pointer",
        )
        try h.snapshot("/tmp/openarc-drag-grid.png")
    }

    @Test func leavingGridDuringItsExpansionFreezesTheActualListPosition() async throws {
        let f = SidebarDragFixture(apps: ["app1", "app2", "app3", "app4"])
        let h = SidebarDragHarness(f)
        defer { h.close() }
        try h.begin("x")
        let first = try #require(h.state.drag.geometry?.slots.first { $0.proposal.destination.container == .app })
        h.move(first.hitFrame.center)
        h.view.refresh(animated: true)
        try await Task.sleep(for: .milliseconds(60))
        h.view.layoutSubtreeIfNeeded()
        let during = try #require(h.state.drag.geometry)
        let target = try #require(during.rows.first { $0.item == f.item("y") })
        h.move(CGPoint(x: target.frame.midX, y: target.frame.maxY - 5))
        h.view.refresh()
        try await Task.sleep(for: .milliseconds(100))
        h.view.layoutSubtreeIfNeeded()
        let stopped = try #require(h.state.drag.geometry?.rows.first { $0.item == f.item("y") })
        #expect(abs(stopped.frame.minY - target.frame.minY) < 0.01)
        #expect(h.state.drag.proposal?.destination == .init(container: .temporary("s")))
    }

    @Test func droppingIntoCollapsedFolderMergesPreviewIntoItsHeader() async throws {
        let f = SidebarDragFixture(
            pinned: [("one", "folder"), ("two", "folder")],
            folders: [.init(id: "folder", spaceID: "s", title: "Folder", isExpanded: false)],
        )
        let h = SidebarDragHarness(f)
        defer { h.close() }
        try h.begin("x")
        let slot = try #require(h.state.drag.geometry?.slots.first { $0.proposal.feedback == .folder("folder") })
        h.move(slot.hitFrame.center)
        try h.snapshot("/tmp/openarc-drag-folder.png")
        let band = try #require(h.named("browser.sidebar.folder-drop-band"))
        let folderRow = try #require(h.row(.folder("folder")))
        let folderFrame = folderRow.convert(folderRow.bounds, to: h.view)
        #expect(!band.isHidden, "A folder that takes the drop is marked")
        #expect(band.frame.minX == 0 && band.frame.width == h.view.bounds.width, "The band spans the whole sidebar")
        #expect(band.frame.minY == folderFrame.minY && band.frame.height == folderFrame.height)
        h.release(slot.hitFrame.center)
        #expect(band.isHidden)
        #expect(f.model.tabs.first { $0.id == f.id("x") }?.pinnedFolderID == "folder")
        #expect(f.pinnedNames().first == "x")
        try await Task.sleep(for: .milliseconds(500))
        #expect(h.state.drag.phase == .idle)
        #expect(try #require(h.named("browser.sidebar.drag-preview")).isHidden)
        #expect(h.row(.folder("folder"))?.dragOpacity == 1)
    }

    @Test func liftingWithEmptySectionsDoesNotMoveTheExistingList() throws {
        let f = SidebarDragFixture(pinned: [], temporary: ["x", "y"])
        let h = SidebarDragHarness(f)
        defer { h.close() }
        let row = try #require(h.row(f.item("y")))
        let original = row.convert(row.bounds, to: row.dragCoordinateView)
        try h.begin("y")
        let geometry = try #require(h.state.drag.geometry)
        #expect(geometry.rows.first { $0.item == f.item("y") }?.frame == original)
        let entry = try #require(geometry.appEntryFrame)
        h.move(entry.center)
        h.view.refresh()
        #expect(h.state.drag.proposal?.destination == .init(container: .app))
        #expect(h.state.drag.projectedPlan?.tabs.count(where: { $0.placement == .app }) == 1)
    }

    @Test func folderDragReleasesEveryHiddenDescendant() async throws {
        let f = SidebarDragFixture(pinned: [("a", nil), ("one", "child"), ("two", "child"), ("b", nil)], folders: [
            .init(id: "parent", spaceID: "s", title: "Parent"),
            .init(id: "child", spaceID: "s", parentFolderID: "parent", title: "Child"),
        ])
        let h = SidebarDragHarness(f)
        defer { h.close() }
        let row = try #require(h.row(.folder("parent")))
        let point = row.convert(row.bounds.center, to: row.dragCoordinateView)
        #expect(h.view.beginDragging(
            item: .folder("parent"),
            from: row,
            value: .init(
                startLocation: point,
                location: point,
                translation: .zero,
                predictedEndTranslation: .zero,
            ),
        ))
        #expect(h.state.drag.hiddenFolderIDs == ["parent", "child"])
        let destination = BrowserSidebarDropDestination(container: .pinned("s"))
        let slot = try #require(h.state.drag.geometry?.slots.first { $0.proposal.destination == destination })
        h.move(slot.hitFrame.center)
        h.release(slot.hitFrame.center)
        try await Task.sleep(for: .milliseconds(500))
        #expect(f.pinnedNames() == ["a", "b", "one", "two"])
        #expect(h.state.drag.hiddenFolderIDs.isEmpty)
        #expect(h.rows.allSatisfy { $0.dragOpacity == 1 })
    }

    @Test func grabAnchorIsCapturedBeforeTheSourceViewMoves() throws {
        let root = NSView(frame: CGRect(x: 0, y: 0, width: 400, height: 600))
        let row = BrowserNativePressableView(frame: CGRect(x: 20, y: 100, width: 200, height: 36))
        root.addSubview(row)
        row.dragCoordinateView = root
        let down = row.convert(CGPoint(x: 50, y: 18), to: nil)
        var captured: BrowserNativeDragValue?
        row.onBeginDragSession = { captured = $0
            return true
        }
        func event(_ type: NSEvent.EventType, point: CGPoint) throws -> NSEvent {
            try #require(NSEvent.mouseEvent(
                with: type,
                location: point,
                modifierFlags: [],
                timestamp: 1,
                windowNumber: 0,
                context: nil,
                eventNumber: 0,
                clickCount: 1,
                pressure: 1,
            ))
        }
        try row.mouseDown(with: event(.leftMouseDown, point: down))
        row.frame.origin.y += 90
        try row.mouseDragged(with: event(.leftMouseDragged, point: CGPoint(x: down.x + 10, y: down.y)))
        #expect(captured?.grabAnchor == CGPoint(x: 0.25, y: 0.5))
        try row.mouseUp(with: event(.leftMouseUp, point: down))
    }

    @Test func scrollingDuringDragUsesCurrentViewportAndNeverDrawsOnNewTab() throws {
        let f = SidebarDragFixture(temporary: (0..<40).map { "t\($0)" })
        let h = SidebarDragHarness(f, height: 360)
        defer { h.close() }
        try h.begin("t0")
        let before = try #require(h.state.drag.geometry)
        let point = CGPoint(x: 160, y: before.listViewport.maxY - 3)
        h.move(point)
        for _ in 0..<12 {
            h.view.autoscrollDrag(elapsed: 0.05)
        }
        let after = try #require(h.state.drag.geometry)
        #expect(try #require(after.rows.first).frame.minY < #require(before.rows.first).frame.minY - 100)
        if let proposal = h.state.drag.proposal, case .line(let line) = proposal.feedback {
            #expect(after.listViewport.contains(line))
            #expect(after.rows.allSatisfy { !$0.frame.intersects(line) })
            let newTab = try #require(h.named("browser.sidebar.new-tab"))
            let newTabFrame = newTab.convert(newTab.bounds, to: h.coordinateView)
            #expect(!newTabFrame.intersects(line))
        }
        try h.snapshot("/tmp/openarc-drag-scroll.png")
    }

    @Test func cancellationRestoresEveryRowAndDoesNotCommit() async throws {
        let f = SidebarDragFixture()
        let h = SidebarDragHarness(f)
        defer { h.close() }
        let tabs = f.model.tabs
        try h.begin("x")
        h.move(CGPoint(x: 500, y: 200))
        #expect(h.state.drag.proposal == nil)
        h.view.cancelDragging()
        try await Task.sleep(for: .milliseconds(500))
        #expect(f.model.tabs == tabs)
        #expect(h.state.drag.phase == .idle)
        #expect(h.rows.allSatisfy { $0.dragOpacity == 1 && !$0.isDragging && !$0.isPressed })
    }

    @Test func aDraggedTabKeepsTooltipsAway() throws {
        let f = SidebarDragFixture()
        let h = SidebarDragHarness(f)
        defer { h.close() }
        let presenter = BrowserNativeTooltipPresenter.shared
        try h.begin("x")
        h.move(CGPoint(x: 500, y: 200))
        let suppressed = presenter.isSuppressed
        h.view.cancelDragging()
        #expect(suppressed, "No row shows its tooltip while a tab is dragged over it")
        #expect(!presenter.isSuppressed, "Tooltips come back once the drag ends")
    }

    @Test func immediateRedragUsesCommittedIdentityAndCurrentPreviewPosition() async throws {
        let f = SidebarDragFixture()
        let h = SidebarDragHarness(f)
        defer { h.close() }
        try h.begin("x")
        let firstGeometry = try #require(h.state.drag.geometry)
        let first = try #require(firstGeometry.slots.first {
            $0.proposal.destination == .init(container: .pinned("s"), beforeItem: f.item("b"))
        })
        h.move(first.hitFrame.center)
        h.release(first.hitFrame.center)
        let preview = try #require(h.named("browser.sidebar.drag-preview") as? BrowserNativePressableView)
        let point = preview.frame.center
        let value = BrowserNativeDragValue(
            startLocation: point,
            location: point,
            translation: .zero,
            predictedEndTranslation: .zero,
        )
        #expect(preview.onBeginDragSession?(value) == true)
        #expect(h.state.drag.payload?.primary == f.item("x"))
        let secondGeometry = try #require(h.state.drag.geometry)
        let last = try #require(secondGeometry.slots.first {
            $0.proposal.destination == .init(container: .temporary("s"))
        })
        h.move(last.hitFrame.center)
        h.release(last.hitFrame.center)
        #expect(f.names(f.model.temporaryTabs) == ["y", "x"])
        try await Task.sleep(for: .milliseconds(500))
        #expect(h.rows.allSatisfy { $0.dragOpacity == 1 && !$0.isPressed && !$0.isDragging })
    }

    @Test func closingSourceDuringDragCleansUpItsPresentation() throws {
        let f = SidebarDragFixture()
        let h = SidebarDragHarness(f)
        defer { h.close() }
        try h.begin("x")
        f.model.closeTab(id: f.id("x"))
        h.state.update(snapshot: f.model.sidebarSnapshot, sidebarWidth: 240, isResizing: false)
        h.view.refresh()
        #expect(h.state.drag.phase == .idle)
        #expect(try #require(h.named("browser.sidebar.drag-preview")).isHidden)
        #expect(h.rows.filter(\.isInteractionEnabled).allSatisfy { $0.dragOpacity == 1 })
    }

    @Test func commandClickingATabGroupsItWithTheActiveTab() throws {
        let f = SidebarDragFixture(temporary: ["x", "y", "z"])
        f.model.selectTab(id: f.id("x"))
        let h = SidebarDragHarness(f)
        defer { h.close() }
        let y = try #require(f.model.tabs.first { $0.id == f.id("y") })
        h.state.handleSidebarTabSelection(y, in: .temporary, modifiers: .command)
        #expect(h.state.selectedSidebarTabIDs == [f.id("x"), f.id("y")])
        try h.begin("y")
        #expect(h.state.drag.payload?.tabIDs == Set([f.id("x"), f.id("y")]), "Both highlighted tabs move")
        h.state.handleSidebarTabSelection(y, in: .temporary, modifiers: .command)
        #expect(h.state.selectedSidebarTabIDs == [f.id("x")])
    }

    @Test func temporaryMultiSelectionDragsAndLandsAsAStableGroup() async throws {
        let f = SidebarDragFixture(temporary: ["x", "y", "z"])
        let h = SidebarDragHarness(f)
        defer { h.close() }
        h.state.toggleSidebarTabSelection(f.id("y"))
        h.state.toggleSidebarTabSelection(f.id("x"))
        try h.begin("y")
        #expect(h.state.drag.payload?.tabIDs == Set([f.id("x"), f.id("y")]))
        let geometry = try #require(h.state.drag.geometry)
        let target = try #require(geometry.slots.first {
            $0.proposal.destination == .init(container: .temporary("s"))
        })
        h.move(target.hitFrame.center)
        #expect(h.state.drag.proposal?.destination == target.proposal.destination)
        h.release(target.hitFrame.center)
        #expect(f.names(f.model.temporaryTabs) == ["z", "x", "y"])
        try await Task.sleep(for: .milliseconds(500))
        #expect(h.state.drag.phase == .idle)
        #expect(h.rows.allSatisfy { $0.dragOpacity == 1 && !$0.isDragging })
    }

    @Test func splitMenuTargetsThePaneAndKeepsTheWholeRowWhenArchiving() throws {
        let f = SidebarDragFixture(temporary: ["before", "x", "y", "after"])
        let x = f.id("x")
        let y = f.id("y")
        f.model.selectTab(id: x)
        #expect(f.model.openInSplitView(tabID: y))
        f.model.selectTab(id: f.id("before"))
        f.model.pasteboard = NSPasteboard.withUniqueName()
        defer { f.model.pasteboard.releaseGlobally() }
        let h = SidebarDragHarness(f)
        defer { h.close() }
        let split = try #require(h.named("browser.sidebar.split.\(x)") as? BrowserNativeSidebarRowNSView)
        let menu = try #require(split.menuProvider)
        let row = menu()
        let pane = try #require(row.item(withTitle: "x")?.submenu)
        #expect(pane.item(withTitle: BrowserStrings.tabShareAction)?.submenu != nil)
        #expect(pane.item(withTitle: BrowserStrings.tabMenuMuteAction)?.isEnabled == false)
        #expect(row.item(withTitle: BrowserStrings.tabDuplicateAction)?.isEnabled == true)
        let move = try #require(row.item(withTitle: BrowserStrings.tabMoveToSpaceAction)?.submenu)
        #expect(move.item(withTitle: "Space")?.state == .on)
        #expect(move.item(withTitle: "Other")?.state == .off)
        #expect(move.item(withTitle: BrowserStrings.menuNewSpaceEllipsis) != nil)
        let markdown = pane.indexOfItem(withTitle: BrowserStrings.splitCopyMarkdown)
        try #require(markdown >= 0)
        pane.performActionForItem(at: markdown)
        #expect(f.model.pasteboard.string(forType: .string) == "[x](https://x.example)")
        #expect(f.model.selectedTabID == f.id("before"))
        f.model.setTabMuted(true, id: x)
        #expect(menu()
            .item(withTitle: "x")?
            .submenu?
            .item(withTitle: BrowserStrings.tabMenuUnmuteAction)?
            .isEnabled == true)
        #expect(f.model.temporaryTabIDsAbove(id: y) == [f.id("before")])
        #expect(f.model.hasTabsBelow(id: x))
        f.model.closeTabsBelow(id: x)
        #expect(f.names(f.model.temporaryTabs) == ["before", "x", "y"])
        #expect(menu().item(withTitle: BrowserStrings.tabArchiveTabsBelowAction)?.isEnabled == false)
        f.model.closeTemporaryTabsAbove(id: y)
        #expect(f.model.splitPaneTabIDs(forTabID: y) == [x, y])
        #expect(f.model.temporaryTabs.map(\.id) == [x, y])
        #expect(menu().item(withTitle: BrowserStrings.tabArchiveOtherTabsAction)?.isEnabled == false)
        #expect(f.pinnedNames() == ["a", "b"])
        let others = row.indexOfItem(withTitle: BrowserStrings.tabArchiveOtherTabsAction)
        try #require(others >= 0)
        #expect(f.model.separateTabFromSplit(tabID: y))
        row.performActionForItem(at: others)
        #expect(f.model.temporaryTabs.map(\.id) == [x, y], "A stale menu cannot archive the other pane")
    }

    /// A Split View shows as one row with a chip per pane at its first
    /// member; dragging that row moves the whole split.
    @Test func splitRowShowsPanesAsChipsAndDragsAsOneGroup() async throws {
        let f = SidebarDragFixture(temporary: ["x", "y", "z"])
        f.model.selectTab(id: f.id("x"))
        #expect(f.model.openInSplitView(tabID: f.id("z")))
        #expect(f.names(f.model.temporaryTabs) == ["x", "z", "y"])
        let h = SidebarDragHarness(f)
        defer { h.close() }
        let row = try #require(h.named("browser.sidebar.split.\(f.id("x"))") as? BrowserNativeSidebarRowNSView)
        #expect(row.kind == .split)
        #expect(row.splitMemberIDs == [f.id("x"), f.id("z")])
        #expect(h.named("browser.sidebar.tab.\(f.id("z"))") == nil, "Other panes have no row of their own")
        #expect(h.named("browser.sidebar.tab.\(f.id("y"))") != nil)
        try h.snapshot("/tmp/openarc-split-row.png")

        let chip = try #require(h.named("browser.sidebar.split-member.\(f.id("x"))"))
        #expect(chip.accessibilityPerformPress())
        #expect(f.model.selectedTabID == f.id("x"))

        let point = row.convert(row.bounds.center, to: row.dragCoordinateView)
        #expect(h.view.beginDragging(
            item: .tab(f.id("x")),
            from: row,
            value: .init(startLocation: point, location: point, translation: .zero, predictedEndTranslation: .zero),
        ))
        #expect(h.state.drag.payload?.tabIDs == Set([f.id("x"), f.id("z")]))
        #expect(f.model.selectedTabID == f.id("x"), "Dragging a selected split keeps its focused pane")
        let geometry = try #require(h.state.drag.geometry)
        let target = try #require(geometry.slots.first {
            $0.proposal.destination == .init(container: .temporary("s"))
        })
        h.move(target.hitFrame.center)
        h.release(target.hitFrame.center)
        #expect(f.names(f.model.temporaryTabs) == ["y", "x", "z"])
        #expect(f.model.sidebarSnapshot.splitGroups == [[f.id("x"), f.id("z")]], "The split survives the move")
        try await Task.sleep(for: .milliseconds(500))
        #expect(h.state.drag.phase == .idle)
    }

    /// A dragged tab combines with the row it rests on into a Split View;
    /// the half under the pointer decides the side.
    @Test func restingOnARowHalfCreatesASplitOnThatSide() async throws {
        let f = SidebarDragFixture(temporary: ["x", "y", "z"])
        let h = SidebarDragHarness(f)
        defer { h.close() }
        try h.begin("z")
        let row = try #require(h.row(f.item("x")))
        let coordinates = try #require(h.coordinateView)
        let leading = row.convert(CGPoint(x: row.bounds.width * 0.25, y: row.bounds.midY), to: coordinates)
        h.move(leading)
        #expect(h.state.drag.splitTarget == nil, "The split waits for a pause")
        try await Task.sleep(for: .milliseconds(700))
        #expect(h.state.drag.splitTarget == .init(tabID: f.id("x"), side: .leading))
        #expect(h.state.drag.proposal == nil, "No insertion line while the split is offered")
        let edge = row.convert(CGPoint(x: row.bounds.width * 0.25, y: row.bounds.minY + 1), to: coordinates)
        h.move(edge)
        #expect(h.state.drag.splitTarget == nil, "The row edges keep reordering")
        h.move(leading)
        try await Task.sleep(for: .milliseconds(700))
        h.release(leading)
        let group = try #require(f.model.selectedSplitGroup)
        #expect(f.model.splitPaneTabIDs(of: group) == [f.id("z"), f.id("x")])
        #expect(f.model.selectedTabID == f.id("z"))
        try await Task.sleep(for: .milliseconds(500))
        #expect(h.state.drag.phase == .idle)
    }

    @Test func passingOverARowDoesNotCreateASplit() throws {
        let f = SidebarDragFixture(temporary: ["x", "y", "z"])
        let h = SidebarDragHarness(f)
        defer { h.close() }
        try h.begin("z")
        let row = try #require(h.row(f.item("x")))
        let coordinates = try #require(h.coordinateView)
        let trailing = row.convert(CGPoint(x: row.bounds.width * 0.75, y: row.bounds.midY), to: coordinates)
        h.move(trailing)
        h.release(trailing)
        #expect(f.model.selectedSplitGroup == nil)
    }

    /// Past the sidebar the page shown before the drag comes back, so a drop
    /// on it can split with it; back over the sidebar the dragged tab shows again.
    @Test func leavingTheSidebarShowsThePageFromBeforeTheDrag() throws {
        let f = SidebarDragFixture(temporary: ["x", "y", "z"])
        f.model.selectTab(id: f.id("x"))
        let h = SidebarDragHarness(f)
        defer { h.close() }
        try h.begin("z")
        #expect(f.model.selectedTabID == f.id("z"))
        let row = try #require(h.row(f.item("y")))
        let coordinates = try #require(h.coordinateView)
        let inside = row.convert(row.bounds.center, to: coordinates)
        let past = CGPoint(x: coordinates.convert(h.view.bounds, from: h.view).maxX + 60, y: inside.y)
        h.move(past)
        #expect(f.model.selectedTabID == f.id("x"))
        h.move(inside)
        #expect(f.model.selectedTabID == f.id("z"))
        h.view.cancelDragging()
    }

    /// A single dragged tab activates at drag start and stays active even
    /// when the drop is a no-op. Order changes only on an accepted drop.
    @Test func singleTabDragActivatesTheDraggedTabEvenWhenCancelled() async throws {
        let f = SidebarDragFixture(temporary: ["x", "y", "z"])
        f.model.selectTab(id: f.id("x"))
        let h = SidebarDragHarness(f)
        defer { h.close() }
        try h.begin("z")
        #expect(f.model.selectedTabID == f.id("z"))
        #expect(h.state.drag.payload?.tabIDs == [f.id("z")])
        #expect(f.names(f.model.temporaryTabs) == ["x", "y", "z"])
        h.view.cancelDragging()
        try await Task.sleep(for: .milliseconds(500))
        #expect(h.state.drag.phase == .idle)
        #expect(f.model.selectedTabID == f.id("z"))
        #expect(f.names(f.model.temporaryTabs) == ["x", "y", "z"])
    }

    /// Group and folder drags keep the current tab.
    @Test func groupAndFolderDragsKeepTheActiveTab() async throws {
        let f = SidebarDragFixture(
            pinned: [("a", nil), ("one", "folder")],
            temporary: ["x", "y", "z"],
            folders: [.init(id: "folder", spaceID: "s", title: "Folder")],
        )
        f.model.selectTab(id: f.id("z"))
        let h = SidebarDragHarness(f)
        defer { h.close() }
        h.state.toggleSidebarTabSelection(f.id("x"))
        h.state.toggleSidebarTabSelection(f.id("y"))
        try h.begin("x")
        #expect(h.state.drag.payload?.tabIDs == Set([f.id("x"), f.id("y")]))
        #expect(f.model.selectedTabID == f.id("z"))
        h.view.cancelDragging()
        try await Task.sleep(for: .milliseconds(500))
        let folderRow = try #require(h.row(.folder("folder")))
        let point = folderRow.convert(folderRow.bounds.center, to: folderRow.dragCoordinateView)
        #expect(h.view.beginDragging(
            item: .folder("folder"),
            from: folderRow,
            value: .init(startLocation: point, location: point, translation: .zero, predictedEndTranslation: .zero),
        ))
        #expect(f.model.selectedTabID == f.id("z"))
    }

    @Test func windowDeactivationCancelsOnlyTheOwnedSession() {
        let window = NSWindow(contentRect: .zero, styleMask: [.borderless], backing: .buffered, defer: false)
        window.isReleasedWhenClosed = false
        defer { window.close() }
        let session = BrowserSidebarDragEventSession()
        var cancellations = 0
        session.onCancel = { cancellations += 1
            session.stop()
        }
        session.start(in: window)
        NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: window)
        NotificationCenter.default.post(name: NSWindow.didResignKeyNotification, object: window)
        #expect(cancellations == 1)
        session.onCancel = {}
        #expect(!window.isVisible)
    }

    @Test func claimedNativeDragDoesNotDeliverADuplicateDropOrClick() throws {
        let row = BrowserNativePressableView(frame: CGRect(x: 0, y: 0, width: 240, height: 36))
        var starts = 0
        var clicks = 0
        var legacyDrops = 0
        row.onBeginDragSession = { _ in starts += 1
            return true
        }
        row.onClick = { _ in clicks += 1 }
        row.onDragEnded = { _ in legacyDrops += 1 }
        func event(_ type: NSEvent.EventType, y: CGFloat) throws -> NSEvent {
            try #require(NSEvent.mouseEvent(
                with: type,
                location: CGPoint(x: 100, y: y),
                modifierFlags: [],
                timestamp: 1,
                windowNumber: 0,
                context: nil,
                eventNumber: 0,
                clickCount: 1,
                pressure: 1,
            ))
        }
        try row.mouseDown(with: event(.leftMouseDown, y: 15))
        try row.mouseDragged(with: event(.leftMouseDragged, y: 30))
        try row.mouseDragged(with: event(.leftMouseDragged, y: 35))
        try row.mouseUp(with: event(.leftMouseUp, y: 35))
        #expect(starts == 1 && clicks == 0 && legacyDrops == 0)
        #expect(!row.isDragging && !row.isPressed)
    }

    @Test func aLinkDroppedOnTheSidebarOpensInTheBackgroundAtTheInsertionLine() throws {
        let f = SidebarDragFixture()
        let h = SidebarDragHarness(f)
        defer { h.close() }
        let selected = f.model.selectedTabID
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("OpenArcTests.\(UUID().uuidString)"))
        defer { pasteboard.releaseGlobally() }
        pasteboard.clearContents()
        try pasteboard.writeObjects([#require(URL(string: "https://drop.example/page")) as NSURL])

        let geometry = try #require(h.view.makeDragGeometry(payload: .init(primary: .tab(""), tabIDs: [])))
        let destination = BrowserSidebarDropDestination(container: .pinned("s"), beforeItem: f.item("b"))
        let slot = try #require(geometry.slots.first { $0.proposal.destination == destination })
        let point = try #require(h.coordinateView).convert(slot.hitFrame.center, to: nil)
        h.view.beginLinkDrop(from: pasteboard)
        #expect(h.view.updateLinkDrop(at: point) == .copy)
        #expect(h.view.linkDropProposal?.destination == destination)
        let indicator = try #require(h.named("browser.sidebar.drop-indicator") as? BrowserSidebarInsertionIndicator)
        #expect(!indicator.isHidden)

        #expect(h.view.dropLinks(from: pasteboard))
        #expect(indicator.isHidden && h.view.linkDropProposal == nil)
        #expect(f.model.spacePinnedTabs.map(\.urlString) == [
            "https://a.example",
            "https://drop.example/page",
            "https://b.example",
        ])
        #expect(f.model.selectedTabID == selected, "A dropped link opens in the background")

        // Text that is no web address opens a search there, an address without a scheme the address.
        pasteboard.clearContents()
        pasteboard.setString("just words", forType: .string)
        h.view.beginLinkDrop(from: pasteboard)
        #expect(h.view.updateLinkDrop(at: point) == .copy)
        #expect(h.view.dropLinks(from: pasteboard))
        #expect(f.model.spacePinnedTabs.contains { $0.urlString.contains("just") && $0.urlString.contains("words") })
        pasteboard.clearContents()
        pasteboard.setString("example.com/page", forType: .string)
        h.view.beginLinkDrop(from: pasteboard)
        #expect(h.view.updateLinkDrop(at: point) == .copy)
        #expect(h.view.dropLinks(from: pasteboard))
        #expect(f.model.spacePinnedTabs.contains { $0.urlString == "https://example.com/page" })
        #expect(f.model.selectedTabID == selected, "Dropped text opens in the background")
    }

    @Test func linkDropsTakeWebAddressesAndFilesOnly() {
        let pasteboard = NSPasteboard(name: NSPasteboard.Name("OpenArcTests.\(UUID().uuidString)"))
        defer { pasteboard.releaseGlobally() }
        func urls(_ write: () -> Void) -> [String] {
            pasteboard.clearContents()
            write()
            return BrowserSidebarLinkDrop.urls(from: pasteboard).map(\.absoluteString)
        }
        #expect(urls { pasteboard.setString("  https://text.example/a  ", forType: .string) } ==
            ["https://text.example/a"])
        #expect(urls { pasteboard.setString("javascript:alert(1)", forType: .string) }.isEmpty)
        #expect(urls { pasteboard.setString("https://", forType: .string) }.isEmpty)
        #expect(urls {
            pasteboard.writeObjects([
                URL(fileURLWithPath: "/tmp/page.html") as NSURL,
                URL(string: "mailto:a@example.com")! as NSURL,
            ])
        } == ["file:///tmp/page.html"])
    }

    @Test func droppedLinksStayInTheSelectedSpaceAndOutOfFavorites() throws {
        let f = SidebarDragFixture()
        let urls = try [#require(URL(string: "https://one.example")), #require(URL(string: "https://two.example"))]
        #expect(!f.model.openURLs(urls, at: .init(container: .app)))
        #expect(!f.model.openURLs(urls, at: .init(container: .temporary("t"))))
        #expect(f.model.openURLs(urls, at: .init(container: .temporary("s"), beforeItem: f.item("y"))))
        #expect(f.model.temporaryTabs.map(\.urlString)
            == ["https://x.example", "https://one.example", "https://two.example", "https://y.example"])
    }

    @Test func anOptionDropCopiesTheTabAndKeepsTheOriginal() async throws {
        let f = SidebarDragFixture()
        let h = SidebarDragHarness(f)
        defer { h.close() }
        h.view.isCopyModifierHeld = { true }
        try h.begin("x")
        let geometry = try #require(h.state.drag.geometry)
        let destination = BrowserSidebarDropDestination(container: .pinned("s"), beforeItem: f.item("b"))
        let slot = try #require(geometry.slots.first { $0.proposal.destination == destination })
        h.move(slot.hitFrame.center)
        h.release(slot.hitFrame.center)
        #expect(f.model.spacePinnedTabs.map(\.urlString) == [
            "https://a.example",
            "https://x.example",
            "https://b.example",
        ])
        #expect(f.names(f.model.temporaryTabs) == ["x", "y"], "The original stays where it was")
        let copy = try #require(f.model.spacePinnedTabs.first { $0.urlString == "https://x.example" })
        #expect(f.model.selectedTabID == copy.id, "The copy of the tab on screen is shown")
        #expect(h.state.drag.landingItem == .tab(copy.id))
        #expect(try #require(h.row(f.item("x"))).dragOpacity == 1, "The original shows while the copy lands")
        try await Task.sleep(for: .milliseconds(500))
        #expect(h.state.drag.phase == .idle)
        #expect(try #require(h.row(.tab(copy.id))).dragOpacity == 1)
    }

    @Test func anOptionDropOnASpaceIconCopiesToTheTopOfThatSpace() throws {
        let f = SidebarDragFixture()
        #expect(f.model.topOfSpaceDestination(for: f.payload("y"), spaceID: "t")
            == .init(container: .temporary("t"), beforeItem: nil))
        let other = try #require(f.model.topOfSpaceDestination(for: f.payload("x", "y"), spaceID: "t"))
        let copied = try #require(f.model.copySidebarItems(f.payload("x", "y"), to: other))
        #expect(copied.tabIDs.count == 2)
        #expect(f.names(f.model.temporaryTabs.filter { $0.spaceID == "s" }) == ["x", "y"])
        #expect(f.model.tabs.filter { $0.spaceID == "t" }.map(\.urlString) == [
            "https://x.example",
            "https://y.example",
        ])
        // A plain drop on the icon of the Space the tab is in changes nothing; a copy may land there.
        #expect(!f.model.moveSidebarItems(f.payload("x"), toTopOfSpace: "s"))
        let own = try #require(f.model.topOfSpaceDestination(for: f.payload("y"), spaceID: "s"))
        #expect(f.model.copySidebarItems(f.payload("y"), to: own) != nil)
        #expect(f.model.temporaryTabs.filter { $0.spaceID == "s" }.map(\.urlString)
            == ["https://y.example", "https://x.example", "https://y.example"])
    }

    @Test func anOptionDropCopiesAFolderWithItsTabs() throws {
        let f = SidebarDragFixture(
            pinned: [("a", "f"), ("b", nil)],
            folders: [.init(id: "f", spaceID: "s", title: "Folder")],
        )
        let copied = try #require(f.model.copySidebarItems(
            f.folderPayload("f"),
            to: .init(container: .pinned("s"), beforeItem: nil),
        ))
        guard case .folder(let copyID) = copied.primary else {
            Issue.record("Expected a folder")
            return
        }
        #expect(copyID != "f")
        #expect(f.model.pinnedTabFolders.map(\.id).contains("f"))
        let tree = BrowserSidebarTabTree(snapshot: f.model.sidebarSnapshot)
        #expect(tree.items(in: .pinned("s")).last == .folder(copyID))
        #expect(tree.tabIDs(in: .pinned("s", folderID: copyID)).count == 1)
        #expect(f.model.copySidebarItems(f.folderPayload("f"), to: .init(container: .temporary("s"))) == nil)
    }

    @Test func movingTabsOrASpaceToAnotherProfileAsksFirst() throws {
        let f = SidebarDragFixture()
        f.model.setProfile("Profile 2", forSpaceID: "t")
        var asked = [BrowserProfileMoveConfirmation]()
        var proceed: (@MainActor () -> Void)?
        f.model
            .onConfirmProfileMove = { confirmation, go in
                asked.append(confirmation)
                proceed = go
            }
        defer { f.model.userPreferencesStore.confirmsProfileMoves = true }

        #expect(!f.model.moveTabToSpace(id: f.id("x"), spaceID: "t"), "Move to waits for the answer")
        #expect(asked == [.tabs(spaceTitle: "Other", count: 1)])
        #expect(f.model.tabs.first { $0.id == f.id("x") }?.spaceID == "s")
        let go = try #require(proceed)
        go()
        #expect(f.model.tabs.first { $0.id == f.id("x") }?.spaceID == "t")

        // A drop on the other Space's icon asks too.
        let h = SidebarDragHarness(f)
        defer { h.close() }
        #expect(f.model.profileMoveConfirmation(tabIDs: [f.id("y")], toSpaceID: "t") != nil)
        #expect(f.model.profileMoveConfirmation(tabIDs: [f.id("y")], toSpaceID: "s") == nil, "Same Space")

        // Don't ask again.
        f.model.userPreferencesStore.confirmsProfileMoves = false
        #expect(f.model.moveTabToSpace(id: f.id("y"), spaceID: "t"))
        #expect(asked.count == 1)
        #expect(f.model.tabs.first { $0.id == f.id("y") }?.spaceID == "t")

        // Set Profile on a Space.
        f.model.userPreferencesStore.confirmsProfileMoves = true
        f.model.requestProfile("Profile 3", forSpaceID: "s")
        #expect(asked.last == .space(spaceTitle: "Space", profileName: "Profile 3"))
        #expect(f.model.profileDirectory(forSpaceID: "s") == nil)
        let goSpace = try #require(proceed)
        goSpace()
        #expect(f.model.profileDirectory(forSpaceID: "s") == "Profile 3")
    }
}

// MARK: - SidebarDragHarness

@MainActor private final class SidebarDragHarness {
    // MARK: Internal

    let fixture: SidebarDragFixture
    let window: NSWindow
    let state: BrowserNativeSidebarState
    let view: BrowserNativeSidebarNSView

    var coordinateView: NSView? { rows.compactMap(\.dragCoordinateView).first }
    var rows: [BrowserNativeSidebarRowNSView] { allViews(view).compactMap { $0 as? BrowserNativeSidebarRowNSView } }

    init(_ fixture: SidebarDragFixture, height: CGFloat = 600) {
        self.fixture = fixture
        self.state = BrowserNativeSidebarState(
            model: fixture.model,
            snapshot: fixture.model.sidebarSnapshot,
            sidebarWidth: 240,
        )
        self.view = BrowserNativeSidebarNSView(state: state, header: NSView(), footer: NSView())
        // A background test must not copy tabs when the user holds Option in another app.
        view.isCopyModifierHeld = { false }
        self.window = NSWindow(
            contentRect: CGRect(x: -10000, y: -10000, width: 240, height: height),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        let background = BrowserNativeSurface(frame: CGRect(x: 0, y: 0, width: 240, height: height))
        background.fillColor = .white
        background.strokeWidth = 0
        background.addSubview(view)
        window.contentView = background
        view.frame = CGRect(x: 0, y: 0, width: 240, height: height)
        view.appearance = NSAppearance(named: .aqua)
        view.refresh()
        view.layoutSubtreeIfNeeded()
    }

    func named(_ id: String) -> NSView? { allViews(view).first { $0.accessibilityIdentifier() == id } }
    func row(_ item: BrowserSidebarItemID) -> BrowserNativeSidebarRowNSView? {
        let id =
            switch item { case .tab(let id): "browser.sidebar.tab.\(id)"
            case .folder(let id): "browser.sidebar.folder.\(id)" }
        return named(id) as? BrowserNativeSidebarRowNSView
    }

    func begin(_ name: String) throws {
        let sourceRow = try #require(row(fixture.item(name)))
        let point = sourceRow.convert(sourceRow.bounds.center, to: sourceRow.dragCoordinateView)
        #expect(view.beginDragging(
            item: fixture.item(name),
            from: sourceRow,
            value: .init(
                startLocation: point,
                location: point,
                translation: .zero,
                predictedEndTranslation: .zero,
            ),
        ))
    }

    func move(_ point: CGPoint) { view.updateDrag(atWindowPoint: coordinateView!.convert(point, to: nil)) }
    func release(_ point: CGPoint) { view.finishDragging(atWindowPoint: coordinateView!.convert(point, to: nil)) }
    func close() { view.cancelDragging()
        window.close()
    }

    func snapshot(_ path: String) throws {
        view.layoutSubtreeIfNeeded()
        for row in rows where row.kind == .newTab {
            row.titleLabel.stringValue = "New Tab"
        }
        let surface = try #require(window.contentView)
        let bitmap = try #require(surface.bitmapImageRepForCachingDisplay(in: surface.bounds))
        surface.cacheDisplay(in: surface.bounds, to: bitmap)
        try #require(bitmap.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: path))
    }

    // MARK: Private

    private func allViews(_ view: NSView) -> [NSView] { [view] + view.subviews.flatMap(allViews) }
}

private extension CGRect {
    var center: CGPoint { CGPoint(x: midX, y: midY) }
}
