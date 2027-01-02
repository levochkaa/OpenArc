//! The stored preferences Settings shows, under the AppKit interface's keys (`BrowserUserPreferencesStore`), with
//! its defaults: the app's defaults on macOS, so both interfaces read and write the same values, and the data
//! folder's preferences file elsewhere ([`openarc_native::settings`]).

use openarc_core::web::links::CoreAiSearchProvider;
pub use openarc_native::settings::{defaults_double, defaults_has, set_defaults_double};

pub fn flag(key: &str, default: bool) -> bool {
    openarc_native::defaults_bool(key, default)
}

pub fn set_flag(key: &str, value: bool) {
    openarc_native::set_defaults_bool(key, value);
}

pub fn text(key: &str) -> Option<String> {
    openarc_native::defaults_string(None, key).filter(|value| !value.is_empty())
}

pub fn set_text(key: &str, value: Option<&str>) {
    openarc_native::settings::set_defaults_string(key, value);
}

/// The same profile-scoped answers back the site panel, requests, and Settings' Forget action.
pub fn site_permissions() -> Vec<openarc_core::site_permissions::CoreSitePermissionDecision> {
    data(key::SITE_PERMISSIONS)
        .map(|data| openarc_core::preferences::site_permission_decisions_read(data.into()))
        .unwrap_or_default()
}

pub fn set_site_permissions(decisions: Vec<openarc_core::site_permissions::CoreSitePermissionDecision>) {
    let data = openarc_core::preferences::site_permission_decisions_write(decisions);
    set_data(key::SITE_PERMISSIONS, Some(&data));
}

pub fn data(key: &str) -> Option<Vec<u8>> {
    openarc_native::defaults_data(key)
}

pub fn set_data(key: &str, value: Option<&[u8]>) {
    openarc_native::set_defaults_data(key, value);
}

/// A stored choice among `options` (their stored values), or `default` when the stored one is none of them.
pub fn choice<'a>(key: &str, options: &[&'a str], default: &'a str) -> &'a str {
    let stored = text(key);
    options.iter().copied().find(|option| stored.as_deref() == Some(*option)).unwrap_or(default)
}

/// Whether the command bar asks the search engine for suggestions: Settings ▸ Search ▸ Search Engine Suggestions, on
/// Google, whose suggestions it reads (AppKit's `canLoadRemoteSearchSuggestions`).
/// Private input stays local even if the ordinary profile permits network suggestions.
pub fn search_suggestions_enabled(incognito: bool) -> bool {
    if incognito {
        return false;
    }
    let settings = active_profile_settings();
    remote_suggestions_allowed(settings.search_suggestions, Some(&settings.search_engine))
}

/// The profile of the Space in front, whose search engine, download folder and new-documents app apply: the window
/// in front writes it as its Space changes, as the Mac app's does.
pub fn active_profile() -> String {
    text(key::ACTIVE_PROFILE).unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned())
}

pub fn set_active_profile(profile: &str) {
    if active_profile() != profile {
        set_text(key::ACTIVE_PROFILE, Some(profile));
        publish_download_directory();
    }
}

/// What a profile keeps for itself in Settings ▸ Profiles; where it has none, the values set before profiles kept
/// their own (the core's `profile_settings`).
pub fn profile_settings(profile: &str) -> openarc_core::profile_settings::CoreProfileSettings {
    let app_wide = openarc_core::profile_settings::CoreProfileSettings {
        search_engine: text(key::SEARCH_ENGINE)
            .filter(|engine| SEARCH_ENGINES.iter().any(|(value, _)| engine == value))
            .unwrap_or_else(|| "google".to_owned()),
        search_suggestions: flag(key::SEARCH_SUGGESTIONS, true),
        download_directory: text(key::DOWNLOAD_DIRECTORY).unwrap_or_default(),
        new_documents_app: text(key::NEW_DOCUMENTS_APP).unwrap_or_else(|| "googleDocs".to_owned()),
    };
    openarc_core::profile_settings::read(text(key::PROFILE_SETTINGS), profile.to_owned(), app_wide)
}

pub fn update_profile_settings(
    profile: &str,
    change: impl FnOnce(&mut openarc_core::profile_settings::CoreProfileSettings),
) {
    let mut settings = profile_settings(profile);
    change(&mut settings);
    let stored = openarc_core::profile_settings::write(text(key::PROFILE_SETTINGS), profile.to_owned(), settings);
    set_text(key::PROFILE_SETTINGS, Some(&stored));
    if profile == active_profile() {
        publish_download_directory();
    }
}

