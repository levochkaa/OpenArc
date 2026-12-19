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

    @Test func theShellLaunchesOnTheChromeEngineAndOnWebKitOnlyByArgumentOrWithoutIt() {
        func engine(_ arguments: [String] = [], chrome: Bool = true) -> BrowserEngine {
            BrowserInterfaceChoice.gpuiShellEngine(arguments: arguments, chromeEngineAvailable: chrome)
        }
        #expect(engine() == .chrome)
        #expect(engine(["OpenArc", "--openarc-engine=webkit"]) == .webKit)
        // A Ladybird choice launches on the Chrome engine too, which the shell switches from.
        #expect(engine(["OpenArc", "--openarc-engine=ladybird"]) == .chrome)
        #expect(engine(["OpenArc", "--openarc-engine=ladybird"], chrome: false) == .webKit)
        for key in ["chrome", "cef", "ladybird"] {
            #expect(engine(["OpenArc", "--openarc-engine=webkit", "--openarc-engine=\(key)"]) == .chrome)
        }
        #expect(engine(["OpenArc", "--openarc-engine=ladybird", "--openarc-engine=webkit"]) == .webKit)
        #expect(engine(chrome: false) == .webKit)
    }
}
