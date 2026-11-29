// BrowserEditionTests.swift

import Foundation
import Testing

struct BrowserEditionTests {
    private static let feed = URL(string: "https://api.openarc.su/appcast.xml")!

    @Test func infoPlistNamesTheEditionAndABundleWithoutOneIsFull() {
        #expect(BrowserEdition(infoDictionary: nil) == .full)
        #expect(BrowserEdition(infoDictionary: [:]) == .full)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: "webkit"]) == .webkit)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: "chrome"]) == .chrome)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: " Ladybird\n"]) == .ladybird)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: "nightly"]) == .full)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: 1]) == .full)
    }

    @Test func theCEFEditionOnStableKeepsTheConfiguredFeed() throws {
        let feed = try #require(URL(string: "https://api.openarc.su/appcast.xml?edition=webkit"))
        #expect(BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .cef) == Self.feed)
        #expect(BrowserUpdateFeed.url(configured: feed, channel: .stable, edition: .cef) == feed)
    }

    @Test func otherEditionsAskForTheirOwnAppcastOnEveryChannel() {
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .webkit)?.absoluteString
                == "https://api.openarc.su/appcast.xml?edition=webkit",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .full)?.absoluteString
                == "https://api.openarc.su/appcast.xml?edition=full",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .beta, edition: .full)?.absoluteString
                == "https://api.openarc.su/appcast.xml?channel=beta&edition=full",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .beta, edition: .cef)?.absoluteString
                == "https://api.openarc.su/appcast.xml?channel=beta",
        )
    }

    @Test func theFeedReplacesChannelAndEditionItemsAndKeepsOthers() throws {
        let feed = try #require(URL(string: "https://example.com/appcast.xml?channel=stable&edition=full&key=1"))
        #expect(
            BrowserUpdateFeed.url(configured: feed, channel: .beta, edition: .chrome)?.absoluteString
                == "https://example.com/appcast.xml?key=1&channel=beta&edition=chrome",
        )
        #expect(
            BrowserUpdateFeed.url(configured: feed, channel: .beta, edition: .cef)?.absoluteString
                == "https://example.com/appcast.xml?key=1&channel=beta",
        )
    }

    @Test func anEditionChosenInSettingsNamesTheInstalledOneSoTheServerDropsDeltas() {
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .webkit, installed: .cef)?
                .absoluteString == "https://api.openarc.su/appcast.xml?edition=webkit&from=cef",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .beta, edition: .cef, installed: .full)?
                .absoluteString == "https://api.openarc.su/appcast.xml?channel=beta&from=full",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .cef, installed: .cef) == Self.feed,
        )
    }

    @Test func editionsListCEFFirst() {
        #expect(BrowserEdition.allCases.first == .cef)
    }
}
