//! One filter list, ready to answer for requests and pages. Network filters are indexed so a request checks
//! only the few that could match: by the host a `||host^` filter names, or by the rarest whole word of its
//! pattern, which every URL it matches must also hold.

use std::borrow::Cow;
use std::sync::Arc;

use crate::fasthash::{FastMap, FastSet};
use crate::sync::text::{canonical, has_suffix};
use crate::web::domain::registrable_domain;

use super::blocker::{SharedSheet, escaped_css};
use super::filters::{
    CoreCosmeticFilter, CoreDocumentOption, CoreFilterAnchor, CoreNetworkFilter, CoreParsedFilterList, types,
};

/// A request as the filters see it: its URL, the site of the document that asked for it, and its kind.
pub(crate) struct Request {
    url: Vec<u8>,
    lowercased: Vec<u8>,
    host_start: usize,
    host_end: usize,
    pub host: String,
    pub source_host: String,
    pub kind: u16,
    pub is_third_party: bool,
}

const SCHEMES: [&[u8]; 4] = [b"http://", b"https://", b"ws://", b"wss://"];

/// The range of the host in an http, https, ws or wss URL.
fn host_range(url: &[u8]) -> Option<(usize, usize)> {
    let scheme = SCHEMES.iter().find(|scheme| {
        url.len() > scheme.len() && scheme.iter().zip(url).all(|(want, byte)| *want == byte.to_ascii_lowercase())
    })?;
    let mut start = scheme.len();
    let mut end = start;
    while end < url.len() && !matches!(url[end], b'/' | b'?' | b'#') {
        end += 1;
    }
    // Credentials before the host: `user:password@host`.
    if let Some(at) = url[start..end].iter().rposition(|&byte| byte == b'@') {
        start += at + 1;
    }
    let mut host_end = start;
    while host_end < end && url[host_end] != b':' {
        host_end += 1;
    }
    (host_end > start).then_some((start, host_end))
}

/// The lowercased host of an http, https, ws or wss URL.
pub(crate) fn url_host(url: &str) -> Option<String> {
    let bytes = url.as_bytes();
    let (start, end) = host_range(bytes)?;
    Some(String::from_utf8_lossy(&bytes[start..end].to_ascii_lowercase()).into_owned())
}

impl Request {
    /// `None` for URLs that are not web requests, such as `data:` or the browser's own pages.
    pub fn new(url: &str, source_host: String, kind: u16, is_third_party: bool) -> Option<Self> {
        let url = url.as_bytes().to_vec();
        let (host_start, host_end) = host_range(&url)?;
        let lowercased = url.to_ascii_lowercase();
        let host = String::from_utf8_lossy(&lowercased[host_start..host_end]).into_owned();
        Some(Self { url, lowercased, host_start, host_end, host, source_host, kind, is_third_party })
    }

    /// A request with the party read from the registrable domains of its host and its source's.
    pub fn from_source(url: &str, source_url: Option<&str>, kind: u16) -> Option<Self> {
        let mut request = Self::new(url, String::new(), kind, false)?;
        request.source_host = source_url.and_then(url_host).unwrap_or_default();
        request.is_third_party = !request.source_host.is_empty()
            && !crate::sync::text::same(
                &registrable_domain(request.source_host.clone()),
                &registrable_domain(request.host.clone()),
            );
        Some(request)
    }
}

/// `host` is `domain` or one of its subdomains.
pub(crate) fn is_or_is_subdomain(host: &str, domain: &str) -> bool {
    if !has_suffix(host, domain) {
        return false;
    }
    let extra = host.len() as isize - domain.len() as isize;
    extra == 0 || (extra > 0 && host.as_bytes()[(extra - 1) as usize] == b'.')
}

