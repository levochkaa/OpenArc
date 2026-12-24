// still.swift

// The parity check's eyes for a whole run (docs/gpui-parity.md): says when a window has stopped changing, and takes its
// picture. It asks the window server itself for the windows' pixels, which take some 10 ms. `screencapture` and
// ScreenCaptureKit go through the system's capture service instead: seconds a picture on a busy Mac, one at a time for
// every lane, and a stream of theirs lights the recording indicator in the person's menu bar.
//
//   still DISPLAY_ID
//
// Reads a line per question from standard input until it closes:
//
//   WINDOW_ID STILL MOST       the window with those attached to it
//   app:PID STILL MOST         every window of the app on the screen, together
//   shot WINDOW_ID PATH        writes the window with those attached to it and without its shadow, pixel for pixel as
//                              `screencapture -o -l` does
//   home                       waits until the screens are in their place (see Beacon)
//   slides                     how often they left it since this was last asked
//   copied                     how often the general pasteboard changed since this was last asked, with no input of a
//                              person just before; its contents are never read
//
// and answers `still SECONDS` once it has stayed the same for STILL seconds since the question, `moving SECONDS` after
// MOST seconds without that, `shot`, `home`, `slides COUNT`, `copied COUNT`, or `error TEXT`.
import AppKit
import ImageIO
import ScreenCaptureKit
import UniformTypeIdentifiers

// MARK: - Failure

struct Failure: Error, CustomStringConvertible {
    let description: String

    init(_ description: String) { self.description = description }
}

func now() -> Double { ProcessInfo.processInfo.systemUptime }

// MARK: - The window server

typealias Connection = @convention(c) () -> Int32
typealias Capture = @convention(c) (Int32, UnsafePointer<CGWindowID>, UInt32, UInt32) -> Unmanaged<CFArray>?
typealias Query = @convention(c) (Int32, CFArray, Int32) -> Unmanaged<CFTypeRef>?
typealias Iterate = @convention(c) (CFTypeRef) -> Unmanaged<CFTypeRef>?
typealias Advance = @convention(c) (CFTypeRef) -> Bool
typealias Parent = @convention(c) (CFTypeRef) -> UInt32

// MARK: - WindowServer

struct WindowServer: @unchecked Sendable {
    static let shared = WindowServer()

    let connection: Int32
    let capture: Capture
    let query: Query
    let iterate: Iterate
    let advance: Advance
    let parent: Parent

    init?() {
        guard let library = dlopen("/System/Library/PrivateFrameworks/SkyLight.framework/SkyLight", RTLD_NOW),
              let connection = dlsym(library, "SLSMainConnectionID"),
              let capture = dlsym(library, "SLSHWCaptureWindowList"),
              let query = dlsym(library, "SLSWindowQueryWindows"),
              let iterate = dlsym(library, "SLSWindowQueryResultCopyWindows"),
              let advance = dlsym(library, "SLSWindowIteratorAdvance"),
              let parent = dlsym(library, "SLSWindowIteratorGetParentID") else { return nil }
        self.connection = unsafeBitCast(connection, to: Connection.self)()
        self.capture = unsafeBitCast(capture, to: Capture.self)
        self.query = unsafeBitCast(query, to: Query.self)
        self.iterate = unsafeBitCast(iterate, to: Iterate.self)
        self.advance = unsafeBitCast(advance, to: Advance.self)
        self.parent = unsafeBitCast(parent, to: Parent.self)
    }

    /// The window's own pixels at its best resolution, the parts other windows or the screen's edge cover too, without
    /// those attached to it.
    func image(of window: CGWindowID) -> CGImage? {
        var window = window
        return (capture(connection, &window, 1, 1 << 11 | 1 << 8)?.takeRetainedValue() as? [CGImage])?.first
    }

    /// The window at the top of what `window` hangs from, as a sheet or a popover does: itself, when from none.
    func root(of window: CGWindowID) -> CGWindowID {
        var top = window
        while let result = query(connection, [NSNumber(value: top)] as CFArray, 1)?.takeRetainedValue(),
              let rows = iterate(result)?.takeRetainedValue(), advance(rows), case let above = parent(rows),
              above != 0
        {
            top = above
        }
        return top
    }
}

