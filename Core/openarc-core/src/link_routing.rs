//! Links from other apps: rules that send a web link to a Space or the small window, the first match winning,
//! and whether two web addresses are one site. Addresses arrive as `URL.absoluteString` and are read as
//! `URL` reads them.

use crate::import::foundation::{lowercased, trim};
use crate::sync::text::{contains, has_prefix, has_suffix, same};
use crate::web::components::{UrlComponents, percent_decode};

/// How a rule matches a link.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreLinkRouteMatch {
    /// The link is on the site or a subdomain, and under the path when the pattern has one: `github.com/org`
    /// matches `docs.github.com/org/repo`.
    Site,
    /// The link's address contains the text, ignoring case.
    Contains,
}

/// What a link rule matches on.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreLinkRouteRule {
    pub kind: CoreLinkRouteMatch,
    pub pattern: String,
}

/// The parts of a link the rules read, as `URL` gives them.
struct Link {
    address: String,
    scheme: Option<String>,
    host: Option<String>,
    port: Option<i64>,
    /// `URL.path`: percent-decoded, empty when the escapes are not UTF-8.
    path: String,
}

impl Link {
    fn new(address: &str) -> Option<Self> {
        let components = UrlComponents::parse(address)?;
        Some(Self {
            address: address.to_owned(),
            scheme: components.scheme(),
            host: components.url_host().map(|host| host.trim_start_matches('[').trim_end_matches(']').to_owned()),
            port: components.port(),
            path: percent_decode(&components.percent_encoded_path(), &[]).unwrap_or_default(),
        })
    }
}

fn without_www(host: &str) -> String {
    if has_prefix(host, "www.") {
        crate::import::foundation::characters(host).get(4..).unwrap_or_default().concat()
    } else {
        host.to_owned()
    }
}

fn trim_dots(text: &str) -> &str {
    text.trim_matches('.')
}

fn trim_slashes(text: &str) -> &str {
    text.trim_matches('/')
}

fn site_contains(pattern: &str, link: &Link) -> bool {
    let mut pattern = pattern.to_owned();
    for scheme in ["https://", "http://"] {
        if has_prefix(&pattern, scheme) {
            pattern = crate::import::foundation::characters(&pattern).get(scheme.len()..).unwrap_or_default().concat();
        }
    }
    let characters = crate::import::foundation::characters(&pattern);
    let slash = characters.iter().position(|character| *character == "/").unwrap_or(characters.len());
    let site = without_www(&characters[..slash].concat());
    let path = trim_slashes(&characters[slash..].concat()).to_owned();
    let Some(host) = link.host.as_ref().map(|host| trim_dots(&lowercased(host)).to_owned()) else {
        return false;
    };
    if site.is_empty() {
        return false;
    }
    let mut host = without_www(&host);
    if contains(&site, ":") {
        let default_port = match link.scheme.as_deref().map(lowercased).as_deref() {
            Some("http") => Some(80),
            Some("https") => Some(443),
            _ => None,
        };
        let Some(port) = link.port.or(default_port) else {
            return false;
        };
        host = format!("{host}:{port}");
    }
    if !same(&host, &site) && !has_suffix(&host, &format!(".{site}")) {
        return false;
    }
    if path.is_empty() {
        return true;
    }
    let link_path = lowercased(&link.path);
    let link_path = trim_slashes(&link_path);
    same(link_path, &path) || has_prefix(link_path, &format!("{path}/"))
}

fn matches(rule: &CoreLinkRouteRule, link: &Link) -> bool {
    let pattern = lowercased(trim(&rule.pattern));
    if pattern.is_empty() {
        return false;
    }
    match rule.kind {
        CoreLinkRouteMatch::Contains => {
            let decoded = percent_decode(&link.address, &[]).unwrap_or_else(|| link.address.clone());
            [&link.address, &decoded].iter().any(|address| contains(&lowercased(address), &pattern))
        }
        CoreLinkRouteMatch::Site => site_contains(&pattern, link),
    }
}

/// The place of the first rule for a web link; other schemes keep their usual handling.
#[uniffi::export(name = "core_link_route")]
pub fn link_route(url: String, rules: Vec<CoreLinkRouteRule>) -> Option<u32> {
    let link = Link::new(&url)?;
    let scheme = lowercased(link.scheme.as_deref().unwrap_or_default());
    if scheme != "http" && scheme != "https" {
        return None;
    }
    rules.iter().position(|rule| matches(rule, &link)).map(|index| index as u32)
}

/// Whether the rule matches the link, whatever its scheme.
#[uniffi::export(name = "core_link_route_matches")]
pub fn link_route_matches(url: String, rule: CoreLinkRouteRule) -> bool {
    Link::new(&url).is_some_and(|link| matches(&rule, &link))
}

