//! The command bar ranks the top hit, the typed search, Ask, matching commands, pages interleaved with engine
//! suggestions and trailing actions. Open tabs of one page share a row. The platform supplies all but the
//! built-in addresses.

use unicode_segmentation::UnicodeSegmentation;

use crate::fasthash::FastSet;
use crate::import::foundation as f;
use crate::search::{normalized, words};
use crate::sync::text::{canonical, has_prefix};
use crate::web::components::UrlComponents;

/// The list scrolls past the first five rows.
pub const MAXIMUM_SUGGESTIONS: usize = 18;
/// Pages from tabs, bookmarks, history and built-in addresses, besides the top hit.
pub const MAXIMUM_PAGES: usize = 9;
/// The search engine's suggestions.
pub const MAXIMUM_REMOTE_SUGGESTIONS: usize = 8;
/// Commands and actions listed after the pages and searches.
pub const MAXIMUM_TRAILING_ACTIONS: usize = 5;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreCommandSuggestionKind {
    Bookmark,
    History,
    OpenTab,
    Url,
    Search,
    GoogleSuggestion,
    AiSearch,
    Command,
    Note,
}

/// What the list reads of a suggestion.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreCommandSuggestion {
    pub kind: CoreCommandSuggestionKind,
    pub display_text: String,
    pub resolved_url: String,
    pub command_id: Option<String>,
    pub tab_ids: Vec<String>,
    /// Does something, as a command does, and leaves the typed text in the field.
    pub is_action: bool,
    /// The page's address as the field completes the typed text to it.
    pub completion_text: Option<String>,
}

/// Where a row of the list comes from.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreCommandSuggestionSource {
    Local { index: u32 },
    Primary,
    AiSearch,
    Remote { index: u32 },
    KnownAddress { display_text: String, resolved_url: String },
}

/// A row of the list: its candidate, with the tabs that share it and the address it completes the field to.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreCommandRow {
    pub source: CoreCommandSuggestionSource,
    pub tab_ids: Vec<String>,
    pub completion_text: Option<String>,
}

/// The text and candidates the list is made from.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreCommandBarInput {
    /// The typed text, trimmed.
    pub query: String,
    /// The field as it is: a space at its end makes the text a search.
    pub field: String,
    /// Delete just removed the completion of this very field, so the search comes first.
    pub completion_removed: bool,
    /// The profile allows suggestions and the window is not private.
    pub show_known_addresses: bool,
    pub local: Vec<CoreCommandSuggestion>,
    pub primary: Option<CoreCommandSuggestion>,
    pub ai_search: Option<CoreCommandSuggestion>,
    /// The engine's suggestions as rows, already resolved.
    pub remote: Vec<CoreCommandSuggestion>,
}

/// A page is shown in the field by its address, a search by its text. Commands and actions leave the typed
/// text, so they have none.
pub fn field_text(suggestion: &CoreCommandSuggestion) -> Option<String> {
    if let Some(completion) = &suggestion.completion_text {
        return Some(completion.clone());
    }
    use CoreCommandSuggestionKind::*;
    match suggestion.kind {
        AiSearch | Command => None,
        Bookmark | History | OpenTab => Some(
            crate::search::text::address(&suggestion.resolved_url).unwrap_or_else(|| suggestion.display_text.clone()),
        ),
        GoogleSuggestion | Search | Url => (!suggestion.is_action).then(|| suggestion.display_text.clone()),
        Note => Some(suggestion.display_text.clone()),
    }
}

/// What the field adds after the typed text when it starts the suggestion's field text, as
/// `range(of:options: [.anchored, .caseInsensitive, .diacriticInsensitive])` finds it.
pub fn inline_completion_suffix(suggestion: &CoreCommandSuggestion, query: &str) -> Option<String> {
    let text = field_text(suggestion)?;
    if query.is_empty() {
        return None;
    }
    let wanted = crate::sync::text::fold_search(query);
    let characters: Vec<&str> = text.graphemes(true).collect();
    let mut matched = String::new();
    for (count, character) in characters.iter().enumerate() {
        matched.push_str(character);
        let folded = crate::sync::text::fold_search(&matched);
        if folded == wanted {
            let suffix = characters[count + 1..].concat();
            return (!suffix.is_empty()).then_some(suffix);
        }
        if !wanted.starts_with(&folded) {
            return None;
        }
    }
    None
}

/// One page whatever its scheme, "www." or the part after "#".
pub fn normalized_url(url: &str) -> String {
    if let Some(canonical) = crate::web::internal_urls::canonical_internal_url(url.to_owned()) {
        return f::lowercased(&canonical);
    }
    let Some(mut components) = UrlComponents::parse(url) else { return f::lowercased(url) };
    if let Some(scheme) = components.scheme() {
        let scheme = f::lowercased(&scheme);
        components.set_scheme(if scheme == "http" { "https" } else { &scheme });
    }
    if let Some(host) = components.host() {
        let host = f::lowercased(&host);
        let host = host.strip_prefix("www.").unwrap_or(&host).to_owned();
        components.set_host(Some(&host));
    }
    components.clear_fragment();
    if components.path() == "/" {
        components.set_path("");
    }
    components.string().unwrap_or_else(|| f::lowercased(url))
}

/// Rows of one page share a key; a command's key is its own.
pub fn duplicate_key(suggestion: &CoreCommandSuggestion) -> String {
    match suggestion.kind {
        CoreCommandSuggestionKind::OpenTab => format!("open-tab|{}", normalized_url(&suggestion.resolved_url)),
        // Separate targets can share a title, including identically named Spaces and folders.
        CoreCommandSuggestionKind::Command
            if suggestion.resolved_url.starts_with(crate::command_actions::ROW_PREFIX) =>
        {
            format!("named|{}", suggestion.resolved_url)
        }
        CoreCommandSuggestionKind::Command => format!(
            "command|{}",
            suggestion.command_id.clone().unwrap_or_else(|| f::lowercased(&suggestion.display_text))
        ),
        _ => format!("url|{}", normalized_url(&suggestion.resolved_url)),
    }
}

fn is_page(kind: CoreCommandSuggestionKind) -> bool {
    matches!(
        kind,
        CoreCommandSuggestionKind::OpenTab | CoreCommandSuggestionKind::History | CoreCommandSuggestionKind::Bookmark
    )
}

