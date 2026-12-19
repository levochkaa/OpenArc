// BrowserInterfaceChoiceTests.swift

import Foundation
import Testing

// MARK: - BrowserInterfaceChoiceTests

struct BrowserInterfaceChoiceTests {
    @Test func everyLaunchIsTheShells() {
        #expect(BrowserInterfaceChoice.launchInterface(arguments: ["OpenArc"]) == .gpui)
        // What picked AppKit before picks nothing now.
        #expect(BrowserInterfaceChoice.launchInterface(arguments: ["OpenArc", "--openarc-ui=appkit"]) == .gpui)
        #expect(BrowserInterfaceChoice.launchInterface(arguments: [
            "OpenArc", "--openarc-ui=appkit", "--runtime-suffix=copy", "--no-activate",
        ]) == .gpui)
    }

    @Test func onlyTheDevelopersCopyDrawsWithAppKit() {
        let argument = BrowserInterfaceChoice.developerAppKitArgument
        #expect(BrowserInterfaceChoice.launchInterface(arguments: ["OpenArc", "--runtime-suffix=copy", argument])
            == .appKit)
        #expect(BrowserInterfaceChoice.launchInterface(arguments: ["OpenArc", "--web-app-bundle=/a/Mail.app", argument])
            == .appKit)
        // Without a profile of its own it is a person's launch.
        #expect(BrowserInterfaceChoice.launchInterface(arguments: ["OpenArc", argument]) == .gpui)
        #expect(BrowserInterfaceChoice.launchInterface(arguments: ["OpenArc", "--runtime-suffix=", argument]) == .gpui)
        #expect(BrowserInterfaceChoice.launchInterface(arguments: ["OpenArc", "--runtime-suffix=copy", argument + "=1"])
            == .gpui)
    }

    @Test func theShellsLibraryIsInTheBundlesFrameworks() {
        let library = BrowserInterfaceChoice.libraryPath(bundlePath: "/Applications/OpenArc.app")
        #expect(library == "/Applications/OpenArc.app/Contents/Frameworks/libopenarc_desktop.dylib")
    }

    @Test func theShellLaunchesOnTheChromeEngineOnlyWhenItIsTheLaunchsEngine() {
        func engine(
            _ arguments: [String] = [],
            preferred: BrowserEngine = .chrome,
            chrome: Bool = true,
            ladybird: Bool = true,
        ) -> BrowserEngine {
            BrowserInterfaceChoice.gpuiShellEngine(
                arguments: arguments,
                preferred: preferred,
                chromeEngineAvailable: chrome,
                ladybirdAvailable: ladybird,
            )
        }
        #expect(engine() == .chrome)
        // A WebKit or Ladybird launch runs on the shell's own loop, which `.webKit` stands for: no Chromium loads.
        #expect(engine(["OpenArc", "--openarc-engine=webkit"]) == .webKit)
        #expect(engine(["OpenArc", "--openarc-engine=ladybird"]) == .webKit)
        #expect(engine(preferred: .webKit) == .webKit)
        #expect(engine(preferred: .ladybird) == .webKit)
        // The argument wins over the setting, and the last one counts.
        #expect(engine(["OpenArc", "--openarc-engine=chrome"], preferred: .webKit) == .chrome)
        for key in ["chrome", "cef"] {
            #expect(engine(["OpenArc", "--openarc-engine=webkit", "--openarc-engine=\(key)"]) == .chrome)
        }
        #expect(engine(["OpenArc", "--openarc-engine=ladybird", "--openarc-engine=webkit"]) == .webKit)
        // A Ladybird choice in a bundle without Ladybird is the Chrome engine's; without Chromium, never Chrome's.
        #expect(engine(preferred: .ladybird, ladybird: false) == .chrome)
        #expect(engine(chrome: false) == .webKit)
        #expect(engine(["OpenArc", "--openarc-engine=chrome"], chrome: false) == .webKit)
    }
}
