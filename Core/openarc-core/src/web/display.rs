//! How the toolbar and the sidebar show an address.

use super::components::UrlComponents;
use super::ip::{is_ipv4_address, is_ipv6_address};
use super::{trimmed, without_www};

/// The short form of an address, such as `example.com` or `localhost:3000`, or `None` for a blank address
/// (the app shows its new tab title).
#[uniffi::export(name = "core_url_display_string")]
pub fn url_display_string(url: String) -> Option<String> {
    let trimmed = trimmed(&url);
    if trimmed.is_empty() {
        return None;
    }
    let Some(components) = UrlComponents::parse(trimmed) else {
        return Some(without_www(trimmed).to_owned());
    };
    let scheme = components.scheme().map(|scheme| scheme.to_lowercase());
    let host = components.host().filter(|host| !host.is_empty());
    let (Some(scheme), Some(host)) = (scheme, host) else {
        return Some(without_www(trimmed).to_owned());
    };
    if scheme != "http" && scheme != "https" {
        return Some(without_www(trimmed).to_owned());
    }
    let display_host = without_www(&host);
    if let Some(port) = components.port()
        && should_display_port(port, &scheme, display_host)
    {
        let host = ipv6_address_host(display_host).map_or_else(|| display_host.to_owned(), |ipv6| format!("[{ipv6}]"));
        return Some(format!("{host}:{port}"));
    }
    Some(display_host.to_owned())
}

/// A local file's name for an untitled tab. The address field keeps the full URL.
pub fn file_tab_title(url: &str) -> Option<String> {
    if !url.get(..5)?.eq_ignore_ascii_case("file:") {
        return None;
    }
    let path = UrlComponents::parse(url)?.percent_encoded_path();
    let name = path.trim_end_matches('/').rsplit('/').next().filter(|name| !name.is_empty())?;
    super::components::percent_decode(name, b"/")
}

#[test]
fn file_titles_use_the_last_component_without_the_fragment() {
    assert_eq!(file_tab_title("file:///C:/a/Report%202026.pdf#page=3").as_deref(), Some("Report 2026.pdf"));
    assert_eq!(file_tab_title("file:///tmp/%C3%A9%23.html?q=a").as_deref(), Some("é#.html"));
    assert_eq!(file_tab_title("https://example.com/a.pdf"), None);
    assert_eq!(file_tab_title("file:///"), None);
}

/// The whole address with a leading `www.` left out of the host, or `None` for a blank address.
#[uniffi::export(name = "core_url_full_display_string")]
pub fn url_full_display_string(url: String) -> Option<String> {
    let trimmed = trimmed(&url);
    if trimmed.is_empty() {
        return None;
    }
    let Some(mut components) = UrlComponents::parse(trimmed) else {
        return Some(without_www(trimmed).to_owned());
    };
    let Some(host) = components.host().filter(|host| !host.is_empty()) else {
        return Some(without_www(trimmed).to_owned());
    };
    let display_host = without_www(&host).to_owned();
    if display_host == host {
        return Some(trimmed.to_owned());
    }
    components.set_host(Some(&display_host));
    Some(components.string().unwrap_or_else(|| trimmed.to_owned()))
}

/// The host alone, for labels without a port. Keep IPv6 colons but omit URL brackets.
pub fn url_host(url: &str) -> Option<String> {
    let host = UrlComponents::parse(trimmed(url))?.url_host().filter(|host| !host.is_empty())?;
    if let Some(address) = ipv6_address_host(&host) {
        return Some(address.to_owned());
    }
    Some(host)
}

/// The host without a leading `www.`.
#[uniffi::export(name = "core_host_display_string")]
pub fn host_display_string(host: String) -> String {
    without_www(&host).to_owned()
}

fn should_display_port(port: i64, scheme: &str, host: &str) -> bool {
    let is_local = host.eq_ignore_ascii_case("localhost") || is_ipv4_address(host) || ipv6_address_host(host).is_some();
    is_local
        || match scheme {
            "http" => port != 80,
            "https" => port != 443,
            _ => false,
        }
}

fn ipv6_address_host(host: &str) -> Option<&str> {
    let unbracketed = host.strip_prefix('[').and_then(|host| host.strip_suffix(']')).unwrap_or(host);
    is_ipv6_address(unbracketed).then_some(unbracketed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn host_labels_keep_ipv6_colons_and_omit_user_info_and_port() {
        for (url, expected) in [
            ("http://[::1]:47731/A.html", "::1"),
            ("https://[2001:db8::1]/", "2001:db8::1"),
            ("https://name:p:q@[::ffff:192.0.2.1]:8080/?v=:1", "::ffff:192.0.2.1"),
            ("http://127.0.0.1:9000/", "127.0.0.1"),
            ("https://user@www.example.test:8443/a", "www.example.test"),
        ] {
            assert_eq!(url_host(url).as_deref(), Some(expected));
        }
        assert_eq!(url_host("about:blank"), None);
        assert_eq!(url_host("file:///tmp/example"), None);
        assert_eq!(url_display_string("http://[::1]:47731/A.html".into()).as_deref(), Some("[::1]:47731"));
    }
}
