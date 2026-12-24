// ax.swift

// The parity check's accessibility helper (docs/gpui-parity.md). The AppKit and GPUI windows name their controls with
// the
// same identifiers (`browser.sidebar.tab.<id>`, `browser.site.back`), so one scenario finds them in both.
//
//   ax list PID [PREFIX]   JSON lines: {"id", "role", "label", "frame": [x, y, w, h]} of every element whose
//                          identifier starts with PREFIX, in tree order; frames in screen points
//   ax dump PID [PREFIX]   JSON lines of the same elements with their accessibility structure: role, subrole,
//                          value, title, description, help and the roles of their ancestors up to the window
//   ax press PID ID        AXPress on the first element with that identifier
//   ax press PID ID --timed  also prints the time of the action in ms of CLOCK_UPTIME_RAW
//   ax showmenu PID ID     AXShowMenu on it: its context menu, as a right click opens it
//   ax key PID COMBO...    posts each combo (`cmd+s`, `escape`, `cmd+alt+right`) to the process; prints the time
//                          of the first, in ms of CLOCK_UPTIME_RAW
//   ax escape PID WINDOW   sends plain Escape to this window even when the background process has no key window
//   ax keycode PID COMBO   posts by physical key and modifiers alone, so AppKit translates the key equivalent
//   ax type PID TEXT       posts TEXT key by key
//   ax flags PID [MODS]    posts a change of the modifier keys held to MODS (`ctrl`), or to none
//   ax menu PID TITLE...   presses the menu item at that path of titles (a trailing … may be left out)
//   ax menubar PID         the app menus, one item a line: its path of titles, then its shortcut (`⇧⌘N`)
//   ax fillfield PID TEXT  sets an alert's text field to TEXT
//   ax presslabel PID LABEL  presses the first button labelled LABEL in any window
//   ax haslabel PID LABEL    checks for that button without pressing it
//   ax topat PID X Y       the pid owning the topmost window at that screen point (top-left origin), or nothing
//   ax prompts 0           the system's prompts on screen (privacy, keychain): owner and frame (top-left origin)
//
// Keys carry their Latin character, so the user's keyboard layout does not change what the app reads. A combo that
// is a menu item's key equivalent presses that item, as the key would in an active app: a background app's menus get
// no key events.
//
// Reads and presses go to the process, so the app stays in the background.
import AppKit
import ApplicationServices
import Foundation

let keyCodes: [String: CGKeyCode] = [
    "a": 0, "s": 1, "d": 2, "f": 3, "h": 4, "g": 5, "z": 6, "x": 7, "c": 8, "v": 9, "b": 11, "q": 12, "w": 13,
    "e": 14, "r": 15, "y": 16, "t": 17, "1": 18, "2": 19, "3": 20, "4": 21, "6": 22, "5": 23, "=": 24, "9": 25,
    "7": 26, "-": 27, "8": 28, "0": 29, "]": 30, "o": 31, "u": 32, "[": 33, "i": 34, "p": 35, "return": 36, "l": 37,
    "j": 38, "'": 39, "k": 40, ";": 41, "\\": 42, ",": 43, "/": 44, "n": 45, "m": 46, ".": 47, "tab": 48, "space": 49,
    "`": 50, "delete": 51, "escape": 53, "left": 123, "right": 124, "down": 125, "up": 126,
    "forwarddelete": 117, "home": 115, "end": 119, "pageup": 116, "pagedown": 121,
]
let modifierFlags: [String: CGEventFlags] = [
    "cmd": .maskCommand, "shift": .maskShift, "alt": .maskAlternate, "ctrl": .maskControl,
]
let characters: [String: String] = ["return": "\r", "tab": "\t", "space": " ", "escape": "\u{1b}", "delete": "\u{7f}"]

func milliseconds() -> Double { Double(clock_gettime_nsec_np(CLOCK_UPTIME_RAW)) / 1e6 }

/// Ends once the window server has passed on what was posted: it drops what still waits there from a process that has
/// ended, on a busy Mac the last letters of a text and its Return.
func finish() -> Never {
    // It answers in turn, after the events.
    _ = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID)
    usleep(100_000)
    exit(0)
}

/// The first CGEvent can take several frames to create. Time the key down at dispatch.
func post(_ combo: String, to pid: pid_t) -> Double? {
    // `cmd+t@е`: the key's event carries those characters instead of its Latin one, as under another keyboard layout
    // (the Russian one's letter on that key), so shortcuts are checked by the key's position.
    if let at = combo.range(of: "@", options: .backwards), at.lowerBound != combo.startIndex,
       combo.index(after: at.lowerBound) != combo.endIndex
    {
        return post(String(combo[..<at.lowerBound]), to: pid, characters: String(combo[at.upperBound...]))
    }
    return post(combo, to: pid, characters: nil)
}

