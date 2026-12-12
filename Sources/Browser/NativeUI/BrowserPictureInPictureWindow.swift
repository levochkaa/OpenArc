// BrowserPictureInPictureWindow.swift

import AppKit
import QuartzCore

// MARK: - BrowserPictureInPictureState

/// What a video's Picture in Picture window plays, as the engine posts it with
/// `OpenArcPictureInPictureStateDidChange` on the window. The engine draws the
/// video; the app draws the controls over it (see
/// `Chromium/chromium_src/chrome/browser/ui/views/overlay/video_overlay_window_native_widget_mac.mm`).
struct BrowserPictureInPictureState: Equatable {
    var visible = false
    var closed = false
    var playing = false
    var ended = false
    var playPause = false
    var playbackControls = true
    var live = false
    var muted = false
    var muteControl = false
    var previousTrack = false
    var nextTrack = false
    var skipAd = false
    var microphone = false
    var microphoneMuted = false
    var camera = false
    var cameraOn = false
    var hangUp = false
    /// The site's address stays on screen until the window has been used.
    var titleRequired = false
    /// The engine's own prompt is in the window and takes the clicks.
    var promptShown = false
    var position: Double = 0
    var duration: Double = 0
    var rate: Double = 0
    /// From 0 to 1, or nil while unknown.
    var volume: Double?
    var positionDate = Date.distantPast
    var sourceTitle = ""
    var favicon: NSImage?
    var naturalSize = NSSize.zero

    /// The video's width over its height, once known.
    var aspectRatio: CGFloat? {
        naturalSize.width > 0 && naturalSize.height > 0 ? naturalSize.width / naturalSize.height : nil
    }

    var isCall: Bool { microphone || camera || hangUp }
    var canSeek: Bool { !live && duration > 0 && !isCall }

    init() {}

    init(userInfo: [AnyHashable: Any]) {
        func flag(_ key: String) -> Bool { (userInfo[key] as? NSNumber)?.boolValue ?? false }
        func number(_ key: String) -> Double { (userInfo[key] as? NSNumber)?.doubleValue ?? 0 }
        self.visible = flag("visible")
        self.closed = flag("closed")
        self.playing = flag("playing")
        self.ended = flag("ended")
        self.playPause = flag("playPause")
        self.playbackControls = (userInfo["playbackControls"] as? NSNumber)?.boolValue ?? true
        self.live = flag("live")
        self.muted = flag("muted")
        self.muteControl = flag("muteControl")
        self.previousTrack = flag("previousTrack")
        self.nextTrack = flag("nextTrack")
        self.skipAd = flag("skipAd")
        self.microphone = flag("microphone")
        self.microphoneMuted = flag("microphoneMuted")
        self.camera = flag("camera")
        self.cameraOn = flag("cameraOn")
        self.hangUp = flag("hangUp")
        self.titleRequired = flag("titleRequired")
        self.promptShown = flag("promptShown")
        self.position = number("position")
        self.duration = number("duration")
        self.rate = number("rate")
        let volume = number("volume")
        self.volume = userInfo["volume"] == nil || volume < 0 ? nil : min(volume, 1)
        self.positionDate = userInfo["positionDate"] as? Date ?? Date()
        self.sourceTitle = userInfo["sourceTitle"] as? String ?? ""
        self.favicon = userInfo["favicon"] as? NSImage
        self.naturalSize = (userInfo["naturalSize"] as? NSValue)?.sizeValue ?? .zero
    }

    /// The site as the bar shows it: its host without `www.`.
    static func displayHost(_ sourceTitle: String) -> String {
        var host = sourceTitle.trimmingCharacters(in: .whitespaces)
        if let url = URL(string: host), let urlHost = url.host(percentEncoded: false), url.scheme != nil {
            host = urlHost
        }
        if host.lowercased().hasPrefix("www.") {
            host.removeFirst(4)
        }
        return host
    }

    /// `1:30:46 / 3:59:59`, or minutes and seconds under an hour.
    static func timeText(position: Double, duration: Double) -> String {
        let showsHours = duration >= 3600
        return "\(clock(position, showsHours: showsHours)) / \(clock(duration, showsHours: showsHours))"
    }

    static func clock(_ seconds: Double, showsHours: Bool) -> String {
        let total = Int(max(seconds, 0).rounded(.down))
        let hours = total / 3600
        let minutes = total / 60 % 60
        let rest = total % 60
        return showsHours
            ? String(format: "%d:%02d:%02d", hours, minutes, rest)
            : String(format: "%d:%02d", total / 60, rest)
    }

    static func == (lhs: Self, rhs: Self) -> Bool {
        lhs.visible == rhs.visible && lhs.closed == rhs.closed && lhs.playing == rhs.playing
            && lhs.ended == rhs.ended && lhs.playPause == rhs.playPause
            && lhs.playbackControls == rhs.playbackControls && lhs.live == rhs.live && lhs.muted == rhs.muted
            && lhs.muteControl == rhs.muteControl && lhs.previousTrack == rhs.previousTrack
            && lhs.nextTrack == rhs.nextTrack && lhs.skipAd == rhs.skipAd && lhs.microphone == rhs.microphone
            && lhs.microphoneMuted == rhs.microphoneMuted && lhs.camera == rhs.camera
            && lhs.cameraOn == rhs.cameraOn && lhs.hangUp == rhs.hangUp && lhs.titleRequired == rhs.titleRequired
            && lhs.promptShown == rhs.promptShown && lhs.position == rhs.position && lhs.duration == rhs.duration
            && lhs.rate == rhs.rate && lhs.volume == rhs.volume && lhs.positionDate == rhs.positionDate
            && lhs.sourceTitle == rhs.sourceTitle && lhs.favicon === rhs.favicon
            && lhs.naturalSize == rhs.naturalSize
    }

    /// Where playback is at `date`, carried on from the last report.
    func position(at date: Date) -> Double {
        guard canSeek else { return 0 }
        let elapsed = playing ? max(0, date.timeIntervalSince(positionDate)) * max(rate, 0) : 0
        return min(max(position + elapsed, 0), duration)
    }
}

// MARK: - BrowserPictureInPictureCommand

/// What the controls ask of the engine, posted as `OpenArcPictureInPictureCommand`.
enum BrowserPictureInPictureCommand: String {
    /// The app draws the controls; the engine hides its own.
    case attach
    case refresh
    case playPause
    case seekBy
    case seekTo
    case previousTrack
    case nextTrack
    case skipAd
    case toggleMicrophone
    case toggleCamera
    case hangUp
    case toggleMute
    case setVolume
    case backToTab
    case minimize
    case close
}

// MARK: - BrowserPictureInPictureExit

/// How the user left the window, which the tab's model reads when the page
/// reports the video out of Picture in Picture: back to the tab shows it;
/// minimize leaves it playing behind its mini player; close pauses it there.
enum BrowserPictureInPictureExit: Equatable {
    case backToTab
    case minimize
    case close

    /// The page reports the end within this time of the press.
    static let lifetime: TimeInterval = 5

    @MainActor static var pending: (exit: Self, date: Date)?

    @MainActor static func record(_ exit: Self, now: Date = Date()) {
        pending = (exit, now)
    }

    /// The exit pressed lately, which only one ending reads.
    @MainActor static func take(now: Date = Date()) -> Self? {
        defer { pending = nil }
        guard let pending, now.timeIntervalSince(pending.date) < lifetime else { return nil }
        return pending.exit
    }
}

// MARK: - BrowserPictureInPictureWindows

/// Finds each Picture in Picture window by its first state and puts the
/// app's controls over it.
@MainActor final class BrowserPictureInPictureWindows: NSObject {
    // MARK: Internal

    static let shared = BrowserPictureInPictureWindows()
    static let stateNotification = Notification.Name("OpenArcPictureInPictureStateDidChange")
    static let commandNotification = Notification.Name("OpenArcPictureInPictureCommand")

    // MARK: Private

    private var isStarted = false
    private var controllers = [ObjectIdentifier: BrowserPictureInPictureWindowController]()

    func start() {
        guard !isStarted else { return }
        isStarted = true
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(stateDidChange(_:)),
            name: Self.stateNotification,
            object: nil,
        )
    }

    @objc private func stateDidChange(_ notification: Notification) {
        guard let window = notification.object as? NSWindow else { return }
        let state = BrowserPictureInPictureState(userInfo: notification.userInfo ?? [:])
        let key = ObjectIdentifier(window)
        controllers = controllers.filter { $0.value.window != nil }
        if state.closed {
            controllers.removeValue(forKey: key)?.detach()
            return
        }
        if let controller = controllers[key] {
            controller.update(state)
        } else {
            let controller = BrowserPictureInPictureWindowController(window: window)
            controllers[key] = controller
            controller.update(state)
        }
    }
}

