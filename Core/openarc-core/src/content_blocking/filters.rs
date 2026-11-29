//! The Adblock Plus filter syntax that EasyList and its sibling lists use. A rule with an option or a selector
//! the engine cannot honor is left out whole, so it never blocks more than its authors meant. Lines are read
//! character by character as Swift reads them: a character is a grapheme cluster.

use unicode_segmentation::UnicodeSegmentation;

use crate::import::foundation::lowercased;
use crate::sync::text::{has_prefix, has_suffix, is_whitespace, same};

/// The kinds of request a network filter names, one bit each.
pub mod types {
    pub const SCRIPT: u16 = 1 << 0;
    pub const IMAGE: u16 = 1 << 1;
    pub const STYLESHEET: u16 = 1 << 2;
    pub const OBJECT: u16 = 1 << 3;
    pub const XML_HTTP_REQUEST: u16 = 1 << 4;
    pub const SUBDOCUMENT: u16 = 1 << 5;
    pub const PING: u16 = 1 << 6;
    pub const MEDIA: u16 = 1 << 7;
    pub const FONT: u16 = 1 << 8;
    pub const WEBSOCKET: u16 = 1 << 9;
    pub const OTHER: u16 = 1 << 10;
    /// Every request but a page's own document, which a filter without type options covers.
    pub const ALL: u16 = (1 << 11) - 1;
}

fn option_type(name: &str) -> Option<u16> {
    Some(match name {
        "script" => types::SCRIPT,
        "image" => types::IMAGE,
        "stylesheet" | "css" => types::STYLESHEET,
        "object" | "object-subrequest" => types::OBJECT,
        "xmlhttprequest" | "xhr" => types::XML_HTTP_REQUEST,
        "subdocument" | "frame" => types::SUBDOCUMENT,
        "ping" | "beacon" => types::PING,
        "media" => types::MEDIA,
        "font" => types::FONT,
        "websocket" => types::WEBSOCKET,
        "other" => types::OTHER,
        _ => return None,
    })
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreFilterAnchor {
    None,
    /// `|`: the URL starts with the pattern.
    Start,
    /// `||`: the pattern starts at the host or at one of its labels.
    Host,
}

/// What an exception with a document option turns off on matching pages.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreDocumentOption {
    /// Every filter of the list.
    Document,
    /// Element hiding.
    ElementHiding,
    /// Element hiding that names no site.
    GenericHiding,
}

/// One request rule: a URL pattern with anchors and wildcards, and the options it keeps.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNetworkFilter {
    pub pattern: String,
    pub anchor: CoreFilterAnchor,
    pub end_anchor: bool,
    pub is_exception: bool,
    pub is_important: bool,
    pub match_case: bool,
    /// `None` matches both; true only requests to other sites; false only to the page's own.
    pub third_party: Option<bool>,
    pub types: u16,
    pub included_domains: Vec<String>,
    pub excluded_domains: Vec<String>,
    pub document_options: Vec<CoreDocumentOption>,
}

impl CoreNetworkFilter {
    fn new() -> Self {
        Self {
            pattern: String::new(),
            anchor: CoreFilterAnchor::None,
            end_anchor: false,
            is_exception: false,
            is_important: false,
            match_case: false,
            third_party: None,
            types: types::ALL,
            included_domains: Vec::new(),
            excluded_domains: Vec::new(),
            document_options: Vec::new(),
        }
    }

    /// The host of a pattern that is a host with a separator after it, as in `||ads.example^`.
    pub fn host_only_pattern(&self) -> Option<&str> {
        if self.anchor != CoreFilterAnchor::Host || self.end_anchor || !has_suffix(&self.pattern, "^") {
            return None;
        }
        let host = &self.pattern[..self.pattern.len() - 1];
        (!host.is_empty() && host.bytes().all(is_host_byte)).then_some(host)
    }
}

/// One element hiding rule: a CSS selector and the sites it applies to.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreCosmeticFilter {
    pub selector: String,
    pub included_domains: Vec<String>,
    pub excluded_domains: Vec<String>,
    pub is_exception: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreFilterLine {
    Network { filter: CoreNetworkFilter },
    Cosmetic { filter: CoreCosmeticFilter },
    Skipped,
    Comment,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct CoreParsedFilterList {
    pub network_filters: Vec<CoreNetworkFilter>,
    pub cosmetic_filters: Vec<CoreCosmeticFilter>,
    /// Rules in a syntax the engine leaves out, such as regular expressions, redirects, scriptlets and
    /// procedural selectors.
    pub skipped_rule_count: u32,
}

/// Letters, digits, dots and dashes: a host as filter lists write it.
pub(crate) fn is_host_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'.' || byte == b'-'
}

