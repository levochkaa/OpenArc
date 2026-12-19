// BrowserLibrarySpaceDragTests.swift

import AppKit
import Testing

// MARK: - BrowserLibrarySpaceDragTests

/// The Library's Space cards dragged to reorder the Spaces, driven through the view's own
/// drag methods in a window that is never shown.
@Suite(.serialized)
@MainActor struct BrowserLibrarySpaceDragTests {
    @Test func theHeldCardsPlaceFollowsThePointerAndTheOthersMakeRoom() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        try h.begin("a")
        #expect(h.library.isDraggingSpace)
        #expect(h.library.spaceDragTarget == 0, "A card starts in its own place")
        #expect(h.library.spaceDropMarkerFrame?.minX == h.x(0), "Its own place is outlined from the start")
        #expect(h.ticks == 0, "Picking a card up taps nothing")

        h.move(toPlace: 2)
        #expect(h.library.spaceDragTarget == 2)
        #expect(h.xs("b", "c", "d") == [h.x(0), h.x(1), h.x(3)], "The cards between move toward where it came from")
        #expect(h.library.spaceDropMarkerFrame?.minX == h.x(2))
        #expect(h.library.spaceCardFrame(id: "a")?.midX == h.center(2).x, "The held card stays under the pointer")
        #expect(h.ticks == 1)
        #expect(h.model.spaces.map(\.id) == ["a", "b", "c", "d"], "Nothing moves in the model until the drop")

        h.move(to: CGPoint(x: h.center(2).x + 40, y: h.center(2).y + 10))
        #expect(h.library.spaceDragTarget == 2)
        #expect(h.ticks == 1, "Motion inside one place taps once")

        h.move(toPlace: 1)
        #expect(h.xs("b", "c", "d") == [h.x(0), h.x(2), h.x(3)])
        #expect(h.ticks == 2)

