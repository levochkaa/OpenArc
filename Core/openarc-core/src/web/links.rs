//! Addresses the app builds for other services: AI search, search suggestions and their answers, page
//! translation, the icon service, links to a quote on a page, and Markdown links.

use unicode_segmentation::UnicodeSegmentation;

use super::components::UrlComponents;
use crate::bytes::Bytes;

/// The assistant Settings ▸ Search sends AI searches to.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreAiSearchProvider {
    ChatGpt,
    Claude,
    Gemini,
    Perplexity,
    DeepSeek,
    GoogleAi,
    DuckAi,
    Brave,
    Kagi,
}

/// The assistant's page that asks `query`.
#[uniffi::export(name = "core_ai_search_url")]
pub fn ai_search_url(provider: CoreAiSearchProvider, query: String) -> String {
    let (host, path) = match provider {
        CoreAiSearchProvider::ChatGpt => ("chatgpt.com", "/"),
        CoreAiSearchProvider::Claude => ("claude.ai", "/new"),
        CoreAiSearchProvider::Gemini => ("gemini.google.com", "/app"),
        CoreAiSearchProvider::Perplexity => ("www.perplexity.ai", "/search"),
        CoreAiSearchProvider::GoogleAi => ("www.google.com", "/search"),
        CoreAiSearchProvider::DuckAi => ("duck.ai", "/"),
        CoreAiSearchProvider::Brave => ("search.brave.com", "/ask"),
        CoreAiSearchProvider::Kagi => ("kagi.com", "/assistant"),
        CoreAiSearchProvider::DeepSeek => ("chat.deepseek.com", "/"),
    };
    let mut components = UrlComponents::new();
    components.set_scheme("https");
    components.set_host(Some(host));
    components.set_path(path);
    if provider == CoreAiSearchProvider::ChatGpt {
        components.set_query_items(&[("q", Some(&query)), ("hints", Some("search"))]);
    } else if provider == CoreAiSearchProvider::GoogleAi {
        components.set_query_items(&[("q", Some(&query)), ("udm", Some("50"))]);
    } else {
        components.set_query_items(&[("q", Some(&query))]);
    }
    // Search services decode a literal plus in the query as a space.
    escape_query_pluses(&mut components);
    components.string().unwrap_or_else(|| "https://chatgpt.com/".to_owned())
}

fn escape_query_pluses(components: &mut UrlComponents) {
    let encoded = components.percent_encoded_query().map(|query| query.replace('+', "%2B"));
    components.set_percent_encoded_query(encoded.as_deref());
}

/// Google's suggestions for `query`, as Firefox asks for them; a plus stays a plus.
#[uniffi::export(name = "core_search_suggestions_url")]
pub fn search_suggestions_url(query: String) -> Option<String> {
    let mut components = UrlComponents::parse("https://suggestqueries.google.com/complete/search")?;
    components.set_query_items(&[("client", Some("firefox")), ("q", Some(&query))]);
    escape_query_pluses(&mut components);
    components.string()
}

/// The suggestions in an engine's answer, `[query, [suggestion…], …]`; none unless every one is text.
#[uniffi::export(name = "core_search_suggestions")]
pub fn search_suggestions(data: Bytes) -> Vec<String> {
    let Some(serde_json::Value::Array(payload)) = crate::import::foundation::parse_json(&data) else {
        return Vec::new();
    };
    match payload.get(1) {
        Some(serde_json::Value::Array(items)) => {
            items.iter().map(|item| item.as_str().map(str::to_owned)).collect::<Option<Vec<_>>>().unwrap_or_default()
        }
        _ => Vec::new(),
    }
}

fn is_web(scheme: Option<String>) -> bool {
    scheme.is_some_and(|scheme| matches!(scheme.to_lowercase().as_str(), "http" | "https"))
}

/// Google Translate's copy of a web page in `language`, for pages the engine cannot translate.
#[uniffi::export(name = "core_translated_page_url")]
pub fn translated_page_url(url_string: String, language: String) -> Option<String> {
    if !is_web(UrlComponents::parse(&url_string)?.scheme()) {
        return None;
    }
    let mut components = UrlComponents::parse("https://translate.google.com/translate")?;
    components.set_query_items(&[("sl", Some("auto")), ("tl", Some(&language)), ("u", Some(&url_string))]);
    crate::import::foundation::url_string(&components.string()?)
}

