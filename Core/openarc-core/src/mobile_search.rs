//! What a phone's search panel lists for a query: the site the query completes to, a web search, open and
//! pinned tabs that match, then the search engine's suggestions.

use std::collections::HashSet;

use crate::import::foundation::{characters, lowercased};
use crate::sync::text::{canonical, has_prefix, same, trim};
use crate::web::components::UrlComponents;

/// Tabs listed before the search engine's suggestions take the rest.
const TAB_LIMIT_WITH_SEARCHES: usize = 3;

/// A tab the panel may offer.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSearchTab {
    pub tab_id: String,
    pub title: String,
    pub url_string: String,
    /// Where the tab lives, such as "Pinned in Work".
    pub location: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreSearchRowKind {
    /// Open the address in a new tab.
    Address { url_string: String },
    /// Search the web for the text.
    Search { query: String },
    /// Switch to a tab this browser already has.
    Tab { tab_id: String },
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSearchRow {
    pub kind: CoreSearchRowKind,
    pub title: String,
    pub subtitle: Option<String>,
    /// The page whose icon the row shows.
    pub icon_page: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSearchPanel {
    pub rows: Vec<CoreSearchRow>,
    /// The host the typed text completes to, such as "apple.com" for "app".
    pub completion: Option<String>,
}

/// The host a page's icon and completion use: lowercased, without `www.`; `None` off the web.
fn host(url_string: &str) -> Option<String> {
    let components = UrlComponents::parse(url_string)?;
    if !matches!(components.scheme()?.to_lowercase().as_str(), "http" | "https") {
        return None;
    }
    let host = lowercased(&components.host()?);
    if host.is_empty() {
        return None;
    }
    Some(host.strip_prefix("www.").map_or_else(|| host.clone(), str::to_owned))
}

/// The page an address shows: without its scheme, a leading `www.`, a fragment or a trailing slash, its host
/// in lowercase.
fn page_key(url_string: &str) -> String {
    let Some(components) = UrlComponents::parse(url_string) else { return url_string.to_owned() };
    let Some(host) = components.host().map(|host| lowercased(&host)) else { return url_string.to_owned() };
    let path = components.percent_encoded_path();
    let path = path.strip_suffix('/').unwrap_or(&path);
    let query = components.percent_encoded_query().map(|query| format!("?{query}")).unwrap_or_default();
    let port = components.port().map(|port| format!(":{port}")).unwrap_or_default();
    format!("{}{port}{path}{query}", host.strip_prefix("www.").unwrap_or(&host))
}

fn title(tab: &CoreSearchTab) -> String {
    if tab.title.is_empty() {
        host(&tab.url_string).unwrap_or_else(|| tab.url_string.clone())
    } else {
        tab.title.clone()
    }
}

/// A short name for a site: the part before its top-level domain, capitalized.
fn site_title(host: &str) -> String {
    let parts: Vec<&str> = host.split('.').filter(|part| !part.is_empty()).collect();
    let name = if parts.len() >= 2 { parts[parts.len() - 2] } else { host };
    let mut characters = characters(name).into_iter();
    let first = characters.next().map(|first| first.to_uppercase()).unwrap_or_default();
    first + &characters.collect::<String>()
}

fn looks_like_address(query: &str) -> bool {
    if query.contains(' ') {
        return false;
    }
    if query.contains("://") {
        return true;
    }
    if crate::web::navigation::is_typed_number(query) {
        return false;
    }
    let parts: Vec<&str> = query.split('.').filter(|part| !part.is_empty()).collect();
    parts.len() >= 2 && parts.last().is_some_and(|last| characters(last).len() >= 2)
}

/// Text folded as a case-insensitive comparison folds it: lowercase and the full case foldings lowercase leaves
/// out, over canonical forms. Marks stay, recomposed, so "cafe" is not found in "café".
pub(crate) fn folded(text: &str) -> String {
    use icu_normalizer::{ComposingNormalizerBorrowed, DecomposingNormalizerBorrowed};
    let decomposed = DecomposingNormalizerBorrowed::new_nfd().normalize(text);
    let mut out = String::with_capacity(decomposed.len());
    for character in decomposed.chars() {
        match character {
            'ß' | 'ẞ' => out.push_str("ss"),
            'ς' => out.push('σ'),
            'ﬀ' => out.push_str("ff"),
            'ﬁ' => out.push_str("fi"),
            'ﬂ' => out.push_str("fl"),
            'ﬃ' => out.push_str("ffi"),
            'ﬄ' => out.push_str("ffl"),
            'ﬅ' | 'ﬆ' => out.push_str("st"),
            other => out.extend(other.to_lowercase()),
        }
    }
    ComposingNormalizerBorrowed::new_nfc().normalize(&out).into_owned()
}

/// `localizedCaseInsensitiveContains`, without a locale's tailoring.
fn contains_ignoring_case(text: &str, query: &str) -> bool {
    folded(text).contains(&folded(query))
}

/// The panel's rows for a query over the tabs, most recent first, and the search engine's suggestions.
#[uniffi::export(name = "core_mobile_search_panel")]
pub fn mobile_search_panel(
    query: String,
    tabs: Vec<CoreSearchTab>,
    searches: Vec<String>,
    limit: u32,
) -> CoreSearchPanel {
    let limit = limit as usize;
    let query = trim(&query).to_owned();
    // Tabs on one page, even under another scheme, with or without www or a fragment, are listed once: the
    // first, the most recent.
    let mut listed = HashSet::new();
    let tabs: Vec<CoreSearchTab> =
        tabs.into_iter().filter(|tab| listed.insert(canonical(&page_key(&tab.url_string)).into_owned())).collect();
    if query.is_empty() {
        return CoreSearchPanel {
            completion: None,
            rows: tabs
                .iter()
                .take(limit)
                .map(|tab| CoreSearchRow {
                    kind: CoreSearchRowKind::Tab { tab_id: tab.tab_id.clone() },
                    title: title(tab),
                    subtitle: None,
                    icon_page: Some(tab.url_string.clone()),
                })
                .collect(),
        };
    }
    let lowered = lowercased(&query);
    let completed = (!lowered.contains(' '))
        .then(|| {
            tabs.iter().find_map(|tab| {
                let host = host(&tab.url_string)?;
                (has_prefix(&host, &lowered) && !same(&host, &lowered)).then(|| (host, tab.url_string.clone()))
            })
        })
        .flatten();
    let mut rows = Vec::new();
    if let Some((host, page)) = &completed {
        rows.push(CoreSearchRow {
            kind: CoreSearchRowKind::Address { url_string: host.clone() },
            title: site_title(host),
            subtitle: None,
            icon_page: Some(page.clone()),
        });
    } else if looks_like_address(&query) {
        let page = if query.contains("://") { query.clone() } else { format!("https://{query}") };
        rows.push(CoreSearchRow {
            kind: CoreSearchRowKind::Address { url_string: query.clone() },
            title: query.clone(),
            subtitle: None,
            icon_page: Some(page),
        });
    }
    rows.push(CoreSearchRow {
        kind: CoreSearchRowKind::Search { query: query.clone() },
        title: query.clone(),
        subtitle: None,
        icon_page: None,
    });
    let folded_query = folded(&query);
    let searches: Vec<String> = searches.into_iter().filter(|search| folded(search) != folded_query).collect();
    let tab_room = if searches.is_empty() { limit as i64 - rows.len() as i64 } else { TAB_LIMIT_WITH_SEARCHES as i64 };
    let room = tab_room.min(limit as i64 - rows.len() as i64).max(0) as usize;
    let matching: Vec<&CoreSearchTab> = tabs
        .iter()
        .filter(|tab| contains_ignoring_case(&tab.title, &query) || contains_ignoring_case(&tab.url_string, &query))
        .take(room)
        .collect();
    for tab in matching {
        rows.push(CoreSearchRow {
            kind: CoreSearchRowKind::Tab { tab_id: tab.tab_id.clone() },
            title: title(tab),
            subtitle: tab.location.clone().or_else(|| host(&tab.url_string)),
            icon_page: Some(tab.url_string.clone()),
        });
    }
    let room = limit.saturating_sub(rows.len());
    for search in searches.into_iter().take(room) {
        rows.push(CoreSearchRow {
            kind: CoreSearchRowKind::Search { query: search.clone() },
            title: search,
            subtitle: None,
            icon_page: None,
        });
    }
    CoreSearchPanel { rows, completion: completed.map(|(host, _)| host) }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn a_number_gets_no_address_row() {
        let first_row = |query: &str| mobile_search_panel(query.to_owned(), vec![], vec![], 8).rows.remove(0).kind;
        for query in ["123", "3.14", "31.12.2026", "192.168"] {
            assert_eq!(first_row(query), CoreSearchRowKind::Search { query: query.to_owned() });
        }
        for query in ["192.168.0.10", "example.com"] {
            assert_eq!(first_row(query), CoreSearchRowKind::Address { url_string: query.to_owned() });
        }
    }

    #[test]
    fn panels_match_the_swift_ones() {
        let path = std::env::var("OPENARC_MOBILE_SEARCH_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/mobile-search-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let tabs = case["candidates"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| CoreSearchTab {
                    tab_id: tab[0].as_str().unwrap().to_owned(),
                    title: tab[1].as_str().unwrap().to_owned(),
                    url_string: tab[2].as_str().unwrap().to_owned(),
                    location: tab[3].as_str().map(str::to_owned),
                })
                .collect();
            let searches =
                case["searches"].as_array().unwrap().iter().map(|search| search.as_str().unwrap().to_owned()).collect();
            let panel = mobile_search_panel(
                case["query"].as_str().unwrap().to_owned(),
                tabs,
                searches,
                case["limit"].as_u64().unwrap() as u32,
            );
            let got = json!({
                "completion": panel.completion,
                "items": panel.rows.iter().map(|row| {
                    let kind = match &row.kind {
                        CoreSearchRowKind::Address { url_string } => json!(["address", url_string]),
                        CoreSearchRowKind::Search { query } => json!(["search", query]),
                        CoreSearchRowKind::Tab { tab_id } => json!(["tab", tab_id]),
                    };
                    json!([kind, row.title, row.subtitle, row.icon_page])
                }).collect::<Vec<_>>(),
            });
            if got != *want {
                failures.push(format!("{case}: {got}\n  != {want}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(6)].join("\n")
        );
    }
}
