//! Which engine a site's pages open on, as the Mac app's `BrowserPageEnginePolicy` decides it through the core's
//! `page_engine`: the person's rule for the site (`browser.settings.siteEngines`, "webkit" or "chromium"), else
//! WebKit for streaming sites and sites whose protected video failed in Chromium while
//! `browser.settings.opensStreamingSitesInWebKit` is on. The FairPlay bridges, which keep their sites in Chromium
//! in the AppKit interface, are not in the shell, so their sites open in WebKit here whatever Settings choose.
//! "chromium" is the engine pages open on otherwise (the launch's Chromium, or Ladybird while it is active).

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

/// The settings as the Mac app keeps them.
fn settings() -> CorePageEngineSettings {
    CorePageEngineSettings {
        site_engines: openarc_native::settings::defaults_string_map(key::SITE_ENGINES)
            .into_iter()
            .filter_map(|(site, engine)| Some(CoreSiteEngine { site, engine: engine_of_key(&engine)? }))
            .collect(),
        protected_video_sites: openarc_native::defaults_strings(key::PROTECTED_VIDEO_SITES),
        moves_protected_video_to_webkit: prefs::flag(key::MOVES_PROTECTED_VIDEO_TO_WEBKIT, true),
        // The shell has no FairPlay bridge to play them with in Chromium.
        plays_protected_media_in_chromium: false,
    }
}

fn is_web(url: &str) -> bool {
    let lower = url.trim_start().to_ascii_lowercase();
    lower.starts_with("https://") || lower.starts_with("http://")
}

/// Whether a page at `url` opens on WebKit rather than on the engine pages open on otherwise: only web addresses
/// have a site to decide by.
pub fn opens_in_webkit(url: &str, include_rules: bool) -> bool {
    if !is_web(url) {
        return false;
    }
    let mut settings = settings();
    if !include_rules {
        settings.site_engines.clear();
    }
    CorePageEnginePolicy::new(settings).engine(url.to_owned()) == CorePageEngine::WebKit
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
