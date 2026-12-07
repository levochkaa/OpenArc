//! Search engines the address bar can send a query to.

use super::components::UrlComponents;

/// The engine choice in Settings ▸ Search.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSearchEngine {
    Google,
    MicrosoftBing,
    Yahoo,
    DuckDuckGo,
    Ecosia,
    Brave,
    Qwant,
    Yandex,
    Baidu,
}

impl CoreSearchEngine {
    /// Host, path and query parameter of the engine's results page.
    pub(crate) fn results_page(self) -> (&'static str, &'static str, &'static str) {
        match self {
            Self::Google => ("www.google.com", "/search", "q"),
            Self::MicrosoftBing => ("www.bing.com", "/search", "q"),
            Self::Yahoo => ("search.yahoo.com", "/search", "p"),
            Self::DuckDuckGo => ("duckduckgo.com", "/", "q"),
            Self::Ecosia => ("www.ecosia.org", "/search", "q"),
            Self::Brave => ("search.brave.com", "/search", "q"),
            Self::Qwant => ("www.qwant.com", "/", "q"),
            Self::Yandex => ("yandex.com", "/search/", "text"),
            Self::Baidu => ("www.baidu.com", "/s", "wd"),
        }
    }
}

/// The start of the engine's results pages' addresses, up to their query (`https://www.google.com/search?`): the
/// history's pages that start so are searches, not pages to list.
#[uniffi::export(name = "core_search_results_prefix")]
pub fn search_results_prefix(engine: CoreSearchEngine) -> String {
    let (host, path, _) = engine.results_page();
    format!("https://{host}{path}?")
}

/// The engine's results page for `query`.
#[uniffi::export(name = "core_search_url")]
pub fn search_url(engine: CoreSearchEngine, query: String) -> String {
    let (host, path, parameter) = engine.results_page();
    let mut components = UrlComponents::new();
    components.set_scheme("https");
    components.set_host(Some(host));
    components.set_path(path);
    components.set_query_items(&[(parameter, Some(&query))]);
    components.string().expect("search pages are valid addresses")
}

/// The text a results page of `engine` searched for, or `None` for any other page: its host the engine's
/// (`www.google.de` counts as Google's), its path the engine's, and its query parameter not empty. Forms send spaces
/// as `+`.
#[uniffi::export(name = "core_searched_text")]
pub fn searched_text(engine: CoreSearchEngine, url: String) -> Option<String> {
    let (host, path, parameter) = engine.results_page();
    let page = UrlComponents::parse(&url)?;
    let page_host = page.host()?.to_lowercase();
    // The host's first label besides `www`: `www.google.com` and `www.google.de` are one engine.
    let base = |host: &str| host.split('.').find(|part| *part != "www").unwrap_or(host).to_owned();
    if (page_host != host && base(&page_host) != base(host)) || page.path() != path {
        return None;
    }
    let value = page.percent_encoded_query_items()?.into_iter().find(|item| item.name == parameter)?.value?;
    let text = super::components::percent_decode(&value.replace('+', "%20"), &[])?.trim().to_owned();
    (!text.is_empty()).then_some(text)
}

/// The engine whose results page `url` is, of all the engines, with the text it searched for.
pub fn results_page_search(url: &str) -> Option<(CoreSearchEngine, String)> {
    use CoreSearchEngine::*;
    [Google, MicrosoftBing, Yahoo, DuckDuckGo, Ecosia, Brave, Qwant, Yandex, Baidu]
        .into_iter()
        .find_map(|engine| searched_text(engine, url.to_owned()).map(|text| (engine, text)))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn results_pages_give_their_search() {
        let google = |url: &str| searched_text(CoreSearchEngine::Google, url.to_owned());
        assert_eq!(google("https://www.google.com/search?q=meteor+shower").as_deref(), Some("meteor shower"));
        assert_eq!(google("https://www.google.de/search?q=wetter").as_deref(), Some("wetter"));
        assert_eq!(google("https://www.google.com/search?q=caf%C3%A9%20au+lait").as_deref(), Some("café au lait"));
        assert_eq!(google("https://www.google.com/maps?q=paris"), None);
        assert_eq!(google("https://example.com/search?q=paris"), None);
        assert_eq!(google("https://www.google.com/search?q="), None);
        assert_eq!(
            searched_text(CoreSearchEngine::DuckDuckGo, "https://duckduckgo.com/?q=swift".to_owned()).as_deref(),
            Some("swift")
        );
        assert_eq!(
            results_page_search("https://www.bing.com/search?q=tides"),
            Some((CoreSearchEngine::MicrosoftBing, "tides".to_owned()))
        );
        assert_eq!(results_page_search("https://example.com/?q=tides"), None);
    }
}