// MARK: - BrowserPictureInPictureWindowController

/// One window's controls: a clear panel over the engine's window, which draws
/// the video. It sends the presses to the engine, moves the window under a
/// drag, throws it into a corner, and resizes it from its edges.
@MainActor final class BrowserPictureInPictureWindowController: NSObject {
    // MARK: Internal

    weak var window: NSWindow?

    // MARK: Private

    private let overlay: BrowserPictureInPictureOverlayView
    private let panel: BrowserPictureInPicturePanel
    private var state = BrowserPictureInPictureState()
    private let motion = BrowserPictureInPictureMotion()
    private var gestureStartFrame = NSRect.zero
    private var gestureStartMouse = NSPoint.zero
    private var dragSamples = [(time: TimeInterval, point: NSPoint)]()
    /// Where in the window a pinch or a Command-scroll holds still, as shares of its size.
    private var gestureAnchor = CGPoint(x: 0.5, y: 0.5)
    private var pinchWasPastLimit = false
    private var scrollOffset = CGVector.zero
    private var lastScrollResize: TimeInterval = 0

    private var aspectRatio: CGFloat {
        state.aspectRatio ?? (window.map { $0.frame.width / max($0.frame.height, 1) } ?? 16 / 9)
    }

    init(window: NSWindow) {
        self.window = window
        self.overlay = BrowserPictureInPictureOverlayView()
        self.panel = BrowserPictureInPicturePanel(frame: window.frame)
        super.init()
        panel.contentView = overlay
        overlay.onCommand = { [weak self] command, value in self?.send(command, value: value) }
        overlay.onDrag = { [weak self] phase, point, time in self?.drag(phase, at: point, time: time) }
        overlay.onResize = { [weak self] phase, edges, point in self?.resize(phase, edges: edges, at: point) }
        overlay.onPinch = { [weak self] phase, scale, point in self?.pinch(phase, scale: scale, at: point) }
        overlay.onScroll = { [weak self] event, point in self?.scroll(event, at: point) }
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(windowDidChangeFrame(_:)),
            name: NSWindow.didResizeNotification,
            object: window,
        )
        NotificationCenter.default.addObserver(
            self,
            selector: #selector(windowDidChangeFrame(_:)),
            name: NSWindow.didMoveNotification,
            object: window,
        )
        roundCorners()
        send(.attach)
    }

    private static func visibleFrame(for window: NSWindow) -> NSRect {
        (window.screen ?? NSScreen.main)?.visibleFrame ?? window.frame
    }

    private static func anchor(of point: NSPoint, in frame: NSRect) -> CGPoint {
        CGPoint(
            x: min(max((point.x - frame.minX) / max(frame.width, 1), 0), 1),
            y: min(max((point.y - frame.minY) / max(frame.height, 1), 0), 1),
        )
    }

    /// A window `width` wide with `anchor` of it at `point`.
    private static func frame(width: CGFloat, ratio: CGFloat, anchor: CGPoint, at point: NSPoint) -> NSRect {
        let height = width / max(ratio, 0.1)
        return NSRect(x: point.x - anchor.x * width, y: point.y - anchor.y * height, width: width, height: height)
    }

    func update(_ state: BrowserPictureInPictureState) {
        let appeared = state.visible && !self.state.visible
        self.state = state
        overlay.state = state
        // The engine's own prompt is in the window: the panel steps aside for it.
        let showsPanel = state.visible && !state.promptShown
        if showsPanel {
            showPanel()
        } else {
            hidePanel()
        }
        if appeared {
            roundCorners()
            overlay.showControlsBriefly()
            send(.refresh)
        }
    }

    func detach() {
        motion.cancel()
        hidePanel()
        NotificationCenter.default.removeObserver(self)
    }

    /// The window takes the same rounded corners as the controls over it.
    private func roundCorners() {
        guard let layer = window?.contentView?.layer else { return }
        layer.cornerRadius = BrowserPictureInPictureOverlayView.cornerRadius
        layer.cornerCurve = .continuous
        layer.masksToBounds = true
        window?.invalidateShadow()
    }

    private func showPanel() {
        guard let window else { return }
        panel.level = window.level
        panel.setFrame(window.frame, display: false)
        if panel.parent == nil {
            window.addChildWindow(panel, ordered: .above)
        }
        panel.orderFront(nil)
    }

    private func hidePanel() {
        panel.parent?.removeChildWindow(panel)
        panel.orderOut(nil)
    }

    @objc private func windowDidChangeFrame(_: Notification) {
        guard let window, panel.parent != nil, panel.frame != window.frame else { return }
        panel.setFrame(window.frame, display: true)
    }

    private func send(_ command: BrowserPictureInPictureCommand, value: Double? = nil) {
        guard let window else { return }
        switch command {
        case .backToTab: BrowserPictureInPictureExit.record(.backToTab)
        case .minimize: BrowserPictureInPictureExit.record(.minimize)
        case .close: BrowserPictureInPictureExit.record(.close)
        default: break
        }
        var info: [String: Any] = ["command": command.rawValue]
        if let value {
            info["value"] = value
        }
        NotificationCenter.default.post(
            name: BrowserPictureInPictureWindows.commandNotification,
            object: window,
            userInfo: info,
        )
    }

    private func drag(
        _ phase: BrowserPictureInPictureOverlayView.GesturePhase,
        at mouse: NSPoint,
        time now: TimeInterval,
    ) {
        guard let window else { return }
        let visible = Self.visibleFrame(for: window)
        switch phase {
        case .began:
            motion.cancel()
            gestureStartFrame = window.frame
            gestureStartMouse = mouse
            dragSamples = [(now, mouse)]
        case .moved:
            let origin = NSPoint(
                x: gestureStartFrame.minX + mouse.x - gestureStartMouse.x,
                y: gestureStartFrame.minY + mouse.y - gestureStartMouse.y,
            )
            window.setFrameOrigin(BrowserPictureInPictureSnapping.origin(
                origin,
                size: window.frame.size,
                in: visible,
                rubberBand: true,
            ))
            dragSamples.append((now, mouse))
            dragSamples.removeAll { now - $0.time > BrowserPictureInPictureSnapping.velocityWindow }
        case .ended:
            dragSamples.append((now, mouse))
            dragSamples.removeAll { now - $0.time > BrowserPictureInPictureSnapping.velocityWindow }
            let velocity = BrowserPictureInPictureSnapping.velocity(of: dragSamples)
            let target = BrowserPictureInPictureSnapping.restingOrigin(
                for: window.frame,
                velocity: velocity,
                in: visible,
                reduceMotion: NSWorkspace.shared.accessibilityDisplayShouldReduceMotion,
            )
            guard target != window.frame.origin else { return }
            motion.start(from: window.frame.origin, to: target, velocity: velocity) { [weak window] origin in
                window?.setFrameOrigin(origin)
            }
        }
    }

    /// A pinch scales the window around the pointer; past its smallest or largest size
    /// it gives way a little, with a tap, and settles back when the fingers lift.
    private func pinch(_ phase: BrowserPictureInPictureOverlayView.GesturePhase, scale: CGFloat, at point: NSPoint) {
        guard let window else { return }
        let visible = Self.visibleFrame(for: window)
        switch phase {
        case .began:
            motion.cancel()
            gestureStartFrame = window.frame
            gestureAnchor = Self.anchor(of: point, in: window.frame)
            pinchWasPastLimit = false
        case .moved:
            let limits = BrowserPictureInPictureSnapping.widthLimits(aspectRatio: aspectRatio, in: visible)
            let wanted = gestureStartFrame.width * scale
            let isPastLimit = wanted < limits.lowerBound || wanted > limits.upperBound
            if isPastLimit, !pinchWasPastLimit {
                NSHapticFeedbackManager.defaultPerformer.perform(.alignment, performanceTime: .now)
            }
            pinchWasPastLimit = isPastLimit
            let width = BrowserPictureInPictureSnapping.dampedWidth(wanted, limits: limits)
            window.setFrame(
                Self.frame(width: width, ratio: aspectRatio, anchor: gestureAnchor, at: point),
                display: true,
            )
        case .ended:
            let limits = BrowserPictureInPictureSnapping.widthLimits(aspectRatio: aspectRatio, in: visible)
            let width = min(max(window.frame.width, limits.lowerBound), limits.upperBound).rounded()
            var frame = Self.frame(width: width, ratio: aspectRatio, anchor: gestureAnchor, at: point)
            frame.origin = BrowserPictureInPictureSnapping.origin(frame.origin, size: frame.size, in: visible)
            if frame != window.frame {
                window.setFrame(
                    frame,
                    display: true,
                    animate: !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion,
                )
            }
        }
    }

    /// Two fingers move the window and can throw it into a corner, as a drag does;
    /// Command with a scroll resizes it a step at a time around the pointer.
    private func scroll(_ event: NSEvent, at point: NSPoint) {
        guard let window else { return }
        if event.modifierFlags.contains(.command) {
            let now = event.timestamp
            let delta = event.scrollingDeltaY
            guard delta != 0, event.momentumPhase.isEmpty, now - lastScrollResize >= 0.05 else { return }
            lastScrollResize = now
            motion.cancel()
            let visible = Self.visibleFrame(for: window)
            let limits = BrowserPictureInPictureSnapping.widthLimits(aspectRatio: aspectRatio, in: visible)
            let width = min(max(window.frame.width * (delta > 0 ? 1.1 : 0.9), limits.lowerBound), limits.upperBound)
            var frame = Self.frame(
                width: width.rounded(),
                ratio: aspectRatio,
                anchor: Self.anchor(of: point, in: window.frame),
                at: point,
            )
            frame.origin = BrowserPictureInPictureSnapping.origin(frame.origin, size: frame.size, in: visible)
            window.setFrame(frame, display: true)
            return
        }
        // Momentum after the fingers lift is the throw, already under way.
        guard event.momentumPhase.isEmpty, event.hasPreciseScrollingDeltas else { return }
        // The window follows the fingers, whichever way scrolling is set.
        let sign: CGFloat = event.isDirectionInvertedFromDevice ? 1 : -1
        let time = event.timestamp
        switch event.phase {
        case .began, .mayBegin:
            guard event.phase == .began else { return }
            scrollOffset = .zero
            NSCursor.setHiddenUntilMouseMoves(true)
            drag(.began, at: .zero, time: time)
            scrollOffset.dx += sign * event.scrollingDeltaX
            scrollOffset.dy -= sign * event.scrollingDeltaY
            drag(.moved, at: NSPoint(x: scrollOffset.dx, y: scrollOffset.dy), time: time)
        case .changed:
            scrollOffset.dx += sign * event.scrollingDeltaX
            scrollOffset.dy -= sign * event.scrollingDeltaY
            drag(.moved, at: NSPoint(x: scrollOffset.dx, y: scrollOffset.dy), time: time)
        case .cancelled, .ended:
            drag(.ended, at: NSPoint(x: scrollOffset.dx, y: scrollOffset.dy), time: time)
        default:
            break
        }
    }

    private func resize(
        _ phase: BrowserPictureInPictureOverlayView.GesturePhase,
        edges: BrowserPictureInPictureEdges,
        at mouse: NSPoint,
    ) {
        guard let window else { return }
        switch phase {
        case .began:
            motion.cancel()
            gestureStartFrame = window.frame
            gestureStartMouse = mouse
        case .ended, .moved:
            let frame = BrowserPictureInPictureSnapping.resizedFrame(
                gestureStartFrame,
                edges: edges,
                by: CGVector(dx: mouse.x - gestureStartMouse.x, dy: mouse.y - gestureStartMouse.y),
                aspectRatio: state.aspectRatio ?? gestureStartFrame.width / max(gestureStartFrame.height, 1),
                in: Self.visibleFrame(for: window),
            )
            window.setFrame(frame, display: true)
        }
    }
}

