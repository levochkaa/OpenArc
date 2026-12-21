//! What the built-in blocker blocks and where it stays out, and the blocker both page engines ask. Chromium
//! asks from its network thread, so the blocker is safe from any thread; it never holds its lock while a
//! list matches.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use unicode_segmentation::UnicodeSegmentation;

use crate::fasthash::FastMap;
use crate::import::foundation::lowercased;
use crate::sync::json::{Format, Json};
use crate::sync::text::{has_prefix, order, same};
use crate::web::components::UrlComponents;

use super::CoreFilterEngine;
use super::engine::{Request, is_or_is_subdomain, url_host};

/// The filter lists behind the built-in blocker, one per setting, in settings order.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreFilterListKind {
    Ads,
    Trackers,
    CookieBanners,
}

impl CoreFilterListKind {
    pub const ALL: [Self; 3] = [Self::Ads, Self::Trackers, Self::CookieBanners];

    /// The name settings files keep it under.
    pub fn raw_value(self) -> &'static str {
        match self {
            Self::Ads => "ads",
            Self::Trackers => "trackers",
            Self::CookieBanners => "cookieBanners",
        }
    }
}

/// The sites where one list stays out, under the list's name.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreAllowedSites {
    pub kind: String,
    pub sites: Vec<String>,
}

/// What the built-in blocker blocks, and the sites where it stays out. Each site is a host without `www.`
/// and covers its subdomains.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreContentBlockingSettings {
    pub blocks_ads: bool,
    pub blocks_trackers: bool,
    pub blocks_cookie_banners: bool,
    /// Sites where no list blocks.
    pub allowed_sites: Vec<String>,
    pub allowed_sites_by_kind: Vec<CoreAllowedSites>,
}

impl Default for CoreContentBlockingSettings {
    fn default() -> Self {
        Self {
            blocks_ads: true,
            blocks_trackers: true,
            blocks_cookie_banners: true,
            allowed_sites: Vec::new(),
            allowed_sites_by_kind: Vec::new(),
        }
    }
}

fn sort(sites: &mut [String]) {
    sites.sort_by(|left, right| order(left, right));
}

impl CoreContentBlockingSettings {
    fn blocks(&self, kind: CoreFilterListKind) -> bool {
        match kind {
            CoreFilterListKind::Ads => self.blocks_ads,
            CoreFilterListKind::Trackers => self.blocks_trackers,
            CoreFilterListKind::CookieBanners => self.blocks_cookie_banners,
        }
    }

    fn sites(&self, kind: CoreFilterListKind) -> Option<&Vec<String>> {
        self.allowed_sites_by_kind.iter().find(|entry| same(&entry.kind, kind.raw_value())).map(|entry| &entry.sites)
    }

    /// Sets a list's sites; none removes its entry.
    fn set_sites(&mut self, kind: &str, sites: Vec<String>) {
        self.allowed_sites_by_kind.retain(|entry| !same(&entry.kind, kind));
        if !sites.is_empty() {
            self.allowed_sites_by_kind.push(CoreAllowedSites { kind: kind.to_owned(), sites });
        }
    }

    fn enabled_kinds(&self) -> Vec<CoreFilterListKind> {
        CoreFilterListKind::ALL.into_iter().filter(|kind| self.blocks(*kind)).collect()
    }

    /// The lists that apply to a page: the ones turned on, less those its site allows.
    pub fn kinds_for(&self, url: &str) -> Vec<CoreFilterListKind> {
        if self.is_allowed(url) {
            return Vec::new();
        }
        self.enabled_kinds().into_iter().filter(|kind| !self.is_kind_allowed(*kind, url)).collect()
    }

    /// Whether one list stays out of the page's site by itself.
    pub fn is_kind_allowed(&self, kind: CoreFilterListKind, url: &str) -> bool {
        let Some(sites) = self.sites(kind).filter(|sites| !sites.is_empty()) else {
            return false;
        };
        let Some(host) = url_host(url).map(|host| lowercased(&host)) else {
            return false;
        };
        sites.iter().any(|site| is_or_is_subdomain(&host, site))
    }

    /// The allowed site that covers the host, if any.
    pub fn allowed_site(&self, host: &str) -> Option<String> {
        let host = lowercased(host);
        self.allowed_sites.iter().find(|site| is_or_is_subdomain(&host, site)).cloned()
    }

    pub fn is_allowed(&self, url: &str) -> bool {
        if self.allowed_sites.is_empty() {
            return false;
        }
        url_host(url).is_some_and(|host| self.allowed_site(&host).is_some())
    }

