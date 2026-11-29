//! Which of a profile's Chromium cookies go along when a page moves to WebKit: those of the page's registrable
//! domain, of the domains its site signs in on, and of sign-in pages the tab passed through. Chromium and WebKit
//! keep separate stores, so a page that moves would otherwise lose the site's sign-in. The platform reads and
//! writes the stores, and keeps out the cookies WebKit's store already has.

use std::collections::HashSet;

use crate::import::foundation::lowercased;
use crate::sync::text::{canonical, has_prefix, has_suffix, same};

/// Seconds from 1601-01-01, Chromium's epoch, to 1970-01-01.
const WINDOWS_EPOCH_OFFSET: f64 = 11_644_473_600.0;

/// Sites that sign in on another registrable domain, by the page's domain.
const SIGN_IN_DOMAINS: &[(&str, &[&str])] =
    &[("primevideo.com", &["amazon.com"]), ("max.com", &["hbomax.com"]), ("hbomax.com", &["max.com"])];

const SIGN_IN_HOST_LABELS: &[&str] =
    &["account", "accounts", "auth", "id", "identity", "idp", "login", "signin", "sso"];
const SIGN_IN_PATH_COMPONENTS: &[&str] = &["auth", "oauth", "oauth2", "sso", "authorize"];

/// An http or https address's lowercased host and percent-encoded path, as `URL(string:)` reads them.
fn web_url(text: &str) -> Option<(Option<String>, String)> {
    let (scheme, host, path) = crate::web_apps::url_parts(text)?;
    matches!(scheme.as_deref(), Some("http" | "https")).then(|| (host.map(|host| lowercased(&host)), path))
}

fn registrable_domain(host: Option<&str>) -> Option<String> {
    let host = host.filter(|host| !host.is_empty())?;
    Some(crate::web::domain::registrable_domain(host.to_owned()))
}

/// Account pages: a host such as `accounts.` or `login.`, or a path such as `/signin` or `/oauth`.
fn is_sign_in(host: Option<&str>, path: &str) -> bool {
    let Some(host) = host else { return false };
    if host
        .split('.')
        .find(|label| !label.is_empty())
        .is_some_and(|label| SIGN_IN_HOST_LABELS.iter().any(|known| same(label, known)))
    {
        return true;
    }
    // `URL.pathComponents`: split at the path's own slashes, then each part decoded.
    path.split('/').filter(|component| !component.is_empty()).any(|component| {
        let decoded = crate::web::components::percent_decode(component, &[]).unwrap_or_else(|| component.to_owned());
        let component = lowercased(&decoded);
        SIGN_IN_PATH_COMPONENTS.iter().any(|known| same(&component, known))
            || ["signin", "login", "sign-in"].iter().any(|prefix| has_prefix(&component, prefix))
    })
}

/// The hosts whose cookies a page takes along, before they become registrable domains.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreCookieTransferHosts {
    /// The page's host, lowercased; it may be empty.
    pub page: String,
    /// The hosts of sign-in pages the tab passed through, in order.
    pub sign_in: Vec<String>,
}

/// The page's host and those of the sign-in pages in its history: account hosts such as `accounts.` or `login.`,
/// or paths such as `/signin` or `/oauth`. `None` for a page that is not on the web.
#[uniffi::export(name = "core_cookie_transfer_hosts")]
pub fn transfer_hosts(page_url: String, history: Vec<String>) -> Option<CoreCookieTransferHosts> {
    let (page, _) = web_url(&page_url)?;
    let sign_in = history
        .iter()
        .filter_map(|url| web_url(url))
        .filter(|(host, path)| is_sign_in(host.as_deref(), path))
        .filter_map(|(host, _)| host.filter(|host| !host.is_empty()))
        .collect();
    Some(CoreCookieTransferHosts { page: page.unwrap_or_default(), sign_in })
}

/// The registrable domains to take cookies of: the page's, the domains its site signs in on, and the sign-in
/// pages', each once.
#[uniffi::export(name = "core_cookie_transfer_domains_of")]
pub fn transfer_domains_of(page_domain: String, sign_in_domains: Vec<String>) -> Vec<String> {
    let mut domains = vec![page_domain.clone()];
    if let Some((_, others)) = SIGN_IN_DOMAINS.iter().find(|(domain, _)| same(domain, &page_domain)) {
        domains.extend(others.iter().map(|domain| (*domain).to_owned()));
    }
    domains.extend(sign_in_domains);
    let mut seen = HashSet::new();
    domains.into_iter().filter(|domain| seen.insert(canonical(domain).into_owned())).collect()
}

/// The page's registrable domain, the domains its site signs in on, and those of sign-in pages this tab passed
/// through, such as an account host the site redirected to and back; each once. Hosts map to registrable domains
/// by the Public Suffix List.
#[uniffi::export(name = "core_cookie_transfer_domains")]
pub fn transfer_domains(page_url: String, history: Vec<String>) -> Vec<String> {
    let Some(hosts) = transfer_hosts(page_url, history) else { return Vec::new() };
    let Some(page_domain) = registrable_domain(Some(&hosts.page)) else { return Vec::new() };
    transfer_domains_of(page_domain, hosts.sign_in.iter().filter_map(|host| registrable_domain(Some(host))).collect())
}

/// A cookie for one of the domains or a subdomain of one; a leading dot marks a domain cookie.
#[uniffi::export(name = "core_cookie_domain_matches")]
pub fn cookie_domain_matches(cookie_domain: String, domains: Vec<String>) -> bool {
    matches_domains(&cookie_domain, &domains)
}

fn matches_domains(cookie_domain: &str, domains: &[String]) -> bool {
    let host = lowercased(cookie_domain);
    // `hasPrefix(".")` then `removeFirst()`: only a dot that is a character of its own.
    let host = if has_prefix(&host, ".") { &host[1..] } else { &host };
    !host.is_empty() && domains.iter().any(|domain| same(host, domain) || has_suffix(host, &format!(".{domain}")))
}

/// The positions of the cookie domains that match one of the domains, as `core_cookie_domain_matches` decides.
#[uniffi::export(name = "core_cookie_domains_matching")]
pub fn cookie_domains_matching(cookie_domains: Vec<String>, domains: Vec<String>) -> Vec<u32> {
    (0..cookie_domains.len() as u32)
        .filter(|&index| matches_domains(&cookie_domains[index as usize], &domains))
        .collect()
}

/// A Chromium expiry, microseconds since 1601, as seconds since 1970.
#[uniffi::export(name = "core_chromium_cookie_expiry")]
pub fn chromium_cookie_expiry(expires: i64) -> f64 {
    expires as f64 / 1_000_000.0 - WINDOWS_EPOCH_OFFSET
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    /// `BrowserEngineCookieTransfer`'s answers (`tests/fixtures/engine-cookie-cases.json.gz`);
    /// `OPENARC_ENGINE_COOKIE_FIXTURE` names a larger file.
    #[test]
    fn answers_match_the_swift_transfer() {
        let path = std::env::var("OPENARC_ENGINE_COOKIE_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/engine-cookie-cases.json.gz"), Into::into);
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
            let domains = transfer_domains(case["page"].as_str().unwrap().to_owned(), strings(&case["history"]));
            let got = json!({
                "domains": domains,
                "matches": strings(&case["probes"]).into_iter().map(|probe| cookie_domain_matches(probe, domains.clone())).collect::<Vec<_>>(),
            });
            if got["domains"] != want["domains"] || got["matches"] != want["matches"] {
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
