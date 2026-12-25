//! The built-in content blocker: EasyList-style filter lists read, indexed and asked for requests and pages,
//! WebKit content rules made from them, and the settings that say which lists apply where.

pub mod blocker;
pub mod engine;
pub mod extra;
pub mod filters;
pub mod profiles;
pub mod rules;

#[cfg(test)]
mod fixture_tests;

use std::sync::Arc;

use blocker::{CoreContentBlockingSettings, CoreFilterListKind};
use engine::Engine;
use filters::{CoreDocumentOption, CoreFilterLine, CoreParsedFilterList};
use rules::CoreContentRule;

/// One filter list, ready to answer for requests and pages.
#[derive(uniffi::Object)]
pub struct CoreFilterEngine {
    pub(crate) engine: Engine,
}

#[uniffi::export]
impl CoreFilterEngine {
    #[uniffi::constructor]
    pub fn from_text(text: String) -> Arc<Self> {
        Arc::new(Self { engine: Engine::new(&filters::parse(&text)) })
    }

    #[uniffi::constructor]
    pub fn from_list(list: CoreParsedFilterList) -> Arc<Self> {
        Arc::new(Self { engine: Engine::new(&list) })
    }

    pub fn network_filter_count(&self) -> u32 {
        u32::try_from(self.engine.network_filter_count).unwrap_or(u32::MAX)
    }

    pub fn cosmetic_filter_count(&self) -> u32 {
        u32::try_from(self.engine.cosmetic_filter_count).unwrap_or(u32::MAX)
    }

    /// Whether the list blocks a request to `url` of `kind` from a document of `source_host`, which is or is
    /// not another site. `document_url` is the page in the tab, whose exceptions may allow everything on it.
    pub fn blocks(
        &self,
        url: String,
        source_host: String,
        kind: u16,
        is_third_party: bool,
        document_url: Option<String>,
    ) -> bool {
        engine::Request::new(&url, source_host, kind, is_third_party)
            .is_some_and(|request| self.engine.blocks(&request, document_url.as_deref()))
    }

    /// What the list's exceptions turn off on a page.
    pub fn document_options(&self, url: String) -> Vec<CoreDocumentOption> {
        self.engine.document_options(&url)
    }

    /// CSS that hides the list's elements on a page at this URL; a frame inside a page leaves out the rules
    /// that name no site.
    pub fn hiding_style_sheet(&self, url: String, includes_generic: bool) -> String {
        self.engine.hiding_style_sheet(&url, includes_generic)
    }
}

#[uniffi::export(name = "core_filter_parse")]
pub fn filter_parse(text: String) -> CoreParsedFilterList {
    filters::parse(&text)
}

#[uniffi::export(name = "core_filter_parse_line")]
pub fn filter_parse_line(line: String) -> CoreFilterLine {
    filters::parse_line(&line)
}

/// The lowercased host of an http, https, ws or wss URL.
#[uniffi::export(name = "core_filter_url_host")]
pub fn filter_url_host(url: String) -> Option<String> {
    engine::url_host(&url)
}

/// Wildcard match of `text` from `start`: `*` takes any run, `^` one separator.
#[uniffi::export(name = "core_filter_glob_match")]
pub fn filter_glob_match(pattern: Vec<u8>, text: Vec<u8>, start: u32) -> bool {
    engine::glob_match(&pattern, &text, start as usize)
}

/// CSS that hides the selectors, a few to a rule so an invalid one loses only its neighbors.
#[uniffi::export(name = "core_hiding_style_sheet")]
pub fn hiding_style_sheet(selectors: Vec<String>) -> String {
    engine::style_sheet(&selectors.iter().map(String::as_str).collect::<Vec<_>>())
}

#[uniffi::export(name = "core_content_rules")]
pub fn content_rules(list: CoreParsedFilterList) -> Vec<CoreContentRule> {
    rules::rules(&list)
}

/// WebKit's regular expressions for a network filter's URL pattern.
#[uniffi::export(name = "core_content_rule_url_filters")]
pub fn content_rule_url_filters(filter: filters::CoreNetworkFilter) -> Vec<String> {
    rules::url_filters(&filter)
}

#[uniffi::export(name = "core_content_rules_json")]
pub fn content_rules_json(list: CoreParsedFilterList) -> String {
    rules::encoded_json(&list)
}

/// The content rules of a list's text, as JSON for `WKContentRuleListStore`.
#[uniffi::export(name = "core_content_rules_json_for_text")]
pub fn content_rules_json_for_text(text: String) -> String {
    rules::encoded_json(&filters::parse(&text))
}

#[uniffi::export(name = "core_content_blocking_script")]
pub fn content_blocking_script(css: String) -> String {
    blocker::style_sheet_script(&css)
}

#[uniffi::export(name = "core_filter_resource_type")]
pub fn filter_resource_type(engine_type: i32) -> Option<u16> {
    blocker::resource_type(engine_type)
}

/// RU AdList supplements EasyList for anyone who reads one of its languages, even as a second language.
#[uniffi::export(name = "core_content_blocking_uses_regional_ads")]
pub fn content_blocking_uses_regional_ads(languages: Vec<String>) -> bool {
    languages
        .into_iter()
        .filter_map(crate::translation::base_language)
        .any(|code| matches!(code.as_str(), "ru" | "uk" | "be" | "kk" | "tt" | "uz"))
}

#[uniffi::export(name = "core_content_blocking_site_key")]
pub fn content_blocking_site_key(url: String) -> Option<String> {
    blocker::site_key(&url)
}

