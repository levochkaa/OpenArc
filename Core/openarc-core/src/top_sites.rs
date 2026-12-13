//! The sites a person visits most, from the history imported from another browser: what the first-run welcome
//! offers as Favorites and pinned tabs once an import has run.

use std::collections::{HashMap, HashSet};

use crate::import::CoreSearchDocument;
use crate::search::text::page_title;
use crate::web::components::UrlComponents;

/// A site offered from the history: its most visited page, under that page's title.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreTopSite {
    pub title: String,
    pub url_string: String,
    /// The site's host, without a leading `www.`.
    pub host: String,
    /// Its pages' visits, typed visits counting twice.
    pub score: i64,
}

/// The welcome's offer: the most visited sites as Favorites, the next ones as pinned tabs.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreTopSiteSuggestions {
    pub favorites: Vec<CoreTopSite>,
    pub pinned: Vec<CoreTopSite>,
}

/// Fewer visits than this make no suggestion.
const MINIMUM_SCORE: i64 = 3;
/// Hosts and paths of sign-in pages, which nobody keeps open.
const SIGN_IN_HOSTS: [&str; 6] = ["accounts.", "login.", "auth.", "signin.", "sso.", "id."];
const SIGN_IN_PATHS: [&str; 6] = ["login", "signin", "sign-in", "oauth", "callback", "logout"];

/// The host as a site: lowercase, without `www.`; none for an address that is no web page of a named host.
fn site_host(components: &UrlComponents) -> Option<String> {
    let scheme = components.scheme()?.to_ascii_lowercase();
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let host = components.host()?.to_lowercase();
    let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
    let numeric = host.chars().all(|character| character.is_ascii_digit() || character == '.' || character == ':');
    (!host.is_empty() && host != "localhost" && !numeric && host.contains('.') && !host.starts_with('['))
        .then_some(host)
}

fn is_sign_in(host: &str, path: &str) -> bool {
    let path = path.to_lowercase();
    SIGN_IN_HOSTS.iter().any(|prefix| host.starts_with(prefix)) || SIGN_IN_PATHS.iter().any(|word| path.contains(word))
}

/// Never turn credentials, query parameters (including search terms and sign-in tokens)
/// or local addresses into a permanent sidebar entry.
fn eligible_address(url: &str) -> bool {
    let Some((_, rest)) = url.split_once("://") else { return false };
    let authority = rest.split(['/', '?', '#']).next().unwrap_or_default();
    !authority.contains('@') && !url.contains('?') && !url.contains('\\')
}

/// The address without its fragment.
fn without_fragment(url: &str) -> &str {
    url.split_once('#').map_or(url, |(address, _)| address)
}

/// The most visited sites of `documents`, best first, at most `maximum`: one per host, shown by its most visited
/// page, leaving out sign-in and search results pages, addresses without a named host and the sites of `excluded`
/// (the Favorites and pinned tabs there already).
pub fn top_sites(documents: &[CoreSearchDocument], excluded: &[String], maximum: usize) -> Vec<CoreTopSite> {
    let excluded: HashSet<String> =
        excluded.iter().filter_map(|url| UrlComponents::parse(url).as_ref().and_then(site_host)).collect();
    // Each host's score, and its best page with that page's own score.
    let mut sites: HashMap<String, (i64, &CoreSearchDocument, i64)> = HashMap::new();
    for document in documents {
        if !eligible_address(&document.url_string) {
            continue;
        }
        let Some(components) = UrlComponents::parse(&document.url_string) else { continue };
        let Some(host) = site_host(&components) else { continue };
        if excluded.contains(&host) || is_sign_in(&host, &components.path()) {
            continue;
        }
        let score = document.visit_count.max(0).saturating_add(document.typed_count.max(0).saturating_mul(2));
        let entry = sites.entry(host).or_insert((0, document, -1));
        entry.0 = entry.0.saturating_add(score);
        if score > entry.2 {
            entry.1 = document;
            entry.2 = score;
        }
    }
    let mut sites: Vec<CoreTopSite> = sites
        .into_iter()
        .filter(|(_, (score, ..))| *score >= MINIMUM_SCORE)
        .map(|(host, (score, page, _))| {
            let url = without_fragment(&page.url_string).to_owned();
            let title = page_title(&page.title, &url);
            CoreTopSite {
                title: if title.trim().is_empty() { host.clone() } else { title },
                url_string: url,
                host,
                score,
            }
        })
        .collect();
    sites.sort_by(|left, right| right.score.cmp(&left.score).then_with(|| left.host.cmp(&right.host)));
    sites.truncate(maximum);
    sites
}

