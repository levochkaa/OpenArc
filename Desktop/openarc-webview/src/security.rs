//! Connection levels from the engines, numbered as in openarc_core::web::security.

use crate::{PageEvent, PageId};

pub const NONE: i32 = 0;
pub const SECURE: i32 = 3;
pub const DANGEROUS: i32 = 5;
pub const WARNING: i32 = 6;

pub fn event(page: PageId, url: &str, verdict: i32) -> PageEvent {
    let level = match url.split_once(':').map(|(scheme, _)| scheme) {
        Some(scheme) if scheme.eq_ignore_ascii_case("https") => verdict,
        Some(scheme) if scheme.eq_ignore_ascii_case("http") && verdict == DANGEROUS => DANGEROUS,
        Some(scheme) if scheme.eq_ignore_ascii_case("http") => WARNING,
        _ => NONE,
    };
    PageEvent::SecurityChanged { page, url: url.to_owned(), level }
}

// Both URLs are serialized by the engine. A history API change can alter the path but never the origin.
fn same_https_origin(url: &str, other: &str) -> bool {
    fn authority(url: &str) -> Option<&str> {
        let (scheme, rest) = url.split_once("://")?;
        let authority = rest.split(['/', '?', '#']).next()?;
        (scheme.eq_ignore_ascii_case("https") && !authority.is_empty()).then_some(authority)
    }
    authority(url).is_some_and(|host| Some(host) == authority(other))
}

#[cfg(any(openarc_webview_gtk, test))]
pub fn gtk_level(
    url: &str,
    resource: &str,
    certificate: bool,
    errors: bool,
    ran_insecure: bool,
    displayed_insecure: bool,
) -> i32 {
    if errors || ran_insecure {
        DANGEROUS
    } else if displayed_insecure {
        WARNING
    } else if certificate && same_https_origin(url, resource) {
        SECURE
    } else {
        NONE
    }
}

#[cfg(any(windows, test))]
#[derive(Default, PartialEq)]
enum Phase {
    #[default]
    Idle,
    Loading(u64),
    // Security.visibleSecurityStateChanged carries neither a URL nor a navigation id. Ignore it until the
    // previous stream has been disabled and we have asked for a fresh snapshot of this completed navigation.
    Disabling(u64),
    Watching,
}

#[cfg(any(windows, test))]
#[derive(Default)]
pub struct EdgeSecurity {
    phase: Phase,
    url: String,
    level: i32,
    pub certificates: Vec<Vec<u8>>,
}

#[cfg(any(windows, test))]
impl EdgeSecurity {
    pub fn start(&mut self, navigation: Option<u64>, url: String) {
        let phase = navigation.map(Phase::Loading).unwrap_or_default();
        *self = Self { phase, url, ..Self::default() };
    }

    pub fn source_changed(&mut self, url: String, new_document: bool) {
        if new_document || !same_https_origin(&self.url, &url) {
            if !matches!(self.phase, Phase::Loading(_)) {
                self.phase = Phase::Idle;
            }
            self.level = NONE;
            self.certificates.clear();
        }
        self.url = url;
    }

    pub fn event(&self, page: PageId) -> PageEvent {
        event(page, &self.url, self.level)
    }

    pub fn complete(&mut self, navigation: u64, source: &str, success: bool, certificate_error: bool) -> bool {
        if self.phase != Phase::Loading(navigation) {
            return false;
        }
        if !success || certificate_error || self.url != source || source.is_empty() {
            self.phase = Phase::Idle;
            self.certificates.clear();
            self.level = if certificate_error { DANGEROUS } else { NONE };
            return false;
        }
        self.phase = Phase::Disabling(navigation);
        true
    }

    pub fn watch(&mut self, navigation: u64, source: &str) -> bool {
        if self.phase != Phase::Disabling(navigation) || self.url != source {
            return false;
        }
        self.phase = Phase::Watching;
        true
    }

