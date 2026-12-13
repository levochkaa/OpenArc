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

    @Test func longMessagesScrollToTheLastAddressWithoutHidingTheButtons() throws {
        let alert = BrowserAlert()
        alert.messageText = "Share Split View"
        alert.informativeText = "Review these pages.\n\n1. https://a.example/\n\n2. https://b.example/"
        alert.addButton(withTitle: "Share")
        alert.addButton(withTitle: "Cancel", role: .cancel)
        alert.layout()
        let content = try #require(alert.window.contentView)
        #expect(!content.subviews.contains { $0 is NSScrollView })
        let address = "https://a.example/" + String(repeating: "w", count: 8000)
        alert.informativeText = (1...4).map { "\($0). \(address)/\($0)" }.joined(separator: "\n\n")
        alert.layout()
        let scroll = try #require(content.subviews.compactMap { $0 as? NSScrollView }.first)
        let field = try #require(scroll.documentView as? NSTextField)
        #expect(!scroll.drawsBackground)
        #expect(scroll.frame.height == 16 * BrowserChromeLayout.alertMessageLineHeight)
        #expect(scroll.frame.maxY < alert.buttons[0].frame.minY)
        #expect(field.stringValue == alert.informativeText)
        #expect(field.frame.width <= scroll.contentSize.width)
        #expect(field.frame.height > 10000)
        #expect(try answer(alert, code: 53, characters: "\u{1b}") == 1)
    }

    @Test func stoppingSharingRequiresChoosingTheDestructiveButton() throws {
        let alert = BrowserSettingsViewController.stopSharingAlert(title: "Reading")
        alert.layout()
        #expect(alert.buttons.map(\.title) == [BrowserStrings.shareCancel, BrowserStrings.settingsSharedLinksStop])
        #expect((alert.buttons[1] as? BrowserAlertButton)?.style == .destructive)
        #expect(alert.buttons[1].keyEquivalent.isEmpty)
        #expect(try answer(alert, code: 53, characters: "\u{1b}") == 0)
        #expect(try answer(alert, code: 36, characters: "\r") == 0)
        #expect(try answer(alert, code: 76, characters: "\u{3}", flags: .numericPad) == 0)
    }

    @Test func localizedCancellationAndDefaultUseTheAdvertisedKeys() throws {
        let alert = BrowserAlert()
        alert.addButton(withTitle: "Delete", role: .destructive)
        let cancel = alert.addButton(withTitle: "Abbrechen", role: .cancel)
        alert.layout()
        #expect(cancel.keyEquivalent == "\u{1b}")
        #expect(try answer(alert, code: 53, characters: "\u{1b}") == 1)
        #expect(try answer(alert, code: 36, characters: "\r") == 0)
        #expect(try answer(alert, code: 76, characters: "\u{3}", flags: .numericPad) == 0)
        #expect(try answer(alert, code: 36, characters: "\r", flags: .command) == nil)
    }

    @Test func cancelAsDefaultAnswersBothReturnAndEscape() throws {
        let alert = BrowserAlert()
        let done = alert.addButton(withTitle: "Done", role: .cancel)
        alert.addButton(withTitle: "Open Link")
        alert.layout()
        #expect(done.keyEquivalent == "\r")
        #expect(try answer(alert, code: 53, characters: "\u{1b}") == 0)
        #expect(try answer(alert, code: 36, characters: "\r") == 0)
    }

    @Test func agentAccessAndSavedSignInRequireAnExplicitChoice() throws {
        for once in [nil, "Allow Once"] {
            let alert = BrowserAgentGate.approvalAlert(allow: "Allow", once: once, deny: "Refuse")
            alert.layout()
            #expect(alert.buttons.map(\.title) == ["Refuse", once, "Allow"].compactMap(\.self))
            #expect(try answer(alert, code: 53, characters: "\u{1b}") == 0)
            #expect(try answer(alert, code: 36, characters: "\r") == 0)
            #expect(try answer(alert, code: 76, characters: "\u{3}", flags: .numericPad) == 0)
        }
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

    /// Test the actual key dispatch without making the panel visible or taking the keyboard.
    private func answer(
        _ alert: BrowserAlert,
        code: UInt16,
        characters: String,
        flags: NSEvent.ModifierFlags = [],
    ) throws -> Int? {
        let receiver = AlertKeyReceiver()
        for button in alert.buttons {
            button.target = receiver
            button.action = #selector(AlertKeyReceiver.chosen(_:))
        }
        let event = try #require(NSEvent.keyEvent(
            with: .keyDown,
            location: .zero,
            modifierFlags: flags,
            timestamp: 0,
            windowNumber: alert.window.windowNumber,
            context: nil,
            characters: characters,
            charactersIgnoringModifiers: characters,
            isARepeat: false,
            keyCode: code,
        ))
        _ = alert.window.performKeyEquivalent(with: event)
        return receiver.index
    }
}

// MARK: - AlertKeyReceiver

@MainActor private final class AlertKeyReceiver: NSObject {
    var index: Int?

    @objc func chosen(_ sender: NSButton) {
        index = sender.tag - NSApplication.ModalResponse.alertFirstButtonReturn.rawValue
    }
}
