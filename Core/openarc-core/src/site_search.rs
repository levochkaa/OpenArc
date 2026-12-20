//! Site search: typing the start of a keyword in the command bar offers "Search <name>", Tab scopes the bar
//! to that site and Return opens the site's own results. Keywords are Chromium's (`github.com`, or a shortcut
//! such as `@y`), and the address uses `%s` for the query, as in Chrome's search engine settings.

use unicode_segmentation::UnicodeSegmentation;

use crate::import::foundation as f;
use crate::sync::text::{has_prefix, has_suffix, same};
use crate::web::components::UrlComponents;

pub const QUERY_PLACEHOLDER: &str = "%s";

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSiteSearch {
    pub id: String,
    pub name: String,
    pub keyword: String,
    pub url_template: String,
    /// Six hex digits of a Display P3 color; `None` uses the accent color.
    pub color_hex: Option<String>,
}

/// The site searches a new profile starts with: name, keyword, address, chip color.
const DEFAULTS: &[(&str, &str, &str, &str)] = &[
    ("Google Drive", "drive.google.com", "https://drive.google.com/drive/search?q=%s", "0F9D58"),
    ("Gmail", "mail.google.com", "https://mail.google.com/mail/ca/u/0/#apps/%s", "D44638"),
    ("Google Maps", "maps.google.com", "https://www.google.com/maps/search/%s", "FBBC05"),
    ("Google Calendar", "calendar.google.com", "https://calendar.google.com/calendar/u/0/r/search?q=%s", "9C27B0"),
    ("Google Docs", "docs.google.com", "https://docs.google.com/document/u/0/?q=%s", "4285F4"),
    ("Dropbox", "dropbox.com", "https://www.dropbox.com/search/personal?&query=%s", "007EE5"),
    ("Amazon", "amazon.com", "https://www.amazon.com/s?k=%s", "FF9900"),
    ("GitHub", "github.com", "https://github.com/search?q=%s", "743FC7"),
    ("Figma", "figma.com", "https://www.figma.com/files/search?q=%s", "F24E1E"),
    ("X", "x.com", "https://x.com/search?q=%s", "000000"),
    ("YouTube", "youtube.com", "https://www.youtube.com/results?search_query=%s", "FF0000"),
    ("Wikipedia", "wikipedia.org", "https://wikipedia.org/w/index.php?search=%s", "FFA500"),
    ("Reddit", "reddit.com", "https://www.reddit.com/search/?q=%s", "FF4500"),
    ("SoundCloud", "soundcloud.com", "https://soundcloud.com/search?q=%s", "F85216"),
    ("Asana", "asana.com", "https://app.asana.com/0/search?q=%s", "F06A6A"),
    ("LinkedIn", "linkedin.com", "https://linkedin.com/search/results/all/?keywords=%s", "0B66C2"),
    ("Apple Music", "music.apple.com", "https://music.apple.com/us/search?term=%s", "FA2A44"),
    ("Spotify", "spotify.com", "https://open.spotify.com/search/%s", "1DB954"),
    ("Best Buy", "bestbuy.com", "https://www.bestbuy.com/site/searchpage.jsp?st=%s", "3266CB"),
    ("Target", "target.com", "https://www.target.com/s?searchTerm=%s", "BE3859"),
    ("Walmart", "walmart.com", "https://www.walmart.com/search?q=%s", "197765"),
    ("Yelp", "yelp.com", "https://www.yelp.com/search?find_desc=%s", "644FC1"),
    ("hh.ru", "hh.ru", "https://hh.ru/search/vacancy?text=%s", "AC521C"),
    ("Ozon", "ozon.ru", "https://www.ozon.ru/search/?text=%s", "3266CB"),
    ("RUTUBE", "rutube.ru", "https://rutube.ru/search/?query=%s", "BE3859"),
    ("Wildberries", "wildberries.ru", "https://www.wildberries.ru/catalog/0/search.aspx?search=%s", "197765"),
    ("Авито", "avito.ru", "https://www.avito.ru/rossiya?q=%s", "644FC1"),
    ("Кинопоиск", "kinopoisk.ru", "https://www.kinopoisk.ru/index.php?kp_query=%s", "AC521C"),
    ("РИА Новости", "ria.ru", "https://ria.ru/search/?query=%s", "3266CB"),
    ("Яндекс", "yandex.ru", "https://yandex.ru/search/?text=%s", "BE3859"),
    ("App Store", "apps.apple.com", "https://apps.apple.com/us/search?term=%s", "197765"),
    ("Apple Developer", "developer.apple.com", "https://developer.apple.com/search/?q=%s", "644FC1"),
    ("arXiv", "arxiv.org", "https://arxiv.org/search/?query=%s&searchtype=all", "AC521C"),
    ("ASOS", "asos.com", "https://www.asos.com/search/?q=%s", "3266CB"),
    ("BBC", "bbc.com", "https://www.bbc.com/search?q=%s", "BE3859"),
    ("Bing", "bing.com", "https://www.bing.com/search?q=%s", "197765"),
    ("Booking.com", "booking.com", "https://www.booking.com/searchresults.html?ss=%s", "644FC1"),
    ("ChatGPT", "chatgpt.com", "https://chatgpt.com/?q=%s", "AC521C"),
    ("Claude", "claude.ai", "https://claude.ai/new?q=%s", "3266CB"),
    ("CNN", "cnn.com", "https://www.cnn.com/search?q=%s", "BE3859"),
    ("Dribbble", "dribbble.com", "https://dribbble.com/search/%s", "197765"),
    ("DuckDuckGo", "duckduckgo.com", "https://duckduckgo.com/?q=%s", "644FC1"),
    ("eBay", "ebay.com", "https://www.ebay.com/sch/i.html?_nkw=%s", "AC521C"),
    ("Etsy", "etsy.com", "https://www.etsy.com/search?q=%s", "3266CB"),
    ("Facebook", "facebook.com", "https://www.facebook.com/search/top/?q=%s", "BE3859"),
    ("Flickr", "flickr.com", "https://www.flickr.com/search/?text=%s", "197765"),
    ("Genius", "genius.com", "https://genius.com/search?q=%s", "644FC1"),
    ("Goodreads", "goodreads.com", "https://www.goodreads.com/search?q=%s", "AC521C"),
    ("Google", "google.com", "https://www.google.com/search?q=%s", "3266CB"),
    ("Google Scholar", "scholar.google.com", "https://scholar.google.com/scholar?q=%s", "BE3859"),
    ("GSMArena", "gsmarena.com", "https://www.gsmarena.com/res.php3?sSearch=%s", "197765"),
    ("IMDb", "imdb.com", "https://www.imdb.com/find/?q=%s", "644FC1"),
    ("Internet Archive", "archive.org", "https://archive.org/search?query=%s", "AC521C"),
    ("itch.io", "itch.io", "https://itch.io/search?q=%s", "3266CB"),
    ("Last.fm", "last.fm", "https://www.last.fm/search?q=%s", "BE3859"),
    ("MacRumors", "macrumors.com", "https://www.macrumors.com/search/?q=%s", "197765"),
    ("MDN", "developer.mozilla.org", "https://developer.mozilla.org/en-US/search?q=%s", "644FC1"),
    ("Medium", "medium.com", "https://medium.com/search?q=%s", "AC521C"),
    ("Netflix", "netflix.com", "https://www.netflix.com/search?q=%s", "3266CB"),
    ("npm", "npmjs.com", "https://www.npmjs.com/search?q=%s", "BE3859"),
    ("Perplexity", "perplexity.ai", "https://www.perplexity.ai/search?q=%s", "197765"),
    ("Pinterest", "pinterest.com", "https://www.pinterest.com/search/pins/?q=%s", "644FC1"),
    ("Prime Video", "primevideo.com", "https://www.primevideo.com/search?phrase=%s", "AC521C"),
    ("Rotten Tomatoes", "rottentomatoes.com", "https://www.rottentomatoes.com/search?search=%s", "3266CB"),
    ("Stack Overflow", "stackoverflow.com", "https://stackoverflow.com/search?q=%s", "BE3859"),
    ("The New York Times", "nytimes.com", "https://www.nytimes.com/search?query=%s", "197765"),
    ("TikTok", "tiktok.com", "https://www.tiktok.com/search?q=%s", "644FC1"),
    ("TMDB", "themoviedb.org", "https://www.themoviedb.org/search?query=%s", "AC521C"),
    ("Tripadvisor", "tripadvisor.com", "https://www.tripadvisor.com/Search?q=%s", "3266CB"),
    ("Twitch", "twitch.tv", "https://www.twitch.tv/search?term=%s", "BE3859"),
    ("Unsplash", "unsplash.com", "https://unsplash.com/s/photos/%s", "197765"),
    ("Vimeo", "vimeo.com", "https://vimeo.com/search?q=%s", "644FC1"),
    ("Yahoo", "yahoo.com", "https://search.yahoo.com/search?p=%s", "AC521C"),
];