/// `trimmingCharacters(in: .whitespaces)`.
fn trim(text: &str) -> &str {
    text.trim_matches(is_whitespace)
}

/// The text's characters: bytes for ASCII, which holds no `\r\n` inside a line, else grapheme clusters.
fn characters(text: &str) -> Vec<&str> {
    if text.is_ascii() {
        (0..text.len()).map(|index| &text[index..=index]).collect()
    } else {
        text.graphemes(true).collect()
    }
}

fn joined(characters: &[&str]) -> String {
    characters.concat()
}

fn starts_with(characters: &[&str], prefix: &str) -> bool {
    let wanted = self::characters(prefix);
    characters.len() >= wanted.len() && characters.iter().zip(&wanted).all(|(left, right)| same(left, right))
}

fn ends_with(characters: &[&str], suffix: &str) -> bool {
    let wanted = self::characters(suffix);
    characters.len() >= wanted.len()
        && characters[characters.len() - wanted.len()..].iter().zip(&wanted).all(|(left, right)| same(left, right))
}

/// Swift's `contains` on strings: a run of characters equal to the needle's.
fn contains(characters: &[&str], needle: &str) -> bool {
    let wanted = self::characters(needle);
    wanted.is_empty()
        || characters
            .windows(wanted.len())
            .any(|window| window.iter().zip(&wanted).all(|(left, right)| same(left, right)))
}

/// `split(separator:)`: the runs between separators, empty ones left out.
fn split<'a>(characters: &[&'a str], separator: &str) -> Vec<Vec<&'a str>> {
    characters
        .split(|character| *character == separator)
        .filter(|part| !part.is_empty())
        .map(<[&str]>::to_vec)
        .collect()
}

/// The text without its first character.
fn drop_first(text: &str) -> String {
    let characters = characters(text);
    joined(characters.get(1..).unwrap_or_default())
}

pub fn parse(text: &str) -> CoreParsedFilterList {
    let mut list = CoreParsedFilterList::default();
    for line in lines(text) {
        match parse_line(line) {
            CoreFilterLine::Network { filter } => list.network_filters.push(filter),
            CoreFilterLine::Cosmetic { filter } => list.cosmetic_filters.push(filter),
            CoreFilterLine::Skipped => list.skipped_rule_count += 1,
            CoreFilterLine::Comment => {}
        }
    }
    list
}

/// `enumerateLines`: lines end at `\n`, `\r`, `\r\n`, U+0085, U+2028 or U+2029.
pub(crate) fn lines(text: &str) -> Vec<&str> {
    let mut lines = Vec::new();
    let mut start = 0;
    let mut characters = text.char_indices().peekable();
    while let Some((index, character)) = characters.next() {
        if matches!(character, '\n' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}') {
            lines.push(&text[start..index]);
            let mut end = index + character.len_utf8();
            if character == '\r' && characters.peek().is_some_and(|(_, next)| *next == '\n') {
                characters.next();
                end += 1;
            }
            start = end;
        }
    }
    if start < text.len() {
        lines.push(&text[start..]);
    }
    lines
}

pub fn parse_line(raw: &str) -> CoreFilterLine {
    let line = trim(raw);
    if line.is_empty() || has_prefix(line, "!") || has_prefix(line, "[") {
        return CoreFilterLine::Comment;
    }
    let characters = characters(line);
    if let Some((kind, start, end)) = cosmetic_separator(&characters) {
        return parse_cosmetic(&characters, kind, start, end);
    }
    parse_network(&characters)
}

/// Lowercased ASCII domains of a `domain=` option or a cosmetic rule's prefix. `None` when one cannot be
/// honored, such as `example.*`.
pub(crate) fn parse_domains(list: &[&str], separator: &str) -> Option<(Vec<String>, Vec<String>)> {
    let mut included = Vec::new();
    let mut excluded = Vec::new();
    for raw in split(list, separator) {
        let mut domain = lowercased(trim(&joined(&raw)));
        let is_excluded = has_prefix(&domain, "~");
        if is_excluded {
            domain = drop_first(&domain);
        }
        if domain.is_empty()
            || has_prefix(&domain, ".")
            || has_suffix(&domain, ".")
            || !domain.bytes().all(is_host_byte)
        {
            return None;
        }
        if is_excluded {
            excluded.push(domain);
        } else {
            included.push(domain);
        }
    }
    Some((included, excluded))
}