    /// Lets one list block on the page's site again, or keeps it out there.
    pub fn set_kind_allowed(&mut self, allowed: bool, kind: CoreFilterListKind, url: &str) {
        let Some(site) = site_key(url) else {
            return;
        };
        let mut sites = self.sites(kind).cloned().unwrap_or_default();
        if allowed {
            if sites.iter().any(|other| is_or_is_subdomain(&site, other)) {
                return;
            }
            sites.push(site);
            sort(&mut sites);
        } else {
            sites.retain(|other| !is_or_is_subdomain(&site, other));
            // An allowance for every list turns into allowances for the others.
            if self.allowed_site(&site).is_some() {
                self.set_allowed(false, url);
                for other in CoreFilterListKind::ALL.into_iter().filter(|other| *other != kind) {
                    self.set_kind_allowed(true, other, url);
                }
            }
        }
        self.set_sites(kind.raw_value(), sites);
    }

    /// Allows ads on the page's site, or blocks them again there, also when an allowance for a parent domain
    /// covered it.
    pub fn set_allowed(&mut self, allowed: bool, url: &str) {
        let Some(site) = site_key(url) else {
            return;
        };
        if allowed {
            if self.allowed_site(&site).is_some() {
                return;
            }
            self.allowed_sites.push(site);
            sort(&mut self.allowed_sites);
        } else {
            self.allowed_sites.retain(|other| !is_or_is_subdomain(&site, other));
            let entries = std::mem::take(&mut self.allowed_sites_by_kind);
            for entry in entries {
                let left: Vec<String> =
                    entry.sites.into_iter().filter(|other| !is_or_is_subdomain(&site, other)).collect();
                if !left.is_empty() {
                    self.allowed_sites_by_kind.push(CoreAllowedSites { kind: entry.kind, sites: left });
                }
            }
        }
    }

    /// The sites where no list turned on blocks: those allowed for every list, and those whose allowances for single
    /// lists cover every list turned on. An engine that blocks with all its lists at once (Ladybird) stays out of
    /// them; each covers its subdomains.
    pub fn sites_without_blocking(&self) -> Vec<String> {
        let enabled = self.enabled_kinds();
        let mut sites = self.allowed_sites.clone();
        for site in self.allowed_sites_by_kind.iter().flat_map(|entry| entry.sites.iter()) {
            let url = format!("https://{site}/");
            if !sites.iter().any(|known| same(known, site))
                && enabled.iter().all(|kind| self.is_kind_allowed(*kind, &url))
            {
                sites.push(site.clone());
            }
        }
        sort(&mut sites);
        sites
    }

    pub fn remove_allowed_site(&mut self, site: &str) {
        self.allowed_sites.retain(|other| !same(other, site));
        let entries = std::mem::take(&mut self.allowed_sites_by_kind);
        for entry in entries {
            let left: Vec<String> = entry.sites.into_iter().filter(|other| !same(other, site)).collect();
            if !left.is_empty() {
                self.allowed_sites_by_kind.push(CoreAllowedSites { kind: entry.kind, sites: left });
            }
        }
    }

    /// Equal as Swift compares settings: the per-list sites by list name, in any order.
    fn same_as(&self, other: &Self) -> bool {
        let strings = |left: &[String], right: &[String]| {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| same(left, right))
        };
        self.blocks_ads == other.blocks_ads
            && self.blocks_trackers == other.blocks_trackers
            && self.blocks_cookie_banners == other.blocks_cookie_banners
            && strings(&self.allowed_sites, &other.allowed_sites)
            && self.allowed_sites_by_kind.len() == other.allowed_sites_by_kind.len()
            && self.allowed_sites_by_kind.iter().all(|entry| {
                other
                    .allowed_sites_by_kind
                    .iter()
                    .any(|candidate| same(&candidate.kind, &entry.kind) && strings(&candidate.sites, &entry.sites))
            })
    }
}

/// The site a page's allowance is kept under: its host without `www.`. `None` for pages that are not on the
/// web.
pub fn site_key(url: &str) -> Option<String> {
    let components = UrlComponents::parse(url)?;
    let scheme = lowercased(&components.scheme()?);
    if scheme != "http" && scheme != "https" {
        return None;
    }
    let host = lowercased(&components.host()?);
    if host.is_empty() {
        return None;
    }
    if has_prefix(&host, "www.") && host.graphemes(true).count() > 4 {
        return Some(host.graphemes(true).skip(4).collect());
    }
    Some(host)
}

/// Adds the CSS as an adopted style sheet, which the page's own markup and content security policy leave
/// alone.
pub fn style_sheet_script(css: &str) -> String {
    let literal = Json::String(css.to_owned())
        .write(Format { sorted_keys: false, escapes_slashes: true })
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| "\"\"".to_owned())
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    format!(
        "(function(){{var css={literal};try{{var sheet=new CSSStyleSheet();sheet.replaceSync(css);\
document.adoptedStyleSheets=document.adoptedStyleSheets.concat([sheet]);}}catch(e){{\
var add=function(){{var style=document.createElement('style');style.textContent=css;\
(document.head||document.documentElement).appendChild(style);}};\
if(document.documentElement)add();else document.addEventListener('readystatechange',add,{{once:true}});}}}})();"
    )
}