/// Earlier built-in chip colors, and the color that replaced each.
const RETIRED_COLORS: &[(&str, &str)] = &[
    ("00A96B", "0F9D58"),
    ("DE5C47", "D44638"),
    ("FCC600", "FBBC05"),
    ("AD43BD", "9C27B0"),
    ("519AF6", "4285F4"),
    ("0061FE", "007EE5"),
    ("FFA900", "FF9900"),
    ("8859D1", "743FC7"),
    ("F66526", "F24E1E"),
    ("FF2600", "FF0000"),
    ("FFB300", "FFA500"),
    ("FF5D00", "FF4500"),
    ("FB6919", "F85216"),
    ("007CCD", "0B66C2"),
    ("FD4455", "FA2A44"),
];

pub fn defaults() -> Vec<CoreSiteSearch> {
    DEFAULTS
        .iter()
        .map(|(name, keyword, template, color)| CoreSiteSearch {
            id: crate::sync::uuid::random(),
            name: (*name).to_owned(),
            keyword: (*keyword).to_owned(),
            url_template: (*template).to_owned(),
            color_hex: Some((*color).to_owned()),
        })
        .collect()
}

fn character_count(text: &str) -> usize {
    text.graphemes(true).count()
}

/// `split(separator: " ", omittingEmptySubsequences: false)`: only a lone space character splits.
fn split_at_spaces(text: &str) -> Vec<String> {
    let mut parts = vec![String::new()];
    for character in text.graphemes(true) {
        if character == " " {
            parts.push(String::new());
        } else if let Some(last) = parts.last_mut() {
            last.push_str(character);
        }
    }
    parts
}