/// `addingPercentEncoding(withAllowedCharacters:)` with ASCII letters, digits and `allowed`.
fn percent_encoded(text: &str, allowed: &str) -> String {
    let mut out = String::with_capacity(text.len());
    for byte in text.bytes() {
        if byte.is_ascii_alphanumeric() || allowed.as_bytes().contains(&byte) {
            out.push(char::from(byte));
        } else {
            out.push_str(&format!("%{byte:02X}"));
        }
    }
    out
}

/// `CharacterSet.urlQueryAllowed` and `.urlFragmentAllowed` besides letters and digits.
const QUERY_ALLOWED: &str = "!$&'()*+,-./:;=?@_~";

/// Restrict external icon lookups to the registrable domain. Even a subdomain
/// can identify an account. Never forward an internal address or a page URL.
#[uniffi::export(name = "core_favicon_service_url")]
pub fn site_favicon_service_url(page_url_string: String) -> Option<String> {
    let page = UrlComponents::parse(&page_url_string)?;
    if !is_web(page.scheme()) {
        return None;
    }
    let host = super::idna::encode(&page.host()?)?;
    if !host.bytes().all(|b| b.is_ascii_alphanumeric() || matches!(b, b'.' | b'-')) {
        return None;
    }
    let domain = super::domain::parse_host(host)?.registrable_domain?;
    favicon_service_url(format!("https://{domain}/"))
}

/// Encode the service's domain_url parameter after restricting the destination above.
fn favicon_service_url(page_url_string: String) -> Option<String> {
    let encoded = percent_encoded(&page_url_string, QUERY_ALLOWED);
    crate::import::foundation::url_string(&format!("https://www.google.com/s2/favicons?sz=64&domain_url={encoded}"))
}

// MARK: - Quote links

/// Chromium links a highlight by its exact text up to this length.
const EXACT_TEXT_LIMIT: usize = 300;
/// Words at each end of a long quote; words, not spaces, so text without spaces such as Chinese splits too.
const EDGE_WORD_COUNT: usize = 4;
/// Each end stays short even when its words are long.
const EDGE_CHARACTER_LIMIT: usize = 60;

/// A span of text in UTF-16 code units.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreTextRange {
    pub start: u64,
    pub end: u64,
}

/// A line of a quote with its whitespace runs made single spaces, and its words as the platform's text
/// segmentation finds them.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreQuoteLine {
    pub text: String,
    pub words: Vec<CoreTextRange>,
}

/// The byte offset of a UTF-16 offset.
fn byte_offset(text: &str, utf16: u64) -> Option<usize> {
    let mut units = 0_u64;
    for (index, character) in text.char_indices() {
        if units == utf16 {
            return Some(index);
        }
        units += character.len_utf16() as u64;
    }
    (units == utf16).then_some(text.len())
}

/// The first or last words of a line, as byte offsets, dropping words while they span more than 60 characters.
fn edge_words(line: &CoreQuoteLine, from_start: bool) -> Option<(usize, usize)> {
    let words: Vec<(usize, usize)> = line
        .words
        .iter()
        .filter_map(|word| Some((byte_offset(&line.text, word.start)?, byte_offset(&line.text, word.end)?)))
        .collect();
    let mut edge: Vec<(usize, usize)> = if from_start {
        words.iter().take(EDGE_WORD_COUNT).copied().collect()
    } else {
        words[words.len().saturating_sub(EDGE_WORD_COUNT)..].to_vec()
    };
    while edge.len() > 1 {
        let (start, end) = (edge[0].0, edge[edge.len() - 1].1);
        if line.text.get(start..end).is_none_or(|span| span.graphemes(true).count() <= EDGE_CHARACTER_LIMIT) {
            break;
        }
        if from_start {
            edge.pop()
        } else {
            Some(edge.remove(0))
        };
    }
    Some((edge.first()?.0, edge.last()?.1))
}

/// Percent-encodes the characters that separate text fragment parts.
fn directive_text(text: &str) -> String {
    percent_encoded(text, "!$'()*+./:;=?@_~")
}

