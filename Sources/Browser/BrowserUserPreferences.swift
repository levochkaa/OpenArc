// BrowserUserPreferences.swift

import AppKit
import Combine
import Foundation

// MARK: - BrowserSettingsRoute

enum BrowserSettingsRoute {
    static let rootURL = URL(string: "openarc://settings/")!
    static let searchEnginesURL = URL(string: "openarc://settings/searchEngines")!
    static let privacyURL = URL(string: "openarc://settings/privacy")!
    static let clearBrowsingDataURL = URL(string: "openarc://settings/clearBrowserData")!
    static let passwordManagerURL = URL(string: "openarc://password-manager/passwords")!
    static let notificationsURL = URL(string: "openarc://settings/content/notifications")!
    static let languageURL = URL(string: "openarc://settings/languages")!
    static let extensionShortcutsURL = URL(string: "openarc://extensions/shortcuts")!
}

// MARK: - BrowserAISearchProvider

enum BrowserAISearchProvider: String, CaseIterable, Codable, Identifiable {
    case chatGPT
    case claude
    case gemini
    case perplexity
    case deepSeek

    // MARK: Internal

    var id: String {
        rawValue
    }

    var title: String {
        switch self {
        case .chatGPT:
            BrowserStrings.settingsAISearchProviderChatGPT
        case .claude:
            BrowserStrings.settingsAISearchProviderClaude
        case .gemini:
            BrowserStrings.settingsAISearchProviderGemini
        case .perplexity:
            BrowserStrings.settingsAISearchProviderPerplexity
        case .deepSeek:
            BrowserStrings.settingsAISearchProviderDeepSeek
        }
    }

    private var core: CoreAiSearchProvider {
        switch self {
        case .chatGPT: .chatGpt
        case .claude: .claude
        case .gemini: .gemini
        case .perplexity: .perplexity
        case .deepSeek: .deepSeek
        }
    }

    /// The assistant's page that asks `query` (`web::links`, docs/rust-core.md).
    func searchURLString(for query: String) -> String {
        coreAiSearchUrl(provider: core, query: query)
    }
}

// MARK: - BrowserUpdateChannel

enum BrowserUpdateChannel: String, CaseIterable, Codable, Identifiable {
    case stable
    case beta

    // MARK: Internal

    var id: String {
        rawValue
    }

    var title: String {
        switch self {
        case .stable:
            BrowserStrings.updateChannelStable
        case .beta:
            BrowserStrings.updateChannelBeta
        }
    }
}

// MARK: - BrowserAppearancePreference

enum BrowserAppearancePreference: String, CaseIterable, Codable, Identifiable {
    case system
    case light
    case dark

    // MARK: Internal

    var id: String {
        rawValue
    }

    var title: String {
        switch self {
        case .system:
            BrowserStrings.settingsAppearanceSystem
        case .light:
            BrowserStrings.settingsAppearanceLight
        case .dark:
            BrowserStrings.settingsAppearanceDark
        }
    }

    var nsAppearanceName: NSAppearance.Name? {
        switch self {
        case .system:
            nil
        case .light:
            .aqua
        case .dark:
            .darkAqua
        }
    }
}

// MARK: - BrowserSidebarPosition

/// Window edge of the sidebar. The right one follows Zen, where the window
/// controls move with the sidebar.
enum BrowserSidebarPosition: String, CaseIterable, Codable, Identifiable {
    case left
    case right

    // MARK: Internal

    var id: String { rawValue }

    var title: String {
        switch self {
        case .left: BrowserStrings.settingsSidebarPositionLeft
        case .right: BrowserStrings.settingsSidebarPositionRight
        }
    }

    var opposite: BrowserSidebarPosition { self == .left ? .right : .left }
}

// MARK: - BrowserMeetingReminder

/// How long before a meeting on a pinned calendar OpenArc reminds of it.
enum BrowserMeetingReminder: String, CaseIterable {
    case off
    case oneMinute = "1"
    case fiveMinutes = "5"
    case tenMinutes = "10"

    // MARK: Internal

    var seconds: Int64 {
        switch self {
        case .off: 0
        case .oneMinute: 60
        case .fiveMinutes: 300
        case .tenMinutes: 600
        }
    }

    var title: String {
        switch self {
        case .off: BrowserStrings.settingsMeetingReminderOff
        case .oneMinute: BrowserStrings.settingsMeetingReminderOne
        case .fiveMinutes: BrowserStrings.settingsMeetingReminderFive
        case .tenMinutes: BrowserStrings.settingsMeetingReminderTen
        }
    }
}

// MARK: - BrowserUserPreferencesStore

final class BrowserUserPreferencesStore: ObservableObject {
    // MARK: Private

    private enum Key {
        static let automaticUpdatesEnabled = "browser.settings.automaticUpdatesEnabled"
        static let updateChannel = "browser.settings.updateChannel"
        static let updateEdition = "browser.settings.updateEdition"
        static let appearancePreference = "browser.settings.appearancePreference"
        static let sidebarPosition = "browser.settings.sidebarPosition"
        static let warnBeforeQuitting = "browser.settings.warnBeforeQuitting"
        static let searchEngine = "browser.settings.searchEngine"
        static let aiSearchProvider = "browser.settings.aiSearchProvider"
        static let searchEngineSuggestionsEnabled = "browser.settings.searchEngineSuggestionsEnabled"
        static let instantAnswersEnabled = "browser.settings.instantAnswersEnabled"
        static let hapticFeedbackEnabled = "browser.settings.hapticFeedbackEnabled"
        static let confirmsProfileMoves = "browser.settings.confirmsProfileMoves"
        static let showsSpaceHeader = "browser.settings.showsSpaceHeader"
        static let restoreWindowsOnLaunch = "browser.settings.restoreWindowsOnLaunch"
        static let pictureInPictureEnabled = "browser.settings.pictureInPictureEnabled"
        static let windowDraggingFromPageTopEnabled = "browser.settings.windowDraggingFromPageTopEnabled"
        static let bookmarksBarVisible = "browser.settings.bookmarksBarVisible"
        static let siteURLToolbarEnabled = "browser.settings.siteURLToolbarEnabled"
        static let toolbarConfiguration = "browser.settings.toolbarConfiguration"
        static let agentAccessEnabled = "browser.settings.agentAccessEnabled"
        static let agentApprovals = "browser.settings.agentApprovals"
        static let agentAutoApprove = "browser.settings.agentAutoApprove"
        static let onboardingCompleted = "browser.settings.onboardingCompleted"
        static let defaultBrowserPromptsEnabled = "browser.settings.defaultBrowserPromptsEnabled"
        static let defaultBrowserPromptStage = "browser.defaultBrowserPrompt.stage"
        static let defaultBrowserPromptSince = "browser.defaultBrowserPrompt.since"
        static let defaultBrowserPromptPrevious = "browser.defaultBrowserPrompt.previous"
        static let defaultBrowserHoldStage = "browser.defaultBrowserPrompt.holdStage"
        static let defaultBrowserHoldSince = "browser.defaultBrowserPrompt.holdSince"
        static let openArcToolbar = "browser.settings.openArcToolbar"
        static let siteToolbarShowsFullURL = "browser.settings.siteToolbarShowsFullURL"
        static let chatButtonShown = "browser.settings.chatButtonShown"
        static let dictationEngine = "browser.settings.dictationEngine"
        static let dictationLanguage = "browser.settings.dictationLanguage"
        static let blurredChromeBackgroundEnabled = "browser.settings.blurredChromeBackgroundEnabled"
        static let batterySaverEnabled = "browser.settings.batterySaverEnabled"
        static let pinnedExtensionIDs = "browser.extensions.pinnedExtensionIDs"
        static let adBlockerOffProfiles = "browser.settings.adBlockerOffProfiles"
        static let littleArcEnabled = "browser.settings.littleArcEnabled"
        static let linkRoutes = "browser.settings.linkRoutes"
        static let siteSearches = "browser.settings.siteSearches"
        static let sitePermissionDecisions = "browser.settings.sitePermissionDecisions"
        static let peeksLinksToOtherSites = "browser.settings.peeksLinksToOtherSites"
        static let folderPreviewsEnabled = "browser.settings.folderPreviewsEnabled"
        static let sharesThemeWithWebsites = "browser.settings.sharesThemeWithWebsites"
        static let allowsJavaScriptFromAppleEvents = "browser.settings.allowsJavaScriptFromAppleEvents"
        static let developerModeHosts = "browser.settings.developerModeHosts"
        static let boosts = "browser.settings.boosts"
        static let boostsEnabled = "browser.settings.boostsEnabled"
        static let tabSleepUnloadEnabled = "browser.settings.tabSleepUnloadEnabled"
        static let tabSleepFreezeEnabled = "browser.settings.tabSleepFreezeEnabled"
        static let tabSleepExceptions = "browser.settings.tabSleepExceptions"
        static let passwordNeverOrigins = "browser.settings.passwordNeverOrigins"
        static let soundEffectsEnabled = "browser.settings.soundEffectsEnabled"
        static let gitHubLiveFolderIDs = "browser.settings.gitHubLiveFolderIDs"
        static let hiddenMediaSources = "browser.settings.hiddenMediaSources"
        static let recentPagesPreviewsEnabled = "browser.settings.recentPagesPreviewsEnabled"
        static let mailPreviewsEnabled = "browser.settings.mailPreviewsEnabled"
        static let translationChoices = "browser.settings.translationChoices"
        static let calendarPreviewsEnabled = "browser.settings.calendarPreviewsEnabled"
        static let meetingReminder = "browser.settings.meetingReminder"
        static let calendarFeeds = "browser.settings.calendarFeeds"
        static let appIcon = BrowserAppIcon.preferenceKey
        static let showsAISearchSuggestion = "browser.settings.showsAISearchSuggestion"
        static let developerReloadBehavior = "browser.settings.developerReloadBehavior"
        static let formatsJSON = "browser.settings.formatsJSON"
        static let opensLittleWindowFromAnyApp = "browser.settings.opensLittleWindowFromAnyApp"
        static let newDocumentsApp = "browser.settings.newDocumentsApp"
        static let contentBlocking = "browser.settings.contentBlocking"
        static let max = "browser.settings.max"
    }

    // MARK: Internal

    /// Read by the engine through `BrowserDownloadLocation` on its own thread.
    static let downloadDirectoryKey = "browser.settings.downloadDirectoryPath"
    /// Each profile's own search engine, suggestions, download folder and new-documents app, as the core writes them.
    static let profileSettingsKey = "browser.settings.profileSettings"
    /// Sites whose hover previews are set apart from the mail and recent pages switches.
    static let sidebarPreviewSitesKey = "browser.settings.sidebarPreviewSites"
    /// The profile each site's small windows open in, set by moving a small window's page to another profile.
    static let siteProfilesKey = "browser.settings.siteProfiles"
    static let activeProfileKey = "browser.session.activeProfile"
    static let hiddenTrayDownloadsKey = "browser.downloads.hiddenTrayPaths"
    /// Read by the engine through `BrowserPeekSettings`.
    static let peekEnabledKey = "browser.settings.peekEnabled"
    static let littleWindowOptionCommandClickKey = "browser.settings.littleWindowOptionCommandClick"
    /// Read by the engine through `BrowserPeekSettings`.
    static let smallWindowLifetimeKey = "browser.settings.smallWindowLifetime"