    pub fn update(&mut self, source: &str, json: &str) -> bool {
        if self.phase != Phase::Watching || self.url != source {
            return false;
        }
        let value: serde_json::Value = serde_json::from_str(json).unwrap_or_default();
        let state = &value["visibleSecurityState"];
        let certificate = &state["certificateSecurityState"];
        self.certificates = certificate["certificate"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(|entry| entry.as_str().and_then(crate::base64_decode))
            .collect();
        self.level = match state["securityState"].as_str() {
            _ if certificate["certificateNetworkError"].as_str().is_some_and(|error| !error.is_empty()) => DANGEROUS,
            Some("insecure-broken") => DANGEROUS,
            Some("insecure") => WARNING,
            Some("secure") => SECURE,
            _ => NONE,
        };
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    const URL: &str = "https://example.test/";
    const OTHER: &str = "https://other.test/";
    const SECURE_STATE: &str = r#"{"visibleSecurityState":{"securityState":"secure","certificateSecurityState":{"certificate":["Zm9v","YmFy"]}}}"#;

    fn expected(url: &str, level: i32) -> PageEvent {
        PageEvent::SecurityChanged { page: 7, url: url.into(), level }
    }

    #[test]
    fn only_https_can_show_a_lock() {
        assert_eq!(event(7, URL, NONE), expected(URL, 0));
        assert_eq!(event(7, URL, SECURE), expected(URL, 3));
        assert_eq!(event(7, URL, DANGEROUS), expected(URL, 5));
        assert_eq!(event(7, URL, WARNING), expected(URL, 6));
        let http = "HTTP://example.test/";
        assert_eq!(event(7, http, NONE), expected(http, 6));
        assert_eq!(event(7, http, SECURE), expected(http, 6));
        assert_eq!(event(7, http, DANGEROUS), expected(http, 5));
        for url in ["", "openarc://settings", "about:blank", "view-source:https://example.test/"] {
            assert_eq!(event(7, url, SECURE), expected(url, 0));
        }
    }

    #[test]
    fn gtk_requires_the_main_resources_certificate_and_no_errors_or_mixed_content() {
        assert_eq!(gtk_level(URL, URL, true, false, false, false), SECURE);
        assert_eq!(gtk_level(URL, URL, false, false, false, false), NONE);
        assert_eq!(gtk_level(URL, URL, true, true, false, false), DANGEROUS);
        assert_eq!(gtk_level(URL, "", false, true, false, false), DANGEROUS);
        assert_eq!(gtk_level(URL, URL, true, false, false, true), WARNING);
        assert_eq!(gtk_level(URL, URL, true, false, true, true), DANGEROUS);
        assert_eq!(gtk_level("https://example.test/new#x", URL, true, false, false, false), SECURE);
        for resource in ["", OTHER, "http://example.test/", "https://example.test:8443/"] {
            assert_eq!(gtk_level(URL, resource, true, false, false, false), NONE);
        }
    }

    fn watching() -> EdgeSecurity {
        let mut edge = EdgeSecurity::default();
        edge.start(Some(1), URL.into());
        assert!(edge.complete(1, URL, true, false));
        assert!(edge.watch(1, URL));
        assert_eq!(edge.event(7), expected(URL, NONE));
        edge
    }

    #[test]
    fn edge_reads_verdict_and_chain_together_and_drops_them_on_malformed_updates() {
        let mut edge = watching();
        assert!(edge.update(URL, SECURE_STATE));
        assert_eq!(edge.event(7), expected(URL, SECURE));
        assert_eq!(edge.certificates, [b"foo", b"bar"]);
        for (state, level) in
            [("insecure", WARNING), ("insecure-broken", DANGEROUS), ("neutral", NONE), ("unknown", NONE)]
        {
            let json = serde_json::json!({"visibleSecurityState": {"securityState": state}});
            assert!(edge.update(URL, &json.to_string()));
            assert_eq!(edge.event(7), expected(URL, level));
        }
        let error = r#"{"visibleSecurityState":{"securityState":"secure","certificateSecurityState":{"certificateNetworkError":"net::ERR_CERT_DATE_INVALID"}}}"#;
        assert!(edge.update(URL, error));
        assert_eq!(edge.event(7), expected(URL, DANGEROUS));
        assert!(edge.update(URL, SECURE_STATE));
        assert!(edge.update(URL, "{"));
        assert_eq!(edge.event(7), expected(URL, NONE));
        assert!(edge.certificates.is_empty());
    }

    #[test]
    fn edge_ignores_old_completions_and_events_even_when_reloading_the_same_url() {
        let mut edge = watching();
        assert!(edge.update(URL, SECURE_STATE));
        edge.start(Some(2), URL.into());
        assert_eq!(edge.event(7), expected(URL, NONE));
        assert!(edge.certificates.is_empty());
        assert!(!edge.update(URL, SECURE_STATE));
        assert!(!edge.complete(1, URL, true, false));
        assert!(edge.complete(2, URL, true, false));
        assert!(!edge.update(URL, SECURE_STATE));
        edge.start(Some(3), URL.into());
        assert!(!edge.watch(2, URL));
        edge.start(Some(3), OTHER.into());
        assert!(edge.complete(3, OTHER, true, false));
        assert!(edge.watch(3, OTHER));
        assert!(!edge.update(URL, SECURE_STATE));
        assert_eq!(edge.event(7), expected(OTHER, NONE));
        assert!(edge.update(OTHER, SECURE_STATE));
        assert_eq!(edge.event(7), expected(OTHER, SECURE));
    }

    #[test]
    fn edge_does_not_rearm_after_failure_or_a_source_mismatch() {
        for (source, success, tls, level) in
            [(URL, false, false, NONE), (URL, false, true, DANGEROUS), (OTHER, true, false, NONE)]
        {
            let mut edge = EdgeSecurity::default();
            edge.start(Some(2), URL.into());
            assert!(!edge.complete(2, source, success, tls));
            assert!(!edge.watch(2, URL));
            assert!(!edge.update(URL, SECURE_STATE));
            assert_eq!(edge.event(7), expected(URL, level));
        }
    }

    #[test]
    fn edge_preserves_a_verdict_only_for_the_same_document() {
        let mut edge = watching();
        edge.update(URL, SECURE_STATE);
        let path = "https://example.test/path#new";
        edge.source_changed(path.into(), false);
        assert_eq!(edge.event(7), expected(path, SECURE));
        edge.source_changed(OTHER.into(), true);
        assert_eq!(edge.event(7), expected(OTHER, NONE));
        assert!(edge.certificates.is_empty());
        assert!(!edge.update(OTHER, SECURE_STATE));
    }
}