#[derive(Clone, Copy, PartialEq)]
enum CosmeticSeparator {
    Hide,
    Exception,
    Unsupported,
}

/// Selectors that only uBlock Origin or Adblock Plus scripts understand.
const PROCEDURAL_MARKERS: [&str; 23] = [
    ":-abp-",
    ":has-text(",
    ":xpath(",
    ":upward(",
    ":remove(",
    ":style(",
    ":matches-css",
    ":min-text-length(",
    ":watch-attr(",
    ":matches-path(",
    ":matches-attr(",
    ":matches-prop(",
    ":matches-media(",
    ":others(",
    ":shadow(",
    ":nth-ancestor(",
    ":remove-attr(",
    ":remove-class(",
    ":contains(",
    ":if(",
    ":if-not(",
    ":properties(",
    ":spath(",
];

/// The separator of a cosmetic rule, found at the line's first `#`: its kind and its characters' range.
fn cosmetic_separator(characters: &[&str]) -> Option<(CosmeticSeparator, usize, usize)> {
    let hash = characters.iter().position(|character| *character == "#")?;
    let rest = &characters[hash..];
    let forms = [
        ("#@#", CosmeticSeparator::Exception),
        ("##", CosmeticSeparator::Hide),
        ("#?#", CosmeticSeparator::Unsupported),
        ("#@?#", CosmeticSeparator::Unsupported),
        ("#$#", CosmeticSeparator::Unsupported),
        ("#@$#", CosmeticSeparator::Unsupported),
        ("#%#", CosmeticSeparator::Unsupported),
        ("#@%#", CosmeticSeparator::Unsupported),
        ("#$?#", CosmeticSeparator::Unsupported),
        ("#@$?#", CosmeticSeparator::Unsupported),
    ];
    forms.iter().find(|(form, _)| starts_with(rest, form)).map(|(form, kind)| (*kind, hash, hash + form.len()))
}

fn parse_cosmetic(characters: &[&str], kind: CosmeticSeparator, start: usize, end: usize) -> CoreFilterLine {
    if kind == CosmeticSeparator::Unsupported {
        return CoreFilterLine::Skipped;
    }
    let selector = trim(&joined(&characters[end..])).to_owned();
    if !is_supported_selector(&selector) {
        return CoreFilterLine::Skipped;
    }
    let Some((included_domains, excluded_domains)) = parse_domains(&characters[..start], ",") else {
        return CoreFilterLine::Skipped;
    };
    CoreFilterLine::Cosmetic {
        filter: CoreCosmeticFilter {
            selector,
            included_domains,
            excluded_domains,
            is_exception: kind == CosmeticSeparator::Exception,
        },
    }
}

/// Plain CSS with balanced brackets, quotes and parentheses; scriptlets, HTML filters and procedural
/// operators are left out.
fn is_supported_selector(selector: &str) -> bool {
    if selector.is_empty()
        || !selector.is_ascii()
        || selector.starts_with("+js(")
        || selector.starts_with('^')
        || selector.contains(['{', '}', '\\'])
    {
        return false;
    }
    let lowercased = selector.to_ascii_lowercase();
    if PROCEDURAL_MARKERS.iter().any(|marker| lowercased.contains(marker)) {
        return false;
    }
    let mut depth = 0i32;
    let mut bracket_depth = 0i32;
    let mut quote: Option<u8> = None;
    for byte in selector.bytes() {
        if let Some(open) = quote {
            if byte == open {
                quote = None;
            }
            continue;
        }
        match byte {
            b'"' | b'\'' => quote = Some(byte),
            b'(' => depth += 1,
            b')' => {
                depth -= 1;
                if depth < 0 {
                    return false;
                }
            }
            b'[' => bracket_depth += 1,
            b']' => {
                bracket_depth -= 1;
                if bracket_depth < 0 {
                    return false;
                }
            }
            _ => {}
        }
    }
    depth == 0 && bracket_depth == 0 && quote.is_none()
}