    @Published var automaticUpdatesEnabled: Bool {
        didSet { userDefaults.set(automaticUpdatesEnabled, forKey: Key.automaticUpdatesEnabled) }
    }

    @Published var updateChannel: BrowserUpdateChannel {
        didSet { userDefaults.set(updateChannel.rawValue, forKey: Key.updateChannel) }
    }

    /// The edition updates install; this bundle's until Settings picks another.
    @Published var updateEdition: BrowserEdition {
        didSet { userDefaults.set(updateEdition.rawValue, forKey: Key.updateEdition) }
    }

    @Published var appearancePreference: BrowserAppearancePreference {
        didSet { userDefaults.set(appearancePreference.rawValue, forKey: Key.appearancePreference) }
    }

    @Published var sidebarPosition: BrowserSidebarPosition {
        didSet { userDefaults.set(sidebarPosition.rawValue, forKey: Key.sidebarPosition) }
    }

    @Published var warnBeforeQuitting: Bool {
        didSet { userDefaults.set(warnBeforeQuitting, forKey: Key.warnBeforeQuitting) }
    }

    @Published var aiSearchProvider: BrowserAISearchProvider {
        didSet { userDefaults.set(aiSearchProvider.rawValue, forKey: Key.aiSearchProvider) }
    }

    /// The command bar's answer cards: sums, conversions, weather, encyclopedia entries and the rest.
    @Published var instantAnswersEnabled: Bool {
        didSet { userDefaults.set(instantAnswersEnabled, forKey: Key.instantAnswersEnabled) }
    }

    @Published var hapticFeedbackEnabled: Bool {
        didSet { userDefaults.set(hapticFeedbackEnabled, forKey: Key.hapticFeedbackEnabled) }
    }

    /// Asks before tabs or a Space move to another profile, whose pages load anew there.
    @Published var confirmsProfileMoves: Bool {
        didSet { userDefaults.set(confirmsProfileMoves, forKey: Key.confirmsProfileMoves) }
    }

    /// The Space's title row above its pinned tabs (the Space menu's Show/Hide Space Header).
    @Published var showsSpaceHeader: Bool {
        didSet { userDefaults.set(showsSpaceHeader, forKey: Key.showsSpaceHeader) }
    }

    @Published var restoreWindowsOnLaunch: Bool {
        didSet { userDefaults.set(restoreWindowsOnLaunch, forKey: Key.restoreWindowsOnLaunch) }
    }

    @Published var pictureInPictureEnabled: Bool {
        didSet { userDefaults.set(pictureInPictureEnabled, forKey: Key.pictureInPictureEnabled) }
    }

    /// "Allow window dragging from the top of websites", on by default.
    @Published var windowDraggingFromPageTopEnabled: Bool {
        didSet { userDefaults.set(windowDraggingFromPageTopEnabled, forKey: Key.windowDraggingFromPageTopEnabled) }
    }

    /// The bar of bookmarks under the toolbar. Off by default: the sidebar is
    /// where pages are kept, and the bar is there for those who want it.
    @Published var bookmarksBarVisible: Bool {
        didSet { userDefaults.set(bookmarksBarVisible, forKey: Key.bookmarksBarVisible) }
    }

    @Published var onboardingCompleted: Bool {
        didSet { userDefaults.set(onboardingCompleted, forKey: Key.onboardingCompleted) }
    }

    /// Settings ▸ Accounts ▸ Default Browser: whether OpenArc asks again, at most twice, to be the default browser
    /// after the welcome's step was passed over.
    @Published var defaultBrowserPromptsEnabled: Bool {
        didSet { userDefaults.set(defaultBrowserPromptsEnabled, forKey: Key.defaultBrowserPromptsEnabled) }
    }

    /// Off until the person turns it on: it lets local programs drive the browser. A Mac where OpenArc already
    /// linked the `openarc` tool had it on, when it was on by default, and keeps it.
    @Published var agentAccessEnabled: Bool {
        didSet { userDefaults.set(agentAccessEnabled, forKey: Key.agentAccessEnabled) }
    }

    /// The agents the person let drive the browser for good, by `BrowserAgentCaller.key`.
    @Published var agentApprovals: [BrowserAgentApproval] {
        didSet {
            userDefaults.set(try? JSONEncoder().encode(agentApprovals), forKey: Key.agentApprovals)
        }
    }

    /// Lets every local program in without asking; for automated checks and people who want it.
    @Published var agentAutoApprove: Bool {
        didSet { userDefaults.set(agentAutoApprove, forKey: Key.agentAutoApprove) }
    }

    @Published var toolbarConfiguration: BrowserToolbarConfiguration {
        didSet { userDefaults.set(toolbarConfiguration.storedValues, forKey: Key.toolbarConfiguration) }
    }

    @Published var siteURLToolbarEnabled: Bool {
        didSet { userDefaults.set(siteURLToolbarEnabled, forKey: Key.siteURLToolbarEnabled) }
    }

    @Published var openArcToolbar: Bool {
        didSet { userDefaults.set(openArcToolbar, forKey: Key.openArcToolbar) }
    }

    @Published var siteToolbarShowsFullURL: Bool {
        didSet { userDefaults.set(siteToolbarShowsFullURL, forKey: Key.siteToolbarShowsFullURL) }
    }

    /// A Chat button after the site controls, in the toolbar or the sidebar's address row. Off by default: the File
    /// and View menus always have Chat.
    @Published var chatButtonShown: Bool {
        didSet { userDefaults.set(chatButtonShown, forKey: Key.chatButtonShown) }
    }

    /// What turns the chat's dictation into text; macOS unless the person picks Whisper.
    @Published var dictationEngine: BrowserDictationEngine {
        didSet { userDefaults.set(dictationEngine.rawValue, forKey: Key.dictationEngine) }
    }

    /// The language dictation listens for (`BrowserDictationConfiguration.language`).
    @Published var dictationLanguage: String {
        didSet { userDefaults.set(dictationLanguage, forKey: Key.dictationLanguage) }
    }

    /// Offers an Ask row in the command bar for `aiSearchProvider` (Settings › Max).
    @Published var showsAISearchSuggestion: Bool {
        didSet { userDefaults.set(showsAISearchSuggestion, forKey: Key.showsAISearchSuggestion) }
    }

    @Published var appIcon: BrowserAppIcon {
        didSet { userDefaults.set(appIcon.rawValue, forKey: Key.appIcon) }
    }

    /// Off until asked for: it reads the subjects of unread mail, on this Mac only.
    @Published var mailPreviewsEnabled: Bool {
        didSet { userDefaults.set(mailPreviewsEnabled, forKey: Key.mailPreviewsEnabled) }
    }

    /// The translation offer's Never and Always choices, as the Rust core (`translation`) writes them; nil when none.
    @Published var translationChoices: String? {
        didSet {
            if let translationChoices {
                userDefaults.set(translationChoices, forKey: Key.translationChoices)
            } else {
                userDefaults.removeObject(forKey: Key.translationChoices)
            }
        }
    }

    /// Pinned calendar tabs show their next meeting, from the address kept in `calendarFeeds`.
    @Published var calendarPreviewsEnabled: Bool {
        didSet { userDefaults.set(calendarPreviewsEnabled, forKey: Key.calendarPreviewsEnabled) }
    }

    @Published var meetingReminder: BrowserMeetingReminder {
        didSet { userDefaults.set(meetingReminder.rawValue, forKey: Key.meetingReminder) }
    }

    /// Each pinned calendar tab's private calendar address, by the tab's sync identity, as the Rust core
    /// (`calendar`) writes them; on this Mac only.
    @Published var calendarFeeds: String? {
        didSet {
            if let calendarFeeds {
                userDefaults.set(calendarFeeds, forKey: Key.calendarFeeds)
            } else {
                userDefaults.removeObject(forKey: Key.calendarFeeds)
            }
        }
    }

    @Published var recentPagesPreviewsEnabled: Bool {
        didSet { userDefaults.set(recentPagesPreviewsEnabled, forKey: Key.recentPagesPreviewsEnabled) }
    }

    @Published var gitHubLiveFolderIDs: Set<String> {
        didSet { userDefaults.set(Array(gitHubLiveFolderIDs), forKey: Key.gitHubLiveFolderIDs) }
    }

    /// Folders the Library's Media leaves out; all of them show by default.
    @Published var hiddenMediaSources: Set<BrowserLibraryMediaSource> {
        didSet { userDefaults.set(hiddenMediaSources.map(\.rawValue), forKey: Key.hiddenMediaSources) }
    }

    @Published var soundEffectsEnabled: Bool {
        didSet { userDefaults.set(soundEffectsEnabled, forKey: Key.soundEffectsEnabled) }
    }

    @Published var passwordNeverOrigins: Set<String> {
        didSet { userDefaults.set(Array(passwordNeverOrigins), forKey: Key.passwordNeverOrigins) }
    }

    @Published var developerModeHosts: BrowserDeveloperModeHosts {
        didSet {
            userDefaults.set(
                coreDeveloperModeHostsWrite(hosts: developerModeHosts.core),
                forKey: Key.developerModeHosts,
            )
        }
    }

    /// JSON documents of sites in Developer Mode show in the built-in viewer (`OpenArcJSONViewer.js`).
    @Published var formatsJSON: Bool {
        didSet { userDefaults.set(formatsJSON, forKey: Key.formatsJSON) }
    }

    @Published var developerReloadBehavior: BrowserDeveloperReloadBehavior {
        didSet { userDefaults.set(developerReloadBehavior.rawValue, forKey: Key.developerReloadBehavior) }
    }

    @Published var allowsJavaScriptFromAppleEvents: Bool {
        didSet { userDefaults.set(allowsJavaScriptFromAppleEvents, forKey: Key.allowsJavaScriptFromAppleEvents) }
    }

    @Published var sharesThemeWithWebsites: Bool {
        didSet { userDefaults.set(sharesThemeWithWebsites, forKey: Key.sharesThemeWithWebsites) }
    }

    @Published var blurredChromeBackgroundEnabled: Bool {
        didSet { userDefaults.set(blurredChromeBackgroundEnabled, forKey: Key.blurredChromeBackgroundEnabled) }
    }

    /// Read by the engine through `BrowserSplitPaneLayout.showsFocusRing`.
    @Published var splitFocusRingEnabled: Bool {
        didSet {
            userDefaults.set(splitFocusRingEnabled, forKey: BrowserSplitPaneLayout.showsFocusRingKey)
            NotificationCenter.default.post(name: BrowserSplitPaneLayout.focusRingPreferenceDidChange, object: nil)
        }
    }

