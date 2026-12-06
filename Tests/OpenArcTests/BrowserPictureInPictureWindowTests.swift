// BrowserPictureInPictureWindowTests.swift

import AppKit
import Testing

// MARK: - BrowserPictureInPictureWindowTests

@Suite(.serialized)
@MainActor struct BrowserPictureInPictureWindowTests {
    // MARK: Internal

    @Test func aTrackpadPinchOverTheControlsResizesTheWindow() throws {
        _ = NSApplication.shared
        // Off screen: the panel follows the window and nothing shows on the Mac's display.
        let window = NSWindow(
            contentRect: NSRect(x: -20000, y: -20000, width: 320, height: 180),
            styleMask: [.borderless], backing: .buffered, defer: false,
        )
        window.isReleasedWhenClosed = false
        let controller = BrowserPictureInPictureWindowController(window: window)
        defer {
            controller.detach()
            window.close()
        }
        controller.update(BrowserPictureInPictureState(userInfo: [
            "visible": true, "naturalSize": NSValue(size: NSSize(width: 1280, height: 720)),
        ]))
        let panel = try #require(window.childWindows?.first { $0 is BrowserPictureInPicturePanel })
        let controls = try #require(panel.contentView)

        // The magnify events of a trackpad pinch, decoded by AppKit from the window
        // server's gesture events: began, ten steps of 4 %, ended.
        func send(_ phase: Int64, _ magnification: Double) throws {
            guard let event = CGEvent(source: nil) else {
                Issue.record("No event")
                return
            }
            event.type = try #require(CGEventType(rawValue: 29))
            try event.setIntegerValueField(#require(CGEventField(rawValue: 110)), value: 8)
            try event.setDoubleValueField(#require(CGEventField(rawValue: 113)), value: magnification)
            try event.setIntegerValueField(#require(CGEventField(rawValue: 132)), value: phase)
            try event.setIntegerValueField(#require(CGEventField(rawValue: 51)), value: Int64(panel.windowNumber))
            let magnify = try #require(NSEvent(cgEvent: event))
            #expect(magnify.type == .magnify)
            controls.magnify(with: magnify)
        }
        try send(1, 0)
        for _ in 0..<10 {
            try send(2, 0.04)
        }
        #expect(abs(window.frame.width - 320 * pow(1.04, 10)) < 2)
        #expect(abs(window.frame.width / window.frame.height - 16 / 9) < 0.02)
        try send(4, 0)
        #expect(abs(window.frame.width - 320 * pow(1.04, 10)) < 2)
        #expect(panel.frame == window.frame)
    }

    @Test func aPinchReachesTheControlsOfAPanelThatNeverBecomesKey() throws {
        _ = NSApplication.shared
        let screen = try #require(NSScreen.main)
        // On screen, for AppKit to find the view under the pointer, but invisible.
        let window = NSWindow(
            contentRect: NSRect(
                x: screen.visibleFrame.midX - 160,
                y: screen.visibleFrame.midY - 90,
                width: 320,
                height: 180,
            ),
            styleMask: [.borderless], backing: .buffered, defer: false,
        )
        window.isReleasedWhenClosed = false
        window.alphaValue = 0
        window.orderFrontRegardless()
        let controller = BrowserPictureInPictureWindowController(window: window)
        defer {
            controller.detach()
            window.close()
        }
        controller.update(BrowserPictureInPictureState(userInfo: [
            "visible": true, "naturalSize": NSValue(size: NSSize(width: 1280, height: 720)),
        ]))
        let panel = try #require(window.childWindows?.first { $0 is BrowserPictureInPicturePanel })
        panel.alphaValue = 0
        #expect(!panel.canBecomeKey && !panel.isKeyWindow)

        let primaryTop = try #require(NSScreen.screens.first).frame.maxY
        typealias SetWindowLocation = @convention(c) (CGEvent, CGPoint) -> Void
        let setWindowLocation = try unsafeBitCast(
            #require(dlsym(dlopen(nil, RTLD_NOW), "CGEventSetWindowLocation")),
            to: SetWindowLocation.self,
        )
        func send(_ phase: Int64, _ magnification: Double) throws {
            guard let event = CGEvent(source: nil) else {
                Issue.record("No event")
                return
            }
            event.type = try #require(CGEventType(rawValue: 29))
            event.location = CGPoint(x: window.frame.midX, y: primaryTop - window.frame.midY)
            try event.setIntegerValueField(#require(CGEventField(rawValue: 110)), value: 8)
            try event.setDoubleValueField(#require(CGEventField(rawValue: 113)), value: magnification)
            try event.setIntegerValueField(#require(CGEventField(rawValue: 132)), value: phase)
            try event.setIntegerValueField(#require(CGEventField(rawValue: 51)), value: Int64(panel.windowNumber))
            // The window server stamps where in the window an event lands; the
            // center reads the same from either corner.
            setWindowLocation(event, CGPoint(x: window.frame.width / 2, y: window.frame.height / 2))
            let magnify = try #require(NSEvent(cgEvent: event))
            #expect(panel.contentView?.bounds.contains(magnify.locationInWindow) == true, "\(magnify.locationInWindow)")
            // The window, not its first responder, picks the view under the pointer.
            panel.sendEvent(magnify)
        }
        try send(1, 0)
        for _ in 0..<5 {
            try send(2, 0.04)
        }
        #expect(abs(window.frame.width - 320 * pow(1.04, 5)) < 2)
        try send(4, 0)
    }

    @Test func theEngineStateReadsFromItsNotification() {
        let date = Date(timeIntervalSince1970: 100)
        let state = BrowserPictureInPictureState(userInfo: [
            "visible": true, "playing": true, "playPause": true, "muteControl": true, "muted": false,
            "position": 30.0, "duration": 120.0, "rate": 1.0, "volume": 0.5, "positionDate": date,
            "sourceTitle": "www.youtube.com", "naturalSize": NSValue(size: NSSize(width: 1920, height: 1080)),
        ])
        #expect(state.visible && state.playing && state.canSeek)
        #expect(state.volume == 0.5)
        #expect(state.aspectRatio.map { abs($0 - 16.0 / 9.0) < 0.001 } == true)
        #expect(state.position(at: date.addingTimeInterval(10)) == 40, "Playback carries on from the last report")
        #expect(state.position(at: date.addingTimeInterval(500)) == 120, "Never past the end")
        let unknownVolume = BrowserPictureInPictureState(userInfo: ["volume": -1.0])
        #expect(unknownVolume.volume == nil)
        let call = BrowserPictureInPictureState(userInfo: ["microphone": true, "duration": 60.0])
        #expect(call.isCall && !call.canSeek, "A call has no seek bar")
        let live = BrowserPictureInPictureState(userInfo: ["live": true, "duration": 60.0])
        #expect(!live.canSeek)
    }

    @Test func theSiteShowsAsItsHostWithoutWWW() {
        #expect(BrowserPictureInPictureState.displayHost("www.youtube.com") == "youtube.com")
        #expect(BrowserPictureInPictureState.displayHost("https://www.twitch.tv") == "twitch.tv")
        #expect(BrowserPictureInPictureState.displayHost("vimeo.com") == "vimeo.com")
        #expect(BrowserPictureInPictureState.displayHost("wwwexample.com") == "wwwexample.com")
    }

    @Test func timeShowsHoursOnlyForLongVideos() {
        #expect(BrowserPictureInPictureState.timeText(position: 5446, duration: 14399) == "1:30:46 / 3:59:59")
        #expect(BrowserPictureInPictureState.timeText(position: 65, duration: 300) == "1:05 / 5:00")
    }

    @Test func aDraggedWindowStaysOnScreenAndGivesWayPastTheEdge() {
        let screen = NSRect(x: 0, y: 0, width: 1000, height: 800)
        let size = NSSize(width: 320, height: 180)
        let inside = BrowserPictureInPictureSnapping.origin(NSPoint(x: 300, y: 300), size: size, in: screen)
        #expect(inside == NSPoint(x: 300, y: 300))
        let clamped = BrowserPictureInPictureSnapping.origin(NSPoint(x: -100, y: 900), size: size, in: screen)
        #expect(clamped == NSPoint(x: 10, y: 800 - 10 - 180))
        let banded = BrowserPictureInPictureSnapping.origin(
            NSPoint(x: -90, y: 300),
            size: size,
            in: screen,
            rubberBand: true,
        )
        #expect(abs(banded.x - (10 - 100 * 0.35)) < 0.001, "Past the edge it follows a third of the way")
    }

    @Test func aThrowLandsInTheCornerItAimsAt() {
        let screen = NSRect(x: 0, y: 0, width: 1000, height: 800)
        let frame = NSRect(x: 400, y: 300, width: 320, height: 180)
        let corners = BrowserPictureInPictureSnapping.corners(for: frame.size, in: screen)
        let topLeft = NSPoint(x: 10, y: 610)
        let bottomRight = NSPoint(x: 670, y: 10)
        #expect(corners.contains(topLeft) && corners.contains(bottomRight))
        // Toward the top left corner: up and to the left.
        let up = BrowserPictureInPictureSnapping.restingOrigin(
            for: frame,
            velocity: CGVector(dx: -800, dy: 600),
            in: screen,
        )
        #expect(up == topLeft)
        let down = BrowserPictureInPictureSnapping.restingOrigin(
            for: frame,
            velocity: CGVector(dx: 500, dy: -500),
            in: screen,
        )
        #expect(down == bottomRight)
    }

    @Test func aSlowReleaseOrAThrowAtNoCornerLeavesTheWindowWhereItIs() {
        let screen = NSRect(x: 0, y: 0, width: 1000, height: 800)
        let frame = NSRect(x: 400, y: 300, width: 320, height: 180)
        let slow = BrowserPictureInPictureSnapping.restingOrigin(
            for: frame,
            velocity: CGVector(dx: -300, dy: 0),
            in: screen,
        )
        #expect(slow == frame.origin, "Under 350 points a second it is no throw")
        // Straight down near the bottom points at no corner within 45 degrees.
        let middle = NSRect(x: 340, y: 100, width: 320, height: 180)
        let straightDown = BrowserPictureInPictureSnapping.restingOrigin(
            for: middle,
            velocity: CGVector(dx: 0, dy: -2000),
            in: screen,
        )
        #expect(straightDown == middle.origin)
        let reduced = BrowserPictureInPictureSnapping.restingOrigin(
            for: frame,
            velocity: CGVector(dx: -800, dy: 600),
            in: screen,
            reduceMotion: true,
        )
        #expect(reduced == frame.origin, "Reduce Motion turns throws off")
        let outside = NSRect(x: -50, y: 300, width: 320, height: 180)
        #expect(BrowserPictureInPictureSnapping.restingOrigin(for: outside, velocity: .zero, in: screen).x == 10)
    }

    @Test func resizingKeepsTheVideoShapeTheOppositeCornerAndTheLimits() {
        let screen = NSRect(x: 0, y: 0, width: 1600, height: 1000)
        let frame = NSRect(x: 100, y: 100, width: 320, height: 180)
        let ratio: CGFloat = 16.0 / 9.0
        let wider = BrowserPictureInPictureSnapping.resizedFrame(
            frame,
            edges: [.right, .bottom],
            by: CGVector(dx: 160, dy: 0),
            aspectRatio: ratio,
            in: screen,
        )
        #expect(wider.width == 480 && wider.height == 270)
        #expect(wider.minX == frame.minX && wider.maxY == frame.maxY, "The top left corner stays")
        let fromLeft = BrowserPictureInPictureSnapping.resizedFrame(
            frame,
            edges: [.left],
            by: CGVector(dx: -80, dy: 0),
            aspectRatio: ratio,
            in: screen,
        )
        #expect(fromLeft.maxX == frame.maxX && fromLeft.width == 400)
        let tiny = BrowserPictureInPictureSnapping.resizedFrame(
            frame,
            edges: [.right],
            by: CGVector(dx: -1000, dy: 0),
            aspectRatio: ratio,
            in: screen,
        )
        #expect(tiny.width == 224, "Never smaller than 224 wide")
        let huge = BrowserPictureInPictureSnapping.resizedFrame(
            frame,
            edges: [.right],
            by: CGVector(dx: 5000, dy: 0),
            aspectRatio: ratio,
            in: screen,
        )
        #expect(huge.width == (1600 * 0.617).rounded(), "Never wider than 0.617 of the screen")
    }

    @Test func aPinchGivesWayALittlePastTheSizeLimits() {
        let screen = NSRect(x: 0, y: 0, width: 1000, height: 800)
        let limits = BrowserPictureInPictureSnapping.widthLimits(aspectRatio: 16 / 9, in: screen)
        #expect(limits.lowerBound == 224)
        #expect(abs(limits.upperBound - 617) < 0.001, "The widest is a share of the screen")
        #expect(BrowserPictureInPictureSnapping.dampedWidth(400, limits: limits) == 400)
        #expect(abs(BrowserPictureInPictureSnapping.dampedWidth(717, limits: limits) - 627) < 0.001)
        #expect(abs(BrowserPictureInPictureSnapping.dampedWidth(124, limits: limits) - 214) < 0.001)
        let tall = BrowserPictureInPictureSnapping.widthLimits(aspectRatio: 9 / 16, in: screen)
        #expect(tall.lowerBound == 224, "A tall video is as narrow as a wide one at least")
        #expect(abs(tall.upperBound - 780 * 9 / 16) < 0.001, "and no taller than the screen")
    }

    @Test func topBarButtonsSpellOutTheirTitlesInWideWindows() {
        let overlay = BrowserPictureInPictureOverlayView(frame: NSRect(x: 0, y: 0, width: 260, height: 146))
        overlay.layoutSubtreeIfNeeded()
        #expect(buttonTitles(in: overlay).isEmpty, "A narrow window shows icons")
        overlay.setFrameSize(NSSize(width: 320, height: 180))
        overlay.layoutSubtreeIfNeeded()
        #expect(buttonTitles(in: overlay) == [
            BrowserStrings.pictureInPictureMinimize,
            BrowserStrings.pictureInPictureClose,
        ])
        // Wide enough for the titles, which are their keys in tests.
        overlay.setFrameSize(NSSize(width: 1200, height: 675))
        overlay.layoutSubtreeIfNeeded()
        #expect(buttonTitles(in: overlay) == [
            BrowserStrings.pictureInPictureBackToTab,
            BrowserStrings.pictureInPictureMinimize,
            BrowserStrings.pictureInPictureClose,
        ])
    }

    @Test func anExitIsReadOnceAndOnlyWhileFresh() {
        let now = Date()
        BrowserPictureInPictureExit.record(.minimize, now: now)
        #expect(BrowserPictureInPictureExit.take(now: now.addingTimeInterval(1)) == .minimize)
        #expect(BrowserPictureInPictureExit.take(now: now.addingTimeInterval(1)) == nil)
        BrowserPictureInPictureExit.record(.close, now: now)
        #expect(BrowserPictureInPictureExit.take(now: now.addingTimeInterval(10)) == nil)
    }

    @Test func minimizeLeavesTheVideoPlayingBehindItsMiniPlayer() {
        let (f, x) = videoInPictureInPicture()
        BrowserPictureInPictureExit.record(.minimize)
        endPictureInPicture(f, x, playing: true)
        #expect(f.model.selectedTabID == f.id("y"), "Minimize stays on the tab the user is on")
        #expect(f.model.miniPlayerItems.first.map { $0.tabID == x && $0.isPlaying } == true)
    }

    @Test func closeStaysOnTheTabEvenBeforeThePauseArrives() {
        let (f, x) = videoInPictureInPicture()
        BrowserPictureInPictureExit.record(.close)
        // The page reports the window gone before it reports the pause.
        endPictureInPicture(f, x, playing: true)
        #expect(f.model.selectedTabID == f.id("y"))
        endPictureInPicture(f, x, playing: false)
        #expect(f.model.miniPlayerItems.first.map { $0.tabID == x && !$0.isPlaying } == true)
    }

    @Test func backToTabShowsTheTabWhateverThePlayback() {
        let (f, x) = videoInPictureInPicture()
        BrowserPictureInPictureExit.record(.backToTab)
        endPictureInPicture(f, x, playing: false)
        #expect(f.model.selectedTabID == x)
    }

    // MARK: Private

    private func videoInPictureInPicture() -> (SidebarDragFixture, String) {
        BrowserPictureInPictureExit.pending = nil
        let f = SidebarDragFixture(pinned: [], temporary: ["x", "y"])
        let x = f.id("x")
        f.model.selectTab(id: x)
        var state = BrowserTabMediaState(
            isPlaying: true, audible: true, video: true, hasPreviousTrack: false, hasNextTrack: false, title: "",
        )
        f.model.handleMediaStateChange(tabID: x, state: state)
        f.model.selectTab(id: f.id("y"))
        state.inPictureInPicture = true
        f.model.handleMediaStateChange(tabID: x, state: state)
        return (f, x)
    }

    private func endPictureInPicture(_ f: SidebarDragFixture, _ x: String, playing: Bool) {
        f.model.handleMediaStateChange(tabID: x, state: BrowserTabMediaState(
            isPlaying: playing, audible: true, video: true, hasPreviousTrack: false, hasNextTrack: false, title: "",
        ))
    }

    private func buttonTitles(in view: NSView) -> [String] {
        view.subviews.flatMap { subview -> [String] in
            if let button = subview as? BrowserPictureInPictureButton {
                return button.showsTitle && !button.isHidden ? [button.accessibilityLabel() ?? ""] : []
            }
            return buttonTitles(in: subview)
        }
    }
}