fn parse_network(line: &[&str]) -> CoreFilterLine {
    let mut body = line;
    let mut filter = CoreNetworkFilter::new();
    if starts_with(body, "@@") {
        filter.is_exception = true;
        body = &body[2..];
    }
    if let Some(dollar) = body.iter().rposition(|character| *character == "$") {
        let options = &body[dollar + 1..];
        if !options.is_empty() && !contains(options, "/") {
            if !apply_options(options, &mut filter) {
                return CoreFilterLine::Skipped;
            }
            body = &body[..dollar];
        }
    }
    // `/…/` is a regular expression. One of plain words and slashes is the same text found anywhere; others
    // are left out.
    if body.len() > 2 && starts_with(body, "/") && ends_with(body, "/") {
        let inner = &body[1..body.len() - 1];
        let plain = inner
            .iter()
            .flat_map(|character| character.bytes())
            .all(|byte| (is_host_byte(byte) && byte != b'.') || byte == b'/' || byte == b'_');
        if !plain {
            return CoreFilterLine::Skipped;
        }
        body = inner;
    }
    if starts_with(body, "||") {
        filter.anchor = CoreFilterAnchor::Host;
        body = &body[2..];
    } else if starts_with(body, "|") {
        filter.anchor = CoreFilterAnchor::Start;
        body = &body[1..];
    }
    if ends_with(body, "|") {
        filter.end_anchor = true;
        body = &body[..body.len() - 1];
    }
    let text = joined(body);
    if !text.is_ascii() || text.contains(' ') {
        return CoreFilterLine::Skipped;
    }
    let mut pattern = if filter.match_case { text } else { text.to_ascii_lowercase() };
    while pattern.contains("**") {
        pattern = pattern.replace("**", "*");
    }
    if filter.anchor == CoreFilterAnchor::None {
        pattern = pattern.trim_start_matches('*').to_owned();
    }
    if !filter.end_anchor {
        pattern = pattern.trim_end_matches('*').to_owned();
    }
    // A rule that names no URL and no site would block everything.
    if pattern.is_empty() && filter.included_domains.is_empty() {
        return CoreFilterLine::Skipped;
    }
    filter.pattern = pattern;
    if filter.types == 0 && filter.document_options.is_empty() {
        return CoreFilterLine::Skipped;
    }
    CoreFilterLine::Network { filter }
}

/// Applies the options after `$`; false when one cannot be honored.
fn apply_options(options: &[&str], filter: &mut CoreNetworkFilter) -> bool {
    let mut included = 0u16;
    let mut excluded = 0u16;
    let mut names_document = false;
    for raw in split(options, ",") {
        let option = trim(&joined(&raw)).to_owned();
        let lowercase = lowercased(&option);
        let negated = has_prefix(&lowercase, "~");
        let name = if negated { drop_first(&lowercase) } else { lowercase };
        if let Some(kind) = name.is_ascii().then(|| option_type(&name)).flatten() {
            if negated {
                excluded |= kind;
            } else {
                included |= kind;
            }
            continue;
        }
        match name.as_str() {
            "third-party" | "3p" => filter.third_party = Some(!negated),
            "first-party" | "1p" => filter.third_party = Some(negated),
            "match-case" => filter.match_case = !negated,
            "important" => filter.is_important = true,
            "document" | "doc" => {
                if negated {
                    continue;
                }
                // A blocked page would show only an error; such rules are left out.
                if !filter.is_exception {
                    return false;
                }
                names_document = true;
                filter.document_options.push(CoreDocumentOption::Document);
            }
            "elemhide" | "ehide" | "generichide" | "ghide" => {
                if !filter.is_exception || negated {
                    return false;
                }
                names_document = true;
                filter.document_options.push(if name.starts_with('e') {
                    CoreDocumentOption::ElementHiding
                } else {
                    CoreDocumentOption::GenericHiding
                });
            }
            _ => {
                if negated || !(has_prefix(&name, "domain=") || has_prefix(&name, "from=")) {
                    return false;
                }
                let characters = characters(&option);
                let value = match characters.iter().position(|character| *character == "=") {
                    Some(equals) if equals + 1 < characters.len() => &characters[equals + 1..],
                    Some(equals) if equals > 0 => &characters[..equals],
                    _ => &characters[..],
                };
                let Some((included_domains, excluded_domains)) = parse_domains(value, "|") else {
                    return false;
                };
                filter.included_domains = included_domains;
                filter.excluded_domains = excluded_domains;
            }
        }
    }
    if included != 0 {
        filter.types = included & !excluded;
    } else if excluded != 0 {
        filter.types = types::ALL & !excluded;
    } else if names_document {
        filter.types = 0;
    }
    true
}