// MARK: - BrowserPictureInPicturePanel

/// The clear window that holds the controls over the video. It never takes
/// the keyboard or activates the app, and rides along with the video's window.
final class BrowserPictureInPicturePanel: NSPanel {
    // MARK: Internal

    override var canBecomeKey: Bool { false }
    override var canBecomeMain: Bool { false }

    init(frame: NSRect) {
        super.init(contentRect: frame, styleMask: [.borderless, .nonactivatingPanel], backing: .buffered, defer: true)
        isOpaque = false
        backgroundColor = .clear
        hasShadow = false
        hidesOnDeactivate = false
        isReleasedWhenClosed = false
        acceptsMouseMovedEvents = true
        becomesKeyOnlyIfNeeded = true
        collectionBehavior = [.canJoinAllSpaces, .fullScreenAuxiliary, .ignoresCycle]
        title = BrowserStrings.pictureInPictureTitle
    }
}

// MARK: - BrowserPictureInPictureEdges

/// The edges a resize moves.
struct BrowserPictureInPictureEdges: OptionSet, Hashable {
    static let left = Self(rawValue: 1)
    static let right = Self(rawValue: 2)
    static let top = Self(rawValue: 4)
    static let bottom = Self(rawValue: 8)

    let rawValue: Int
}

// MARK: - BrowserPictureInPictureSnapping

/// Where the window goes: it follows a drag inside the screen, giving way at
/// the edges, and a throw carries it into the corner it was thrown toward.
/// A window let go without a throw stays where it is.
enum BrowserPictureInPictureSnapping {
    /// The gap between the window and the screen's edges.
    static let margin: CGFloat = 10
    /// Past the screen's edge, the window follows this share of the pointer.
    static let rubberBand: CGFloat = 0.35
    /// A release at least this fast, in points per second, is a throw.
    static let throwSpeed: CGFloat = 350
    /// A throw goes to a corner within this angle of its direction.
    static let throwAngle: CGFloat = .pi / 4
    /// Release speed measured over the last moments of the drag.
    static let velocityWindow: TimeInterval = 0.08
    /// The smallest window, before it takes the video's shape.
    static let minimumSize = NSSize(width: 224, height: 126)
    /// The widest window, as a share of the screen's width.
    static let maximumWidthShare: CGFloat = 0.617

    /// Past a limit a pinch moves the window this share of the way.
    static let pinchGive: CGFloat = 0.1

    static func velocity(of samples: [(time: TimeInterval, point: NSPoint)]) -> CGVector {
        guard let first = samples.first, let last = samples.last, last.time - first.time > 0.005 else {
            return .zero
        }
        let elapsed = last.time - first.time
        return CGVector(dx: (last.point.x - first.point.x) / elapsed, dy: (last.point.y - first.point.y) / elapsed)
    }

    /// The origin of a window of `size` kept inside the screen; with
    /// `rubberBand`, a window pushed past the edge follows part of the way.
    static func origin(_ origin: NSPoint, size: NSSize, in visible: NSRect, rubberBand: Bool = false) -> NSPoint {
        let bounds = visible.insetBy(dx: margin, dy: margin)
        func clamp(_ value: CGFloat, _ low: CGFloat, _ high: CGFloat) -> CGFloat {
            let high = max(low, high)
            if value < low {
                return rubberBand ? low - (low - value) * Self.rubberBand : low
            }
            if value > high {
                return rubberBand ? high + (value - high) * Self.rubberBand : high
            }
            return value
        }
        return NSPoint(
            x: clamp(origin.x, bounds.minX, bounds.maxX - size.width),
            y: clamp(origin.y, bounds.minY, bounds.maxY - size.height),
        )
    }

    static func corners(for size: NSSize, in visible: NSRect) -> [NSPoint] {
        let bounds = visible.insetBy(dx: margin, dy: margin)
        let right = max(bounds.minX, bounds.maxX - size.width)
        let top = max(bounds.minY, bounds.maxY - size.height)
        return [
            NSPoint(x: bounds.minX, y: top), NSPoint(x: right, y: top),
            NSPoint(x: bounds.minX, y: bounds.minY), NSPoint(x: right, y: bounds.minY),
        ]
    }

    /// Where a window let go at `frame` with `velocity` comes to rest.
    static func restingOrigin(
        for frame: NSRect,
        velocity: CGVector,
        in visible: NSRect,
        reduceMotion: Bool = false,
    ) -> NSPoint {
        let resting = origin(frame.origin, size: frame.size, in: visible)
        let speed = hypot(velocity.dx, velocity.dy)
        guard !reduceMotion, speed > throwSpeed else { return resting }
        let direction = atan2(velocity.dy, velocity.dx)
        let candidates = corners(for: frame.size, in: visible).compactMap { corner -> (NSPoint, CGFloat)? in
            let dx = corner.x - frame.minX
            let dy = corner.y - frame.minY
            guard hypot(dx, dy) > 1 else { return nil }
            var angle = abs(atan2(dy, dx) - direction)
            if angle > .pi {
                angle = 2 * .pi - angle
            }
            return angle < throwAngle ? (corner, angle) : nil
        }
        return candidates.min { $0.1 < $1.1 }?.0 ?? resting
    }

    /// The narrowest and widest the window can be for a video of `aspectRatio`.
    static func widthLimits(aspectRatio: CGFloat, in visible: NSRect) -> ClosedRange<CGFloat> {
        let ratio = max(aspectRatio, 0.1)
        let minimumWidth = max(minimumSize.width, minimumSize.height * ratio)
        let maximumWidth = max(
            minimumWidth,
            min(visible.width * maximumWidthShare, (visible.height - 2 * margin) * ratio),
        )
        return minimumWidth...maximumWidth
    }

