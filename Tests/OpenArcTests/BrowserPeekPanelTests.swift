// BrowserPeekPanelTests.swift

import AppKit
import Testing

// MARK: - BrowserPeekPanelTests

@Suite(.serialized)
@MainActor struct BrowserPeekPanelTests {
    @Test func optionCommandClicksIntoTheSmallWindowAreOptIn() throws {
        let defaults = try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserPeekPanelTests")))
        let store = BrowserUserPreferencesStore(userDefaults: defaults)
        #expect(!store.opensOptionCommandClicksInLittleWindow)
        store.opensOptionCommandClicksInLittleWindow = true
        #expect(defaults.bool(forKey: BrowserUserPreferencesStore.littleWindowOptionCommandClickKey))
        #expect(BrowserUserPreferencesStore(userDefaults: defaults).opensOptionCommandClicksInLittleWindow)
        #expect(!store.opensLittleWindowFromAnyApp, "The any-app shortcut is off until turned on")
    }
}

// MARK: - BrowserDevToolsDockMenuTests

@Suite(.serialized)
@MainActor struct BrowserDevToolsDockMenuTests {}

// MARK: - BrowserDevToolsWindowTitleTests

struct BrowserDevToolsWindowTitleTests {}
