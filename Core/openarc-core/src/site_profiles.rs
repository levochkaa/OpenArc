//! The profile each site's links open in. Moving a small window's page to another profile remembers that profile
//! for the page's site, so the next link to the site opens there too. The platform stores the choices as a JSON
//! object, by host without `www.`: `{"github.com": "Profile 2"}`. A choice counts for the site's subdomains as well,
//! unless one of them has its own.

use serde_json::{Map, Value};

use crate::site_controls::dark_mode_host;

fn object(stored: Option<&str>) -> Map<String, Value> {
    stored
        .and_then(|text| serde_json::from_str::<Value>(text).ok())
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

/// The host a web address's choice is kept under; none for other addresses.
fn site_host(url: &str) -> Option<String> {
    let scheme = crate::web::components::UrlComponents::parse(url)?.scheme()?.to_lowercase();
    if scheme != "http" && scheme != "https" {
        return None;
    }
    dark_mode_host(url).map(|host| host.trim_end_matches('.').to_owned()).filter(|host| !host.is_empty())
}

/// The profile remembered for the site of `url`, its own host's first, then its parent domains'; only one of
/// `profiles`, so a deleted profile's choice is ignored.
#[uniffi::export(name = "core_site_profile_for_url")]
pub fn profile_for_url(stored: Option<String>, url: String, profiles: Vec<String>) -> Option<String> {
    let all = object(stored.as_deref());
    let host = site_host(&url)?;
    let domain = crate::web::domain::registrable_domain(host.clone());
    let mut candidate = host.as_str();
    loop {
        if let Some(profile) = all.get(candidate).and_then(Value::as_str)
            && profiles.iter().any(|known| known == profile)
        {
            return Some(profile.to_owned());
        }
        // Never cross a public or private suffix, or treat IP address components as parent sites.
        if candidate == domain {
            return None;
        }
        candidate = candidate.split_once('.')?.1;
    }
}

/// The stored object with `profile` remembered for the site of `url`.
#[uniffi::export(name = "core_site_profile_remember")]
pub fn remember(stored: Option<String>, url: String, profile: String) -> String {
    let mut all = object(stored.as_deref());
    if let Some(host) = site_host(&url) {
        all.insert(host, Value::String(profile));
    }
    Value::Object(all).to_string()
}

/// The stored object without the choices of a deleted profile.
#[uniffi::export(name = "core_site_profile_forget_profile")]
pub fn forget_profile(stored: Option<String>, profile: String) -> String {
    let mut all = object(stored.as_deref());
    all.retain(|_, value| value.as_str() != Some(profile.as_str()));
    Value::Object(all).to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn profiles() -> Vec<String> {
        vec!["Default".into(), "Profile 2".into()]
    }

    #[test]
    fn a_site_opens_in_the_profile_its_page_moved_to() {
        let stored = remember(None, "https://www.github.com/a/b".into(), "Profile 2".into());
        assert_eq!(
            profile_for_url(Some(stored.clone()), "https://github.com/x".into(), profiles()).as_deref(),
            Some("Profile 2")
        );
        assert_eq!(
            profile_for_url(Some(stored.clone()), "https://gist.github.com/y".into(), profiles()).as_deref(),
            Some("Profile 2")
        );
        assert_eq!(profile_for_url(Some(stored.clone()), "https://example.com".into(), profiles()), None);
        assert_eq!(profile_for_url(Some(stored), "file:///tmp/a.html".into(), profiles()), None);
    }

    #[test]
    fn a_subdomain_keeps_its_own_choice() {
        let stored = remember(None, "https://github.com".into(), "Profile 2".into());
        let stored = remember(Some(stored), "https://gist.github.com".into(), "Default".into());
        assert_eq!(
            profile_for_url(Some(stored.clone()), "https://gist.github.com/1".into(), profiles()).as_deref(),
            Some("Default")
        );
        assert_eq!(
            profile_for_url(Some(stored), "https://api.github.com".into(), profiles()).as_deref(),
            Some("Profile 2")
        );
    }

    #[test]
    fn a_deleted_profile_is_not_remembered() {
        let stored = remember(None, "https://github.com".into(), "Profile 3".into());
        assert_eq!(profile_for_url(Some(stored.clone()), "https://github.com".into(), profiles()), None);
        let stored = forget_profile(Some(stored), "Profile 3".into());
        assert_eq!(stored, "{}");
    }

    #[test]
    fn unrelated_sites_do_not_inherit_a_shared_suffix_or_an_ip_tail() {
        for (base, other) in [("github.io", "someone.github.io"), ("co.uk", "foo.co.uk"), ("0.1", "127.0.0.1")] {
            let stored = remember(None, format!("https://{base}"), "Profile 2".into());
            assert_eq!(profile_for_url(Some(stored), format!("https://{other}"), profiles()), None, "{other}");
        }
    }
}
