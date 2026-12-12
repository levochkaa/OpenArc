//! Text work around the on-device model: reading a fetched page's title, description, picture and prose from its
//! HTML, cutting text to a prompt's budget, and checking what the model wrote (titles, download names, tab
//! groups, link summaries, Instant Links plans) before the browser uses it. Patterns read as
//! `NSRegularExpression` reads them; text counts and trims as Swift's `String` and Foundation's character sets do.

use std::collections::HashSet;
use std::sync::OnceLock;

use crate::import::foundation::{character_count, characters, lowercased};
use crate::pattern::Pattern;
use crate::sync::text::{canonical, contains, has_suffix, trim};

/// About 1,500 tokens of page: the model's window is 4,096 tokens for instructions, page and answer together.
pub const PAGE_CHARACTER_LIMIT: u32 = 5000;

/// What a fetched page says about itself.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreMaxPageContent {
    pub title: Option<String>,
    pub description: Option<String>,
    pub site_name: Option<String>,
    /// An http or https address.
    pub image_url: Option<String>,
    /// The page's video for embedding (`og:video`), an http or https address.
    pub video_url: Option<String>,
    pub text: String,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreMaxTabGroup {
    pub name: String,
    pub tabs: Vec<i64>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreMaxLinkSummary {
    pub headline: String,
    pub points: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreInstantLinksLayout {
    Tabs,
    Split,
    Folder,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreInstantLinksPlan {
    pub searches: Vec<String>,
    pub results_per_search: i64,
    pub layout: CoreInstantLinksLayout,
    pub folder_name: String,
}

// MARK: - Foundation's text

/// `CharacterSet.whitespaces`: space separators and tab.
fn is_whitespace(character: char) -> bool {
    matches!(
        character,
        '\t' | ' ' | '\u{A0}' | '\u{1680}' | '\u{2000}'..='\u{200A}' | '\u{202F}' | '\u{205F}' | '\u{3000}'
    )
}

/// `CharacterSet.newlines`.
fn is_newline(character: char) -> bool {
    matches!(character, '\n'..='\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// `components(separatedBy: .newlines).first`.
fn first_line(text: &str) -> &str {
    text.split(is_newline).next().unwrap_or_default()
}

/// A compiled pattern, kept for the process.
macro_rules! pattern {
    ($source:expr, $case_insensitive:expr) => {{
        static PATTERN: OnceLock<Option<Pattern>> = OnceLock::new();
        PATTERN.get_or_init(|| Pattern::new(&$source, $case_insensitive)).as_ref()
    }};
}

/// `replacingOccurrences(of:with:options: .regularExpression)`: the text unchanged when the pattern does not compile.
fn replace(pattern: Option<&Pattern>, text: &str, with: &str) -> String {
    pattern.map_or_else(|| text.to_owned(), |pattern| pattern.replace_all(text, with))
}

fn first_group(pattern: Option<&Pattern>, text: &str) -> Option<String> {
    pattern?.first_group(text)
}

/// `\s+` to one space.
fn collapsed_spaces(text: &str) -> String {
    replace(pattern!(r"\s+", false), text, " ")
}

// MARK: - Pages

fn decoded_entity(entity: &str) -> Option<String> {
    let lowered = lowercased(entity);
    let named = match lowered.as_str() {
        "amp" => "&",
        "lt" => "<",
        "gt" => ">",
        "quot" => "\"",
        "#39" | "apos" => "'",
        "nbsp" => " ",
        "mdash" => "—",
        "ndash" => "–",
        "hellip" => "…",
        "rsquo" => "’",
        "lsquo" => "‘",
        "rdquo" => "”",
        "ldquo" => "“",
        _ => "",
    };
    if !named.is_empty() {
        return Some(named.to_owned());
    }
    let digits = lowered.strip_prefix('#')?;
    let value = match digits.strip_prefix('x') {
        Some(hex) => swift_unsigned(hex, 16)?,
        None => swift_unsigned(digits, 10)?,
    };
    char::from_u32(value).map(String::from)
}

/// `UInt32(text, radix:)`: an optional `+` or `-` sign, then digits; `-` only before zero.
fn swift_unsigned(text: &str, radix: u32) -> Option<u32> {
    let (negative, digits) = match text.as_bytes().first() {
        Some(b'+') => (false, &text[1..]),
        Some(b'-') => (true, &text[1..]),
        _ => (false, text),
    };
    if digits.is_empty() || !digits.chars().all(|digit| digit.is_digit(radix)) {
        return None;
    }
    let value = u32::from_str_radix(digits, radix).ok()?;
    (!negative || value == 0).then_some(value)
}

/// HTML entities in text: the common names, and decimal and hex character references, each found within ten
/// characters of its `&`.
fn decoded_text(text: &str) -> String {
    if !text.contains('&') {
        return text.to_owned();
    }
    let characters = characters(text);
    let mut result = String::with_capacity(text.len());
    let mut index = 0;
    while index < characters.len() {
        let semicolon = (characters[index] == "&")
            .then(|| characters[index..].iter().take(10).position(|character| *character == ";"))
            .flatten();
        let decoded = semicolon.and_then(|semicolon| {
            decoded_entity(&characters[index + 1..index + semicolon].concat()).map(|decoded| (decoded, semicolon))
        });
        match decoded {
            Some((decoded, semicolon)) => {
                result.push_str(&decoded);
                index += semicolon + 1;
            }
            None => {
                result.push_str(characters[index]);
                index += 1;
            }
        }
    }
    result
}

fn non_empty(text: &str) -> Option<String> {
    let collapsed = collapsed_spaces(trim(text));
    (!collapsed.is_empty()).then_some(collapsed)
}

fn meta_content(head: &str, names: &[&str]) -> Option<String> {
    for name in names {
        let patterns = [
            format!(r#"<meta[^>]*(?:property|name)\s*=\s*["']{name}["'][^>]*content\s*=\s*"([^"]*)""#),
            format!(r#"<meta[^>]*(?:property|name)\s*=\s*["']{name}["'][^>]*content\s*=\s*'([^']*)'"#),
            format!(r#"<meta[^>]*content\s*=\s*"([^"]*)"[^>]*(?:property|name)\s*=\s*["']{name}["']"#),
        ];
        for pattern in patterns {
            if let Some(value) = Pattern::new(&pattern, true)
                .and_then(|pattern| pattern.first_group(head))
                .map(|value| decoded_text(&value))
                .filter(|value| !value.is_empty())
            {
                return Some(value);
            }
        }
    }
    None
}

fn without_elements(html: &str, tags: &[&str]) -> String {
    tags.iter().fold(html.to_owned(), |html, tag| {
        replace(Pattern::new(&format!(r"<{tag}\b[^>]*>[\s\S]*?</{tag}>"), true).as_ref(), &html, " ")
    })
}

/// A page's title, description, picture and visible text, read from its HTML. The text prefers the page's
/// `article` or `main`, without scripts, styles, navigation and footers.
#[uniffi::export(name = "core_max_page_content")]
pub fn page_content(html: String, base_url: Option<String>) -> CoreMaxPageContent {
    let head = first_group(pattern!(r"<head[^>]*>([\s\S]*?)</head>", true), &html).unwrap_or_else(|| html.clone());
    let meta_title = meta_content(&head, &["og:title", "twitter:title"]);
    let document_title =
        first_group(pattern!(r"<title[^>]*>([\s\S]*?)</title>", true), &head).map(|title| decoded_text(&title));
    let description = meta_content(&head, &["og:description", "twitter:description", "description"]);
    let site_name = meta_content(&head, &["og:site_name", "application-name"]);
    let image_url = meta_content(&head, &["og:image", "og:image:url", "twitter:image"])
        .and_then(|image| crate::web_apps::absolute_url(&image, base_url.as_deref()))
        .filter(|(_, scheme)| matches!(scheme.as_deref(), Some("http" | "https")))
        .map(|(url, _)| url);
    let video_url = meta_content(&head, &["og:video:secure_url", "og:video:url", "og:video"])
        .and_then(|video| crate::web_apps::absolute_url(&video, base_url.as_deref()))
        .filter(|(_, scheme)| matches!(scheme.as_deref(), Some("http" | "https")))
        .map(|(url, _)| url);
    let body = first_group(pattern!(r"<body[^>]*>([\s\S]*)</body>", true), &html).unwrap_or_else(|| html.clone());
    let body = without_elements(&body, &["script", "style", "noscript", "svg", "template", "iframe", "head"]);
    let body = replace(pattern!(r"<!--[\s\S]*?-->", false), &body, " ");
    let main = first_group(pattern!(r"<article\b[^>]*>([\s\S]*?)</article>", true), &body)
        .or_else(|| first_group(pattern!(r"<main\b[^>]*>([\s\S]*?)</main>", true), &body));
    let content = match main {
        Some(main) => main,
        None => without_elements(&body, &["nav", "footer", "header", "aside", "form"]),
    };
    CoreMaxPageContent {
        title: meta_title.or(document_title).and_then(|title| non_empty(&title)),
        description: description.and_then(|description| non_empty(&description)),
        site_name: site_name.and_then(|name| non_empty(&name)),
        image_url,
        video_url,
        text: readable_text(content),
    }
}

/// The page's prose: its headings and paragraphs when it has enough of them, which leaves out menus, language
/// lists and link farms; otherwise all of its visible text.
#[uniffi::export(name = "core_max_readable_text")]
pub fn readable_text(html: String) -> String {
    let mut blocks = Vec::new();
    if let Some(pattern) = pattern!(r"<(p|h[1-3]|li|blockquote|dd)\b[^>]*>([\s\S]*?)</\1>", true) {
        let characters: Vec<char> = html.chars().collect();
        for found in pattern.matches(&characters) {
            let (Some((tag_start, tag_end)), Some((body_start, body_end))) = (found.groups[1], found.groups[2]) else {
                continue;
            };
            let tag = lowercased(&characters[tag_start..tag_end].iter().collect::<String>());
            let body: String = characters[body_start..body_end].iter().collect();
            let text = plain_text(body).replace('\n', " ");
            // List items are often menus: only sentences count.
            let minimum = if tag == "li" {
                60
            } else if tag.starts_with('h') {
                3
            } else {
                20
            };
            if character_count(&text) >= minimum {
                blocks.push(text);
            }
        }
    }
    let prose_length: usize = blocks.iter().map(|block| character_count(block)).filter(|count| *count >= 80).sum();
    if prose_length >= 400 { blocks.join("\n") } else { plain_text(html) }
}

/// The visible text of an HTML fragment, one line per block.
#[uniffi::export(name = "core_max_plain_text")]
pub fn plain_text(html: String) -> String {
    let text = replace(pattern!(r"<(br|/p|/div|/li|/h[1-6]|/tr|/section|/blockquote|/pre)\b[^>]*>", true), &html, "\n");
    // Footnote marks go; inline tags join their words without a space.
    let text = replace(pattern!(r"<sup\b[^>]*>[\s\S]*?</sup>", true), &text, "");
    let text = replace(
        pattern!(r"</?(a|span|b|i|em|strong|code|small|abbr|cite|mark|u|s|q|time|bdi|kbd)\b[^>]*>", true),
        &text,
        "",
    );
    let text = replace(pattern!(r"<[^>]+>", false), &text, " ");
    let text = decoded_text(&text);
    // `[ \t\u{00A0}]+` does not compile in ICU, so runs of spaces stay as Swift left them.
    text.split(is_newline)
        .map(|line| replace(pattern!(r"[ \t\u{00A0}]+", false), line, " "))
        .map(|line| line.trim_matches(is_whitespace).to_owned())
        .filter(|line| !line.is_empty())
        .collect::<Vec<_>>()
        .join("\n")
}

/// Text cut to a prompt's budget at a line or word end.
#[uniffi::export(name = "core_max_trimmed")]
pub fn trimmed(text: String, maximum_characters: u32) -> String {
    use unicode_segmentation::UnicodeSegmentation;
    let maximum = maximum_characters as usize;
    // One pass over the first characters: where the budget ends, and the last line and word ends before it.
    let (mut end, mut count, mut line, mut word) = (0, 0, None, None);
    for (offset, character) in text.grapheme_indices(true) {
        if count == maximum {
            let cut = line.filter(|&(index, _)| index > maximum / 2).or(word).map_or(end, |(_, offset)| offset);
            return text[..cut].to_owned();
        }
        match character {
            "\n" => line = Some((count, offset)),
            " " => word = Some((count, offset)),
            _ => {}
        }
        count += 1;
        end = offset + character.len();
    }
    text
}

// MARK: - The model's output

/// A model's short title, or `None` when it wrote nothing usable: no quotes, emoji decoration or trailing period,
/// at most 60 characters, and not the original title again.
#[uniffi::export(name = "core_max_cleaned_title")]
pub fn cleaned_title(title: String, original: String) -> Option<String> {
    let cleaned = first_line(trim(&title));
    let mut cleaned =
        cleaned.trim_matches(|character| "\"'“”‘’«»`*#".contains(character) || is_whitespace(character)).to_owned();
    if has_suffix(&cleaned, ".") && !has_suffix(&cleaned, "..") {
        let last = characters(&cleaned).last().map_or(0, |last| last.len());
        cleaned.truncate(cleaned.len() - last);
    }
    let cleaned = collapsed_spaces(&cleaned);
    let original = original.trim_matches(is_whitespace);
    let same_as_original = crate::mobile_search::folded(&cleaned) == crate::mobile_search::folded(original);
    (!cleaned.is_empty() && character_count(&cleaned) <= 60 && !same_as_original).then_some(cleaned)
}

/// `URL(fileURLWithPath:)`'s last path component and its extension: none when only dots come before the last
/// dot, or when the extension holds a space. `.` and `..` name the working directory and are not handled.
fn file_name_parts(path: &str) -> (String, String) {
    let trimmed = path.trim_end_matches('/');
    let name = if trimmed.is_empty() { "/" } else { trimmed.rsplit('/').next().unwrap_or_default() };
    let extension = match name.rfind('.') {
        Some(dot) if !name[..dot].bytes().all(|byte| byte == b'.') && !name[dot + 1..].contains(' ') => {
            &name[dot + 1..]
        }
        _ => "",
    };
    (name.to_owned(), extension.to_owned())
}

/// The new name for a downloaded file: the model's words with the original extension, safe for the file system,
/// or `None` to keep the old one.
#[uniffi::export(name = "core_max_download_file_name")]
pub fn download_file_name(suggested: String, original: String) -> Option<String> {
    let (original_name, extension) = file_name_parts(&original);
    let base = first_line(trim(&suggested));
    let mut base =
        base.trim_matches(|character| "\"'“”‘’`*".contains(character) || is_whitespace(character)).to_owned();
    if !extension.is_empty() && has_suffix(&lowercased(&base), &format!(".{}", lowercased(&extension))) {
        let keep = characters(&base).len().saturating_sub(characters(&extension).len() + 1);
        base = characters(&base)[..keep].concat();
    }
    let base = replace(pattern!(r#"[/\\:*?"<>|\x00-\x1F]"#, false), &base, " ");
    let base = collapsed_spaces(&base);
    let mut base = base.trim_matches(|character| character == '.' || is_whitespace(character)).to_owned();
    if character_count(&base) > 80 {
        base = characters(&base)[..80].concat().trim_matches(is_whitespace).to_owned();
    }
    if base.is_empty() {
        return None;
    }
    let name = if extension.is_empty() { base } else { format!("{base}.{extension}") };
    (name != original_name).then_some(name)
}

/// The model's tab groups made safe: names cleaned, unknown and repeated tabs dropped, groups of one tab left
/// ungrouped, at most `maximum_groups`.
#[uniffi::export(name = "core_max_tidy_groups")]
pub fn tidy_groups(groups: Vec<CoreMaxTabGroup>, tab_count: i64, maximum_groups: u32) -> Vec<CoreMaxTabGroup> {
    let mut used = HashSet::new();
    let mut result: Vec<CoreMaxTabGroup> = Vec::new();
    let mut names_seen = HashSet::new();
    for group in groups {
        let Some(name) = cleaned_title(group.name, String::new()).filter(|name| character_count(name) <= 32) else {
            continue;
        };
        let key = canonical(&lowercased(&name)).into_owned();
        let tabs: Vec<i64> =
            group.tabs.into_iter().filter(|tab| (0..tab_count).contains(tab) && used.insert(*tab)).collect();
        if tabs.len() < 2 {
            for tab in &tabs {
                used.remove(tab);
            }
            continue;
        }
        if names_seen.contains(&key)
            && let Some(existing) = result.iter_mut().find(|existing| canonical(&lowercased(&existing.name)) == key)
        {
            existing.tabs.extend(tabs);
            continue;
        }
        names_seen.insert(key);
        result.push(CoreMaxTabGroup { name, tabs });
    }
    result.truncate(maximum_groups as usize);
    result
}

/// `Character.isLetter || isNumber`: the first scalar is alphabetic or a number.
fn is_letter_or_number(character: &str) -> bool {
    use icu_properties::props::{Alphabetic, GeneralCategory, GeneralCategoryGroup};
    use icu_properties::{CodePointMapData, CodePointSetData};
    let Some(first) = character.chars().next() else { return false };
    CodePointSetData::new::<Alphabetic>().contains(first)
        || GeneralCategoryGroup::Number.contains(CodePointMapData::<GeneralCategory>::new().get(first))
}

/// A summary without repeats: points that say the headline or an earlier point again are dropped.
#[uniffi::export(name = "core_max_cleaned_summary")]
pub fn cleaned_summary(summary: CoreMaxLinkSummary) -> CoreMaxLinkSummary {
    let key = |text: &str| {
        let lowered = lowercased(text);
        canonical(
            &characters(&lowered).into_iter().filter(|character| is_letter_or_number(character)).collect::<String>(),
        )
        .into_owned()
    };
    let headline = trim(&summary.headline).to_owned();
    let mut seen = HashSet::from([key(&headline)]);
    let points = summary
        .points
        .iter()
        .map(|point| {
            point
                .trim_matches(|character| {
                    "•-–* ".contains(character) || crate::sync::text::is_whitespace_or_newline(character)
                })
                .to_owned()
        })
        .filter(|point| !point.is_empty() && seen.insert(key(point)))
        .collect();
    CoreMaxLinkSummary { headline, points }
}

/// A 5-Second Preview's summary as text to share: the page's title, the headline, the points as a list and the link,
/// in blocks apart.
#[uniffi::export(name = "core_max_link_summary_share_text")]
pub fn link_summary_share_text(url: String, title: Option<String>, summary: CoreMaxLinkSummary) -> String {
    let mut lead = Vec::new();
    if let Some(title) = title.as_deref().map(str::trim).filter(|title| !title.is_empty()) {
        lead.push(title.to_owned());
    }
    let headline = summary.headline.trim();
    if !headline.is_empty() {
        lead.push(headline.to_owned());
    }
    let points: Vec<String> = summary
        .points
        .iter()
        .map(|point| point.trim())
        .filter(|point| !point.is_empty())
        .map(|point| format!("• {point}"))
        .collect();
    [lead.join("\n"), points.join("\n"), url.trim().to_owned()]
        .into_iter()
        .filter(|block| !block.is_empty())
        .collect::<Vec<_>>()
        .join("\n\n")
}

/// The model's Instant Links plan, checked: queries without addresses or repeats, at most five pages in all, the
/// typed text when nothing is left.
#[uniffi::export(name = "core_max_instant_links_plan")]
pub fn instant_links_plan(plan: CoreInstantLinksPlan, query: String) -> CoreInstantLinksPlan {
    let mut seen = HashSet::new();
    let mut searches: Vec<String> = plan
        .searches
        .iter()
        .map(|search| trim(search).to_owned())
        .filter(|search| {
            !search.is_empty() && !contains(search, "://") && seen.insert(canonical(&lowercased(search)).into_owned())
        })
        .collect();
    if searches.is_empty() {
        searches = vec![trim(&query).to_owned()];
    }
    searches.truncate(5);
    let count = searches.len() as i64;
    let results_per_search = plan.results_per_search.max(1).min((5 / count).max(1));
    let layout = if plan.layout == CoreInstantLinksLayout::Split && count * results_per_search > 4 {
        CoreInstantLinksLayout::Tabs
    } else {
        plan.layout
    };
    CoreInstantLinksPlan { searches, results_per_search, layout, folder_name: trim(&plan.folder_name).to_owned() }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn a_summary_shares_as_text_with_its_link() {
        let summary = CoreMaxLinkSummary {
            headline: " Rust 2.0 ships. ".into(),
            points: vec!["Faster builds".into(), " ".into(), "New editions".into()],
        };
        assert_eq!(
            link_summary_share_text("https://example.com/a".into(), Some("Release notes".into()), summary),
            "Release notes\nRust 2.0 ships.\n\n• Faster builds\n• New editions\n\nhttps://example.com/a"
        );
        let bare = CoreMaxLinkSummary { headline: "Only this.".into(), points: Vec::new() };
        assert_eq!(
            link_summary_share_text("https://example.com".into(), None, bare),
            "Only this.\n\nhttps://example.com"
        );
    }

    #[test]
    fn sharing_skips_empty_sections_and_keeps_unicode_and_url_fragments() {
        let summary = CoreMaxLinkSummary { headline: "  ".into(), points: vec!["  Кофе ☕  ".into()] };
        let url = "https://example.test/a#section";
        assert_eq!(link_summary_share_text(url.into(), Some("  ".into()), summary), format!("• Кофе ☕\n\n{url}"));
    }

    fn strings(value: &Value) -> Vec<String> {
        value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
    }

    fn layout(raw: &str) -> CoreInstantLinksLayout {
        match raw {
            "split" => CoreInstantLinksLayout::Split,
            "folder" => CoreInstantLinksLayout::Folder,
            _ => CoreInstantLinksLayout::Tabs,
        }
    }

    fn layout_name(layout: CoreInstantLinksLayout) -> &'static str {
        match layout {
            CoreInstantLinksLayout::Tabs => "tabs",
            CoreInstantLinksLayout::Split => "split",
            CoreInstantLinksLayout::Folder => "folder",
        }
    }

    /// `BrowserMaxText`'s answers over made-up pages and model output (`tests/fixtures/max-text-cases.json.gz`);
    /// `OPENARC_MAX_TEXT_FIXTURE` names a larger file.
    #[test]
    fn answers_match_the_swift_ones() {
        let path = std::env::var("OPENARC_MAX_TEXT_FIXTURE")
            .map_or_else(|_| crate::manifest_dir().join("tests/fixtures/max-text-cases.json.gz"), Into::into);
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["input"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let text = |name: &str| case[name].as_str().unwrap().to_owned();
            let base = text("base");
            let content = page_content(text("html"), (!base.is_empty()).then_some(base));
            let groups = case["groups"]
                .as_array()
                .unwrap()
                .iter()
                .map(|group| CoreMaxTabGroup {
                    name: group["name"].as_str().unwrap().to_owned(),
                    tabs: group["tabs"].as_array().unwrap().iter().map(|tab| tab.as_i64().unwrap()).collect(),
                })
                .collect();
            let summary =
                cleaned_summary(CoreMaxLinkSummary { headline: text("headline"), points: strings(&case["points"]) });
            let plan = instant_links_plan(
                CoreInstantLinksPlan {
                    searches: strings(&case["plan"]["searches"]),
                    results_per_search: case["plan"]["results"].as_i64().unwrap(),
                    layout: layout(case["plan"]["layout"].as_str().unwrap()),
                    folder_name: case["plan"]["folder"].as_str().unwrap().to_owned(),
                },
                text("query"),
            );
            let got = json!({
                "content": {"title": content.title, "description": content.description, "siteName": content.site_name, "image": content.image_url, "text": content.text},
                "plain": plain_text(text("html")),
                "trimmed": trimmed(text("text"), case["limit"].as_u64().unwrap() as u32),
                "title": cleaned_title(text("title"), text("original")),
                "file": download_file_name(text("suggested"), text("file")),
                "groups": tidy_groups(groups, case["tabCount"].as_i64().unwrap(), 6).iter().map(|group| json!({"name": group.name, "tabs": group.tabs})).collect::<Vec<_>>(),
                "summary": {"headline": summary.headline, "points": summary.points},
                "plan": {"searches": plan.searches, "results": plan.results_per_search, "layout": layout_name(plan.layout), "folder": plan.folder_name},
            });
            for field in ["content", "plain", "trimmed", "title", "file", "groups", "summary", "plan"] {
                if got[field] != want[field] {
                    failures.push(format!("case {number} {field}:\n  got  {}\n  want {}", got[field], want[field]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(6)].join("\n")
        );
    }
}