    @Published var batterySaverEnabled: Bool {
        didSet { userDefaults.set(batterySaverEnabled, forKey: Key.batterySaverEnabled) }
    }

    /// Profiles that keep an ad-blocking extension instead of the built-in blocker, by folder: the built-in blocker
    /// leaves their pages alone (`content_blocking::profiles`).
    @Published var adBlockerOffProfiles: [String] {
        didSet { userDefaults.set(adBlockerOffProfiles, forKey: Key.adBlockerOffProfiles) }
    }

    @Published var pinnedExtensionIDs: [String] {
        didSet { userDefaults.set(pinnedExtensionIDs, forKey: Key.pinnedExtensionIDs) }
    }

    /// Peek: Shift-clicked links open in a floating card.
    @Published var peekEnabled: Bool {
        didSet { userDefaults.set(peekEnabled, forKey: Self.peekEnabledKey) }
    }

    /// Links from other apps open in a small window, from which the page can
    /// move into a Space. On by default.
    @Published var littleArcEnabled: Bool {
        didSet { userDefaults.set(littleArcEnabled, forKey: Key.littleArcEnabled) }
    }

    /// An Option-Command-clicked link opens in a small
    /// window instead of a background tab. Off by default.
    @Published var opensOptionCommandClicksInLittleWindow: Bool {
        didSet {
            userDefaults.set(opensOptionCommandClicksInLittleWindow, forKey: Self.littleWindowOptionCommandClickKey)
        }
    }

    /// Option-Command-N in any app opens a small window. Off by default:
    /// it takes the key combination from every other app.
    @Published var smallWindowLifetime: BrowserSmallWindowLifetime {
        didSet { userDefaults.set(smallWindowLifetime.rawValue, forKey: Self.smallWindowLifetimeKey) }
    }

    @Published var opensLittleWindowFromAnyApp: Bool {
        didSet { userDefaults.set(opensLittleWindowFromAnyApp, forKey: Key.opensLittleWindowFromAnyApp) }
    }

    /// Folder preview: resting on a collapsed folder lists its tabs.
    @Published var folderPreviewsEnabled: Bool {
        didSet { userDefaults.set(folderPreviewsEnabled, forKey: Key.folderPreviewsEnabled) }
    }

    /// Peek for links to other sites from pinned tabs and Favorites. Off
    /// by default: sign-in flows that leave the site would open in a card.
    @Published var peeksLinksToOtherSites: Bool {
        didSet { userDefaults.set(peeksLinksToOtherSites, forKey: Key.peeksLinksToOtherSites) }
    }

    /// Rules for links from other apps, in order.
    @Published var linkRoutes: [BrowserLinkRoute] {
        didSet { userDefaults.set(coreLinkRoutesWrite(routes: linkRoutes.map(\.stored)), forKey: Key.linkRoutes) }
    }

    /// Site searches for the command bar, in order; the default set until edited.
    @Published var siteSearches: [BrowserSiteSearch] {
        didSet { userDefaults.set(coreSiteSearchesWrite(searches: siteSearches.map(\.core)), forKey: Key.siteSearches) }
    }

    /// The built-in ad, tracker and cookie banner blocker, and the sites allowed to show ads.
    @Published var contentBlocking: BrowserContentBlockingSettings {
        didSet { userDefaults.set(
            coreContentBlockingSettingsWrite(settings: contentBlocking.core),
            forKey: Key.contentBlocking,
        ) }
    }

    /// Which Max features are on; all are off until turned on in Settings.
    @Published var maxSettings: BrowserMaxSettings {
        didSet { userDefaults.set(coreMaxSettingsWrite(settings: maxSettings.core), forKey: Key.max) }
    }

    /// Each site's Boost, in the order they were made.
    @Published var boosts: [BrowserBoost] {
        didSet { userDefaults.set(coreBoostsWrite(boosts: boosts.map(\.core)), forKey: Key.boosts) }
    }

    /// Pages run Boosts; off, every Boost is kept but none applies.
    @Published var boostsEnabled: Bool {
        didSet { userDefaults.set(boostsEnabled, forKey: Key.boostsEnabled) }
    }

    /// Settings ▸ Tabs ▸ Performance: background tabs unload under memory pressure.
    @Published var tabSleepUnloadEnabled: Bool {
        didSet { userDefaults.set(tabSleepUnloadEnabled, forKey: Key.tabSleepUnloadEnabled) }
    }

    /// Background tabs that burn the CPU freeze until they are shown.
    @Published var tabSleepFreezeEnabled: Bool {
        didSet { userDefaults.set(tabSleepFreezeEnabled, forKey: Key.tabSleepFreezeEnabled) }
    }

    /// Sites that never sleep, as hosts; kept as one line by commas, which both interfaces read.
    @Published var tabSleepExceptions: [String] {
        didSet { userDefaults.set(tabSleepExceptions.joined(separator: ", "), forKey: Key.tabSleepExceptions) }
    }

    /// Remembered camera and microphone answers of every profile.
    @Published var sitePermissionDecisions: [BrowserSitePermissionDecision] {
        didSet {
            userDefaults.set(
                coreSitePermissionDecisionsWrite(decisions: sitePermissionDecisions.map(\.core)),
                forKey: Key.sitePermissionDecisions,
            )
        }
    }

    /// Files taken out of the sidebar's downloads tray; the files themselves stay.
    @Published private(set) var hiddenTrayDownloadPaths: [String] {
        didSet { userDefaults.set(hiddenTrayDownloadPaths, forKey: Self.hiddenTrayDownloadsKey) }
    }

    private let userDefaults: UserDefaults

    /// The person set agent access themselves, rather than leaving its default.
    var agentAccessChosen: Bool {
        userDefaults.object(forKey: Key.agentAccessEnabled) != nil
    }

    /// The active profile's search engine (Settings ▸ Profiles).
    var searchEngine: BrowserSearchEngine {
        get { profileSettings(for: activeProfileID).searchEngine }
        set { updateProfileSettings(for: activeProfileID) { $0.searchEngine = newValue } }
    }

    /// Whether the active profile's search engine suggests as one types.
    var searchEngineSuggestionsEnabled: Bool {
        get { profileSettings(for: activeProfileID).searchEngineSuggestionsEnabled }
        set { updateProfileSettings(for: activeProfileID) { $0.searchEngineSuggestionsEnabled = newValue } }
    }

    /// The app the active profile's new documents start in.
    var newDocumentsApp: BrowserNewDocumentsApp {
        get { profileSettings(for: activeProfileID).newDocumentsApp }
        set { updateProfileSettings(for: activeProfileID) { $0.newDocumentsApp = newValue } }
    }

    /// The active profile's download location; nil saves to the user's Downloads folder.
    var downloadDirectoryPath: String? {
        get { profileSettings(for: activeProfileID).downloadDirectoryPath }
        set { updateProfileSettings(for: activeProfileID) { $0.downloadDirectoryPath = newValue } }
    }

    /// The profile of the Space in front: its search engine, download folder and new-documents app apply. The
    /// window in front writes it as its Space changes; both interfaces and the engine's thread read it.
    var activeProfileID: String {
        get { Self.activeProfileID(userDefaults) }
        set {
            guard newValue != activeProfileID else { return }
            objectWillChange.send()
            userDefaults.set(newValue, forKey: Self.activeProfileKey)
        }
    }

    /// Where asking again to be the default browser stands (`core_default_browser_prompt_check`).
    var defaultBrowserPromptState: CoreDefaultBrowserPromptState {
        get {
            CoreDefaultBrowserPromptState(
                stage: coreDefaultBrowserPromptStageNamed(
                    name: userDefaults
                        .string(forKey: Key.defaultBrowserPromptStage),
                ),
                since: userDefaults.double(forKey: Key.defaultBrowserPromptSince),
            )
        }
        set {
            userDefaults.set(
                coreDefaultBrowserPromptStageName(stage: newValue.stage),
                forKey: Key.defaultBrowserPromptStage,
            )
            userDefaults.set(newValue.since, forKey: Key.defaultBrowserPromptSince)
        }
    }

    /// What OpenArc remembers of being the default browser, to tell when another one takes its place
    /// (`core_default_browser_hold_check`).
    var defaultBrowserHoldState: CoreDefaultBrowserHoldState {
        get {
            CoreDefaultBrowserHoldState(
                stage: coreDefaultBrowserHoldStageNamed(
                    name: userDefaults
                        .string(forKey: Key.defaultBrowserHoldStage),
                ),
                since: userDefaults.double(forKey: Key.defaultBrowserHoldSince),
            )
        }
        set {
            userDefaults.set(
                coreDefaultBrowserHoldStageName(stage: newValue.stage),
                forKey: Key.defaultBrowserHoldStage,
            )
            userDefaults.set(newValue.since, forKey: Key.defaultBrowserHoldSince)
        }
    }

    /// The browser that opened links before a week's trial began, by its bundle identifier, for Switch Back.
    var defaultBrowserPromptPrevious: String? {
        get { userDefaults.string(forKey: Key.defaultBrowserPromptPrevious) }
        set { userDefaults.set(newValue, forKey: Key.defaultBrowserPromptPrevious) }
    }