/// The host and every parent domain, longest first: each part after a `.` character.
pub(crate) fn host_and_parents(host: &str) -> Vec<String> {
    use unicode_segmentation::UnicodeSegmentation;
    let mut result = vec![host.to_owned()];
    let dots: Vec<usize> = if host.is_ascii() {
        host.match_indices('.').map(|(index, _)| index).collect()
    } else {
        host.grapheme_indices(true).filter(|(_, grapheme)| *grapheme == ".").map(|(index, _)| index).collect()
    };
    for dot in dots {
        let rest = &host[dot + 1..];
        if !rest.is_empty() {
            result.push(rest.to_owned());
        }
    }
    result
}

/// Text and lists that never change again, without the room to grow: a phone keeps tens of thousands of them.
type Domains = Box<[Box<str>]>;

fn boxed(domains: &[String]) -> Domains {
    domains.iter().map(|domain| domain.as_str().into()).collect()
}

fn domains_match(host: &str, included: &[Box<str>], excluded: &[Box<str>]) -> bool {
    if !included.is_empty() && !included.iter().any(|domain| is_or_is_subdomain(host, domain)) {
        return false;
    }
    !excluded.iter().any(|domain| is_or_is_subdomain(host, domain))
}

/// A network filter ready to match: its pattern carries a leading `*` unless anchored and a trailing `*`
/// unless the URL must end there.
pub(crate) struct Compiled {
    pattern: Box<[u8]>,
    anchor: CoreFilterAnchor,
    match_case: bool,
    third_party: Option<bool>,
    types: u16,
    included_domains: Domains,
    excluded_domains: Domains,
}

/// `^` matches anything but a letter, a digit, `_`, `-`, `.` and `%`, or the URL's end.
fn is_separator(byte: u8) -> bool {
    !(byte.is_ascii_alphanumeric() || matches!(byte, b'_' | b'-' | b'.' | b'%'))
}

/// Wildcard match of the whole text from `start`: `*` takes any run, `^` one separator.
pub fn glob_match(pattern: &[u8], text: &[u8], start: usize) -> bool {
    let mut text_index = start;
    let mut pattern_index = 0;
    let mut star: Option<usize> = None;
    let mut mark = 0;
    while text_index < text.len() {
        if pattern_index < pattern.len() {
            let byte = pattern[pattern_index];
            if byte == b'*' {
                if pattern_index == pattern.len() - 1 {
                    return true;
                }
                star = Some(pattern_index);
                mark = text_index;
                pattern_index += 1;
                continue;
            }
            if byte == text[text_index] || (byte == b'^' && is_separator(text[text_index])) {
                text_index += 1;
                pattern_index += 1;
                continue;
            }
        }
        let Some(star) = star else {
            return false;
        };
        pattern_index = star + 1;
        mark += 1;
        text_index = mark;
    }
    while pattern_index < pattern.len() && matches!(pattern[pattern_index], b'*' | b'^') {
        pattern_index += 1;
    }
    pattern_index == pattern.len()
}

impl Compiled {
    fn new(filter: &CoreNetworkFilter) -> Self {
        let given = filter.pattern.as_bytes();
        let opens = filter.anchor == CoreFilterAnchor::None && given.first() != Some(&b'*');
        let closes = !filter.end_anchor && given.last() != Some(&b'*') && !(given.is_empty() && opens);
        // Exactly the room it takes, so that boxing it moves nothing.
        let mut pattern = Vec::with_capacity(given.len() + usize::from(opens) + usize::from(closes));
        if opens {
            pattern.push(b'*');
        }
        pattern.extend_from_slice(given);
        if closes {
            pattern.push(b'*');
        }
        Self {
            pattern: pattern.into(),
            anchor: filter.anchor,
            match_case: filter.match_case,
            third_party: filter.third_party,
            types: filter.types,
            included_domains: boxed(&filter.included_domains),
            excluded_domains: boxed(&filter.excluded_domains),
        }
    }

    fn matches(&self, request: &Request) -> bool {
        if self.types & request.kind != request.kind {
            return false;
        }
        if self.third_party.is_some_and(|third_party| third_party != request.is_third_party) {
            return false;
        }
        if (!self.included_domains.is_empty() || !self.excluded_domains.is_empty())
            && !domains_match(&request.source_host, &self.included_domains, &self.excluded_domains)
        {
            return false;
        }
        self.matches_url(request)
    }