func post(_ combo: String, to pid: pid_t, characters layoutCharacters: String?) -> Double? {
    // Characters typed with Shift, by the key under them.
    let shifted: [String: String] = [
        ":": ";",
        "?": "/",
        "_": "-",
        "+": "=",
        "&": "7",
        "%": "5",
        "#": "3",
        "*": "8",
        "~": "`",
        "!": "1",
        "(": "9",
        ")": "0",
        "{": "[",
        "}": "]",
        "\"": "'",
        "<": ",",
        ">": ".",
        "|": "\\",
        "@": "2",
        "$": "4",
        "^": "6",
    ]
    var parts = combo == "+" ? ["+"] : combo.split(separator: "+").map(String.init)
    let typed = parts.last ?? ""
    var shift = false
    if let base = shifted[typed] {
        parts[parts.count - 1] = base
        shift = true
    }
    parts = parts.map { $0.count > 1 ? $0.lowercased() : $0 }
    guard let key = parts.last, let code = keyCodes[key.lowercased()] else { return nil }
    var flags = CGEventFlags()
    if shift || (key.count == 1 && key != key.lowercased()) {
        flags.insert(.maskShift)
    }
    for part in parts.dropLast() {
        guard let flag = modifierFlags[part] else { return nil }
        flags.insert(flag)
    }
    let text = layoutCharacters ?? characters[key] ?? (shift ? typed : key.count == 1 ? key : "")
    var sent: Double?
    for down in [true, false] {
        guard let event = CGEvent(keyboardEventSource: nil, virtualKey: code, keyDown: down) else { return nil }
        event.flags = flags
        if !text.isEmpty {
            let units = Array(text.utf16)
            event.keyboardSetUnicodeString(stringLength: units.count, unicodeString: units)
        }
        if down { sent = milliseconds() }
        event.postToPid(pid)
        usleep(8000)
    }
    return sent
}

func attribute(_ element: AXUIElement, _ name: String) -> CFTypeRef? {
    var value: CFTypeRef?
    guard AXUIElementCopyAttributeValue(element, name as CFString, &value) == .success else { return nil }
    return value
}

func frame(_ element: AXUIElement) -> [Double]? {
    guard let position = attribute(element, kAXPositionAttribute), let size = attribute(element, kAXSizeAttribute)
    else { return nil }
    var point = CGPoint.zero
    var extent = CGSize.zero
    guard AXValueGetValue(position as! AXValue, .cgPoint, &point), AXValueGetValue(size as! AXValue, .cgSize, &extent)
    else { return nil }
    return [point.x, point.y, extent.width, extent.height].map { Double($0) }
}

func walk(_ element: AXUIElement, depth: Int = 0, _ visit: (AXUIElement) -> Bool) -> Bool {
    if !visit(element) { return false }
    guard depth < 40 else { return true }
    for child in attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
        if !walk(child, depth: depth + 1, visit) { return false }
    }
    return true
}

let arguments = CommandLine.arguments
guard arguments.count >= 3, let pid = pid_t(arguments[2]) else {
    FileHandle.standardError.write("usage: ax list PID [PREFIX] | ax press PID ID\n".data(using: .utf8)!)
    exit(2)
}

/// The window number of an accessibility window (HIServices).
@_silgen_name("_AXUIElementGetWindow")
func _AXUIElementGetWindow(_ element: AXUIElement, _ window: UnsafeMutablePointer<CGWindowID>) -> AXError

/// An event's place in its window, from the window's top left corner.
@_silgen_name("CGEventSetWindowLocation") func CGEventSetWindowLocation(_ event: CGEvent, _ location: CGPoint)

let app = AXUIElementCreateApplication(pid)
AXUIElementSetMessagingTimeout(app, 5)
var windows = attribute(app, kAXWindowsAttribute) as? [AXUIElement] ?? []
if windows.contains(where: { (attribute($0, kAXChildrenAttribute) as? [AXUIElement] ?? []).isEmpty }) {
    // GPUI's AccessKit tree arrives a moment after the first client asks, window by window (a popover's too).
    Thread.sleep(forTimeInterval: 0.5)
    windows = attribute(app, kAXWindowsAttribute) as? [AXUIElement] ?? []
}

