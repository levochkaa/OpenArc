// BrowserUserPreferencesTests.swift

import AppKit
import Foundation
import Testing

@Test func settingsDefaultsAndPersistenceUseUserDefaults() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }

    let store = BrowserUserPreferencesStore(userDefaults: userDefaults)
    #expect(store.automaticUpdatesEnabled)
    #expect(store.updateChannel == .stable)
    #expect(store.appearancePreference == .system)
    #expect(store.warnBeforeQuitting)
    #expect(store.searchEngine == .google)
    #expect(store.aiSearchProvider == .chatGPT)
    #expect(store.searchEngineSuggestionsEnabled)
    #expect(store.hapticFeedbackEnabled)
    #expect(store.restoreWindowsOnLaunch)
    #expect(store.pictureInPictureEnabled)
    #expect(!store.bookmarksBarVisible, "The bookmarks bar is hidden until turned on")
    #expect(!store.siteURLToolbarEnabled)
    #expect(!store.openArcToolbar)
    #expect(!store.siteToolbarShowsFullURL)
    #expect(store.blurredChromeBackgroundEnabled)
    #expect(store.batterySaverEnabled)
    #expect(store.splitFocusRingEnabled)
    #expect(store.pinnedExtensionIDs.isEmpty)
    #expect(BrowserSearchEngine.allCases == [
        .google,
        .microsoftBing,
        .yahoo,
        .duckDuckGo,
        .ecosia,
        .brave,
        .qwant,
        .yandex,
        .baidu,
    ])
    #expect(BrowserAISearchProvider.allCases == [.chatGPT, .claude, .gemini, .perplexity, .deepSeek])

    store.automaticUpdatesEnabled = false
    store.updateChannel = .beta
    store.appearancePreference = .dark
    store.warnBeforeQuitting = false
    store.searchEngine = .yandex
    store.aiSearchProvider = .deepSeek
    store.searchEngineSuggestionsEnabled = false
    store.hapticFeedbackEnabled = false
    store.restoreWindowsOnLaunch = false
    store.pictureInPictureEnabled = false
    store.bookmarksBarVisible = true
    store.siteURLToolbarEnabled = true
    store.openArcToolbar = true
    store.siteToolbarShowsFullURL = true
    store.blurredChromeBackgroundEnabled = false
    store.batterySaverEnabled = false
    store.splitFocusRingEnabled = false
    store.pinnedExtensionIDs = ["reader", "clipper"]

    let reloadedStore = BrowserUserPreferencesStore(userDefaults: userDefaults)
    #expect(!reloadedStore.automaticUpdatesEnabled)
    #expect(reloadedStore.updateChannel == .beta)
    #expect(reloadedStore.appearancePreference == .dark)
    #expect(!reloadedStore.warnBeforeQuitting)
    #expect(reloadedStore.searchEngine == .yandex)
    #expect(reloadedStore.aiSearchProvider == .deepSeek)
    #expect(!reloadedStore.searchEngineSuggestionsEnabled)
    #expect(!reloadedStore.hapticFeedbackEnabled)
    #expect(!reloadedStore.restoreWindowsOnLaunch)
    #expect(!reloadedStore.pictureInPictureEnabled)
    #expect(reloadedStore.bookmarksBarVisible)
    #expect(reloadedStore.siteURLToolbarEnabled)
    #expect(reloadedStore.openArcToolbar)
    #expect(reloadedStore.siteToolbarShowsFullURL)
    #expect(!reloadedStore.blurredChromeBackgroundEnabled)
    #expect(!reloadedStore.batterySaverEnabled)
    #expect(!reloadedStore.splitFocusRingEnabled)
    #expect(reloadedStore.pinnedExtensionIDs == ["reader", "clipper"])
}

@Test func agentAccessIsOnUntilThePersonTurnsItOffAndStillAsksAboutEachAgent() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }

    let store = BrowserUserPreferencesStore(userDefaults: userDefaults)
    #expect(store.agentAccessEnabled)
    #expect(!store.agentAccessChosen, "The default is no choice of the person's: it links no command")
    #expect(!store.agentAutoApprove, "Each new agent is still asked about")

    store.agentAccessEnabled = false
    let reloadedStore = BrowserUserPreferencesStore(userDefaults: userDefaults)
    #expect(!reloadedStore.agentAccessEnabled)
    #expect(reloadedStore.agentAccessChosen)
    #expect(!reloadedStore.agentAutoApprove)
}

@Test func legacyPerplexitySearchEnginePreferenceMigratesToAIProvider() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }

    userDefaults.set("perplexity", forKey: "browser.settings.searchEngine")

    let store = BrowserUserPreferencesStore(userDefaults: userDefaults)
    #expect(store.searchEngine == .google)
    #expect(store.aiSearchProvider == .perplexity)
}