    init(userDefaults: UserDefaults = .standard) {
        self.userDefaults = userDefaults
        self.automaticUpdatesEnabled = Self.loadBool(userDefaults, key: Key.automaticUpdatesEnabled, defaultValue: true)
        let rawUpdateChannel = userDefaults.string(forKey: Key.updateChannel)
        self.updateChannel = rawUpdateChannel.flatMap(BrowserUpdateChannel.init(rawValue:)) ?? .stable
        let rawUpdateEdition = userDefaults.string(forKey: Key.updateEdition)
        self.updateEdition = rawUpdateEdition.flatMap(BrowserEdition.init(storedValue:)) ?? .current
        let rawAppearancePreference = userDefaults.string(forKey: Key.appearancePreference)
        self.appearancePreference = rawAppearancePreference
            .flatMap(BrowserAppearancePreference.init(rawValue:)) ?? .system
        self.warnBeforeQuitting = Self.loadBool(userDefaults, key: Key.warnBeforeQuitting, defaultValue: true)
        self.sidebarPosition = userDefaults.string(forKey: Key.sidebarPosition)
            .flatMap(BrowserSidebarPosition.init(rawValue:)) ?? .left
        let rawSearchEngine = userDefaults.string(forKey: Key.searchEngine)
        let rawAISearchProvider = userDefaults.string(forKey: Key.aiSearchProvider)
        self.aiSearchProvider = rawAISearchProvider.flatMap(BrowserAISearchProvider.init(rawValue:))
            ?? (rawSearchEngine == "perplexity" ? .perplexity : .chatGPT)
        self.instantAnswersEnabled = Self.loadBool(userDefaults, key: Key.instantAnswersEnabled, defaultValue: true)
        self.hapticFeedbackEnabled = Self.loadBool(userDefaults, key: Key.hapticFeedbackEnabled, defaultValue: true)
        self.restoreWindowsOnLaunch = Self.loadBool(userDefaults, key: Key.restoreWindowsOnLaunch, defaultValue: true)
        self.confirmsProfileMoves = Self.loadBool(userDefaults, key: Key.confirmsProfileMoves, defaultValue: true)
        self.showsSpaceHeader = Self.loadBool(userDefaults, key: Key.showsSpaceHeader, defaultValue: true)
        self.pictureInPictureEnabled = Self.loadBool(userDefaults, key: Key.pictureInPictureEnabled, defaultValue: true)
        self.windowDraggingFromPageTopEnabled = Self.loadBool(
            userDefaults,
            key: Key.windowDraggingFromPageTopEnabled,
            defaultValue: true,
        )
        self.bookmarksBarVisible = Self.loadBool(userDefaults, key: Key.bookmarksBarVisible, defaultValue: false)
        self.onboardingCompleted = Self.loadBool(userDefaults, key: Key.onboardingCompleted, defaultValue: false)
        self.defaultBrowserPromptsEnabled = Self.loadBool(
            userDefaults,
            key: Key.defaultBrowserPromptsEnabled,
            defaultValue: true,
        )
        self.agentAccessEnabled = Self.loadBool(
            userDefaults,
            key: Key.agentAccessEnabled,
            defaultValue: true,
        )
        self.agentApprovals = userDefaults.data(forKey: Key.agentApprovals)
            .flatMap { try? JSONDecoder().decode([BrowserAgentApproval].self, from: $0) } ?? []
        self.agentAutoApprove = Self.loadBool(userDefaults, key: Key.agentAutoApprove, defaultValue: false)
        self.toolbarConfiguration = userDefaults.stringArray(forKey: Key.toolbarConfiguration)
            .map(BrowserToolbarConfiguration.init(storedValues:)) ?? .standard
        self.siteURLToolbarEnabled = Self.loadBool(
            userDefaults,
            key: Key.siteURLToolbarEnabled,
            defaultValue: false,
        )
        self.showsAISearchSuggestion = Self.loadBool(
            userDefaults,
            key: Key.showsAISearchSuggestion,
            defaultValue: false,
        )
        self.appIcon = userDefaults.string(forKey: Key.appIcon).flatMap(BrowserAppIcon.init(rawValue:)) ?? .standard
        self.mailPreviewsEnabled = Self.loadBool(userDefaults, key: Key.mailPreviewsEnabled, defaultValue: false)
        self.translationChoices = userDefaults.string(forKey: Key.translationChoices)
        self.calendarPreviewsEnabled = Self.loadBool(userDefaults, key: Key.calendarPreviewsEnabled, defaultValue: true)
        self.meetingReminder = userDefaults.string(forKey: Key.meetingReminder)
            .flatMap(BrowserMeetingReminder.init(rawValue:)) ?? .oneMinute
        self.calendarFeeds = userDefaults.string(forKey: Key.calendarFeeds)
        self.recentPagesPreviewsEnabled = Self.loadBool(
            userDefaults,
            key: Key.recentPagesPreviewsEnabled,
            defaultValue: true,
        )
        self.gitHubLiveFolderIDs = Set(userDefaults.stringArray(forKey: Key.gitHubLiveFolderIDs) ?? [])
        self.hiddenMediaSources = Set(
            (userDefaults.stringArray(forKey: Key.hiddenMediaSources) ?? []).compactMap(BrowserLibraryMediaSource.init),
        )
        self.soundEffectsEnabled = Self.loadBool(userDefaults, key: Key.soundEffectsEnabled, defaultValue: true)
        self.passwordNeverOrigins = Set(userDefaults.stringArray(forKey: Key.passwordNeverOrigins) ?? [])
        // The Rust core (`preferences`) reads and writes these settings' JSON.
        self.developerModeHosts = userDefaults.data(forKey: Key.developerModeHosts)
            .flatMap { coreDeveloperModeHostsRead(data: $0) }
            .map(BrowserDeveloperModeHosts.init) ?? .init()
        self.formatsJSON = Self.loadBool(userDefaults, key: Key.formatsJSON, defaultValue: true)
        self.developerReloadBehavior = userDefaults.string(forKey: Key.developerReloadBehavior)
            .flatMap(BrowserDeveloperReloadBehavior.init(rawValue:)) ?? .reload
        self.allowsJavaScriptFromAppleEvents = Self.loadBool(
            userDefaults,
            key: Key.allowsJavaScriptFromAppleEvents,
            defaultValue: false,
        )
        self.sharesThemeWithWebsites = Self.loadBool(userDefaults, key: Key.sharesThemeWithWebsites, defaultValue: true)
        self.openArcToolbar = Self.loadBool(
            userDefaults,
            key: Key.openArcToolbar,
            defaultValue: false,
        )
        self.siteToolbarShowsFullURL = Self.loadBool(
            userDefaults,
            key: Key.siteToolbarShowsFullURL,
            defaultValue: false,
        )
        self.chatButtonShown = Self.loadBool(userDefaults, key: Key.chatButtonShown, defaultValue: false)
        self.dictationEngine = userDefaults.string(forKey: Key.dictationEngine)
            .flatMap(BrowserDictationEngine.init(rawValue:)) ?? .system
        self.dictationLanguage = userDefaults.string(forKey: Key.dictationLanguage) ?? ""
        self.blurredChromeBackgroundEnabled = Self.loadBool(
            userDefaults,
            key: Key.blurredChromeBackgroundEnabled,
            defaultValue: true,
        )
        self.batterySaverEnabled = Self.loadBool(userDefaults, key: Key.batterySaverEnabled, defaultValue: true)
        self.splitFocusRingEnabled = Self.loadBool(
            userDefaults,
            key: BrowserSplitPaneLayout.showsFocusRingKey,
            defaultValue: true,
        )
        self.pinnedExtensionIDs = Self.loadStringArray(userDefaults, key: Key.pinnedExtensionIDs)
        self.adBlockerOffProfiles = Self.loadStringArray(userDefaults, key: Key.adBlockerOffProfiles)
        self.hiddenTrayDownloadPaths = Self.loadStringArray(userDefaults, key: Self.hiddenTrayDownloadsKey)
        self.peekEnabled = Self.loadBool(userDefaults, key: Self.peekEnabledKey, defaultValue: true)
        self.littleArcEnabled = Self.loadBool(userDefaults, key: Key.littleArcEnabled, defaultValue: true)
        self.opensOptionCommandClicksInLittleWindow = userDefaults.bool(forKey: Self.littleWindowOptionCommandClickKey)
        self.opensLittleWindowFromAnyApp = userDefaults.bool(forKey: Key.opensLittleWindowFromAnyApp)
        self.smallWindowLifetime = userDefaults.object(forKey: Self.smallWindowLifetimeKey) == nil
            ? .twelveHours
            : BrowserSmallWindowLifetime(rawValue: userDefaults.double(forKey: Self.smallWindowLifetimeKey)) ??
            .twelveHours
        self.folderPreviewsEnabled = Self.loadBool(userDefaults, key: Key.folderPreviewsEnabled, defaultValue: true)
        self.peeksLinksToOtherSites = Self.loadBool(userDefaults, key: Key.peeksLinksToOtherSites, defaultValue: false)
        self.maxSettings = userDefaults.data(forKey: Key.max)
            .flatMap { coreMaxSettingsRead(data: $0, features: BrowserMaxFeature.allCases.map(\.rawValue)) }
            .map(BrowserMaxSettings.init) ?? BrowserMaxSettings()
        self.linkRoutes = userDefaults.data(forKey: Key.linkRoutes)
            .map { coreLinkRoutesRead(data: $0).compactMap(BrowserLinkRoute.init(stored:)) } ?? []
        self.siteSearches = userDefaults.data(forKey: Key.siteSearches)
            .flatMap { coreSiteSearchesRead(data: $0) }?
            .map { BrowserSiteSearch($0).withCurrentDefaultColor } ?? BrowserSiteSearch.arcDefaults
        self.sitePermissionDecisions = userDefaults.data(forKey: Key.sitePermissionDecisions)
            .map { coreSitePermissionDecisionsRead(data: $0).map(BrowserSitePermissionDecision.init) } ?? []
        let storedBoosts = userDefaults.data(forKey: Key.boosts).map { coreBoostsRead(data: $0) }
        let boosts = storedBoosts?.boosts.map(BrowserBoost.init) ?? []
        // Boosts saved before sync got their identities while being read; keep them.
        if storedBoosts?.needsSave == true {
            userDefaults.set(coreBoostsWrite(boosts: boosts.map(\.core)), forKey: Key.boosts)
        }
        self.boosts = boosts
        self.boostsEnabled = Self.loadBool(userDefaults, key: Key.boostsEnabled, defaultValue: true)
        self.tabSleepUnloadEnabled = Self.loadBool(userDefaults, key: Key.tabSleepUnloadEnabled, defaultValue: true)
        self.tabSleepFreezeEnabled = Self.loadBool(userDefaults, key: Key.tabSleepFreezeEnabled, defaultValue: true)
        self
            .tabSleepExceptions = coreTabSleepParseExceptions(
                text: userDefaults
                    .string(forKey: Key.tabSleepExceptions) ?? "",
            )
        self.contentBlocking = userDefaults.data(forKey: Key.contentBlocking)
            .flatMap { coreContentBlockingSettingsRead(data: $0) }
            .map(BrowserContentBlockingSettings.init) ?? .init()
    }

    /// Thread-safe, as `UserDefaults` is: the engine asks for the download folder on its own thread.
    static func activeProfileID(_ userDefaults: UserDefaults) -> String {
        userDefaults.string(forKey: activeProfileKey).flatMap { $0.isEmpty ? nil : $0 }
            ?? BrowserProfile.defaultDirectoryName
    }

    static func profileSettings(for profileID: String, userDefaults: UserDefaults) -> BrowserProfileSettings {
        let appWide = BrowserProfileSettings(
            searchEngine: userDefaults.string(forKey: Key.searchEngine)
                .flatMap(BrowserSearchEngine.init(rawValue:)) ?? .google,
            searchEngineSuggestionsEnabled: userDefaults.object(forKey: Key.searchEngineSuggestionsEnabled) == nil
                || userDefaults.bool(forKey: Key.searchEngineSuggestionsEnabled),
            downloadDirectoryPath: userDefaults.string(forKey: downloadDirectoryKey).flatMap { $0.isEmpty ? nil : $0 },
            newDocumentsApp: userDefaults.string(forKey: Key.newDocumentsApp)
                .flatMap(BrowserNewDocumentsApp.init(rawValue:)) ?? .googleDocs,
        )
        return BrowserProfileSettings(coreProfileSettingsRead(
            stored: userDefaults.string(forKey: profileSettingsKey),
            profile: profileID,
            fallback: appWide.core,
        ))
    }

