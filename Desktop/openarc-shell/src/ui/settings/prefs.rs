//! The stored preferences Settings shows, under the AppKit interface's keys (`BrowserUserPreferencesStore`), with
//! its defaults: the app's defaults on macOS, so both interfaces read and write the same values, and the data
//! folder's preferences file elsewhere ([`openarc_native::settings`]).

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
pub fn search_suggestions_enabled() -> bool {
    remote_suggestions_allowed(flag(key::SEARCH_SUGGESTIONS, true), text(key::SEARCH_ENGINE).as_deref())
}

pub fn remote_suggestions_allowed(enabled: bool, engine: Option<&str>) -> bool {
    enabled && engine.is_none_or(|engine| engine == "google")
}

/// Settings ▸ Search ▸ Instant Answers: the command bar's answer cards, on unless turned off.
pub fn instant_answers_enabled() -> bool {
    flag(key::INSTANT_ANSWERS, true)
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
    use openarc_core::web::search_engine::CoreSearchEngine::*;
    match text(key::SEARCH_ENGINE).as_deref() {
        Some("microsoftBing") => MicrosoftBing,
        Some("yahoo") => Yahoo,
        Some("duckDuckGo") => DuckDuckGo,
        Some("ecosia") => Ecosia,
        Some("brave") => Brave,
        Some("qwant") => Qwant,
        Some("yandex") => Yandex,
        Some("baidu") => Baidu,
        _ => Google,
    }
}

/// The sidebar stands at the window's right edge (Settings ▸ General ▸ Sidebar Position, View ▸ Move Sidebar), read
/// as each window lays out, so a change shows at once.
pub fn sidebar_on_right() -> bool {
    choice(key::SIDEBAR_POSITION, &["left", "right"], "left") == "right"
}

pub fn set_sidebar_on_right(right: bool) {
    set_text(key::SIDEBAR_POSITION, Some(if right { "right" } else { "left" }));
}

/// The keys, as `BrowserUserPreferencesStore.Key` and the classes that keep their own settings name them.
pub mod key {
    pub const AUTOMATIC_UPDATES: &str = "browser.settings.automaticUpdatesEnabled";
    pub const UPDATE_CHANNEL: &str = "browser.settings.updateChannel";
    pub const UPDATE_EDITION: &str = "browser.settings.updateEdition";
    pub const APPEARANCE: &str = "browser.settings.appearancePreference";
    pub const SIDEBAR_POSITION: &str = "browser.settings.sidebarPosition";
    pub const WARN_BEFORE_QUITTING: &str = "browser.settings.warnBeforeQuitting";
    pub const SEARCH_ENGINE: &str = "browser.settings.searchEngine";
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
    pub const BOOSTS_ENABLED: &str = "browser.settings.boostsEnabled";
    pub const SOUND_EFFECTS: &str = "browser.settings.soundEffectsEnabled";
    pub const RECENT_PAGES_PREVIEWS: &str = "browser.settings.recentPagesPreviewsEnabled";
    pub const MAIL_PREVIEWS: &str = "browser.settings.mailPreviewsEnabled";
    pub const APP_ICON: &str = "browser.settings.appIcon";
    pub const NEW_DOCUMENTS_APP: &str = "browser.settings.newDocumentsApp";
    pub const CONTENT_BLOCKING: &str = "browser.settings.contentBlocking";
    pub const MAX: &str = "browser.settings.max";
    pub const DOWNLOAD_DIRECTORY: &str = "browser.settings.downloadDirectoryPath";
    pub const ADAPTIVE_DARK_MODE: &str = "browser.adaptiveDarkMode.enabled";
    /// `BrowserInterfaceChoice.defaultsKey`: AppKit or GPUI for the Mac app's windows.
    pub const INTERFACE: &str = "browser.settings.interface";
    pub const CHROMIUM_ENGINE: &str = "BrowserChromiumEngine";
    pub const WEBKIT_ENGINE: &str = "BrowserWebKitEngine";
    pub const LADYBIRD_ENGINE: &str = "BrowserLadybirdEngine";
    pub const MOVES_PROTECTED_VIDEO_TO_WEBKIT: &str = "browser.settings.opensStreamingSitesInWebKit";
    pub const PLAYS_PROTECTED_MEDIA_IN_CHROMIUM: &str = "browser.settings.playsProtectedMediaInChromium";
    pub const SITE_ENGINES: &str = "browser.settings.siteEngines";
    pub const SHORTCUT_OVERRIDES: &str = "browser.settings.shortcutOverrides";
    pub const PROTECTED_VIDEO_SITES: &str = "browser.settings.protectedVideoSites";
    pub const TEMPORARY_TAB_LIFETIME: &str = "browser.settings.temporaryTabLifetime";
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn suggestions_come_only_with_the_switch_on_google() {
        assert!(remote_suggestions_allowed(true, None));
        assert!(remote_suggestions_allowed(true, Some("google")));
        assert!(!remote_suggestions_allowed(false, Some("google")));
        assert!(!remote_suggestions_allowed(true, Some("duckDuckGo")));
    }
}
