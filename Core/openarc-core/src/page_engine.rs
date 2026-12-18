//! Which engine a page opens in. Chromium has a Widevine CDM but no VMP signature, so license servers that check
//! the browser refuse it: streaming sites open in WebKit, which plays their video with FairPlay, and a page whose
//! protected video fails in Chromium moves there or offers to. The user's rules for sites and the FairPlay bridge
//! win over that. Sites are `scheme://host[:port]` of http and https pages, as `URLComponents` reads them.

use crate::import::foundation::lowercased;
use crate::sync::text::{canonical, has_prefix, has_suffix, same};
use crate::web::components::UrlComponents;

/// Registrable domains of streaming sites, matched with their subdomains over https. They open in WebKit right
/// away: in Chromium they would first load, ask for a license and fail.
const STREAMING_DOMAINS: &[&str] = &[
    "netflix.com",
    "disneyplus.com",
    "max.com",
    "hbomax.com",
    "primevideo.com",
    "hulu.com",
    "tv.apple.com",
    "music.apple.com",
    "peacocktv.com",
    "paramountplus.com",
    "crunchyroll.com",
    "hotstar.com",
    "jiohotstar.com",
    "v.qq.com",
];

/// Origins the FairPlay bridges play in Chromium: Spotify's audio and the video sites.
const FAIRPLAY_ORIGINS: &[&str] =
    &["https://open.spotify.com", "https://www.netflix.com", "https://www.disneyplus.com"];

/// Key systems Chromium may fail: Widevine and PlayReady, which license servers refuse without a VMP signature,
/// and FairPlay, which Chromium lacks.
const PROTECTED_KEY_SYSTEMS: &[&str] = &["com.widevine.alpha", "com.microsoft.playready", "com.apple.fps"];

/// Why the renderer's observer reports a page's protected video as failed in Chromium:
/// - `access`: `createMediaKeys` failed, or every `requestMediaKeySystemAccess` for a protected key system was
///   refused;
/// - `request`: `generateRequest` failed, so the CDM made no license request;
/// - `license`: `update` refused the license the page fetched;
/// - `license-timeout`: a license request got no usable key in time, as the license server refused it;
/// - `key-error`: a key's status became `internal-error`;
/// - `output-restricted`: every key's status is `output-restricted`;
/// - `media-keys`: `setMediaKeys` failed on a media element;
/// - `playback`: a media element with keys failed to decode.
const FAILURE_REASONS: &[&str] =
    &["access", "request", "license", "license-timeout", "key-error", "output-restricted", "media-keys", "playback"];

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CorePageEngine {
    Chromium,
    WebKit,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSiteEngine {
    pub site: String,
    pub engine: CorePageEngine,
}

/// The engine settings and what the app learned about sites.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CorePageEngineSettings {
    /// Engines the user chose for sites.
    pub site_engines: Vec<CoreSiteEngine>,
    /// Sites whose protected video failed in Chromium.
    pub protected_video_sites: Vec<String>,
    /// Pages whose protected video fails move to WebKit without asking, and streaming sites open there.
    pub moves_protected_video_to_webkit: bool,
    /// The FairPlay bridge plays protected media of its sites in Chromium.
    pub plays_protected_media_in_chromium: bool,
}

/// What a failed protected video does to its Chromium page.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreProtectedMediaAction {
    Ignore,
    /// A prompt offers WebKit.
    Offer,
    /// The page moves to WebKit, and its site is remembered.
    MoveToWebKit,
}

/// `scheme://host[:port]`, lowercased, for http and https pages; `None` otherwise.
#[uniffi::export(name = "core_page_engine_site")]
pub fn site(url_string: String) -> Option<String> {
    let components = UrlComponents::parse(&url_string)?;
    let scheme = lowercased(&components.scheme()?);
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = lowercased(&components.host()?);
    if host.is_empty() {
        return None;
    }
    let port = components.port().map(|port| format!(":{port}")).unwrap_or_default();
    Some(format!("{scheme}://{host}{port}"))
}

/// A page of a streaming site, over https.
#[uniffi::export(name = "core_page_engine_is_streaming_site")]
pub fn is_streaming_site(url_string: String) -> bool {
    let Some(components) = UrlComponents::parse(&url_string) else { return false };
    if components.scheme().map(|scheme| lowercased(&scheme)).as_deref() != Some("https") {
        return false;
    }
    let Some(host) = components.host().map(|host| lowercased(&host)) else { return false };
    STREAMING_DOMAINS.iter().any(|domain| same(&host, domain) || has_suffix(&host, &format!(".{domain}")))
}