@Test func shortcutOverridesPersistBlockConflictsAndReset() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }

    let store = BrowserShortcutStore(userDefaults: userDefaults)
    // A key no command and no menu item has: Command-U is Format > Font > Underline's.
    let customShortcut = BrowserKeyboardShortcut("k")

    #expect(!store.setShortcut(BrowserCommands.newTab.shortcut, for: .openSettings))
    #expect(!store.setShortcut(BrowserKeyboardShortcut("q"), for: .newTab))
    #expect(store.setShortcut(customShortcut, for: .newTab))
    #expect(store.shortcut(for: .newTab) == customShortcut)
    #expect(store.isCustomized(.newTab))

    let reloadedStore = BrowserShortcutStore(userDefaults: userDefaults)
    #expect(reloadedStore.shortcut(for: .newTab) == customShortcut)
    #expect(reloadedStore.conflictDescription(for: customShortcut, excluding: .openSettings) == BrowserCommands.newTab
        .menuTitle)

    reloadedStore.resetShortcut(for: .newTab)
    #expect(reloadedStore.shortcut(for: .newTab) == BrowserCommands.newTab.shortcut)
    #expect(!reloadedStore.isCustomized(.newTab))

    reloadedStore.setShortcut(customShortcut, for: .newTab)
    reloadedStore.resetAllShortcuts()
    #expect(reloadedStore.shortcut(for: .newTab) == BrowserCommands.newTab.shortcut)
    #expect(reloadedStore.shortcut(for: .toggleBookmarksBar) == BrowserCommands.toggleBookmarksBar.shortcut)
}

@Test func aNewDefaultYieldsToAKeyTheUserAlreadyAssigned() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }
    // Saved before Open Extensions took Command-E as its default.
    let saved = try JSONEncoder().encode(["openHistory": BrowserKeyboardShortcut("e")])
    userDefaults.set(saved, forKey: "browser.settings.shortcutOverrides")

    let store = BrowserShortcutStore(userDefaults: userDefaults)
    #expect(store.shortcut(for: .openHistory) == BrowserKeyboardShortcut("e"))
    #expect(store.shortcut(for: .openExtensions) == .unassigned)
    #expect(BrowserKeyboardShortcutBridge.commandForLayoutIndependentDispatch(
        keyCode: 14,
        modifierFlags: [.command],
        charactersIgnoringModifiers: "у",
        shortcutResolver: store,
    ) == .openHistory)
    store.resetShortcut(for: .openHistory)
    #expect(store.shortcut(for: .openExtensions) == BrowserKeyboardShortcut("e"))
}

@Test func unassignedCommandShortcutsDoNotConflict() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }

    let store = BrowserShortcutStore(userDefaults: userDefaults)
    let customShortcut = BrowserKeyboardShortcut("e", modifiers: [.command, .option])

    #expect(store.shortcut(for: .clearCacheAndRefresh) == .unassigned)
    #expect(store.shortcut(for: .clearCookiesAndRefresh) == .unassigned)
    #expect(store.conflictDescription(for: .unassigned, excluding: .clearCacheAndRefresh) == nil)
    #expect(store.setShortcut(customShortcut, for: .clearCacheAndRefresh))
    #expect(!store.setShortcut(customShortcut, for: .clearCookiesAndRefresh))

    store.resetShortcut(for: .clearCacheAndRefresh)
    #expect(store.shortcut(for: .clearCacheAndRefresh) == .unassigned)
}

@Test func layoutIndependentBridgeUsesShortcutOverrides() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }

    let store = BrowserShortcutStore(userDefaults: userDefaults)
    // ⌘K is free; ⌘B shows the chat.
    #expect(store.setShortcut(BrowserKeyboardShortcut("k"), for: .newTab))

    let command = BrowserKeyboardShortcutBridge.commandForLayoutIndependentDispatch(
        keyCode: 40,
        modifierFlags: [.command],
        charactersIgnoringModifiers: "л",
        shortcutResolver: store,
    )

    #expect(command == .newTab)
}

@Test func layoutIndependentBridgeRoutesNewIncognitoWindowShortcut() {
    let command = BrowserKeyboardShortcutBridge.commandForLayoutIndependentDispatch(
        keyCode: 45,
        modifierFlags: [.command, .shift],
        charactersIgnoringModifiers: "т",
    )

    #expect(command == .newIncognitoWindow)
}