/// The enabled menu item whose key equivalent is the combo.
func menuItem(for combo: String, in app: AXUIElement) -> AXUIElement? {
    let parts = combo.lowercased().split(separator: "+").map(String.init)
    guard let key = parts.last, parts.contains("cmd"), let code = keyCodes[key] else { return nil }
    var wanted = 0
    if parts.contains("shift") { wanted |= 1 }
    if parts.contains("alt") { wanted |= 2 }
    if parts.contains("ctrl") { wanted |= 4 }
    guard let bar = attribute(app, kAXMenuBarAttribute) else { return nil }
    var found: AXUIElement?
    _ = walk(bar as! AXUIElement) { element in
        guard found == nil else { return false }
        let modifiers = attribute(element, kAXMenuItemCmdModifiersAttribute) as? Int ?? -1
        let character = (attribute(element, kAXMenuItemCmdCharAttribute) as? String)?.lowercased()
        let virtualKey = attribute(element, kAXMenuItemCmdVirtualKeyAttribute) as? Int
        let matches = character == key || (virtualKey != nil && virtualKey == Int(code) && key.count > 1)
        if matches, modifiers == wanted, attribute(element, kAXEnabledAttribute) as? Bool ?? false {
            found = element
            return false
        }
        return true
    }
    return found
}

/// The menu bar item at a path of titles.
func menuItem(path: [String], in app: AXUIElement) -> AXUIElement? {
    guard let bar = attribute(app, kAXMenuBarAttribute) else { return nil }
    var current = bar as! AXUIElement
    for title in path {
        var found: AXUIElement?
        _ = walk(current) { element in
            guard found == nil else { return false }
            let name = (attribute(element, kAXTitleAttribute) as? String ?? "")
            if element != current, name == title || name == title + "…" || name == title + "..." {
                found = element
                return false
            }
            return true
        }
        guard let found else { return nil }
        current = found
    }
    return current
}

switch arguments[1] {
case "menu":
    guard let item = menuItem(path: Array(arguments[3...]), in: app) else {
        FileHandle.standardError.write("no menu item \(arguments[3...].joined(separator: " > "))\n".data(using: .utf8)!)
        exit(1)
    }
    exit(AXUIElementPerformAction(item, kAXPressAction as CFString) == .success ? 0 : 1)
case "escape":
    // A sheet can leave the inactive copy without a key window. Keep the real window
    // number on both events without asking the window server to bring the app forward.
    guard arguments.count == 4, pid > 0, let number = Int(arguments[3]), number > 0 else { exit(2) }
    for type in [NSEvent.EventType.keyDown, .keyUp] {
        guard let key = NSEvent.keyEvent(
            with: type, location: .zero, modifierFlags: [], timestamp: ProcessInfo.processInfo.systemUptime,
            windowNumber: number, context: nil, characters: "\u{1b}", charactersIgnoringModifiers: "\u{1b}",
            isARepeat: false, keyCode: 53,
        ), let event = key.cgEvent else { exit(1) }
        if type == .keyDown { print(String(format: "%.2f", milliseconds())) }
        event.postToPid(pid)
        usleep(8000)
    }
    finish()
case "keycode":
    // An explicit Unicode string suppresses some native key equivalents (Control-Command-J, for example).
    // The empty override leaves translation to the keyboard layout, without asking the menu to do the action.
    guard arguments.count == 4, pid > 0 else { exit(2) }
    guard let sent = post(arguments[3], to: pid, characters: "") else { exit(1) }
    print(String(format: "%.2f", sent))
    finish()
case "key", "post", "type":
    // `post` sends the keys to the process even where a menu item has them, as a view that takes them first does.
    let combos = arguments[1] != "type"
        ? Array(arguments[3...])
        : arguments[3].map { $0 == "\n" ? "return" : $0 == "\t" ? "tab" : $0 == " " ? "space" : String($0) }
    if arguments[1] == "key", combos.count == 1, let item = menuItem(for: combos[0], in: app) {
        print(String(format: "%.2f", milliseconds()))
        exit(AXUIElementPerformAction(item, kAXPressAction as CFString) == .success ? 0 : 1)
    }
    var first: Double?
    for combo in combos {
        guard let sent = post(combo, to: pid) else {
            FileHandle.standardError.write("unknown key \(combo)\n".data(using: .utf8)!)
            exit(1)
        }
        if first == nil { first = sent }
    }
    print(String(format: "%.2f", first ?? milliseconds()))
    finish()
case "flags":
    // The modifier keys held change to MODS (`ctrl`, `ctrl+shift`, or nothing for none held), as pressing or
    // letting go of one does: one flags-changed event, by the Control key's code.
    let parts = arguments.count > 3 ? arguments[3].split(separator: "+").map(String.init) : []
    var flags = CGEventFlags()
    for part in parts {
        guard let flag = modifierFlags[part] else { exit(2) }
        flags.insert(flag)
    }
    guard let event = CGEvent(keyboardEventSource: nil, virtualKey: 59, keyDown: !parts.isEmpty) else { exit(1) }
    event.type = .flagsChanged
    event.flags = flags
    print(String(format: "%.2f", milliseconds()))
    event.postToPid(pid)
    finish()
case "menuitems":
    // The open context menu's items, one a line: a separator as "—", an unavailable item marked.
    func items(_ element: AXUIElement, depth: Int) {
        let role = attribute(element, kAXRoleAttribute) as? String ?? ""
        if role == "AXMenuBar" { return }
        if role == "AXMenuItem" {
            let title = attribute(element, kAXTitleAttribute) as? String ?? ""
            let enabled = attribute(element, kAXEnabledAttribute) as? Bool ?? false
            print(title.isEmpty ? "—" : enabled ? title : "\(title) (unavailable)")
            return
        }
        guard depth < 12 else { return }
        for child in attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
            items(child, depth: depth + 1)
        }
    }
    items(app, depth: 0)
