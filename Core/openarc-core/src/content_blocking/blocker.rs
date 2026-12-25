//! What the built-in blocker blocks and where it stays out, and the blocker both page engines ask. Chromium
//! asks from its network thread, so the blocker is safe from any thread; it never holds its lock while a
//! list matches.

use std::sync::{Arc, Mutex, MutexGuard, OnceLock, PoisonError, Weak};

use unicode_segmentation::UnicodeSegmentation;

use crate::fasthash::FastMap;
use crate::import::foundation::lowercased;
use crate::sync::json::{Format, Json};
use crate::sync::text::{has_prefix, order, same};
use crate::web::components::UrlComponents;

use super::CoreFilterEngine;
use super::engine::{Request, is_or_is_subdomain, url_host};
use super::extra::{ANNOYANCES_FIXES, ExtraFilterList, FilterList};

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

/// The name the sites that may open windows by themselves are kept under, beside the lists'.
const POPUPS: &str = "popups";

impl CoreContentBlockingSettings {
    fn blocks(&self, kind: CoreFilterListKind) -> bool {
        match kind {
            CoreFilterListKind::Ads => self.blocks_ads,
            CoreFilterListKind::Trackers => self.blocks_trackers,
            CoreFilterListKind::CookieBanners => self.blocks_cookie_banners,
        }
    }

    fn sites(&self, name: &str) -> Option<&Vec<String>> {
        self.allowed_sites_by_kind.iter().find(|entry| same(&entry.kind, name)).map(|entry| &entry.sites)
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
        self.is_name_allowed(kind.raw_value(), url)
    }

