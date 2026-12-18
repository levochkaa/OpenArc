// BrowserDefaultBrowserServiceTests.swift

import CoreServices
import Foundation
import Testing
import UniformTypeIdentifiers

@Test func isolatedLaunchesLeaveSystemHandlersAlone() {
    #expect(BrowserWindowPresentation.mayChangeSystemHandlers(arguments: ["openarc", "file:///tmp/a.html"]))
    for option in ["--no-activate", "--runtime-suffix=check"] {
        #expect(!BrowserWindowPresentation.mayChangeSystemHandlers(arguments: ["openarc", option]))
    }
}

@Test func defaultBrowserServiceIsDefaultOnlyWhenAllWebSchemesUseTheAppBundleIdentifier() {
    let service = BrowserDefaultBrowserService(
        bundleIdentifier: "com.example.Browser",
        schemes: ["http", "https"],
        defaultHandlerLookup: { scheme in
            switch scheme {
            case "http",
                 "https":
                "com.example.Browser"
            default:
                nil
            }
        },
        defaultHandlerSetter: { _, _ in noErr },
    )

    #expect(service.isDefaultBrowser)
}

@Test func defaultBrowserServiceRequiresEveryWebSchemeToMatch() {
    let service = BrowserDefaultBrowserService(
        bundleIdentifier: "com.example.Browser",
        schemes: ["http", "https"],
        defaultHandlerLookup: { scheme in
            scheme == "http" ? "com.example.Browser" : "com.apple.Safari"
        },
        defaultHandlerSetter: { _, _ in noErr },
    )

    #expect(!service.isDefaultBrowser)
    #expect(service.currentDefaultBrowser == nil)
}

@Test func defaultBrowserServiceSetsEveryConfiguredWebScheme() {
    var requests = [(scheme: String, bundleIdentifier: String)]()
    let service = BrowserDefaultBrowserService(
        bundleIdentifier: "com.example.Browser",
        schemes: ["http", "https"],
        defaultHandlerLookup: { _ in nil },
        defaultHandlerSetter: { scheme, bundleIdentifier in
            requests.append((scheme: scheme, bundleIdentifier: bundleIdentifier))
            return scheme == "http" ? noErr : -1
        },
        defaultViewerSetter: { _ in Issue.record("pages stay with their app while a scheme failed") },
    )

    #expect(!service.setAsDefaultBrowser())
    #expect(requests.map(\.scheme) == ["http", "https"])
    #expect(requests.map(\.bundleIdentifier) == ["com.example.Browser", "com.example.Browser"])
}

@Test func defaultBrowserServiceOpensSavedPagesOnceEverySchemeIsSet() {
    var contentTypes = [String]()
    let service = BrowserDefaultBrowserService(
        bundleIdentifier: "com.example.Browser",
        schemes: ["http", "https"],
        defaultHandlerLookup: { _ in nil },
        defaultHandlerSetter: { _, _ in noErr },
        defaultViewerSetter: { contentTypes.append($0.identifier) },
    )

    #expect(service.setAsDefaultBrowser())
    #expect(contentTypes == ["public.html", "public.xhtml"])
}

@Test func defaultBrowserTrialRestoresOnlyAnExplicitChoice() {
    var handlers = ["http": "example.previous", "https": "example.previous"]
    var requests = [String]()
    var viewers = [String]()
    let service = BrowserDefaultBrowserService(
        bundleIdentifier: "example.browser",
        defaultHandlerLookup: { handlers[$0] },
        defaultHandlerSetter: { scheme, browser in
            requests.append(browser)
            handlers[scheme] = browser
            return noErr
        },
        defaultViewerSetter: { viewers.append($0.identifier) },
    )
    let previous = service.currentDefaultBrowser
    #expect(previous == "example.previous")
    #expect(service.setDefaultBrowser(service.bundleIdentifier))
    #expect(service.isDefaultBrowser)
    let closed = coreDefaultBrowserPromptAnswered(ask: .keepAsDefault, button: nil, now: 1)
    #expect(closed.change == .unchanged)
    #expect(closed.state.stage == .done)
    let back = coreDefaultBrowserPromptAnswered(ask: .keepAsDefault, button: 1, now: 2)
    #expect(back.change == .switchBack)
    if let previous, back.change == .switchBack {
        #expect(service.setDefaultBrowser(previous))
    }
    #expect(requests == ["example.browser", "example.browser", "example.previous", "example.previous"])
    #expect(service.currentDefaultBrowser == previous)
    #expect(viewers.isEmpty)
}

@Test func defaultBrowserReminderUsesTheSameKeysAcrossInterfaces() throws {
    let defaults =
        try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserDefaultBrowser.reminder")))
    defaults.set("skipped", forKey: "browser.defaultBrowserPrompt.stage")
    defaults.set(1234.5, forKey: "browser.defaultBrowserPrompt.since")
    let preferences = BrowserUserPreferencesStore(userDefaults: defaults)
    #expect(preferences.defaultBrowserPromptsEnabled)
    #expect(preferences.defaultBrowserPromptState.stage == .skipped)
    #expect(preferences.defaultBrowserPromptState.since == 1234.5)
    preferences.defaultBrowserPromptState = CoreDefaultBrowserPromptState(stage: .trial, since: 10000)
    preferences.defaultBrowserPromptsEnabled = false
    preferences.defaultBrowserPromptPrevious = "example.previous"
    #expect(defaults.string(forKey: "browser.defaultBrowserPrompt.stage") == "trial")
    #expect(defaults.double(forKey: "browser.defaultBrowserPrompt.since") == 10000)
    #expect(defaults.string(forKey: "browser.defaultBrowserPrompt.previous") == "example.previous")
    #expect(defaults.object(forKey: "browser.settings.defaultBrowserPromptsEnabled") as? Bool == false)
}

@Test func losingTheDefaultBrowserIsStoredUnderTheSameKeysAcrossInterfaces() throws {
    let defaults =
        try #require(UserDefaults(suiteName: BrowserTestDefaults.suiteName("BrowserDefaultBrowser.hold")))
    let preferences = BrowserUserPreferencesStore(userDefaults: defaults)
    #expect(preferences.defaultBrowserHoldState == CoreDefaultBrowserHoldState(stage: .unknown, since: 0))
    defaults.set("held", forKey: "browser.defaultBrowserPrompt.holdStage")
    defaults.set(50.0, forKey: "browser.defaultBrowserPrompt.holdSince")
    let lost = coreDefaultBrowserHoldCheck(
        state: preferences.defaultBrowserHoldState,
        isDefault: false,
        enabled: true,
        now: 100,
    )
    #expect(lost.tell)
    preferences.defaultBrowserHoldState = lost.state
    #expect(defaults.string(forKey: "browser.defaultBrowserPrompt.holdStage") == "lost")
    #expect(defaults.double(forKey: "browser.defaultBrowserPrompt.holdSince") == 100)
    // Declined: no reminder, however long the other browser stays.
    preferences.defaultBrowserHoldState = coreDefaultBrowserHoldAnswered(state: lost.state, now: 200)
    #expect(defaults.string(forKey: "browser.defaultBrowserPrompt.holdStage") == "settled")
    let later = coreDefaultBrowserHoldCheck(
        state: preferences.defaultBrowserHoldState,
        isDefault: false,
        enabled: true,
        now: 200 + 30 * 24 * 60 * 60,
    )
    #expect(!later.tell)
    #expect(coreDefaultBrowserHoldLeaving(now: 300).stage == .leaving)
}