    static func dampedWidth(_ width: CGFloat, limits: ClosedRange<CGFloat>) -> CGFloat {
        if width < limits.lowerBound {
            return limits.lowerBound - (limits.lowerBound - width) * pinchGive
        }
        if width > limits.upperBound {
            return limits.upperBound + (width - limits.upperBound) * pinchGive
        }
        return width
    }

    /// A window resized from `edges` by `delta`, keeping the video's shape,
    /// the opposite edges, and the size limits.
    static func resizedFrame(
        _ frame: NSRect,
        edges: BrowserPictureInPictureEdges,
        by delta: CGVector,
        aspectRatio: CGFloat,
        in visible: NSRect,
    ) -> NSRect {
        let ratio = max(aspectRatio, 0.1)
        var widthChange: CGFloat = 0
        if edges.contains(.left) {
            widthChange = -delta.dx
        } else if edges.contains(.right) {
            widthChange = delta.dx
        }
        var heightChange: CGFloat = 0
        if edges.contains(.top) {
            heightChange = delta.dy
        } else if edges.contains(.bottom) {
            heightChange = -delta.dy
        }
        // A corner follows whichever side moved more; an edge follows its own.
        let width: CGFloat =
            if edges.isDisjoint(with: [.left, .right]) {
                frame.width + heightChange * ratio
            } else if edges.isDisjoint(with: [.top, .bottom]) {
                frame.width + widthChange
            } else {
                frame.width + max(widthChange, heightChange * ratio)
            }
        let limits = widthLimits(aspectRatio: ratio, in: visible)
        let newWidth = min(max(width, limits.lowerBound), limits.upperBound).rounded()
        let newHeight = (newWidth / ratio).rounded()
        let x = edges.contains(.left) ? frame.maxX - newWidth : frame.minX
        let y = edges.contains(.bottom) ? frame.maxY - newHeight : frame.minY
        return NSRect(x: x, y: y, width: newWidth, height: newHeight)
    }
}

// MARK: - BrowserPictureInPictureMotion

/// Carries a let-go window to where it rests on a spring that starts at the
/// speed of the throw.
@MainActor final class BrowserPictureInPictureMotion {
    // MARK: Internal

    static let response = 0.9
    static let damping = 0.9

    // MARK: Private

    private var timer: Timer?

    isolated deinit { timer?.invalidate() }

    func cancel() {
        timer?.invalidate()
        timer = nil
    }

    func start(
        from origin: NSPoint,
        to target: NSPoint,
        velocity: CGVector,
        update: @escaping @MainActor (NSPoint) -> Void,
    ) {
        cancel()
        guard !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion else {
            update(target)
            return
        }
        var position = origin
        var speed = velocity
        var last = CACurrentMediaTime()
        let omega = 2 * Double.pi / Self.response
        let stiffness = omega * omega
        let friction = 2 * Self.damping * omega
        let timer = Timer(timeInterval: 1 / 120, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated {
                guard let self else { return }
                let now = CACurrentMediaTime()
                var remaining = min(now - last, 1 / 20)
                last = now
                // Small steps keep the spring stable at any frame rate.
                while remaining > 0 {
                    let step = min(remaining, 1 / 240)
                    remaining -= step
                    speed.dx += (-stiffness * (position.x - target.x) - friction * speed.dx) * step
                    speed.dy += (-stiffness * (position.y - target.y) - friction * speed.dy) * step
                    position.x += speed.dx * step
                    position.y += speed.dy * step
                }
                let settled = hypot(position.x - target.x, position.y - target.y) < 0.5
                    && hypot(speed.dx, speed.dy) < 8
                update(settled ? target : NSPoint(x: position.x.rounded(), y: position.y.rounded()))
                if settled {
                    self.cancel()
                }
            }
        }
        self.timer = timer
        RunLoop.main.add(timer, forMode: .common)
    }
}

// MARK: - BrowserPictureInPictureOverlayView

/// The controls over the video. The top bar goes back to the tab (the arrow
/// and the site's name), minimizes the window into the tab's mini player, and
/// closes it, pausing the video. The middle plays and pauses and moves 10
/// seconds either way; the bottom shows the time, a seek bar and the sound.
/// A wide window spells the top bar's buttons out.
final class BrowserPictureInPictureOverlayView: NSView {
    // MARK: Internal

    enum GesturePhase { case began, moved, ended }

    /// Minimize and Close spell out their titles from this window width,
    /// Back to Tab from the wider one.
    static let labeledWidth: CGFloat = 280
    static let labeledBackWidth: CGFloat = 400
    /// Narrower windows get tighter insets.
    static let compactWidth: CGFloat = 280
    /// Controls hide this long after the pointer stops while the video plays.
    static let idleHideDelay: TimeInterval = 3
    static let fadeDuration: TimeInterval = 0.2
    static let cornerRadius: CGFloat = 6
    /// The band along the edges that resizes the window.
    static let resizeBand: CGFloat = 6

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    var onCommand: (BrowserPictureInPictureCommand, Double?) -> Void = { _, _ in }
    /// A drag of the window, with the pointer in screen coordinates.
    var onDrag: (GesturePhase, NSPoint, TimeInterval) -> Void = { _, _, _ in }
    /// A resize from the edges, with the pointer in screen coordinates.
    var onResize: (GesturePhase, BrowserPictureInPictureEdges, NSPoint) -> Void = { _, _, _ in }
    /// A pinch: the window's scale since it began, around the pointer in screen coordinates.
    var onPinch: (GesturePhase, CGFloat, NSPoint) -> Void = { _, _, _ in }
    /// A scroll over the window: two fingers move it, Command and the wheel resize it.
    var onScroll: (NSEvent, NSPoint) -> Void = { _, _ in }

    var state = BrowserPictureInPictureState() {
        didSet {
            guard state != oldValue else { return }
            applyState()
        }
    }

    private(set) var controlsShown = false

    // MARK: Private

    private var trackingArea: NSTrackingArea?
    private var isPointerInside = false
    private var isDragging = false
    private var dragStartPoint: NSPoint?
    private var resizeEdges: BrowserPictureInPictureEdges = []
    private var pinchScale: CGFloat = 1
    private var idleHide: DispatchWorkItem?
    private var clock: Timer?

    private let dim = CALayer()
    private let topBar = BrowserPictureInPictureLayer()
    private let controls = BrowserPictureInPictureLayer()

    private let backButton = BrowserPictureInPictureButton(
        symbol: "arrow.up.left",
        title: BrowserStrings.pictureInPictureBackToTab,
    )
    private let minimizeButton = BrowserPictureInPictureButton(
        symbol: "minus",
        title: BrowserStrings.pictureInPictureMinimize,
    )
    private let closeButton = BrowserPictureInPictureButton(
        symbol: "xmark",
        title: BrowserStrings.pictureInPictureClose,
    )
    private let siteButton = BrowserPictureInPictureSiteButton()

    private let replayButton = BrowserPictureInPictureButton(
        symbol: "gobackward.10",
        title: BrowserStrings.pictureInPictureReplay10,
        style: .plain(size: 36, pointSize: 20),
    )
    private let playButton = BrowserPictureInPictureButton(
        symbol: "pause.fill",
        title: BrowserStrings.miniPlayerPause,
        style: .round(size: 48, pointSize: 22),
    )
    private let forwardButton = BrowserPictureInPictureButton(
        symbol: "goforward.10",
        title: BrowserStrings.pictureInPictureForward10,
        style: .plain(size: 36, pointSize: 20),
    )
    private let previousButton = BrowserPictureInPictureButton(
        symbol: "backward.end.fill",
        title: BrowserStrings.miniPlayerPreviousTrack,
        style: .plain(size: 32, pointSize: 15),
    )
    private let nextButton = BrowserPictureInPictureButton(
        symbol: "forward.end.fill",
        title: BrowserStrings.miniPlayerNextTrack,
        style: .plain(size: 32, pointSize: 15),
    )
    private let microphoneButton = BrowserPictureInPictureButton(
        symbol: "mic.fill",
        title: BrowserStrings.miniPlayerMuteMicrophone,
        style: .round(size: 40, pointSize: 17),
    )
    private let cameraButton = BrowserPictureInPictureButton(
        symbol: "video.fill",
        title: BrowserStrings.miniPlayerTurnOffCamera,
        style: .round(size: 40, pointSize: 17),
    )
    private let hangUpButton = BrowserPictureInPictureButton(
        symbol: "phone.down.fill",
        title: BrowserStrings.pictureInPictureLeaveCall,
        style: .round(size: 48, pointSize: 20),
    )
    private let skipAdButton = BrowserPictureInPictureButton(
        symbol: "forward.fill",
        title: BrowserStrings.pictureInPictureSkipAd,
        style: .bar,
    )
    private let muteButton = BrowserPictureInPictureButton(
        symbol: "speaker.wave.2.fill",
        title: BrowserStrings.pictureInPictureMute,
        style: .plain(size: 28, pointSize: 14),
    )
    private let volumeSlider = BrowserPictureInPictureSlider(height: 20)
    private let progress = BrowserPictureInPictureSlider(height: 20)
    private let timeLabel = NSTextField(labelWithString: "")