case "menubar":
    // Every item of the app's menus, by its path; a separator as "—".
    func shortcut(_ item: AXUIElement) -> String {
        guard let key = attribute(item, "AXMenuItemCmdChar" as String) as? String, !key.isEmpty else { return "" }
        // AXMenuItemCmdModifiers: 1 shift, 2 option, 4 control, 8 no command.
        let modifiers = attribute(item, "AXMenuItemCmdModifiers" as String) as? Int ?? 0
        var text = ""
        if modifiers & 4 != 0 { text += "⌃" }
        if modifiers & 2 != 0 { text += "⌥" }
        if modifiers & 1 != 0 { text += "⇧" }
        if modifiers & 8 == 0 { text += "⌘" }
        return text + key.uppercased()
    }
    func walk(_ element: AXUIElement, path: [String], depth: Int) {
        let role = attribute(element, kAXRoleAttribute) as? String ?? ""
        var path = path
        if role == "AXMenuBarItem" || role == "AXMenuItem" {
            let title = attribute(element, kAXTitleAttribute) as? String ?? ""
            path.append(title.isEmpty ? "—" : title)
            if role == "AXMenuItem" {
                let key = shortcut(element)
                print(path.joined(separator: " > ") + (key.isEmpty ? "" : "\t" + key))
            }
        }
        guard depth < 12 else { return }
        for child in attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
            walk(child, path: path, depth: depth + 1)
        }
    }
    if let bar = attribute(app, kAXMenuBarAttribute) {
        // The Apple menu is the system's.
        for item in (attribute(bar as! AXUIElement, kAXChildrenAttribute) as? [AXUIElement] ?? []).dropFirst() {
            walk(item, path: [], depth: 0)
        }
    }
case "menubarpress":
    // Presses the app menu item at that path ("Spaces > Edit Theme…") over accessibility: the app stays in the
    // background and no menu opens on screen.
    guard arguments.count > 3 else { exit(2) }
    let path = arguments[3].components(separatedBy: " > ")
    var element = attribute(app, kAXMenuBarAttribute).map { $0 as! AXUIElement }
    for title in path {
        var found: AXUIElement?
        func find(_ parent: AXUIElement, depth: Int) {
            guard found == nil, depth < 3 else { return }
            for child in attribute(parent, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
                let role = attribute(child, kAXRoleAttribute) as? String ?? ""
                if role == "AXMenuBarItem" || role == "AXMenuItem",
                   attribute(child, kAXTitleAttribute) as? String == title
                {
                    found = child
                    return
                }
                if role == "AXMenu" { find(child, depth: depth + 1) }
            }
        }
        if let parent = element { find(parent, depth: 0) }
        element = found
    }
    guard let element else {
        FileHandle.standardError.write("no menu item \(arguments[3])\n".data(using: .utf8)!)
        exit(1)
    }
    exit(AXUIElementPerformAction(element, kAXPressAction as CFString) == .success ? 0 : 1)
