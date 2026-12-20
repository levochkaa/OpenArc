// BrowserWhatsNewTests.swift

import Foundation
import Testing

@MainActor struct BrowserWhatsNewTests {
    private static func makeDefaults(_ name: String) -> UserDefaults {
        let suite = BrowserTestDefaults.suiteName("BrowserWhatsNewTests.\(name)")
        let defaults = UserDefaults(suiteName: suite)!
        defaults.removePersistentDomain(forName: suite)
        return defaults
    }

    @Test func anUpdateOffersTheNewVersionUntilTheCardIsDismissed() {
        let defaults = Self.makeDefaults("update")
        defaults.set("0.5.11 (28)", forKey: BrowserWhatsNew.Key.lastRunVersion)
        let whatsNew = BrowserWhatsNew(defaults: defaults)
        whatsNew.recordLaunch(version: "0.5.12", build: "29", returning: true)
        #expect(whatsNew.hintVersion == "0.5.12")
        #expect(defaults.string(forKey: BrowserWhatsNew.Key.lastRunVersion) == "0.5.12 (29)")

        // The next launch of the same version keeps the card; another window's store reads it too.
        let again = BrowserWhatsNew(defaults: defaults)
        again.recordLaunch(version: "0.5.12", build: "29", returning: true)
        #expect(again.hintVersion == "0.5.12")

        again.dismiss()
        #expect(again.hintVersion == nil)
        #expect(defaults.string(forKey: BrowserWhatsNew.Key.hintVersion) == nil)
    }

    @Test func aFreshInstallOffersNothing() {
        let whatsNew = BrowserWhatsNew(defaults: Self.makeDefaults("fresh"))
        whatsNew.recordLaunch(version: "0.5.12", build: "29", returning: false)
        #expect(whatsNew.hintVersion == nil)
    }

    @Test func theNotesOpenAtTheVersionsAnchor() {
        #expect(BrowserWhatsNew.releaseNotesURL(version: "0.5.12")?.absoluteString
            == "https://openarcbrowser.app/releases#0.5.12")
    }

    @Test func theCommandIsInTheCommandBar() {
        #expect(BrowserCommandID.whatsNew.commandBarSearchAliases.contains("release notes"))
        #expect(BrowserCommands.whatsNew.menuTitle == BrowserStrings.whatsNewMenu)
    }
}