fn has_whitespace(text: &str) -> bool {
    // `Character.isWhitespace` reads the first scalar; a white space scalar starts its own character.
    text.graphemes(true).any(|character| character.chars().next().is_some_and(char::is_whitespace))
}

pub fn normalized_keyword(keyword: &str) -> String {
    f::lowercased(f::trim(keyword))
}

pub fn display_name(name: &str, keyword: &str) -> String {
    let name = f::trim(name);
    if name.is_empty() { normalized_keyword(keyword) } else { name.to_owned() }
}

/// Characters a query keeps as they are: ASCII letters and digits, and `-._~`.
fn is_unreserved(byte: u8) -> bool {
    byte.is_ascii_alphanumeric() || matches!(byte, b'-' | b'.' | b'_' | b'~')
}

fn percent_encoded(text: &str) -> String {
    let mut encoded = String::with_capacity(text.len());
    for byte in text.bytes() {
        if is_unreserved(byte) {
            encoded.push(char::from(byte));
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// The results address for a query: Chromium's encoding, `+` for spaces in the query string and `%20` in
/// the path or fragment (Gmail's `#apps/%s`). `None` unless the address is an `http` or `https` page.
pub fn search_url(template: &str, query: &str) -> Option<String> {
    let template = f::trim(template);
    let start = template.find(QUERY_PLACEHOLDER)?;
    let prefix = &template[..start];
    let in_query = prefix.contains('?') && !prefix.contains('#');
    let parts: Vec<String> = split_at_spaces(query).iter().map(|part| percent_encoded(part)).collect();
    let encoded = parts.join(if in_query { "+" } else { "%20" });
    let url = template.replace(QUERY_PLACEHOLDER, &encoded);
    let components = UrlComponents::parse(&url)?;
    let scheme = f::lowercased(&components.scheme()?);
    if scheme != "https" && scheme != "http" {
        return None;
    }
    components.url_host().filter(|host| !host.is_empty())?;
    Some(url)
}

/// A keyword without spaces and an `http` or `https` address with the placeholder.
pub fn is_usable(keyword: &str, template: &str) -> bool {
    let keyword = normalized_keyword(keyword);
    !keyword.is_empty() && !has_whitespace(&keyword) && search_url(template, "test").is_some()
}

/// The address before the query, which every results page of the site starts with.
pub fn results_prefix(template: &str) -> Option<String> {
    let template = f::trim(template);
    let start = template.find(QUERY_PLACEHOLDER)?;
    (start > 0).then(|| template[..start].to_owned())
}

/// The first site whose keyword is the typed text, else the shortest keyword that starts with at least two
/// typed characters (`git` offers GitHub). Text with spaces never matches: Tab is the only trigger.
pub fn matching(query: &str, searches: &[CoreSiteSearch]) -> Option<usize> {
    let typed = f::lowercased(f::trim(query));
    if typed.is_empty() || has_whitespace(&typed) {
        return None;
    }
    let usable: Vec<(usize, String)> = searches
        .iter()
        .enumerate()
        .filter(|(_, search)| is_usable(&search.keyword, &search.url_template))
        .map(|(index, search)| (index, normalized_keyword(&search.keyword)))
        .collect();
    if let Some((index, _)) = usable.iter().find(|(_, keyword)| same(keyword, &typed)) {
        return Some(*index);
    }
    if character_count(&typed) < 2 {
        return None;
    }
    usable
        .iter()
        .filter(|(_, keyword)| has_prefix(keyword, &typed))
        .min_by_key(|(_, keyword)| character_count(keyword))
        .map(|(index, _)| *index)
}

/// The search address's host without `www.`, path, query and fragment.
fn address_key(template: &str) -> Option<String> {
    let components = UrlComponents::parse(f::trim(template))?;
    let host = f::lowercased(&components.host()?);
    let bare = host.strip_prefix("www.").unwrap_or(&host);
    Some(format!(
        "{bare}{}?{}#{}",
        f::lowercased(&components.path()),
        components.query().unwrap_or_default(),
        components.fragment().unwrap_or_default()
    ))
}

/// Whether two templates search the same address: two searches of one site with different queries (`!w` on
/// DuckDuckGo) differ.
pub fn same_address(template: &str, other: &str) -> bool {
    let Some(left) = address_key(template) else { return false };
    address_key(other).is_some_and(|right| same(&left, &right))
}

/// Imported entries replace existing ones with the same address or keyword, so a renamed keyword (`@y` for
/// YouTube) does not leave the old one behind. Only entries there before the import are replaced.
pub fn merge(imported: &[CoreSiteSearch], current: &[CoreSiteSearch]) -> Vec<CoreSiteSearch> {
    let mut result = current.to_vec();
    for search in imported {
        let keyword = normalized_keyword(&search.keyword);
        let existing = result[..current.len()].iter().position(|entry| {
            same(&normalized_keyword(&entry.keyword), &keyword)
                || same_address(&entry.url_template, &search.url_template)
        });
        match existing {
            Some(index) => {
                let entry = &mut result[index];
                entry.name = search.name.clone();
                entry.keyword = search.keyword.clone();
                entry.url_template = search.url_template.clone();
                entry.color_hex = entry.color_hex.clone().or_else(|| search.color_hex.clone());
            }
            None => result.push(search.clone()),
        }
    }
    result
}

/// A Chromium search: `{searchTerms}` becomes `%s`, its encoding and Google parameters are filled or dropped,
/// and any other parameter skips the entry.
pub fn from_chromium(name: Option<&str>, keyword: Option<&str>, url: Option<&str>) -> Option<CoreSiteSearch> {
    let (keyword, url) = (keyword?, url?);
    if !url.contains("{searchTerms}") {
        return None;
    }
    let mut template = url
        .replace("{searchTerms}", QUERY_PLACEHOLDER)
        .replace("{inputEncoding}", "UTF-8")
        .replace("{outputEncoding}", "UTF-8")
        .replace("{google:baseURL}", "https://www.google.com/");
    while let Some(start) = template.find("{google:") {
        let Some(length) = template[start..].find('}') else { break };
        template.replace_range(start..=start + length, "");
    }
    if template.contains('{') {
        return None;
    }
    let color_hex = DEFAULTS
        .iter()
        .find(|(_, _, default, _)| same_address(default, &template))
        .map(|(_, _, _, color)| (*color).to_owned());
    let search = CoreSiteSearch {
        id: crate::sync::uuid::random(),
        name: name.unwrap_or(keyword).to_owned(),
        keyword: keyword.to_owned(),
        url_template: template,
        color_hex,
    };
    is_usable(&search.keyword, &search.url_template).then_some(search)
}

/// A built-in entry still on an earlier built-in color takes the current one.
pub fn with_current_default_color(mut search: CoreSiteSearch) -> CoreSiteSearch {
    let Some(color) = search.color_hex.as_deref() else { return search };
    let color = f::uppercased(color);
    let Some((_, replacement)) = RETIRED_COLORS.iter().find(|(retired, _)| *retired == color) else { return search };
    if DEFAULTS
        .iter()
        .any(|(_, _, template, default)| default == replacement && same_address(template, &search.url_template))
    {
        search.color_hex = Some((*replacement).to_owned());
    }
    search
}

/// A results page's title without the site's name at its end, as "Code search results · GitHub".
pub fn results_title(title: &str, name: &str, keyword: &str) -> String {
    let name = display_name(name, keyword);
    let lowered_title = f::lowercased(title);
    let lowered_name = f::lowercased(&name);
    for separator in [" - ", " · ", " | ", " – ", " — "] {
        // The separators are the same in lowercase.
        if !has_suffix(&lowered_title, &format!("{separator}{lowered_name}")) {
            continue;
        }
        let suffix_count = character_count(separator) + character_count(&name);
        let title_count = character_count(title);
        if title_count > suffix_count {
            let end =
                title.grapheme_indices(true).nth(title_count - suffix_count).map_or(title.len(), |(index, _)| index);
            return title[..end].to_owned();
        }
    }
    title.to_owned()
}

#[uniffi::export(name = "core_site_search_defaults")]
pub fn site_search_defaults() -> Vec<CoreSiteSearch> {
    defaults()
}

#[uniffi::export(name = "core_site_search_url")]
pub fn site_search_url(url_template: String, query: String) -> Option<String> {
    search_url(&url_template, &query)
}

#[uniffi::export(name = "core_site_search_is_usable")]
pub fn site_search_is_usable(keyword: String, url_template: String) -> bool {
    is_usable(&keyword, &url_template)
}

#[uniffi::export(name = "core_site_search_results_prefix")]
pub fn site_search_results_prefix(url_template: String) -> Option<String> {
    results_prefix(&url_template)
}

#[uniffi::export(name = "core_site_search_match")]
pub fn site_search_match(query: String, searches: Vec<CoreSiteSearch>) -> Option<u32> {
    matching(&query, &searches).map(|index| index as u32)
}

#[uniffi::export(name = "core_site_search_same_address")]
pub fn site_search_same_address(url_template: String, other: String) -> bool {
    same_address(&url_template, &other)
}

#[uniffi::export(name = "core_site_search_merge")]
pub fn site_search_merge(imported: Vec<CoreSiteSearch>, current: Vec<CoreSiteSearch>) -> Vec<CoreSiteSearch> {
    merge(&imported, &current)
}

#[uniffi::export(name = "core_site_search_from_chromium")]
pub fn site_search_from_chromium(
    name: Option<String>,
    keyword: Option<String>,
    url: Option<String>,
) -> Option<CoreSiteSearch> {
    from_chromium(name.as_deref(), keyword.as_deref(), url.as_deref())
}

#[uniffi::export(name = "core_site_search_with_current_default_color")]
pub fn site_search_with_current_default_color(search: CoreSiteSearch) -> CoreSiteSearch {
    with_current_default_color(search)
}

#[uniffi::export(name = "core_site_search_results_title")]
pub fn site_search_results_title(title: String, name: String, keyword: String) -> String {
    results_title(&title, &name, &keyword)
}

#[uniffi::export(name = "core_site_search_normalized_keyword")]
pub fn site_search_normalized_keyword(keyword: String) -> String {
    normalized_keyword(&keyword)
}

#[uniffi::export(name = "core_site_search_display_name")]
pub fn site_search_display_name(name: String, keyword: String) -> String {
    display_name(&name, &keyword)
}

/// Built-in IDs are generated separately by each installation.
fn custom(site: &CoreSiteSearch) -> bool {
    !DEFAULTS.iter().any(|&(name, key, url, color)| {
        site.name == name && site.keyword == key && site.url_template == url && site.color_hex.as_deref() == Some(color)
    })
}

#[uniffi::export(name = "core_site_search_custom")]
pub fn custom_sites(sites: Vec<CoreSiteSearch>) -> Vec<CoreSiteSearch> {
    sites.into_iter().filter(custom).collect()
}

/// Compare by ID so local sorting and edits on unrelated devices do not cause writes.
#[derive(uniffi::Record)]
pub struct CoreSiteSearchChanges {
    pub upsert: Vec<CoreSiteSearch>,
    pub removed: Vec<String>,
}

#[uniffi::export(name = "core_site_search_changes")]
pub fn changes(previous: Vec<CoreSiteSearch>, current: Vec<CoreSiteSearch>) -> CoreSiteSearchChanges {
    let index: std::collections::HashMap<_, _> = previous.iter().map(|site| (&site.id, site)).collect();
    let live: std::collections::HashSet<_> = current.iter().map(|site| &site.id).collect();
    let removed = previous.iter().filter(|site| !live.contains(&site.id)).map(|site| site.id.clone()).collect();
    let upsert = current.into_iter().filter(|site| index.get(&site.id).copied() != Some(site)).collect();
    CoreSiteSearchChanges { upsert, removed }
}

/// Apply a snapshot to the list that existed at request start. Preserve edits made while waiting.
#[uniffi::export(name = "core_site_search_apply")]
pub fn apply_snapshot(
    sent: Vec<CoreSiteSearch>,
    current: Vec<CoreSiteSearch>,
    remote: Vec<CoreSiteSearch>,
) -> Vec<CoreSiteSearch> {
    let mut result = Vec::new();
    let mut remaining: std::collections::HashMap<_, _> = remote.iter().map(|s| (&s.id, s)).collect();
    let base: std::collections::HashMap<_, _> = sent.iter().map(|s| (&s.id, s)).collect();
    for site in current {
        let replacement = remaining.remove(&site.id);
        if base.get(&site.id).copied() == Some(&site) {
            if let Some(new) = replacement {
                result.push(new.clone());
            }
        } else {
            result.push(site);
        }
    }
    result.extend(remote.iter().filter(|s| remaining.contains_key(&s.id) && !base.contains_key(&s.id)).cloned());
    result
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn shortcuts_sync_only_changes_and_preserve_edits_during_pull() {
        assert!(custom_sites(defaults()).is_empty());
        let mut sites = defaults();
        let mut first = sites.remove(0);
        first.name = "Personal".into();
        let second = sites.remove(0);
        let mut local = first.clone();
        local.name = "Local".into();
        let change = changes(vec![first.clone(), second.clone()], vec![local.clone()]);
        assert_eq!(change.removed, vec![second.id.clone()]);
        assert_eq!(change.upsert, vec![local.clone()]);
        let other = sites.remove(0);
        assert_eq!(
            apply_snapshot(
                vec![first.clone(), second.clone()],
                vec![local.clone()],
                vec![first, second, other.clone()]
            ),
            vec![local, other]
        );
    }

    #[test]
    fn queries_encode_as_chromium_does() {
        assert_eq!(
            search_url("https://github.com/search?q=%s", "rust core").as_deref(),
            Some("https://github.com/search?q=rust+core")
        );
        assert_eq!(
            search_url("https://mail.google.com/mail/ca/u/0/#apps/%s", "a b").as_deref(),
            Some("https://mail.google.com/mail/ca/u/0/#apps/a%20b")
        );
        assert_eq!(search_url("ftp://x/%s", "a"), None);
    }

    fn read_fixture() -> Value {
        let path = crate::manifest_dir().join("tests/fixtures/site-search-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        serde_json::from_str(&text).unwrap()
    }

    fn search(value: &Value) -> CoreSiteSearch {
        CoreSiteSearch {
            id: value["id"].as_str().unwrap_or_default().to_owned(),
            name: value["name"].as_str().unwrap().to_owned(),
            keyword: value["keyword"].as_str().unwrap().to_owned(),
            url_template: value["url"].as_str().unwrap().to_owned(),
            color_hex: value["color"].as_str().map(str::to_owned),
        }
    }

    fn value(search: &CoreSiteSearch, id: bool) -> Value {
        let mut value = json!({"name": search.name, "keyword": search.keyword, "url": search.url_template, "color": search.color_hex});
        if id {
            value["id"] = json!(search.id);
        }
        value
    }

    fn list(value: &Value) -> Vec<CoreSiteSearch> {
        value.as_array().unwrap().iter().map(search).collect()
    }

    /// The answers of the Swift model for made-up searches (`tests/fixtures/site-search-cases.json.gz`).
    #[test]
    fn answers_match_the_swift_model() {
        let fixture = read_fixture();
        let (cases, expected) = (&fixture["cases"], &fixture["expected"]);
        let mut failures = Vec::new();
        let defaults: Vec<Value> = defaults().iter().map(|search| value(search, false)).collect();
        if Value::Array(defaults) != expected["defaults"] {
            failures.push("defaults".to_owned());
        }
        for (case, answer) in cases["singles"].as_array().unwrap().iter().zip(expected["singles"].as_array().unwrap()) {
            let entry = search(case);
            let (query, title, other) =
                (case["query"].as_str().unwrap(), case["title"].as_str().unwrap(), case["other"].as_str().unwrap());
            let got = json!({
                "url": search_url(&entry.url_template, query),
                "usable": is_usable(&entry.keyword, &entry.url_template),
                "prefix": results_prefix(&entry.url_template),
                "normalized": normalized_keyword(&entry.keyword),
                "display": display_name(&entry.name, &entry.keyword),
                "title": results_title(title, &entry.name, &entry.keyword),
                "color": value(&with_current_default_color(entry.clone()), true),
                "same": same_address(&entry.url_template, other),
            });
            if &got != answer {
                failures.push(format!("single {case}: {got} != {answer}"));
            }
        }
        for (case, answer) in cases["matches"].as_array().unwrap().iter().zip(expected["matches"].as_array().unwrap()) {
            let searches = list(&case["list"]);
            let got =
                json!(matching(case["query"].as_str().unwrap(), &searches).map(|index| searches[index].id.clone()));
            if &got != answer {
                failures.push(format!("match {case}: {got} != {answer}"));
            }
        }
        for (case, answer) in cases["merges"].as_array().unwrap().iter().zip(expected["merges"].as_array().unwrap()) {
            let merged = merge(&list(&case["imported"]), &list(&case["current"]));
            let got = Value::Array(merged.iter().map(|search| value(search, true)).collect());
            if &got != answer {
                failures.push(format!("merge {case}: {got} != {answer}"));
            }
        }
        for (case, answer) in cases["chromium"].as_array().unwrap().iter().zip(expected["chromium"].as_array().unwrap())
        {
            let found = from_chromium(case["name"].as_str(), case["keyword"].as_str(), case["url"].as_str());
            let got = found.map_or(Value::Null, |search| value(&search, false));
            if &got != answer {
                failures.push(format!("chromium {case}: {got} != {answer}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} differences:\n{}",
            failures.len(),
            failures.iter().take(20).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}
