//! The site control center's rules: Adaptive Dark Mode and a site's exception to it, the site's settings the panel
//! lists (which kinds, in what order, the values each offers and how the engine numbers them), Developer Mode's
//! sites, and Reader's settings. The Mac app's `BrowserSiteDarkMode`, `BrowserSiteSettingKind`,
//! `BrowserDeveloperModeHosts` and `BrowserReaderSettings` keep the same rules; the desktop shell reads them here.

use crate::import::foundation::lowercased;
use crate::preferences::CoreDeveloperModeHosts;
use crate::web::components::UrlComponents;

// MARK: - Adaptive Dark Mode

/// The host a site's dark mode exception is kept under: the address's host, lowercased, without `www.`.
pub fn dark_mode_host(url: &str) -> Option<String> {
    let host = lowercased(&UrlComponents::parse(url)?.url_host()?);
    if host.is_empty() {
        return None;
    }
    Some(host.strip_prefix("www.").map(str::to_owned).unwrap_or(host))
}

/// Adaptive Dark Mode: while it is on and the appearance is dark, websites show dark, except the sites turned off
/// for it.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SiteDarkMode {
    pub enabled: bool,
    pub excluded_hosts: Vec<String>,
}

impl SiteDarkMode {
    /// On for the site, whatever the appearance.
    pub fn is_on(&self, url: &str) -> bool {
        self.enabled && dark_mode_host(url).is_some_and(|host| !self.excluded_hosts.contains(&host))
    }

    /// The site's pages show dark now.
    pub fn shows_dark(&self, url: &str, appearance_dark: bool) -> bool {
        appearance_dark && self.is_on(url)
    }

    /// Dark Mode for This Site: turns Adaptive Dark Mode on, for the site too, when it was off; otherwise turns it
    /// off for the site, or back on. Whether anything changed.
    pub fn toggle(&mut self, url: &str) -> bool {
        let Some(host) = dark_mode_host(url) else { return false };
        if !self.enabled {
            self.excluded_hosts.retain(|excluded| excluded != &host);
            self.enabled = true;
            return true;
        }
        if let Some(index) = self.excluded_hosts.iter().position(|excluded| excluded == &host) {
            self.excluded_hosts.remove(index);
        } else {
            self.excluded_hosts.push(host);
        }
        // Kept sorted, as the Mac app writes the list.
        self.excluded_hosts.sort();
        true
    }
}

// MARK: - Site settings

/// A setting the site control center lists for a site, in the order it lists them. Camera and microphone are the
/// app's remembered answers (on Windows and Linux the Chrome engine's, which remembers them itself), content blocking
/// and Developer Mode its own features; the others are the engine's content settings. JavaScript and cookies show
/// where the engine tells them (the Chrome engine on Windows and Linux).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteSettingKind {
    ContentBlocking,
    Camera,
    Microphone,
    Location,
    Notifications,
    Clipboard,
    Popups,
    Sound,
    AutomaticDownloads,
    Midi,
    WindowManagement,
    LocalFonts,
    IdleDetection,
    AutoPictureInPicture,
    JavaScript,
    Cookies,
    /// The hover preview of the site's pinned tabs and Favorites, on sites that have one.
    SidebarPreview,
    DeveloperMode,
}

/// A value of a site setting.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum SiteSettingValue {
    Allow,
    Block,
    Ask,
    /// The profile's default, which removes the site's own value.
    Default,
    On,
    Off,
}

impl SiteSettingKind {
    pub const ALL: [Self; 18] = [
        Self::ContentBlocking,
        Self::Camera,
        Self::Microphone,
        Self::Location,
        Self::Notifications,
        Self::Clipboard,
        Self::Popups,
        Self::Sound,
        Self::AutomaticDownloads,
        Self::Midi,
        Self::WindowManagement,
        Self::LocalFonts,
        Self::IdleDetection,
        Self::AutoPictureInPicture,
        Self::JavaScript,
        Self::Cookies,
        Self::SidebarPreview,
        Self::DeveloperMode,
    ];

