// BrowserEngineChoiceTests.swift

import Foundation
import Testing

// MARK: - BrowserEngineChoiceTests

struct BrowserEngineChoiceTests {
    @Test func theChromeEngineIsTheDefault() throws {
        let defaults = try scratchDefaults()
        #expect(BrowserEngineChoice.preferredEngine(defaults: defaults) == .chrome)
        BrowserEngineChoice.setPreferredEngine(.chrome, defaults: defaults)
        #expect(defaults.string(forKey: BrowserEngineChoice.defaultsKey) == "chrome")
    }

    @Test func theSettingOfEarlierVersionsMovesToTheChromeEngine() throws {
        // The default of earlier versions stored nothing; a chosen first engine stored `cef`.
        let unset = try scratchDefaults()
        #expect(BrowserEngineChoice.migrateStoredChromiumEngine(defaults: unset))
        #expect(unset.string(forKey: BrowserEngineChoice.defaultsKey) == "chrome")
        let cef = try scratchDefaults()
        cef.set("cef", forKey: BrowserEngineChoice.defaultsKey)
        cef.set(true, forKey: BrowserEngineChoice.webKitDefaultsKey)
        #expect(BrowserEngineChoice.migrateStoredChromiumEngine(defaults: cef))
        #expect(cef.string(forKey: BrowserEngineChoice.defaultsKey) == "chrome")
        // WebKit's toggle stays.
        #expect(BrowserEngineChoice.preferredEngine(defaults: cef) == .webKit)
        #expect(!BrowserEngineChoice.migrateStoredChromiumEngine(defaults: cef))
    }

    @Test func theFirstEnginesKeyReadsAsTheChromeEngine() {
        #expect(BrowserEngine(key: "cef") == .chrome)
        #expect(BrowserEngine(key: "chrome") == .chrome)
        #expect(BrowserEngine(key: "webkit") == .webKit)
        #expect(BrowserEngine(key: "gecko") == nil)
        // The raw values stay those of earlier versions.
        #expect(BrowserEngine.chrome.rawValue == 1 && BrowserEngine.webKit.rawValue == 2)
        #expect(BrowserEngine.ladybird.rawValue == 3)
    }