        // Before the first card and after the last are the end places.
        h.move(to: CGPoint(x: 2, y: 300))
        #expect(h.library.spaceDragTarget == 0)
        h.move(to: CGPoint(x: h.x(3) + 330, y: 300))
        #expect(h.library.spaceDragTarget == 3)
        #expect(h.xs("b", "c", "d") == [h.x(0), h.x(1), h.x(2)])
    }

    @Test func aPointerRestingOnAnEdgeDoesNotFlipBetweenTwoPlaces() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        try h.begin("a")
        // The first two places meet half a gap after the first card.
        let edge = h.x(0) + BrowserLibraryLayout.spaceCardWidth + BrowserLibraryLayout.spaceCardGap / 2
        h.move(to: CGPoint(x: edge + 2, y: 300))
        #expect(h.library.spaceDragTarget == 0)
        h.move(to: CGPoint(x: edge + 4, y: 300))
        #expect(h.library.spaceDragTarget == 1)
        h.move(to: CGPoint(x: edge - 2, y: 300))
        #expect(h.library.spaceDragTarget == 1)
        #expect(h.ticks == 1)
    }

    @Test func aDropMovesTheSpaceAndSavesTheOrder() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        try h.begin("a")
        h.move(toPlace: 2)
        h.release(atPlace: 2)
        #expect(h.model.spaces.map(\.id) == ["b", "c", "a", "d"])
        #expect(h.store.savedSnapshots.last?.spaces?.map(\.id) == ["b", "c", "a", "d"])
        #expect(!h.library.isDraggingSpace)
        #expect(h.library.spaceDropMarkerFrame == nil, "The outline goes with the drop")
        #expect(h.xs("b", "c", "d") == [h.x(0), h.x(1), h.x(3)], "The others already stand where they stay")

        h.library.settleSpaceDrag()
        #expect(h.xs("a", "b", "c", "d") == [h.x(2), h.x(0), h.x(1), h.x(3)])
        #expect(h.library.spaceCardOpacity(id: "a") == 1)

        h.model.undoManager.undo()
        #expect(h.model.spaces.map(\.id) == ["a", "b", "c", "d"], "The drop is one step of Undo")
    }

    @Test func aCardLetGoInItsOwnPlaceMovesNothing() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        let saves = h.store.savedSnapshots.count
        try h.begin("b")
        h.move(toPlace: 3)
        h.move(toPlace: 1)
        h.release(atPlace: 1)
        h.library.settleSpaceDrag()
        #expect(h.model.spaces.map(\.id) == ["a", "b", "c", "d"])
        #expect(h.store.savedSnapshots.count == saves)
        #expect(h.xs("a", "b", "c", "d") == [h.x(0), h.x(1), h.x(2), h.x(3)])
    }

    @Test func cancellingPutsEveryCardBack() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        let saves = h.store.savedSnapshots.count
        try h.begin("d")
        h.move(toPlace: 0)
        #expect(h.xs("a", "b", "c") == [h.x(1), h.x(2), h.x(3)])

        // Escape, a lost window or a click elsewhere all end here.
        h.library.cancelSpaceDrag()
        #expect(!h.library.isDraggingSpace)
        #expect(h.xs("a", "b", "c") == [h.x(0), h.x(1), h.x(2)], "The others go back at once")
        #expect(h.library.spaceDropMarkerFrame == nil)
        h.library.settleSpaceDrag()
        #expect(h.xs("a", "b", "c", "d") == [h.x(0), h.x(1), h.x(2), h.x(3)])
        #expect(h.model.spaces.map(\.id) == ["a", "b", "c", "d"])
        #expect(h.store.savedSnapshots.count == saves)
    }

    @Test func outsideTheStripTheCardDimsAndADropThereIsRefused() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        try h.begin("a")
        h.move(toPlace: 2)
        #expect(h.library.spaceCardOpacity(id: "a") == 1)

        // Over the column of sections, beside the strip.
        let column = CGPoint(x: -60, y: 300)
        h.move(to: column)
        #expect(h.library.spaceDragTarget == nil)
        #expect(h.library.spaceDropMarkerFrame == nil, "No place is offered there")
        #expect(h.library.spaceCardOpacity(id: "a") == BrowserLibraryLayout.spaceCardRefusedOpacity)
        #expect(h.xs("b", "c", "d") == [h.x(1), h.x(2), h.x(3)], "The others close the room they made")
        #expect((h.library.spaceCardFrame(id: "a")?.minX ?? -1) >= 0, "The held card stays inside the strip")
        let ticks = h.ticks

        // Back over the strip it is offered a place again, with a tap.
        h.move(toPlace: 2)
        #expect(h.library.spaceDragTarget == 2)
        #expect(h.library.spaceCardOpacity(id: "a") == 1)
        #expect(h.ticks == ticks + 1)

        h.move(to: column)
        h.library.finishSpaceDrag(atWindowPoint: h.library.windowPoint(inSpaceStrip: column))
        h.library.settleSpaceDrag()
        #expect(h.model.spaces.map(\.id) == ["a", "b", "c", "d"])
        #expect(h.library.spaceCardOpacity(id: "a") == 1)
        #expect(h.xs("a", "b", "c", "d") == [h.x(0), h.x(1), h.x(2), h.x(3)])
    }

    @Test func noTapsWithHapticFeedbackOff() throws {
        let h = SpaceDragHarness(haptics: false)
        defer { h.close() }
        try h.begin("a")
        h.move(toPlace: 2)
        h.move(toPlace: 1)
        #expect(h.library.spaceDragTarget == 1)
        #expect(h.ticks == 0)
    }

    @Test func aCardStillLandingCanBePickedUpAgain() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        try h.begin("a")
        h.move(toPlace: 1)
        h.release(atPlace: 1)
        #expect(h.model.spaces.map(\.id) == ["b", "a", "c", "d"])

        try h.begin("a")
        #expect(h.library.spaceDragTarget == 1, "It starts from the place it was landing in")
        h.move(toPlace: 3)
        h.release(atPlace: 3)
        h.library.settleSpaceDrag()
        #expect(h.model.spaces.map(\.id) == ["b", "c", "d", "a"])
    }

    @Test func spacesChangedUnderAHeldCardEndTheDrag() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        try h.begin("a")
        h.move(toPlace: 2)
        #expect(h.model.moveSpace(id: "d", toIndex: 0))
        h.library.refresh()
        h.library.layoutSubtreeIfNeeded()
        #expect(!h.library.isDraggingSpace)
        #expect(h.model.spaces.map(\.id) == ["d", "a", "b", "c"], "The held card moved nothing")
        #expect(h.xs("d", "a", "b", "c") == [h.x(0), h.x(1), h.x(2), h.x(3)])
    }

    @Test func aCardHeldAtTheStripsEdgeScrollsTheCards() throws {
        // Four cards need 1160 pt; this strip shows 588.
        let h = SpaceDragHarness(libraryWidth: 700)
        defer { h.close() }
        try h.begin("a")
        h.move(to: CGPoint(x: 580, y: 300))
        let place = try #require(h.library.spaceDragTarget)
        h.library.autoscrollSpaceDrag(elapsed: 0.25)
        #expect(h.scrollOffset > 0, "The cards scroll toward the edge the card is held at")
        #expect((h.library.spaceDragTarget ?? 0) >= place, "The place follows the cards under the still pointer")

        // Away from the edges nothing scrolls.
        let offset = h.scrollOffset
        h.move(to: CGPoint(x: offset + 300, y: 300))
        h.library.autoscrollSpaceDrag(elapsed: 0.25)
        #expect(h.scrollOffset == offset)
    }

    @Test func aPressThatMovesDragsTheCardAndAPlainClickOpensItsSpace() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        let card = try h.cardView("c")
        // Pressing and moving past the drag distance picks the card up; letting go opens nothing.
        try card.mouseDown(with: h.mouse(.leftMouseDown, at: h.center(2)))
        try card.mouseDragged(with: h.mouse(.leftMouseDragged, at: CGPoint(x: h.center(2).x + 30, y: h.center(2).y)))
        #expect(h.library.isDraggingSpace)
        #expect(h.library.spaceDragTarget == 2)
        h.release(atPlace: 0)
        try card.mouseUp(with: h.mouse(.leftMouseUp, at: h.center(0)))
        h.library.settleSpaceDrag()
        #expect(h.model.spaces.map(\.id) == ["c", "a", "b", "d"])
        #expect(h.model.librarySection == .spaces, "A drag opens no Space")
        #expect(h.model.selectedSpaceID == "a")

        let other = try h.cardView("b")
        try other.mouseDown(with: h.mouse(.leftMouseDown, at: h.center(2)))
        try other.mouseUp(with: h.mouse(.leftMouseUp, at: h.center(2)))
        #expect(h.model.selectedSpaceID == "b")
        #expect(h.model.librarySection == nil, "A click goes to the Space")
    }

    /// Native renders of a drag in progress, for a look at the cards making room.
    @Test func rendersOfADragInProgress() throws {
        let h = SpaceDragHarness()
        defer { h.close() }
        try h.snapshot("/tmp/openarc-space-drag-rest.png")
        try h.begin("a")
        h.move(to: CGPoint(x: h.center(2).x - 30, y: h.center(2).y + 24))
        try h.snapshot("/tmp/openarc-space-drag-held.png")
        h.move(to: CGPoint(x: -60, y: 300))
        try h.snapshot("/tmp/openarc-space-drag-refused.png")
    }
}