    /// The name the Mac app stores and identifies the setting by (`BrowserSiteSettingKind`'s raw value).
    pub fn name(self) -> &'static str {
        match self {
            Self::ContentBlocking => "contentBlocking",
            Self::Camera => "camera",
            Self::Microphone => "microphone",
            Self::Location => "location",
            Self::Notifications => "notifications",
            Self::Clipboard => "clipboard",
            Self::Popups => "popups",
            Self::Sound => "sound",
            Self::AutomaticDownloads => "automaticDownloads",
            Self::Midi => "midi",
            Self::WindowManagement => "windowManagement",
            Self::LocalFonts => "localFonts",
            Self::IdleDetection => "idleDetection",
            Self::AutoPictureInPicture => "autoPictureInPicture",
            Self::JavaScript => "javascript",
            Self::Cookies => "cookies",
            Self::SidebarPreview => "sidebarPreview",
            Self::DeveloperMode => "developerMode",
        }
    }

    /// The engine's content setting behind it, by the name the engines take; none for the app's own.
    pub fn engine_kind(self) -> Option<&'static str> {
        match self {
            Self::ContentBlocking | Self::Camera | Self::Microphone | Self::SidebarPreview | Self::DeveloperMode => {
                None
            }
            other => Some(other.name()),
        }
    }

    /// The SF Symbol of its badge.
    pub fn symbol(self) -> &'static str {
        match self {
            Self::ContentBlocking => "shield.lefthalf.filled",
            Self::Camera => "video",
            Self::Microphone => "mic",
            Self::Location => "location",
            Self::Notifications => "bell",
            Self::Clipboard => "doc.on.clipboard",
            Self::Popups => "macwindow.badge.plus",
            Self::Sound => "speaker.wave.2",
            Self::AutomaticDownloads => "arrow.down.circle",
            Self::Midi => "pianokeys",
            Self::WindowManagement => "macwindow.on.rectangle",
            Self::LocalFonts => "textformat",
            Self::IdleDetection => "moon.zzz",
            Self::AutoPictureInPicture => "pip",
            Self::JavaScript => "curlybraces",
            Self::Cookies => "cylinder.split.1x2.fill",
            Self::SidebarPreview => "rectangle.on.rectangle",
            Self::DeveloperMode => "hammer",
        }
    }

    /// The values its menu offers, in order; the engine has no Ask for pop-ups, sound, JavaScript and cookies.
    pub fn choices(self) -> &'static [SiteSettingValue] {
        use SiteSettingValue::*;
        match self {
            Self::ContentBlocking => &[Block, Allow],
            Self::SidebarPreview | Self::DeveloperMode => &[On, Off],
            Self::Popups | Self::Sound | Self::JavaScript | Self::Cookies => &[Allow, Block],
            _ => &[Allow, Block, Ask],
        }
    }

    /// The badge shows white while the setting is on or allowed; the blocker is on while it blocks.
    pub fn is_active(self, value: SiteSettingValue) -> bool {
        match self {
            Self::ContentBlocking => value == SiteSettingValue::Block,
            _ => matches!(value, SiteSettingValue::On | SiteSettingValue::Allow),
        }
    }

    /// A value's menu item is checked: Ask covers the profile's default.
    pub fn is_chosen(choice: SiteSettingValue, value: SiteSettingValue) -> bool {
        choice == value || (choice == SiteSettingValue::Ask && value == SiteSettingValue::Default)
    }
}

impl SiteSettingValue {
    /// An engine content setting's value as the engines number it (Chromium's `ContentSetting`); none for the
    /// values the panel does not show.
    pub fn from_engine(value: i32) -> Option<Self> {
        match value {
            1 => Some(Self::Allow),
            2 => Some(Self::Block),
            3 => Some(Self::Ask),
            _ => None,
        }
    }

    /// The engine's number for the value; the default for the others.
    pub fn engine_value(self) -> i32 {
        match self {
            Self::Allow => 1,
            Self::Block => 2,
            Self::Ask => 3,
            _ => 0,
        }
    }
}

/// The engine's value of a site's setting that the panel shows: one that differs from the profile's default.
pub fn engine_site_value(value: i32, profile_default: i32) -> Option<SiteSettingValue> {
    if value == profile_default { None } else { SiteSettingValue::from_engine(value) }
}

/// The number to store for a chosen value: the profile default's own value is stored as the default, so the site
/// follows later changes to it.
pub fn engine_value_to_store(value: SiteSettingValue, profile_default: i32) -> i32 {
    let value = value.engine_value();
    if value == profile_default { 0 } else { value }
}

/// What the panel knows about a site, for its rows.
#[derive(Clone, Debug, Default)]
pub struct SiteSettingsInput {
    /// Whether the built-in blocker blocks anything, and whether it is allowed on this site.
    pub content_blocking: Option<bool>,
    /// The remembered camera and microphone answers for the site's origin.
    pub camera: Option<bool>,
    pub microphone: Option<bool>,
    /// The engine's values that differ from the profile's default, by kind.
    pub engine: Vec<(SiteSettingKind, SiteSettingValue)>,
    /// Whether the site's tabs show their hover preview, on a site that has one.
    pub sidebar_preview: Option<bool>,
    /// Developer Mode for the site, when the address has a web host.
    pub developer_mode: Option<bool>,
}