// MARK: - Window

struct Window: Equatable {
    let id: CGWindowID
    let frame: CGRect
    let alpha: Double
}

/// The windows on screen of the process, front to back. One that is clear through (the engine's host window, which
/// hangs from the browser's at a size of its own) shows nothing.
func windows(of pid: Int) -> [Window] {
    let rows = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[CFString: Any]] ?? []
    return rows.compactMap { row in
        guard row[kCGWindowOwnerPID] as? Int == pid, let id = row[kCGWindowNumber] as? CGWindowID,
              let bounds = row[kCGWindowBounds] as? NSDictionary,
              let frame = CGRect(dictionaryRepresentation: bounds) else { return nil }
        let alpha = row[kCGWindowAlpha] as? Double ?? 1
        return alpha > 0 ? Window(id: id, frame: frame, alpha: alpha) : nil
    }
}

/// The window and those attached to it, or that it is attached to, front to back.
func family(of window: CGWindowID) -> [Window] {
    let rows = CGWindowListCopyWindowInfo([.optionIncludingWindow], window) as? [[CFString: Any]] ?? []
    guard let pid = rows.first?[kCGWindowOwnerPID] as? Int, let server = WindowServer.shared else { return [] }
    let top = server.root(of: window)
    return windows(of: pid).filter { server.root(of: $0.id) == top }
}

// MARK: - Beacon

/// A window no one sees on the lane's display, which tells when the screens slide. While someone at the Mac works in
/// full screen and points at the menu bar, the system moves the windows of every display down by its height for as long
/// as it shows: a picture taken then is shifted, and a place read then is wrong a moment later.
final class Beacon: @unchecked Sendable {
    static let place = CGPoint(x: 100, y: 300)

    let display: CGDirectDisplayID
    let window: CGWindowID

    private let lock = NSLock()
    private var slides = 0
    private var copies = 0

    var isAway: Bool {
        let rows = CGWindowListCopyWindowInfo([.optionIncludingWindow], window) as? [[CFString: Any]]
        guard let bounds = rows?.first?[kCGWindowBounds] as? NSDictionary,
              let frame = CGRect(dictionaryRepresentation: bounds) else { return false }
        return abs(frame.minY - CGDisplayBounds(display).minY - Self.place.y) >= 1
    }

    @MainActor init(on display: CGDirectDisplayID) {
        let bounds = CGDisplayBounds(display)
        let top = CGDisplayBounds(CGMainDisplayID()).height - bounds.minY - Self.place.y
        let window = NSWindow(
            contentRect: CGRect(x: bounds.minX + Self.place.x, y: top - 4, width: 4, height: 4),
            styleMask: .borderless,
            backing: .buffered,
            defer: false,
        )
        window.isReleasedWhenClosed = false
        window.alphaValue = 0
        window.ignoresMouseEvents = true
        window.orderFrontRegardless()
        self.display = display
        self.window = CGWindowID(window.windowNumber)
        Thread.detachNewThread { [self] in
            var away = false
            var changes = NSPasteboard.general.changeCount
            while true {
                let slid = isAway
                if slid, !away { lock.withLock { slides += 1 } }
                away = slid
                let changed = NSPasteboard.general.changeCount
                // What the run posts to its copies leaves the session's last input alone.
                if changed != changes, Self.secondsSinceInput() > 3 { lock.withLock { copies += 1 } }
                changes = changed
                Thread.sleep(forTimeInterval: 0.05)
            }
        }
    }

    static func secondsSinceInput() -> Double {
        CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: CGEventType(rawValue: ~0)!)
    }

    func takeSlides() -> Int {
        lock.withLock {
            defer { slides = 0 }
            return slides
        }
    }

    func takeCopies() -> Int {
        lock.withLock {
            defer { copies = 0 }
            return copies
        }
    }

    /// Waits for the screens to be back, not for ever: someone may read a menu.
    func waitForHome() async throws {
        let start = now()
        while isAway, now() - start < 10 {
            try await Task.sleep(for: .milliseconds(30))
        }
    }
}

