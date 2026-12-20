//! The site's explicit engine rule wins over automatic protected-media routing.
//! Only macOS Chromium can host the AVFoundation players.

use openarc_core::page_engine::{
    CorePageEngine, CorePageEnginePolicy, CorePageEngineSettings, CoreSiteEngine, site as site_of,
};

use crate::ui::settings::prefs::{self, key};

fn engine_key(engine: CorePageEngine) -> &'static str {
    match engine {
        CorePageEngine::WebKit => "webkit",
        CorePageEngine::Chromium => "chromium",
    }
}

fn engine_of_key(key: &str) -> Option<CorePageEngine> {
    match key {
        "webkit" => Some(CorePageEngine::WebKit),
        "chromium" => Some(CorePageEngine::Chromium),
        _ => None,
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum ProtectedVideo {
    Automatic,
    Chromium,
    WebKit,
}

impl ProtectedVideo {
    fn from_flags(plays: bool, moves: bool) -> Self {
        // An old profile with both switches off opted out of automatic moves.
        match (plays, moves) {
            (_, false) => Self::Chromium,
            (true, true) => Self::Automatic,
            (false, true) => Self::WebKit,
        }
    }

    pub(crate) fn current() -> Self {
        Self::from_flags(
            cfg!(target_os = "macos") && prefs::flag(key::PLAYS_PROTECTED_MEDIA_IN_CHROMIUM, true),
            prefs::flag(key::MOVES_PROTECTED_VIDEO_TO_WEBKIT, true),
        )
    }

    pub(crate) fn fairplay(self) -> bool {
        cfg!(target_os = "macos") && self != Self::WebKit
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn select(self) {
        prefs::set_flag(key::PLAYS_PROTECTED_MEDIA_IN_CHROMIUM, self.fairplay());
        prefs::set_flag(key::MOVES_PROTECTED_VIDEO_TO_WEBKIT, self != Self::Chromium);
        openarc_chrome::set_fairplay(self.fairplay());
    }
}

#[cfg(target_os = "macos")]
thread_local! {
    static PRIVATE_FAILURES: std::cell::RefCell<Vec<String>> = const { std::cell::RefCell::new(Vec::new()) };
}

#[cfg(target_os = "macos")]
pub(crate) fn forget_private_failures() {
    PRIVATE_FAILURES.with_borrow_mut(Vec::clear);
}

/// The settings as the Mac app keeps them.
fn settings(private: bool) -> CorePageEngineSettings {
    let mode = ProtectedVideo::current();
    let protected_video_sites = if private {
        #[cfg(target_os = "macos")]
        {
            PRIVATE_FAILURES.with_borrow(Clone::clone)
        }
        #[cfg(not(target_os = "macos"))]
        {
            Vec::new()
        }
    } else {
        openarc_native::defaults_strings(key::PROTECTED_VIDEO_SITES)
    };
    CorePageEngineSettings {
        site_engines: openarc_native::settings::defaults_string_map(key::SITE_ENGINES)
            .into_iter()
            .filter_map(|(site, engine)| Some(CoreSiteEngine { site, engine: engine_of_key(&engine)? }))
            .collect(),
        protected_video_sites,
        moves_protected_video_to_webkit: mode != ProtectedVideo::Chromium,
        plays_protected_media_in_chromium: mode.fairplay(),
    }
}

fn is_web(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// Whether a page at `url` opens on WebKit rather than on the engine pages open on otherwise: only web addresses
/// have a site to decide by.
pub fn opens_in_webkit(url: &str, include_rules: bool, private: bool, chrome: bool) -> bool {
    if !is_web(url) {
        return false;
    }
    let mut settings = settings(private && cfg!(target_os = "macos"));
    settings.plays_protected_media_in_chromium &= chrome;
    if !include_rules {
        settings.site_engines.clear();
    }
    routed_engine(settings, url) == CorePageEngine::WebKit
}

fn routed_engine(mut settings: CorePageEngineSettings, url: &str) -> CorePageEngine {
    // A failed native player also needs WebKit on the next visit.
    if settings.plays_protected_media_in_chromium
        && !settings.protected_video_sites.is_empty()
        && let Some(site) = site_of(url.to_owned())
        && settings.protected_video_sites.iter().any(|known| known.eq_ignore_ascii_case(&site))
    {
        settings.plays_protected_media_in_chromium = false;
    }
    CorePageEnginePolicy::new(settings).engine(url.to_owned())
}

#[cfg(target_os = "macos")]
fn fallback_site(
    mut settings: CorePageEngineSettings,
    url: &str,
    system: String,
    reason: String,
    native: bool,
) -> Option<String> {
    use openarc_core::page_engine::CoreProtectedMediaAction;
    // Probing Widevine on a bridged page is harmless. Only player errors override the bridge.
    if native {
        settings.plays_protected_media_in_chromium = false;
    }
    let action = CorePageEnginePolicy::new(settings).protected_media_action(url.to_owned(), system, reason, vec![]);
    (action == CoreProtectedMediaAction::MoveToWebKit).then(|| site_of(url.to_owned())).flatten()
}

#[cfg(target_os = "macos")]
pub(crate) fn remember_failure(
    url: &str,
    system: String,
    reason: String,
    native: bool,
    private: bool,
) -> Option<String> {
    let settings = settings(private);
    let mut sites = settings.protected_video_sites.clone();
    let site = fallback_site(settings, url, system, reason, native)?;
    if !sites.contains(&site) {
        sites.push(site.clone());
        if private {
            PRIVATE_FAILURES.set(sites);
        } else {
            openarc_native::set_defaults_strings(key::PROTECTED_VIDEO_SITES, &sites);
        }
    }
    Some(site)
}

/// Keeps `engine` for the site of `url` (View ▸ Open Page in WebKit, or in Chromium), as
/// `BrowserPageEnginePolicy.setEngine` does.
pub fn set_rule(url: &str, engine: CorePageEngine) {
    let Some(site) = site_of(url.to_owned()) else { return };
    let mut rules: Vec<(String, String)> = openarc_native::settings::defaults_string_map(key::SITE_ENGINES)
        .into_iter()
        .filter(|(known, _)| !known.eq_ignore_ascii_case(&site))
        .collect();
    rules.push((site, engine_key(engine).to_owned()));
    openarc_native::settings::set_defaults_string_map(key::SITE_ENGINES, &rules);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_switches_select_one_mode() {
        use ProtectedVideo::*;
        assert_eq!(ProtectedVideo::from_flags(true, true), Automatic);
        assert_eq!(ProtectedVideo::from_flags(true, false), Chromium);
        assert_eq!(ProtectedVideo::from_flags(false, true), WebKit);
        assert_eq!(ProtectedVideo::from_flags(false, false), Chromium);
    }

    #[cfg(target_os = "macos")]
    #[test]
    fn native_errors_move_a_bridged_site_only_in_automatic_mode() {
        use CorePageEngine::*;
        let url = "https://www.netflix.com/watch/1";
        let mut settings = CorePageEngineSettings {
            site_engines: vec![],
            protected_video_sites: vec![],
            moves_protected_video_to_webkit: true,
            plays_protected_media_in_chromium: true,
        };
        let fail = |s: &CorePageEngineSettings, native| {
            fallback_site(s.clone(), url, "com.apple.fps".into(), "playback".into(), native)
        };
        assert_eq!(routed_engine(settings.clone(), url), Chromium);
        assert_eq!(routed_engine(settings.clone(), "https://www.primevideo.com/"), WebKit);
        assert_eq!(fail(&settings, false), None);
        let site = fail(&settings, true).unwrap();
        assert_eq!(site, "https://www.netflix.com");
        settings.protected_video_sites.push(site.clone());
        assert_eq!(routed_engine(settings.clone(), url), WebKit);
        assert_eq!(routed_engine(settings.clone(), "https://open.spotify.com/"), Chromium);
        settings.moves_protected_video_to_webkit = false;
        assert_eq!(fail(&settings, true), None);
        assert_eq!(routed_engine(settings.clone(), url), Chromium);
        settings.moves_protected_video_to_webkit = true;
        settings.plays_protected_media_in_chromium = false;
        assert_eq!(routed_engine(settings.clone(), "https://open.spotify.com/"), WebKit);
        settings.site_engines.push(CoreSiteEngine { site, engine: Chromium });
        assert_eq!(routed_engine(settings.clone(), url), Chromium);
        assert_eq!(fail(&settings, true), None);
        assert_eq!(fallback_site(settings, "https://example.org", "unknown".into(), "access".into(), false), None);
    }

    #[test]
    fn rules_read_as_the_mac_app_writes_them() {
        assert_eq!(engine_of_key("webkit"), Some(CorePageEngine::WebKit));
        assert_eq!(engine_of_key("chromium"), Some(CorePageEngine::Chromium));
        assert_eq!(engine_of_key("ladybird"), None);
        assert_eq!(engine_key(CorePageEngine::WebKit), "webkit");
        let policy = CorePageEnginePolicy::new(CorePageEngineSettings {
            site_engines: vec![
                CoreSiteEngine { site: "https://example.com".into(), engine: CorePageEngine::WebKit },
                CoreSiteEngine { site: "https://www.netflix.com".into(), engine: CorePageEngine::Chromium },
            ],
            protected_video_sites: Vec::new(),
            moves_protected_video_to_webkit: true,
            plays_protected_media_in_chromium: false,
        });
        assert_eq!(policy.engine("https://example.com/a".into()), CorePageEngine::WebKit);
        // The person's rule wins over the streaming site.
        assert_eq!(policy.engine("https://www.netflix.com/browse".into()), CorePageEngine::Chromium);
        assert_eq!(policy.engine("https://www.disneyplus.com/".into()), CorePageEngine::WebKit);
        assert_eq!(policy.engine("https://other.example/".into()), CorePageEngine::Chromium);
        assert!(!is_web("openarc://history/"));
    }
}