/// The rows the panel lists for a site, in kind order: the blocker while it blocks anything, remembered camera and
/// microphone answers, the engine's values, then Developer Mode.
pub fn site_setting_rows(input: &SiteSettingsInput) -> Vec<(SiteSettingKind, SiteSettingValue)> {
    let answer = |allowed: Option<bool>| {
        allowed.map(|allowed| if allowed { SiteSettingValue::Allow } else { SiteSettingValue::Block })
    };
    SiteSettingKind::ALL
        .into_iter()
        .filter_map(|kind| {
            let value = match kind {
                SiteSettingKind::ContentBlocking => answer(input.content_blocking),
                SiteSettingKind::Camera => answer(input.camera),
                SiteSettingKind::Microphone => answer(input.microphone),
                SiteSettingKind::SidebarPreview => {
                    input.sidebar_preview.map(|on| if on { SiteSettingValue::On } else { SiteSettingValue::Off })
                }
                SiteSettingKind::DeveloperMode => {
                    input.developer_mode.map(|on| if on { SiteSettingValue::On } else { SiteSettingValue::Off })
                }
                _ => input.engine.iter().find(|(engine_kind, _)| *engine_kind == kind).map(|(_, value)| *value),
            };
            value.map(|value| (kind, value))
        })
        .collect()
}

// MARK: - Developer Mode

/// Sites in Developer Mode until turned off for them.
pub const DEVELOPER_MODE_DEFAULT_HOSTS: [&str; 2] = ["localhost", "127.0.0.1"];

/// The host Developer Mode is kept under: a web address's host, lowercased.
pub fn developer_mode_host(url: &str) -> Option<String> {
    let components = UrlComponents::parse(url)?;
    let scheme = components.scheme()?;
    if scheme != "http" && scheme != "https" {
        return None;
    }
    Some(lowercased(&components.host()?))
}

pub fn developer_mode_enabled(hosts: &CoreDeveloperModeHosts, host: &str) -> bool {
    hosts.enabled.iter().any(|enabled| enabled == host)
        || (DEVELOPER_MODE_DEFAULT_HOSTS.contains(&host) && !hosts.disabled_defaults.iter().any(|off| off == host))
}

/// Turns Developer Mode on or off for a host.
pub fn set_developer_mode(hosts: &mut CoreDeveloperModeHosts, host: &str, on: bool) {
    let is_default = DEVELOPER_MODE_DEFAULT_HOSTS.contains(&host);
    hosts.enabled.retain(|enabled| enabled != host);
    hosts.disabled_defaults.retain(|off| off != host);
    if on && !is_default {
        hosts.enabled.push(host.to_owned());
    } else if !on && is_default {
        hosts.disabled_defaults.push(host.to_owned());
    }
}

// MARK: - Reader

/// How Reader shows articles, kept for every site.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ReaderSettings {
    pub theme: String,
    pub font: String,
    pub size: i64,
}

pub const READER_THEMES: [&str; 4] = ["light", "sepia", "gray", "dark"];
pub const READER_FONTS: [&str; 9] =
    ["San Francisco", "New York", "Athelas", "Charter", "Georgia", "Iowan", "Palatino", "Seravek", "Times New Roman"];

impl Default for ReaderSettings {
    fn default() -> Self {
        Self { theme: "light".to_owned(), font: "San Francisco".to_owned(), size: 19 }
    }
}

