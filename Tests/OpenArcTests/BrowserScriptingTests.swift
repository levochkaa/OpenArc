// BrowserScriptingTests.swift

import AppKit
import Foundation
import Testing

// MARK: - BrowserScriptingTests

@MainActor struct BrowserScriptingTests {
    // MARK: Internal

    // MARK: Private
}

// MARK: - InMemoryPasswordStore

private final class InMemoryPasswordStore: BrowserPasswordStoring {
    var items = [BrowserSavedLogin: String]()

    func allLogins() -> [BrowserSavedLogin] { Array(items.keys) }
    func password(for login: BrowserSavedLogin) -> String? { items[login] }
    func save(_ password: String, for login: BrowserSavedLogin) -> Bool {
        items[login] = password
        return true
    }

    func delete(_ login: BrowserSavedLogin) { items[login] = nil }
}

// MARK: - InMemoryAddressStore

private final class InMemoryAddressStore: BrowserAddressStoring {
    var items = [BrowserSavedAddress]()

    func addresses() -> [BrowserSavedAddress] { items }
    func setAddresses(_ addresses: [BrowserSavedAddress]) { items = addresses }
}

// MARK: - InMemoryCardStore

private final class InMemoryCardStore: BrowserCardStoring {
    var items = [BrowserSavedCard]()

    func cards() -> [BrowserSavedCard] { items }
    func setCards(_ cards: [BrowserSavedCard]) { items = cards }
}

@Test func aCardNeedsANumberThatPassesItsCheck() throws {
    #expect(BrowserSavedCard(fields: ["cc-number": "4242 4242 4242 4241"]) == nil)
    #expect(BrowserSavedCard(fields: ["cc-number": "1234"]) == nil)
    #expect(BrowserSavedCard(fields: ["cc-name": "A"]) == nil)
    let card = try #require(BrowserSavedCard(fields: ["cc-number": "4242-4242-4242-4242", "cc-exp": "12/30"]))
    #expect(card.fields["cc-number"] == "4242424242424242")
    #expect(card.summary == "•••• 4242, 12/30")
}
