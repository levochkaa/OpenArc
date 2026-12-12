// BrowserAlertTests.swift

import AppKit
import Testing

// MARK: - BrowserAlertTests

@MainActor struct BrowserAlertTests {
    @Test func aQuestionWithAnIconLaysOutAsTheCard() {
        let alert = BrowserAlert()
        alert.symbolName = "archivebox"
        alert.messageText = "Clear Archive"
        alert.informativeText = "This action is permanent."
        alert.addButton(withTitle: "Clear Archive", role: .destructive)
        alert.addButton(withTitle: BrowserStrings.cancelAction)
        alert.layout()

        let size = alert.window.contentView?.frame.size ?? .zero
        #expect(size.width == 450)
        #expect(size.height == 273, "38 + 62 + 17 + 21 + 16 + 17 + 38 + 36 + 28")

        let buttons = alert.buttons
        #expect(buttons[0].keyEquivalent == "\r")
        #expect(buttons[0].hasDestructiveAction)
        #expect(buttons[1].keyEquivalent == "\u{1b}", "Cancel answers Escape")
        // Right to left in the order added: the default at the trailing edge, 28 points from it.
        #expect(abs(buttons[0].frame.maxX - (450 - 28)) < 0.5)
        #expect(abs(buttons[1].frame.maxX - (buttons[0].frame.minX - 8)) < 0.5)
        #expect(buttons[0].frame.height == 36)
        #expect((buttons[0] as? BrowserAlertButton)?.style == .destructive)
        #expect((buttons[1] as? BrowserAlertButton)?.style == .secondary)
    }

    @Test func aPromptPutsItsFieldUnderTheTitle() {
        let alert = BrowserAlert()
        alert.messageText = "Rename"
        let field = BrowserAlert.textField(value: "Reading")
        alert.accessoryView = field
        alert.addButton(withTitle: "Rename")
        alert.addButton(withTitle: BrowserStrings.cancelAction)
        alert.layout()

        #expect(alert.window.contentView?.frame.height == 222, "55 + 21 + 24 + 36 + 22 + 36 + 28")
        #expect(field.frame.size == NSSize(width: 374, height: 36))
        #expect(field.frame.minX == 38)
        #expect((alert.buttons[0] as? BrowserAlertButton)?.style == .primary)
    }

    @Test func buttonsFitTheirTitleAndKey() {
        let alert = BrowserAlert()
        alert.messageText = "Question"
        let confirm = alert.addButton(withTitle: "Rename")
        let cancel = alert.addButton(withTitle: BrowserStrings.cancelAction)
        alert.layout()
        let font = NSFont.systemFont(ofSize: 13)
        let width = { (title: String) in ceil((title as NSString).size(withAttributes: [.font: font]).width) }
        #expect(confirm.frame.width == 12 + width("Rename") + 8 + 27 + 12)
        #expect(cancel.frame.width == 12 + width(BrowserStrings.cancelAction) + 8 + 35 + 12)
    }

    @Test func aLoneButtonAnswersEscapeWithoutShowingTheKey() {
        let alert = BrowserAlert()
        alert.messageText = "Done"
        alert.layout()
        #expect(alert.buttons.map(\.title) == ["OK"])
        let button = alert.buttons[0] as? BrowserAlertButton
        #expect(button?.answersEscape == true)
        #expect(button?.style == .primary)
    }

    @Test func anErrorBecomesTheTitleAndItsSuggestionTheMessage() {
        let error = NSError(domain: "test", code: 1, userInfo: [
            NSLocalizedDescriptionKey: "Could not save",
            NSLocalizedRecoverySuggestionErrorKey: "Try another folder.",
        ])
        let alert = BrowserAlert(error: error)
        #expect(alert.messageText == "Could not save")
        #expect(alert.informativeText == "Try another folder.")
    }
}
