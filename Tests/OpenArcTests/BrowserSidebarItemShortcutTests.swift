// BrowserSidebarItemShortcutTests.swift

import AppKit
import Testing

// MARK: - BrowserSidebarItemShortcutTests

@Suite(.serialized)
@MainActor struct BrowserSidebarItemShortcutTests {
    @Test func arrowShortcutsGoAheadOfAFocusedPage() {
        func command(_ keyCode: UInt16, _ flags: NSEvent.ModifierFlags) -> BrowserLayoutIndependentShortcutCommand? {
            BrowserKeyboardShortcutBridge.commandForLayoutIndependentDispatch(
                keyCode: keyCode,
                modifierFlags: flags.union([.numericPad, .function]),
                charactersIgnoringModifiers: "\u{F701}",
            )
        }
        #expect(command(125, [.command, .option]) == .selectNextTab)
        #expect(command(126, [.command, .option]) == .selectPreviousTab)
        #expect(command(124, [.command, .option]) == .selectNextSpace)
        #expect(command(125, [.command]) == nil, "Plain Command-Down stays with the page")
        #expect(command(125, []) == nil)
    }
}