// MARK: - SpaceDragHarness

@MainActor private final class SpaceDragHarness {
    // MARK: Internal

    let store: InMemorySessionSnapshotStore
    let model: BrowserChromeModel
    let window: NSWindow
    let library: BrowserLibraryNSView
    private(set) var ticks = 0

    // MARK: Private

    private let stripOriginInWindow: CGPoint

    /// How far the strip is scrolled.
    var scrollOffset: CGFloat {
        library.windowPoint(inSpaceStrip: .zero).x * -1 + stripOriginInWindow.x
    }

    init(haptics: Bool = true, libraryWidth: CGFloat = 1300) {
        let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("SpaceDragHarness"))!
        let preferences = BrowserUserPreferencesStore(userDefaults: defaults)
        preferences.hapticFeedbackEnabled = haptics
        self.store = InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(
            spaces: [
                .init(id: "a", title: "Work", systemImageName: "star"),
                .init(id: "b", title: "Home", systemImageName: "book"),
                .init(id: "c", title: "Travel", systemImageName: "globe"),
                .init(id: "d", title: "Reading", systemImageName: "square.grid.2x2"),
            ],
            tabs: [
                .init(id: "t1", urlString: "https://a.example", userTitleOverride: "Roadmap", spaceID: "a"),
                .init(id: "t2", urlString: "https://b.example", userTitleOverride: "Recipes", spaceID: "b"),
                .init(id: "t3", urlString: "https://c.example", userTitleOverride: "Flights", spaceID: "c"),
                .init(id: "t4", urlString: "https://d.example", userTitleOverride: "Essays", spaceID: "d"),
            ],
        ))
        let driver = FakeBrowserTabDriver()
        self.model = BrowserChromeModel(
            tabDriver: driver, sessionSnapshotStore: store,
            sessionPreferencesStore: InMemorySessionPreferencesStore(),
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: preferences,
            extensionManager: FakeBrowserExtensionManager(), windowTitleHandler: { _ in }, allTabsClosedHandler: {},
        )
        model.handleContextReady()
        driver.flushPendingCreateEvents()
        self.window = NSWindow(
            contentRect: NSRect(x: 0, y: 0, width: libraryWidth, height: 700),
            styleMask: [.borderless],
            backing: .buffered,
            defer: true,
        )
        window.isReleasedWhenClosed = false
        self.library = BrowserLibraryNSView(model: model)
        library.frame = NSRect(x: 0, y: 0, width: libraryWidth, height: 700)
        window.contentView?.addSubview(library)
        model.openLibrary(section: .spaces)
        library.refresh()
        library.layoutSubtreeIfNeeded()
        self.stripOriginInWindow = library.windowPoint(inSpaceStrip: .zero)
        library.performSpaceDragTick = { [weak self] in self?.ticks += 1 }
    }

    /// Where the card at a place starts along the strip, and the middle of that card.
    func x(_ place: Int) -> CGFloat { BrowserLibraryLayout.spaceCardX(place: place) }
    func center(_ place: Int) -> CGPoint {
        CGPoint(x: x(place) + BrowserLibraryLayout.spaceCardWidth / 2, y: 350)
    }

    func xs(_ ids: String...) -> [CGFloat?] { ids.map { library.spaceCardFrame(id: $0)?.minX } }

    /// Picks a card up by its middle.
    func begin(_ id: String) throws {
        let frame = try #require(library.spaceCardFrame(id: id))
        let point = CGPoint(x: frame.midX, y: frame.midY)
        #expect(library.beginSpaceDrag(id: id, value: BrowserNativeDragValue(
            startLocation: point,
            location: point,
            translation: .zero,
            predictedEndTranslation: .zero,
            grabAnchor: CGPoint(x: 0.5, y: 0.5),
        )))
    }

    /// Moves the pointer to a point of the strip's document.
    func move(to point: CGPoint) { library.updateSpaceDrag(atWindowPoint: library.windowPoint(inSpaceStrip: point)) }
    func move(toPlace place: Int) { move(to: center(place)) }
    func release(atPlace place: Int) {
        library.finishSpaceDrag(atWindowPoint: library.windowPoint(inSpaceStrip: center(place)))
    }

    func cardView(_ id: String) throws -> NSView {
        let frame = try #require(library.spaceCardFrame(id: id))
        let point = library.windowPoint(inSpaceStrip: CGPoint(x: frame.midX, y: frame.midY))
        return try #require(library.hitTest(library.superview?.convert(point, from: nil) ?? point))
    }

    func mouse(_ type: NSEvent.EventType, at point: CGPoint) throws -> NSEvent {
        try #require(NSEvent.mouseEvent(
            with: type,
            location: library.windowPoint(inSpaceStrip: point),
            modifierFlags: [],
            timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: window.windowNumber,
            context: nil,
            eventNumber: 0,
            clickCount: 1,
            pressure: 1,
        ))
    }

    func snapshot(_ path: String) throws {
        library.layoutSubtreeIfNeeded()
        let bitmap = try #require(library.bitmapImageRepForCachingDisplay(in: library.bounds))
        library.cacheDisplay(in: library.bounds, to: bitmap)
        try #require(bitmap.representation(using: .png, properties: [:])).write(to: URL(fileURLWithPath: path))
    }

    func close() {
        library.settleSpaceDrag()
        window.close()
        model.discardUnsavedSessionForClosure()
        model.prepareForTermination()
    }
}