    /// A document exception names the page's own URL and the sites it applies on.
    fn matches_document(&self, request: &Request) -> bool {
        if (!self.included_domains.is_empty() || !self.excluded_domains.is_empty())
            && !domains_match(&request.host, &self.included_domains, &self.excluded_domains)
        {
            return false;
        }
        self.matches_url(request)
    }

    fn matches_url(&self, request: &Request) -> bool {
        let text = if self.match_case { &request.url } else { &request.lowercased };
        match self.anchor {
            CoreFilterAnchor::None | CoreFilterAnchor::Start => glob_match(&self.pattern, text, 0),
            CoreFilterAnchor::Host => {
                if glob_match(&self.pattern, text, request.host_start) {
                    return true;
                }
                (request.host_start..request.host_end).any(|index| {
                    text[index] == b'.' && index + 1 < request.host_end && glob_match(&self.pattern, text, index + 1)
                })
            }
        }
    }
}

/// FNV-1a of a word.
fn hash(bytes: &[u8]) -> u64 {
    bytes
        .iter()
        .fold(0xCBF2_9CE4_8422_2325u64, |hash, &byte| (hash ^ u64::from(byte)).wrapping_mul(0x0000_0100_0000_01B3))
}

fn is_token_byte(byte: u8) -> bool {
    byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'%'
}

/// Whole words of the pattern: a word that touches `*`, or the pattern's unanchored edge, may be part of a
/// longer word in the URL.
fn push_pattern_tokens(filter: &CoreNetworkFilter, tokens: &mut Vec<u64>) {
    // Only a pattern that minds its case has any capitals.
    let pattern = if filter.match_case {
        Cow::Owned(filter.pattern.to_ascii_lowercase().into_bytes())
    } else {
        Cow::Borrowed(filter.pattern.as_bytes())
    };
    let mut start: Option<usize> = None;
    for index in 0..=pattern.len() {
        if index < pattern.len() && is_token_byte(pattern[index]) {
            start.get_or_insert(index);
            continue;
        }
        let Some(begin) = start.take() else {
            continue;
        };
        let left = if begin == 0 { filter.anchor != CoreFilterAnchor::None } else { pattern[begin - 1] != b'*' };
        let right = if index == pattern.len() { filter.end_anchor } else { pattern[index] != b'*' };
        if left && right && index - begin >= 2 {
            tokens.push(hash(&pattern[begin..index]));
        }
    }
}

pub(crate) struct FilterSet {
    filters: Vec<Compiled>,
    by_host: FastMap<u64, Vec<u32>>,
    by_token: FastMap<u64, Vec<u32>>,
    fallback: Vec<u32>,
}

impl FilterSet {
    fn new(filters: &[&CoreNetworkFilter]) -> Self {
        let mut by_host: FastMap<u64, Vec<u32>> = FastMap::default();
        // The words of every filter in one list, and where each filter's are in it; none for one that is found by its host.
        let mut tokens: Vec<u64> = Vec::new();
        let mut candidates = Vec::with_capacity(filters.len());
        let mut frequency: FastMap<u64, usize> = FastMap::default();
        for (index, filter) in filters.iter().enumerate() {
            if let Some(host) = filter.host_only_pattern() {
                by_host.entry(hash(host.as_bytes())).or_default().push(index as u32);
                candidates.push(None);
                continue;
            }
            let start = tokens.len();
            push_pattern_tokens(filter, &mut tokens);
            for token in &tokens[start..] {
                *frequency.entry(*token).or_default() += 1;
            }
            candidates.push(Some(start..tokens.len()));
        }
        let mut by_token: FastMap<u64, Vec<u32>> = FastMap::default();
        let mut fallback = Vec::new();
        for (index, candidates) in candidates.into_iter().enumerate() {
            let Some(candidates) = candidates else {
                continue;
            };
            let rarest =
                tokens[candidates].iter().min_by_key(|token| frequency.get(token).copied().unwrap_or_default());
            match rarest {
                Some(token) => by_token.entry(*token).or_default().push(index as u32),
                None => fallback.push(index as u32),
            }
        }
        Self { filters: filters.iter().map(|filter| Compiled::new(filter)).collect(), by_host, by_token, fallback }
    }

