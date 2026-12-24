// pasteboard.swift

// The parity check's pasteboard helper (docs/gpui-parity.md). A copy started with `--parity-background` writes and
// reads a private named pasteboard instead of the person's clipboard (`BrowserMain.mm`); the run reads that one, and
// only ever counts the person's.
//
//   pasteboard count        the general pasteboard's change count; its contents are never read or written
//   pasteboard read NAME    the text on the pasteboard NAME, or nothing
//   pasteboard clear NAME   empties the pasteboard NAME
//   pasteboard write NAME TEXT  puts TEXT on the pasteboard NAME, for a copy to paste
//   pasteboard idle         seconds since the last input a person gave the Mac: keys posted to a process, as a
//                           background step's are, leave the session's count alone, unlike the HID system's idle time
import AppKit

let arguments = CommandLine.arguments
guard arguments.count >= 2 else { exit(2) }
switch arguments[1] {
case "count":
    print(NSPasteboard.general.changeCount)
case "read" where arguments.count >= 3 && arguments[2] != NSPasteboard.Name.general.rawValue:
    print(NSPasteboard(name: NSPasteboard.Name(arguments[2])).string(forType: .string) ?? "", terminator: "")
case "clear" where arguments.count >= 3 && arguments[2] != NSPasteboard.Name.general.rawValue:
    NSPasteboard(name: NSPasteboard.Name(arguments[2])).clearContents()
case "write" where arguments.count == 4 && arguments[2].hasPrefix("com.levochkaa.OpenArc.parity."):
    let pasteboard = NSPasteboard(name: NSPasteboard.Name(arguments[2]))
    pasteboard.clearContents()
    guard pasteboard.setString(arguments[3], forType: .string) else { exit(1) }
case "idle":
    print(CGEventSource.secondsSinceLastEventType(.combinedSessionState, eventType: CGEventType(rawValue: ~0)!))
default:
    exit(2)
}
