// BrowserMobileCheckHands.swift

#if DEBUG && targetEnvironment(simulator)
    import UIKit

    // MARK: - BrowserMobileCheckHands

    /// Fingers and keys for a check. They go to the simulator's system as events of its touch screen and of a keyboard,
    /// not to the app, so whatever lies over a control takes them, as it does a person's.
    @available(iOS 16,*) @MainActor final class BrowserMobileCheckHands {
        // MARK: Private

        private typealias Place = BrowserMobileCheckEvents.Place

        private static let modifiers: [String: UInt32] = [
            "control": 0xE0, "ctrl": 0xE0, "shift": 0xE1, "alt": 0xE2, "option": 0xE2, "meta": 0xE3, "cmd": 0xE3,
            "command": 0xE3, "mod": 0xE3,
        ]
        private static let names: [String: UInt32] = [
            "enter": 0x28, "escape": 0x29, "backspace": 0x2A, "tab": 0x2B, "space": 0x2C, "delete": 0x4C,
            "arrowright": 0x4F, "arrowleft": 0x50, "arrowdown": 0x51, "arrowup": 0x52,
        ]
        private static let keys: [String: UInt32] = {
            var keys = names
            for (index, letter) in "abcdefghijklmnopqrstuvwxyz"
                .enumerated() { keys[String(letter)] = 0x04 + UInt32(index) }
            for (index, digit) in "1234567890".enumerated() { keys[String(digit)] = 0x1E + UInt32(index) }
            for (mark, usage) in ["-": 0x2D, "=": 0x2E, ",": 0x36, ".": 0x37, "/": 0x38] as [String: UInt32] {
                keys[mark] = usage
            }
            return keys
        }()

        private let events = BrowserMobileCheckEvents()

        private static func focusedField() -> (any UITextInput)? {
            UIApplication.shared
.connectedScenes
.compactMap { $0 as? UIWindowScene }
.flatMap(\.windows)
.lazy
                .compactMap(focused(in:))
.first
        }

        private static func type(_ key: String, in field: any UITextInput) -> Bool {
            switch key.lowercased() {
            case "backspace": field.deleteBackward()
            case "enter":
                guard let field = field as? UITextField else {
                    insert("\n", in: field)
                    break
                }
                if field.delegate?
                    .textFieldShouldReturn?(field) ?? true { field.sendActions(for: .editingDidEndOnExit) }
            case "space": insert(" ", in: field)
            default:
                guard key.count == 1 else { return false }
                insert(key, in: field)
            }
            return true
        }

        private static func insert(_ text: String, in field: any UITextInput) {
            if let area = field as? UITextView,
               area.delegate?.textView?(area, shouldChangeTextIn: area.selectedRange, replacementText: text) == false
            {
                return
            }
            field.insertText(text)
        }

        private static func focused(in view: UIView) -> (any UITextInput)? {
            if view.isFirstResponder { return view as? any UITextInput }
            return view.subviews.lazy.compactMap(focused(in:)).first
        }

        private static func isAtEdge(_ point: CGPoint) -> Bool {
            min(point.x, point.y, 1 - point.x, 1 - point.y) < 0.015
        }

        /// The point `progress` (0 to 1) of the way along a path, every part of it taking the same time.
        private static func place(on path: [CGPoint], at progress: Double) -> CGPoint {
            guard path.count > 1 else { return path[0] }
            let position = progress * Double(path.count - 1)
            let index = min(Int(position), path.count - 2)
            let share = position - Double(index)
            let (from, to) = (path[index], path[index + 1])
            return CGPoint(x: from.x + (to.x - from.x) * share, y: from.y + (to.y - from.y) * share)
        }

        // MARK: Internal

        func touch(_ parameters: BrowserMobileCheckParameters) async throws {
            let paths = try parameters.paths("fingers")
            let hold = parameters.double("hold") ?? 0
            let duration = parameters.double("duration") ?? 0.25
            let panel = try panel()
            for tap in 0..<max(1, Int(parameters.double("count") ?? 1)) {
                // Two taps count as one double tap within 0.35 s.
                if tap > 0 { try await Task.sleep(for: .milliseconds(80)) }
                try await play(paths.map { $0.map(panel) }, hold: hold, duration: duration)
            }
        }

        func turn(to orientation: UIDeviceOrientation) throws { try events.turn(to: orientation) }

        /// With a text field focused, a letter, Enter and Backspace are the on-screen keyboard's. Any other key is a
        /// hardware keyboard's, and as with a real one, the on-screen keyboard leaves at the first.
        func press(_ key: String, modifiers: [String]) async throws {
            if modifiers.isEmpty, let field = Self.focusedField(), Self.type(key, in: field) { return }
            guard let usage = Self.keys[key.lowercased()] else {
                throw BrowserMobileCheckError(
                    "\(key) is no key: a letter, a digit or \(Self.names.keys.sorted().joined(separator: ", ")).",
                )
            }
            let held = try modifiers.map { name in
                guard let usage = Self.modifiers[name.lowercased()] else {
                    throw BrowserMobileCheckError("\(name) is not a modifier: use Shift, Control, Alt or Meta.")
                }
                return usage
            }
            for modifier in held { try events.key(modifier, isDown: true) }
            try events.key(usage, isDown: true)
            try await Task.sleep(for: .milliseconds(30))
            try events.key(usage, isDown: false)
            for modifier in held.reversed() { try events.key(modifier, isDown: false) }
        }

        /// Puts `text` in place of what the focused field in `view` holds, as a paste does: the field's delegate is
        /// asked, and the field tells of the change.
        func fill(_ text: String, in view: UIView) throws {
            guard let field = Self.focused(in: view) else {
                throw BrowserMobileCheckError("It takes no text: nothing in it has the keyboard.")
            }
            guard let all = field.textRange(from: field.beginningOfDocument, to: field.endOfDocument) else {
                throw BrowserMobileCheckError("It takes no text.")
            }
            let length = (field.text(in: all) ?? "").utf16.count
            let range = NSRange(location: 0, length: length)
            if let field = field as? UITextField,
               field.delegate?.textField?(field, shouldChangeCharactersIn: range, replacementString: text) == false
            {
                return
            }
            if let area = field as? UITextView,
               area.delegate?.textView?(area, shouldChangeTextIn: range, replacementText: text) == false
            {
                return
            }
            field.selectedTextRange = all
            if text.isEmpty {
                if length > 0 { field.deleteBackward() }
            } else {
                field.insertText(text)
            }
        }

        /// From a point of the screen to a share of the glass, which does not turn with the interface.
        private func panel() throws -> (CGPoint) -> CGPoint {
            let scenes = UIApplication.shared.connectedScenes.compactMap { $0 as? UIWindowScene }
            guard let screen = (scenes.first { $0.activationState == .foregroundActive } ?? scenes.first)?.screen else {
                throw BrowserMobileCheckError("No window.")
            }
            let glass = screen.fixedCoordinateSpace
            return { point in
                let place = screen.coordinateSpace.convert(point, to: glass)
                return CGPoint(x: place.x / glass.bounds.width, y: place.y / glass.bounds.height)
            }
        }

        private func play(_ paths: [[CGPoint]], hold: Double, duration: Double) async throws {
            func places(_ progress: Double) -> [Place] {
                paths.map { (Self.place(on: $0, at: progress), Self.isAtEdge($0[0])) }
            }
            try events.fingers(places(0), phase: .down)
            // A touch shorter than a frame or two is no tap to some recognizers.
            try await Task.sleep(for: .seconds(max(hold, 0.04)))
            if paths.contains(where: { $0.count > 1 }) {
                let clock = ContinuousClock()
                let start = clock.now
                let steps = max(2, Int(duration * 60))
                for step in 1...steps {
                    let progress = Double(step) / Double(steps)
                    try await clock.sleep(until: start + .seconds(duration * progress))
                    try events.fingers(places(progress), phase: .moved)
                }
            }
            try events.fingers(places(1), phase: .up)
        }
    }

    // MARK: - BrowserMobileCheckEvents

    /// The simulator's own input events (IOKit's HID events, which have no public interface on iOS).
    @MainActor private final class BrowserMobileCheckEvents {
        // MARK: Internal

        /// Where a finger is, and whether it came onto the glass at its edge.
        typealias Place = (point: CGPoint, fromEdge: Bool)

        enum Phase { case down, moved, up }

        // MARK: Private

        private typealias Event = Unmanaged<CFTypeRef>
        private typealias MakeClient = @convention(c) (CFAllocator?) -> Event?
        private typealias Dispatch = @convention(c) (CFTypeRef, CFTypeRef) -> Void
        private typealias MakeDigitizer = @convention(c) (
            CFAllocator?, UInt64, UInt32, UInt32, UInt32, UInt32, UInt32, Double, Double, Double, Double, Double, Bool,
            Bool, UInt32,
        ) -> Event?
        private typealias MakeFinger = @convention(c) (
            CFAllocator?, UInt64, UInt32, UInt32, UInt32, Double, Double, Double, Double, Double, Bool, Bool, UInt32,
        ) -> Event?
        private typealias MakeKeyboard = @convention(c) (CFAllocator?, UInt64, UInt32, UInt32, Bool, UInt32) -> Event?
        private typealias Append = @convention(c) (CFTypeRef, CFTypeRef, UInt32) -> Void
        private typealias SetInteger = @convention(c) (CFTypeRef, UInt32, Int) -> Void
        private typealias CopyServices = @convention(c) (CFTypeRef) -> Unmanaged<CFArray>?
        private typealias RegistryID = @convention(c) (CFTypeRef) -> Unmanaged<CFTypeRef>?
        private typealias CopyProperty = @convention(c) (CFTypeRef, CFString) -> Event?
        private typealias SetSender = @convention(c) (CFTypeRef, UInt64) -> Void

        private struct Kit {
            let client: CFTypeRef
            let dispatch: Dispatch
            let digitizer: MakeDigitizer
            let finger: MakeFinger
            let keyboard: MakeKeyboard
            let append: Append
            let setInteger: SetInteger
            let setSender: SetSender
            /// The simulator's own touch screen and keyboard: the system drops an event from a device it does not know.
            let screen: UInt64
            let keyboardDevice: UInt64
        }

        private var kit: Kit?

        func fingers(_ places: [Place], phase: Phase) throws {
            let kit = try loaded()
            // What the event tells: 1 the finger came or left, 2 it touches or lets go, 4 it moved.
            let mask: UInt32 = phase == .moved ? 4 : 3
            let touches = phase != .up
            let now = mach_absolute_time()
            // 3 is a hand, which holds an event for each finger.
            guard let hand = kit.digitizer(nil, now, 3, 0, 0, mask, 0, 0, 0, 0, 0, 0, touches, touches, 0) else {
                throw BrowserMobileCheckError("The system made no touch event.")
            }
            kit.setSender(hand.takeUnretainedValue(), kit.screen)
            // The touch screen is built into the display.
            kit.setInteger(hand.takeUnretainedValue(), 0x000B_0019, 1)
            for (index, place) in places.enumerated() {
                let number = UInt32(index)
                let point = place.point
                // The glass itself tells of a finger that came over its edge, and an edge swipe starts from nothing
                // else.
                let mask = place.fromEdge ? mask | 0x800 : mask
                guard let finger = kit.finger(
                    nil, now, number + 1, number + 2, mask, point.x, point.y, 0, 0, 0, touches, touches, 0,
                ) else { continue }
                kit.append(hand.takeUnretainedValue(), finger.takeUnretainedValue(), 0)
                finger.release()
            }
            kit.dispatch(kit.client, hand.takeUnretainedValue())
            hand.release()
        }

        /// Turns the simulator itself, as its Rotate commands do: iPadOS lets no app turn its own window. SpringBoard
        /// takes the message at the port the Simulator app sends it to.
        func turn(to orientation: UIDeviceOrientation) throws {
            typealias LookUp = @convention(c) (mach_port_t, UnsafePointer<CChar>, UnsafeMutablePointer<mach_port_t>)
                -> kern_return_t
            let everywhere = UnsafeMutableRawPointer(bitPattern: -2)
            guard let symbol = dlsym(everywhere, "bootstrap_look_up"),
                  let bootstrap = dlsym(everywhere, "bootstrap_port")?.load(as: mach_port_t.self)
            else { throw BrowserMobileCheckError("This simulator has no bootstrap_look_up.") }
            var port = mach_port_t()
            let found = unsafeBitCast(symbol, to: LookUp.self)(bootstrap, "PurpleWorkspacePort", &port)
            guard found == KERN_SUCCESS else {
                throw BrowserMobileCheckError("This simulator does not turn from inside an app (\(found)).")
            }
            defer { mach_port_deallocate(mach_task_self_, port) }
            let size = 108
            let message = UnsafeMutableRawPointer.allocate(byteCount: size, alignment: 8)
            defer { message.deallocate() }
            message.initializeMemory(as: UInt8.self, repeating: 0, count: size)
            message.storeBytes(of: mach_msg_header_t(
                msgh_bits: mach_msg_bits_t(MACH_MSG_TYPE_COPY_SEND), msgh_size: mach_msg_size_t(size),
                msgh_remote_port: port, msgh_local_port: 0, msgh_voucher_port: 0, msgh_id: 0x7B,
            ), as: mach_msg_header_t.self)
            // A GSEvent from the host: "the device is turned", with four bytes that say how.
            message.storeBytes(of: 0x20000 | 50, toByteOffset: 0x18, as: UInt32.self)
            message.storeBytes(of: 4, toByteOffset: 0x48, as: UInt32.self)
            message.storeBytes(of: UInt32(orientation.rawValue), toByteOffset: 0x4C, as: UInt32.self)
            let sent = mach_msg(
                message.assumingMemoryBound(to: mach_msg_header_t.self), MACH_SEND_MSG | MACH_SEND_TIMEOUT,
                mach_msg_size_t(size), 0, 0, 1000, 0,
            )
            guard sent == KERN_SUCCESS else { throw BrowserMobileCheckError("The simulator did not turn (\(sent)).") }
        }

        func key(_ usage: UInt32, isDown: Bool) throws {
            let kit = try loaded()
            guard let event = kit.keyboard(nil, mach_absolute_time(), 7, usage, isDown, 0) else {
                throw BrowserMobileCheckError("The system made no key event.")
            }
            kit.setSender(event.takeUnretainedValue(), kit.keyboardDevice)
            kit.dispatch(kit.client, event.takeUnretainedValue())
            event.release()
        }

        private func loaded() throws -> Kit {
            if let kit { return kit }
            let library = dlopen("/System/Library/Frameworks/IOKit.framework/IOKit", RTLD_NOW)
            func find<Function>(_ name: String, as _: Function.Type) throws -> Function {
                guard let symbol = dlsym(library, name) else {
                    throw BrowserMobileCheckError("This simulator has no \(name).")
                }
                return unsafeBitCast(symbol, to: Function.self)
            }
            guard let client = try find("IOHIDEventSystemClientCreate", as: MakeClient.self)(nil)?.takeRetainedValue()
            else { throw BrowserMobileCheckError("This simulator takes no input events from an app.") }
            let number = try find("IOHIDServiceClientGetRegistryID", as: RegistryID.self)
            let property = try find("IOHIDServiceClientCopyProperty", as: CopyProperty.self)
            let services = try find("IOHIDEventSystemClientCopyServices", as: CopyServices.self)(client)?
                .takeRetainedValue() as? [CFTypeRef] ?? []
            func device(page: Int, usage: Int, called name: String) throws -> UInt64 {
                let device = services.first { service in
                    property(service, "PrimaryUsagePage" as CFString)?.takeRetainedValue() as? Int == page
                        && property(service, "PrimaryUsage" as CFString)?.takeRetainedValue() as? Int == usage
                }
                guard let id = device.flatMap({ number($0)?.takeUnretainedValue() as? NSNumber }) else {
                    throw BrowserMobileCheckError("This simulator shows the app no \(name).")
                }
                return id.uint64Value
            }
            let kit = try Kit(
                client: client,
                dispatch: find("IOHIDEventSystemClientDispatchEvent", as: Dispatch.self),
                digitizer: find("IOHIDEventCreateDigitizerEvent", as: MakeDigitizer.self),
                finger: find("IOHIDEventCreateDigitizerFingerEvent", as: MakeFinger.self),
                keyboard: find("IOHIDEventCreateKeyboardEvent", as: MakeKeyboard.self),
                append: find("IOHIDEventAppendEvent", as: Append.self),
                setInteger: find("IOHIDEventSetIntegerValue", as: SetInteger.self),
                setSender: find("IOHIDEventSetSenderID", as: SetSender.self),
                screen: device(page: 0x0D, usage: 0x04, called: "touch screen"),
                keyboardDevice: device(page: 0x01, usage: 0x06, called: "keyboard"),
            )
            self.kit = kit
            return kit
        }
    }
#endif
