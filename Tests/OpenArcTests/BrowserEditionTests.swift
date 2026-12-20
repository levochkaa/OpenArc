// BrowserEditionTests.swift

import Foundation
import Testing

struct BrowserEditionTests {
    private static let feed = URL(string: "https://api.openarcbrowser.app/appcast.xml")!

    @Test func infoPlistNamesTheEditionAndABundleWithoutOneIsFull() {
        #expect(BrowserEdition(infoDictionary: nil) == .full)
        #expect(BrowserEdition(infoDictionary: [:]) == .full)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: "webkit"]) == .webkit)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: "chrome"]) == .chrome)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: " Ladybird\n"]) == .ladybird)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: "nightly"]) == .full)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: "cef"]) == .full)
        #expect(BrowserEdition(infoDictionary: [BrowserEdition.infoPlistKey: 1]) == .full)
    }

    @Test func aSavedCEFChoiceReadsAsChrome() {
        #expect(BrowserEdition(storedValue: "cef") == .chrome)
        #expect(BrowserEdition(storedValue: "full") == .full)
        #expect(BrowserEdition(storedValue: "webkit") == .webkit)
        #expect(BrowserEdition(storedValue: "nightly") == nil)
    }

    @Test func aSavedCEFChoiceLoadsAsChromeInPreferences() throws {
        let suite = "BrowserEditionTests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: suite))
        defer { defaults.removePersistentDomain(forName: suite) }
        defaults.set("cef", forKey: "browser.settings.updateEdition")
        #expect(BrowserUserPreferencesStore(userDefaults: defaults).updateEdition == .chrome)
    }

    @Test func everyEditionAsksForItsOwnAppcastOnEveryChannel() {
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .chrome)?.absoluteString
                == "https://api.openarcbrowser.app/appcast.xml?edition=chrome",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .webkit)?.absoluteString
                == "https://api.openarcbrowser.app/appcast.xml?edition=webkit",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .full)?.absoluteString
                == "https://api.openarcbrowser.app/appcast.xml?edition=full",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .beta, edition: .full)?.absoluteString
                == "https://api.openarcbrowser.app/appcast.xml?channel=beta&edition=full",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .beta, edition: .chrome)?.absoluteString
                == "https://api.openarcbrowser.app/appcast.xml?channel=beta&edition=chrome",
        )
    }

    @Test func theFeedReplacesChannelAndEditionItemsAndKeepsOthers() throws {
        let feed = try #require(URL(string: "https://example.com/appcast.xml?channel=stable&edition=full&key=1"))
        #expect(
            BrowserUpdateFeed.url(configured: feed, channel: .beta, edition: .chrome)?.absoluteString
                == "https://example.com/appcast.xml?key=1&channel=beta&edition=chrome",
        )
        #expect(
            BrowserUpdateFeed.url(configured: feed, channel: .stable, edition: .webkit)?.absoluteString
                == "https://example.com/appcast.xml?key=1&edition=webkit",
        )
    }

    @Test func anEditionChosenInSettingsNamesTheInstalledOneSoTheServerDropsDeltas() {
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .webkit, installed: .chrome)?
                .absoluteString == "https://api.openarcbrowser.app/appcast.xml?edition=webkit&from=chrome",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .beta, edition: .chrome, installed: .full)?
                .absoluteString == "https://api.openarcbrowser.app/appcast.xml?channel=beta&edition=chrome&from=full",
        )
        #expect(
            BrowserUpdateFeed.url(configured: Self.feed, channel: .stable, edition: .full, installed: .full)?
                .absoluteString == "https://api.openarcbrowser.app/appcast.xml?edition=full",
        )
    }

    @Test func editionsListChromeFirst() {
        #expect(BrowserEdition.allCases.first == .chrome)
        #expect(BrowserEdition.allCases == [.chrome, .full, .ladybird, .webkit])
    }
}