// MARK: - Look

/// What a target shows: its windows' places and pixels.
struct Look: Equatable {
    var frames = [CGRect]()
    var pixels = [CFData]()
}

func look(at target: String) -> Look {
    let shown =
        if target.hasPrefix("app:"), let pid = Int(target.dropFirst(4)) {
            windows(of: pid)
        } else {
            CGWindowID(target).map(family) ?? []
        }
    var look = Look()
    for window in shown {
        // One that closed since it was listed is the change the next look sees.
        guard let pixels = WindowServer.shared?.image(of: window.id)?.dataProvider?.data else { continue }
        look.frames.append(window.frame)
        look.pixels.append(pixels)
    }
    return look
}

func settle(_ target: String, still: Double, most: Double) throws -> String {
    let start = now()
    var last = Look()
    var changed = start
    while true {
        let looked = now()
        let latest = look(at: target)
        if latest != last {
            changed = looked
            last = latest
        }
        let time = now()
        // A window that just opened is not on screen at once.
        if latest.pixels.isEmpty, time - start >= 1 { throw Failure("no picture of \(target)") }
        if !latest.pixels.isEmpty, time - changed >= still { return String(format: "still %.3f", time - start) }
        if time - start >= most { return String(format: "moving %.3f", time - start) }
        Thread.sleep(forTimeInterval: 0.06)
    }
}

// MARK: - Pictures

/// Whether more of the window's rectangle than its rounded corners is not the window's own: a popover's, with the room
/// its arrow takes. Its material shows what is behind it, which the system blurs only as it draws the windows together.
func isPopover(_ image: CGImage) -> Bool {
    guard image.alphaInfo == .premultipliedFirst, image.bitsPerPixel == 32, let data = image.dataProvider?.data,
          let bytes = CFDataGetBytePtr(data) else { return true }
    let alpha = image.bitmapInfo.contains(.byteOrder32Little) ? 3 : 0
    var clear = 0, looked = 0
    for y in stride(from: 0, to: image.height, by: 4) {
        for x in stride(from: 0, to: image.width, by: 4) {
            let value = bytes[y * image.bytesPerRow + x * 4 + alpha]
            looked += 1
            if value < 255 { clear += 1 }
        }
    }
    return clear * 100 > looked
}

/// The windows' own pictures laid over each other, or none when that is not how the system shows them.
func compose(_ family: [Window], in frame: CGRect) -> CGImage? {
    guard let server = WindowServer.shared, let bottom = family.last,
          let base = server.image(of: bottom.id) else { return nil }
    if family.count == 1 { return base }
    let scale = CGFloat(base.width) / bottom.frame.width
    guard let context = CGContext(
        data: nil,
        width: Int(frame.width * scale),
        height: Int(frame.height * scale),
        bitsPerComponent: 8,
        bytesPerRow: 0,
        space: base.colorSpace ?? CGColorSpaceCreateDeviceRGB(),
        bitmapInfo: CGImageAlphaInfo.premultipliedFirst.rawValue
            | CGBitmapInfo.byteOrder32Little.rawValue,
    ) else { return nil }
    for window in family.reversed() {
        guard let image = window.id == bottom.id ? base : server.image(of: window.id),
              window.id == bottom.id || !isPopover(image) else { return nil }
        context.setAlpha(window.alpha)
        context.draw(image, in: CGRect(
            x: (window.frame.minX - frame.minX) * scale,
            y: (frame.maxY - window.frame.maxY) * scale,
            width: window.frame.width * scale,
            height: window.frame.height * scale,
        ))
    }
    return context.makeImage()
}