case "menupress":
    // Presses the open context menu's item of that title.
    guard arguments.count > 3 else { exit(2) }
    var item: AXUIElement?
    func find(_ element: AXUIElement, depth: Int) {
        guard item == nil else { return }
        let role = attribute(element, kAXRoleAttribute) as? String ?? ""
        if role == "AXMenuBar" { return }
        if role == "AXMenuItem", attribute(element, kAXTitleAttribute) as? String == arguments[3] {
            item = element
            return
        }
        guard depth < 12 else { return }
        for child in attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
            find(child, depth: depth + 1)
        }
    }
    find(app, depth: 0)
    guard let item else {
        FileHandle.standardError.write("no menu item \(arguments[3])\n".data(using: .utf8)!)
        exit(1)
    }
    exit(AXUIElementPerformAction(item, kAXPressAction as CFString) == .success ? 0 : 1)
case "list":
    let prefix = arguments.count > 3 ? arguments[3] : "browser."
    for window in windows {
        _ = walk(window) { element in
            if let id = attribute(element, kAXIdentifierAttribute) as? String, id.hasPrefix(prefix) {
                // An image-only NSButton can have an empty AXTitle and its label in AXDescription.
                let title = attribute(element, kAXTitleAttribute) as? String ?? ""
                let entry: [String: Any] = [
                    "id": id,
                    "role": attribute(element, kAXRoleAttribute) as? String ?? "",
                    "label": title.isEmpty ? (attribute(element, kAXDescriptionAttribute) as? String ?? "") : title,
                    "frame": frame(element) ?? [],
                ]
                let data = try! JSONSerialization.data(withJSONObject: entry, options: [.sortedKeys])
                print(String(data: data, encoding: .utf8)!)
            }
            return true
        }
    }
case "dump":
    let prefix = arguments.count > 3 ? arguments[3] : "browser."
    func text(_ value: CFTypeRef?) -> Any {
        switch value {
        case let string as String: string
        case let number as NSNumber: number
        case nil: NSNull()
        default: String(describing: value!)
        }
    }
    func dump(_ element: AXUIElement, ancestors: [String], depth: Int) {
        let role = attribute(element, kAXRoleAttribute) as? String ?? ""
        if let id = attribute(element, kAXIdentifierAttribute) as? String, id.hasPrefix(prefix) {
            let entry: [String: Any] = [
                "id": id,
                "role": role,
                "subrole": text(attribute(element, kAXSubroleAttribute)),
                "value": text(attribute(element, kAXValueAttribute)),
                "title": text(attribute(element, kAXTitleAttribute)),
                "description": text(attribute(element, kAXDescriptionAttribute)),
                "help": text(attribute(element, kAXHelpAttribute)),
                "ancestors": ancestors,
                "frame": frame(element) ?? [],
            ]
            let data = try! JSONSerialization.data(withJSONObject: entry, options: [.sortedKeys])
            print(String(data: data, encoding: .utf8)!)
        }
        guard depth < 40 else { return }
        for child in attribute(element, kAXChildrenAttribute) as? [AXUIElement] ?? [] {
            dump(child, ancestors: ancestors + [role], depth: depth + 1)
        }
    }
    for window in windows {
        dump(window, ancestors: [], depth: 0)
    }