/// The kind of request a Chromium resource type (`cef_resource_type_t`) is to the filters.
pub fn resource_type(engine_type: i32) -> Option<u16> {
    use super::filters::types;
    Some(match engine_type {
        1 | 20 => types::SUBDOCUMENT,
        2 => types::STYLESHEET,
        3 | 9 | 10 | 15 => types::SCRIPT,
        4 | 12 => types::IMAGE,
        5 => types::FONT,
        7 | 17 => types::OBJECT,
        8 => types::MEDIA,
        13 => types::XML_HTTP_REQUEST,
        14 | 16 => types::PING,
        6 | 11 => types::OTHER,
        _ => return None,
    })
}

#[derive(Default)]
struct State {
    settings: CoreContentBlockingSettings,
    engines: FastMap<CoreFilterListKind, Arc<CoreFilterEngine>>,
    /// Recent hiding scripts by frame; an empty one hides nothing.
    hiding_scripts: FastMap<String, String>,
    /// Counts the times the scripts were dropped, so a key names the settings and lists it was made for.
    generation: u64,
    /// Hosts where all open profiles opted out of the Ads list (`profiles::exempt_hosts`).
    exempt_hosts: Vec<String>,
    ads_off_profiles: Vec<String>,
}

impl State {
    fn kinds_for(&self, document_url: &str, profile: Option<&str>) -> Vec<CoreFilterListKind> {
        let mut kinds = self.settings.kinds_for(document_url);
        if profile.is_some_and(|name| self.ads_off_profiles.iter().any(|p| p == name))
            || !self.exempt_hosts.is_empty()
                && url_host(document_url).is_some_and(|host| self.exempt_hosts.contains(&lowercased(&host)))
        {
            kinds.retain(|kind| *kind != CoreFilterListKind::Ads);
        }
        kinds
    }

    fn drop_scripts(&mut self) {
        self.hiding_scripts.clear();
        self.generation += 1;
    }
}

/// The blocker both page engines ask: the settings and a ready engine per filter list.
#[derive(Default, uniffi::Object)]
pub struct CoreContentBlocker {
    state: Mutex<State>,
}

impl CoreContentBlocker {
    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The engines of the lists that apply to the page.
    fn engines(&self, document_url: &str, profile: Option<&str>) -> Vec<Arc<CoreFilterEngine>> {
        let state = self.state();
        state
            .kinds_for(document_url, profile)
            .into_iter()
            .filter_map(|kind| state.engines.get(&kind).cloned())
            .collect()
    }
}

#[uniffi::export]
impl CoreContentBlocker {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    pub fn settings(&self) -> CoreContentBlockingSettings {
        self.state().settings.clone()
    }

    pub fn update(&self, settings: CoreContentBlockingSettings) {
        let mut state = self.state();
        if state.settings.same_as(&settings) {
            return;
        }
        state.settings = settings;
        state.drop_scripts();
    }

    pub fn install(&self, kind: CoreFilterListKind, engine: Option<Arc<CoreFilterEngine>>) {
        let mut state = self.state();
        match engine {
            Some(engine) => state.engines.insert(kind, engine),
            None => state.engines.remove(&kind),
        };
        state.drop_scripts();
    }

    /// Hosts where the Ads list is off. Other filter lists keep their own settings.
    pub fn set_exempt_hosts(&self, hosts: Vec<String>) {
        let mut state = self.state();
        if state.exempt_hosts != hosts {
            state.exempt_hosts = hosts;
            state.drop_scripts();
        }
    }

    pub fn has_engine(&self, kind: CoreFilterListKind) -> bool {
        self.state().engines.contains_key(&kind)
    }

    /// Whether a page's request should not load. `document_url` is the tab's page, whose site may be
    /// allowed; requests of pages that are not on the web, such as the browser's own, always load.
    pub fn should_block(&self, url: String, source_url: Option<String>, document_url: String, kind: u16) -> bool {
        self.should_block_in_profile(url, source_url, document_url, kind, None)
    }

    /// CSS that hides the lists' elements in a frame. A frame inside a page gets only the rules written for
    /// its site.
    pub fn hiding_style_sheet(&self, frame_url: String, document_url: String, is_main_frame: bool) -> String {
        self.hiding_style_sheet_in_profile(frame_url, document_url, is_main_frame, None)
    }

