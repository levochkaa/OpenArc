// BrowserNoteEditorTests.swift

import AppKit
import Foundation
import Testing

// MARK: - BrowserNotesModelTests

@MainActor struct BrowserNotesModelTests {
    private static func makeModel() -> (BrowserChromeModel, FakeBrowserTabDriver) {
        let driver = FakeBrowserTabDriver()
        let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserNotesModelTests"))!
        let model = BrowserChromeModel(
            tabDriver: driver,
            sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(
                tabs: [.init(urlString: "https://example.com")],
            )),
            sessionPreferencesStore: InMemorySessionPreferencesStore(storedSelectedTabIndex: 0),
            commandBarSuggestionProvider: FakeSuggestionProvider(),
            userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
            shortcutStore: BrowserShortcutStore(userDefaults: defaults),
            extensionManager: FakeBrowserExtensionManager(),
            windowTitleHandler: { _ in },
            allTabsClosedHandler: {},
        )
        model.notesStore = BrowserNotesStore()
        model.notesStore.emptyNoteGracePeriod = 0.01
        model.handleContextReady()
        driver.flushPendingCreateEvents()
        for tab in model.tabs {
            driver.emitTabCreationState(id: tab.id, state: .ready)
        }
        return (model, driver)
    }

    @Test func newNoteOpensATabAtTheTopOfToday() throws {
        let (model, driver) = Self.makeModel()
        #expect(model.isCommandBarActionAvailable(.newNote))
        #expect(!model.isCommandBarActionAvailable(.exportNotes), "Nothing to export yet")
        #expect(model.createNote())
        driver.flushPendingCreateEvents()
        let noteID = try #require(model.selectedNoteID)
        let tab = try #require(model.tabs.first { $0.id == model.selectedTabID })
        #expect(tab.urlString == "openarc://notes/\(noteID)")
        #expect(driver.createdTabRequests.last?.urlString == tab.urlString, "The engine loads the address as is")
        #expect(tab.displayTitle == BrowserStrings.noteUntitled)
        #expect(model.tabs.filter { $0.placement == .temporary }.first?.id == tab.id)

        model.notesStore.update(id: noteID, title: "Shopping")
        #expect(model.tabs.first { $0.id == tab.id }?.displayTitle == "Shopping", "The tab follows the note")
        // The engine reports the empty page's address as its title.
        driver.onTabUpdated?(tab.id, tab.urlString, tab.urlString, nil)
        #expect(model.tabs.first { $0.id == tab.id }?.displayTitle == "Shopping")
        #expect(model.isCommandBarActionAvailable(.exportNotes))
    }

    @Test func theCommandBarFindsNotesByTheirText() throws {
        let (model, driver) = Self.makeModel()
        let note = model.notesStore.createNote(title: "Ideas", markdown: "Build a **treehouse** in spring")
        let suggestions = model.noteSuggestions(for: "treehouse", maximumCount: 5)
        let suggestion = try #require(suggestions.first)
        #expect(suggestion.kind == .note)
        #expect(suggestion.displayText == "Ideas")
        #expect(suggestion.detailText?.contains("treehouse") == true)
        #expect(suggestion.systemImageName == "note.text")

        #expect(model.openNote(id: note.id))
        driver.flushPendingCreateEvents()
        let tabCount = model.tabs.count
        #expect(model.openNote(id: note.id), "An open note is selected again")
        #expect(model.tabs.count == tabCount)
    }

    @Test func closingAnEmptyNoteDeletesItAndDeletingANoteClosesItsTab() async throws {
        let (model, driver) = Self.makeModel()
        model.createNote()
        driver.flushPendingCreateEvents()
        let emptyID = try #require(model.selectedNoteID)
        let emptyTab = try #require(model.selectedTabID)
        // The window reports its notes on the next turn of the run loop.
        await Task.yield()
        try await Task.sleep(for: .milliseconds(50))
        model.closeTab(id: emptyTab, forceClose: true)
        try await Task.sleep(for: .milliseconds(150))
        #expect(model.notesStore.note(id: emptyID) == nil)

        model.createNote()
        driver.flushPendingCreateEvents()
        let keptID = try #require(model.selectedNoteID)
        model.notesStore.update(id: keptID, markdown: "text")
        model.deleteNote(id: keptID)
        #expect(model.notesStore.note(id: keptID) == nil)
        #expect(!model.tabs.contains { BrowserNoteURL.noteID(fromURLString: $0.urlString) == keptID })
    }
}

// MARK: - BrowserNoteEditorTests

@MainActor struct BrowserNoteEditorTests {
    private static func window(for view: NSView, size: NSSize, dark: Bool = false) -> NSWindow {
        let window = NSWindow(
            contentRect: NSRect(origin: .zero, size: size),
            styleMask: [.borderless],
            backing: .buffered,
            defer: false,
        )
        window.appearance = NSAppearance(named: dark ? .darkAqua : .aqua)
        view.frame = NSRect(origin: .zero, size: size)
        window.contentView = view
        view.layoutSubtreeIfNeeded()
        return window
    }
}