case "swipe":
    // A two-finger swipe on a trackpad, posted to the process: a gesture that begins, moves `dx` points sideways
    // in steps over about 0.2 s and ends, at a screen point (top-left origin), with the precise deltas and phases
    // a trackpad gives.
    guard arguments.count > 6, let x = Double(arguments[3]), let y = Double(arguments[4]),
          let dx = Double(arguments[5]), let windowNumber = Int64(arguments[6]) else { exit(2) }
    let steps = 12
    let throughSystem = arguments.count > 7 && arguments[7] == "hid"
    // Where the window stands, for an event posted to the process: the window server gives a real one its window
    // and its place in it, and without them the process takes the event for no window.
    var windowOrigin: CGPoint?
    let listed = CGWindowListCopyWindowInfo([.optionIncludingWindow], CGWindowID(windowNumber)) as? [[String: Any]]
    var windowFrame = CGRect.zero
    if let bounds = listed?.first?[kCGWindowBounds as String] as? NSDictionary,
       CGRectMakeWithDictionaryRepresentation(bounds, &windowFrame)
    {
        windowOrigin = windowFrame.origin
    }
    func post(_ phase: Int64, _ delta: Double) {
        guard let event = CGEvent(
            scrollWheelEvent2Source: nil,
            units: .pixel,
            wheelCount: 2,
            wheel1: 0,
            wheel2: Int32(delta.rounded()),
            wheel3: 0,
        ) else { return }
        event.location = CGPoint(x: x, y: y)
        event.setIntegerValueField(.scrollWheelEventIsContinuous, value: 1)
        event.setDoubleValueField(.scrollWheelEventPointDeltaAxis2, value: delta)
        event.setDoubleValueField(.scrollWheelEventFixedPtDeltaAxis2, value: delta)
        event.setIntegerValueField(.scrollWheelEventScrollPhase, value: phase)
        // A background app takes the event for the window it names.
        event.setIntegerValueField(.mouseEventWindowUnderMousePointer, value: windowNumber)
        event.setIntegerValueField(.mouseEventWindowUnderMousePointerThatCanHandleThisEvent, value: windowNumber)
        // Through the system's event stream, as a trackpad's, to the window under the pointer; else to the process,
        // for the window by its number and the place in it (top-left origin), so it plays in the background.
        if throughSystem {
            event.post(tap: .cghidEventTap)
        } else {
            if let field = CGEventField(rawValue: 51) {
                event.setIntegerValueField(field, value: windowNumber)
            }
            if let windowOrigin {
                CGEventSetWindowLocation(event, CGPoint(x: x - windowOrigin.x, y: y - windowOrigin.y))
            }
            event.postToPid(pid)
        }
        usleep(16000)
    }
    post(1, 0) // began
    for _ in 0..<steps {
        post(2, dx / Double(steps)) // changed
    }
    post(4, 0) // ended
    finish()
case "topat":
    // What a drop at the point lands on: the frontmost ordinary window there, of any app.
    guard arguments.count > 4, let x = Double(arguments[3]), let y = Double(arguments[4]) else { exit(2) }
    let listed = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    for info in listed where (info[kCGWindowLayer as String] as? Int) == 0 {
        var frame = CGRect.zero
        guard let bounds = info[kCGWindowBounds as String] as? NSDictionary,
              CGRectMakeWithDictionaryRepresentation(bounds, &frame), frame.contains(CGPoint(x: x, y: y)),
              let owner = info[kCGWindowOwnerPID as String] as? Int32 else { continue }
        print(owner)
        break
    }
case "prompts":
    // Prompts whose buttons are the person's: a privacy prompt (UserNotificationCenter), a password or keychain
    // prompt (SecurityAgent, coreautha), an app's first-launch warning (CoreServicesUIAgent).
    let owners: Set = [
        "UserNotificationCenter",
        "SecurityAgent",
        "coreautha",
        "CoreServicesUIAgent",
        "universalAccessAuthWarn",
        "AuthenticationServicesAgent",
    ]
    let listed = CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? []
    for info in listed {
        var frame = CGRect.zero
        guard let owner = info[kCGWindowOwnerName as String] as? String, owners.contains(owner),
              let bounds = info[kCGWindowBounds as String] as? NSDictionary,
              CGRectMakeWithDictionaryRepresentation(bounds, &frame), frame.width > 40,
              frame.height > 40 else { continue }
        print(owner, Int(frame.minX), Int(frame.minY), Int(frame.width), Int(frame.height))
    }
case "raiseall":
    // Raises every window of the app over other apps' windows, back to front as the window server stacks them, so
    // they keep their order among themselves. AX's own list need not follow the stacking (the window a tab was
    // carried from could end under the one it was carried to); a window off screen goes first.
    let stacked = (CGWindowListCopyWindowInfo([.optionOnScreenOnly], kCGNullWindowID) as? [[String: Any]] ?? [])
        .compactMap { $0[kCGWindowNumber as String] as? CGWindowID }
    func depth(_ window: AXUIElement) -> Int {
        var number: CGWindowID = 0
        _ = _AXUIElementGetWindow(window, &number)
        return stacked.firstIndex(of: number) ?? Int.max
    }
    for window in windows.sorted(by: { depth($0) > depth($1) }) {
        AXUIElementPerformAction(window, kAXRaiseAction as CFString)
    }