/// The native Mac engines watch defaults for a single directory. Keep the legacy setting as the migration fallback.
pub fn publish_download_directory() {
    #[cfg(target_os = "macos")]
    set_text("browser.session.downloadDirectory", Some(&active_profile_settings().download_directory));
}

/// Drops a deleted profile's own settings and the sites that opened in it.
pub fn remove_profile_settings(profile: &str) {
    crate::ui::password_prompt::forget_refusals(profile);
    let mut off = crate::content_blocking::ad_blocker_off_profiles();
    if off.iter().any(|directory| directory == profile) {
        off.retain(|directory| directory != profile);
        openarc_native::set_defaults_strings(crate::content_blocking::AD_BLOCKER_OFF_PROFILES, &off);
        crate::content_blocking::reload_settings();
    }
    if active_profile() == profile {
        set_active_profile(crate::profiles::WINDOW_PROFILE);
    }
    if let Some(stored) = text(key::PROFILE_SETTINGS) {
        let stored = openarc_core::profile_settings::remove(Some(stored), profile.to_owned());
        set_text(key::PROFILE_SETTINGS, Some(&stored));
    }
    if let Some(stored) = text(key::SITE_PROFILES) {
        let stored = openarc_core::site_profiles::forget_profile(Some(stored), profile.to_owned());
        set_text(key::SITE_PROFILES, Some(&stored));
    }
}

pub fn active_profile_settings() -> openarc_core::profile_settings::CoreProfileSettings {
    profile_settings(&active_profile())
}

pub fn remote_suggestions_allowed(enabled: bool, engine: Option<&str>) -> bool {
    enabled && engine.is_none_or(|engine| engine == "google")
}

/// Profiles, Max and the command bar share the stored ID, translated name and URL builder.
pub const AI_SEARCH_PROVIDERS: &[(CoreAiSearchProvider, &str, &str)] = &[
    (CoreAiSearchProvider::ChatGpt, "chatGPT", "browser.settings.ai_search_provider.chatgpt"),
    (CoreAiSearchProvider::Claude, "claude", "browser.settings.ai_search_provider.claude"),
    (CoreAiSearchProvider::Gemini, "gemini", "browser.settings.ai_search_provider.gemini"),
    (CoreAiSearchProvider::Perplexity, "perplexity", "browser.settings.ai_search_provider.perplexity"),
    (CoreAiSearchProvider::DeepSeek, "deepSeek", "browser.settings.ai_search_provider.deepseek"),
];

/// The selection in the command bar and the example in Settings › Max use the same color.
pub fn ai_search_color(provider: CoreAiSearchProvider) -> [u8; 3] {
    match provider {
        CoreAiSearchProvider::ChatGpt => [117, 169, 156],
        CoreAiSearchProvider::Claude => [217, 119, 87],
        CoreAiSearchProvider::Gemini => [66, 133, 244],
        CoreAiSearchProvider::Perplexity => [32, 128, 141],
        CoreAiSearchProvider::DeepSeek => [77, 107, 254],
        // These providers currently appear only in the mobile picker.
        CoreAiSearchProvider::GoogleAi
        | CoreAiSearchProvider::DuckAi
        | CoreAiSearchProvider::Brave
        | CoreAiSearchProvider::Kagi => [66, 133, 244],
    }
}

pub fn ai_search_provider() -> (CoreAiSearchProvider, &'static str, &'static str) {
    let saved = text(key::AI_SEARCH_PROVIDER);
    selected_provider(saved.as_deref(), || text(key::SEARCH_ENGINE).as_deref() == Some("perplexity"))
}

fn selected_provider(
    saved: Option<&str>,
    legacy_perplexity: impl FnOnce() -> bool,
) -> (CoreAiSearchProvider, &'static str, &'static str) {
    let find = |id: &str| AI_SEARCH_PROVIDERS.iter().copied().find(|(_, name, _)| *name == id);
    saved
        .and_then(find)
        .or_else(|| legacy_perplexity().then(|| find("perplexity")).flatten())
        .unwrap_or(AI_SEARCH_PROVIDERS[0])
}

/// Settings ▸ Search ▸ Instant Answers: the command bar's answer cards, on unless turned off.
pub fn instant_answers_enabled() -> bool {
    flag(key::INSTANT_ANSWERS, true)
}

