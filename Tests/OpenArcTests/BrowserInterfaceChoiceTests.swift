// BrowserInterfaceChoiceTests.swift

import Foundation
import Testing

// MARK: - BrowserInterfaceChoiceTests

struct BrowserInterfaceChoiceTests {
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