    private var lastSeekTime: CFTimeInterval = 0

    private var isShowingResizeCursor = false

    private var lastEventTime: TimeInterval = 0

    private var isPointerOverControl: Bool {
        guard let window, isPointerInside else { return false }
        let point = convert(window.mouseLocationOutsideOfEventStream, from: nil)
        return [backButton, siteButton, minimizeButton, closeButton]
            .contains { !$0.isHidden && $0.frame.contains(point) }
            || controls.subviews.contains { !$0.isHidden && $0.frame.contains(point) }
    }

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        setUpViews()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .group }

    override func accessibilityChildren() -> [Any]? {
        guard !state.promptShown else { return [] }
        return ([backButton, siteButton, minimizeButton, closeButton] + controls.subviews)
            .filter { !$0.isHidden && $0 !== timeLabel }
    }

    override func hitTest(_ point: NSPoint) -> NSView? {
        // The engine's own prompt keeps its clicks.
        guard !state.promptShown else { return nil }
        return super.hitTest(point)
    }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingArea {
            removeTrackingArea(trackingArea)
        }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .mouseMoved, .activeAlways, .inVisibleRect],
            owner: self,
        )
        addTrackingArea(area)
        trackingArea = area
    }

    override func mouseEntered(with _: NSEvent) {
        isPointerInside = true
        pointerMoved()
    }

    override func mouseMoved(with event: NSEvent) {
        isPointerInside = true
        pointerMoved()
        updateResizeCursor(edges(at: convert(event.locationInWindow, from: nil)))
    }

    override func mouseExited(with _: NSEvent) {
        isPointerInside = false
        if !resizeEdges.isEmpty || isShowingResizeCursor {
            updateResizeCursor([])
        }
        guard !isDragging, !progress.isDragging, !volumeSlider.isDragging else { return }
        setControlsShown(false)
    }

    override func mouseDown(with event: NSEvent) {
        // A click shows the controls, as a move of the pointer does.
        pointerMoved()
        dragStartPoint = screenPoint(of: event)
        isDragging = false
        resizeEdges = edges(at: convert(event.locationInWindow, from: nil))
        if !resizeEdges.isEmpty {
            onResize(.began, resizeEdges, screenPoint(of: event))
        }
    }

    override func mouseDragged(with event: NSEvent) {
        if !resizeEdges.isEmpty {
            onResize(.moved, resizeEdges, screenPoint(of: event))
            return
        }
        guard let start = dragStartPoint else { return }
        let point = screenPoint(of: event)
        if !isDragging {
            guard hypot(point.x - start.x, point.y - start.y) > 3 else { return }
            isDragging = true
            // The controls step aside while the window moves.
            setControlsShown(false)
            onDrag(.began, start, eventTime(event))
        }
        onDrag(.moved, point, eventTime(event))
    }

    override func mouseUp(with event: NSEvent) {
        defer {
            dragStartPoint = nil
            isDragging = false
            resizeEdges = []
        }
        if !resizeEdges.isEmpty {
            onResize(.ended, resizeEdges, screenPoint(of: event))
            return
        }
        if isDragging {
            onDrag(.ended, screenPoint(of: event), eventTime(event))
            isDragging = false
            pointerMoved()
            return
        }
        // A double click on the video goes back to the tab.
        if event.clickCount == 2 {
            onCommand(.backToTab, nil)
        }
    }

    override func magnify(with event: NSEvent) {
        let point = screenPoint(of: event)
        switch event.phase {
        case .began:
            pinchScale = 1 + event.magnification
            setControlsShown(false)
            onPinch(.began, 1, point)
            onPinch(.moved, pinchScale, point)
        case .changed:
            pinchScale *= 1 + event.magnification
            onPinch(.moved, pinchScale, point)
        case .cancelled, .ended:
            onPinch(.ended, pinchScale, point)
            pinchScale = 1
        default:
            break
        }
    }

    override func scrollWheel(with event: NSEvent) {
        onScroll(event, screenPoint(of: event))
    }

    override func layout() {
        super.layout()
        layoutControls()
    }

    /// The controls come up when the window appears, then go once the
    /// pointer is away.
    func showControlsBriefly() {
        setControlsShown(true)
        scheduleIdleHide()
    }

    /// The edges under `point`, in this view's coordinates.
    private func edges(at point: NSPoint) -> BrowserPictureInPictureEdges {
        let band = Self.resizeBand
        var edges: BrowserPictureInPictureEdges = []
        if point.x < band {
            edges.insert(.left)
        } else if point.x > bounds.width - band {
            edges.insert(.right)
        }
        // The view is flipped: the top edge is at y = 0.
        if point.y < band {
            edges.insert(.top)
        } else if point.y > bounds.height - band {
            edges.insert(.bottom)
        }
        return edges
    }

    private func updateResizeCursor(_ edges: BrowserPictureInPictureEdges) {
        guard !edges.isEmpty else {
            if isShowingResizeCursor {
                isShowingResizeCursor = false
                NSCursor.arrow.set()
            }
            return
        }
        isShowingResizeCursor = true
        guard #available(macOS 15.0, *) else {
            // Before macOS 15 AppKit has cursors only for the sides; a corner shows the crosshair.
            let sides = (
                edges.contains(.top) || edges.contains(.bottom),
                edges.contains(.left) || edges.contains(.right),
            )
            let cursor: NSCursor =
                switch sides {
                case (true, true): .crosshair
                case (true, false): .resizeUpDown
                default: .resizeLeftRight
                }
            cursor.set()
            return
        }
        let position: NSCursor.FrameResizePosition =
            switch (
                edges.contains(.top),
                edges.contains(.bottom),
                edges.contains(.left),
                edges.contains(.right),
            ) {
            case (true, _, true, _): .topLeft
            case (true, _, _, true): .topRight
            case (_, true, true, _): .bottomLeft
            case (_, true, _, true): .bottomRight
            case (true, _, _, _): .top
            case (_, true, _, _): .bottom
            case (_, _, true, _): .left
            default: .right
            }
        NSCursor.frameResize(position: position, directions: .all).set()
    }

    /// When the event happened, for the speed of a throw. Posted events can
    /// all carry one time; those count from when they arrive. Both clocks
    /// count from the Mac's start.
    private func eventTime(_ event: NSEvent) -> TimeInterval {
        let time = event.timestamp > lastEventTime ? event.timestamp : CACurrentMediaTime()
        lastEventTime = time
        return time
    }

    /// Where the event happened on screen: the window moves under a drag, so
    /// its own coordinates do not hold still.
    private func screenPoint(of event: NSEvent) -> NSPoint {
        window?.convertPoint(toScreen: event.locationInWindow) ?? NSEvent.mouseLocation
    }

    private func setUpViews() {
        wantsLayer = true
        layer?.masksToBounds = true
        layer?.cornerRadius = Self.cornerRadius
        layer?.cornerCurve = .continuous
        layer?.borderWidth = 1
        layer?.borderColor = NSColor.white.withAlphaComponent(0.12).cgColor
        // A clear window lets clicks through; a trace of color keeps them on the controls.
        layer?.backgroundColor = NSColor.black.withAlphaComponent(0.01).cgColor

        dim.backgroundColor = NSColor.black.withAlphaComponent(0.33).cgColor
        dim.opacity = 0
        dim.actions = ["bounds": NSNull(), "position": NSNull()]
        layer?.addSublayer(dim)

        controls.wantsLayer = true
        topBar.wantsLayer = true
        controls.alphaValue = 0
        topBar.alphaValue = 0
        addSubview(controls)
        addSubview(topBar)

        backButton.onPress = { [weak self] in self?.onCommand(.backToTab, nil) }
        siteButton.onPress = { [weak self] in self?.onCommand(.backToTab, nil) }
        minimizeButton.onPress = { [weak self] in self?.onCommand(.minimize, nil) }
        closeButton.onPress = { [weak self] in self?.onCommand(.close, nil) }
        for view in [backButton, siteButton, minimizeButton, closeButton] as [NSView] {
            topBar.addSubview(view)
        }

        replayButton.onPress = { [weak self] in self?.seek(by: -10) }
        forwardButton.onPress = { [weak self] in self?.seek(by: 10) }
        playButton.onPress = { [weak self] in self?.togglePlay() }
        previousButton.onPress = { [weak self] in self?.onCommand(.previousTrack, nil) }
        nextButton.onPress = { [weak self] in self?.onCommand(.nextTrack, nil) }
        microphoneButton.onPress = { [weak self] in self?.onCommand(.toggleMicrophone, nil) }
        cameraButton.onPress = { [weak self] in self?.onCommand(.toggleCamera, nil) }
        hangUpButton.onPress = { [weak self] in self?.onCommand(.hangUp, nil) }
        hangUpButton.fill = NSColor.systemRed
        skipAdButton.onPress = { [weak self] in self?.onCommand(.skipAd, nil) }
        muteButton.onPress = { [weak self] in self?.onCommand(.toggleMute, nil) }

        timeLabel.font = .monospacedDigitSystemFont(ofSize: 12, weight: .medium)
        timeLabel.textColor = NSColor.white.withAlphaComponent(0.92)
        timeLabel.lineBreakMode = .byClipping

        progress.setAccessibilityLabel(BrowserStrings.pictureInPictureProgress)
        progress.onChange = { [weak self] value, phase in self?.progressChanged(value, phase: phase) }
        volumeSlider.setAccessibilityLabel(BrowserStrings.miniPlayerVolume)
        volumeSlider.onChange = { [weak self] value, _ in self?.onCommand(.setVolume, value) }

        for view in [
            replayButton, playButton, forwardButton, previousButton, nextButton, microphoneButton, cameraButton,
            hangUpButton, skipAdButton, muteButton, volumeSlider, progress, timeLabel,
        ] as [NSView] {
            controls.addSubview(view)
        }
        applyState()
    }

    private func applyState() {
        siteButton.setSite(host: BrowserPictureInPictureState.displayHost(state.sourceTitle))
        let playing = state.playing && !state.ended
        playButton.setSymbol(
            state.ended ? "arrow.counterclockwise" : playing ? "pause.fill" : "play.fill",
            title: playing ? BrowserStrings.miniPlayerPause : BrowserStrings.miniPlayerPlay,
        )
        microphoneButton.setSymbol(
            state.microphoneMuted ? "mic.slash.fill" : "mic.fill",
            title: state.microphoneMuted
                ? BrowserStrings.miniPlayerUnmuteMicrophone
                : BrowserStrings.miniPlayerMuteMicrophone,
        )
        cameraButton.setSymbol(
            state.cameraOn ? "video.fill" : "video.slash.fill",
            title: state.cameraOn ? BrowserStrings.miniPlayerTurnOffCamera : BrowserStrings.miniPlayerTurnOnCamera,
        )
        let volume = state.volume ?? 1
        muteButton.setSymbol(
            state.muted || volume == 0
                ? "speaker.slash.fill"
                : volume < 0.5
                    ? "speaker.wave.1.fill"
                    : "speaker.wave.2.fill",
            title: state.muted ? BrowserStrings.pictureInPictureUnmute : BrowserStrings.pictureInPictureMute,
        )
        if !volumeSlider.isDragging {
            volumeSlider.value = state.muted ? 0 : volume
        }
        updateClock()
        if state.playing, !state.live, controlsShown {
            startClock()
        } else if !state.playing {
            stopClock()
        }
        if state.titleRequired || state.promptShown {
            idleHide?.cancel()
        }
        applyVisibility(animated: false)
        needsLayout = true
    }

    // MARK: Visibility

    private func pointerMoved() {
        setControlsShown(true)
        scheduleIdleHide()
    }

    private func scheduleIdleHide() {
        idleHide?.cancel()
        let work = DispatchWorkItem { [weak self] in
            MainActor.assumeIsolated {
                guard let self, self.state.playing, !self.isDragging, !self.progress.isDragging,
                      !self.volumeSlider.isDragging, !self.isPointerOverControl
                else { return }
                self.setControlsShown(false)
                if self.isPointerInside {
                    NSCursor.setHiddenUntilMouseMoves(true)
                }
            }
        }
        idleHide = work
        DispatchQueue.main.asyncAfter(deadline: .now() + Self.idleHideDelay, execute: work)
    }

    private func setControlsShown(_ shown: Bool) {
        guard shown != controlsShown else { return }
        controlsShown = shown
        if shown, state.playing, !state.live {
            startClock()
        } else if !shown {
            stopClock()
        }
        applyVisibility(animated: true)
    }

    private func applyVisibility(animated: Bool) {
        let prompt = state.promptShown
        let controlsAlpha: CGFloat = controlsShown && !prompt ? 1 : 0
        let topAlpha: CGFloat = (controlsShown || state.titleRequired) && !prompt ? 1 : 0
        let duration = animated && !NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? Self.fadeDuration : 0
        NSAnimationContext.runAnimationGroup { context in
            context.duration = duration
            context.timingFunction = CAMediaTimingFunction(name: .easeInEaseOut)
            controls.animator().alphaValue = controlsAlpha
            topBar.animator().alphaValue = topAlpha
        }
        CATransaction.begin()
        CATransaction.setAnimationDuration(duration)
        dim.opacity = Float(controlsAlpha)
        CATransaction.commit()
    }

    // MARK: Playback

    private func togglePlay() {
        if state.ended {
            onCommand(.seekTo, 0)
        }
        onCommand(.playPause, nil)
    }

    private func seek(by seconds: Double) {
        guard state.canSeek else { return }
        onCommand(.seekBy, seconds)
    }

    private func progressChanged(_ value: Double, phase: BrowserPictureInPictureSlider.Phase) {
        guard state.canSeek else { return }
        let seconds = value * state.duration
        timeLabel.stringValue = BrowserPictureInPictureState.timeText(position: seconds, duration: state.duration)
        // Seeking on every step of a drag would flood the page; it goes on release
        // and at most ten times a second along the way.
        let now = CACurrentMediaTime()
        guard phase == .ended || now - lastSeekTime > 0.1 else { return }
        lastSeekTime = now
        onCommand(.seekTo, seconds)
    }

    private func startClock() {
        guard clock == nil else { return }
        let timer = Timer(timeInterval: 0.25, repeats: true) { [weak self] _ in
            MainActor.assumeIsolated { self?.updateClock() }
        }
        clock = timer
        RunLoop.main.add(timer, forMode: .common)
    }

    private func stopClock() {
        clock?.invalidate()
        clock = nil
    }

    private func updateClock() {
        guard !progress.isDragging else { return }
        if state.live {
            timeLabel.stringValue = BrowserStrings.pictureInPictureLive
            return
        }
        guard state.canSeek else {
            timeLabel.stringValue = ""
            return
        }
        let position = state.position(at: Date())
        progress.value = position / state.duration
        timeLabel.stringValue = BrowserPictureInPictureState.timeText(position: position, duration: state.duration)
    }

    // MARK: Layout

    private func layoutControls() {
        let size = bounds.size
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        dim.frame = bounds
        CATransaction.commit()
        topBar.frame = bounds
        controls.frame = bounds
        layoutTopBar(size)
        layoutMiddle(size)
        layoutBottom(size)
    }

    private func layoutTopBar(_ size: NSSize) {
        let compact = size.width < Self.compactWidth
        let inset: CGFloat = compact ? 12 : 16
        let gap: CGFloat = 8
        backButton.showsTitle = size.width >= Self.labeledBackWidth
        minimizeButton.showsTitle = size.width >= Self.labeledWidth
        closeButton.showsTitle = size.width >= Self.labeledWidth
        for button in [backButton, minimizeButton, closeButton] {
            button.isCompact = compact
        }
        let minimize = minimizeButton.fittingSize
        let close = closeButton.fittingSize
        closeButton.frame = NSRect(origin: NSPoint(x: size.width - inset - close.width, y: inset), size: close)
        minimizeButton.frame = NSRect(
            origin: NSPoint(x: closeButton.frame.minX - gap - minimize.width, y: inset),
            size: minimize,
        )
        // The site's name sits in the middle, between the buttons. When it does not
        // fit, Back to Tab gives up its title first: the arrow and the name go back too.
        let site = siteButton.fittingSize
        let right = minimizeButton.frame.minX - gap
        if backButton.showsTitle, right - (inset + backButton.fittingSize.width + gap) < site.width {
            backButton.showsTitle = false
        }
        let back = backButton.fittingSize
        backButton.frame = NSRect(origin: NSPoint(x: inset, y: inset), size: back)
        let left = backButton.frame.maxX + gap
        let siteWidth = min(site.width, max(right - left, 0))
        let centered = (size.width - siteWidth) / 2
        siteButton.frame = NSRect(
            x: min(max(centered, left), right - siteWidth).rounded(),
            y: inset + (back.height - site.height) / 2,
            width: siteWidth,
            height: site.height,
        )
        siteButton.isHidden = siteWidth < 40
    }

    private func layoutMiddle(_ size: NSSize) {
        let center = NSPoint(x: size.width / 2, y: size.height / 2)
        let isCall = state.isCall
        let playback = !isCall && state.playbackControls
        func place(_ button: BrowserPictureInPictureButton, dx: CGFloat, visible: Bool) {
            let fit = button.fittingSize
            button.frame = NSRect(
                x: (center.x + dx - fit.width / 2).rounded(),
                y: (center.y - fit.height / 2).rounded(),
                width: fit.width,
                height: fit.height,
            )
            button.isHidden = !visible
        }
        let roomy = size.width >= 300
        // The middle grows with the window.
        let large = size.width >= 600
        let normal = size.width >= 400
        playButton.style = .round(size: large ? 75 : normal ? 50 : 48, pointSize: large ? 32 : 22)
        let seekStyle = BrowserPictureInPictureButton.Style.plain(size: large ? 48 : 36, pointSize: large ? 28 : 20)
        replayButton.style = seekStyle
        forwardButton.style = seekStyle
        let seekOffset: CGFloat = large ? 96 : 64
        place(playButton, dx: 0, visible: playback && state.playPause && !progress.isDragging)
        place(replayButton, dx: -seekOffset, visible: playback && state.canSeek && !progress.isDragging)
        place(forwardButton, dx: seekOffset, visible: playback && state.canSeek && !progress.isDragging)
        let tracks = playback && (state.previousTrack || state.nextTrack) && roomy
        place(previousButton, dx: -seekOffset - 52, visible: tracks)
        place(nextButton, dx: seekOffset + 52, visible: tracks)
        previousButton.isEnabled = state.previousTrack
        nextButton.isEnabled = state.nextTrack
        place(hangUpButton, dx: 0, visible: isCall && state.hangUp)
        place(microphoneButton, dx: -64, visible: isCall && state.microphone)
        place(cameraButton, dx: 64, visible: isCall && state.camera)
    }

    private func layoutBottom(_ size: NSSize) {
        let inset: CGFloat = 12
        let rowHeight: CGFloat = 28
        let rowY = size.height - 8 - rowHeight
        let isCall = state.isCall
        // Sound on the right: the speaker, and the level beside it when there is room.
        let mute = muteButton.fittingSize
        muteButton.frame = NSRect(x: size.width - inset + 6 - mute.width, y: rowY, width: mute.width, height: rowHeight)
        muteButton.isHidden = !state.muteControl
        let volumeWidth: CGFloat = size.width >= 340 ? 64 : 0
        volumeSlider.frame = NSRect(
            x: muteButton.frame.minX - volumeWidth,
            y: rowY + (rowHeight - 20) / 2,
            width: volumeWidth,
            height: 20,
        )
        volumeSlider.isHidden = !state.muteControl || volumeWidth == 0
        let rightEdge = state.muteControl
            ? (volumeSlider.isHidden ? muteButton.frame.minX : volumeSlider.frame.minX)
            : size.width - inset
        timeLabel.isHidden = isCall || (!state.canSeek && !state.live)
        timeLabel.frame = NSRect(
            x: inset,
            y: rowY + (rowHeight - 16) / 2,
            width: max(rightEdge - inset - 8, 0),
            height: 16,
        )
        progress.isHidden = isCall || !state.canSeek
        progress.frame = NSRect(x: inset - 4, y: rowY - 18, width: size.width - 2 * inset + 8, height: 20)
        let skip = skipAdButton.fittingSize
        skipAdButton.frame = NSRect(
            x: size.width - inset - skip.width,
            y: (progress.isHidden ? rowY : progress.frame.minY) - 8 - skip.height,
            width: skip.width,
            height: skip.height,
        )
        skipAdButton.isHidden = !state.skipAd
    }
}