    private static func loadBool(_ userDefaults: UserDefaults, key: String, defaultValue: Bool) -> Bool {
        guard userDefaults.object(forKey: key) != nil else {
            return defaultValue
        }

        return userDefaults.bool(forKey: key)
    }

    private static func loadStringArray(_ userDefaults: UserDefaults, key: String) -> [String] {
        guard let values = userDefaults.stringArray(forKey: key) else {
            return []
        }

        var seen = Set<String>()
        return values.filter { value in
            guard !value.isEmpty, !seen.contains(value) else {
                return false
            }

            seen.insert(value)
            return true
        }
    }

    func reloadUpdateFeed() {
        let channel = userDefaults.string(forKey: Key.updateChannel)
            .flatMap(BrowserUpdateChannel.init(rawValue:)) ?? .stable
        let edition = userDefaults.string(forKey: Key.updateEdition)
            .flatMap(BrowserEdition.init(storedValue:)) ?? .current
        if channel != updateChannel { updateChannel = channel }
        if edition != updateEdition { updateEdition = edition }
    }

    /// The settings `profileID` keeps for itself; where it has none, the values set before profiles kept their own.
    func profileSettings(for profileID: String) -> BrowserProfileSettings {
        Self.profileSettings(for: profileID, userDefaults: userDefaults)
    }

    func updateProfileSettings(for profileID: String, _ change: (inout BrowserProfileSettings) -> Void) {
        var settings = profileSettings(for: profileID)
        change(&settings)
        objectWillChange.send()
        userDefaults.set(
            coreProfileSettingsWrite(
                stored: userDefaults.string(forKey: Self.profileSettingsKey),
                profile: profileID,
                settings: settings.core,
            ),
            forKey: Self.profileSettingsKey,
        )
    }

    /// Whether a pinned tab or Favorite on the address shows its hover preview: the site's own choice, else the
    /// switch of its kind (the core's `sidebar_previews`).
    func sidebarPreviewShows(urlString: String, tabID: String? = nil) -> Bool {
        coreSidebarPreviewShows(
            stored: userDefaults.string(forKey: Self.sidebarPreviewSitesKey),
            url: urlString,
            tab: tabID,
            mailPreviews: mailPreviewsEnabled,
            recentPagesPreviews: recentPagesPreviewsEnabled,
        )
    }

    /// The site's own choice, or with nil the switches again.
    func setSidebarPreview(_ shows: Bool?, forURLString urlString: String, tabID: String? = nil) {
        objectWillChange.send()
        userDefaults.set(
            coreSidebarPreviewSet(
                stored: userDefaults.string(forKey: Self.sidebarPreviewSitesKey),
                url: urlString,
                tab: tabID,
                shows: shows,
            ),
            forKey: Self.sidebarPreviewSitesKey,
        )
    }

    /// Drops a deleted profile's own settings and the sites that opened in it.
    func removeProfileSettings(for profileID: String) {
        if adBlockerOffProfiles.contains(profileID) {
            adBlockerOffProfiles.removeAll { $0 == profileID }
        }
        if profileID == activeProfileID {
            activeProfileID = BrowserProfile.defaultDirectoryName
        }
        if let stored = userDefaults.string(forKey: Self.profileSettingsKey) {
            userDefaults.set(
                coreProfileSettingsRemove(stored: stored, profile: profileID),
                forKey: Self.profileSettingsKey,
            )
        }
        if let stored = userDefaults.string(forKey: Self.siteProfilesKey) {
            userDefaults.set(
                coreSiteProfileForgetProfile(stored: stored, profile: profileID),
                forKey: Self.siteProfilesKey,
            )
        }
    }

    /// The profile the site of the address opens in, of `profiles`, when one was chosen for it (the core's
    /// `site_profiles`).
    func siteProfile(forURLString urlString: String, among profiles: [String]) -> String? {
        coreSiteProfileForUrl(
            stored: userDefaults.string(forKey: Self.siteProfilesKey),
            url: urlString,
            profiles: profiles,
        )
    }

    func rememberSiteProfile(_ profileID: String, forURLString urlString: String) {
        userDefaults.set(
            coreSiteProfileRemember(
                stored: userDefaults.string(forKey: Self.siteProfilesKey),
                url: urlString,
                profile: profileID,
            ),
            forKey: Self.siteProfilesKey,
        )
    }

    /// Takes a file out of the tray, keeping the newest few hundred so the list stays short.
    func hideTrayDownload(path: String) {
        guard !hiddenTrayDownloadPaths.contains(path) else { return }
        hiddenTrayDownloadPaths = Array((hiddenTrayDownloadPaths + [path]).suffix(300))
    }
}

// MARK: - BrowserCommandID

enum BrowserCommandID: String, CaseIterable, Codable, Identifiable {
    case openSettings
    case setAsDefaultBrowser
    case newTab
    case openLocation
    case restoreLastClosedTab
    case stopLoading
    case exit
    case developerTools
    case shareTab
    case manageSpaces
    case translatePage
    case capturePortrait
    case blankWindow
    case viewMedia
    case networkInspector
    case toggleDeveloperMode
    case editBoost
    case viewBoosts
    case newEasel
    case viewEasels
    case newNote
    case newNoteInSplitView
    case exportNotes
    case importNotes
    case newChat
    case toggleChat
    case editSpaceTheme
    case togglePictureInPicture
    case joinMeeting
    case muteAllTabs
    case unmuteAllTabs
    case javaScriptConsole
    case inspectElements
    case viewSource
    case zoomIn
    case zoomOut
    case resetZoom
    case newWindow
    case newIncognitoWindow
    case newLittleWindow
    case openHistory
    case toggleBookmark
    case archiveTab
    case viewArchive
    case clearArchive
    case savePage
    case printPage
    case copyLink
    case copyLinkAsMarkdown
    case copyLinkAsQuote
    case showMobileTabs
    case describeBoost
    case watchPage
    case toggleSiteDarkMode
    case highlightSelection
    case toggleVideoViewer
    case hideDistractingItems
    case summarizePage
    case toggleReader
    case backToSearchResults
    case findInPage
    case findAndReplace
    case findNext
    case findPrevious
    case jumpToSelection
    case clearTemporaryTabs
    case togglePinTab
    case duplicateTab
    case pasteURLAsNewTab
    case renameTab
    case resetTabToPinnedURL
    case resetSpaceTabs
    case collapseAllFolders
    case expandAllFolders
    case newFolder
    case newSpace
    case captureFullPage
    case captureArea
    case viewDownloads
    case viewLibrary
    case selectNextTab
    case selectPreviousTab
    case selectNextTabAlternate
    case selectPreviousTabAlternate
    case selectNextSpace
    case selectPreviousSpace
    case revealCurrentTab
    case tidyTodayTabs
    case openExtensions
    case goToSidebarItem1
    case goToSidebarItem2
    case goToSidebarItem3
    case goToSidebarItem4
    case goToSidebarItem5
    case goToSidebarItem6
    case goToSidebarItem7
    case goToSidebarItem8
    case goToLastSidebarItem
    case goBack
    case goForward
    case reload
    case forceReload
    case clearCacheAndRefresh
    case clearCookiesAndRefresh
    case addSplitView
    case addTopSplit
    case addLeftSplit
    case addRightSplit
    case addBottomSplit
    case closeSplitPane
    case separateTabFromSplit
    case separateSplitView
    case toggleSplitOrientation
    case expandCurrentSplit
    case focusSplitPane1
    case focusSplitPane2
    case focusSplitPane3
    case focusSplitPane4
    case focusNextSplitPane
    case focusPreviousSplitPane
    case toggleSidebar
    case toggleSidebarRail
    case toggleSidebarPosition
    case toggleBookmarksBar
    case toggleSiteToolbar
    case customizeToolbar
    case whatsNew

    // MARK: Internal

    var id: String {
        rawValue
    }

