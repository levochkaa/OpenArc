//! What the address bar does with typed text: open it as an address or search for it.

use super::components::UrlComponents;
use super::domain::parse_host;
use super::internal_urls::canonical_internal_url;
use super::ip::{is_ipv4_address, is_ipv6_address, is_number_rather_than_ipv4};
use super::search_engine::{CoreSearchEngine, search_url};

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreNavigationKind {
    Url,
    Search,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNavigationResolution {
    pub kind: CoreNavigationKind,
    /// The text as typed, trimmed.
    pub display_text: String,
    /// The address to load: the typed address, or the search engine's results page.
    pub resolved_url: String,
}

/// The address to open for typed text, or `None` when the text is blank. Text that is not an address is
/// searched with `search_engine`.
#[uniffi::export(name = "core_resolve_navigation")]
pub fn resolve_navigation(input: String, search_engine: CoreSearchEngine) -> Option<CoreNavigationResolution> {
    let trimmed = super::trimmed(&input);
    if trimmed.is_empty() {
        return None;
    }
    let display_text = trimmed.to_owned();
    if let Some(resolved_url) = resolved_url(trimmed) {
        return Some(CoreNavigationResolution { kind: CoreNavigationKind::Url, display_text, resolved_url });
    }
    Some(CoreNavigationResolution {
        kind: CoreNavigationKind::Search,
        resolved_url: search_url(search_engine, display_text.clone()),
        display_text,
    })
}

/// Hosts that only make sense on this machine or network: localhost, any `.localhost` or `.local` name, and
/// IP addresses.
#[uniffi::export(name = "core_is_local_host")]
pub fn is_local_host(host: String) -> bool {
    let lowered = host.to_lowercase();
    let lowered = lowered.trim_matches(|character| character == '[' || character == ']');
    lowered == "localhost"
        || lowered.ends_with(".localhost")
        || lowered.ends_with(".local")
        || is_ipv4_address(lowered)
        || is_ipv6_address(lowered)
}

fn resolved_url(input: &str) -> Option<String> {
    if let Some(internal) = canonical_internal_url(input.to_owned()) {
        return Some(internal);
    }
    if has_explicit_scheme(input) {
        let components = UrlComponents::parse(input)?;
        let scheme = components.scheme()?.to_lowercase();
        if scheme.is_empty() || components.string().is_none() {
            return None;
        }
        // A typed scheme says the text is an address, so any well-formed host opens, public suffix or not:
        // `http://intranet/`, `https://app.test/`, `http://nas.lan:5000/`.
        if (scheme == "http" || scheme == "https") && !components.host().is_some_and(|host| is_typed_url_host(&host)) {
            return None;
        }
        return components.string();
    }

    if is_typed_number(input) {
        return None;
    }
    let mut components = UrlComponents::parse(&format!("https://{input}"))?;
    // A port marks a host even without a dot: `nas:5000`.
    let allow_single_label_host = components.port().is_some();
    if !is_valid_resolved_url(&components, "https", allow_single_label_host) {
        return None;
    }
    // Local servers rarely have a certificate, so typed local and private-network addresses use plain http, as
    // other browsers do.
    if components.host().is_some_and(|host| is_local_host(host.clone()) || has_private_suffix(&host))
        || allow_single_label_host && components.host().is_some_and(|host| !host.contains('.'))
    {
        components.set_scheme("http");
    }
    components.string()
}

/// Whether text without a scheme is a number to search for though it could be a short IPv4 address: `123`, `3.14`,
/// `5/8`, `12:30`, `31.12.2026`.
pub(crate) fn is_typed_number(input: &str) -> bool {
    UrlComponents::parse(&format!("https://{input}")).is_some_and(|components| {
        let ends_with_slash = components.percent_encoded_path().ends_with('/');
        components.host().is_some_and(|host| is_number_rather_than_ipv4(&host, ends_with_slash))
    })
}

fn has_explicit_scheme(input: &str) -> bool {
    let Some((candidate, remainder)) = input.split_once(':') else {
        return false;
    };
    let mut characters = candidate.chars();
    let starts_with_letter = characters.next().is_some_and(|first| first.is_ascii_alphabetic());
    if !starts_with_letter || !characters.all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.')) {
        return false;
    }
    !is_likely_bare_host_port(candidate, remainder)
}