// MARK: - BrowserPictureInPictureLayer

/// A layer of controls laid out from the top left, which leaves the clicks
/// it has no control for to the video behind it.
final class BrowserPictureInPictureLayer: NSView {
    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    override func hitTest(_ point: NSPoint) -> NSView? {
        // Hidden controls take no clicks.
        guard alphaValue > 0.01 else { return nil }
        let view = super.hitTest(point)
        return view === self ? nil : view
    }
}

// MARK: - BrowserPictureInPictureButton

/// A control on the video: an icon on a dark glass key, which spells out its
/// title in the top bar of a wide window.
final class BrowserPictureInPictureButton: NSView {
    // MARK: Internal

    enum Style: Equatable {
        /// A rounded key in the top bar, or a spelled-out one.
        case bar
        /// A round key: play, pause and the call's controls.
        case round(size: CGFloat, pointSize: CGFloat)
        /// An icon without a key.
        case plain(size: CGFloat, pointSize: CGFloat)
    }

    // MARK: Private

    private static let iconWidth: CGFloat = 14
    private static let titleGap: CGFloat = 6

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    override var fittingSize: NSSize {
        switch style {
        case .bar:
            guard showsTitle else { return NSSize(width: 28, height: 28) }
            let text = label.cell?.cellSize ?? label.attributedStringValue.size()
            let padding = Self.padding(compact: isCompact)
            return NSSize(width: ceil(padding + Self.iconWidth + Self.titleGap + text.width + padding), height: 28)
        case .plain(let size, _), .round(let size, _):
            return NSSize(width: size, height: size)
        }
    }

