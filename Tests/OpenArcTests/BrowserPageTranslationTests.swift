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
    model.readingLanguages = ["en-US"]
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
    let fallback = try #require(model.translationFallbacks[tab.id])
    driver.currentTranslationState = .translated
    #expect(model.translateCurrentPage())
    #expect(fallback.isCancelled)
    #expect(driver.revertedTranslations == [tab.id], "A second press shows the original")
    #expect(driver.translationRequests.count == 1)
}

@Test @MainActor func translationNotesFollowTheEngineAndIgnoreOldPages() async throws {
    let (model, driver) = makeModel()
    let tab = try #require(model.currentTab)
    var notes = [String]()
    model.onPageToolNote = { notes.append($0) }
    model.pageLanguages[tab.id] = "de"
    driver.nextTranslationStart = .started
    #expect(model.translateCurrentPage())
    let watch = try #require(model.translationWatches[tab.id])
    #expect(notes.isEmpty)
    driver.currentTranslationState = .translated
    await watch.value
    #expect(notes == [BrowserChromeModel.translationNote(language: "en", reverting: false)])
    #expect(model.translateCurrentPage())
    let reverting = try #require(model.translationWatches[tab.id])
    driver.currentTranslationState = .none
    await reverting.value
    #expect(notes.count == 2)
    #expect(notes.last == BrowserChromeModel.translationNote(language: "de", reverting: true))
    #expect(model.translateCurrentPage())
    let stale = try #require(model.translationWatches[tab.id])
    model.forgetPageLanguage(tabID: tab.id)
    driver.currentTranslationState = .translated
    await stale.value
    #expect(stale.isCancelled)
    #expect(notes.count == 2)
}

@Test @MainActor func privateTranslationChoicesStayInTheWindow() throws {
    let fixture = SidebarDragFixture(windowMode: .incognito)
    let model = fixture.model
    try model.openURLInNewTab(#require(URL(string: "https://private.example/")))
    fixture.driver.flushPendingCreateEvents()
    let tab = try #require(model.currentTab)
    model.pageLanguages[tab.id] = "de"
    let saved = model.userPreferencesStore.translationChoices
    model.setTranslationChoice(.neverSite, on: true)
    #expect(model.translationChoices()?.neverSite == true)
    #expect(model.userPreferencesStore.translationChoices == saved)
    model.resetTranslationChoices()
    #expect(model.translationChoices()?.neverSite == false)
    #expect(model.userPreferencesStore.translationChoices == saved)
}

@Test @MainActor func unloadingAPageCancelsItsPendingWebTranslation() throws {
    let (model, driver) = makeModel()
    let tab = try #require(model.currentTab)
    driver.nextTranslationStart = .started
    #expect(model.translateCurrentPage())
    let pending = try #require(model.translationFallbacks[tab.id])
    model.pageLanguages[tab.id] = "de"
    model.markTabUnloadedForSleep(id: tab.id, placement: tab.placement)
    #expect(pending.isCancelled)
    #expect(model.pageLanguages[tab.id] == nil)
}

private let thaiPage = #"{"lang":"th","text":"รัฐบาลประกาศเมื่อวันพุธว่ากฎจราจรใหม่ในเมืองจะมีผลบังคับใช้ตั้งแต่ปีหน้าเป็นต้นไป"}"#

@Test func shortLoginFormDoesNotOfferAnUnrelatedLanguage() {
    let text = "Log in\n \nEN\nPL\nLog in\nE‑MAIL\nRemember me\nPASSWORD\nForgot password?\nContinue \n\nAsseco Data Systems S.A. 2026"
    let language = BrowserChromeModel.pageLanguage(sample: CoreLanguageSample(declared: "", text: text))
    #expect(language == nil || language == "en")
}

@Test @MainActor func aPageInAnotherLanguageIsOfferedForTranslation() throws {
    let (model, driver) = makeModel()
    let tab = try #require(model.currentTab)
    model.userPreferencesStore.translationChoices = nil
    #expect(model.translationButtonState == .hidden)
    driver.javaScriptAnswer = { $0 == coreLanguageSampleScript() ? thaiPage : nil }
    driver.emitLoadingStateChange(id: tab.id, isLoading: true)
    driver.emitLoadingStateChange(id: tab.id, isLoading: false)
    #expect(model.translationButtonState == .offered(language: "th"))
    #expect(model.translationChoices()?.neverSite == false)

    model.setTranslationChoice(.neverSite, on: true)
    #expect(model.translationButtonState == .hidden, "Never Translate This Site takes the offer away")
    model.resetTranslationChoices()
    #expect(model.translationButtonState == .offered(language: "th"))

    driver.nextTranslationStart = .started
    model.setTranslationChoice(.alwaysLanguage, on: true)
    #expect(driver.translationRequests.map(\.tabID) == [tab.id], "Always Translate translates the page")
    driver.currentTranslationState = .translated
    #expect(model.translationButtonState == .translated)
    model.resetTranslationChoices()

    driver.currentTranslationState = .none
    driver.emitLoadingStateChange(id: tab.id, isLoading: true)
    #expect(model.translationButtonState == .hidden, "A new page forgets the old one's language")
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