/// Whether a pinned tab or Favorite on `url` shows its hover preview: the site's own choice (Show Hover Preview, the
/// site control center), else Settings' switch of its kind (the core's `sidebar_previews`).
pub fn sidebar_preview_shows(url: &str, tab: Option<&str>) -> bool {
    openarc_core::sidebar_previews::shows(
        text(key::SIDEBAR_PREVIEW_SITES),
        url.to_owned(),
        tab.map(str::to_owned),
        flag(key::MAIL_PREVIEWS, false),
        flag(key::RECENT_PAGES_PREVIEWS, true),
    )
}

/// Whether the site's tabs show their hover preview, on a site that has one.
pub fn sidebar_preview_site(url: &str) -> Option<bool> {
    openarc_core::sidebar_previews::kind(url.to_owned())?;
    Some(sidebar_preview_shows(url, None))
}

/// The site's own choice, or with `None` Settings' switch again.
pub fn set_sidebar_preview(url: &str, tab: Option<&str>, shows: Option<bool>) {
    let stored = openarc_core::sidebar_previews::set(
        text(key::SIDEBAR_PREVIEW_SITES),
        url.to_owned(),
        tab.map(str::to_owned),
        shows,
    );
    set_text(key::SIDEBAR_PREVIEW_SITES, Some(&stored));
}

/// The search engines Settings and the command bar's magnifier offer: the stored value and its title's string key,
/// in `BrowserSearchEngine`'s order.
pub const SEARCH_ENGINES: &[(&str, &str)] = &[
    ("google", "browser.settings.search_engine.google"),
    ("microsoftBing", "browser.settings.search_engine.microsoft_bing"),
    ("yahoo", "browser.settings.search_engine.yahoo"),
    ("duckDuckGo", "browser.settings.search_engine.duckduckgo"),
    ("ecosia", "browser.settings.search_engine.ecosia"),
    ("brave", "browser.settings.search_engine.brave"),
    ("qwant", "browser.settings.search_engine.qwant"),
    ("yandex", "browser.settings.search_engine.yandex"),
    ("baidu", "browser.settings.search_engine.baidu"),
];

/// The search engine the address field and the command bar search with (Settings ▸ Profiles ▸ Search Engine), read
/// each time, so a change shows at once.
pub fn search_engine() -> openarc_core::web::search_engine::CoreSearchEngine {
    profile_search_engine(&active_profile())
}

pub fn profile_search_engine(profile: &str) -> openarc_core::web::search_engine::CoreSearchEngine {
    use openarc_core::web::search_engine::CoreSearchEngine::*;
    match profile_settings(profile).search_engine.as_str() {
        "microsoftBing" => MicrosoftBing,
        "yahoo" => Yahoo,
        "duckDuckGo" => DuckDuckGo,
        "ecosia" => Ecosia,
        "brave" => Brave,
        "qwant" => Qwant,
        "yandex" => Yandex,
        "baidu" => Baidu,
        _ => Google,
    }
}

/// The sidebar stands at the window's right edge (Settings ▸ Appearance ▸ Sidebar Position, View ▸ Move Sidebar), read
/// as each window lays out, so a change shows at once.
pub fn sidebar_on_right() -> bool {
    choice(key::SIDEBAR_POSITION, &["left", "right"], "left") == "right"
}

pub fn set_sidebar_on_right(right: bool) {
    set_text(key::SIDEBAR_POSITION, Some(if right { "right" } else { "left" }));
}

/// The tabs stand along the window's top instead of in the docked sidebar (Settings ▸ Appearance ▸ Tabs), read as each
/// window lays out.
pub fn tabs_on_top() -> bool {
    choice(key::TABS_POSITION, &["sidebar", "top"], "sidebar") == "top"
}

pub fn set_tabs_on_top(top: bool) {
    set_text(key::TABS_POSITION, Some(if top { "top" } else { "sidebar" }));
}

/// The toolbar shows over pages. Until the person chooses, only under tabs along the top, where the address has no
/// sidebar to be in.
pub fn site_toolbar() -> bool {
    flag(crate::ui::window::SITE_TOOLBAR_KEY, tabs_on_top())
}

/// Tabs along the top keep a readable width and scroll, instead of shrinking to their icons.
pub fn top_tabs_scroll() -> bool {
    choice(key::TOP_TABS_WIDTH, &["shrink", "scroll"], "shrink") == "scroll"
}