/// Schemes whose address is often only digits (`tel:911`), so `scheme:digits` stays that scheme.
const DIGIT_SCHEMES: &[&str] = &["tel", "sms", "callto", "facetime", "facetime-audio", "fax", "geo", "urn", "news"];

/// `localhost:3000`, `example.com:8080` and `nas:5000` are a host and a port, not a scheme.
fn is_likely_bare_host_port(candidate: &str, remainder: &str) -> bool {
    let port: String = remainder.chars().take_while(char::is_ascii_digit).collect();
    if port.is_empty() {
        return false;
    }
    if candidate.eq_ignore_ascii_case("localhost") || candidate.contains('.') {
        return true;
    }
    let rest = &remainder[port.len()..];
    port.len() <= 5
        && port.parse::<u32>().is_ok_and(|port| port <= 65_535)
        && (rest.is_empty() || rest.starts_with(['/', '?', '#']))
        && !DIGIT_SCHEMES.iter().any(|scheme| candidate.eq_ignore_ascii_case(scheme))
}

fn is_valid_resolved_url(components: &UrlComponents, scheme: &str, allow_single_label_host: bool) -> bool {
    if components.string().is_none() {
        return false;
    }
    if scheme != "http" && scheme != "https" {
        return true;
    }
    components.host().is_some_and(|host| is_valid_web_host(&host, allow_single_label_host))
}

/// Suffixes no public suffix list has that name hosts on a private network or a developer's machine.
const PRIVATE_SUFFIXES: &[&str] =
    &["test", "example", "internal", "intranet", "lan", "corp", "home", "localdomain", "docker", "home.arpa"];

fn has_private_suffix(host: &str) -> bool {
    let lowered = host.to_lowercase();
    PRIVATE_SUFFIXES.iter().any(|suffix| {
        lowered.len() > suffix.len() + 1
            && lowered.ends_with(suffix)
            && lowered.as_bytes()[lowered.len() - suffix.len() - 1] == b'.'
    })
}

fn is_valid_web_host(host: &str, allow_single_label_host: bool) -> bool {
    if host.is_empty() {
        return false;
    }
    // localhost, `.localhost` and `.local` names and IP addresses are real hosts though no public suffix
    // lists them.
    if is_local_host(host.to_owned()) {
        return true;
    }
    if host.ends_with('.') {
        return false;
    }
    let labels: Vec<&str> = host.split('.').collect();
    if (!allow_single_label_host && labels.len() < 2) || !labels.iter().all(|label| is_valid_domain_label(label)) {
        return false;
    }
    if labels.len() == 1 || has_private_suffix(host) {
        return true;
    }
    parse_host(host.to_owned())
        .is_some_and(|parsed| parsed.registrable_domain.is_some() || parsed.public_suffix.eq_ignore_ascii_case(host))
}

/// A host typed after `http://` or `https://`: an IP address or dot-separated labels of letters, digits, `-`
/// and `_` (container and service names), with an optional trailing dot.
fn is_typed_url_host(host: &str) -> bool {
    if is_local_host(host.to_owned()) {
        return true;
    }
    let host = host.strip_suffix('.').unwrap_or(host);
    !host.is_empty()
        && host.split('.').all(|label| {
            let bytes = label.as_bytes();
            !bytes.is_empty()
                && bytes.len() <= 63
                && bytes[0] != b'-'
                && bytes[bytes.len() - 1] != b'-'
                && bytes.iter().all(|&byte| byte.is_ascii_alphanumeric() || byte == b'-' || byte == b'_')
        })
}

