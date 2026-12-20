// BrowserNewDocumentsTests.swift

import Foundation
import Testing

@MainActor struct BrowserNewDocumentsTests {
    @Test func shortQueriesOfferNothing() {
        #expect(BrowserNewDocument.matching("ne", app: .googleDocs).isEmpty)
    }

    @Test func thePreferredAppComesFirst() {
        let google = BrowserNewDocument.matching("new", app: .googleDocs)
        #expect(google.first == .googleDoc)
        let notion = BrowserNewDocument.matching("new", app: .notion)
        #expect(notion.first == .notionPage)
        #expect(notion.count == google.count, "Every kind stays reachable")
        #expect(Set(notion.map(\.urlString)).count == notion.count)
    }

    @Test func queriesNarrowTheList() {
        let sheets = BrowserNewDocument.matching("SHEET", app: .word)
        #expect(sheets.map(\.urlString) == ["https://sheet.new"])
    }

    @Test func choicesAreKept() throws {
        let suite = BrowserTestDefaults.suiteName("BrowserNewDocumentsTests")
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        let first = BrowserUserPreferencesStore(userDefaults: defaults)
        #expect(first.newDocumentsApp == .googleDocs)
        #expect(first.smallWindowLifetime == .twelveHours)
        first.newDocumentsApp = .word
        first.smallWindowLifetime = .never
        let second = BrowserUserPreferencesStore(userDefaults: defaults)
        #expect(second.newDocumentsApp == .word)
        #expect(second.smallWindowLifetime == .never)
    }
}