    fn first_match(&self, request: &Request) -> bool {
        if self.filters.is_empty() {
            return false;
        }
        let url = &request.lowercased;
        let check = |indices: &[u32]| indices.iter().any(|&index| self.filters[index as usize].matches(request));
        // The host and each parent domain.
        let mut start = request.host_start;
        let end = request.host_end;
        while start < end {
            if self.by_host.get(&hash(&url[start..end])).is_some_and(|indices| check(indices)) {
                return true;
            }
            let Some(dot) = url[start..end].iter().position(|&byte| byte == b'.') else {
                break;
            };
            start += dot + 1;
        }
        let mut token_start: Option<usize> = None;
        for index in 0..=url.len() {
            if index < url.len() && is_token_byte(url[index]) {
                token_start.get_or_insert(index);
                continue;
            }
            let Some(begin) = token_start.take() else {
                continue;
            };
            if self.by_token.get(&hash(&url[begin..index])).is_some_and(|indices| check(indices)) {
                return true;
            }
        }
        check(&self.fallback)
    }
}

/// Selectors of a hiding rule, one rule per this many.
pub const SELECTORS_PER_RULE: usize = 20;

/// CSS that hides matching elements, one `display: none` rule per few selectors so an invalid one loses only
/// its neighbors.
pub fn style_sheet(selectors: &[&str]) -> String {
    let mut css = String::new();
    for chunk in selectors.chunks(SELECTORS_PER_RULE) {
        css += &chunk.join(",");
        css += "{display:none!important}\n";
    }
    css
}

/// What a rule for some sites hides. The sites it names are the keys of [`CosmeticIndex::specific`].
struct HidingRule {
    selector: Box<str>,
    excluded_domains: Domains,
}

impl HidingRule {
    fn new(filter: &CoreCosmeticFilter) -> Self {
        Self { selector: filter.selector.as_str().into(), excluded_domains: boxed(&filter.excluded_domains) }
    }
}

/// Element hiding rules: the selectors every site hides, and those of single sites. A rule can name hundreds of sites,
/// so the sites share it.
struct CosmeticIndex {
    generic: Vec<Arc<str>>,
    generic_index: FastMap<Arc<str>, usize>,
    generic_with_exclusions: Vec<HidingRule>,
    rules: Vec<HidingRule>,
    specific: FastMap<Box<str>, Vec<u32>>,
    exceptions: FastMap<Box<str>, Vec<Arc<str>>>,
    generic_style_sheet: String,
}

