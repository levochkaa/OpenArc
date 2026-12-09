// BrowserInterfaceChoiceTests.swift

import Foundation
import Testing

// MARK: - BrowserInterfaceChoiceTests

struct BrowserInterfaceChoiceTests {
    @Test func appKitIsTheDefaultAndGPUIIsRemembered() throws {
        let defaults = try scratchDefaults()
        #expect(BrowserInterfaceChoice.preferredInterface(defaults: defaults) == .appKit)
        BrowserInterfaceChoice.setPreferredInterface(.gpui, defaults: defaults)
        #expect(BrowserInterfaceChoice.preferredInterface(defaults: defaults) == .gpui)
        #expect(defaults.string(forKey: BrowserInterfaceChoice.defaultsKey) == "gpui")
        defaults.set("something else", forKey: BrowserInterfaceChoice.defaultsKey)
        #expect(BrowserInterfaceChoice.preferredInterface(defaults: defaults) == .appKit)
    }

    @Test func theArgumentWinsOverTheEnvironmentWhichWinsOverTheSetting() {
        func launch(_ arguments: [String], _ environment: [String: String], _ preferred: BrowserInterface)
            -> BrowserInterface
        {
            BrowserInterfaceChoice.launchInterface(
                arguments: arguments,
                environment: environment,
                preferred: preferred,
                gpuiShellAvailable: true,
            )
        }
        #expect(launch(["OpenArc"], [:], .gpui) == .gpui)
        #expect(launch(["OpenArc"], [:], .appKit) == .appKit)
        #expect(launch(["OpenArc"], ["OPENARC_UI": "gpui"], .appKit) == .gpui)
        #expect(launch(["OpenArc"], ["OPENARC_UI": "appkit"], .gpui) == .appKit)
        #expect(launch(["OpenArc", "--openarc-ui=appkit"], ["OPENARC_UI": "gpui"], .gpui) == .appKit)
        #expect(launch(["OpenArc", "--openarc-ui=gpui"], ["OPENARC_UI": "appkit"], .appKit) == .gpui)
        // The last argument counts; values the app does not know are left out.
        #expect(launch(["OpenArc", "--openarc-ui=gpui", "--openarc-ui=appkit"], [:], .gpui) == .appKit)
        #expect(launch(["OpenArc", "--openarc-ui=qt"], ["OPENARC_UI": "tk"], .gpui) == .gpui)
    }

    @Test func gpuiWithoutTheShellsLibraryIsAppKit() {
        #expect(BrowserInterfaceChoice.launchInterface(
            arguments: ["OpenArc", "--openarc-ui=gpui"],
            environment: [:],
            preferred: .gpui,
            gpuiShellAvailable: false,
        ) == .appKit)
        let bundle = FileManager.default
            .temporaryDirectory
            .appendingPathComponent("BrowserInterfaceChoiceTests-\(UUID().uuidString).app", isDirectory: true)
        defer { try? FileManager.default.removeItem(at: bundle) }
        #expect(!BrowserInterfaceChoice.gpuiShellAvailable(bundlePath: bundle.path))
        let library = URL(fileURLWithPath: BrowserInterfaceChoice.libraryPath(bundlePath: bundle.path))
        #expect(library.path.hasSuffix(".app/Contents/Frameworks/libopenarc_desktop.dylib"))
        try? FileManager.default.createDirectory(
            at: library.deletingLastPathComponent(),
            withIntermediateDirectories: true,
        )
        FileManager.default.createFile(atPath: library.path, contents: Data())
        #expect(BrowserInterfaceChoice.gpuiShellAvailable(bundlePath: bundle.path))
    }

    @Test func aRelaunchAfterAnInterfaceChangeDropsTheInterfaceArgument() {
        #expect(BrowserInterfaceChoice.relaunchArguments([
            "--openarc-ui=gpui", "--runtime-suffix=copy", "--openarc-engine=chrome", "--no-activate",
        ]) == ["--runtime-suffix=copy", "--openarc-engine=chrome", "--no-activate"])
    }

    @Test func theShellLaunchesOnChromiumAndOnWebKitOnlyByArgument() {
        func engine(
            _ launch: BrowserEngine,
            _ arguments: [String] = [],
            chromium: BrowserEngine = .cef,
            chrome: Bool = true,
            cef: Bool = true,
        ) -> BrowserEngine {
            BrowserInterfaceChoice.gpuiShellEngine(
                launchEngine: launch,
                arguments: arguments,
                preferredChromium: chromium,
                chromeEngineAvailable: chrome,
                cefAvailable: cef,
            )
        }
        #expect(engine(.cef) == .cef)
        #expect(engine(.chrome) == .chrome)
        #expect(engine(.webKit, ["OpenArc", "--openarc-engine=webkit"]) == .webKit)
        // A WebKit or Ladybird choice launches on the Chromium engine underneath, which the shell switches from.
        #expect(engine(.webKit) == .cef)
        #expect(engine(.ladybird) == .cef)
        #expect(engine(.webKit, chromium: .chrome) == .chrome)
        #expect(engine(.ladybird, chromium: .chrome, chrome: false) == .cef)
        #expect(engine(.ladybird, cef: false) == .chrome)
        #expect(engine(.webKit, chrome: false, cef: false) == .webKit)
    }

    private func scratchDefaults() throws -> UserDefaults {
        let name = "BrowserInterfaceChoiceTests.\(UUID().uuidString)"
        let defaults = try #require(UserDefaults(suiteName: name))
        defaults.removePersistentDomain(forName: name)
        return defaults
    }
}