@Test func layoutIndependentBridgeRoutesToggleBookmarksBarShortcut() {
    let command = BrowserKeyboardShortcutBridge.commandForLayoutIndependentDispatch(
        keyCode: 11,
        modifierFlags: [.command, .shift],
        charactersIgnoringModifiers: "и",
    )

    #expect(command == .toggleBookmarksBar)
}

@Test func settingsRoutesMatchChromiumButtonDestinations() {
    #expect(BrowserInternalPageRouting.historyURL.absoluteString == "openarc://history")
    #expect(BrowserInternalPageRouting.bookmarksURL.absoluteString == "openarc://bookmarks/")
    #expect(BrowserSettingsRoute.searchEnginesURL.absoluteString == "openarc://settings/searchEngines")
    #expect(BrowserSettingsRoute.privacyURL.absoluteString == "openarc://settings/privacy")
    #expect(BrowserSettingsRoute.passwordManagerURL.absoluteString == "openarc://password-manager/passwords")
    #expect(BrowserSettingsRoute.notificationsURL.absoluteString == "openarc://settings/content/notifications")
    #expect(BrowserSettingsRoute.rootURL.absoluteString == "openarc://settings/")
    #expect(BrowserSettingsRoute.languageURL.absoluteString == "openarc://settings/languages")
    #expect(BrowserSettingsRoute.extensionShortcutsURL.absoluteString == "openarc://extensions/shortcuts")
}

@Test func quitWarningPolicyRequiresEnabledPreferenceAndOpenTabs() {
    #expect(BrowserQuitWarningPolicy(warnsBeforeQuitting: true, openTabCount: 1).shouldWarn)
    #expect(!BrowserQuitWarningPolicy(warnsBeforeQuitting: true, openTabCount: 0).shouldWarn)
    #expect(!BrowserQuitWarningPolicy(warnsBeforeQuitting: false, openTabCount: 3).shouldWarn)
}

@Test func quitWarningAsksAboutRunningDownloadsFirstWhateverTheSetting() {
    #expect(BrowserQuitWarningPolicy(warnsBeforeQuitting: false, openTabCount: 0, activeDownloadCount: 1)
        .warning == .downloads)
    #expect(BrowserQuitWarningPolicy(warnsBeforeQuitting: true, openTabCount: 2, activeDownloadCount: 1)
        .warning == .downloads)
    #expect(BrowserQuitWarningPolicy(warnsBeforeQuitting: true, openTabCount: 2).warning == .openTabs)
}

@Test func downloadManagersKeepTheirOwnFoldersAsOtherProfilesComeForward() throws {
    let suite = BrowserTestDefaults.suiteName("DownloadFolders")
    let defaults = try #require(UserDefaults(suiteName: suite))
    defer { defaults.removePersistentDomain(forName: suite) }
    let root = FileManager.default.temporaryDirectory.appendingPathComponent(UUID().uuidString, isDirectory: true)
    let work = root.appendingPathComponent("Work", isDirectory: true)
    try FileManager.default.createDirectory(at: work, withIntermediateDirectories: true)
    defer { try? FileManager.default.removeItem(at: root) }
    defaults.set(root.path, forKey: BrowserUserPreferencesStore.downloadDirectoryKey)
    let store = BrowserUserPreferencesStore(userDefaults: defaults)
    var changes = BrowserDownloadLocation.FolderChanges()
    func changed() -> Bool { changes.update(defaults) }
    func folder(_ profile: String) -> String {
        BrowserDownloadLocation.directoryPath(for: profile, userDefaults: defaults)
    }

    #expect(NSClassFromString("BrowserDownloadLocation") === BrowserDownloadLocation.self)
    #expect(changed())
    #expect(folder("Profile 1") == root.path)
    store.updateProfileSettings(for: "Profile 1") { $0.downloadDirectoryPath = work.path }
    #expect(changed())
    store.activeProfileID = "Profile 1"
    #expect(folder("Default") == root.path)
    store.activeProfileID = "Default"
    #expect(folder("Profile 1") == work.path)
    for key in ["Profile 1", "/synthetic/Chrome/Profile 1", "/synthetic/Chrome/Profile 1/"] {
        #expect(BrowserDownloadLocation.directoryPath(forProfilePath: key, userDefaults: defaults) == work.path)
    }
    store.activeProfileID = "Profile 1"
    for key in [nil, "", "Default", "/synthetic/Chrome/Default"] {
        #expect(BrowserDownloadLocation.directoryPath(forProfilePath: key, userDefaults: defaults) == root.path)
    }
    #expect(!changed())
    store.updateProfileSettings(for: "Profile 1") { $0.searchEngine = .brave }
    store.updateProfileSettings(for: "Default") { $0.searchEngineSuggestionsEnabled.toggle() }
    #expect(!changed())

    let system = BrowserDownloadLocation.defaultDirectory().path
    store.updateProfileSettings(for: "Profile 1") { $0.downloadDirectoryPath = nil }
    #expect(changed())
    #expect(folder("Profile 1") == system)
    #expect(folder("Default") == root.path)
    defaults.set(work.path, forKey: BrowserUserPreferencesStore.downloadDirectoryKey)
    #expect(changed())
    #expect(folder("Profile 2") == work.path)
    #expect(folder("Default") == root.path)
    #expect(folder("Profile 1") == system)
    try FileManager.default.removeItem(at: work)
    #expect(folder("Profile 2") == system)
    defaults.removeObject(forKey: BrowserUserPreferencesStore.profileSettingsKey)
    #expect(changed())
    #expect(folder("Default") == system)
    #expect(!changed())
}