/// The first page whose address, without its scheme and "www.", starts with the text.
fn address_completion(query: &str, pages: &[(usize, &CoreCommandSuggestion)]) -> Option<(usize, String)> {
    let needle = f::lowercased(query);
    if f::character_count(&needle) < 2
        || needle.graphemes(true).any(|character| character.chars().next().is_some_and(char::is_whitespace))
    {
        return None;
    }
    for (index, suggestion) in pages.iter().filter(|(_, suggestion)| is_page(suggestion.kind)) {
        let Some(address) = crate::search::text::address(&suggestion.resolved_url) else { continue };
        if has_prefix(&f::lowercased(&address), &needle) && f::character_count(&address) > f::character_count(&needle) {
            return Some((*index, address));
        }
    }
    None
}

/// The page's address or title starts with the text.
pub fn starts_with(query: &str, suggestion: &CoreCommandSuggestion) -> bool {
    let needle = normalized(query);
    if needle.is_empty() {
        return false;
    }
    if let Some(address) = crate::search::text::address(&suggestion.resolved_url)
        && has_prefix(&normalized(&address), &needle)
    {
        return true;
    }
    has_prefix(&normalized(&suggestion.display_text), &needle)
}

fn every_term_starts_a_word(query: &str, words_in: &[String]) -> bool {
    let terms = words(query);
    if terms.is_empty() || f::character_count(&terms.concat()) < 2 {
        return false;
    }
    terms.iter().all(|term| words_in.iter().any(|word| has_prefix(word, term)))
}

/// Every word of the text starts a word of the page's title or address.
pub fn word_starts(query: &str, suggestion: &CoreCommandSuggestion) -> bool {
    let mut page_words = words(&suggestion.display_text);
    page_words.extend(words(&crate::search::text::address(&suggestion.resolved_url).unwrap_or_default()));
    every_term_starts_a_word(query, &page_words)
}

/// Use the same vocabulary when offering the command and when ranking it
/// against remote search suggestions. The translated title need not contain "bug".
pub fn matches_report_issue(query: &str, title: &str) -> bool {
    if every_term_starts_a_word(query, &words(title)) {
        return true;
    }
    let needle = normalized(query.trim());
    f::character_count(&needle) >= 3
        && [
            "report a bug",
            "report bug",
            "bug report",
            "report an issue",
            "report issue",
            "send bug report",
            "send feedback",
            "support",
            "сообщить о баге",
            "сообщить об ошибке",
            "отправить баг разработчикам",
            "отправить отчёт об ошибке",
            "поддержка",
        ]
        .iter()
        .any(|alias| alias.split_whitespace().any(|word| word.starts_with(&needle)) || alias.starts_with(&needle))
}

fn command_answers(suggestion: &CoreCommandSuggestion, query: &str) -> bool {
    suggestion.kind == CoreCommandSuggestionKind::Command
        && if command_identifier(suggestion) == Some("reportIssue") {
            matches_report_issue(query, &suggestion.display_text)
        } else {
            every_term_starts_a_word(query, &words(&suggestion.display_text))
        }
}

/// Four commands fit below the search before the list scrolls.
const MAXIMUM_LEADING_ACTIONS: usize = 4;

/// The two shells pass the same identifiers, one directly and one in the row address.
fn command_identifier(action: &CoreCommandSuggestion) -> Option<&str> {
    action.command_id.as_deref().or_else(|| action.resolved_url.strip_prefix("openarc-command:"))
}

fn split_direction(action: &CoreCommandSuggestion) -> usize {
    match command_identifier(action) {
        Some("addTopSplit") => 0,
        Some("addLeftSplit") => 1,
        Some("addRightSplit") => 2,
        Some("addBottomSplit") => 3,
        _ => 4,
    }
}

struct Assembly<'a> {
    input: &'a CoreCommandBarInput,
    rows: Vec<CoreCommandRow>,
    keys: Vec<String>,
    kinds: Vec<CoreCommandSuggestionKind>,
    seen_texts: FastSet<String>,
    seen_keys: FastSet<String>,
    limit: usize,
}

impl Assembly<'_> {
    fn append(&mut self, source: CoreCommandSuggestionSource, completion: Option<String>) -> bool {
        use CoreCommandSuggestionSource::*;
        let suggestion = match &source {
            Local { index } => &self.input.local[*index as usize],
            Primary => self.input.primary.as_ref().expect("a primary suggestion"),
            AiSearch => self.input.ai_search.as_ref().expect("an Ask suggestion"),
            Remote { index } => &self.input.remote[*index as usize],
            KnownAddress { display_text, resolved_url } => &CoreCommandSuggestion {
                kind: CoreCommandSuggestionKind::Url,
                display_text: display_text.clone(),
                resolved_url: resolved_url.clone(),
                command_id: None,
                tab_ids: vec![],
                is_action: false,
                completion_text: None,
            },
        };
        let key = duplicate_key(suggestion);
        if suggestion.kind == CoreCommandSuggestionKind::OpenTab
            && let Some(existing) = (0..self.rows.len())
                .find(|&index| self.kinds[index] == CoreCommandSuggestionKind::OpenTab && self.keys[index] == key)
        {
            let tabs = &mut self.rows[existing].tab_ids;
            for id in &suggestion.tab_ids {
                if !id.is_empty() && !tabs.contains(id) {
                    tabs.push(id.clone());
                }
            }
            return false;
        }
        // Pages with one title on different sites stay apart; they share an address key only when they are the
        // same page. A command keeps the search for its own name.
        let text_key = canonical(&f::lowercased(&suggestion.display_text)).into_owned();
        let dedupes_text = !matches!(
            suggestion.kind,
            CoreCommandSuggestionKind::OpenTab
                | CoreCommandSuggestionKind::History
                | CoreCommandSuggestionKind::Bookmark
                | CoreCommandSuggestionKind::Command
        );
        let key_text = canonical(&key).into_owned();
        if (dedupes_text && self.seen_texts.contains(&text_key))
            || self.seen_keys.contains(&key_text)
            || self.rows.len() >= self.limit
        {
            return false;
        }
        self.rows.push(CoreCommandRow {
            source,
            tab_ids: suggestion.tab_ids.clone(),
            completion_text: completion.or(suggestion.completion_text.clone()),
        });
        self.keys.push(key);
        self.kinds.push(suggestion.kind);
        if suggestion.kind != CoreCommandSuggestionKind::Command {
            self.seen_texts.insert(text_key);
        }
        self.seen_keys.insert(key_text);
        true
    }
}

