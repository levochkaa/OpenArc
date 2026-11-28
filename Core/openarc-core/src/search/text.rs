//! How a page appears in the command bar's rows: its address and its title.

use crate::import::foundation as f;
use crate::web::components::UrlComponents;

/// The address as the field and the rows show it: no scheme, `www.` or trailing slash, such as
/// `github.com/openarc/pulls`. `None` for addresses other than web pages.
pub fn address(url: &str) -> Option<String> {
    let mut components = UrlComponents::parse(url)?;
    let scheme = f::lowercased(&components.scheme()?);
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let mut host = components.host().filter(|host| !host.is_empty())?;
    if f::lowercased(&host).starts_with("www.") {
        host = host.chars().skip(4).collect();
    }
    components.clear_scheme();
    components.set_host(Some(&host));
    let mut address = components.string().unwrap_or_else(|| host.clone());
    if let Some(rest) = address.strip_prefix("//") {
        address = rest.to_owned();
    }
    if address.ends_with('/') {
        address.pop();
    }
    Some(address)
}

/// The address after a page's title: the whole address of a web page, the address as shown otherwise;
/// `None` for a blank address, which the app names as a new tab.
pub fn address_text(url: &str) -> Option<String> {
    address(url).or_else(|| crate::web::display::url_display_string(url.to_owned()))
}

/// Whether the text is `\S+`: one or more characters that are not whitespace.
fn is_word(text: &str) -> bool {
    !text.is_empty() && !text.chars().any(char::is_whitespace)
}

/// `\\d`: a decimal digit of any script.
fn is_decimal_digit(character: char) -> bool {
    use icu_properties::CodePointMapData;
    use icu_properties::props::GeneralCategory;
    CodePointMapData::<GeneralCategory>::new().get(character) == GeneralCategory::DecimalNumber
}

/// The start of a pull request's ` by <author> · Pull Request #<n> · <owner>/<repository>` suffix.
fn pull_request_suffix(title: &str) -> Option<usize> {
    title.match_indices(" by ").map(|(index, _)| index).find(|&index| {
        let rest = &title[index + 4..];
        let Some(author_end) = rest.find(char::is_whitespace).filter(|end| *end > 0) else { return false };
        let Some(rest) = rest[author_end..].strip_prefix(" \u{B7} Pull Request #") else { return false };
        let digits = rest.find(|character: char| !is_decimal_digit(character)).unwrap_or(rest.len());
        if digits == 0 {
            return false;
        }
        let Some(repository) = rest[digits..].strip_prefix(" \u{B7} ") else { return false };
        is_word(repository)
            && repository
                .char_indices()
                .any(|(slash, character)| character == '/' && slash > 0 && slash + 1 < repository.len())
    })
}

/// A page title without the parts that repeat the address: a pull request's author, number and
/// repository, and a video site's name.
pub fn cleaned_page_title(title: &str, url: &str) -> String {
    let Some(host) = UrlComponents::parse(url).and_then(|components| components.host()) else {
        return title.to_owned();
    };
    let host = f::lowercased(&host);
    let site = host.strip_prefix("www.").unwrap_or(&host);
    if site == "github.com"
        && let Some(start) = pull_request_suffix(title)
        && start > 0
    {
        return title[..start].to_owned();
    }
    if (site == "youtube.com" || site.ends_with(".youtube.com"))
        && title.ends_with(" - YouTube")
        && f::character_count(title) > 10
    {
        return title[..title.len() - " - YouTube".len()].to_owned();
    }
    title.to_owned()
}

/// A visited page's title for its row: its cleaned title, or its host, or its address.
pub fn page_title(title: &str, url: &str) -> String {
    let trimmed = f::trim(title);
    if !trimmed.is_empty() {
        return cleaned_page_title(trimmed, url);
    }
    match f::url_host(url).filter(|host| !host.is_empty()) {
        Some(host) => crate::web::display::host_display_string(host),
        None => url.to_owned(),
    }
}

#[uniffi::export(name = "core_page_address")]
pub fn page_address(url: String) -> Option<String> {
    address(&url)
}

#[uniffi::export(name = "core_page_address_text")]
pub fn page_address_text(url: String) -> Option<String> {
    address_text(&url)
}

#[uniffi::export(name = "core_cleaned_page_title")]
pub fn core_cleaned_page_title(title: String, url: String) -> String {
    cleaned_page_title(&title, &url)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn addresses_drop_the_scheme_www_and_trailing_slash() {
        assert_eq!(address("https://www.GitHub.com/openarc/pulls/").as_deref(), Some("GitHub.com/openarc/pulls"));
        assert_eq!(address("http://example.com/").as_deref(), Some("example.com"));
        assert_eq!(address("file:///a"), None);
    }

    #[test]
    fn titles_lose_what_repeats_the_address() {
        let pull = "Fix it by lev · Pull Request #12 · openarc/browser";
        assert_eq!(cleaned_page_title(pull, "https://github.com/openarc/browser/pull/12"), "Fix it");
        assert_eq!(cleaned_page_title("Song - YouTube", "https://m.youtube.com/watch"), "Song");
        assert_eq!(cleaned_page_title(" - YouTube", "https://youtube.com/"), " - YouTube");
    }
}