    var defaultDescriptor: BrowserCommandDescriptor {
        switch self {
        case .openSettings:
            BrowserCommands.openSettings
        case .setAsDefaultBrowser:
            BrowserCommands.setAsDefaultBrowser
        case .newTab:
            BrowserCommands.newTab
        case .openLocation:
            BrowserCommands.openLocation
        case .restoreLastClosedTab:
            BrowserCommands.restoreLastClosedTab
        case .stopLoading:
            BrowserCommands.stopLoading
        case .exit:
            BrowserCommands.exit
        case .developerTools:
            BrowserCommands.developerTools
        case .shareTab:
            BrowserCommands.shareTab
        case .manageSpaces:
            BrowserCommands.manageSpaces
        case .translatePage:
            BrowserCommands.translatePage
        case .addBottomSplit:
            BrowserCommands.addBottomSplit
        case .addTopSplit:
            BrowserCommands.addTopSplit
        case .addRightSplit:
            BrowserCommands.addRightSplit
        case .addLeftSplit:
            BrowserCommands.addLeftSplit
        case .capturePortrait:
            BrowserCommands.capturePortrait
        case .blankWindow:
            BrowserCommands.blankWindow
        case .viewMedia:
            BrowserCommands.viewMedia
        case .networkInspector:
            BrowserCommands.networkInspector
        case .toggleDeveloperMode:
            BrowserCommands.toggleDeveloperMode
        case .editBoost:
            BrowserCommands.editBoost
        case .viewBoosts:
            BrowserCommands.viewBoosts
        case .newEasel:
            BrowserCommands.newEasel
        case .viewEasels:
            BrowserCommands.viewEasels
        case .newNote:
            BrowserCommands.newNote
        case .newNoteInSplitView:
            BrowserCommands.newNoteInSplitView
        case .newChat:
            BrowserCommands.newChat
        case .toggleChat:
            BrowserCommands.toggleChat
        case .exportNotes:
            BrowserCommands.exportNotes
        case .whatsNew:
            BrowserCommands.whatsNew
        case .importNotes:
            BrowserCommands.importNotes
        case .editSpaceTheme:
            BrowserCommands.editSpaceTheme
        case .togglePictureInPicture:
            BrowserCommands.togglePictureInPicture
        case .joinMeeting:
            BrowserCommands.joinMeeting
        case .muteAllTabs:
            BrowserCommands.muteAllTabs
        case .unmuteAllTabs:
            BrowserCommands.unmuteAllTabs
        case .javaScriptConsole:
            BrowserCommands.javaScriptConsole
        case .inspectElements:
            BrowserCommands.inspectElements
        case .viewSource:
            BrowserCommands.viewSource
        case .zoomIn:
            BrowserCommands.zoomIn
        case .zoomOut:
            BrowserCommands.zoomOut
        case .resetZoom:
            BrowserCommands.resetZoom
        case .newWindow:
            BrowserCommands.newWindow
        case .newIncognitoWindow:
            BrowserCommands.newIncognitoWindow
        case .newLittleWindow:
            BrowserCommands.newLittleWindow
        case .openHistory:
            BrowserCommands.openHistory
        case .toggleBookmark:
            BrowserCommands.toggleBookmark
        case .archiveTab:
            BrowserCommands.archiveTab
        case .viewArchive:
            BrowserCommands.viewArchive
        case .clearArchive:
            BrowserCommands.clearArchive
        case .savePage:
            BrowserCommands.savePage
        case .printPage:
            BrowserCommands.printPage
        case .copyLink:
            BrowserCommands.copyLink
        case .findInPage:
            BrowserCommands.findInPage
        case .findAndReplace:
            BrowserCommands.findAndReplace
        case .findNext:
            BrowserCommands.findNext
        case .findPrevious:
            BrowserCommands.findPrevious
        case .jumpToSelection:
            BrowserCommands.jumpToSelection
        case .clearTemporaryTabs:
            BrowserCommands.clearTemporaryTabs
        case .goBack:
            BrowserCommands.goBack
        case .goForward:
            BrowserCommands.goForward
        case .reload:
            BrowserCommands.reload
        case .forceReload:
            BrowserCommands.forceReload
        case .clearCacheAndRefresh:
            BrowserCommands.clearCacheAndRefresh
        case .clearCookiesAndRefresh:
            BrowserCommands.clearCookiesAndRefresh
        case .addSplitView:
            BrowserCommands.addSplitView
        case .closeSplitPane:
            BrowserCommands.closeSplitPane
        case .separateTabFromSplit:
            BrowserCommands.separateTabFromSplit
        case .separateSplitView:
            BrowserCommands.separateSplitView
        case .toggleSplitOrientation:
            BrowserCommands.toggleSplitOrientation
        case .expandCurrentSplit:
            BrowserCommands.expandCurrentSplit
        case .toggleSidebar:
            BrowserCommands.toggleSidebar
        case .toggleSidebarRail:
            BrowserCommands.toggleSidebarRail
        case .toggleSidebarPosition:
            BrowserCommands.toggleSidebarPosition
        case .focusSplitPane1:
            BrowserCommands.focusSplitPane1
        case .focusSplitPane2:
            BrowserCommands.focusSplitPane2
        case .focusSplitPane3:
            BrowserCommands.focusSplitPane3
        case .focusSplitPane4:
            BrowserCommands.focusSplitPane4
        case .focusNextSplitPane:
            BrowserCommands.focusNextSplitPane
        case .focusPreviousSplitPane:
            BrowserCommands.focusPreviousSplitPane
        case .toggleBookmarksBar:
            BrowserCommands.toggleBookmarksBar
        case .toggleSiteToolbar:
            BrowserCommands.toggleSiteToolbar
        case .customizeToolbar:
            BrowserCommands.customizeToolbar
        case .viewDownloads:
            BrowserCommands.viewDownloads
        case .viewLibrary:
            BrowserCommands.viewLibrary
        case .togglePinTab:
            BrowserCommands.togglePinTab
        case .duplicateTab:
            BrowserCommands.duplicateTab
        case .pasteURLAsNewTab:
            BrowserCommands.pasteURLAsNewTab
        case .renameTab:
            BrowserCommands.renameTab
        case .resetTabToPinnedURL:
            BrowserCommands.resetTabToPinnedURL
        case .resetSpaceTabs:
            BrowserCommands.resetSpaceTabs
        case .collapseAllFolders:
            BrowserCommands.collapseAllFolders
        case .expandAllFolders:
            BrowserCommands.expandAllFolders
        case .newSpace:
            BrowserCommands.newSpace
        case .newFolder:
            BrowserCommands.newFolder
        case .captureFullPage:
            BrowserCommands.captureFullPage
        case .captureArea:
            BrowserCommands.captureArea
        case .selectNextTab:
            BrowserCommands.selectNextTab
        case .selectPreviousTab:
            BrowserCommands.selectPreviousTab
        case .selectNextTabAlternate:
            BrowserCommands.selectNextTabAlternate
        case .selectPreviousTabAlternate:
            BrowserCommands.selectPreviousTabAlternate
        case .selectNextSpace:
            BrowserCommands.selectNextSpace
        case .revealCurrentTab:
            BrowserCommands.revealCurrentTab
        case .tidyTodayTabs:
            BrowserCommands.tidyTodayTabs
        case .openExtensions:
            BrowserCommands.openExtensions
        case .selectPreviousSpace:
            BrowserCommands.selectPreviousSpace
        case .copyLinkAsMarkdown:
            BrowserCommands.copyLinkAsMarkdown
        case .copyLinkAsQuote:
            BrowserCommands.copyLinkAsQuote
        case .showMobileTabs:
            BrowserCommands.showMobileTabs
        case .describeBoost:
            BrowserCommands.describeBoost
        case .watchPage:
            BrowserCommands.watchPage
        case .toggleSiteDarkMode:
            BrowserCommands.toggleSiteDarkMode
        case .highlightSelection:
            BrowserCommands.highlightSelection
        case .toggleVideoViewer:
            BrowserCommands.toggleVideoViewer
        case .hideDistractingItems:
            BrowserCommands.hideDistractingItems
        case .summarizePage:
            BrowserCommands.summarizePage
        case .toggleReader:
            BrowserCommands.toggleReader
        case .backToSearchResults:
            BrowserCommands.backToSearchResults
        case .goToSidebarItem1,
             .goToSidebarItem2,
             .goToSidebarItem3,
             .goToSidebarItem4,
             .goToSidebarItem5,
             .goToSidebarItem6,
             .goToSidebarItem7,
             .goToSidebarItem8:
            BrowserCommands.goToSidebarItem(sidebarItemIndex)
        case .goToLastSidebarItem:
            BrowserCommands.goToLastSidebarItem
        }
    }

    var layoutIndependentCommand: BrowserLayoutIndependentShortcutCommand {
        switch self {
        case .openSettings:
            .openSettings
        case .setAsDefaultBrowser:
            .setAsDefaultBrowser
        case .newTab:
            .newTab
        case .openLocation:
            .openLocation
        case .restoreLastClosedTab:
            .restoreLastClosedTab
        case .stopLoading:
            .stopLoading
        case .exit:
            .exit
        case .developerTools:
            .developerTools
        case .shareTab:
            .shareTab
        case .manageSpaces:
            .manageSpaces
        case .translatePage:
            .translatePage
        case .addBottomSplit:
            .addBottomSplit
        case .addTopSplit:
            .addTopSplit
        case .addRightSplit:
            .addRightSplit
        case .addLeftSplit:
            .addLeftSplit
        case .capturePortrait:
            .capturePortrait
        case .blankWindow:
            .blankWindow
        case .viewMedia:
            .viewMedia
        case .networkInspector:
            .networkInspector
        case .toggleDeveloperMode:
            .toggleDeveloperMode
        case .editBoost:
            .editBoost
        case .viewBoosts:
            .viewBoosts
        case .newEasel:
            .newEasel
        case .viewEasels:
            .viewEasels
        case .newNote:
            .newNote
        case .newNoteInSplitView:
            .newNoteInSplitView
        case .newChat:
            .newChat
        case .toggleChat:
            .toggleChat
        case .exportNotes:
            .exportNotes
        case .whatsNew:
            .whatsNew
        case .importNotes:
            .importNotes
        case .editSpaceTheme:
            .editSpaceTheme
        case .togglePictureInPicture:
            .togglePictureInPicture
        case .joinMeeting:
            .joinMeeting
        case .muteAllTabs:
            .muteAllTabs
        case .unmuteAllTabs:
            .unmuteAllTabs
        case .javaScriptConsole:
            .javaScriptConsole
        case .inspectElements:
            .inspectElements
        case .viewSource:
            .viewSource
        case .zoomIn:
            .zoomIn
        case .zoomOut:
            .zoomOut
        case .resetZoom:
            .resetZoom
        case .newWindow:
            .newWindow
        case .newIncognitoWindow:
            .newIncognitoWindow
        case .newLittleWindow:
            .newLittleWindow
        case .openHistory:
            .openHistory
        case .toggleBookmark:
            .toggleBookmark
        case .archiveTab:
            .archiveTab
        case .viewArchive:
            .viewArchive
        case .clearArchive:
            .clearArchive
        case .savePage:
            .savePage
        case .printPage:
            .printPage
        case .copyLink:
            .copyLink
        case .findInPage:
            .findInPage
        case .findAndReplace:
            .findAndReplace
        case .findNext:
            .findNextInPage
        case .findPrevious:
            .findPreviousInPage
        case .jumpToSelection:
            .jumpToSelection
        case .clearTemporaryTabs:
            .clearTemporaryTabs
        case .goBack:
            .goBack
        case .goForward:
            .goForward
        case .reload:
            .reload
        case .forceReload:
            .forceReload
        case .clearCacheAndRefresh:
            .clearCacheAndRefresh
        case .clearCookiesAndRefresh:
            .clearCookiesAndRefresh
        case .addSplitView:
            .addSplitView
        case .closeSplitPane:
            .closeSplitPane
        case .separateTabFromSplit:
            .separateTabFromSplit
        case .separateSplitView:
            .separateSplitView
        case .toggleSplitOrientation:
            .toggleSplitOrientation
        case .expandCurrentSplit:
            .expandCurrentSplit
        case .toggleSidebar:
            .toggleSidebar
        case .toggleSidebarRail:
            .toggleSidebarRail
        case .toggleSidebarPosition:
            .toggleSidebarPosition
        case .focusSplitPane1:
            .focusSplitPane1
        case .focusSplitPane2:
            .focusSplitPane2
        case .focusSplitPane3:
            .focusSplitPane3
        case .focusSplitPane4:
            .focusSplitPane4
        case .focusNextSplitPane:
            .focusNextSplitPane
        case .focusPreviousSplitPane:
            .focusPreviousSplitPane
        case .toggleBookmarksBar:
            .toggleBookmarksBar
        case .toggleSiteToolbar:
            .toggleSiteToolbar
        case .customizeToolbar:
            .customizeToolbar
        case .viewDownloads:
            .viewDownloads
        case .viewLibrary:
            .viewLibrary
        case .togglePinTab:
            .togglePinTab
        case .duplicateTab:
            .duplicateTab
        case .pasteURLAsNewTab:
            .pasteURLAsNewTab
        case .renameTab:
            .renameTab
        case .resetTabToPinnedURL:
            .resetTabToPinnedURL
        case .resetSpaceTabs:
            .resetSpaceTabs
        case .collapseAllFolders:
            .setAllFoldersExpanded(false)
        case .expandAllFolders:
            .setAllFoldersExpanded(true)
        case .newSpace:
            .newSpace
        case .newFolder:
            .newFolder
        case .captureFullPage:
            .captureFullPage
        case .captureArea:
            .captureArea
        case .selectNextTab:
            .selectNextTab
        case .selectPreviousTab,
             .selectPreviousTabAlternate:
            .selectPreviousTab
        case .selectNextTabAlternate:
            .selectNextTab
        case .selectNextSpace:
            .selectNextSpace
        case .revealCurrentTab:
            .revealCurrentTab
        case .tidyTodayTabs:
            .tidyTodayTabs
        case .openExtensions:
            .openExtensions
        case .selectPreviousSpace:
            .selectPreviousSpace
        case .copyLinkAsMarkdown:
            .copyLinkAsMarkdown
        case .copyLinkAsQuote:
            .copyLinkAsQuote
        case .showMobileTabs:
            .showMobileTabs
        case .describeBoost:
            .describeBoost
        case .watchPage:
            .watchPage
        case .toggleSiteDarkMode:
            .toggleSiteDarkMode
        case .highlightSelection:
            .highlightSelection
        case .toggleVideoViewer:
            .toggleVideoViewer
        case .hideDistractingItems:
            .hideDistractingItems
        case .summarizePage:
            .summarizePage
        case .toggleReader:
            .toggleReader
        case .backToSearchResults:
            .backToSearchResults
        case .goToSidebarItem1,
             .goToSidebarItem2,
             .goToSidebarItem3,
             .goToSidebarItem4,
             .goToSidebarItem5,
             .goToSidebarItem6,
             .goToSidebarItem7,
             .goToSidebarItem8:
            .goToSidebarItem(sidebarItemIndex)
        case .goToLastSidebarItem:
            .goToLastSidebarItem
        }
    }