case "pinch":
    // A pinch on a trackpad at a screen point (top-left origin): a gesture that begins, zooms by `step` in each of
    // `count` events and ends, through the system's event stream to the window under the pointer.
    guard arguments.count > 6, let x = Double(arguments[3]), let y = Double(arguments[4]),
          let count = Int(arguments[5]), let step = Double(arguments[6]) else { exit(2) }
    func pinch(_ phase: Int64, _ magnification: Double) {
        guard let event = CGEvent(source: nil), let type = CGEventType(rawValue: 29),
              let subtype = CGEventField(rawValue: 110), let amount = CGEventField(rawValue: 113),
              let stage = CGEventField(rawValue: 132) else { return }
        event.type = type
        event.location = CGPoint(x: x, y: y)
        // A magnification gesture, its amount and phase.
        event.setIntegerValueField(subtype, value: 8)
        event.setDoubleValueField(amount, value: magnification)
        event.setIntegerValueField(stage, value: phase)
        event.post(tap: .cghidEventTap)
        usleep(16000)
    }
    pinch(1, 0) // began
    for _ in 0..<count {
        pinch(2, step) // changed
    }
    pinch(4, 0) // ended
    finish()
case "fillfield":
    // A prompt can be a standalone alert or a sheet under a titled browser window.
    // Restrict the search to the dialog so a page's own text field cannot receive the answer.
    guard arguments.count > 3 else { exit(2) }
    var field: AXUIElement?
    for window in windows where field == nil {
        // The engine host also exposes an AXDialog, with its own address field.
        let sheets = (attribute(window, kAXChildrenAttribute) as? [AXUIElement] ?? []).filter {
            attribute($0, kAXRoleAttribute) as? String == "AXSheet"
        }
        let standalone = ((attribute(window, kAXTitleAttribute) as? String) ?? "").isEmpty
            && (attribute(window, kAXSubroleAttribute) as? String) == "AXDialog"
        for dialog in sheets + (standalone ? [window] : []) where field == nil {
            _ = walk(dialog) { child in
                if attribute(child, kAXRoleAttribute) as? String == "AXTextField" {
                    field = child
                    return false
                }
                return true
            }
        }
    }
    guard let field else {
        FileHandle.standardError.write("no alert field\n".data(using: .utf8)!)
        exit(1)
    }
    exit(
        AXUIElementSetAttributeValue(field, kAXValueAttribute as CFString, arguments[3] as CFString) == .success
            ? 0
            : 1,
    )
case "focus":
    // Puts the keyboard in the element with this identifier, as a click in a text field does: a window in the
    // background gives none of its fields the keyboard on its own.
    guard arguments.count > 3 else { exit(2) }
    var target: AXUIElement?
    for window in windows where target == nil {
        _ = walk(window) { element in
            if attribute(element, kAXIdentifierAttribute) as? String == arguments[3] {
                target = element
                return false
            }
            return true
        }
    }
    guard let target else {
        FileHandle.standardError.write("no element \(arguments[3])\n".data(using: .utf8)!)
        exit(1)
    }
    exit(AXUIElementSetAttributeValue(target, kAXFocusedAttribute as CFString, kCFBooleanTrue) == .success ? 0 : 1)
case "haslabel", "presslabel":
    // Presses the first button labelled so in any of the app's windows, popovers included: for controls AppKit
    // gives no identifier, as the theme editor's.
    guard arguments.count > 3 else { exit(2) }
    var labelled: AXUIElement?
    for window in windows where labelled == nil {
        _ = walk(window) { element in
            let role = attribute(element, kAXRoleAttribute) as? String ?? ""
            // Its title, or its description: a button titled "Aa" may describe itself as "Change Font".
            let labels = [kAXTitleAttribute, kAXDescriptionAttribute].compactMap { attribute(element, $0) as? String }
            if role == "AXButton", labels.contains(arguments[3]) {
                labelled = element
                return false
            }
            return true
        }
    }
    guard let labelled else {
        FileHandle.standardError.write("no button \(arguments[3])\n".data(using: .utf8)!)
        exit(1)
    }
    if arguments[1] == "haslabel" { exit(0) }
    exit(AXUIElementPerformAction(labelled, kAXPressAction as CFString) == .success ? 0 : 1)
case "pressradio":
    // Presses the first radio button whose label is this or starts with it and a comma: the welcome's browser
    // tiles, read as their name and when they were used.
    guard arguments.count > 3 else { exit(2) }
    var radio: AXUIElement?
    for window in windows where radio == nil {
        _ = walk(window) { element in
            let role = attribute(element, kAXRoleAttribute) as? String ?? ""
            let labels = [kAXTitleAttribute, kAXDescriptionAttribute].compactMap { attribute(element, $0) as? String }
            if role == "AXRadioButton",
               labels.contains(where: { $0 == arguments[3] || $0.hasPrefix(arguments[3] + ", ") })
            {
                radio = element
                return false
            }
            return true
        }
    }
    guard let radio else {
        FileHandle.standardError.write("no radio button \(arguments[3])\n".data(using: .utf8)!)
        exit(1)
    }
    exit(AXUIElementPerformAction(radio, kAXPressAction as CFString) == .success ? 0 : 1)