    /// The same for the name exceptions are kept under.
    fn is_name_allowed(&self, name: &str, url: &str) -> bool {
        let Some(sites) = self.sites(name).filter(|sites| !sites.is_empty()) else {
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
        self.set_name_allowed(allowed, kind.raw_value(), url);
    }

    /// Whether the annoyances list, while it is on, blocks on the page's site.
    pub fn blocks_annoyances(&self, url: &str) -> bool {
        !self.is_allowed(url) && !self.is_name_allowed(ExtraFilterList::Annoyances.name(), url)
    }

    pub fn set_annoyances_allowed(&mut self, allowed: bool, url: &str) {
        self.set_name_allowed(allowed, ExtraFilterList::Annoyances.name(), url);
    }

    /// Whether the page's site may not open windows without a tap, while that is blocked. No list does this, so an
    /// allowance for every list leaves it alone.
    pub fn blocks_popups(&self, url: &str) -> bool {
        !self.is_name_allowed(POPUPS, url)
    }

    pub fn set_popups_allowed(&mut self, allowed: bool, url: &str) {
        let Some(site) = site_key(url) else {
            return;
        };
        let mut sites = self.sites(POPUPS).cloned().unwrap_or_default();
        if !allowed {
            sites.retain(|other| !is_or_is_subdomain(&site, other));
        } else if !sites.iter().any(|other| is_or_is_subdomain(&site, other)) {
            sites.push(site);
            sort(&mut sites);
        }
        self.set_sites(POPUPS, sites);
    }

    fn set_name_allowed(&mut self, allowed: bool, name: &str, url: &str) {
        let Some(site) = site_key(url) else {
            return;
        };
        let mut sites = self.sites(name).cloned().unwrap_or_default();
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
                let kinds = CoreFilterListKind::ALL.map(CoreFilterListKind::raw_value).into_iter();
                for other in kinds.chain([ExtraFilterList::Annoyances.name()]).filter(|other| *other != name) {
                    self.set_name_allowed(true, other, url);
                }
            }
        }
        self.set_sites(name, sites);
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
                let is_kept = same(&entry.kind, POPUPS);
                let left: Vec<String> =
                    entry.sites.into_iter().filter(|other| is_kept || !is_or_is_subdomain(&site, other)).collect();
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

/// The CSS as it stands between a script's double quotes. Each character is escaped by itself, so the escaped
/// parts of a sheet join into the escaped sheet.
pub(super) fn escaped_css(css: &str) -> Arc<String> {
    let literal = Json::String(css.to_owned())
        .write(Format { sorted_keys: false, escapes_slashes: true })
        .ok()
        .and_then(|bytes| String::from_utf8(bytes).ok())
        .unwrap_or_else(|| "\"\"".to_owned())
        .replace('\u{2028}', "\\u2028")
        .replace('\u{2029}', "\\u2029");
    Arc::new(literal[1..literal.len() - 1].to_owned())
}

/// Adds the CSS as an adopted style sheet, which the page's own markup and content security policy leave
/// alone.
pub fn style_sheet_script(css: &str) -> String {
    script_of(&[escaped_css(css)])
}

/// The script of a sheet whose escaped parts are given.
fn script_of(parts: &[Arc<String>]) -> String {
    const OPEN: &str = "(function(){var css=\"";
    const CLOSE: &str = "\";try{var sheet=new CSSStyleSheet();sheet.replaceSync(css);\
document.adoptedStyleSheets=document.adoptedStyleSheets.concat([sheet]);}catch(e){\
var add=function(){var style=document.createElement('style');style.textContent=css;\
(document.head||document.documentElement).appendChild(style);};\
if(document.documentElement)add();else document.addEventListener('readystatechange',add,{once:true});}})();";
    let length = parts.iter().map(|part| part.len()).sum::<usize>();
    let mut script = String::with_capacity(OPEN.len() + length + CLOSE.len());
    script.push_str(OPEN);
    parts.iter().for_each(|part| script.push_str(part));
    script.push_str(CLOSE);
    script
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

/// Shared per list and generation. Keep one copy of the unmodified sheet. An exception
/// sheet lives only while a cached host needs it. Weak<String> releases the text itself
/// when that host is evicted. Never match a host or escape CSS while holding either lock.
#[derive(Default)]
pub(super) struct SharedSheet {
    full: OnceLock<Arc<String>>,
    exceptions: Mutex<FastMap<Vec<usize>, Weak<String>>>,
}

impl SharedSheet {
    pub(super) fn escaped(&self, except: Vec<usize>, render: impl FnOnce(&[usize]) -> Arc<String>) -> Arc<String> {
        if except.is_empty() {
            return self.full.get_or_init(|| render(&[])).clone();
        }
        let map = || self.exceptions.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(css) = map().get(&except).and_then(Weak::upgrade) {
            return css;
        }
        let css = render(&except);
        let mut by_rules = map();
        if let Some(existing) = by_rules.get(&except).and_then(Weak::upgrade) {
            return existing;
        }
        if by_rules.len() >= 64 {
            by_rules.retain(|_, entry| entry.strong_count() > 0);
        }
        if by_rules.len() < 64 {
            by_rules.insert(except, Arc::downgrade(&css));
        }
        css
    }
}

#[derive(Default)]
struct State {
    settings: CoreContentBlockingSettings,
    /// The lists added to the settings' own.
    extras: Vec<ExtraFilterList>,
    engines: FastMap<FilterList, Arc<CoreFilterEngine>>,
    /// Escaped CSS for recent frames with matching rules. Its parts are shared: nearly every site has the
    /// lists' hundreds of kilobytes of rules for all sites, and few rules of its own.
    hiding_scripts: FastMap<String, Arc<[Arc<String>]>>,
    /// Keep the common rules across host evictions, but only for the current policy and lists.
    common: FastMap<FilterList, Arc<SharedSheet>>,
    /// Counts the times the scripts were dropped, so a key names the settings and lists it was made for.
    generation: u64,
    /// Hosts where all open profiles opted out of the Ads list (`profiles::exempt_hosts`).
    exempt_hosts: Vec<String>,
    ads_off_profiles: Vec<String>,
}

impl State {
    fn kinds_for(&self, document_url: &str, profile: Option<&str>) -> Vec<CoreFilterListKind> {
        let mut kinds = self.settings.kinds_for(document_url);
        if self.ads_off(document_url, profile) {
            kinds.retain(|kind| *kind != CoreFilterListKind::Ads);
        }
        kinds
    }

    /// Whether the page's profile keeps an extension instead of the Ads list.
    fn ads_off(&self, document_url: &str, profile: Option<&str>) -> bool {
        profile.is_some_and(|name| self.ads_off_profiles.iter().any(|p| p == name))
            || !self.exempt_hosts.is_empty()
                && url_host(document_url).is_some_and(|host| self.exempt_hosts.contains(&lowercased(&host)))
    }

    /// The kinds that apply to a page and the lists added to them. An added list blocks also with its kind turned
    /// off, but stays out where the exceptions it follows let it through.
    fn lists_for(&self, document_url: &str, profile: Option<&str>) -> Vec<FilterList> {
        let mut lists: Vec<_> = self.kinds_for(document_url, profile).into_iter().map(FilterList::Kind).collect();
        if !self.extras.is_empty() && !self.settings.is_allowed(document_url) {
            let ads_off = self.ads_off(document_url, profile);
            lists.extend(
                self.extras
                    .iter()
                    .filter(|list| {
                        !(ads_off && list.kind() == CoreFilterListKind::Ads)
                            && !self.settings.is_name_allowed(list.exceptions_name(), document_url)
                    })
                    .map(|list| FilterList::Extra(*list)),
            );
        }
        lists
    }

    fn drop_scripts(&mut self) {
        self.hiding_scripts.clear();
        self.common.clear();
        self.generation += 1;
    }
}

/// The blocker both page engines ask: the settings and a ready engine per filter list.
#[derive(Default, uniffi::Object)]
pub struct CoreContentBlocker {
    state: Mutex<State>,
}

/// A list and the common sheet for its generation, if the frame uses generic rules.
struct FrameList {
    engine: Arc<CoreFilterEngine>,
    common: Option<Arc<SharedSheet>>,
}

/// Match the document exceptions once, outside the blocker lock. The key and
/// CSS come from the same snapshot even if a list is replaced in the meantime.
struct FrameStyles {
    key: String,
    generation: u64,
    host: String,
    lists: Vec<FrameList>,
}

impl FrameStyles {
    fn parts(&self) -> Arc<[Arc<String>]> {
        let mut parts = Vec::new();
        for list in &self.lists {
            list.engine.engine.append_hiding_parts(&self.host, list.common.as_deref(), &mut parts);
        }
        parts.into()
    }
}

impl CoreContentBlocker {
    fn frame_styles(
        &self,
        frame_url: &str,
        document_url: &str,
        is_main_frame: bool,
        profile: Option<&str>,
    ) -> Option<FrameStyles> {
        let host = url_host(frame_url)?;
        let mut state = self.state();
        let applied = state.lists_for(document_url, profile);
        if applied.is_empty() {
            return None;
        }
        let generation = state.generation;
        let engines: Vec<_> = applied
            .into_iter()
            .map(|list| {
                let engine = state.engines.get(&list).cloned();
                let common = is_main_frame.then(|| state.common.entry(list).or_default().clone());
                (list, engine, common)
            })
            .collect();
        drop(state);

        // Keep only the effective per-list modes. Never retain paths, queries or credentials.
        let mut key = format!("{generation} {} {host} ", if is_main_frame { "main" } else { "frame" });
        let mut lists = Vec::new();
        for (i, (list, engine, common)) in engines.into_iter().enumerate() {
            if i != 0 {
                key.push(',');
            }
            key.push_str(list.name());
            let Some(engine) = engine else { continue };
            if let Some(generic) = engine.engine.hiding_mode(frame_url, is_main_frame) {
                if is_main_frame && !generic {
                    key.push_str(":site");
                }
                lists.push(FrameList { engine, common: if generic { common } else { None } });
            } else {
                key.push_str(":off");
            }
        }
        Some(FrameStyles { key, generation, host, lists })
    }

    fn state(&self) -> MutexGuard<'_, State> {
        self.state.lock().unwrap_or_else(PoisonError::into_inner)
    }

    /// The engines of the lists that apply to the page.
    fn engines(&self, document_url: &str, profile: Option<&str>) -> Vec<Arc<CoreFilterEngine>> {
        let state = self.state();
        state
            .lists_for(document_url, profile)
            .into_iter()
            .filter_map(|list| state.engines.get(&list).cloned())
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
        self.install_list(FilterList::Kind(kind), engine);
    }

    /// Blocks with the annoyances list of this text, or no longer with it.
    pub fn install_annoyances(&self, text: Option<String>) {
        let list = ExtraFilterList::Annoyances;
        let engine = text.map(|text| CoreFilterEngine::from_text(text + ANNOYANCES_FIXES));
        self.set_extra_lists(engine.iter().map(|_| list).collect());
        self.install_list(FilterList::Extra(list), engine);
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
        self.state().engines.contains_key(&FilterList::Kind(kind))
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

    /// The key a frame's hiding script is kept under: the frame's kind and host, the lists that apply and what
    /// their exceptions leave of each, and the settings and lists it was made with. `None` when the frame gets no
    /// script. A caller may keep scripts by this key instead of asking for them again.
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
        let mut state = self.state();
        if state.ads_off_profiles != profiles {
            state.ads_off_profiles = profiles;
            state.drop_scripts();
        }
    }

    /// Sets the lists added to the settings' own; an engine of one no longer added goes.
    pub fn set_extra_lists(&self, extras: Vec<ExtraFilterList>) {
        let mut state = self.state();
        if state.extras != extras {
            state.engines.retain(|list, _| !matches!(list, FilterList::Extra(extra) if !extras.contains(extra)));
            state.extras = extras;
            state.drop_scripts();
        }
    }

    pub fn extra_lists(&self) -> Vec<ExtraFilterList> {
        self.state().extras.clone()
    }

    pub fn install_list(&self, list: FilterList, engine: Option<Arc<CoreFilterEngine>>) {
        let mut state = self.state();
        match engine {
            Some(engine) => state.engines.insert(list, engine),
            None => state.engines.remove(&list),
        };
        state.drop_scripts();
    }

    /// The lists that block on a page, for an engine that keeps its own copy of each.
    pub fn lists_in_profile(&self, url: &str, profile: Option<&str>) -> Vec<FilterList> {
        self.state().lists_for(url, profile)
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
        Some(self.frame_styles(&frame_url, &document_url, is_main_frame, profile)?.key)
    }

    pub fn hiding_script_in_profile(
        &self,
        frame_url: String,
        document_url: String,
        is_main_frame: bool,
        profile: Option<&str>,
    ) -> Option<String> {
        let styles = self.frame_styles(&frame_url, &document_url, is_main_frame, profile)?;
        let show = |parts: &[Arc<String>]| (!parts.is_empty()).then(|| script_of(parts));
        let cached = self.state().hiding_scripts.get(&styles.key).cloned();
        if let Some(parts) = cached {
            return show(&parts);
        }
        let parts = styles.parts();
        // Empty third-party frames must not evict the main pages' sheets.
        if parts.is_empty() {
            return None;
        }
        let mut state = self.state();
        // A list or policy may have changed while the engines were matching.
        if state.generation == styles.generation {
            if state.hiding_scripts.len() > 64 {
                state.hiding_scripts.clear();
                // Only small common sheets should outlive the last frame using them.
                state.common.retain(|_, slot| {
                    slot.full
                        .get()
                        .is_none_or(|css| css.len() <= 1024 * 1024 || parts.iter().any(|part| Arc::ptr_eq(css, part)))
                });
            }
            state.hiding_scripts.insert(styles.key, parts.clone());
        }
        drop(state);
        show(&parts)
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

#[cfg(test)]
mod extra_list_tests {
    use super::*;

    #[test]
    fn an_added_list_blocks_by_itself_and_follows_its_kinds_exceptions() {
        use CoreFilterListKind::{Ads, CookieBanners, Trackers};
        use ExtraFilterList::{Scams, Tracking};
        let blocker = CoreContentBlocker::new();
        let engine = |rules: &str| Some(CoreFilterEngine::from_text(rules.into()));
        blocker.install_list(FilterList::Extra(Scams), engine("||scam.test^\n##.scam"));
        blocker.install_list(FilterList::Extra(Tracking), engine("||track.test^"));
        let image = resource_type(4).unwrap();
        let blocks_in = |host: &str, page: &str, profile: Option<&str>| {
            let page = format!("https://{page}/");
            blocker.should_block_in_profile(format!("https://{host}/a.png"), Some(page.clone()), page, image, profile)
        };
        let blocks = |host: &str, page: &str| blocks_in(host, page, None);
        assert!(!blocks("scam.test", "news.example"));
        blocker.set_extra_lists(vec![Scams, Tracking]);
        // Turning a list on drops no engine that came before.
        assert!(blocks("scam.test", "news.example") && blocks("track.test", "news.example"));
        let page = "https://news.example/".to_owned();
        assert!(blocker.hiding_script(page.clone(), page.clone(), true).unwrap().contains(".scam"));

        let mut settings = CoreContentBlockingSettings::default();
        settings.set_kind_allowed(true, Ads, "https://shop.example/");
        settings.set_kind_allowed(true, CookieBanners, "https://news.example/");
        settings.set_allowed(true, "https://free.example/");
        blocker.update(settings.clone());
        assert!(!blocks("scam.test", "shop.example") && blocks("track.test", "shop.example"));
        assert!(blocks("scam.test", "news.example"));
        assert!(!blocks("scam.test", "free.example") && !blocks("track.test", "free.example"));

        // With every kind off, the added lists still block, and still not where their kind is allowed.
        (settings.blocks_ads, settings.blocks_trackers, settings.blocks_cookie_banners) = (false, false, false);
        blocker.update(settings);
        assert!(blocks("scam.test", "news.example") && !blocks("scam.test", "shop.example"));
        assert_eq!(blocker.lists_in_profile("https://shop.example/", None), vec![FilterList::Extra(Tracking)]);

        // A profile with an ad-blocking extension leaves ads to it, and trackers to the browser.
        blocker.set_ads_off_profiles(vec!["Work".into()]);
        assert!(!blocks_in("scam.test", "news.example", Some("Work")));
        assert!(blocks_in("track.test", "news.example", Some("Work")));
        assert_eq!(Tracking.kind(), Trackers);

        blocker.set_extra_lists(vec![Tracking]);
        assert!(!blocks("scam.test", "news.example") && blocks("track.test", "news.example"));
        blocker.set_extra_lists(vec![Scams, Tracking]);
        assert!(!blocks("scam.test", "news.example"), "its engine went with it");
    }

    #[test]
    fn the_annoyances_list_has_exceptions_of_its_own() {
        let blocker = CoreContentBlocker::new();
        blocker.install(CoreFilterListKind::Ads, Some(CoreFilterEngine::from_text("##.advert".into())));
        blocker.install_annoyances(Some("##.newsletter".into()));
        let mut settings = CoreContentBlockingSettings::default();
        let shop = "https://www.shop.example/a";
        let hides = |settings: &CoreContentBlockingSettings, url: &str| {
            blocker.update(settings.clone());
            let css = blocker.hiding_style_sheet(url.into(), url.into(), true);
            assert_eq!(css.contains(".newsletter"), css.contains(".ui-backdrop"), "the fixes come with the list");
            (css.contains(".advert"), css.contains(".newsletter"))
        };
        assert_eq!(hides(&settings, shop), (true, true));
        settings.set_annoyances_allowed(true, shop);
        assert!(!settings.blocks_annoyances("https://m.shop.example/"));
        assert!(settings.blocks_annoyances("https://other.example/"));
        assert_eq!(hides(&settings, shop), (true, false));
        settings.set_annoyances_allowed(false, shop);
        settings.set_kind_allowed(true, CoreFilterListKind::Ads, shop);
        assert_eq!(hides(&settings, shop), (false, true));
        // A site allowed everything keeps the rest allowed once one list blocks there again.
        settings.set_allowed(true, shop);
        assert_eq!(hides(&settings, shop), (false, false));
        settings.set_kind_allowed(false, CoreFilterListKind::Ads, shop);
        assert_eq!(hides(&settings, shop), (true, false));
        settings.remove_allowed_site("shop.example");
        assert_eq!(hides(&settings, shop), (true, true));
        blocker.install_annoyances(None);
        assert_eq!(hides(&settings, shop), (true, false));
    }

    #[test]
    fn popups_have_exceptions_apart_from_the_lists() {
        let mut settings = CoreContentBlockingSettings::default();
        let shop = "https://www.shop.example/a";
        assert!(settings.blocks_popups(shop));
        settings.set_popups_allowed(true, shop);
        assert!(!settings.blocks_popups("https://pay.shop.example/"));
        assert!(settings.blocks_popups("https://other.example/"));
        assert_eq!(settings.kinds_for(shop), CoreFilterListKind::ALL);
        // Neither letting everything through nor blocking it again says anything about windows.
        settings.set_allowed(true, shop);
        settings.set_kind_allowed(false, CoreFilterListKind::Ads, shop);
        assert!(!settings.blocks_popups(shop));
        settings.set_popups_allowed(false, "https://pay.shop.example/");
        assert!(settings.blocks_popups(shop));
        settings.set_allowed(true, "https://free.example/");
        assert!(settings.blocks_popups("https://free.example/"));
        settings.set_popups_allowed(true, shop);
        settings.remove_allowed_site("shop.example");
        assert!(settings.blocks_popups(shop));
    }
}

#[cfg(test)]
mod hiding_script_tests {
    use super::*;

    #[test]
    fn keys_distinguish_document_exceptions_without_keeping_the_url() {
        let b = CoreContentBlocker::new();
        let rules = "##.common\nx.test##.own\n@@||x.test/free$elemhide\n@@||x.test/site$generichide";
        b.install(CoreFilterListKind::Ads, Some(CoreFilterEngine::from_text(rules.into())));
        let key = |url: &str| b.hiding_script_key(url.into(), url.into(), true).unwrap();
        let regular = "https://x.test/normal";
        let free = "https://x.test/free?example";
        let scoped = "https://x.test/site";
        assert_eq!(key(regular), key("https://x.test/another"));
        assert_ne!(key(regular), key(free));
        assert_ne!(key(free), key(scoped));
        assert_ne!(key(regular), key(scoped));
        assert!(!key(free).contains("example"));
        for url in [regular, free, scoped, regular, scoped, free] {
            let css = b.hiding_style_sheet(url.into(), url.into(), true);
            assert_eq!(
                b.hiding_script(url.into(), url.into(), true),
                (!css.is_empty()).then(|| style_sheet_script(&css))
            );
        }
    }

    #[test]
    fn sites_share_the_rules_for_all_sites_and_keep_their_own_apart() {
        let blocker = CoreContentBlocker::new();
        let ads = [
            "##.advert",
            "##a[href=\"//x/\"]",
            "~quiet.test##.most",
            "special.test##.extra",
            "except.test#@#.advert",
            "@@||site.test^$generichide",
            "site.test##.own",
            "@@||off.test^$elemhide",
        ];
        blocker.install(CoreFilterListKind::Ads, Some(CoreFilterEngine::from_text(ads.join("\n"))));
        blocker.install(CoreFilterListKind::CookieBanners, Some(CoreFilterEngine::from_text("##.consent".into())));
        let url = |host: &str| format!("https://{host}.test/");
        let show = |host: &str| blocker.hiding_script(url(host), url(host), true);
        let parts = |host: &str| {
            let key = blocker.hiding_script_key(url(host), url(host), true).unwrap();
            blocker.state().hiding_scripts[&key].clone()
        };
        // Whatever the order, a script is the one of the site's whole sheet.
        let hosts = ["a", "special", "b", "except", "quiet", "site", "off", "a", "b", "special"];
        for host in hosts {
            let css = blocker.hiding_style_sheet(url(host), url(host), true);
            assert_eq!(show(host), Some(style_sheet_script(&css)), "{host}");
        }
        // The generic rules of both lists are kept once, also beside a site's own rules and around other sheets.
        assert_ne!(
            blocker.hiding_script_key(url("a"), url("a"), true),
            blocker.hiding_script_key(url("b"), url("b"), true)
        );
        let a = parts("a");
        for host in ["b", "special", "quiet"] {
            let other = parts(host);
            assert!(Arc::ptr_eq(&a[0], &other[0]), "{host}");
            assert!(Arc::ptr_eq(a.last().unwrap(), other.last().unwrap()), "{host}");
        }
        assert!(!Arc::ptr_eq(&a[0], &parts("except")[0]));
        let except = parts("except");
        for host in ["a.except", "b.except"] {
            assert_eq!(show(host), show("except"));
            assert!(Arc::ptr_eq(&except[0], &parts(host)[0]));
        }
        assert!(parts("site")[0].contains(".own"));
        assert_eq!(parts("off").len(), 1);
        // A frame inside a page has no generic rules.
        assert!(blocker.hiding_script(url("a"), url("a"), false).is_none());
    }

    #[test]
    fn script_parts_preserve_escaping_and_survive_frame_eviction() {
        let blocker = CoreContentBlocker::new();
        let ads = "##.ad\n##a[href=\"//x/\"]\nnew.test##.custom";
        blocker.install(CoreFilterListKind::Ads, Some(CoreFilterEngine::from_text(ads.into())));
        let page = "https://a.test/";
        assert!(blocker.hiding_script(page.into(), page.into(), true).is_some());
        let page_key = blocker.hiding_script_key(page.into(), page.into(), true).unwrap();
        let common = {
            let state = blocker.state();
            Arc::downgrade(state.common[&FilterList::Kind(CoreFilterListKind::Ads)].full.get().unwrap())
        };
        for i in 0..66 {
            assert!(blocker.hiding_script(format!("https://f{i}.test/"), page.into(), false).is_none());
        }
        assert_eq!(blocker.state().hiding_scripts.len(), 1);
        for i in 0..66 {
            assert!(blocker.hiding_script(format!("https://f{i}.new.test/"), page.into(), false).is_some());
        }
        assert!(!blocker.state().hiding_scripts.contains_key(&page_key));
        assert!(common.upgrade().is_some());
        let new = "https://new.test/";
        let css = blocker.hiding_style_sheet(new.into(), new.into(), true);
        assert_eq!(blocker.hiding_script(new.into(), new.into(), true), Some(style_sheet_script(&css)));
        blocker.install(CoreFilterListKind::Ads, None);
        assert!(common.upgrade().is_none());
    }

    #[test]
    fn escaped_fragments_match_a_single_javascript_literal() {
        let slices = ["", "a\"\\/", "\u{2028}", "\n\r\t", "東京", "\u{2029}", "\0"];
        assert_eq!(script_of(&slices.map(escaped_css)), style_sheet_script(&slices.concat()));
        assert_eq!(escaped_css("\u{2028}/\u{2029}").as_ref(), r"\u2028\/\u2029");
    }

    #[test]
    fn an_old_frame_cannot_initialize_a_new_lists_sheet() {
        let b = CoreContentBlocker::new();
        let ads = CoreFilterListKind::Ads;
        let page = "https://a.test/";
        b.install(ads, Some(CoreFilterEngine::from_text("##.old".into())));
        let previous = b.frame_styles(page, page, true, None).unwrap();
        b.install(ads, Some(CoreFilterEngine::from_text("##.new".into())));
        assert!(script_of(&previous.parts()).contains(".old"));
        assert_ne!(previous.generation, b.state().generation);
        assert_eq!(
            b.hiding_script(page.into(), page.into(), true),
            Some(style_sheet_script(".new{display:none!important}\n"))
        );
    }

    #[test]
    fn policy_and_list_changes_drop_the_scripts() {
        let blocker = CoreContentBlocker::new();
        let install = |rules: &str| {
            blocker.install(CoreFilterListKind::Ads, Some(CoreFilterEngine::from_text(rules.into())));
        };
        install("##.advert");
        let page = "https://a.test/";
        let show = |profile| blocker.hiding_script_in_profile(page.into(), page.into(), true, profile);
        let script = show(None);
        assert!(script.is_some());
        let previous = {
            let state = blocker.state();
            Arc::downgrade(state.common[&FilterList::Kind(CoreFilterListKind::Ads)].full.get().unwrap())
        };
        blocker.set_ads_off_profiles(vec!["Work".into()]);
        assert!(blocker.state().hiding_scripts.is_empty());
        assert!(previous.upgrade().is_none());
        for _ in 0..2 {
            assert!(show(Some("Work")).is_none());
            assert_eq!(show(Some("Default")), script);
            assert_eq!(show(None), script);
        }
        install("##.banner");
        assert!(blocker.state().hiding_scripts.is_empty());
        assert_eq!(show(None), Some(style_sheet_script(".banner{display:none!important}\n")));
        blocker.install(CoreFilterListKind::Ads, None);
        assert!(show(None).is_none());
    }
}
