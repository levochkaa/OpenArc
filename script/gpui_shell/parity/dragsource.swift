// dragsource.swift

// The parity check's other app for drags (docs/gpui-parity.md): a small window of its own that drags a web address
// into a copy, as an address dragged from another app's page or text arrives. It moves the real pointer, so the run
// plays it only with --pointer.
//
//   dragsource URL FROM_X FROM_Y TO_X TO_Y
//
// URL without a scheme (words, a selection) is dragged as plain text instead, as text dragged from a page arrives.
//
// The window shows at FROM (screen points from the primary display's top left), the pointer presses there, carries the
// address to TO in 40 steps and lets go; the tool ends once the drag session ended, printing "dropped" or "refused".
import AppKit

let arguments = CommandLine.arguments
let values = arguments.count == 6 ? arguments[2...5].compactMap(Double.init) : []
guard values.count == 4 else { exit(2) }
let url = URL(string: arguments[1]).flatMap { $0.scheme == nil ? nil : $0 }
let text = arguments[1]
let from = CGPoint(x: values[0], y: values[1])
let to = CGPoint(x: values[2], y: values[3])

// MARK: - SourceView

final class SourceView: NSView, NSDraggingSource {
    let url: URL?
    let text: String
    var started = false

    init(url: URL?, text: String) {
        self.url = url
        self.text = text
        super.init(frame: NSRect(x: 0, y: 0, width: 160, height: 36))
        wantsLayer = true
        layer?.backgroundColor = NSColor.systemBlue.cgColor
        layer?.cornerRadius = 8
    }

    @available(*, unavailable) required init?(coder _: NSCoder) { fatalError() }

    override func acceptsFirstMouse(for _: NSEvent?) -> Bool { true }

    override func mouseDown(with _: NSEvent) {}

    override func mouseDragged(with event: NSEvent) {
        guard !started else { return }
        started = true
        let item = NSDraggingItem(pasteboardWriter: url.map { $0 as NSURL } ?? text as NSString)
        item.setDraggingFrame(bounds, contents: nil)
        beginDraggingSession(with: [item], event: event, source: self)
    }

    func draggingSession(_: NSDraggingSession, sourceOperationMaskFor _: NSDraggingContext) -> NSDragOperation {
        [.copy, .link, .generic]
    }

    func draggingSession(_: NSDraggingSession, endedAt _: NSPoint, operation: NSDragOperation) {
        print(operation.isEmpty ? "refused" : "dropped")
        fflush(stdout)
        DispatchQueue.main.asyncAfter(deadline: .now() + 0.2) { exit(0) }
    }
}

let app = NSApplication.shared
app.setActivationPolicy(.accessory)
let view = SourceView(url: url, text: text)
// AppKit's screen coordinates grow upward from the primary display's bottom left.
let primaryHeight = NSScreen.screens.first?.frame.height ?? 0
let window = NSWindow(
    contentRect: NSRect(x: from.x - 80, y: primaryHeight - from.y - 18, width: 160, height: 36),
    styleMask: [.borderless],
    backing: .buffered,
    defer: false,
)
window.level = .floating
window.contentView = view
window.orderFrontRegardless()

func post(_ type: CGEventType, _ point: CGPoint) {
    CGEvent(mouseEventSource: nil, mouseType: type, mouseCursorPosition: point, mouseButton: .left)?
        .post(tap: .cghidEventTap)
    usleep(16000)
}

DispatchQueue.global().asyncAfter(deadline: .now() + 0.8) {
    post(.mouseMoved, from)
    post(.leftMouseDown, from)
    usleep(200_000)
    for step in 1...40 {
        let t = Double(step) / 40
        post(.leftMouseDragged, CGPoint(x: from.x + (to.x - from.x) * t, y: from.y + (to.y - from.y) * t))
    }
    usleep(500_000)
    post(.leftMouseDragged, to)
    post(.leftMouseUp, to)
    // A drag that never started ends the tool too.
    DispatchQueue.main.asyncAfter(deadline: .now() + 5) {
        print("no drag")
        exit(1)
    }
}

app.run()