    var onPress: () -> Void = {}
    var fill: NSColor? { didSet { updateBackground() } }

    var style: Style {
        didSet {
            guard style != oldValue else { return }
            setSymbol(symbol, title: title)
            updateBackground()
        }
    }

    /// A narrow window's keys keep tighter sides.
    var isCompact = false {
        didSet {
            if isCompact != oldValue {
                needsLayout = true
            }
        }
    }

    var showsTitle = false {
        didSet {
            guard showsTitle != oldValue else { return }
            label.isHidden = !showsTitle
            toolTip = showsTitle ? nil : title
            needsLayout = true
        }
    }

    var isEnabled = true {
        didSet {
            alphaValue = isEnabled ? 1 : 0.4
            updateBackground()
        }
    }

    private var title: String
    private var symbol: String
    private var pressScale: CGFloat = 1
    private let imageView = NSImageView()
    private let label = NSTextField(labelWithString: "")
    private var trackingArea: NSTrackingArea?
    private var isHovered = false { didSet { updateBackground() } }
    private var isPressed = false { didSet { updateBackground() } }

    init(symbol: String, title: String, style: Style = .bar) {
        self.style = style
        self.title = title
        self.symbol = symbol
        super.init(frame: .zero)
        wantsLayer = true
        layer?.cornerCurve = .continuous
        imageView.imageScaling = .scaleNone
        imageView.contentTintColor = .white
        label.attributedStringValue = Self.titleText(title)
        label.textColor = .white
        label.lineBreakMode = .byClipping
        label.isHidden = true
        addSubview(imageView)
        addSubview(label)
        setSymbol(symbol, title: title)
        updateBackground()
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func layout() {
        super.layout()
        let bounds = bounds
        layer?.cornerRadius =
            switch style {
            case .bar:
                6
            case .round:
                bounds.height / 2
            case .plain:
                bounds.height / 2
            }
        let image = imageView.image?.size ?? .zero
        if showsTitle {
            let padding = Self.padding(compact: isCompact)
            imageView.frame = NSRect(
                x: padding,
                y: (bounds.height - image.height) / 2,
                width: Self.iconWidth,
                height: image.height,
            )
            let text = label.cell?.cellSize ?? label.attributedStringValue.size()
            label.frame = NSRect(
                x: imageView.frame.maxX + Self.titleGap,
                y: (bounds.height - ceil(text.height)) / 2,
                width: max(bounds.width - imageView.frame.maxX - Self.titleGap - padding + 2, 0),
                height: ceil(text.height),
            )
        } else {
            imageView.frame = bounds
        }
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingArea {
            removeTrackingArea(trackingArea)
        }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
        )
        addTrackingArea(area)
        trackingArea = area
    }

    override func mouseEntered(with _: NSEvent) {
        isHovered = true
    }

    override func mouseExited(with _: NSEvent) {
        isHovered = false
    }

    override func mouseDown(with _: NSEvent) {
        guard isEnabled else { return }
        isPressed = true
    }

    override func mouseDragged(with event: NSEvent) {
        guard isEnabled else { return }
        isPressed = bounds.contains(convert(event.locationInWindow, from: nil))
    }

