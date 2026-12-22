//! 1Password's saved sign-ins for `openarc signin` and `openarc logins`: reading what its command line (`op`) prints
//! and deciding which sign-ins a page may get. The shell runs `op` (`Desktop/openarc-shell/src/one_password.rs`).

use serde_json::Value;

use crate::{import::password_origin, web::domain::parse_host};

/// A login item, without its password.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OnePasswordLogin {
    pub id: String,
    pub vault: String,
    pub vault_name: String,
    pub title: String,
    pub username: String,
    /// The item's websites as the person typed them, with or without a scheme.
    pub sites: Vec<String>,
}

fn text(value: &Value, key: &str) -> String {
    value.get(key).and_then(Value::as_str).unwrap_or_default().to_owned()
}

/// The accounts `op account list --format json` names, by the id `--account` takes.
pub fn accounts(json: &str) -> Vec<String> {
    let listed: Vec<Value> = serde_json::from_str(json).unwrap_or_default();
    listed.iter().map(|account| text(account, "account_uuid")).filter(|id| !id.is_empty()).collect()
}

/// The items `op item list --categories Login --format json` prints; `None` when the text is not that.
pub fn logins(json: &str) -> Option<Vec<OnePasswordLogin>> {
    let items: Vec<Value> = serde_json::from_str(json).ok()?;
    Some(
        items
            .iter()
            .filter_map(|item| {
                let vault = item.get("vault")?;
                let username = text(item, "additional_information");
                let login = OnePasswordLogin {
                    id: text(item, "id"),
                    vault: text(vault, "id"),
                    vault_name: text(vault, "name"),
                    title: text(item, "title"),
                    // `op` writes a dash for an item without a username.
                    username: if username == "\u{2014}" { String::new() } else { username },
                    sites: item
                        .get("urls")
                        .and_then(Value::as_array)
                        .into_iter()
                        .flatten()
                        .map(|url| text(url, "href"))
                        .filter(|site| !site.is_empty())
                        .collect(),
                };
                (!login.id.is_empty() && !login.vault.is_empty()).then_some(login)
            })
            .collect(),
    )
}

/// The username and password in `op item get --format json --reveal`; `None` without a password.
pub fn secret(json: &str) -> Option<(String, String)> {
    let item: Value = serde_json::from_str(json).ok()?;
    let fields = item.get("fields")?.as_array()?;
    let field =
        |purpose: &str| fields.iter().find(|field| text(field, "purpose") == purpose).map(|field| text(field, "value"));
    let password = field("PASSWORD").filter(|password| !password.is_empty())?;
    Some((field("USERNAME").unwrap_or_default(), password))
}

/// How a saved website covers a page, the closest first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
enum Cover {
    Host,
    Subdomain,
}

/// An origin's scheme, host without `www.`, and port when it is not the scheme's own.
fn parts(origin: &str) -> Option<(&str, &str, Option<&str>)> {
    let (scheme, authority) = origin.split_once("://")?;
    let (host, port) = match authority.rsplit_once(':') {
        Some((host, port)) if !port.is_empty() && port.bytes().all(|byte| byte.is_ascii_digit()) => (host, Some(port)),
        _ => (authority, None),
    };
    let port = port.filter(|port| *port != if scheme == "https" { "443" } else { "80" });
    Some((scheme, host.strip_prefix("www.").unwrap_or(host), port))
}

/// Whether the website saved in an item covers the page at `origin`: the same host, or one below it when the saved
/// one is a site's own domain or below that (`example.com` covers `login.example.com`, never the other way round, and
/// `co.uk` covers nothing below it). The port must be the same. A page without TLS needs a website saved as `http://`
/// or this computer's own host.
fn cover(site: &str, origin: &str) -> Option<Cover> {
    let typed_scheme = site.contains("://");
    let saved = password_origin(&if typed_scheme { site.to_owned() } else { format!("https://{site}") })?;
    let (saved_scheme, saved_host, saved_port) = parts(&saved)?;
    let (scheme, host, port) = parts(origin)?;
    if saved_port != port {
        return None;
    }
    let same_host = saved_host == host;
    if scheme != "https" {
        let own = matches!(host, "localhost" | "127.0.0.1" | "[::1]");
        let plain = typed_scheme && saved_scheme == "http";
        return (same_host && (plain || (own && !typed_scheme))).then_some(Cover::Host);
    }
    if same_host {
        return Some(Cover::Host);
    }
    let below = host.strip_suffix(saved_host).is_some_and(|rest| rest.ends_with('.'));
    let own_domain = parse_host(saved_host.to_owned()).is_some_and(|parsed| parsed.registrable_domain.is_some());
    (below && own_domain).then_some(Cover::Subdomain)
}

