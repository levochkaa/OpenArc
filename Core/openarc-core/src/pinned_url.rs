//! The page a pinned tab or Favorite comes back to. The page is kept as typed text resolves: an internal page
//! in its `openarc://` form, an address with a scheme as written, anything else as the address bar opens it.
//! Two pages are the same when they differ only in the case of scheme and host or a bare `/` path.

use crate::import::foundation::{lowercased, trim};
use crate::sync::model::CoreTabPlacement;
use crate::sync::text::same;
use crate::web::components::UrlComponents;
use crate::web::internal_urls::canonical_internal_url;
use crate::web::navigation::{CoreNavigationKind, resolve_navigation};
use crate::web::search_engine::CoreSearchEngine;

/// Pinned tabs and Favorites come back to the page they were given.
fn keeps_pinned_url(placement: CoreTabPlacement) -> bool {
    matches!(placement, CoreTabPlacement::SpacePinned | CoreTabPlacement::App)
}

/// The page to keep for `url`, or `None` when it names none.
#[uniffi::export(name = "core_normalized_pinned_url")]
pub fn normalized_pinned_url(url: Option<String>) -> Option<String> {
    let trimmed = trim(url.as_deref()?);
    if trimmed.is_empty() {
        return None;
    }
    if let Some(internal) = canonical_internal_url(trimmed.to_owned()) {
        return Some(internal);
    }
    if let Some(components) = UrlComponents::parse(trimmed)
        && components.scheme().is_some_and(|scheme| !scheme.is_empty())
        && let Some(address) = components.string()
    {
        return Some(address);
    }
    // The search engine plays no part: only an address is kept.
    resolve_navigation(trimmed.to_owned(), CoreSearchEngine::Google)
        .filter(|resolution| resolution.kind == CoreNavigationKind::Url)
        .map(|resolution| resolution.resolved_url)
}

/// `url` with the case of its scheme and host and a bare `/` path left out, to compare pages.
#[uniffi::export(name = "core_comparable_pinned_url")]
pub fn comparable_pinned_url(url: String) -> String {
    let resolved = canonical_internal_url(url.clone()).unwrap_or(url);
    let Some(mut components) = UrlComponents::parse(&resolved) else {
        return lowercased(trim(&resolved));
    };
    match components.scheme() {
        Some(scheme) => {
            components.set_scheme(&lowercased(&scheme));
        }
        None => components.clear_scheme(),
    }
    let host = components.host().map(|host| lowercased(&host));
    components.set_host(host.as_deref());
    if components.path() == "/" {
        components.set_path("");
    }
    components.string().unwrap_or_else(|| lowercased(&resolved))
}

/// Whether two addresses name the same page.
#[uniffi::export(name = "core_equivalent_pinned_urls")]
pub fn equivalent_pinned_urls(left: String, right: String) -> bool {
    same(&comparable_pinned_url(left), &comparable_pinned_url(right))
}

/// The page a tab keeps after it moves to `placement`: none outside pinned rows and Favorites, else its own
/// pinned page while it was pinned, else the page it shows.
#[uniffi::export(name = "core_pinned_url_after_move")]
pub fn pinned_url_after_move(
    placement: CoreTabPlacement,
    pinned_url: Option<String>,
    url: String,
    to: CoreTabPlacement,
) -> Option<String> {
    if !keeps_pinned_url(to) {
        return None;
    }
    if placement == CoreTabPlacement::SpacePinned
        && let Some(pinned) = normalized_pinned_url(pinned_url)
    {
        return Some(pinned);
    }
    normalized_pinned_url(Some(url))
}

/// The page a pinned tab or Favorite comes back to; `None` for a temporary tab.
#[uniffi::export(name = "core_effective_pinned_url")]
pub fn effective_pinned_url(placement: CoreTabPlacement, pinned_url: Option<String>, url: String) -> Option<String> {
    if !keeps_pinned_url(placement) {
        return None;
    }
    normalized_pinned_url(Some(pinned_url.unwrap_or(url)))
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn placement(name: &str) -> CoreTabPlacement {
        match name {
            "app" => CoreTabPlacement::App,
            "spacePinned" => CoreTabPlacement::SpacePinned,
            _ => CoreTabPlacement::Temporary,
        }
    }

    /// The Swift model's pages for made-up addresses (`tests/fixtures/pinned-url-cases.json.gz`).
    #[test]
    fn pages_match_the_swift_model() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/pinned-url-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let url = case["url"].as_str().unwrap().to_owned();
            let pinned = case["pinned"].as_str().map(str::to_owned);
            let from = placement(case["placement"].as_str().unwrap());
            let moves = [CoreTabPlacement::Temporary, CoreTabPlacement::SpacePinned, CoreTabPlacement::App]
                .map(|to| pinned_url_after_move(from, pinned.clone(), url.clone(), to));
            let got = json!({
                "normalized": normalized_pinned_url(Some(url.clone())),
                "normalizedPinned": normalized_pinned_url(pinned.clone()),
                "comparable": comparable_pinned_url(url.clone()),
                "equivalent": equivalent_pinned_urls(url.clone(), case["other"].as_str().unwrap().to_owned()),
                "effective": effective_pinned_url(from, pinned.clone(), url.clone()),
                "moves": moves,
            });
            for (field, value) in got.as_object().unwrap() {
                if *value != want[field] {
                    failures.push(format!("case {number} {field} {url:?}: {value} != {}", want[field]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(25)].join("\n")
        );
    }
}