/// The page's address with a text fragment for the quote: its exact text, or its first and last words when it
/// is long or spans lines. `None` without lines or for a page not on the web. The page's own fragment stays;
/// an earlier highlight does not.
#[uniffi::export(name = "core_quote_link_url")]
pub fn quote_link_url(page_url_string: String, lines: Vec<CoreQuoteLine>) -> Option<String> {
    let (first, last) = (lines.first()?, lines.last()?);
    let mut components = UrlComponents::parse(&page_url_string)?;
    if !is_web(components.scheme()) {
        return None;
    }
    let text = lines.iter().map(|line| line.text.as_str()).collect::<Vec<_>>().join(" ");
    let edges = || {
        let start = edge_words(first, true)?;
        let end = edge_words(last, false)?;
        (lines.len() > 1 || start.1 <= end.0).then_some((start, end))
    };
    let directive = if lines.len() == 1 && text.graphemes(true).count() <= EXACT_TEXT_LIMIT {
        directive_text(&text)
    } else if let Some((start, end)) = edges() {
        format!("{},{}", directive_text(&first.text[start.0..start.1]), directive_text(&last.text[end.0..end.1]))
    } else {
        directive_text(&text)
    };
    let fragment = components
        .percent_encoded_fragment()
        .map(|fragment| fragment.split(":~:").next().unwrap_or_default().to_owned());
    components.set_percent_encoded_fragment(Some(&format!("{}:~:text={directive}", fragment.unwrap_or_default())));
    components.string()
}

// MARK: - Markdown

/// The text with each character in `replacements` replaced; a character a mark extends stays.
fn replaced_characters(text: &str, replacements: &[(&str, &str)]) -> String {
    text.graphemes(true)
        .map(|character| replacements.iter().find(|(from, _)| *from == character).map_or(character, |(_, to)| *to))
        .collect()
}

/// A Markdown link whose title cannot end the link text early; an empty title falls back to the address.
#[uniffi::export(name = "core_markdown_link")]
pub fn markdown_link(title: String, url_string: String) -> String {
    let trimmed = crate::sync::text::trim(&title);
    let label = replaced_characters(
        if trimmed.is_empty() { &url_string } else { trimmed },
        &[("\\", "\\\\"), ("[", "\\["), ("]", "\\]")],
    );
    let destination = replaced_characters(&url_string, &[("(", "%28"), (")", "%29"), (" ", "%20")]);
    format!("[{label}]({destination})")
}

/// A page for [`markdown_link_list`]: its title and address.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreTitledLink {
    pub title: String,
    pub url_string: String,
}

/// Copy All Links as Markdown: a Markdown list of the pages' links, one per line, in their order; pages without an
/// address are left out.
#[uniffi::export(name = "core_markdown_link_list")]
pub fn markdown_link_list(links: Vec<CoreTitledLink>) -> String {
    links
        .into_iter()
        .filter(|link| !link.url_string.is_empty())
        .map(|link| format!("- {}", markdown_link(link.title, link.url_string)))
        .collect::<Vec<_>>()
        .join("\n")
}

#[cfg(test)]
mod fixture_tests;

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn favicon_requests_never_send_browsing_details() {
        let lookup = |address: &str| site_favicon_service_url(address.to_owned());
        let icon = lookup("https://docs.example.com/").unwrap();
        assert_eq!(icon, "https://www.google.com/s2/favicons?sz=64&domain_url=https://example.com/");
        assert_eq!(lookup("http://tenant.example.com/"), Some(icon.clone()));
        assert_eq!(lookup("https://user:secret@docs.example.com:9443/private?q=secret#token"), Some(icon.clone()));
        assert_eq!(lookup("https://docs.example.com/other?q=42&x=y"), Some(icon));
        for page in [
            "https://intranet/a",
            "https://nas.local/",
            "http://127.0.0.1/",
            "http://[::1]/",
            "file:///Users/test/a",
            "data:text/plain,test",
            "https://%2Fhidden.example.com/",
            "https://foo.test/page",
            "chrome://settings/",
            "https://intranet.internal/",
        ] {
            assert_eq!(lookup(page), None, "{page}");
        }
    }

    #[test]
    fn markdown_link_list_lists_each_page_on_its_own_line() {
        let link = |title: &str, url: &str| CoreTitledLink { title: title.to_owned(), url_string: url.to_owned() };
        let list = markdown_link_list(vec![
            link("Docs [draft]", "https://example.com/a b"),
            link("", "https://example.com/"),
            link("Blank", ""),
        ]);
        assert_eq!(
            list,
            "- [Docs \\[draft\\]](https://example.com/a%20b)\n- [https://example.com/](https://example.com/)"
        );
        assert_eq!(markdown_link_list(Vec::new()), "");
    }
}