    /// Position of a Go to Sidebar Item command, counted from 0.
    var sidebarItemIndex: Int {
        switch self {
        case .goToSidebarItem2: 1
        case .goToSidebarItem3: 2
        case .goToSidebarItem4: 3
        case .goToSidebarItem5: 4
        case .goToSidebarItem6: 5
        case .goToSidebarItem7: 6
        case .goToSidebarItem8: 7
        default: 0
        }
    }
}

// MARK: - BrowserShortcutResolving

protocol BrowserShortcutResolving: AnyObject {
    func shortcut(for commandID: BrowserCommandID) -> BrowserKeyboardShortcut
    func descriptor(for commandID: BrowserCommandID) -> BrowserCommandDescriptor
}

// MARK: - BrowserShortcutStore

final class BrowserShortcutStore: ObservableObject, BrowserShortcutResolving {
    // MARK: Private

    private enum Key {
        static let overrides = "browser.settings.shortcutOverrides"
    }

    /// What the table is built from: the overrides and the Spaces listed.
    private struct TableKey: Equatable {
        let overrides: [BrowserCommandID: BrowserKeyboardShortcut]
        let spaceOverrides: [String: BrowserKeyboardShortcut]
        let spaceIDs: [String]
    }

    /// The commands' and the listed Spaces' shortcuts as the core resolved them.
    private struct Resolved {
        let table: CoreShortcutTable
        let commands: [BrowserCommandID: BrowserKeyboardShortcut]
        let spaceDefaults: [String: BrowserKeyboardShortcut]
        let spaces: [String: BrowserKeyboardShortcut]
    }

    /// Keys the system keeps, and those of menu items outside the shortcut list, with the menu item each belongs
    /// to: a command given one would leave it to that item.
    private static let reservedShortcuts: [(shortcut: BrowserKeyboardShortcut, title: String)] = [
        (BrowserKeyboardShortcut("z"), BrowserStrings.menuUndo),
        (BrowserKeyboardShortcut("z", modifiers: [.command, .shift]), BrowserStrings.menuRedo),
        (BrowserKeyboardShortcut("x"), BrowserStrings.menuCut),
        (BrowserKeyboardShortcut("c"), BrowserStrings.menuCopy),
        (BrowserKeyboardShortcut("v"), BrowserStrings.menuPaste),
        (BrowserKeyboardShortcut("v", modifiers: [.command, .shift]), BrowserStrings.menuPasteAndMatchStyle),
        (BrowserKeyboardShortcut("a"), BrowserStrings.menuSelectAll),
        (BrowserKeyboardShortcut("q"), BrowserStrings.quitShortcutTitle),
        (BrowserKeyboardShortcut("h"), BrowserStrings.hideMenuItem(appName: ProcessInfo.processInfo.processName)),
        (BrowserKeyboardShortcut("h", modifiers: [.command, .option]), BrowserStrings.menuHideOthers),
        (BrowserKeyboardShortcut("m"), BrowserStrings.menuMinimize),
        (BrowserKeyboardShortcut("w", modifiers: [.command, .shift]), BrowserStrings.webAppCloseWindowAction),
        (BrowserKeyboardShortcut("b"), BrowserStrings.menuBold),
        (BrowserKeyboardShortcut("i"), BrowserStrings.menuItalic),
        (BrowserKeyboardShortcut("u"), BrowserStrings.menuUnderline),
        (BrowserKeyboardShortcut(":"), BrowserStrings.menuShowSpelling),
        (BrowserKeyboardShortcut(";"), BrowserStrings.menuCheckDocument),
        (BrowserKeyboardShortcut("f", modifiers: [.command, .control]), BrowserStrings.menuEnterFullScreen),
    ]

    /// The table of the last overrides and Spaces any store read, shared while they stay the same.
    private static let sharedTable = BrowserMutex<(key: TableKey, resolved: Resolved)?>(nil)

    /// The Spaces whose Go to Space commands are listed, in the sidebar's order: the active window's.
    var spacesProvider: () -> [(id: String, title: String)] = { [] }

    private let userDefaults: UserDefaults

    @Published private var overrides: [BrowserCommandID: BrowserKeyboardShortcut]

    /// Go to Space shortcuts the person set, by the Space's id; kept for Spaces of other windows too.
    @Published private var spaceOverrides: [String: BrowserKeyboardShortcut]

    // MARK: Internal

    var commandIDs: [BrowserCommandID] {
        BrowserCommandID.allCases
    }

    var spaces: [(id: String, title: String)] {
        spacesProvider()
    }

    /// The Rust core (`shortcuts`) resolves the shortcuts, the commands' then the listed Spaces'.
    private var resolved: Resolved {
        let key = TableKey(overrides: overrides, spaceOverrides: spaceOverrides, spaceIDs: spaces.map(\.id))
        if let shared = Self.sharedTable.withLock({ $0 }), shared.key == key {
            return shared.resolved
        }
        let spaceDefaults = coreSpaceShortcutDefaults(spaceIds: key.spaceIDs)
        let table = CoreShortcutTable(
            defaults: BrowserCommandID.allCases.map {
                CoreCommandShortcut(command: $0.rawValue, shortcut: $0.defaultDescriptor.shortcut.core)
            } + spaceDefaults,
            overrides: overrides.map { CoreCommandShortcut(command: $0.key.rawValue, shortcut: $0.value.core) }
                + key.spaceIDs.compactMap { id in
                    spaceOverrides[id].map { CoreCommandShortcut(
                        command: coreSpaceShortcutCommand(spaceId: id),
                        shortcut: $0.core,
                    ) }
                },
            reserved: Self.reservedShortcuts.map(\.shortcut.core),
        )
        let shortcuts = table.shortcuts().map(BrowserKeyboardShortcut.init)
        let commandCount = BrowserCommandID.allCases.count
        let resolved = Resolved(
            table: table,
            commands: Dictionary(uniqueKeysWithValues: zip(BrowserCommandID.allCases, shortcuts.prefix(commandCount))),
            spaceDefaults: Dictionary(
                uniqueKeysWithValues: zip(key.spaceIDs, spaceDefaults.map { BrowserKeyboardShortcut($0.shortcut) }),
            ),
            spaces: Dictionary(uniqueKeysWithValues: zip(key.spaceIDs, shortcuts.dropFirst(commandCount))),
        )
        Self.sharedTable.withLock { $0 = (key, resolved) }
        return resolved
    }

    init(userDefaults: UserDefaults = .standard) {
        self.userDefaults = userDefaults
        let loaded = Self.loadOverrides(userDefaults: userDefaults)
        self.overrides = loaded.commands
        self.spaceOverrides = loaded.spaces
    }

    private static func loadOverrides(userDefaults: UserDefaults) -> (
        commands: [BrowserCommandID: BrowserKeyboardShortcut],
        spaces: [String: BrowserKeyboardShortcut],
    ) {
        guard let data = userDefaults.data(forKey: Key.overrides) else {
            return ([:], [:])
        }
        let stored = (try? JSONSerialization.jsonObject(with: data)) as? [String: Any] ?? [:]
        let spaceCommands = stored.keys.filter { coreSpaceOfShortcutCommand(command: $0) != nil }.sorted()
        var commands = [BrowserCommandID: BrowserKeyboardShortcut]()
        var spaces = [String: BrowserKeyboardShortcut]()
        for item in coreShortcutOverridesRead(
            data: data,
            commands: BrowserCommandID.allCases.map(\.rawValue) + spaceCommands,
        ) {
            if let commandID = BrowserCommandID(rawValue: item.command) {
                commands[commandID] = BrowserKeyboardShortcut(item.shortcut)
            } else if let spaceID = coreSpaceOfShortcutCommand(command: item.command) {
                spaces[spaceID] = BrowserKeyboardShortcut(item.shortcut)
            }
        }
        return (commands, spaces)
    }

    /// A default added in a later version yields to a key the user already
    /// gave another command, so their own binding keeps working.
    func shortcut(for commandID: BrowserCommandID) -> BrowserKeyboardShortcut {
        resolved.commands[commandID] ?? commandID.defaultDescriptor.shortcut
    }

    func descriptor(for commandID: BrowserCommandID) -> BrowserCommandDescriptor {
        let defaultDescriptor = commandID.defaultDescriptor
        return BrowserCommandDescriptor(
            menuTitle: defaultDescriptor.menuTitle,
            helpTitle: defaultDescriptor.helpTitle,
            shortcut: shortcut(for: commandID),
        )
    }

    /// The command whose current shortcut is `shortcut`, if any.
    func command(using shortcut: BrowserKeyboardShortcut) -> BrowserCommandID? {
        resolved.table.command(shortcut: shortcut.core).flatMap { index in
            commandIDs.indices.contains(Int(index)) ? commandIDs[Int(index)] : nil
        }
    }

    func isCustomized(_ commandID: BrowserCommandID) -> Bool {
        overrides[commandID] != nil
    }

    @discardableResult func setShortcut(_ shortcut: BrowserKeyboardShortcut, for commandID: BrowserCommandID) -> Bool {
        guard conflictDescription(for: shortcut, excludingTarget: .command(commandID)) == nil else {
            return false
        }

        overrides[commandID] = coreShortcutOverride(
            shortcut: shortcut.core, defaultShortcut: commandID.defaultDescriptor.shortcut.core,
        ).map(BrowserKeyboardShortcut.init)
        persistOverrides()
        return true
    }