/// A small selection of hosts from the built-in engine and site search URLs. Match the address
/// shown in the field, but keep the configured host (including www.) for navigation.
const KNOWN_HOSTS: &[&str] = &[
    "www.amazon.com",
    "www.bing.com",
    "calendar.google.com",
    "docs.google.com",
    "drive.google.com",
    "www.dropbox.com",
    "duckduckgo.com",
    "www.figma.com",
    "github.com",
    "www.google.com",
    "linkedin.com",
    "mail.google.com",
    "www.reddit.com",
    "soundcloud.com",
    "wikipedia.org",
    "www.youtube.com",
];

fn known_address(query: &str) -> Option<CoreCommandSuggestionSource> {
    if query.len() < 2 || !query.is_ascii() {
        return None;
    }
    let mut matching = KNOWN_HOSTS.iter().filter_map(|host| {
        let address = host.strip_prefix("www.").unwrap_or(host);
        (query.len() < address.len() && address[..query.len()].eq_ignore_ascii_case(query)).then_some((address, host))
    });
    let (address, host) = matching.next()?;
    matching.next().is_none().then(|| CoreCommandSuggestionSource::KnownAddress {
        display_text: address.to_owned(),
        resolved_url: format!("https://{host}/"),
    })
}

/// The list for the typed text.
pub fn assemble(input: &CoreCommandBarInput) -> Vec<CoreCommandRow> {
    let query = input.query.as_str();
    if query.is_empty() {
        return Vec::new();
    }
    let mut assembly = Assembly {
        input,
        rows: Vec::new(),
        keys: Vec::new(),
        kinds: Vec::new(),
        seen_texts: FastSet::default(),
        seen_keys: FastSet::default(),
        limit: MAXIMUM_SUGGESTIONS,
    };
    let local = |index: usize| CoreCommandSuggestionSource::Local { index: index as u32 };
    let pages: Vec<(usize, &CoreCommandSuggestion)> = input
        .local
        .iter()
        .enumerate()
        .filter(|(_, suggestion)| suggestion.kind != CoreCommandSuggestionKind::Command && !suggestion.is_action)
        .collect();
    let actions: Vec<(usize, &CoreCommandSuggestion)> = input
        .local
        .iter()
        .enumerate()
        .filter(|(_, suggestion)| suggestion.kind == CoreCommandSuggestionKind::Command || suggestion.is_action)
        .collect();
    let ends_word = input
        .field
        .graphemes(true)
        .next_back()
        .is_some_and(|last| last.chars().next().is_some_and(char::is_whitespace));

    let searching = input.primary.as_ref().is_some_and(|primary| primary.kind == CoreCommandSuggestionKind::Search);
    let lists_spaces = crate::command_actions::lists_spaces(query);
    let mut matches: Vec<_> = actions
        .iter()
        .copied()
        .filter(|(_, action)| {
            command_answers(action, query)
                || (lists_spaces && action.resolved_url.starts_with(crate::command_actions::ROW_PREFIX))
        })
        .collect();
    // An empty Space offers all four sides without Add Split View. Keep the search selected
    // there even when a page in history would complete the word to an address.
    let directions_first = searching
        && crate::command_actions::lists_splits(query)
        && matches.iter().filter(|(_, action)| split_direction(action) < 4).count() == 4;
    let empty_split =
        directions_first && !matches.iter().any(|(_, action)| command_identifier(action) == Some("addSplitView"));
    // The top hit. A visited page whose address starts with the text completes the field to that address. A
    // typed space ends the word, so the text is a search, not the start of an address; Delete over the
    // completion keeps the search first as well.
    if !input.completion_removed && !empty_split {
        let completed = if ends_word { None } else { address_completion(query, &pages) };
        if let Some((index, address)) = completed {
            assembly.append(local(index), Some(address));
        } else if input.primary.as_ref().map(|primary| primary.kind) != Some(CoreCommandSuggestionKind::Url) {
            let tab = if ends_word {
                None
            } else {
                pages
                    .iter()
                    .find(|(_, page)| page.kind == CoreCommandSuggestionKind::OpenTab && word_starts(query, page))
            };
            if let Some((index, _)) = tab {
                assembly.append(local(*index), None);
            } else {
                // A later word alone (e.g. "split" in "New Note in Split View") does not name a command.
                // Both catalogs offer "split view" as a direct alias when a pane can be added.
                let needle = normalized(query);
                let can_name_command = !ends_word && f::character_count(&needle) >= 3;
                let direct = matches.iter().find(|(_, action)| {
                    !searching
                        || (can_name_command
                            && (has_prefix(&normalized(&action.display_text), &needle)
                                || (command_identifier(action) == Some("addSplitView")
                                    && has_prefix("split view", &needle))))
                });
                // A Space name is a fallback for a search, after direct command hits and before results.
                let by_name = || {
                    matches.iter().find(|(_, action)| {
                        can_name_command
                            && !lists_spaces
                            && action.command_id.is_some()
                            && action.resolved_url.starts_with(crate::command_actions::ROW_PREFIX)
                    })
                };
                if let Some((index, _)) = direct.or_else(by_name) {
                    assembly.append(local(*index), None);
                }
            }
        }
    }
    if input.primary.is_some() {
        assembly.append(CoreCommandSuggestionSource::Primary, None);
    }
    // Keep all four directions immediately below the search, including when Ask is enabled.
    if input.ai_search.is_some() && !directions_first {
        assembly.append(CoreCommandSuggestionSource::AiSearch, None);
    }
    // Keep address completions and tab hits with their pages. Below a search, put matching commands
    // before results from the engine. The catalog order differs between platforms for the four directions.
    if searching
        && matches!(
            assembly.kinds.first(),
            Some(CoreCommandSuggestionKind::Search | CoreCommandSuggestionKind::Command)
        )
    {
        let leading = if lists_spaces {
            matches.sort_by_key(|(_, action)| match command_identifier(action) {
                Some("manageSpaces") => 0,
                Some("newSpace") => 1,
                _ if action.resolved_url.starts_with(crate::command_actions::ROW_PREFIX) => 2,
                _ => 3,
            });
            // Keep the focus commands together, even when they extend below the fold.
            MAXIMUM_SUGGESTIONS
        } else {
            matches.sort_by_key(|(_, action)| split_direction(action));
            MAXIMUM_LEADING_ACTIONS
        };
        let start = assembly.rows.len();
        for (index, _) in matches {
            if assembly.append(local(index), None) && assembly.rows.len() == start + leading {
                break;
            }
        }
    }
    if input.ai_search.is_some() && directions_first {
        assembly.append(CoreCommandSuggestionSource::AiSearch, None);
    }
    // The commands that did not make the top keep their rows at the end.
    let remaining: Vec<usize> = actions
        .iter()
        .filter(|(_, action)| {
            let key = duplicate_key(action);
            !assembly.keys.contains(&key)
        })
        .map(|(index, _)| *index)
        .collect();
    assembly.limit = MAXIMUM_SUGGESTIONS - remaining.len().min(MAXIMUM_TRAILING_ACTIONS);
    let mut page_count = 0;
    let mut append_page = |assembly: &mut Assembly, index: usize| {
        if page_count < MAXIMUM_PAGES && assembly.append(local(index), None) {
            page_count += 1;
        }
    };
    let strong: Vec<usize> =
        pages.iter().filter(|(_, page)| starts_with(query, page)).map(|(index, _)| *index).collect();
    let weak: Vec<usize> =
        pages.iter().filter(|(_, page)| !starts_with(query, page)).map(|(index, _)| *index).collect();
    // A built-in address is only a fallback. Never replace a page hit, take a reserved row,
    // or become the target of Return without the user selecting the address.
    if searching
        && input.show_known_addresses
        && !input.completion_removed
        && input.field == query
        && strong.is_empty()
        && weak.len() < MAXIMUM_PAGES
        // Reserve room for every weak page even if engine results arrive later, alternating with pages.
        && assembly.rows.len() + weak.len() * 2 <= assembly.limit
        && let Some(address) = known_address(query)
    {
        assembly.append(address, None);
    }
    for index in strong {
        append_page(&mut assembly, index);
    }
    let remote_count = input.remote.len().min(MAXIMUM_REMOTE_SUGGESTIONS);
    for turn in 0..weak.len().max(remote_count) {
        if let Some(&index) = weak.get(turn) {
            append_page(&mut assembly, index);
        }
        if turn < remote_count {
            assembly.append(CoreCommandSuggestionSource::Remote { index: turn as u32 }, None);
        }
    }
    assembly.limit = MAXIMUM_SUGGESTIONS;
    for index in remaining {
        assembly.append(local(index), None);
    }
    assembly.rows
}

