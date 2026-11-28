//! The server address a sync account belongs to, in the one spelling `BrowserSyncOwner` compares.

use super::components::UrlComponents;

/// The address with its scheme and host in lower case, without a default port, trailing slashes or a
/// fragment, as `BrowserSyncOwner.normalized` spells it with `URLComponents`. `None` when the text is no
/// address; the app then keeps it as it is.
pub fn normalized_base_url(text: &str) -> Option<String> {
    let mut components = UrlComponents::parse(text)?;
    if let Some(scheme) = components.scheme() {
        components.set_scheme(&scheme.to_lowercase());
    }
    if let Some(host) = components.host() {
        components.set_host(Some(&host.to_lowercase()));
    }
    let scheme = components.scheme();
    let port = components.port();
    if (scheme.as_deref() == Some("https") && port == Some(443))
        || (scheme.as_deref() == Some("http") && port == Some(80))
    {
        components.set_port(None);
    }
    let mut path = components.percent_encoded_path();
    while path.ends_with('/') {
        path.pop();
    }
    components.set_percent_encoded_path(&path);
    components.clear_fragment();
    Some(components.string().unwrap_or_else(|| text.to_owned()))
}

#[uniffi::export(name = "core_sync_owner_base_url")]
pub fn sync_owner_base_url(text: String) -> Option<String> {
    normalized_base_url(&text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn spells_one_address_one_way() {
        assert_eq!(normalized_base_url("HTTPS://Sync.Example.COM:443/").as_deref(), Some("https://sync.example.com"));
        assert_eq!(normalized_base_url("http://localhost:80//#top").as_deref(), Some("http://localhost"));
        assert_eq!(normalized_base_url("http://127.0.0.1:8787").as_deref(), Some("http://127.0.0.1:8787"));
        assert_eq!(normalized_base_url("https://example.com/api/").as_deref(), Some("https://example.com/api"));
    }
}