fn is_valid_domain_label(label: &str) -> bool {
    let bytes = label.as_bytes();
    !bytes.is_empty()
        && bytes.len() <= 63
        && bytes[0].is_ascii_alphanumeric()
        && bytes[bytes.len() - 1].is_ascii_alphanumeric()
        && bytes.iter().all(|&byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn typed_text_loses_the_zero_width_spaces_foundation_trims() {
        let resolution =
            resolve_navigation("\u{200B}example.com\u{200B}".to_owned(), CoreSearchEngine::Google).unwrap();
        assert_eq!(resolution.kind, CoreNavigationKind::Url);
        assert_eq!(resolution.display_text, "example.com");
        assert!(resolve_navigation("\u{200B}".to_owned(), CoreSearchEngine::Google).is_none());
    }

    fn resolved(input: &str) -> (CoreNavigationKind, String) {
        let resolution = resolve_navigation(input.to_owned(), CoreSearchEngine::Google).unwrap();
        (resolution.kind, resolution.resolved_url)
    }

    #[test]
    fn a_typed_scheme_always_opens_the_address() {
        for input in ["http://app.test/", "https://intranet/", "http://wiki.corp/a", "https://web_1.docker:8443/"] {
            assert_eq!(resolved(input), (CoreNavigationKind::Url, input.to_owned()), "{input}");
        }
        assert_eq!(resolved("https://").0, CoreNavigationKind::Search);
        assert_eq!(resolved("https://[invalid]/").0, CoreNavigationKind::Search);
    }

    #[test]
    fn private_names_and_ports_open_over_http_without_a_scheme() {
        assert_eq!(resolved("app.test"), (CoreNavigationKind::Url, "http://app.test".to_owned()));
        assert_eq!(resolved("router.lan/admin"), (CoreNavigationKind::Url, "http://router.lan/admin".to_owned()));
        assert_eq!(resolved("nas:5000"), (CoreNavigationKind::Url, "http://nas:5000".to_owned()));
        assert_eq!(resolved("tel:911"), (CoreNavigationKind::Url, "tel:911".to_owned()));
        assert_eq!(resolved("intranet").0, CoreNavigationKind::Search);
        assert_eq!(resolved("foo.notatld").0, CoreNavigationKind::Search);
        assert_eq!(resolved("example.com"), (CoreNavigationKind::Url, "https://example.com".to_owned()));
    }

    #[test]
    fn a_typed_number_is_searched_for() {
        for input in [
            "123",
            "123 ",
            "0",
            "2026",
            "123/",
            "5/8",
            "16:9",
            "12:30",
            "3.14",
            "1.66:1",
            "13.5/7.25",
            "31.12.2026",
            "1.2.3",
            "127.1",
            "127.1:8080",
            "0x7f",
            "5551234567",
            "3232235521",
            "79991234567",
            "79991234567/",
            "0.0.0.123",
            "0.1.2.3",
        ] {
            assert_eq!(resolved(input).0, CoreNavigationKind::Search, "{input}");
        }
        assert_eq!(resolved("123").1, "https://www.google.com/search?q=123");
    }

    #[test]
    fn a_typed_ip_address_opens() {
        for input in [
            "192.168.0.1",
            "1.1.1.1",
            "10.0.0.1:8080/x",
            "0.0.0.0",
            "0.0.0.0:3000",
            "0x7f.0.0.1",
            "[::1]:8080",
            // A slash at the end asks for the address the short form stands for.
            "127.1/",
            "127.1:8080/",
            "2130706433/",
        ] {
            assert_eq!(resolved(input), (CoreNavigationKind::Url, format!("http://{input}")), "{input}");
        }
        for input in ["http://123/", "http://127.1", "http://3232235521/", "http://0.0.0.123/"] {
            assert_eq!(resolved(input), (CoreNavigationKind::Url, input.to_owned()), "{input}");
        }
    }
}
