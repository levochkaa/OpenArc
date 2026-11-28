// BrowserEditionTests.swift

import Foundation
import Testing

struct BrowserEditionTests {
    private static let feed = URL(string: "https://api.openarc.su/appcast.xml")!

    @Test func infoPlistNamesTheEditionAndABundleWithoutOneIsFull() {
        #expect(BrowserEdition(infoDictionary: nil) == .full)
        #expect(BrowserEdition(infoDictionary: [:]) == .full)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: "webkit"]) == .webkit)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: " Ladybird\n"]) == .ladybird)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: "nightly"]) == .full)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: 1]) == .full)
    }

    @Test func theFullEditionOnStableKeepsTheConfiguredFeed() throws {
        let feed = try #require(URL(string: "https://api.openarc.su/appcast.xml?edition=webkit"))
        #expect(BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .full) == Self.feed)
        #expect(BrowserUpdateFeed.url(configured: feed, channel: .stable, edition: .full) == feed)
    }

    @Test func otherEditionsAskForTheirOwnAppcastOnEveryChannel() {
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .webkit)?.absoluteString
                == "https://api.openarc.su/appcast.xml?edition=webkit",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .beta, edition: .cef)?.absoluteString
                == "https://api.openarc.su/appcast.xml?channel=beta&edition=cef",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .beta, edition: .full)?.absoluteString
                == "https://api.openarc.su/appcast.xml?channel=beta",
        )
    }

    @Test func theFeedReplacesChannelAndEditionItemsAndKeepsOthers() throws {
        let feed = try #require(URL(string: "https://example.com/appcast.xml?channel=stable&edition=full&key=1"))
        #expect(
            BrowserUpdateFeed.url(configured: feed, channel: .beta, edition: .chromium)?.absoluteString
                == "https://example.com/appcast.xml?key=1&channel=beta&edition=chromium",
        )
    }
}