/// The welcome's offer from `sites`, best first: the first `favorites` as Favorites, the next `pinned` as pinned
/// tabs.
pub fn suggestions(mut sites: Vec<CoreTopSite>, favorites: usize, pinned: usize) -> CoreTopSiteSuggestions {
    sites.truncate(favorites.saturating_add(pinned));
    let pinned_sites = sites.split_off(favorites.min(sites.len()));
    CoreTopSiteSuggestions { favorites: sites, pinned: pinned_sites }
}

/// Suggestions come only from the current import. Keep the offer within the remaining Favorite slots.
#[uniffi::export(name = "core_imported_top_sites")]
pub fn imported_top_sites(
    documents: Vec<CoreSearchDocument>,
    excluded_urls: Vec<String>,
    available_favorites: u32,
) -> CoreTopSiteSuggestions {
    const PER_COLUMN: usize = 6;
    let favorites = (available_favorites as usize).min(PER_COLUMN);
    let sites = top_sites(&documents, &excluded_urls, favorites + PER_COLUMN);
    suggestions(sites, favorites, PER_COLUMN)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(url: &str, title: &str, visits: i64, typed: i64) -> CoreSearchDocument {
        CoreSearchDocument {
            title: title.to_owned(),
            url_string: url.to_owned(),
            visit_count: visits,
            typed_count: typed,
            last_visit: 0.,
        }
    }

    #[test]
    fn ranks_sites_by_their_pages_visits() {
        let history = [
            page("https://mail.example.com/inbox#all", "Inbox", 40, 5),
            page("https://mail.example.com/settings", "Settings", 3, 0),
            page("https://www.news.example.org/", "News", 20, 0),
            page("https://www.news.example.org/story", "A story", 30, 0),
            page("https://www.google.com/search?q=rust", "rust - Search", 90, 0),
            page("https://accounts.example.com/signin", "Sign in", 50, 0),
            page("https://example.net/login?next=/", "Log in", 50, 0),
            page("http://localhost:3000/", "Dev", 99, 9),
            page("http://192.168.1.1/", "Router", 99, 0),
            page("file:///Users/me/a.html", "A file", 99, 0),
            page("https://rare.example.com/", "Rare", 1, 0),
            page("https://pinned.example.com/", "Pinned", 80, 0),
        ];
        let sites = top_sites(&history, &["https://pinned.example.com/home".to_owned()], 10);
        let hosts: Vec<&str> = sites.iter().map(|site| site.host.as_str()).collect();
        assert_eq!(hosts, ["mail.example.com", "news.example.org"]);
        assert_eq!(sites[0].url_string, "https://mail.example.com/inbox");
        assert_eq!(sites[0].title, "Inbox");
        assert_eq!(sites[0].score, 53);
        assert_eq!(sites[1].url_string, "https://www.news.example.org/story");
    }

    #[test]
    fn an_import_never_offers_credentials_queries_or_an_earlier_import() {
        let history = [
            page("https://person:secret@example.test/", "", 20, 0),
            page("https://foo.example.test/?token=abc", "", 15, 0),
            page("http://google.de/search?q=private", "", 10, 0),
            page("https://news.test/", "News", i64::MAX, i64::MAX),
            page("https://www.news.test/story", "Story", 5, 1),
            page("https://docs.test/", "Docs", 7, 0),
        ];
        let sites = imported_top_sites(history.to_vec(), vec![], 1);
        assert_eq!(sites.favorites.len(), 1);
        assert_eq!(sites.favorites[0].score, i64::MAX);
        assert_eq!(sites.pinned.len(), 1);
        assert_eq!(sites.pinned[0].host, "docs.test");
        let full = imported_top_sites(history.to_vec(), vec!["https://www.docs.test/old".into()], 0);
        assert!(full.favorites.is_empty());
        assert_eq!(full.pinned, sites.favorites);
        assert_eq!(imported_top_sites(vec![], vec![], 8), CoreTopSiteSuggestions::default());
    }

    #[test]
    fn splits_the_best_into_favorites_then_pinned_tabs() {
        let site = |host: &str| CoreTopSite {
            title: host.to_owned(),
            url_string: format!("https://{host}/"),
            host: host.to_owned(),
            score: 10,
        };
        let sites = ["a.com", "b.com", "c.com", "d.com", "e.com"].map(site).to_vec();
        let split = suggestions(sites.clone(), 2, 2);
        assert_eq!(split.favorites, sites[..2]);
        assert_eq!(split.pinned, sites[2..4]);
        let few = suggestions(sites[..1].to_vec(), 2, 2);
        assert_eq!(few.favorites.len(), 1);
        assert!(few.pinned.is_empty());
    }
}
