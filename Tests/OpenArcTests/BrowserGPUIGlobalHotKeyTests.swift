// BrowserGPUIGlobalHotKeyTests.swift

import AppKit
import Testing

// MARK: - BrowserGPUIGlobalHotKeyTests

@MainActor struct BrowserGPUIGlobalHotKeyTests {
    private let shortcut = BrowserKeyboardShortcut("n", modifiers: [.command, .option])

    @Test func theKeyIsHeldOnlyWhileTheSwitchIsOn() {
        let browser = ["OpenArc"]
        #expect(BrowserGPUIGlobalHotKey
            .shortcutToHold(enabled: true, shortcut: shortcut, arguments: browser) == shortcut)
        #expect(BrowserGPUIGlobalHotKey.shortcutToHold(enabled: false, shortcut: shortcut, arguments: browser) == nil)
    }

    @Test func aChangedShortcutIsTheOneToHoldAndAnUnassignedOneIsNone() {
        let changed = BrowserKeyboardShortcut("m", modifiers: [.command, .control])
        #expect(BrowserGPUIGlobalHotKey
            .shortcutToHold(enabled: true, shortcut: changed, arguments: ["OpenArc"]) == changed)
        #expect(BrowserGPUIGlobalHotKey
            .shortcutToHold(enabled: true, shortcut: .unassigned, arguments: ["OpenArc"]) == nil)
    }

    @Test func aWebAppsLaunchHoldsNoKey() {
        #expect(BrowserGPUIGlobalHotKey.shortcutToHold(
            enabled: true,
            shortcut: shortcut,
            arguments: ["OpenArc", "--web-app-bundle=/Applications/Mail.app"],
        ) == nil)
    }
}