    @Test func relaunchAfterAnEngineChangeKeepsOnlyUnrelatedArguments() {
        let kept = [
            "--openarc-ui=gpui", "--runtime-suffix=copy", "--no-activate",
            "https://example.test/?flag=--openarc-engine=webkit", "--openarc-engine-log",
        ]
        let arguments = ["--openarc-engine=cef"] + kept + ["--openarc-engine=ladybird", "--openarc-engine=webkit"]
        let next = BrowserEngineChoice.relaunchArguments(arguments)
        #expect(next == kept)
        #expect(BrowserEngineChoice.launchEngine(arguments: next, preferred: .chrome, chromeEngineAvailable: true)
            == .chrome)
    }

    @Test func theWebKitToggleGoesBackToTheChromeEngineWhenItIsOff() throws {
        let defaults = try scratchDefaults()
        BrowserEngineChoice.setWebKitPreferred(true, defaults: defaults)
        #expect(BrowserEngineChoice.preferredEngine(defaults: defaults) == .webKit)
        BrowserEngineChoice.setWebKitPreferred(false, defaults: defaults)
        #expect(BrowserEngineChoice.preferredEngine(defaults: defaults) == .chrome)
        #expect(defaults.object(forKey: BrowserEngineChoice.webKitDefaultsKey) == nil)
    }

    @Test func aLaunchRunsOnWebKitWhenChosenOrWithoutAnotherEngine() {
        #expect(BrowserEngineChoice.launchEngine(arguments: [], preferred: .webKit, chromeEngineAvailable: true)
            == .webKit)
        #expect(BrowserEngineChoice.launchEngine(arguments: [], preferred: .chrome, chromeEngineAvailable: false)
            == .webKit)
        #expect(BrowserEngineChoice.launchEngine(arguments: [], preferred: .chrome, chromeEngineAvailable: true)
            == .chrome)
    }

    @Test func aBundleWithoutTheChromeEngineRunsItsChoiceOnLadybirdWhenItCarriesIt() {
        #expect(BrowserEngineChoice.launchEngine(
            arguments: [],
            preferred: .chrome,
            chromeEngineAvailable: false,
            ladybirdAvailable: true,
        ) == .ladybird)
        #expect(BrowserEngineChoice.launchEngine(
            arguments: [],
            preferred: .webKit,
            chromeEngineAvailable: false,
            ladybirdAvailable: true,
        ) == .webKit)
    }

    @Test func theLaunchArgumentOverridesTheSetting() {
        let chrome = ["OpenArc", "--openarc-engine=chrome"]
        let cef = ["OpenArc", "--openarc-engine=cef"]
        #expect(BrowserEngineChoice.launchEngine(arguments: chrome, preferred: .webKit, chromeEngineAvailable: true)
            == .chrome)
        // `cef` launches the Chrome engine.
        #expect(BrowserEngineChoice.launchEngine(arguments: cef, preferred: .webKit, chromeEngineAvailable: true)
            == .chrome)
        #expect(BrowserEngineChoice.launchEngine(arguments: chrome, preferred: .chrome, chromeEngineAvailable: false)
            == .webKit)
        let webKit = ["OpenArc", "--openarc-engine=webkit"]
        #expect(BrowserEngineChoice.launchEngine(arguments: webKit, preferred: .chrome, chromeEngineAvailable: true)
            == .webKit)
        let unknown = ["OpenArc", "--openarc-engine=gecko"]
        #expect(BrowserEngineChoice.launchEngine(arguments: unknown, preferred: .chrome, chromeEngineAvailable: true)
            == .chrome)
    }

    @Test func chromeGetsTheDataFolderAndOnlySwitches() {
        let arguments = BrowserEngineChoice.chromeArguments(
            executablePath: "/Applications/OpenArc.app/Contents/MacOS/OpenArc",
            arguments: ["OpenArc", "https://example.com", "--remote-debugging-port=9222", "--openarc-engine=chrome"],
            userDataPath: "/tmp/OpenArc/CEF",
            bundleIdentifier: "com.levochkaa.OpenArc",
        )
        #expect(arguments.first == "/Applications/OpenArc.app/Contents/MacOS/OpenArc")
        #expect(arguments.contains("--user-data-dir=/tmp/OpenArc/CEF"))
        #expect(arguments.contains("--no-startup-window"))
        #expect(arguments.contains("--remote-debugging-port=9222"))
        #expect(!arguments.contains("https://example.com"))
        #expect(!arguments.contains("--openarc-engine=chrome"))
        #expect(arguments.contains(
            "--enable-features=" + BrowserEngineChoice.enabledChromeFeatures.joined(separator: ","),
        ))
        #expect(arguments.contains(
            "--disable-features=" + BrowserEngineChoice.disabledChromeFeatures.joined(separator: ","),
        ))
        #expect(BrowserEngineChoice.enabledChromeFeatures.contains("DisableTabDiscarding"))
        #expect(BrowserEngineChoice.enabledChromeFeatures.contains("WebGLDeleteBuffersInBackground"))
        #expect(BrowserEngineChoice.enabledChromeFeatures.contains("OffscreenCanvasPropagateVisibility"))
        #expect(BrowserEngineChoice.disabledChromeFeatures.prefix(3) == [
            "UrgentPageDiscarding",
            "DestroyProfileOnBrowserClose",
            "EncryptBookmarks",
        ])
        #expect(BrowserEngineChoice.disabledChromeFeatures.contains("UseSCContentSharingPicker"))
    }

    @Test(arguments: [false, true]) func iCloudKeychainPasskeysWaitForTheEntitlement(entitled: Bool) {
        let disabled = BrowserEngineChoice.disabledFeatures(passkeysEntitled: entitled)
        for feature in BrowserEngineChoice.iCloudKeychainPasskeyFeatures {
            #expect(disabled.contains(feature) == !entitled)
        }
        #expect(disabled.contains("UseSCContentSharingPicker"))
    }

    @Test func theLaunchsFeatureListsJoinTheEnginesOwn() {
        let arguments = BrowserEngineChoice.chromeArguments(
            executablePath: "OpenArc",
            arguments: ["OpenArc", "--enable-features=Foo,DisableTabDiscarding", "--disable-features=Bar"],
            userDataPath: "/tmp/data",
            bundleIdentifier: "com.levochkaa.OpenArc",
        )
        let ownEnabled = BrowserEngineChoice.enabledChromeFeatures.filter { $0 != "DisableTabDiscarding" }
        #expect(arguments
            .filter { $0.hasPrefix("--enable-features=") } ==
            ["--enable-features=" + (["Foo", "DisableTabDiscarding"] + ownEnabled).joined(separator: ",")])
        #expect(arguments
            .filter { $0.hasPrefix("--disable-features=") } ==
            ["--disable-features=" + (["Bar"] + BrowserEngineChoice.disabledChromeFeatures).joined(separator: ",")])
    }

    @Test func onlyTheShippedAppRunsChromeFromAClone() throws {
        func cloneSwitchCount(_ identifier: String?, switches: [String] = []) throws -> Int {
            let arguments = BrowserEngineChoice.chromeArguments(
                executablePath: "OpenArc",
                arguments: ["OpenArc"] + switches,
                userDataPath: "/tmp/data",
                bundleIdentifier: identifier,
            )
            let prefix = "--disable-features="
            let lists = arguments.filter { $0.hasPrefix(prefix) }
            try #require(lists.count == 1)
            return lists[0].dropFirst(prefix.count).split(separator: ",").count { $0 == "MacAppCodeSignClone" }
        }
        let copy = "com.levochkaa.OpenArc.smoketest"
        #expect(try cloneSwitchCount("com.levochkaa.OpenArc") == 0)
        #expect(try cloneSwitchCount(copy) == 1)
        #expect(try cloneSwitchCount(nil) == 1)
        #expect(try cloneSwitchCount(copy, switches: ["--disable-features=Bar,MacAppCodeSignClone"]) == 1)
    }

    @Test func theFrameworkIsFoundThroughItsVersionFolder() throws {
        let fileManager = FileManager.default
        let bundle = fileManager.temporaryDirectory.appendingPathComponent("EngineChoice-\(UUID().uuidString).app")
        defer { try? fileManager.removeItem(at: bundle) }
        #expect(BrowserEngineChoice.frameworkBinaryPath(bundlePath: bundle.path) == nil)

        let versions = bundle.appendingPathComponent("Contents/Frameworks/OpenArc Framework.framework/Versions")
        let version = versions.appendingPathComponent("148.0.7778.180")
        try fileManager.createDirectory(at: version, withIntermediateDirectories: true)
        let binary = version.appendingPathComponent("OpenArc Framework")
        try Data().write(to: binary)
        // Not executable yet: not a framework the app can load.
        #expect(BrowserEngineChoice.frameworkBinaryPath(bundlePath: bundle.path) == nil)
        try fileManager.setAttributes([.posixPermissions: 0o755], ofItemAtPath: binary.path)
        #expect(BrowserEngineChoice.frameworkBinaryPath(bundlePath: bundle.path) == binary.resolvingSymlinksInPath()
            .path)

        try fileManager.createSymbolicLink(
            atPath: versions.appendingPathComponent("Current").path,
            withDestinationPath: "148.0.7778.180",
        )
        #expect(BrowserEngineChoice.frameworkBinaryPath(bundlePath: bundle.path) == binary.resolvingSymlinksInPath()
            .path)
    }

    @Test func theLadybirdToggleTurnsWebKitOff() throws {
        let defaults = try scratchDefaults()
        BrowserEngineChoice.setWebKitPreferred(true, defaults: defaults)
        BrowserEngineChoice.setLadybirdPreferred(true, defaults: defaults)
        #expect(BrowserEngineChoice.preferredEngine(defaults: defaults) == .ladybird)
        #expect(!BrowserEngineChoice.isWebKitPreferred(defaults: defaults))
        BrowserEngineChoice.setWebKitPreferred(true, defaults: defaults)
        #expect(!BrowserEngineChoice.isLadybirdPreferred(defaults: defaults))
        #expect(BrowserEngineChoice.preferredEngine(defaults: defaults) == .webKit)
        BrowserEngineChoice.setLadybirdPreferred(true, defaults: defaults)
        BrowserEngineChoice.setLadybirdPreferred(false, defaults: defaults)
        #expect(BrowserEngineChoice.preferredEngine(defaults: defaults) == .chrome)
        #expect(defaults.object(forKey: BrowserEngineChoice.ladybirdDefaultsKey) == nil)
    }

    @Test func aLaunchRunsOnLadybirdOnlyWhenChosenAndCarried() {
        #expect(BrowserEngineChoice.launchEngine(
            arguments: [],
            preferred: .ladybird,
            chromeEngineAvailable: true,
            ladybirdAvailable: true,
        ) == .ladybird)
        // Without its framework, Ladybird's choice runs on the Chrome engine.
        #expect(BrowserEngineChoice.launchEngine(
            arguments: [],
            preferred: .ladybird,
            chromeEngineAvailable: true,
            ladybirdAvailable: false,
        ) == .chrome)
        #expect(BrowserEngineChoice.launchEngine(
            arguments: [],
            preferred: .ladybird,
            chromeEngineAvailable: false,
            ladybirdAvailable: false,
        ) == .webKit)
        // Ladybird needs no Chromium.
        #expect(BrowserEngineChoice.launchEngine(
            arguments: [],
            preferred: .ladybird,
            chromeEngineAvailable: false,
            ladybirdAvailable: true,
        ) == .ladybird)
        #expect(BrowserEngineChoice.launchEngine(
            arguments: ["OpenArc", "--openarc-engine=ladybird"],
            preferred: .chrome,
            chromeEngineAvailable: true,
            ladybirdAvailable: true,
        ) == .ladybird)
        #expect(BrowserEngineChoice.launchEngine(
            arguments: ["OpenArc", "--openarc-engine=cef"],
            preferred: .ladybird,
            chromeEngineAvailable: true,
            ladybirdAvailable: true,
        ) == .chrome)
    }

    @Test func theLadybirdFrameworkIsFoundByItsBinary() throws {
        let fileManager = FileManager.default
        let bundle = fileManager.temporaryDirectory.appendingPathComponent("EngineChoice-\(UUID().uuidString).app")
        defer { try? fileManager.removeItem(at: bundle) }
        #expect(BrowserEngineChoice.ladybirdFrameworkBinaryPath(bundlePath: bundle.path) == nil)
        let version = bundle.appendingPathComponent("Contents/Frameworks/OpenArc Ladybird.framework/Versions/A")
        try fileManager.createDirectory(at: version, withIntermediateDirectories: true)
        let binary = version.appendingPathComponent("OpenArc Ladybird")
        try Data().write(to: binary)
        try fileManager.createSymbolicLink(
            atPath: bundle.appendingPathComponent("Contents/Frameworks/OpenArc Ladybird.framework/OpenArc Ladybird")
                .path,
            withDestinationPath: "Versions/A/OpenArc Ladybird",
        )
        // Not executable yet: not a framework the app can load.
        #expect(BrowserEngineChoice.ladybirdFrameworkBinaryPath(bundlePath: bundle.path) == nil)
        try fileManager.setAttributes([.posixPermissions: 0o755], ofItemAtPath: binary.path)
        #expect(BrowserEngineChoice.ladybirdFrameworkBinaryPath(bundlePath: bundle.path) == binary
            .resolvingSymlinksInPath()
            .path)
    }

    @Test func ladybirdKeepsItsProfileBesideChromiumsData() {
        #expect(BrowserEngineChoice.ladybirdDataPath(cacheRoot: "/Users/me/Library/Application Support/OpenArc/CEF")
            == "/Users/me/Library/Application Support/OpenArc/Ladybird")
        #expect(BrowserEngineChoice
            .ladybirdDataPath(cacheRoot: "/data/OpenArc/CEF-smoke") == "/data/OpenArc/Ladybird-smoke")
    }

    @Test func theEnginePickerWritesTheTogglesKeys() throws {
        let defaults = try scratchDefaults()
        BrowserEngineChoice.setPreferredEngine(.webKit, defaults: defaults)
        #expect(BrowserEngineChoice.preferredEngine(defaults: defaults) == .webKit)
        BrowserEngineChoice.setPreferredEngine(.ladybird, defaults: defaults)
        #expect(BrowserEngineChoice.preferredEngine(defaults: defaults) == .ladybird)
        #expect(!BrowserEngineChoice.isWebKitPreferred(defaults: defaults))
        BrowserEngineChoice.setPreferredEngine(.chrome, defaults: defaults)
        #expect(BrowserEngineChoice.preferredEngine(defaults: defaults) == .chrome)
        #expect(defaults.string(forKey: BrowserEngineChoice.defaultsKey) == "chrome")
        #expect(defaults.object(forKey: BrowserEngineChoice.webKitDefaultsKey) == nil)
        #expect(defaults.object(forKey: BrowserEngineChoice.ladybirdDefaultsKey) == nil)
    }

    @Test func thePickerOffersTheEnginesTheBundleCarries() {
        #expect(BrowserEngineChoice.availableEngines(chromeEngineAvailable: true, ladybirdAvailable: true)
            == [.chrome, .webKit, .ladybird])
        #expect(BrowserEngineChoice.availableEngines(chromeEngineAvailable: true, ladybirdAvailable: false)
            == [.chrome, .webKit])
        #expect(BrowserEngineChoice.availableEngines(chromeEngineAvailable: false, ladybirdAvailable: false)
            == [.webKit])
    }

    @Test func theChromiumVersionIsTheFrameworksVersionFolder() throws {
        let fileManager = FileManager.default
        let bundle = fileManager.temporaryDirectory.appendingPathComponent("EngineChoice-\(UUID().uuidString).app")
        defer { try? fileManager.removeItem(at: bundle) }
        #expect(BrowserEngineChoice.chromiumVersion(bundlePath: bundle.path) == nil)
        let versions = bundle.appendingPathComponent("Contents/Frameworks/OpenArc Framework.framework/Versions")
        try fileManager.createDirectory(
            at: versions.appendingPathComponent("158.0.8127.108"),
            withIntermediateDirectories: true,
        )
        try fileManager.createSymbolicLink(
            atPath: versions.appendingPathComponent("Current").path,
            withDestinationPath: "158.0.8127.108",
        )
        #expect(BrowserEngineChoice.chromiumVersion(bundlePath: bundle.path) == "158.0.8127.108")
    }

    private func scratchDefaults() throws -> UserDefaults {
        let name = "BrowserEngineChoiceTests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defaults.removePersistentDomain(forName: name)
        return defaults
    }
}
