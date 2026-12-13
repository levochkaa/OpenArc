// BrowserScreenSharePickerTests.swift

import AppKit
import Testing

// MARK: - BrowserScreenSharePickerTests

@MainActor struct BrowserScreenSharePickerTests {
    @Test func aSourceTileIsOneButtonAssistiveAppsCanPress() {
        var chosen = [(String, Bool)]()
        let tile = BrowserScreenShareTile(source: .window(id: 7, title: "Notes", app: "TextEdit")) { tile, confirms in
            chosen.append((tile.source.mediaID, confirms))
        }
        #expect(tile.isAccessibilityElement())
        #expect(tile.accessibilityRole() == .button)
        #expect(tile.accessibilityLabel() == "Notes, TextEdit")
        #expect(tile.subviews.allSatisfy { !$0.isAccessibilityElement() }, "Its labels are read as the button")
        #expect(tile.accessibilityPerformPress())
        #expect(
            chosen.count == 1 && chosen[0].0 == "window:7:0" && chosen[0].1 == false,
            "A press chooses, it doesn't share",
        )
        tile.isChosen = true
        #expect(tile.isAccessibilitySelected())

        let screen = BrowserScreenShareTile(source: .screen(id: 1, title: "Entire Screen")) { _, _ in }
        #expect(screen.accessibilityLabel() == "Entire Screen")
    }

    @Test func aTabKeepsItsSourceAndShowsItsSite() {
        let tab = BrowserScreenShareTab(
            mediaID: "tab:2", title: "Notes", urlString: "https://www.example.org/notes", faviconURLString: nil,
        )
        #expect(tab.source.mediaID == "tab:2")
        #expect(tab.source.title == "Notes")
        #expect(tab.source.detail == "example.org")
        #expect(BrowserScreenShareTab.canShareURLString(tab.urlString))
        #expect(!BrowserScreenShareTab.canShareURLString("openarc://settings"))
    }

    @Test func missingWindowCancelsOnlyOnce() {
        var answers = [String?]()
        let picker = BrowserScreenSharePicker(window: nil, origin: "https://example.org", tabs: []) {
            answers.append($0)
        }
        picker.present()
        picker.cancel()
        #expect(answers.count == 1 && answers[0] == nil)
    }
}