impl CosmeticIndex {
    fn new(filters: &[CoreCosmeticFilter]) -> Self {
        let mut global_exceptions = FastSet::default();
        let mut exceptions: FastMap<Box<str>, Vec<Arc<str>>> = FastMap::default();
        for filter in filters.iter().filter(|filter| filter.is_exception) {
            if filter.included_domains.is_empty() {
                global_exceptions.insert(canonical(&filter.selector).into_owned());
            }
            let selector: Arc<str> = canonical(&filter.selector).into();
            for domain in &filter.included_domains {
                exceptions.entry(canonical(domain).into()).or_default().push(selector.clone());
            }
        }
        let mut generic: Vec<Arc<str>> = Vec::new();
        let mut generic_index: FastMap<Arc<str>, usize> = FastMap::default();
        let mut generic_with_exclusions = Vec::new();
        let mut rules = Vec::new();
        let mut specific: FastMap<Box<str>, Vec<u32>> = FastMap::default();
        for filter in filters
            .iter()
            .filter(|filter| !filter.is_exception && !global_exceptions.contains(canonical(&filter.selector).as_ref()))
        {
            if !filter.included_domains.is_empty() {
                for domain in &filter.included_domains {
                    specific.entry(canonical(domain).into()).or_default().push(rules.len() as u32);
                }
                rules.push(HidingRule::new(filter));
            } else if !filter.excluded_domains.is_empty() {
                generic_with_exclusions.push(HidingRule::new(filter));
            } else {
                let key = canonical(&filter.selector);
                if !generic_index.contains_key(key.as_ref()) {
                    let selector: Arc<str> = filter.selector.as_str().into();
                    let key = if key == filter.selector { selector.clone() } else { key.into() };
                    generic_index.insert(key, generic.len());
                    generic.push(selector);
                }
            }
        }
        specific.values_mut().for_each(Vec::shrink_to_fit);
        exceptions.values_mut().for_each(Vec::shrink_to_fit);
        let generic_style_sheet = style_sheet(&generic.iter().map(AsRef::as_ref).collect::<Vec<_>>());
        Self { generic, generic_index, generic_with_exclusions, rules, specific, exceptions, generic_style_sheet }
    }

    fn is_empty(&self) -> bool {
        self.generic.is_empty() && self.generic_with_exclusions.is_empty() && self.specific.is_empty()
    }

    /// The selectors a page of the host hides: the generic ones unless the list turns them off there, then
    /// the site's own.
    fn style_sheet(&self, host: &str, includes_generic: bool) -> String {
        let (except, own) = self.rules_for(host, includes_generic);
        if !includes_generic {
            return own;
        }
        self.generic_css(&except).into_owned() + &own
    }

    /// Keep the original selector order and the same groups of twenty even when an exception
    /// shifts all later selectors into different groups.
    fn generic_css(&self, except: &[usize]) -> Cow<'_, str> {
        if except.is_empty() {
            return Cow::Borrowed(&self.generic_style_sheet);
        }
        let left = self
            .generic
            .iter()
            .enumerate()
            .filter_map(|(index, selector)| except.binary_search(&index).is_err().then_some(selector.as_ref()))
            .collect::<Vec<_>>();
        Cow::Owned(style_sheet(&left))
    }

    /// The sorted indices identify exactly which generic rules this host omits. Specific
    /// rules and exceptions that match only those rules do not affect the shared sheet.
    fn rules_for(&self, host: &str, includes_generic: bool) -> (Vec<usize>, String) {
        let domains = host_and_parents(host);
        let mut unhidden: FastSet<&str> = FastSet::default();
        for domain in &domains {
            if let Some(selectors) = self.exceptions.get(canonical(domain).as_ref()) {
                unhidden.extend(selectors.iter().map(AsRef::as_ref));
            }
        }
        let is_unhidden = |selector: &str| unhidden.contains(canonical(selector).as_ref());
        let mut except = Vec::new();
        if includes_generic {
            except.extend(unhidden.iter().filter_map(|selector| self.generic_index.get(*selector)).copied());
            except.sort_unstable();
        }
        let mut own: Vec<&str> = Vec::new();
        let mut seen: FastSet<String> = FastSet::default();
        let mut consider = |filter: &HidingRule| {
            !is_unhidden(&filter.selector)
                && !filter.excluded_domains.iter().any(|domain| is_or_is_subdomain(host, domain))
                && seen.insert(canonical(&filter.selector).into_owned())
        };
        if includes_generic {
            for filter in &self.generic_with_exclusions {
                if consider(filter) {
                    own.push(&filter.selector);
                }
            }
        }
        for domain in &domains {
            for &index in self.specific.get(canonical(domain).as_ref()).into_iter().flatten() {
                let filter = &self.rules[index as usize];
                if consider(filter) {
                    own.push(&filter.selector);
                }
            }
        }
        (except, style_sheet(&own))
    }
}