case "closewindow", "presstoolbar":
    // `closewindow PID X Y [WINDOW]`: the close button of the window whose top left is at X, Y (points from the
    // primary screen's top left). `presstoolbar PID X Y TITLE`: that window's toolbar button titled TITLE. Both press
    // over accessibility, as a click from cua-driver would make the copy active for a moment.
    guard arguments.count > 4, let x = Double(arguments[3]), let y = Double(arguments[4]) else { exit(2) }
    func origin(_ window: AXUIElement) -> CGPoint? {
        guard let value = attribute(window, kAXPositionAttribute) else { return nil }
        var point = CGPoint.zero
        return AXValueGetValue(value as! AXValue, .cgPoint, &point) ? point : nil
    }
    // `closewindow PID X Y WINDOW`: the window with that window number, where two share a corner.
    let number = arguments[1] == "closewindow" && arguments.count > 5 ? CGWindowID(arguments[5]) : nil
    let placed = windows.filter {
        guard origin($0).map({ abs($0.x - x) < 2 && abs($0.y - y) < 2 }) ?? false else { return false }
        var id = CGWindowID(0)
        return number == nil || (_AXUIElementGetWindow($0, &id) == .success && id == number)
    }
    guard var window = placed.first else {
        FileHandle.standardError.write("no window at \(x), \(y)\n".data(using: .utf8)!)
        exit(1)
    }
    var target: AXUIElement?
    if arguments[1] == "closewindow" {
        // The window's own close button, which both interfaces draw and name `browser.window.control.0`: the system's
        // stays hidden in the browser window, where pressing it closes a tab. A window without one has the system's.
        // Of the windows at that place, the one with that button: another window riding along with the browser
        // window may share its corner.
        for candidate in placed where target == nil {
            _ = walk(candidate) { element in
                guard target == nil else { return false }
                if attribute(element, kAXIdentifierAttribute) as? String == "browser.window.control.0" {
                    target = element
                    window = candidate
                    return false
                }
                return true
            }
        }
        if target == nil, let button = attribute(window, kAXCloseButtonAttribute) {
            target = (button as! AXUIElement)
        }
    } else if arguments.count > 5 {
        _ = walk(window) { element in
            guard target == nil else { return false }
            guard attribute(element, kAXRoleAttribute) as? String == "AXToolbar" else { return true }
            _ = walk(element) { item in
                if target == nil, attribute(item, kAXRoleAttribute) as? String == "AXButton",
                   attribute(item, kAXTitleAttribute) as? String == arguments[5]
                {
                    target = item
                }
                return target == nil
            }
            return false
        }
    }
    guard let target else {
        FileHandle.standardError.write("no such button\n".data(using: .utf8)!)
        exit(1)
    }
    AXUIElementSetMessagingTimeout(app, 2)
    let result = AXUIElementPerformAction(target, kAXPressAction as CFString)
    exit(result == .success || result == .cannotComplete ? 0 : 1)
case "press", "showmenu":
    guard arguments.count > 3 else { exit(2) }
    var found: AXUIElement?
    for window in windows where found == nil {
        _ = walk(window) { element in
            if attribute(element, kAXIdentifierAttribute) as? String == arguments[3] {
                found = element
                return false
            }
            return true
        }
    }
    guard let found else {
        FileHandle.standardError.write("no element \(arguments[3])\n".data(using: .utf8)!)
        exit(1)
    }
    let action = arguments[1] == "showmenu" ? kAXShowMenuAction : kAXPressAction
    var names: CFArray?
    AXUIElementCopyActionNames(found, &names)
    let listed = (names as? [String] ?? []).contains(action)
    // GPUI's accessibility adapter lists no show-menu action, and answers one with success doing nothing.
    if arguments[1] == "showmenu", !listed {
        FileHandle.standardError.write("\(arguments[3]) has no show-menu action\n".data(using: .utf8)!)
        exit(3)
    }
    // A menu runs its own loop until it is chosen from or dismissed, so the call returns as it opens.
    AXUIElementSetMessagingTimeout(app, 1)
    let moment = milliseconds()
    let result = AXUIElementPerformAction(found, action as CFString)
    if arguments[1] == "press", arguments.count == 5, arguments[4] == "--timed" { print(moment) }
    exit(result == .success || result == .cannotComplete ? 0 : 1)
default:
    exit(2)
}