/// The lists that apply to a page: the ones turned on, less those its site allows; every list turned on
/// without a page.
#[uniffi::export(name = "core_content_blocking_kinds")]
pub fn content_blocking_kinds(settings: CoreContentBlockingSettings, url: Option<String>) -> Vec<CoreFilterListKind> {
    match url {
        Some(url) => settings.kinds_for(&url),
        None => CoreFilterListKind::ALL
            .into_iter()
            .filter(|kind| match kind {
                CoreFilterListKind::Ads => settings.blocks_ads,
                CoreFilterListKind::Trackers => settings.blocks_trackers,
                CoreFilterListKind::CookieBanners => settings.blocks_cookie_banners,
            })
            .collect(),
    }
}

#[uniffi::export(name = "core_content_blocking_is_kind_allowed")]
pub fn content_blocking_is_kind_allowed(
    settings: CoreContentBlockingSettings,
    kind: CoreFilterListKind,
    url: String,
) -> bool {
    settings.is_kind_allowed(kind, &url)
}

#[uniffi::export(name = "core_content_blocking_set_kind_allowed")]
pub fn content_blocking_set_kind_allowed(
    mut settings: CoreContentBlockingSettings,
    allowed: bool,
    kind: CoreFilterListKind,
    url: String,
) -> CoreContentBlockingSettings {
    settings.set_kind_allowed(allowed, kind, &url);
    settings
}

/// Whether the list against popups and widgets on pages, while it is on, blocks on the page's site.
#[uniffi::export(name = "core_content_blocking_blocks_annoyances")]
pub fn content_blocking_blocks_annoyances(settings: CoreContentBlockingSettings, url: String) -> bool {
    settings.blocks_annoyances(&url)
}

#[uniffi::export(name = "core_content_blocking_set_annoyances_allowed")]
pub fn content_blocking_set_annoyances_allowed(
    mut settings: CoreContentBlockingSettings,
    allowed: bool,
    url: String,
) -> CoreContentBlockingSettings {
    settings.set_annoyances_allowed(allowed, &url);
    settings
}

/// Whether the page's site may not open windows without a tap, while that is blocked.
#[uniffi::export(name = "core_content_blocking_blocks_popups")]
pub fn content_blocking_blocks_popups(settings: CoreContentBlockingSettings, url: String) -> bool {
    settings.blocks_popups(&url)
}

#[uniffi::export(name = "core_content_blocking_set_popups_allowed")]
pub fn content_blocking_set_popups_allowed(
    mut settings: CoreContentBlockingSettings,
    allowed: bool,
    url: String,
) -> CoreContentBlockingSettings {
    settings.set_popups_allowed(allowed, &url);
    settings
}

/// The rules OpenArc adds after the annoyances list's.
#[uniffi::export(name = "core_content_blocking_annoyances_fixes")]
pub fn content_blocking_annoyances_fixes() -> String {
    extra::ANNOYANCES_FIXES.to_owned()
}

#[uniffi::export(name = "core_content_blocking_allowed_site")]
pub fn content_blocking_allowed_site(settings: CoreContentBlockingSettings, host: String) -> Option<String> {
    settings.allowed_site(&host)
}

/// The sites where no list turned on blocks, for an engine that blocks with all its lists at once.
#[uniffi::export(name = "core_content_blocking_sites_without_blocking")]
pub fn content_blocking_sites_without_blocking(settings: CoreContentBlockingSettings) -> Vec<String> {
    settings.sites_without_blocking()
}

#[uniffi::export(name = "core_content_blocking_is_allowed")]
pub fn content_blocking_is_allowed(settings: CoreContentBlockingSettings, url: String) -> bool {
    settings.is_allowed(&url)
}

#[uniffi::export(name = "core_content_blocking_set_allowed")]
pub fn content_blocking_set_allowed(
    mut settings: CoreContentBlockingSettings,
    allowed: bool,
    url: String,
) -> CoreContentBlockingSettings {
    settings.set_allowed(allowed, &url);
    settings
}

#[uniffi::export(name = "core_content_blocking_remove_allowed_site")]
pub fn content_blocking_remove_allowed_site(
    mut settings: CoreContentBlockingSettings,
    site: String,
) -> CoreContentBlockingSettings {
    settings.remove_allowed_site(&site);
    settings
}

/// The host of a pattern that is a host with a separator after it, as in `||ads.example^`.
#[uniffi::export(name = "core_filter_host_only_pattern")]
pub fn filter_host_only_pattern(filter: filters::CoreNetworkFilter) -> Option<String> {
    filter.host_only_pattern().map(str::to_owned)
}

/// The blocker the Android app's engine asks about each request, from its own threads (openarc-core-android).
#[cfg(feature = "jni")]
#[uniffi::export(name = "core_request_blocker")]
pub fn request_blocker() -> Arc<blocker::CoreContentBlocker> {
    static BLOCKER: std::sync::LazyLock<Arc<blocker::CoreContentBlocker>> =
        std::sync::LazyLock::new(blocker::CoreContentBlocker::new);
    BLOCKER.clone()
}

#[cfg(test)]
mod tests {
    use super::content_blocking_uses_regional_ads;

    #[test]
    fn regional_ads_follow_preferred_languages_not_the_region() {
        assert!(!content_blocking_uses_regional_ads(Vec::new()));
        for language in ["ru-US", "uk-UA", "be", "KK_kz", "tt-Cyrl-RU", "uz-Latn"] {
            assert!(content_blocking_uses_regional_ads(vec!["en-US".into(), language.into()]));
        }
        assert!(!content_blocking_uses_regional_ads(vec!["en-RU".into(), "de-DE".into(), "und".into()]));
    }
}