impl ReaderSettings {
    /// The settings as stored, each value that is not one Reader offers replaced by its default and the size kept
    /// between 14 and 32.
    pub fn valid(theme: Option<String>, font: Option<String>, size: Option<i64>) -> Self {
        let defaults = Self::default();
        Self {
            theme: theme.filter(|theme| READER_THEMES.contains(&theme.as_str())).unwrap_or(defaults.theme),
            font: font.filter(|font| READER_FONTS.contains(&font.as_str())).unwrap_or(defaults.font),
            size: size.unwrap_or(defaults.size).clamp(14, 32),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dark_mode_turns_on_for_every_site_then_off_and_back_for_one() {
        let mut dark = SiteDarkMode::default();
        assert!(!dark.is_on("https://www.example.com/a"));
        assert!(dark.toggle("https://www.Example.com/a"));
        assert!(dark.is_on("https://example.com/"));
        assert!(dark.is_on("https://other.org/"));
        assert!(!dark.shows_dark("https://example.com/", false));
        dark.toggle("https://example.com/b");
        assert_eq!(dark.excluded_hosts, vec!["example.com".to_owned()]);
        assert!(!dark.is_on("https://www.example.com/"));
        assert!(dark.is_on("https://other.org/"));
        dark.toggle("https://example.com/");
        assert!(dark.is_on("https://example.com/"));
        assert!(!dark.toggle("about:blank"));
    }

    #[test]
    fn a_site_lists_its_own_settings_in_kind_order() {
        let input = SiteSettingsInput {
            content_blocking: Some(false),
            microphone: Some(true),
            sidebar_preview: Some(true),
            engine: vec![
                (SiteSettingKind::Sound, SiteSettingValue::Block),
                (SiteSettingKind::Location, SiteSettingValue::Allow),
            ],
            developer_mode: Some(false),
            ..SiteSettingsInput::default()
        };
        assert_eq!(
            site_setting_rows(&input),
            vec![
                (SiteSettingKind::ContentBlocking, SiteSettingValue::Block),
                (SiteSettingKind::Microphone, SiteSettingValue::Allow),
                (SiteSettingKind::Location, SiteSettingValue::Allow),
                (SiteSettingKind::Sound, SiteSettingValue::Block),
                (SiteSettingKind::SidebarPreview, SiteSettingValue::On),
                (SiteSettingKind::DeveloperMode, SiteSettingValue::Off),
            ]
        );
        assert!(SiteSettingKind::ContentBlocking.is_active(SiteSettingValue::Block));
        assert!(!SiteSettingKind::Location.is_active(SiteSettingValue::Ask));
        assert_eq!(SiteSettingKind::Sound.choices(), &[SiteSettingValue::Allow, SiteSettingValue::Block]);
    }

    #[test]
    fn javascript_and_cookies_are_the_engine_s_and_list_before_developer_mode() {
        let input = SiteSettingsInput {
            camera: Some(false),
            engine: vec![
                (SiteSettingKind::Cookies, SiteSettingValue::Block),
                (SiteSettingKind::JavaScript, SiteSettingValue::Block),
            ],
            developer_mode: Some(true),
            ..SiteSettingsInput::default()
        };
        assert_eq!(
            site_setting_rows(&input),
            vec![
                (SiteSettingKind::Camera, SiteSettingValue::Block),
                (SiteSettingKind::JavaScript, SiteSettingValue::Block),
                (SiteSettingKind::Cookies, SiteSettingValue::Block),
                (SiteSettingKind::DeveloperMode, SiteSettingValue::On),
            ]
        );
        assert_eq!(SiteSettingKind::JavaScript.engine_kind(), Some("javascript"));
        assert_eq!(SiteSettingKind::Cookies.engine_kind(), Some("cookies"));
        assert_eq!(SiteSettingKind::Camera.engine_kind(), None);
        assert_eq!(SiteSettingKind::Cookies.choices(), &[SiteSettingValue::Allow, SiteSettingValue::Block]);
    }

    #[test]
    fn the_engine_value_shows_only_when_it_differs_from_the_default() {
        assert_eq!(engine_site_value(2, 3), Some(SiteSettingValue::Block));
        assert_eq!(engine_site_value(3, 3), None);
        assert_eq!(engine_site_value(4, 3), None);
        assert_eq!(engine_value_to_store(SiteSettingValue::Ask, 3), 0);
        assert_eq!(engine_value_to_store(SiteSettingValue::Allow, 3), 1);
    }

    #[test]
    fn local_sites_are_in_developer_mode_until_turned_off() {
        let mut hosts = CoreDeveloperModeHosts::default();
        assert_eq!(developer_mode_host("http://LocalHost:8080/a").as_deref(), Some("localhost"));
        assert_eq!(developer_mode_host("file:///tmp/a.html"), None);
        assert!(developer_mode_enabled(&hosts, "localhost"));
        assert!(!developer_mode_enabled(&hosts, "example.com"));
        set_developer_mode(&mut hosts, "localhost", false);
        set_developer_mode(&mut hosts, "example.com", true);
        assert!(!developer_mode_enabled(&hosts, "localhost"));
        assert!(developer_mode_enabled(&hosts, "example.com"));
        set_developer_mode(&mut hosts, "localhost", true);
        assert!(hosts.disabled_defaults.is_empty());
    }

    #[test]
    fn reader_settings_keep_only_what_reader_offers() {
        assert_eq!(
            ReaderSettings::valid(Some("blue".into()), Some("Georgia".into()), Some(80)),
            ReaderSettings { theme: "light".into(), font: "Georgia".into(), size: 32 }
        );
    }
}