    override func mouseUp(with event: NSEvent) {
        guard isEnabled else { return }
        let inside = bounds.contains(convert(event.locationInWindow, from: nil))
        isPressed = false
        if inside {
            onPress()
        }
    }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }

    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }
    override func accessibilityPerformPress() -> Bool {
        guard isEnabled else { return false }
        onPress()
        return true
    }

    private static func padding(compact: Bool) -> CGFloat { compact ? 8 : 10 }

    private static func titleText(_ title: String) -> NSAttributedString {
        NSAttributedString(string: title, attributes: [
            .font: NSFont.systemFont(ofSize: 12, weight: .medium),
            .foregroundColor: NSColor.white,
            .kern: 0.1,
        ])
    }

    func setSymbol(_ symbol: String, title: String) {
        self.title = title
        self.symbol = symbol
        let pointSize: CGFloat =
            switch style {
            case .bar: 13
            case .plain(_, let size), .round(_, let size): size
            }
        let configuration = NSImage.SymbolConfiguration(pointSize: pointSize, weight: .semibold)
        imageView.image = NSImage(systemSymbolName: symbol, accessibilityDescription: title)?
            .withSymbolConfiguration(configuration)
        label.attributedStringValue = Self.titleText(title)
        toolTip = showsTitle ? nil : title
        setAccessibilityLabel(title)
        needsLayout = true
    }

    private func updateBackground() {
        let active = isEnabled && (isHovered || isPressed)
        let alpha: CGFloat =
            switch style {
            case .bar: active ? 0.15 : 0.1
            case .round: active ? 0.25 : 0.18
            case .plain: active ? 0.12 : 0
            }
        let color = fill.map { $0.withAlphaComponent(isPressed ? 0.75 : isHovered ? 0.9 : 1) }
            ?? NSColor(displayP3Red: 0.98, green: 0.984, blue: 1, alpha: alpha)
        layer?.backgroundColor = color.cgColor
        // A press shrinks the key a little.
        let scale: CGFloat = isPressed ? 0.95 : 1
        guard let layer, pressScale != scale else { return }
        pressScale = scale
        // The view's layer turns about its corner, so the scale is centered by hand.
        let center = CGPoint(x: bounds.midX, y: bounds.midY)
        let transform = CATransform3DConcat(
            CATransform3DConcat(
                CATransform3DMakeTranslation(-center.x, -center.y, 0),
                CATransform3DMakeScale(scale, scale, 1),
            ),
            CATransform3DMakeTranslation(center.x, center.y, 0),
        )
        let animation = CABasicAnimation(keyPath: "transform")
        animation.fromValue = layer.presentation()?.transform ?? layer.transform
        animation.toValue = transform
        animation.duration = NSWorkspace.shared.accessibilityDisplayShouldReduceMotion ? 0 : 0.3
        animation.timingFunction = CAMediaTimingFunction(controlPoints: 0.25, 0.1, 0.25, 1)
        layer.transform = transform
        layer.add(animation, forKey: "press")
    }
}

// MARK: - BrowserPictureInPictureSiteButton

/// The site's name in the middle of the top bar, which goes back to the tab.
final class BrowserPictureInPictureSiteButton: NSView {
    // MARK: Private

    /// Text only, cut at its end when the buttons leave too little room.
    private static let padding: CGFloat = 8

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    override var fittingSize: NSSize {
        let text = label.cell?.cellSize ?? label.attributedStringValue.size()
        return NSSize(width: ceil(Self.padding + text.width + Self.padding), height: 24)
    }

    // MARK: Internal

    var onPress: () -> Void = {}

    private let label = NSTextField(labelWithString: "")
    private var trackingArea: NSTrackingArea?

    override init(frame frameRect: NSRect) {
        super.init(frame: frameRect)
        wantsLayer = true
        layer?.cornerRadius = 6
        layer?.cornerCurve = .continuous
        label.font = .systemFont(ofSize: 13, weight: .semibold)
        label.textColor = .white
        label.lineBreakMode = .byTruncatingTail
        label.alignment = .center
        addSubview(label)
        setAccessibilityLabel(BrowserStrings.pictureInPictureBackToTab)
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func layout() {
        super.layout()
        let text = label.cell?.cellSize ?? label.attributedStringValue.size()
        label.frame = NSRect(
            x: Self.padding,
            y: (bounds.height - ceil(text.height)) / 2,
            width: max(bounds.width - 2 * Self.padding, 0),
            height: ceil(text.height),
        )
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingArea {
            removeTrackingArea(trackingArea)
        }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
        )
        addTrackingArea(area)
        trackingArea = area
    }

    override func mouseEntered(with _: NSEvent) {
        layer?.backgroundColor = NSColor.white.withAlphaComponent(0.12).cgColor
    }

    override func mouseExited(with _: NSEvent) {
        layer?.backgroundColor = nil
    }

    override func mouseDown(with _: NSEvent) {}

    override func mouseUp(with event: NSEvent) {
        if bounds.contains(convert(event.locationInWindow, from: nil)) {
            onPress()
        }
    }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .button }
    override func accessibilityPerformPress() -> Bool {
        onPress()
        return true
    }

    func setSite(host: String) {
        label.stringValue = host
        toolTip = BrowserStrings.pictureInPictureBackToTab
        needsLayout = true
    }
}

// MARK: - BrowserPictureInPictureSlider

/// A thin white bar over the video for the time and the sound level: the
/// part played is solid, the knob shows while the pointer is on the bar.
final class BrowserPictureInPictureSlider: NSView {
    // MARK: Internal

    enum Phase { case changed, ended }

    override var isFlipped: Bool { true }
    override var mouseDownCanMoveWindow: Bool { false }

    var onChange: (Double, Phase) -> Void = { _, _ in }
    private(set) var isDragging = false

    var value: Double = 0 {
        didSet {
            value = min(max(value, 0), 1)
            if value != oldValue {
                needsLayout = true
            }
        }
    }

    // MARK: Private

    private let track = CALayer()
    private let filled = CALayer()
    private let knob = CALayer()
    private var trackingArea: NSTrackingArea?
    private var isHovered = false { didSet { needsLayout = true } }

    init(height: CGFloat) {
        super.init(frame: NSRect(x: 0, y: 0, width: 100, height: height))
        wantsLayer = true
        track.backgroundColor = NSColor.white.withAlphaComponent(0.3).cgColor
        filled.backgroundColor = NSColor.white.cgColor
        knob.backgroundColor = NSColor.white.cgColor
        knob.shadowOpacity = 0.3
        knob.shadowRadius = 2
        knob.shadowOffset = .zero
        knob.opacity = 0
        for part in [track, filled, knob] {
            part.actions = ["bounds": NSNull(), "position": NSNull(), "frame": NSNull()]
            layer?.addSublayer(part)
        }
    }

    @available(*, unavailable) required init?(coder _: NSCoder) {
        fatalError("init(coder:) has not been implemented")
    }

    override func layout() {
        super.layout()
        let thick: CGFloat = isHovered || isDragging ? 5 : 3
        let inset: CGFloat = 4
        let width = max(bounds.width - 2 * inset, 0)
        let y = (bounds.height - thick) / 2
        CATransaction.begin()
        CATransaction.setDisableActions(true)
        track.frame = CGRect(x: inset, y: y, width: width, height: thick)
        track.cornerRadius = thick / 2
        filled.frame = CGRect(x: inset, y: y, width: width * value, height: thick)
        filled.cornerRadius = thick / 2
        let knobSize: CGFloat = 11
        knob.frame = CGRect(
            x: inset + width * value - knobSize / 2,
            y: (bounds.height - knobSize) / 2,
            width: knobSize,
            height: knobSize,
        )
        knob.cornerRadius = knobSize / 2
        knob.opacity = isHovered || isDragging ? 1 : 0
        CATransaction.commit()
    }

    override func updateTrackingAreas() {
        super.updateTrackingAreas()
        if let trackingArea {
            removeTrackingArea(trackingArea)
        }
        let area = NSTrackingArea(
            rect: .zero,
            options: [.mouseEnteredAndExited, .activeAlways, .inVisibleRect],
            owner: self,
        )
        addTrackingArea(area)
        trackingArea = area
    }

    override func mouseEntered(with _: NSEvent) {
        isHovered = true
    }

    override func mouseExited(with _: NSEvent) {
        isHovered = false
    }

    override func mouseDown(with event: NSEvent) {
        isDragging = true
        track(event, phase: .changed)
    }

    override func mouseDragged(with event: NSEvent) {
        track(event, phase: .changed)
    }

    override func mouseUp(with event: NSEvent) {
        track(event, phase: .ended)
        isDragging = false
        needsLayout = true
    }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }
    override func isAccessibilityElement() -> Bool { true }
    override func accessibilityRole() -> NSAccessibility.Role? { .slider }
    override func accessibilityValue() -> Any? { value }

    override func accessibilityPerformIncrement() -> Bool {
        value += 0.05
        onChange(value, .ended)
        return true
    }

    override func accessibilityPerformDecrement() -> Bool {
        value -= 0.05
        onChange(value, .ended)
        return true
    }

    private func track(_ event: NSEvent, phase: Phase) {
        let point = convert(event.locationInWindow, from: nil)
        let inset: CGFloat = 4
        let width = max(bounds.width - 2 * inset, 1)
        value = Double((point.x - inset) / width)
        layoutSubtreeIfNeeded()
        onChange(value, phase)
    }
}