/// Second levels a two-letter country domain commonly keeps: `bbc.co.uk`.
const COUNTRY_SECOND_LEVELS: [&str; 9] = ["ac", "co", "com", "edu", "gov", "ne", "net", "or", "org"];

/// `Int(text) != nil`: an optional sign, then decimal digits that fit.
fn is_int(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit()) && text.parse::<i64>().is_ok()
}

fn site(address: &str) -> Option<String> {
    let link = Link::new(address)?;
    let host = trim_dots(&lowercased(link.host.as_deref()?)).to_owned();
    if host.is_empty() {
        return None;
    }
    let characters = crate::import::foundation::characters(&host);
    let labels: Vec<String> = characters
        .split(|character| *character == ".")
        .filter(|label| !label.is_empty())
        .map(<[&str]>::concat)
        .collect();
    // An IP address is its own site.
    if contains(&host, ":") || labels.iter().all(|label| is_int(label)) {
        return Some(host);
    }
    let keeps_three = labels.len() >= 3
        && crate::import::foundation::characters(&labels[labels.len() - 1]).len() == 2
        && COUNTRY_SECOND_LEVELS.iter().any(|level| same(level, &labels[labels.len() - 2]));
    Some(labels[labels.len().saturating_sub(if keeps_three { 3 } else { 2 })..].join("."))
}

/// Whether two web addresses belong to one site: the same registrable domain, such as `mail.google.com` and
/// `docs.google.com`. Without the public suffix list, a two-letter country domain keeps its common second
/// level (`bbc.co.uk`).
#[uniffi::export(name = "core_is_same_site")]
pub fn is_same_site(first: String, second: String) -> bool {
    match (site(&first), site(&second)) {
        (Some(first), Some(second)) => same(&first, &second),
        _ => false,
    }
}

/// Whether a link clicked in a pinned tab or a Favorite opens in Peek, as the setting for links to other sites asks
/// (`peeksNavigation`): a web page going to another site than the one it shows and the tab's pinned one, so a link
/// back home stays in the tab.
pub fn peeks_link_from_pinned_tab(current: &str, target: &str, pinned: Option<&str>) -> bool {
    let web = |url: &str| {
        let lower = url.trim_start().to_ascii_lowercase();
        lower.starts_with("http://") || lower.starts_with("https://")
    };
    web(current)
        && web(target)
        && !is_same_site(current.to_owned(), target.to_owned())
        && !pinned.is_some_and(|pinned| is_same_site(pinned.to_owned(), target.to_owned()))
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    /// The Swift router's answers for made-up links and rules (`tests/fixtures/link-route-cases.json.gz`). The
    /// links arrive as Swift's `URL(string:)` spelled them.
    #[test]
    fn routes_match_the_swift_router() {
        let path = crate::manifest_dir().join("tests/fixtures/link-route-cases.json.gz");
        let mut compressed = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut compressed).unwrap();
        let fixture: Value = serde_json::from_str(&compressed).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let urls: Vec<String> =
                want["urls"].as_array().unwrap().iter().map(|url| url.as_str().unwrap().to_owned()).collect();
            let rules: Vec<CoreLinkRouteRule> = case["rules"]
                .as_array()
                .unwrap()
                .iter()
                .map(|rule| CoreLinkRouteRule {
                    kind: if rule["kind"] == "site" { CoreLinkRouteMatch::Site } else { CoreLinkRouteMatch::Contains },
                    pattern: rule["pattern"].as_str().unwrap().to_owned(),
                })
                .collect();
            let got = json!({
                "urls": urls,
                "routes": urls.iter().map(|url| link_route(url.clone(), rules.clone())).collect::<Vec<_>>(),
                "matches": urls.iter().map(|url| rules.iter().map(|rule| link_route_matches(url.clone(), rule.clone())).collect::<Vec<_>>()).collect::<Vec<_>>(),
                "sameSite": (0..urls.len()).map(|index| is_same_site(urls[index].clone(), urls[(index + 1) % urls.len()].clone())).collect::<Vec<_>>(),
            });
            for field in ["routes", "matches", "sameSite"] {
                if got[field] != want[field] {
                    failures.push(format!(
                        "case {number} {field}: {} != {} for {}",
                        got[field],
                        want[field],
                        json!(urls)
                    ));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(10)].join("\n")
        );
    }

    #[test]
    fn links_from_pinned_tabs_to_other_sites_peek() {
        let peeks = super::peeks_link_from_pinned_tab;
        assert!(peeks("https://mail.google.com/inbox", "https://example.com/", None));
        assert!(!peeks("https://mail.google.com/inbox", "https://docs.google.com/a", None));
        assert!(!peeks("https://example.com/away", "https://mail.google.com/", Some("https://mail.google.com/")));
        assert!(!peeks("about:blank", "https://example.com/", None));
        assert!(!peeks("https://example.com/", "mailto:a@example.com", None));
    }
}