@Test func eachProfileKeepsItsOwnSearchNewDocumentsAndDownloadsStartingFromTheAppWideOnes() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }
    // Set before profiles kept their own: every profile starts with them.
    userDefaults.set("duckDuckGo", forKey: "browser.settings.searchEngine")
    userDefaults.set("notion", forKey: "browser.settings.newDocumentsApp")
    userDefaults.set("/tmp", forKey: "browser.settings.downloadDirectoryPath")

    let store = BrowserUserPreferencesStore(userDefaults: userDefaults)
    #expect(store.activeProfileID == BrowserProfile.defaultDirectoryName)
    #expect(store.profileSettings(for: "Profile 2").searchEngine == .duckDuckGo)
    #expect(store.profileSettings(for: "Profile 2").newDocumentsApp == .notion)
    #expect(store.profileSettings(for: "Profile 2").downloadDirectoryPath == "/tmp")

    store.updateProfileSettings(for: "Profile 2") {
        $0.searchEngine = .brave
        $0.downloadDirectoryPath = nil
    }
    #expect(store.profileSettings(for: "Profile 2").searchEngine == .brave)
    #expect(store.profileSettings(for: "Profile 2").downloadDirectoryPath == nil)
    #expect(store.searchEngine == .duckDuckGo, "The active profile keeps its own")

    store.activeProfileID = "Profile 2"
    #expect(store.searchEngine == .brave)
    #expect(BrowserUserPreferencesStore.activeProfileID(userDefaults) == "Profile 2")
    store.newDocumentsApp = .word
    #expect(store.profileSettings(for: "Profile 2").newDocumentsApp == .word)
    #expect(store.profileSettings(for: BrowserProfile.defaultDirectoryName).newDocumentsApp == .notion)

    store.adBlockerOffProfiles = ["Profile 2", "Default"]
    store.removeProfileSettings(for: "Profile 2")
    #expect(store.adBlockerOffProfiles == ["Default"])
    #expect(BrowserUserPreferencesStore(userDefaults: userDefaults).adBlockerOffProfiles == ["Default"])
    #expect(store.activeProfileID == BrowserProfile.defaultDirectoryName)
    #expect(store.profileSettings(for: "Profile 2").searchEngine == .duckDuckGo)
}

@Test func aSiteSetApartShowsItsHoverPreviewWhateverTheSwitches() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }
    let store = BrowserUserPreferencesStore(userDefaults: userDefaults)
    store.recentPagesPreviewsEnabled = false
    #expect(!store.sidebarPreviewShows(urlString: "https://linear.app/team"))
    store.setSidebarPreview(true, forURLString: "https://linear.app/team")
    #expect(store.sidebarPreviewShows(urlString: "https://linear.app/other"))
    #expect(!store.sidebarPreviewShows(urlString: "https://example.com"))
}

@Test func aSiteOpensInTheProfileItsSmallWindowMovedTo() throws {
    let suiteName = BrowserTestDefaults.suiteName("OpenArcTests")
    let userDefaults = try #require(UserDefaults(suiteName: suiteName))
    defer { userDefaults.removePersistentDomain(forName: suiteName) }
    let store = BrowserUserPreferencesStore(userDefaults: userDefaults)
    let profiles = ["Default", "Profile 2"]
    #expect(store.siteProfile(forURLString: "https://github.com", among: profiles) == nil)
    store.rememberSiteProfile("Profile 2", forURLString: "https://www.github.com/a")
    #expect(store.siteProfile(forURLString: "https://gist.github.com/b", among: profiles) == "Profile 2")
    store.removeProfileSettings(for: "Profile 2")
    #expect(store.siteProfile(forURLString: "https://github.com", among: profiles + ["Profile 3"]) == nil)
}