/// The sign-ins the page at `origin` may get: those saved for its very host, else those saved for a domain above it.
/// `wanted` is a username, or an item's id where two items share one.
pub fn matching(logins: Vec<OnePasswordLogin>, origin: &str, wanted: Option<&str>) -> Vec<OnePasswordLogin> {
    let covered: Vec<(Cover, OnePasswordLogin)> = logins
        .into_iter()
        .filter(|login| wanted.is_none_or(|name| login.username == name || login.id == name))
        .filter_map(|login| Some((login.sites.iter().filter_map(|site| cover(site, origin)).min()?, login)))
        .collect();
    let closest = covered.iter().map(|(cover, _)| *cover).min();
    covered.into_iter().filter(|(cover, _)| Some(*cover) == closest).map(|(_, login)| login).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    const LIST: &str = r#"[
        {"id":"one","title":"Example","vault":{"id":"v1","name":"Personal"},"category":"LOGIN",
         "additional_information":"ada","urls":[{"primary":true,"href":"https://example.com/login"}]},
        {"id":"two","title":"Example admin","vault":{"id":"v2","name":"Work"},"category":"LOGIN",
         "additional_information":"root","urls":[{"href":"admin.example.com"}]},
        {"id":"three","title":"No site","vault":{"id":"v1","name":"Personal"},"additional_information":"—"}
    ]"#;

    fn ids(origin: &str, wanted: Option<&str>) -> Vec<String> {
        matching(logins(LIST).unwrap(), origin, wanted).into_iter().map(|login| login.id).collect()
    }

    #[test]
    fn reads_the_items_op_lists() {
        let items = logins(LIST).unwrap();
        assert_eq!(items.len(), 3);
        assert_eq!((items[0].username.as_str(), items[0].vault_name.as_str()), ("ada", "Personal"));
        assert_eq!(items[0].sites, ["https://example.com/login"]);
        assert_eq!((items[2].username.as_str(), items[2].sites.len()), ("", 0));
        assert_eq!(logins("not json"), None);
        assert_eq!(accounts(r#"[{"account_uuid":"A","email":"a@example.com"},{}]"#), ["A"]);
        assert!(accounts("").is_empty());
    }

    #[test]
    fn a_page_gets_the_closest_sign_ins() {
        assert_eq!(ids("https://example.com", None), ["one"]);
        assert_eq!(ids("https://www.example.com", None), ["one"]);
        // Its own host's item wins over the one for the domain above.
        assert_eq!(ids("https://admin.example.com", None), ["two"]);
        assert_eq!(ids("https://admin.example.com", Some("ada")), ["one"]);
        assert_eq!(ids("https://login.example.com", None), ["one"]);
        assert_eq!(ids("https://example.com", Some("one")), ["one"]);
        assert!(ids("https://example.com", Some("root")).is_empty());
    }

    #[test]
    fn other_sites_get_nothing() {
        for origin in [
            "https://example.com.evil.test",
            "https://notexample.com",
            "https://example.com:8443",
            "http://example.com",
            "https://com",
            "file:///tmp/page.html",
        ] {
            assert!(ids(origin, None).is_empty(), "{origin}");
        }
        assert_eq!(cover("login.example.com", "https://example.com"), None);
        assert_eq!(cover("login.example.com", "https://other.example.com"), None);
        // Nobody owns everything below a public suffix, an address or a bare name.
        assert_eq!(cover("co.uk", "https://bank.co.uk"), None);
        assert_eq!(cover("github.io", "https://someone.github.io"), None);
        assert_eq!(cover("https://10.0.0.1", "https://9.10.0.0.1"), None);
        assert_eq!(cover("localhost", "https://app.localhost"), None);
    }

    #[test]
    fn plain_http_needs_a_site_saved_that_way() {
        assert_eq!(cover("http://router.test", "http://router.test"), Some(Cover::Host));
        assert_eq!(cover("http://router.test", "https://router.test"), Some(Cover::Host));
        assert_eq!(cover("http://router.test", "http://sub.router.test"), None);
        assert_eq!(cover("router.test", "http://router.test"), None);
        assert_eq!(cover("https://localhost:3000", "http://localhost:3000"), None);
        assert_eq!(cover("localhost:3000", "http://localhost:3000"), Some(Cover::Host));
        assert_eq!(cover("localhost:3000", "http://localhost:4000"), None);
        assert_eq!(cover("https://example.com:443", "https://example.com"), Some(Cover::Host));
    }

    #[test]
    fn reads_the_password_by_purpose() {
        let item = r#"{"fields":[
            {"id":"username","type":"STRING","purpose":"USERNAME","label":"Имя","value":"ada"},
            {"id":"x","type":"CONCEALED","label":"password","value":"old"},
            {"id":"password","type":"CONCEALED","purpose":"PASSWORD","label":"Пароль","value":"p \"q\""}]}"#;
        assert_eq!(secret(item), Some(("ada".to_owned(), "p \"q\"".to_owned())));
        assert_eq!(secret(r#"{"fields":[{"purpose":"PASSWORD","value":""}]}"#), None);
        assert_eq!(secret("{}"), None);
    }
}