fn is_fairplay_site(site: Option<&str>) -> bool {
    site.is_some_and(|site| FAIRPLAY_ORIGINS.iter().any(|origin| same(site, origin)))
}

/// A page of a site the FairPlay bridge serves.
#[uniffi::export(name = "core_page_engine_is_fairplay_site")]
pub fn is_fairplay_site_url(url_string: String) -> bool {
    is_fairplay_site(site(url_string).as_deref())
}

fn rule(site: Option<&str>, settings: &CorePageEngineSettings) -> Option<CorePageEngine> {
    let site = canonical(site?);
    settings.site_engines.iter().find(|rule| canonical(&rule.site) == site).map(|rule| rule.engine)
}

/// A key system Chromium may fail.
#[uniffi::export(name = "core_is_protected_key_system")]
pub fn is_protected_key_system(key_system: String) -> bool {
    PROTECTED_KEY_SYSTEMS.iter().any(|system| has_prefix(&key_system, system))
}

/// The engine settings, held between their changes.
#[derive(uniffi::Object)]
pub struct CorePageEnginePolicy {
    settings: CorePageEngineSettings,
}

#[uniffi::export]
impl CorePageEnginePolicy {
    #[uniffi::constructor]
    pub fn new(settings: CorePageEngineSettings) -> std::sync::Arc<Self> {
        std::sync::Arc::new(Self { settings })
    }

    /// The bridge plays this page's protected media in Chromium.
    pub fn bridges_fairplay(&self, url_string: String) -> bool {
        self.settings.plays_protected_media_in_chromium && is_fairplay_site(site(url_string).as_deref())
    }

    /// The engine the user chose for the page's site, if any.
    pub fn rule(&self, url_string: String) -> Option<CorePageEngine> {
        rule(site(url_string).as_deref(), &self.settings)
    }

    /// The engine a page opens in when the app loads it: typed, restored or opened.
    pub fn engine(&self, url_string: String) -> CorePageEngine {
        let site = site(url_string.clone());
        if let Some(rule) = rule(site.as_deref(), &self.settings) {
            return rule;
        }
        let fairplay = is_fairplay_site(site.as_deref());
        let protected = is_streaming_site(url_string)
            || fairplay
            || site
                .as_deref()
                .is_some_and(|site| self.settings.protected_video_sites.iter().any(|known| same(known, site)));
        let bridged = self.settings.plays_protected_media_in_chromium && fairplay;
        if protected && self.settings.moves_protected_video_to_webkit && !bridged {
            CorePageEngine::WebKit
        } else {
            CorePageEngine::Chromium
        }
    }