    func resetShortcut(for commandID: BrowserCommandID) {
        overrides[commandID] = nil
        persistOverrides()
    }

    func resetAllShortcuts() {
        overrides = [:]
        spaceOverrides = [:]
        persistOverrides()
    }

    // MARK: Go to Space

    /// The listed Space's Go to Space shortcut; nil for one not listed or without a key.
    func shortcut(forSpaceID spaceID: String) -> BrowserKeyboardShortcut? {
        resolved.spaces[spaceID].flatMap { $0.isAssigned ? $0 : nil }
    }

    /// The listed Space whose Go to Space shortcut is `shortcut`, if any.
    func spaceID(using shortcut: BrowserKeyboardShortcut) -> String? {
        guard let index = resolved.table.command(shortcut: shortcut.core).map(Int.init),
              index >= commandIDs.count else { return nil }
        let spaces = spaces
        return spaces.indices.contains(index - commandIDs.count) ? spaces[index - commandIDs.count].id : nil
    }

    func isCustomized(spaceID: String) -> Bool {
        spaceOverrides[spaceID] != nil
    }

    @discardableResult func setShortcut(_ shortcut: BrowserKeyboardShortcut, forSpaceID spaceID: String) -> Bool {
        guard let defaultShortcut = resolved.spaceDefaults[spaceID],
              conflictDescription(for: shortcut, excludingTarget: .space(spaceID)) == nil else { return false }
        spaceOverrides[spaceID] = coreShortcutOverride(shortcut: shortcut.core, defaultShortcut: defaultShortcut.core)
            .map(BrowserKeyboardShortcut.init)
        persistOverrides()
        return true
    }

    func resetShortcut(forSpaceID spaceID: String) {
        spaceOverrides[spaceID] = nil
        persistOverrides()
    }

    /// Spaces took new identities, old to new: the shortcuts set for them follow.
    func renameSpaces(_ renames: [String: String]) {
        let renamed = renames.filter { spaceOverrides[$0.key] != nil }
        guard !renamed.isEmpty else { return }
        for (old, new) in renamed {
            spaceOverrides[new] = spaceOverrides.removeValue(forKey: old)
        }
        persistOverrides()
    }

    func conflictDescription(for shortcut: BrowserKeyboardShortcut, excluding commandID: BrowserCommandID?) -> String? {
        conflictDescription(for: shortcut, excludingTarget: commandID.map(BrowserShortcutTarget.command))
    }

    func conflictDescription(
        for shortcut: BrowserKeyboardShortcut,
        excludingTarget target: BrowserShortcutTarget?,
    ) -> String? {
        let spaces = spaces
        let excluding: Int? =
            switch target {
            case .command(let commandID): commandIDs.firstIndex(of: commandID)
            case .space(let spaceID): spaces.firstIndex { $0.id == spaceID }.map { commandIDs.count + $0 }
            case nil: nil
            }
        switch resolved.table.conflict(shortcut: shortcut.core, excluding: excluding.map(UInt32.init)) {
        case .none:
            return nil
        case .command(let index):
            let index = Int(index)
            if commandIDs.indices.contains(index) {
                return commandIDs[index].defaultDescriptor.menuTitle
            }
            let space = spaces.indices.contains(index - commandIDs.count) ? spaces[index - commandIDs.count] : nil
            return space.map { BrowserStrings.menuGoToSpace($0.title) }
        case .reserved(let index):
            return Self.reservedShortcuts[Int(index)].title
        }
    }

    private func persistOverrides() {
        let items = overrides.map { CoreCommandShortcut(command: $0.key.rawValue, shortcut: $0.value.core) }
            + spaceOverrides.map { CoreCommandShortcut(
                command: coreSpaceShortcutCommand(spaceId: $0.key),
                shortcut: $0.value.core,
            ) }
        guard let data = coreShortcutOverridesWrite(overrides: items) else {
            userDefaults.removeObject(forKey: Key.overrides)
            return
        }
        userDefaults.set(data, forKey: Key.overrides)
    }
}

// MARK: - BrowserShortcutTarget

/// A row of Settings ▸ Shortcuts: a command, or going to a Space.
enum BrowserShortcutTarget: Hashable {
    case command(BrowserCommandID)
    case space(String)
}

extension BrowserKeyboardShortcut {
    init(_ core: CoreShortcut) {
        self.init(core.keyEquivalent, modifiers: NSEvent.ModifierFlags(rawValue: UInt(core.modifiers)))
    }

    var core: CoreShortcut {
        CoreShortcut(keyEquivalent: keyEquivalent, modifiers: UInt64(modifiers.rawValue))
    }
}

// MARK: - BrowserProfileSettings

/// What a profile keeps for itself in Settings ▸ Profiles. The rules and the stored form are in the core
/// (`profile_settings`).
struct BrowserProfileSettings: Equatable {
    var searchEngine: BrowserSearchEngine
    var searchEngineSuggestionsEnabled: Bool
    var downloadDirectoryPath: String?
    var newDocumentsApp: BrowserNewDocumentsApp

    var core: CoreProfileSettings {
        CoreProfileSettings(
            searchEngine: searchEngine.rawValue,
            searchSuggestions: searchEngineSuggestionsEnabled,
            downloadDirectory: downloadDirectoryPath ?? "",
            newDocumentsApp: newDocumentsApp.rawValue,
        )
    }

    init(
        searchEngine: BrowserSearchEngine,
        searchEngineSuggestionsEnabled: Bool,
        downloadDirectoryPath: String?,
        newDocumentsApp: BrowserNewDocumentsApp,
    ) {
        self.searchEngine = searchEngine
        self.searchEngineSuggestionsEnabled = searchEngineSuggestionsEnabled
        self.downloadDirectoryPath = downloadDirectoryPath
        self.newDocumentsApp = newDocumentsApp
    }

    init(_ core: CoreProfileSettings) {
        self.searchEngine = BrowserSearchEngine(rawValue: core.searchEngine) ?? .google
        self.searchEngineSuggestionsEnabled = core.searchSuggestions
        self.downloadDirectoryPath = core.downloadDirectory.isEmpty ? nil : core.downloadDirectory
        self.newDocumentsApp = BrowserNewDocumentsApp(rawValue: core.newDocumentsApp) ?? .googleDocs
    }
}

// MARK: - BrowserQuitWarningPolicy

struct BrowserQuitWarningPolicy {
    let warnsBeforeQuitting: Bool
    let openTabCount: Int
    var activeDownloadCount = 0

    /// The question Quit asks first; the rules are in the core (`quit_warning`).
    var warning: CoreQuitWarning {
        coreQuitWarning(
            warnsBeforeQuitting: warnsBeforeQuitting,
            openTabCount: UInt64(max(openTabCount, 0)),
            activeDownloadCount: UInt64(max(activeDownloadCount, 0)),
        )
    }

    var shouldWarn: Bool {
        warning != .none
    }
}

// MARK: - BrowserLibraryMediaSource

/// A folder the Library's Media shows pictures from.
enum BrowserLibraryMediaSource: String, CaseIterable {
    case documents
    case desktop
    case screenshots
    case captures
    case downloads

    var title: String {
        switch self {
        case .documents: BrowserStrings.libraryMediaDocuments
        case .desktop: BrowserStrings.libraryMediaDesktop
        case .screenshots: BrowserStrings.libraryMediaScreenshots
        case .captures: BrowserStrings.libraryMediaCaptures
        case .downloads: BrowserStrings.libraryMediaDownloads
        }
    }

    /// Screenshots go where the system's screenshot setting points, the Desktop by default.
    func folder(downloadDirectoryPath: String?) -> URL? {
        let files = FileManager.default
        switch self {
        case .documents:
            return files.urls(for: .documentDirectory, in: .userDomainMask).first
        case .desktop:
            return files.urls(for: .desktopDirectory, in: .userDomainMask).first
        case .screenshots:
            if let location = UserDefaults(suiteName: "com.apple.screencapture")?.string(forKey: "location"),
               !location.isEmpty
            {
                return URL(fileURLWithPath: (location as NSString).expandingTildeInPath, isDirectory: true)
            }
            return files.urls(for: .desktopDirectory, in: .userDomainMask).first
        case .captures:
            return BrowserCaptureStore.shared?.directory
        case .downloads:
            return BrowserDownloadLocation.directory(customPath: downloadDirectoryPath)
        }
    }
}

// MARK: - Stored settings

/// The settings as the Rust core (`preferences`) stores them.
extension BrowserLinkRoute {
    init?(stored: CoreLinkRoute) {
        guard let id = UUID(uuidString: stored.id) else { return nil }
        let destination: Destination =
            switch stored.destination {
            case .space(let profileID, let spaceID): .space(profileID: profileID, spaceID: spaceID)
            case .littleWindow: .littleWindow
            }
        self.init(
            id: id, match: stored.siteMatch ? .site : .contains, pattern: stored.pattern,
            destination: destination, spaceTitle: stored.spaceTitle,
        )
    }

    var stored: CoreLinkRoute {
        let destination: CoreLinkRouteDestination =
            switch destination {
            case .space(let profileID, let spaceID): .space(profileId: profileID, spaceId: spaceID)
            case .littleWindow: .littleWindow
            }
        return CoreLinkRoute(
            id: id.uuidString, siteMatch: match == .site, pattern: pattern, destination: destination,
            spaceTitle: spaceTitle,
        )
    }
}

extension BrowserDeveloperModeHosts {
    init(_ core: CoreDeveloperModeHosts) {
        self.init(enabled: Set(core.enabled), disabledDefaults: Set(core.disabledDefaults))
    }

    var core: CoreDeveloperModeHosts {
        CoreDeveloperModeHosts(enabled: Array(enabled), disabledDefaults: Array(disabledDefaults))
    }
}

extension BrowserMaxSettings {
    init(_ core: CoreMaxSettings) {
        self.init(
            enabledFeatures: Set(core.enabledFeatures.compactMap(BrowserMaxFeature.init(rawValue:))),
            enablesFutureFeatures: core.enablesFutureFeatures,
            knownFeatures: Set(core.knownFeatures),
        )
    }

    var core: CoreMaxSettings {
        CoreMaxSettings(
            enabledFeatures: enabledFeatures.map(\.rawValue),
            enablesFutureFeatures: enablesFutureFeatures,
            knownFeatures: Array(knownFeatures),
        )
    }
}

extension BrowserUserPreferencesStore {
    /// Each tip is shared between interfaces. Never persist a URL, selection or search term.
    func hasShownTip(_ tip: String) -> Bool {
        userDefaults.bool(forKey: "browser.tips." + tip)
    }

    func takeTip(_ tip: String) -> Bool {
        guard !hasShownTip(tip) else { return false }
        userDefaults.set(true, forKey: "browser.tips." + tip)
        return true
    }
}