/// The same by the system's capture service, which draws a popover's material as the screen shows it.
func capture(_ family: [Window], in frame: CGRect) async throws -> CGImage {
    let content = try await SCShareableContent.excludingDesktopWindows(false, onScreenWindowsOnly: true)
    let ids = Set(family.map(\.id))
    guard let display = content.displays.first(where: { $0.frame.contains(frame) }) else {
        throw Failure("the windows reach past their display")
    }
    let filter = SCContentFilter(display: display, including: content.windows.filter { ids.contains($0.windowID) })
    let configuration = SCStreamConfiguration()
    configuration.sourceRect = frame.offsetBy(dx: -display.frame.minX, dy: -display.frame.minY)
    configuration.ignoreShadowsDisplay = true
    configuration.backgroundColor = .clear
    configuration.width = Int(frame.width * CGFloat(filter.pointPixelScale))
    configuration.height = Int(frame.height * CGFloat(filter.pointPixelScale))
    configuration.shouldBeOpaque = false
    configuration.showsCursor = false
    configuration.captureResolution = .best
    return try await SCScreenshotManager.captureImage(contentFilter: filter, configuration: configuration)
}

/// The window's picture. Windows attached to it lie over it; those that reach past it, or the window it is attached to
/// itself, make the picture the rectangle they take together.
func shot(_ window: CGWindowID, _ path: String, _ beacon: Beacon) async throws -> String {
    try await beacon.waitForHome()
    var picture: CGImage?
    var shown = family(of: window)
    let start = now()
    while true {
        guard let first = shown.first else { throw Failure("no window \(window) on screen") }
        let frame = shown.map(\.frame).reduce(first.frame) { $0.union($1) }
        picture =
            if let composed = compose(shown, in: frame) {
                composed
            } else {
                try await capture(shown, in: frame)
            }
        // The window server pictures the place it has for a window: one that moves meanwhile shows cut and shifted.
        // A picture in picture's never stops for long.
        if !beacon.isAway, family(of: window) == shown || now() - start > 1 { break }
        if now() - start > 12 { break }
        try await beacon.waitForHome()
        try await Task.sleep(for: .milliseconds(60))
        shown = family(of: window)
    }
    guard let image = picture else { throw Failure("no picture of \(window)") }
    guard let file = CGImageDestinationCreateWithURL(
        URL(fileURLWithPath: path) as CFURL,
        UTType.png.identifier as CFString,
        1,
        nil,
    )
    else { throw Failure("cannot write \(path)") }
    CGImageDestinationAddImage(file, image, nil)
    guard CGImageDestinationFinalize(file) else { throw Failure("cannot write \(path)") }
    return "shot"
}

func answer(_ line: String, _ beacon: Beacon) async throws -> String {
    if line == "slides" { return "slides \(beacon.takeSlides())" }
    if line == "copied" { return "copied \(beacon.takeCopies())" }
    if line == "home" {
        try await beacon.waitForHome()
        return "home"
    }
    let parts = line.split(separator: " ", maxSplits: 2).map(String.init)
    guard parts.count == 3 else { throw Failure(line) }
    if parts[0] == "shot", let window = CGWindowID(parts[1]) { return try await shot(window, parts[2], beacon) }
    guard let still = Double(parts[1]), let most = Double(parts[2]) else { throw Failure(line) }
    return try settle(parts[0], still: still, most: most)
}

/// The system's capture service can leave a question unanswered: this process then ends, and its caller starts another.
let patience = 30.0

setbuf(stdout, nil)
let app = NSApplication.shared
app.setActivationPolicy(.prohibited)
guard CommandLine.arguments.count == 2, let display = CGDirectDisplayID(CommandLine.arguments[1]) else { exit(2) }
let beacon = MainActor.assumeIsolated { Beacon(on: display) }
Thread.detachNewThread {
    while let line = readLine() {
        let done = DispatchSemaphore(value: 0)
        Task {
            do {
                try await print(answer(line, beacon))
            } catch {
                print("error \(error)".replacingOccurrences(of: "\n", with: " "))
            }
            done.signal()
        }
        if done.wait(timeout: .now() + patience) == .timedOut {
            print("error the system's capture service does not answer")
            exit(1)
        }
    }
    exit(0)
}

app.run()