    /// The action for a page whose protected video failed in Chromium: none for an unknown reason or key system,
    /// a page the bridge serves, a site with the user's rule, or one the user asked not to be asked about again.
    pub fn protected_media_action(
        &self,
        url_string: String,
        key_system: String,
        reason: String,
        not_asked_again: Vec<String>,
    ) -> CoreProtectedMediaAction {
        let site = site(url_string);
        let Some(site_key) = site.as_deref() else { return CoreProtectedMediaAction::Ignore };
        let bridged = self.settings.plays_protected_media_in_chromium && is_fairplay_site(site.as_deref());
        if !FAILURE_REASONS.contains(&reason.as_str())
            || !is_protected_key_system(key_system)
            || bridged
            || rule(site.as_deref(), &self.settings).is_some()
            || not_asked_again.iter().any(|known| same(known, site_key))
        {
            return CoreProtectedMediaAction::Ignore;
        }
        if self.settings.moves_protected_video_to_webkit {
            CoreProtectedMediaAction::MoveToWebKit
        } else {
            CoreProtectedMediaAction::Offer
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn engine(raw: &str) -> CorePageEngine {
        if raw == "webkit" { CorePageEngine::WebKit } else { CorePageEngine::Chromium }
    }

    fn name(engine: CorePageEngine) -> &'static str {
        match engine {
            CorePageEngine::Chromium => "chromium",
            CorePageEngine::WebKit => "webkit",
        }
    }

    /// Pages of the sites the FairPlay bridges serve.
    const BRIDGED: [&str; 3] =
        ["https://www.netflix.com/watch/1", "https://www.disneyplus.com/", "https://open.spotify.com/a"];

    fn policy(plays: bool, moves: bool) -> std::sync::Arc<CorePageEnginePolicy> {
        CorePageEnginePolicy::new(CorePageEngineSettings {
            site_engines: Vec::new(),
            protected_video_sites: vec!["https://video.example.com".to_owned()],
            moves_protected_video_to_webkit: moves,
            plays_protected_media_in_chromium: plays,
        })
    }

    #[test]
    fn fairplay_first_keeps_webkit_for_what_the_bridges_do_not_play() {
        let fairplay_first = policy(true, true);
        for bridged in BRIDGED {
            assert_eq!(fairplay_first.engine(bridged.to_owned()), CorePageEngine::Chromium, "{bridged}");
            assert!(fairplay_first.bridges_fairplay(bridged.to_owned()), "{bridged}");
        }
        // Streaming sites without a bridge, and sites whose protected video failed before, still open in WebKit.
        for fallback in ["https://www.primevideo.com/", "https://help.netflix.com/", "https://video.example.com/1"] {
            assert_eq!(fairplay_first.engine(fallback.to_owned()), CorePageEngine::WebKit, "{fallback}");
        }
        let failed = |policy: &CorePageEnginePolicy, url: &str| {
            policy.protected_media_action(url.to_owned(), "com.widevine.alpha".to_owned(), "license".to_owned(), vec![])
        };
        assert_eq!(failed(&fairplay_first, "https://other.example.com/"), CoreProtectedMediaAction::MoveToWebKit);
        assert_eq!(failed(&fairplay_first, "https://www.netflix.com/watch/1"), CoreProtectedMediaAction::Ignore);
        // With the move to WebKit off, a failure offers it.
        assert_eq!(failed(&policy(true, false), "https://other.example.com/"), CoreProtectedMediaAction::Offer);
    }

    #[test]
    fn choosing_webkit_opens_the_bridges_sites_there() {
        let webkit = policy(false, true);
        for url in BRIDGED {
            assert_eq!(webkit.engine(url.to_owned()), CorePageEngine::WebKit, "{url}");
            assert!(!webkit.bridges_fairplay(url.to_owned()), "{url}");
        }
    }

    /// `BrowserPageEnginePolicy`'s answers (`tests/fixtures/page-engine-cases.json.gz`);
    /// `OPENARC_PAGE_ENGINE_FIXTURE` names a larger file.
    #[test]
    fn answers_match_the_swift_policy() {
        let path = std::env::var("OPENARC_PAGE_ENGINE_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/page-engine-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let strings = |value: &Value| -> Vec<String> {
            value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
        };
        let mut failures = Vec::new();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let settings = CorePageEngineSettings {
                site_engines: case["engines"]
                    .as_array()
                    .unwrap()
                    .iter()
                    .map(|pair| CoreSiteEngine {
                        site: pair[0].as_str().unwrap().to_owned(),
                        engine: engine(pair[1].as_str().unwrap()),
                    })
                    .collect(),
                protected_video_sites: strings(&case["protected"]),
                moves_protected_video_to_webkit: case["moves"].as_bool().unwrap(),
                plays_protected_media_in_chromium: case["plays"].as_bool().unwrap(),
            };
            let policy = CorePageEnginePolicy::new(settings);
            let url = case["url"].as_str().unwrap().to_owned();
            let key_system = case["keySystem"].as_str().unwrap().to_owned();
            let got = json!({
                "site": site(url.clone()),
                "streaming": is_streaming_site(url.clone()),
                "fairplay": is_fairplay_site_url(url.clone()),
                "rule": policy.rule(url.clone()).map(name),
                "engine": name(policy.engine(url.clone())),
                "action": match policy.protected_media_action(url, key_system.clone(), case["reason"].as_str().unwrap().to_owned(), strings(&case["notAsked"])) {
                    CoreProtectedMediaAction::Ignore => "ignore",
                    CoreProtectedMediaAction::Offer => "offer",
                    CoreProtectedMediaAction::MoveToWebKit => "move",
                },
                "protectedKey": is_protected_key_system(key_system),
            });
            if got != *want {
                failures.push(format!("{case}:\n  got  {got}\n  want {want}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(5)].join("\n")
        );
    }
}