/// One filter list, ready to answer for requests and pages.
pub(crate) struct Engine {
    pub network_filter_count: usize,
    pub cosmetic_filter_count: usize,
    blocking: FilterSet,
    important: FilterSet,
    exceptions: FilterSet,
    document_exceptions: Vec<(Vec<CoreDocumentOption>, Compiled)>,
    cosmetic: CosmeticIndex,
}

impl Engine {
    pub fn new(list: &CoreParsedFilterList) -> Self {
        let mut blocking = Vec::new();
        let mut important = Vec::new();
        let mut exceptions = Vec::new();
        let mut document_exceptions = Vec::new();
        for filter in &list.network_filters {
            if filter.is_exception {
                if !filter.document_options.is_empty() {
                    document_exceptions.push((filter.document_options.clone(), Compiled::new(filter)));
                }
                if filter.types != 0 {
                    exceptions.push(filter);
                }
            } else if filter.is_important {
                important.push(filter);
            } else {
                blocking.push(filter);
            }
        }
        Self {
            network_filter_count: list.network_filters.len(),
            cosmetic_filter_count: list.cosmetic_filters.len(),
            blocking: FilterSet::new(&blocking),
            important: FilterSet::new(&important),
            exceptions: FilterSet::new(&exceptions),
            document_exceptions,
            cosmetic: CosmeticIndex::new(&list.cosmetic_filters),
        }
    }

    /// Whether the list blocks the request. `document_url` is the page in the tab, whose exceptions may allow
    /// everything on it.
    pub fn blocks(&self, request: &Request, document_url: Option<&str>) -> bool {
        if self.important.first_match(request) {
            return true;
        }
        if !self.blocking.first_match(request) || self.exceptions.first_match(request) {
            return false;
        }
        !document_url.is_some_and(|url| self.document_options(url).contains(&CoreDocumentOption::Document))
    }

    /// What the list's exceptions turn off on a page.
    pub fn document_options(&self, url: &str) -> Vec<CoreDocumentOption> {
        if self.document_exceptions.is_empty() {
            return Vec::new();
        }
        let Some(request) = Request::from_source(url, Some(url), types::OTHER) else {
            return Vec::new();
        };
        let mut options = Vec::new();
        for (kinds, filter) in &self.document_exceptions {
            if filter.matches_document(&request) {
                for kind in kinds {
                    if !options.contains(kind) {
                        options.push(*kind);
                    }
                }
            }
        }
        options
    }

    /// A document exception can depend on the path or query. Return whether generic
    /// rules apply, or None if this list hides nothing in the frame.
    pub(super) fn hiding_mode(&self, url: &str, includes_generic: bool) -> Option<bool> {
        if self.cosmetic.is_empty() {
            return None;
        }
        let options = self.document_options(url);
        if options.contains(&CoreDocumentOption::Document) || options.contains(&CoreDocumentOption::ElementHiding) {
            return None;
        }
        Some(includes_generic && !options.contains(&CoreDocumentOption::GenericHiding))
    }

    /// Append generic then site-specific rules, in the same order as the unescaped sheet.
    pub(super) fn append_hiding_parts(&self, host: &str, common: Option<&SharedSheet>, parts: &mut Vec<Arc<String>>) {
        let (except, own) = self.cosmetic.rules_for(host, common.is_some());
        if let Some(common) = common
            && except.len() < self.cosmetic.generic.len()
        {
            parts.push(common.escaped(except, |indices| escaped_css(&self.cosmetic.generic_css(indices))));
        }
        if !own.is_empty() {
            parts.push(escaped_css(&own));
        }
    }

    /// CSS that hides the list's elements on a page at this URL.
    pub fn hiding_style_sheet(&self, url: &str, includes_generic: bool) -> String {
        let Some(host) = url_host(url) else { return String::new() };
        self.hiding_mode(url, includes_generic)
            .map_or_else(String::new, |generic| self.cosmetic.style_sheet(&host, generic))
    }
}