/// The engine's last suggestions that still start with the text, kept while the next ones load.
pub fn carried_remote(texts: &[String], query: &str) -> Vec<String> {
    let query = f::lowercased(query);
    texts.iter().filter(|text| has_prefix(&f::lowercased(text), &query)).cloned().collect()
}

#[uniffi::export(name = "core_command_bar_assemble")]
pub fn command_bar_assemble(input: CoreCommandBarInput) -> Vec<CoreCommandRow> {
    assemble(&input)
}

#[uniffi::export(name = "core_command_bar_field_text")]
pub fn command_bar_field_text(suggestion: CoreCommandSuggestion) -> Option<String> {
    field_text(&suggestion)
}

#[uniffi::export(name = "core_command_bar_inline_completion_suffix")]
pub fn command_bar_inline_completion_suffix(suggestion: CoreCommandSuggestion, query: String) -> Option<String> {
    inline_completion_suffix(&suggestion, &query)
}

#[uniffi::export(name = "core_command_bar_duplicate_key")]
pub fn command_bar_duplicate_key(suggestion: CoreCommandSuggestion) -> String {
    duplicate_key(&suggestion)
}

#[uniffi::export(name = "core_command_bar_carried_remote")]
pub fn command_bar_carried_remote(texts: Vec<String>, query: String) -> Vec<String> {
    carried_remote(&texts, &query)
}

/// Command-Down and Command-Up in the list: the row to select from `current`, given each row's group (pages,
/// searches, commands: rows of one group come together). Down goes to the next group's first row, or the last row
/// in the last group; up to the first row of the current group, or the previous group's from its first row.
#[uniffi::export(name = "core_command_bar_group_target")]
pub fn command_bar_group_target(groups: Vec<u32>, current: u32, forward: bool) -> u32 {
    if groups.is_empty() {
        return 0;
    }
    let current = (current as usize).min(groups.len() - 1);
    let starts = |index: usize| index == 0 || groups[index - 1] != groups[index];
    let start = (0..=current).rev().find(|&index| starts(index)).unwrap_or(0);
    let target = if forward {
        (current + 1..groups.len()).find(|&index| starts(index)).unwrap_or(groups.len() - 1)
    } else if current != start {
        start
    } else if start > 0 {
        (0..start).rev().find(|&index| starts(index)).unwrap_or(0)
    } else {
        0
    };
    target as u32
}

#[uniffi::export(name = "core_command_bar_limits")]
pub fn command_bar_limits() -> Vec<u32> {
    vec![
        MAXIMUM_SUGGESTIONS as u32,
        MAXIMUM_PAGES as u32,
        MAXIMUM_REMOTE_SUGGESTIONS as u32,
        MAXIMUM_TRAILING_ACTIONS as u32,
    ]
}

/// A tab open on one of the account's phones or tablets.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreMobileTabText {
    pub title: Option<String>,
    pub url_string: String,
}

/// The phone tabs whose title or address holds the text, ignoring case, as positions: at most `maximum`, in
/// their order.
#[uniffi::export(name = "core_command_bar_mobile_tabs")]
pub fn command_bar_mobile_tabs(query: String, tabs: Vec<CoreMobileTabText>, maximum: u32) -> Vec<u32> {
    let needle = f::lowercased(&query);
    (0..tabs.len() as u32)
        .filter(|&index| {
            let tab = &tabs[index as usize];
            tab.title.as_deref().is_some_and(|title| crate::sync::text::contains(&f::lowercased(title), &needle))
                || crate::sync::text::contains(&f::lowercased(&tab.url_string), &needle)
        })
        .take(maximum as usize)
        .collect()
}

// MARK: - Commands

/// `NSEvent.ModifierFlags` bits of a command's shortcut.
const SHIFT: u64 = 1 << 17;
const CONTROL: u64 = 1 << 18;
const OPTION: u64 = 1 << 19;
const COMMAND: u64 = 1 << 20;

/// A shortcut's key caps, ⌃⌥⇧⌘ then the key, arrows as arrows (`BrowserKeyboardShortcut.keyCaps`); none without a
/// key.
pub fn shortcut_key_caps(key_equivalent: &str, modifiers: u64) -> Vec<String> {
    if key_equivalent.is_empty() {
        return Vec::new();
    }
    let mut caps: Vec<String> =
        [(CONTROL, "\u{2303}"), (OPTION, "\u{2325}"), (SHIFT, "\u{21E7}"), (COMMAND, "\u{2318}")]
            .into_iter()
            .filter(|(bit, _)| modifiers & bit != 0)
            .map(|(_, cap)| cap.to_owned())
            .collect();
    caps.push(match key_equivalent {
        "\u{f700}" => "\u{2191}".to_owned(),
        "\u{f701}" => "\u{2193}".to_owned(),
        "\u{f702}" => "\u{2190}".to_owned(),
        "\u{f703}" => "\u{2192}".to_owned(),
        key => key.to_uppercase(),
    });
    caps
}