/// The keys, as `BrowserUserPreferencesStore.Key` and the classes that keep their own settings name them.
pub mod key {
    pub const AUTOMATIC_UPDATES: &str = "browser.settings.automaticUpdatesEnabled";
    pub const UPDATE_CHANNEL: &str = "browser.settings.updateChannel";
    pub const UPDATE_EDITION: &str = "browser.settings.updateEdition";
    pub const APPEARANCE: &str = "browser.settings.appearancePreference";
    pub const SIDEBAR_POSITION: &str = "browser.settings.sidebarPosition";
    pub const TABS_POSITION: &str = "browser.settings.tabsPosition";
    pub const TOP_TABS_WIDTH: &str = "browser.settings.topTabsWidth";
    pub const SIDEBAR_WIDTH: &str = "browser.settings.sidebarWidth";
    pub const SIDEBAR_ICONS_ONLY: &str = "browser.settings.sidebarIconsOnly";
    pub const WARN_BEFORE_QUITTING: &str = "browser.settings.warnBeforeQuitting";
    pub const SEARCH_ENGINE: &str = "browser.settings.searchEngine";
    pub const SHOW_AI_SEARCH: &str = "browser.settings.showsAISearchSuggestion";
    pub const AI_SEARCH_PROVIDER: &str = "browser.settings.aiSearchProvider";
    pub const SEARCH_SUGGESTIONS: &str = "browser.settings.searchEngineSuggestionsEnabled";
    pub const INSTANT_ANSWERS: &str = "browser.settings.instantAnswersEnabled";
    pub const HAPTIC_FEEDBACK: &str = "browser.settings.hapticFeedbackEnabled";
    pub const CONFIRMS_PROFILE_MOVES: &str = "browser.settings.confirmsProfileMoves";
    pub const RESTORE_WINDOWS: &str = "browser.settings.restoreWindowsOnLaunch";
    /// The first window's Space, by its place, as `BrowserSessionPreferencesStore` keeps it.
    pub const SELECTED_SPACE_INDEX: &str = "browser.session.selectedSpaceIndex";
    pub const PICTURE_IN_PICTURE: &str = "browser.settings.pictureInPictureEnabled";
    pub const WINDOW_DRAGGING_FROM_PAGE_TOP: &str = "browser.settings.windowDraggingFromPageTopEnabled";
    pub const BOOKMARKS_BAR: &str = "browser.settings.bookmarksBarVisible";
    pub const AGENT_ACCESS: &str = "browser.settings.agentAccessEnabled";
    pub const AGENT_APPROVALS: &str = "browser.settings.agentApprovals";
    pub const AGENT_AUTO_APPROVE: &str = "browser.settings.agentAutoApprove";
    pub const ONBOARDING_COMPLETED: &str = "browser.settings.onboardingCompleted";
    pub const OPENARC_TOOLBAR: &str = "browser.settings.openArcToolbar";
    pub const TOOLBAR_FULL_URL: &str = "browser.settings.siteToolbarShowsFullURL";
    pub const BLURRED_BACKGROUND: &str = "browser.settings.blurredChromeBackgroundEnabled";
    pub const BATTERY_SAVER: &str = "browser.settings.batterySaverEnabled";
    pub const SPLIT_FOCUS_RING: &str = "browser.settings.splitFocusRingEnabled";
    pub const LITTLE_WINDOW: &str = "browser.settings.littleArcEnabled";
    pub const LITTLE_WINDOW_OPTION_COMMAND_CLICK: &str = "browser.settings.littleWindowOptionCommandClick";
    pub const LITTLE_WINDOW_ANY_APP: &str = "browser.settings.opensLittleWindowFromAnyApp";
    pub const SMALL_WINDOW_LIFETIME: &str = "browser.settings.smallWindowLifetime";
    pub const PEEK: &str = "browser.settings.peekEnabled";
    pub const PEEK_OTHER_SITES: &str = "browser.settings.peeksLinksToOtherSites";
    pub const LINK_ROUTES: &str = "browser.settings.linkRoutes";
    pub const SITE_SEARCHES: &str = "browser.settings.siteSearches";
    pub const SITE_PERMISSIONS: &str = "browser.settings.sitePermissionDecisions";
    pub const FOLDER_PREVIEWS: &str = "browser.settings.folderPreviewsEnabled";
    pub const SHARES_THEME: &str = "browser.settings.sharesThemeWithWebsites";
    pub const SENDS_USAGE_MARK: &str = "browser.settings.sendsUsageMark";
    /// What the last usage mark reported, for the core.
    pub const USAGE_MARK: &str = "browser.usageMark.state";
    pub const BOOSTS_ENABLED: &str = "browser.settings.boostsEnabled";
    /// A Flatpak's last answer from the desktop's portal; elsewhere the system keeps it.
    #[cfg(target_os = "linux")]
    pub const OPENS_AT_LOGIN: &str = "browser.settings.opensAtLogin";
    pub const SOUND_EFFECTS: &str = "browser.settings.soundEffectsEnabled";
    pub const RECENT_PAGES_PREVIEWS: &str = "browser.settings.recentPagesPreviewsEnabled";
    pub const MAIL_PREVIEWS: &str = "browser.settings.mailPreviewsEnabled";
    /// Sites whose hover previews are set apart from the switches above.
    pub const SIDEBAR_PREVIEW_SITES: &str = "browser.settings.sidebarPreviewSites";
    pub const CALENDAR_PREVIEWS: &str = "browser.settings.calendarPreviewsEnabled";
    pub const MEETING_REMINDER: &str = "browser.settings.meetingReminder";
    pub const CALENDAR_FEEDS: &str = "browser.settings.calendarFeeds";
    pub const APP_ICON: &str = "browser.settings.appIcon";
    pub const NEW_DOCUMENTS_APP: &str = "browser.settings.newDocumentsApp";
    pub const CONTENT_BLOCKING: &str = "browser.settings.contentBlocking";
    pub const MAX: &str = "browser.settings.max";
    pub const DOWNLOAD_DIRECTORY: &str = "browser.settings.downloadDirectoryPath";
    /// Each profile's own search engine, suggestions, download folder and new-documents app.
    pub const PROFILE_SETTINGS: &str = "browser.settings.profileSettings";
    pub const ACTIVE_PROFILE: &str = "browser.session.activeProfile";
    /// The profile each site's small windows open in, set by moving a small window's page to another profile.
    pub const SITE_PROFILES: &str = "browser.settings.siteProfiles";
    pub const ADAPTIVE_DARK_MODE: &str = "browser.adaptiveDarkMode.enabled";
    pub const CHROMIUM_ENGINE: &str = "BrowserChromiumEngine";
    pub const WEBKIT_ENGINE: &str = "BrowserWebKitEngine";
    pub const LADYBIRD_ENGINE: &str = "BrowserLadybirdEngine";
    pub const MOVES_PROTECTED_VIDEO_TO_WEBKIT: &str = "browser.settings.opensStreamingSitesInWebKit";
    pub const PLAYS_PROTECTED_MEDIA_IN_CHROMIUM: &str = "browser.settings.playsProtectedMediaInChromium";
    /// Pages' passkey requests go through Google Chrome, on until it is turned off (`BrowserGPUIPasskeys`).
    pub const PASSKEYS_THROUGH_CHROME: &str = "browser.passkeys.throughChrome";
    pub const SITE_ENGINES: &str = "browser.settings.siteEngines";
    pub const SHORTCUT_OVERRIDES: &str = "browser.settings.shortcutOverrides";
    pub const PROTECTED_VIDEO_SITES: &str = "browser.settings.protectedVideoSites";
    pub const TEMPORARY_TAB_LIFETIME: &str = "browser.settings.temporaryTabLifetime";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ai_search_keeps_the_saved_provider_and_the_original_perplexity_default() {
        for &(provider, id, title) in AI_SEARCH_PROVIDERS {
            assert_eq!(selected_provider(Some(id), || panic!("already chosen")), (provider, id, title));
        }
        assert_eq!(selected_provider(Some("unknown"), || true).0, CoreAiSearchProvider::Perplexity);
        assert_eq!(selected_provider(None, || false).0, CoreAiSearchProvider::ChatGpt);
    }

    #[test]
    fn private_input_keeps_local_answers_without_contacting_a_service() {
        use crate::instant_answers::{Plan, plan};

        let network = search_suggestions_enabled(true);
        assert!(!network);
        assert_eq!(plan("weather in Paris", true, network), Plan::None);
        assert!(matches!(plan("12*3", true, network), Plan::Local(_)));
        assert!(matches!(plan("10 km in miles", true, network), Plan::Local(_)));
        assert_eq!(plan("12*3", false, network), Plan::None);
    }

    #[test]
    fn suggestions_come_only_with_the_switch_on_google() {
        assert!(remote_suggestions_allowed(true, None));
        assert!(remote_suggestions_allowed(true, Some("google")));
        assert!(!remote_suggestions_allowed(false, Some("google")));
        assert!(!remote_suggestions_allowed(true, Some("duckDuckGo")));
    }
}