    /// The key a frame's hiding script is kept under: the frame's kind and host, the lists that apply, and
    /// the settings and lists it was made with. `None` when the frame gets no script. A caller may keep
    /// scripts by this key instead of asking for them again.
    pub fn hiding_script_key(&self, frame_url: String, document_url: String, is_main_frame: bool) -> Option<String> {
        self.hiding_script_key_in_profile(frame_url, document_url, is_main_frame, None)
    }

    /// A script that adds the hiding CSS to a new document, or `None` when it hides nothing.
    pub fn hiding_script(&self, frame_url: String, document_url: String, is_main_frame: bool) -> Option<String> {
        self.hiding_script_in_profile(frame_url, document_url, is_main_frame, None)
    }
}

// The desktop engines supply the profile folder. Private and unattributed requests
// never inherit an extension's exception, even if the same URL is open elsewhere.
impl CoreContentBlocker {
    pub fn set_ads_off_profiles(&self, profiles: Vec<String>) {
        self.state().ads_off_profiles = profiles;
    }

    pub fn kinds_in_profile(&self, url: &str, profile: Option<&str>) -> Vec<CoreFilterListKind> {
        self.state().kinds_for(url, profile)
    }

    pub fn should_block_in_profile(
        &self,
        url: String,
        source_url: Option<String>,
        document_url: String,
        kind: u16,
        profile: Option<&str>,
    ) -> bool {
        let engines = self.engines(&document_url, profile);
        if engines.is_empty() || url_host(&document_url).is_none() {
            return false;
        }
        let Some(request) = Request::from_source(&url, source_url.as_deref(), kind) else {
            return false;
        };
        engines.iter().any(|engine| engine.engine.blocks(&request, Some(&document_url)))
    }

    pub fn hiding_style_sheet_in_profile(
        &self,
        frame_url: String,
        document_url: String,
        is_main_frame: bool,
        profile: Option<&str>,
    ) -> String {
        self.engines(&document_url, profile)
            .iter()
            .map(|engine| engine.engine.hiding_style_sheet(&frame_url, is_main_frame))
            .collect()
    }

    pub fn hiding_script_key_in_profile(
        &self,
        frame_url: String,
        document_url: String,
        is_main_frame: bool,
        profile: Option<&str>,
    ) -> Option<String> {
        let state = self.state();
        let kinds = state.kinds_for(&document_url, profile);
        let host = url_host(&frame_url)?;
        if kinds.is_empty() {
            return None;
        }
        // The lists name sites, so pages of one host share their CSS.
        let names: Vec<&str> = kinds.iter().map(|kind| kind.raw_value()).collect();
        Some(format!(
            "{} {} {host} {}",
            state.generation,
            if is_main_frame { "main" } else { "frame" },
            names.join(",")
        ))
    }

    pub fn hiding_script_in_profile(
        &self,
        frame_url: String,
        document_url: String,
        is_main_frame: bool,
        profile: Option<&str>,
    ) -> Option<String> {
        let key = self.hiding_script_key_in_profile(frame_url.clone(), document_url.clone(), is_main_frame, profile)?;
        if let Some(cached) = self.state().hiding_scripts.get(&key) {
            return (!cached.is_empty()).then(|| cached.clone());
        }
        let css = self.hiding_style_sheet_in_profile(frame_url, document_url, is_main_frame, profile);
        let script = if css.is_empty() { String::new() } else { style_sheet_script(&css) };
        let mut state = self.state();
        if state.hiding_scripts.len() > 64 {
            state.hiding_scripts.clear();
        }
        state.hiding_scripts.insert(key, script.clone());
        (!script.is_empty()).then_some(script)
    }
}

#[cfg(test)]
mod sites_without_blocking_tests {
    use super::*;

    #[test]
    fn a_site_is_left_alone_when_its_allowances_cover_every_list_turned_on() {
        let mut settings = CoreContentBlockingSettings::default();
        settings.set_allowed(true, "https://www.news.example/");
        settings.set_kind_allowed(true, CoreFilterListKind::Ads, "https://shop.example/");
        settings.set_kind_allowed(true, CoreFilterListKind::Ads, "https://video.example/");
        settings.set_kind_allowed(true, CoreFilterListKind::Trackers, "https://video.example/");
        // Every list is on: only the site allowed everything, and the one allowed for every list by itself.
        assert_eq!(settings.sites_without_blocking(), vec!["news.example".to_owned()]);
        settings.set_kind_allowed(true, CoreFilterListKind::CookieBanners, "https://video.example/");
        assert_eq!(settings.sites_without_blocking(), vec!["news.example".to_owned(), "video.example".to_owned()]);
        // With only ads blocked, a site allowed ads blocks nothing either.
        settings.blocks_trackers = false;
        settings.blocks_cookie_banners = false;
        assert_eq!(
            settings.sites_without_blocking(),
            vec!["news.example".to_owned(), "shop.example".to_owned(), "video.example".to_owned()]
        );
    }
}