/// What the command bar's badge shows of a shortcut, such as "⇧⌘T" (`BrowserKeyboardShortcut.displayText`).
pub fn shortcut_display_text(key_equivalent: &str, modifiers: u64) -> String {
    shortcut_key_caps(key_equivalent, modifiers).concat()
}

/// The words a command is also found by for its shortcut (`BrowserKeyboardShortcut.commandBarSearchAliases`): the
/// keys as shown and as caps, and each spelling of the modifiers before the key, with a space or a plus.
pub fn shortcut_search_aliases(key_equivalent: &str, modifiers: u64) -> Vec<String> {
    if key_equivalent.is_empty() {
        return Vec::new();
    }
    let mut aliases =
        vec![shortcut_display_text(key_equivalent, modifiers), shortcut_key_caps(key_equivalent, modifiers).join(" ")];
    let mut phrases = vec![String::new()];
    for (bit, names) in [
        (CONTROL, &["control", "ctrl"][..]),
        (OPTION, &["option", "alt"][..]),
        (SHIFT, &["shift"][..]),
        (COMMAND, &["command", "cmd"][..]),
    ] {
        if modifiers & bit != 0 {
            phrases = phrases
                .iter()
                .flat_map(|phrase| {
                    names.iter().map(
                        move |name| if phrase.is_empty() { (*name).to_owned() } else { format!("{phrase} {name}") },
                    )
                })
                .collect();
        }
    }
    let keys: Vec<String> = match key_equivalent {
        "," => vec![",".into(), "comma".into()],
        "[" => vec!["[".into(), "left bracket".into(), "open bracket".into()],
        "]" => vec!["]".into(), "right bracket".into(), "close bracket".into()],
        "\u{2661}" => vec!["heart".into()],
        "=" => vec!["=".into(), "equals".into(), "plus".into()],
        "-" => vec!["-".into(), "minus".into(), "hyphen".into()],
        key => vec![key.to_lowercase()],
    };
    for key in &keys {
        for phrase in phrases.iter().filter(|phrase| !phrase.is_empty()) {
            aliases.push(format!("{phrase} {key}"));
            aliases.push(format!("{phrase}+{key}"));
        }
    }
    aliases
}

/// The commands whose words (title, help title, ID, other words and shortcut words) hold the typed text, by their
/// place in `commands`, at most `maximum`, as `commandActionSuggestions` finds them: case and accents aside.
pub fn matching_commands(query: &str, commands: &[Vec<String>], maximum: usize) -> Vec<usize> {
    let wanted = crate::sync::text::fold_search(query.trim()).to_lowercase();
    if wanted.is_empty() || maximum == 0 {
        return Vec::new();
    }
    commands
        .iter()
        .enumerate()
        .filter(|(_, words)| {
            words
                .iter()
                .map(|word| crate::sync::text::fold_search(word).to_lowercase())
                .collect::<Vec<_>>()
                .join(" ")
                .contains(&wanted)
        })
        .map(|(index, _)| index)
        .take(maximum)
        .collect()
}

#[cfg(test)]
mod tests {
    #[test]
    fn command_keys_move_between_groups() {
        use super::command_bar_group_target as target;
        let groups = vec![0, 0, 0, 1, 1, 2];
        assert_eq!(target(groups.clone(), 0, true), 3);
        assert_eq!(target(groups.clone(), 3, true), 5);
        assert_eq!(target(groups.clone(), 5, true), 5);
        assert_eq!(target(groups.clone(), 4, false), 3);
        assert_eq!(target(groups.clone(), 3, false), 0);
        assert_eq!(target(groups.clone(), 1, false), 0);
        assert_eq!(target(groups.clone(), 0, false), 0);
        assert_eq!(target(groups.clone(), 40, false), 3);
        assert_eq!(target(Vec::new(), 2, true), 0);
    }

    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn kind(name: &str) -> CoreCommandSuggestionKind {
        use CoreCommandSuggestionKind::*;
        match name {
            "bookmark" => Bookmark,
            "history" => History,
            "openTab" => OpenTab,
            "url" => Url,
            "search" => Search,
            "googleSuggestion" => GoogleSuggestion,
            "aiSearch" => AiSearch,
            "command" => Command,
            _ => Note,
        }
    }

    /// A candidate as the Swift suggestion's initializer keeps it: tab ids without empty or repeated ones.
    fn suggestion(value: &Value) -> CoreCommandSuggestion {
        let mut tab_ids: Vec<String> = Vec::new();
        for id in value["tabs"].as_array().into_iter().flatten().filter_map(Value::as_str) {
            if !id.is_empty() && !tab_ids.iter().any(|existing| existing == id) {
                tab_ids.push(id.to_owned());
            }
        }
        CoreCommandSuggestion {
            kind: kind(value["kind"].as_str().unwrap()),
            display_text: value["text"].as_str().unwrap().to_owned(),
            resolved_url: value["url"].as_str().unwrap_or_default().to_owned(),
            command_id: value["command"].as_str().map(str::to_owned),
            tab_ids,
            is_action: value["action"].as_bool().unwrap_or(false),
            completion_text: value["completion"].as_str().map(str::to_owned),
        }
    }

