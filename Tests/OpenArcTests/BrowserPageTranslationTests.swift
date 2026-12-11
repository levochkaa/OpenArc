// BrowserPageTranslationTests.swift

import Foundation
import Testing

@MainActor private func makeModel() -> (BrowserChromeModel, FakeBrowserTabDriver) {
    let driver = FakeBrowserTabDriver()
    let defaults = UserDefaults(suiteName: BrowserTestDefaults.suiteName("OpenArcPageTranslationTests"))!
    let model = BrowserChromeModel(
        tabDriver: driver,
        sessionSnapshotStore: InMemorySessionSnapshotStore(loadedSnapshot: BrowserTabSessionSnapshot(tabs: [
            .init(urlString: "https://pinned.example", placement: .spacePinned),
            .init(urlString: "https://one.example"),
            .init(urlString: "https://two.example"),
        ])),
        sessionPreferencesStore: InMemorySessionPreferencesStore(storedSelectedTabIndex: 2),
        commandBarSuggestionProvider: FakeSuggestionProvider(),
        userPreferencesStore: BrowserUserPreferencesStore(userDefaults: defaults),
        shortcutStore: BrowserShortcutStore(userDefaults: defaults),
        extensionManager: FakeBrowserExtensionManager(),
        windowTitleHandler: { _ in },
        allTabsClosedHandler: {},
    )
    model.handleContextReady()
    driver.flushPendingCreateEvents()
    for tab in model.tabs {
        driver.emitTabCreationState(id: tab.id, state: .ready)
    }
    return (model, driver)
}

@Test @MainActor func translationStaysInThePageWhenTheEngineCanDoIt() throws {
    let (model, driver) = makeModel()
    let tab = try #require(model.currentTab)
    driver.nextTranslationStart = .started
    #expect(model.translateCurrentPage())
    #expect(driver.translationRequests.map(\.tabID) == [tab.id])
    #expect(model.currentTab?.urlString == tab.urlString)
    driver.currentTranslationState = .translated
    #expect(model.translateCurrentPage())
    #expect(driver.revertedTranslations == [tab.id], "A second press shows the original")
    #expect(driver.translationRequests.count == 1)
}

@Test func translationNamesChineseWithItsRegion() {
    #expect(BrowserChromeModel.translationLanguage(forPreferredLanguage: "ru-RU") == "ru")
    #expect(BrowserChromeModel.translationLanguage(forPreferredLanguage: "zh-Hans-CN") == "zh-CN")
    #expect(BrowserChromeModel.translationLanguage(forPreferredLanguage: "zh-Hant-TW") == "zh-TW")
    #expect(BrowserChromeModel.translationLanguage(forPreferredLanguage: nil) == "en")
}

@Test @MainActor func eachOtherSpaceKeepsItsShownTabWarm() throws {
    let (model, _) = makeModel()
    let firstSpace = try #require(model.selectedSpaceID)
    let firstTab = try #require(model.selectedTabID)
    #expect(BrowserChromeModel.warmTabIDs(spaces: model.spaces, selectedSpaceID: firstSpace, tabs: model.tabs).isEmpty)
    model.createNewSpace()
    let second = try #require(model.selectedSpaceID)
    #expect(second != firstSpace)
    #expect(
        BrowserChromeModel.warmTabIDs(spaces: model.spaces, selectedSpaceID: second, tabs: model.tabs) == [firstTab],
        "The first Space's shown tab stays drawn while the second is on screen",
    )
}
