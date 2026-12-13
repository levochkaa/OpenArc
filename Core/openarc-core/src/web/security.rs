//! How the address shows a page's connection: secure, not secure, or dangerous.

/// What the lock beside an address says about the page's connection.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, uniffi::Enum)]
pub enum CorePageSecurity {
    /// No confirmed connection (including internal pages, files and pending HTTPS loads): no lock.
    #[default]
    None,
    /// https with a valid certificate and only secure content.
    Secure,
    /// Plain http, or https that loaded insecure passive content: a neutral "Not Secure".
    NotSecure,
    /// A certificate error (the warning page, or the page after the person went on anyway), insecure active
    /// content, or a page the engine flags as dangerous: a red "Not Secure" with a crossed lock.
    Dangerous,
}

/// The engines' security levels, as Chromium numbers them (`security_state::SecurityLevel`); WebKit's page reports
/// the same numbers.
pub const ENGINE_SECURITY_NONE: i32 = 0;
pub const ENGINE_SECURITY_SECURE: i32 = 3;
pub const ENGINE_SECURITY_DANGEROUS: i32 = 5;
pub const ENGINE_SECURITY_WARNING: i32 = 6;

/// Only an engine's positive verdict can establish that an HTTPS connection is secure. An unavailable or
/// unrecognized level leaves the lock hidden. A plain HTTP address is always at least insecure.
#[uniffi::export(name = "core_page_security")]
pub fn page_security(url: String, engine_level: Option<i32>) -> CorePageSecurity {
    let scheme = url.split_once(':').map(|(scheme, _)| scheme.to_ascii_lowercase()).unwrap_or_default();
    let https = scheme == "https";
    if !https && scheme != "http" {
        return CorePageSecurity::None;
    }
    match engine_level {
        Some(ENGINE_SECURITY_DANGEROUS) => CorePageSecurity::Dangerous,
        Some(ENGINE_SECURITY_WARNING) => CorePageSecurity::NotSecure,
        Some(ENGINE_SECURITY_SECURE) if https => CorePageSecurity::Secure,
        _ if https => CorePageSecurity::None,
        _ => CorePageSecurity::NotSecure,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn https_needs_positive_confirmation_from_the_engine() {
        for level in [None, Some(-1), Some(0), Some(42)] {
            assert_eq!(page_security("https://a.com/".into(), level), CorePageSecurity::None, "{level:?}");
        }
    }

    #[test]
    fn a_lock_requires_both_https_and_a_secure_verdict() {
        assert_eq!(page_security("https://a.com/".into(), Some(3)), CorePageSecurity::Secure);
        assert_eq!(page_security("https://a.com/".into(), Some(5)), CorePageSecurity::Dangerous);
        assert_eq!(page_security("http://a.com/".into(), Some(5)), CorePageSecurity::Dangerous);
        assert_eq!(page_security("https://a.com/".into(), Some(6)), CorePageSecurity::NotSecure);
        assert_eq!(page_security("http://a.com/".into(), Some(6)), CorePageSecurity::NotSecure);
        assert_eq!(page_security("http://a.com/".into(), Some(0)), CorePageSecurity::NotSecure);
        assert_eq!(page_security("HTTPS://a.com/".into(), Some(3)), CorePageSecurity::Secure);
        assert_eq!(page_security("http://a.com/".into(), Some(3)), CorePageSecurity::NotSecure);
        assert_eq!(page_security("http://a.com/".into(), None), CorePageSecurity::NotSecure);
        assert_eq!(page_security("openarc://settings".into(), Some(3)), CorePageSecurity::None);
        assert_eq!(page_security("about:blank".into(), None), CorePageSecurity::None);
        assert_eq!(page_security(String::new(), None), CorePageSecurity::None);
    }
}