    /// The lists the Swift command bar assembled for made-up candidates (`tests/fixtures/command-bar-cases.json.gz`).
    #[test]
    fn lists_match_the_swift_command_bar() {
        let path = crate::manifest_dir().join("tests/fixtures/command-bar-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let mut failures = Vec::new();
        let cases = fixture["cases"]["cases"].as_array().unwrap();
        let expected = fixture["expected"].as_array().unwrap();
        assert_eq!(cases.len(), expected.len());
        for (number, (case, want)) in cases.iter().zip(expected).enumerate() {
            let list = |key: &str| -> Vec<CoreCommandSuggestion> {
                case[key].as_array().unwrap().iter().map(suggestion).collect()
            };
            let input = CoreCommandBarInput {
                query: case["query"].as_str().unwrap().to_owned(),
                field: case["field"].as_str().unwrap().to_owned(),
                completion_removed: case["removed"].as_bool().unwrap(),
                show_known_addresses: false,
                local: list("local"),
                primary: case.get("primary").map(suggestion),
                ai_search: case.get("ai").map(suggestion),
                remote: list("remote"),
            };
            let original = assemble(&input);
            let enabled = assemble(&CoreCommandBarInput { show_known_addresses: true, ..input.clone() });
            assert_eq!(enabled.first(), original.first(), "case {number}: Return target");
            assert!(enabled.len() <= MAXIMUM_SUGGESTIONS);
            let rows: Vec<Value> = original
                .iter()
                .map(|row| {
                    let tag = match row.source {
                        CoreCommandSuggestionSource::Local { index } => format!("L{index}"),
                        CoreCommandSuggestionSource::Remote { index } => format!("R{index}"),
                        CoreCommandSuggestionSource::Primary => "P".to_owned(),
                        CoreCommandSuggestionSource::AiSearch => "A".to_owned(),
                        CoreCommandSuggestionSource::KnownAddress { .. } => panic!("disabled for this fixture"),
                    };
                    json!({"tag": tag, "tabs": row.tab_ids, "completion": row.completion_text})
                })
                .collect();
            let all: Vec<CoreCommandSuggestion> = input
                .local
                .iter()
                .chain(&input.remote)
                .chain(input.primary.iter())
                .chain(input.ai_search.iter())
                .cloned()
                .collect();
            let texts: Vec<String> =
                case["texts"].as_array().unwrap().iter().map(|text| text.as_str().unwrap().to_owned()).collect();
            let got = json!({
                "rows": rows,
                "fields": all.iter().map(field_text).collect::<Vec<_>>(),
                "suffixes": all.iter().map(|suggestion| inline_completion_suffix(suggestion, &input.field)).collect::<Vec<_>>(),
                "keys": all.iter().map(duplicate_key).collect::<Vec<_>>(),
                "carried": carried_remote(&texts, &input.query),
            });
            // Keep the original Swift recording. Check the three intentional changes independently of
            // the ranker, including the original row identities, tabs and completion text.
            let mut want = want.clone();
            let recorded = want["rows"].as_array_mut().unwrap();
            match number {
                4 | 207 => {
                    // "gi\t" and "exa ": ending a word puts the search before the command.
                    assert_eq!(recorded[0]["tag"], if number == 4 { "L11" } else { "L2" });
                    assert_eq!(recorded[1]["tag"], "P");
                    recorded.swap(0, 1);
                }
                97 => {
                    // Two titles share one command ID. For "gi" the matching "github" wins over "Theme".
                    let mut command = recorded.pop().unwrap();
                    assert_eq!(command["tag"], "L4");
                    assert_eq!(input.local[4].command_id, input.local[10].command_id);
                    command["tag"] = json!("L10");
                    recorded.insert(1, command);
                }
                _ => {}
            }
            for field in ["rows", "fields", "suffixes", "keys", "carried"] {
                if got[field] != want[field] {
                    failures.push(format!("case {number} {field}: {} != {}", got[field], want[field]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} differences:\n{}",
            failures.len(),
            failures.iter().take(8).cloned().collect::<Vec<_>>().join("\n")
        );
    }

    /// The phone tab filter as `BrowserChromeModel.mobileTabSuggestions` ran it
    /// (`tests/fixtures/command-bar-mobile-tabs-cases.json.gz`); `OPENARC_MOBILE_TABS_FIXTURE` names a larger file.
    #[test]
    fn mobile_tabs_match_the_swift_filter() {
        use std::io::Read;
        let path = std::env::var("OPENARC_MOBILE_TABS_FIXTURE").map_or_else(
            |_| crate::manifest_dir().join("tests/fixtures/command-bar-mobile-tabs-cases.json.gz"),
            Into::into,
        );
        let mut raw = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut raw).unwrap();
        let fixture: serde_json::Value = serde_json::from_str(&raw).unwrap();
        let mut failures = Vec::new();
        for (case, want) in
            fixture["input"]["cases"].as_array().unwrap().iter().zip(fixture["expected"].as_array().unwrap())
        {
            let tabs = case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| CoreMobileTabText {
                    title: tab[0].as_str().map(str::to_owned),
                    url_string: tab[1].as_str().unwrap().to_owned(),
                })
                .collect();
            let got = command_bar_mobile_tabs(
                case["query"].as_str().unwrap().to_owned(),
                tabs,
                case["maximum"].as_u64().unwrap() as u32,
            );
            if serde_json::json!(got) != *want {
                failures.push(format!("{case}: {got:?} != {want}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(6)].join("\n")
        );
    }

    fn command(title: &str) -> CoreCommandSuggestion {
        CoreCommandSuggestion {
            kind: CoreCommandSuggestionKind::Command,
            display_text: title.into(),
            resolved_url: String::new(),
            command_id: Some(title.replace(' ', "")),
            tab_ids: Vec::new(),
            is_action: false,
            completion_text: None,
        }
    }

    fn typed(field: &str) -> CoreCommandBarInput {
        use crate::web::navigation::{CoreNavigationKind, resolve_navigation};
        let resolved =
            resolve_navigation(field.to_owned(), crate::web::search_engine::CoreSearchEngine::DuckDuckGo).unwrap();
        let kind = if resolved.kind == CoreNavigationKind::Url { "url" } else { "search" };
        CoreCommandBarInput {
            query: field.trim().into(),
            field: field.into(),
            completion_removed: false,
            show_known_addresses: true,
            local: vec![],
            primary: Some(suggestion(&json!({"kind":kind,"text":resolved.display_text,"url":resolved.resolved_url}))),
            ai_search: None,
            remote: vec![],
        }
    }

    #[test]
    fn known_addresses_use_configured_hosts_and_require_a_unique_prefix() {
        use crate::web::search_engine::CoreSearchEngine::{DuckDuckGo, Google, MicrosoftBing};
        let sites = crate::site_search::defaults();
        for &host in KNOWN_HOSTS {
            assert!(
                [Google, MicrosoftBing, DuckDuckGo].iter().any(|engine| engine.results_page().0 == host)
                    || sites.iter().any(|site| site.url_template.starts_with(&format!("https://{host}/"))),
                "{host}"
            );
            let address = host.strip_prefix("www.").unwrap_or(host);
            assert_eq!(
                known_address(&address[..3].to_ascii_uppercase()),
                Some(CoreCommandSuggestionSource::KnownAddress {
                    display_text: address.into(),
                    resolved_url: format!("https://{host}/")
                })
            );
        }
        let skipped = ["g", "dr", "git hub", " git", "git ", "gít", "split", "space", "settings"];
        let urls = ["github.com", "git.local", "git:3000", "http://git/", "openarc://settings", "github.co"];
        for field in skipped.into_iter().chain(urls) {
            let rows = assemble(&typed(field));
            assert_eq!(rows.len(), 1, "{field}");
            assert_eq!(rows[0].source, CoreCommandSuggestionSource::Primary);
        }
    }

    #[test]
    fn a_known_address_never_takes_return_and_deduplicates_engine_results() {
        use CoreCommandSuggestionSource::{KnownAddress, Local, Primary, Remote};
        let mut input = typed("git");
        input.local.push(command("Open Git Repository"));
        input.remote = vec![
            suggestion(&json!({"kind":"url","text":"Github.com","url":"http://www.github.com/#top"})),
            suggestion(&json!({"kind":"googleSuggestion","text":"git clone","url":"https://search.example/git"})),
        ];
        let sources =
            |input: &CoreCommandBarInput| assemble(input).into_iter().map(|row| row.source).collect::<Vec<_>>();
        let address = KnownAddress { display_text: "github.com".into(), resolved_url: "https://github.com/".into() };
        assert_eq!(sources(&input), [Primary, Local { index: 0 }, address, Remote { index: 1 }]);
        input.remote.clear();
        input.show_known_addresses = false;
        assert_eq!(sources(&input), [Primary, Local { index: 0 }]);
        input.show_known_addresses = true;
        input.completion_removed = true;
        assert_eq!(sources(&input), [Primary, Local { index: 0 }]);
    }

    #[test]
    fn a_known_address_never_displaces_a_page_or_a_reserved_action() {
        use CoreCommandSuggestionSource::{Local, Primary};
        let mut input = typed("you");
        for kind in ["openTab", "history", "bookmark"] {
            input.local = vec![suggestion(&json!({"kind":kind,"text":"Video","url":"http://youtube.com/#watch"}))];
            let rows = assemble(&input);
            assert_eq!(rows.len(), 2);
            assert_eq!(rows[0].source, Local { index: 0 });
            assert_eq!(rows[0].completion_text.as_deref(), Some("youtube.com/#watch"));
            assert_eq!(rows[1].source, Primary);
        }
        input.local = (0..MAXIMUM_PAGES)
            .map(|i| suggestion(&json!({"kind":"history","text":"For you","url":format!("https://example.com/{i}")})))
            .collect();
        input.local.extend((0..MAXIMUM_TRAILING_ACTIONS).map(|i| command(&format!("Action {i}"))));
        input.remote = (0..MAXIMUM_REMOTE_SUGGESTIONS)
            .map(|i| {
                suggestion(&json!({
                    "kind": "googleSuggestion", "text": format!("you {i}"), "url": format!("https://search.example/{i}")
                }))
            })
            .collect();
        let rows = assemble(&input);
        assert_eq!(rows.len(), MAXIMUM_SUGGESTIONS);
        input.show_known_addresses = false;
        assert_eq!(rows, assemble(&input));
    }

    /// The typed text stays first and selected; commands it names by a later word follow it, ahead of the engine's
    /// suggestions; a command whose title starts with the text takes the top.
    #[test]
    fn issue_aliases_stay_above_remote_search_results() {
        for query in ["bug report", "баг", "отправить баг", "ошибке", "feedback"] {
            let mut input = typed(query);
            input.local.push(CoreCommandSuggestion {
                command_id: None,
                resolved_url: "openarc-command:reportIssue".into(),
                ..command("Report an Issue")
            });
            input.remote.push(CoreCommandSuggestion {
                kind: CoreCommandSuggestionKind::GoogleSuggestion,
                ..command("remote search result")
            });
            assert!(
                assemble(&input)
                    .iter()
                    .take(2)
                    .any(|r| matches!(r.source, CoreCommandSuggestionSource::Local { index: 0 })),
                "{query}"
            );
        }
        assert!(!matches_report_issue("new tab", "Report an Issue"));
    }

    #[test]
    fn the_search_comes_first_and_matching_commands_right_after() {
        let search = |text: &str| CoreCommandSuggestion {
            kind: CoreCommandSuggestionKind::Search,
            resolved_url: format!("https://search.example/?q={text}"),
            command_id: None,
            ..command(text)
        };
        let input = |query: &str| CoreCommandBarInput {
            query: query.into(),
            field: query.into(),
            completion_removed: false,
            show_known_addresses: true,
            local: vec![command("New Note in Split View"), command("Add Split View"), command("Add Top Split")],
            primary: Some(search(query)),
            ai_search: None,
            remote: (0..8)
                .map(|index| CoreCommandSuggestion {
                    kind: CoreCommandSuggestionKind::GoogleSuggestion,
                    ..search(&format!("{query} {index}"))
                })
                .collect(),
        };
        let tags = |query: &str| -> Vec<String> {
            assemble(&input(query))
                .iter()
                .map(|row| match row.source {
                    CoreCommandSuggestionSource::Local { index } => format!("L{index}"),
                    CoreCommandSuggestionSource::Remote { index } => format!("R{index}"),
                    CoreCommandSuggestionSource::Primary => "P".into(),
                    CoreCommandSuggestionSource::AiSearch => "A".into(),
                    CoreCommandSuggestionSource::KnownAddress { .. } => "K".into(),
                })
                .collect()
        };
        assert_eq!(tags("split")[..5], ["P", "L0", "L1", "L2", "R0"]);
        assert_eq!(tags("add split")[..3], ["L1", "P", "L2"]);
        assert_eq!(tags("sp")[0], "P");
        let mut named = input("add");
        assert_eq!(assemble(&named)[0].source, CoreCommandSuggestionSource::Local { index: 1 });
        named.field.push(' ');
        assert_eq!(assemble(&named)[0].source, CoreCommandSuggestionSource::Primary);
        named.field.pop();
        named.completion_removed = true;
        assert_eq!(assemble(&named)[0].source, CoreCommandSuggestionSource::Primary);
        let mut short = input("ad");
        short.ai_search = Some(CoreCommandSuggestion { kind: CoreCommandSuggestionKind::AiSearch, ..search("ask") });
        let rows = assemble(&short);
        assert_eq!(rows[0].source, CoreCommandSuggestionSource::Primary);
        assert_eq!(rows[1].source, CoreCommandSuggestionSource::AiSearch);
        assert_eq!(rows[2].source, CoreCommandSuggestionSource::Local { index: 1 });
    }

    #[test]
    fn split_lists_the_four_directions_under_the_search_in_both_catalogs() {
        use CoreCommandSuggestionSource::{Local, Primary};
        let directions = [
            ("addTopSplit", "Add Top Split"),
            ("addLeftSplit", "Add Left Split"),
            ("addRightSplit", "Add Right Split"),
            ("addBottomSplit", "Add Bottom Split"),
        ];
        for (native, order) in [(true, [3, 0, 2, 1]), (false, [0, 1, 2, 3])] {
            let action = |id: &str, title: &str| CoreCommandSuggestion {
                command_id: native.then(|| id.to_owned()),
                resolved_url: if native { String::new() } else { format!("openarc-command:{id}") },
                ..command(title)
            };
            let mut input = CoreCommandBarInput {
                query: "split".into(),
                field: "split".into(),
                completion_removed: false,
                show_known_addresses: true,
                local: order.map(|i| action(directions[i].0, directions[i].1)).to_vec(),
                primary: Some(CoreCommandSuggestion { kind: CoreCommandSuggestionKind::Search, ..command("split") }),
                ai_search: None,
                remote: vec![],
            };
            for has_page in [false, true] {
                if has_page {
                    input.local.insert(0, action("newNoteInSplitView", "New Note in Split View"));
                    input.local.insert(1, action("addSplitView", "Add Split View"));
                }
                let rows = assemble(&input);
                if has_page {
                    assert_eq!(rows[0].source, Local { index: 1 });
                }
                let search = usize::from(has_page);
                assert_eq!(rows[search].source, Primary);
                for (row, (_, title)) in rows[search + 1..search + 5].iter().zip(directions) {
                    let Local { index } = row.source else { panic!("expected a direction") };
                    assert_eq!(input.local[index as usize].display_text, title);
                }
                assert_eq!(rows.len(), if has_page { 7 } else { 5 });
                input.ai_search = Some(CoreCommandSuggestion {
                    kind: CoreCommandSuggestionKind::AiSearch,
                    resolved_url: "https://ask.example/split".into(),
                    ..command("Ask")
                });
                let with_ai = assemble(&input);
                assert_eq!(with_ai[..search + 5], rows[..search + 5]);
                assert_eq!(with_ai[search + 5].source, CoreCommandSuggestionSource::AiSearch);
                input.ai_search = None;
                if !has_page {
                    input.local.push(CoreCommandSuggestion {
                        kind: CoreCommandSuggestionKind::History,
                        resolved_url: "https://split.example/".into(),
                        command_id: None,
                        ..command("Split example")
                    });
                    assert_eq!(assemble(&input)[..5], rows[..5]);
                    input.local.pop();
                }
            }
        }
    }

    #[test]
    fn space_lists_management_then_destinations_before_remote_suggestions() {
        use CoreCommandSuggestionSource::{Local, Primary, Remote};
        let mut local: Vec<_> = ["Work", "Home", "Study", "Reading"]
            .into_iter()
            .enumerate()
            .map(|(index, name)| CoreCommandSuggestion {
                command_id: None,
                resolved_url: crate::command_actions::named_action_row(index as u32),
                is_action: true,
                ..command(&format!("Focus on {name}"))
            })
            .collect();
        local.push(CoreCommandSuggestion { command_id: Some("newSpace".into()), ..command("New Space…") });
        local.push(CoreCommandSuggestion {
            command_id: None,
            resolved_url: "openarc-command:manageSpaces".into(),
            ..command("Manage Spaces…")
        });
        let rows = assemble(&CoreCommandBarInput {
            query: "space".into(),
            field: "space".into(),
            completion_removed: false,
            show_known_addresses: true,
            local,
            primary: Some(CoreCommandSuggestion { kind: CoreCommandSuggestionKind::Search, ..command("space") }),
            ai_search: None,
            remote: vec![CoreCommandSuggestion {
                kind: CoreCommandSuggestionKind::GoogleSuggestion,
                resolved_url: "https://example.org/?q=space+travel".into(),
                ..command("space travel")
            }],
        });
        assert_eq!(rows[0].source, Primary);
        for (row, index) in rows[1..7].iter().zip([5, 4, 0, 1, 2, 3]) {
            assert_eq!(row.source, Local { index });
        }
        assert_eq!(rows[7].source, Remote { index: 0 });
    }

    #[test]
    fn split_targets_an_available_pane_in_either_command_catalog() {
        use CoreCommandSuggestionSource::{Local, Primary};
        for native in [true, false] {
            let action = |id: &str, title: &str| CoreCommandSuggestion {
                command_id: native.then(|| id.to_owned()),
                resolved_url: if native { String::new() } else { format!("openarc-command:{id}") },
                ..command(title)
            };
            let mut input = CoreCommandBarInput {
                query: "split".into(),
                field: "split".into(),
                completion_removed: false,
                show_known_addresses: true,
                local: vec![
                    action("newNoteInSplitView", "New Note in Split View"),
                    action("addTopSplit", "Add Top Split"),
                    action("addSplitView", "Add Split View"),
                ],
                primary: Some(CoreCommandSuggestion { kind: CoreCommandSuggestionKind::Search, ..command("split") }),
                ai_search: None,
                remote: vec![],
            };
            let rows = assemble(&input);
            assert_eq!(rows[0].source, Local { index: 2 });
            assert_eq!(rows[1].source, Primary);
            assert_eq!(rows[2].source, Local { index: 1 });
            assert_eq!(rows.len(), 4);
            input.field.push(' ');
            assert_eq!(assemble(&input)[0].source, Primary);
            input.field.pop();
            input.completion_removed = true;
            assert_eq!(assemble(&input)[0].source, Primary);
            input.completion_removed = false;
            input.local.pop();
            assert_eq!(assemble(&input)[0].source, Primary);
        }
    }

    #[test]
    fn a_command_is_found_by_its_shortcut() {
        let restore = shortcut_search_aliases("t", COMMAND | SHIFT);
        assert_eq!(restore[0], "\u{21E7}\u{2318}T");
        assert!(restore.contains(&"shift cmd t".to_owned()));
        assert!(restore.contains(&"shift command+t".to_owned()));
        assert_eq!(shortcut_display_text("\u{f701}", COMMAND | OPTION), "\u{2325}\u{2318}\u{2193}");
        assert!(shortcut_search_aliases("", 0).is_empty());
    }

    #[test]
    fn commands_match_their_words_without_case_or_accents() {
        let commands = vec![
            vec!["New Note".to_owned(), "note".to_owned()],
            vec!["Réglages".to_owned()],
            vec!["New Tab".to_owned()],
        ];
        assert_eq!(matching_commands("new", &commands, 6), vec![0, 2]);
        assert_eq!(matching_commands("REGL", &commands, 6), vec![1]);
        assert_eq!(matching_commands("new", &commands, 1), vec![0]);
        assert!(matching_commands("  ", &commands, 6).is_empty());
    }
}
