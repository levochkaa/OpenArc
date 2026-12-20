//! Notes: rich-text notes kept as Markdown, opened in tabs at `openarc://notes/<id>`. The core reads and
//! writes their Markdown (`markdown`), finds notes by their words, and plans exports and imports. The
//! platform edits the rich text, keeps the open notes and stores them in the profile database.

pub mod markdown;
pub mod transfer;

use crate::bytes::Bytes;
use std::collections::HashMap;
use std::sync::{Arc, Mutex};

use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use unicode_segmentation::UnicodeSegmentation;

use self::markdown::{
    CoreNoteBlock, CoreNoteInlineShortcut, CoreNoteParagraph, CoreNoteRun, IMAGE_SCHEME, block_from_raw, block_raw,
};
use crate::import::foundation as f;
use crate::sync::text::{fold_search, fold_search_widths, has_prefix, is_whitespace};
use crate::web::components::UrlComponents;
use crate::web::internal_urls::{CANONICAL_SCHEME, NOTES_HOST};

pub const ATTACHMENTS_FOLDER: &str = "attachments";

// MARK: - Addresses

pub fn url_string(note_id: &str) -> String {
    format!("{CANONICAL_SCHEME}://{NOTES_HOST}/{note_id}")
}

/// IDs are UUIDs; a hand-made address with anything else opens no note.
pub fn is_valid_id(id: &str) -> bool {
    !id.is_empty() && id.len() <= 64 && id.bytes().all(|byte| byte.is_ascii_alphanumeric() || byte == b'-')
}

/// The note a tab address shows, if it is a note address.
pub fn note_id(url: &str) -> Option<String> {
    let components = UrlComponents::parse(f::trim(url))?;
    if f::lowercased(&components.scheme()?) != CANONICAL_SCHEME || f::lowercased(&components.host()?) != NOTES_HOST {
        return None;
    }
    let path = components.path();
    let id = path.split('/').find(|part| !part.is_empty()).unwrap_or_default();
    is_valid_id(id).then(|| id.to_owned())
}

// MARK: - Notes

/// No title and no text: closing it deletes it.
pub fn is_empty(title: &str, markdown: &str) -> bool {
    f::trim(title).is_empty() && f::trim(markdown).is_empty()
}

/// The title, or `untitled` for a note without one.
pub fn display_title(title: &str, untitled: &str) -> String {
    let trimmed = f::trim(title);
    if trimmed.is_empty() { untitled.to_owned() } else { trimmed.to_owned() }
}

/// `folding(options: [.caseInsensitive, .diacriticInsensitive, .widthInsensitive])`.
fn folded(text: &str) -> String {
    fold_search_widths(text)
}

/// The words of a query: folded, split at white space.
fn query_words(query: &str) -> Vec<String> {
    let mut words = Vec::new();
    let mut current = String::new();
    for character in folded(query).graphemes(true) {
        if character.chars().next().is_some_and(char::is_whitespace) {
            if !current.is_empty() {
                words.push(std::mem::take(&mut current));
            }
        } else {
            current.push_str(character);
        }
    }
    if !current.is_empty() {
        words.push(current);
    }
    words
}

/// Whether the text holds the word, character by character.
fn contains(text: &str, word: &str) -> bool {
    if word.is_empty() {
        return true;
    }
    if text.is_ascii() && word.is_ascii() {
        return text.contains(word);
    }
    let text: Vec<&str> = text.graphemes(true).collect();
    let word: Vec<&str> = word.graphemes(true).collect();
    text.windows(word.len()).any(|window| window == word.as_slice())
}

/// A line of the note's text around the first match of the query's first word, for a result's detail.
pub fn snippet(markdown: &str, query: &str, length: usize) -> Option<String> {
    let text = markdown::plain_text(markdown).replace('\n', " ");
    let text = text.trim_matches(is_whitespace);
    if text.is_empty() {
        return None;
    }
    let characters: Vec<&str> = text.graphemes(true).collect();
    let prefix = |count: usize| characters[..count.min(characters.len())].concat();
    let Some(word) = query_words(query).into_iter().next() else { return Some(prefix(length)) };
    // `range(of:options: [.caseInsensitive, .diacriticInsensitive])`: the first stretch that folds to the word.
    let found = (0..characters.len()).find(|&start| {
        let mut stretch = String::new();
        for character in &characters[start..] {
            stretch.push_str(character);
            let folded_stretch = fold_search(&stretch);
            if folded_stretch == word {
                return true;
            }
            if !word.starts_with(&folded_stretch) {
                return false;
            }
        }
        false
    });
    let Some(lower) = found else { return Some(prefix(length)) };
    let start = lower - lower.min(24);
    let end = start + length.min(characters.len() - start);
    Some(format!(
        "{}{}{}",
        if start == 0 { "" } else { "…" },
        characters[start..end].concat(),
        if end == characters.len() { "" } else { "…" }
    ))
}

/// A note as the search index keeps it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreNoteText {
    pub id: String,
    pub title: String,
    pub markdown: String,
    /// Seconds on one clock; the latest edited sorts first.
    pub updated_at: f64,
}

struct IndexedNote {
    updated_at: f64,
    title: String,
    text: String,
}

/// A profile's notes by their words, for the command bar and the notes list.
#[derive(uniffi::Object)]
pub struct CoreNotesIndex {
    untitled: String,
    notes: Mutex<HashMap<String, IndexedNote>>,
}

impl CoreNotesIndex {
    fn indexed(&self, note: &CoreNoteText) -> IndexedNote {
        let title = folded(&display_title(&note.title, &self.untitled));
        let text = format!("{title} {}", folded(&markdown::plain_text(&note.markdown)));
        IndexedNote { updated_at: note.updated_at, title, text }
    }
}

#[uniffi::export]
impl CoreNotesIndex {
    /// `untitled` names a note without a title.
    #[uniffi::constructor]
    pub fn new(untitled: String) -> Arc<Self> {
        Arc::new(Self { untitled, notes: Mutex::new(HashMap::new()) })
    }

    pub fn set(&self, note: CoreNoteText) {
        let indexed = self.indexed(&note);
        self.notes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).insert(note.id, indexed);
    }

    pub fn remove(&self, id: String) {
        self.notes.lock().unwrap_or_else(std::sync::PoisonError::into_inner).remove(&id);
    }

    /// Notes whose title or text hold every word of the query: title matches first, then the latest edited.
    pub fn search(&self, query: String, limit: u32) -> Vec<String> {
        let words = query_words(&query);
        if words.is_empty() || limit == 0 {
            return Vec::new();
        }
        let notes = self.notes.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut ordered: Vec<(&String, &IndexedNote)> = notes.iter().collect();
        ordered.sort_by(|left, right| {
            right.1.updated_at.total_cmp(&left.1.updated_at).then_with(|| crate::sync::text::order(left.0, right.0))
        });
        let mut title_matches = Vec::new();
        let mut text_matches = Vec::new();
        for (id, note) in ordered {
            if words.iter().all(|word| contains(&note.title, word)) {
                title_matches.push(id.clone());
            } else if words.iter().all(|word| contains(&note.text, word)) {
                text_matches.push(id.clone());
            }
        }
        title_matches.into_iter().chain(text_matches).take(limit as usize).collect()
    }
}

// MARK: - Export and import

/// The Markdown file a note exports to: its title as the first line's heading, then its body.
pub fn export_document(title: &str, body: &str) -> String {
    let heading = format!("# {}", title.replace('\n', " "));
    if body.is_empty() {
        format!("{heading}\n")
    } else {
        format!("{heading}\n\n{body}{}", if body.ends_with('\n') { "" } else { "\n" })
    }
}

/// A file name from a title: no path separators, line breaks, control characters or leading dots, at most
/// 100 characters.
pub fn export_file_name(title: &str, untitled: &str) -> String {
    let categories = CodePointMapData::<GeneralCategory>::new();
    let name: String = title
        .chars()
        .map(|character| {
            let forbidden = "/\\:?*\"<>|".contains(character)
                || matches!(character, '\n' | '\u{B}' | '\u{C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
                || matches!(categories.get(character), GeneralCategory::Control | GeneralCategory::Format);
            if forbidden { '-' } else { character }
        })
        .collect();
    let mut name = name.trim_matches(is_whitespace);
    while has_prefix(name, ".") {
        name = &name[1..];
    }
    let shortened: String = name.graphemes(true).take(100).collect();
    let name = shortened.trim_matches(is_whitespace);
    if name.is_empty() { untitled.to_owned() } else { name.to_owned() }
}

/// File names for the notes' titles in a folder that already holds `existing`: the second of a name gets
/// " 2", and so on.
pub fn export_file_names(titles: &[String], existing: &[String], untitled: &str) -> Vec<String> {
    let mut used: Vec<String> = existing.iter().map(|name| crate::sync::text::canonical(name).into_owned()).collect();
    titles
        .iter()
        .map(|title| {
            let base = export_file_name(&display_title(title, untitled), untitled);
            let mut candidate = format!("{base}.md");
            let mut number = 2;
            while used.iter().any(|name| *name == crate::sync::text::canonical(&candidate)) {
                candidate = format!("{base} {number}.md");
                number += 1;
            }
            used.push(crate::sync::text::canonical(&candidate).into_owned());
            candidate
        })
        .collect()
}

/// The file extension for a picture's bytes.
pub fn export_image_extension(head: &[u8]) -> String {
    if head.starts_with(&[0xFF, 0xD8]) {
        "jpg".to_owned()
    } else if head.starts_with(&[0x47, 0x49, 0x46]) {
        "gif".to_owned()
    } else {
        "png".to_owned()
    }
}

/// A picture an export writes beside the note, and the file it goes to.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNoteExportImage {
    pub id: String,
    pub file_name: String,
}

/// The body with its pictures pointing at their files in `attachments/`.
pub fn export_body(markdown: &str, images: &[CoreNoteExportImage]) -> String {
    images.iter().fold(markdown.to_owned(), |body, image| {
        body.replace(&format!("({IMAGE_SCHEME}:{})", image.id), &format!("({ATTACHMENTS_FOLDER}/{})", image.file_name))
    })
}

/// A note read from a file.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreImportedNoteText {
    pub title: String,
    pub markdown: String,
}

/// A Markdown note: the first line's heading is its title, else `fallback_title`.
pub fn import_markdown(text: &str, fallback_title: &str) -> CoreImportedNoteText {
    let normalized = text.replace("\r\n", "\n");
    let mut lines: Vec<&str> = normalized.split('\n').collect();
    let mut title = fallback_title.to_owned();
    if let Some(first) = lines.first().copied()
        && has_prefix(first, "# ")
    {
        title = first.graphemes(true).skip(2).collect::<String>().trim_matches(is_whitespace).to_owned();
        lines.remove(0);
        if lines.first().is_some_and(|line| line.trim_matches(is_whitespace).is_empty()) {
            lines.remove(0);
        }
    }
    while lines.last().is_some_and(|line| line.trim_matches(is_whitespace).is_empty()) {
        lines.pop();
    }
    CoreImportedNoteText { title, markdown: lines.join("\n") }
}

/// A picture a Markdown file shows from beside it, `![alt](path)`, in UTF-16 units of the body.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNoteImageReference {
    pub location: u32,
    pub length: u32,
    pub path: String,
}

/// ICU's `\s`.
fn is_regex_space(character: char) -> bool {
    matches!(character, '\t' | '\n' | '\u{C}' | '\r')
        || matches!(
            CodePointMapData::<GeneralCategory>::new().get(character),
            GeneralCategory::SpaceSeparator | GeneralCategory::LineSeparator | GeneralCategory::ParagraphSeparator
        )
}

/// The pictures a Markdown body shows from files: `![alt](path)` whose path is no address and no note
/// picture.
pub fn local_image_references(markdown: &str) -> Vec<CoreNoteImageReference> {
    let mut references = Vec::new();
    let mut search = 0;
    while let Some(offset) = markdown[search..].find("![") {
        let start = search + offset;
        let found = markdown[start + 2..].find(']').and_then(|close| {
            let close = start + 2 + close;
            let rest = markdown[close..].strip_prefix("](")?;
            let length =
                rest.find(|character: char| character == ')' || is_regex_space(character)).unwrap_or(rest.len());
            (length > 0 && rest[length..].starts_with(')')).then(|| (rest[..length].to_owned(), close + 2 + length + 1))
        });
        let Some((path, end)) = found else {
            search = start + markdown[start..].chars().next().map_or(1, char::len_utf8);
            continue;
        };
        if !path.contains("://") && !has_prefix(&path, &format!("{IMAGE_SCHEME}:")) {
            references.push(CoreNoteImageReference {
                location: markdown[..start].encode_utf16().count() as u32,
                length: markdown[start..end].encode_utf16().count() as u32,
                path,
            });
        }
        search = end;
    }
    references
}

/// An HTML page's `<title>`, its entities read.
pub fn html_title(data: &[u8]) -> Option<String> {
    let html = std::str::from_utf8(data).ok()?;
    let lower = html.to_ascii_lowercase();
    let start = lower.find("<title>")? + "<title>".len();
    let end = start + lower[start..].find("</title>")?;
    let title = html[start..end]
        .replace("&amp;", "&")
        .replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&#39;", "'");
    let title = f::trim(&title);
    (!title.is_empty()).then(|| title.to_owned())
}

/// An HTML note's title and body: the page's title, or the body's first heading, which then leaves the body.
pub fn import_html(title: Option<&str>, markdown: &str, fallback_title: &str) -> CoreImportedNoteText {
    let mut title = title.unwrap_or_default().to_owned();
    let mut markdown = markdown.to_owned();
    if title.is_empty() || has_prefix(&markdown, &format!("# {title}")) {
        let lines: Vec<&str> = markdown.split('\n').collect();
        if let Some(first) = lines.first()
            && has_prefix(first, "# ")
        {
            if title.is_empty() {
                title = first.graphemes(true).skip(2).collect();
            }
            markdown = lines[1..]
                .iter()
                .skip_while(|line| line.trim_matches(is_whitespace).is_empty())
                .copied()
                .collect::<Vec<_>>()
                .join("\n");
        }
    }
    let markdown = markdown.trim_matches(|character| {
        matches!(character, '\n' | '\u{B}' | '\u{C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
    });
    CoreImportedNoteText {
        title: if title.is_empty() { fallback_title.to_owned() } else { title },
        markdown: markdown.to_owned(),
    }
}

// MARK: - Exports

#[uniffi::export(name = "core_note_url_string")]
pub fn note_url_string(note_id: String) -> String {
    url_string(&note_id)
}

#[uniffi::export(name = "core_note_id")]
pub fn note_id_from_url(url: String) -> Option<String> {
    note_id(&url)
}

#[uniffi::export(name = "core_note_is_valid_id")]
pub fn note_is_valid_id(id: String) -> bool {
    is_valid_id(&id)
}

#[uniffi::export(name = "core_note_is_empty")]
pub fn note_is_empty(title: String, markdown: String) -> bool {
    is_empty(&title, &markdown)
}

#[uniffi::export(name = "core_note_display_title")]
pub fn note_display_title(title: String, untitled: String) -> String {
    display_title(&title, &untitled)
}

#[uniffi::export(name = "core_note_plain_text")]
pub fn note_plain_text(markdown: String) -> String {
    markdown::plain_text(&markdown)
}

#[uniffi::export(name = "core_note_image_ids")]
pub fn note_image_ids(markdown: String) -> Vec<String> {
    markdown::image_ids(&markdown)
}

#[uniffi::export(name = "core_note_snippet")]
pub fn note_snippet(markdown: String, query: String, length: u32) -> Option<String> {
    snippet(&markdown, &query, length as usize)
}

#[uniffi::export(name = "core_note_block_from_raw")]
pub fn note_block_from_raw(raw: String) -> CoreNoteBlock {
    block_from_raw(&raw)
}

#[uniffi::export(name = "core_note_block_raw")]
pub fn note_block_raw(block: CoreNoteBlock) -> String {
    block_raw(block)
}

/// A line's block, and the text after its prefix.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreNoteLine {
    pub block: CoreNoteBlock,
    pub content: String,
}

#[uniffi::export(name = "core_note_parse_block")]
pub fn note_parse_block(line: String) -> CoreNoteLine {
    let (block, content) = markdown::parse_block(&line);
    CoreNoteLine { block, content }
}

/// A body's paragraphs to draw: each line's block and runs.
#[uniffi::export(name = "core_note_body")]
pub fn note_body(markdown: String) -> Vec<CoreNoteParagraph> {
    markdown::body_lines(&markdown).into_iter().map(|(block, runs)| CoreNoteParagraph { block, runs }).collect()
}

#[uniffi::export(name = "core_note_inline_runs")]
pub fn note_inline_runs(line: String) -> Vec<CoreNoteRun> {
    markdown::inline_runs(&line)
}

#[uniffi::export(name = "core_note_inline_plain_text")]
pub fn note_inline_plain_text(line: String) -> String {
    markdown::inline_plain_text(&line)
}

#[uniffi::export(name = "core_note_inline_markdown")]
pub fn note_inline_markdown(runs: Vec<CoreNoteRun>, heading: bool) -> String {
    markdown::inline_markdown(&runs, heading)
}

#[uniffi::export(name = "core_note_markdown")]
pub fn note_markdown(paragraphs: Vec<CoreNoteParagraph>, ends_with_line_break: bool) -> String {
    markdown::markdown(&paragraphs, ends_with_line_break)
}

#[uniffi::export(name = "core_note_escaping_list_number")]
pub fn note_escaping_list_number(line: String) -> String {
    markdown::escaping_list_number(&line)
}

#[uniffi::export(name = "core_note_list_marker")]
pub fn note_list_marker(block: CoreNoteBlock, number: i64) -> Option<String> {
    markdown::list_marker(block, number)
}

#[uniffi::export(name = "core_note_block_shortcut")]
pub fn note_block_shortcut(prefix: String, current: CoreNoteBlock) -> Option<CoreNoteBlock> {
    markdown::block_shortcut(&prefix, current)
}

#[uniffi::export(name = "core_note_inline_shortcut")]
pub fn note_inline_shortcut(before: String) -> Option<CoreNoteInlineShortcut> {
    markdown::inline_shortcut(&before)
}

#[uniffi::export(name = "core_notes_export_document")]
pub fn notes_export_document(title: String, body: String) -> String {
    export_document(&title, &body)
}

#[uniffi::export(name = "core_notes_export_file_name")]
pub fn notes_export_file_name(title: String, untitled: String) -> String {
    export_file_name(&title, &untitled)
}

#[uniffi::export(name = "core_notes_export_file_names")]
pub fn notes_export_file_names(titles: Vec<String>, existing: Vec<String>, untitled: String) -> Vec<String> {
    export_file_names(&titles, &existing, &untitled)
}

#[uniffi::export(name = "core_notes_export_image_extension")]
pub fn notes_export_image_extension(head: Bytes) -> String {
    export_image_extension(&head)
}

#[uniffi::export(name = "core_notes_export_body")]
pub fn notes_export_body(markdown: String, images: Vec<CoreNoteExportImage>) -> String {
    export_body(&markdown, &images)
}

#[uniffi::export(name = "core_notes_import_markdown")]
pub fn notes_import_markdown(text: String, fallback_title: String) -> CoreImportedNoteText {
    import_markdown(&text, &fallback_title)
}

#[uniffi::export(name = "core_notes_local_image_references")]
pub fn notes_local_image_references(markdown: String) -> Vec<CoreNoteImageReference> {
    local_image_references(&markdown)
}

#[uniffi::export(name = "core_notes_html_title")]
pub fn notes_html_title(data: Bytes) -> Option<String> {
    html_title(&data)
}

#[uniffi::export(name = "core_notes_import_html")]
pub fn notes_import_html(title: Option<String>, markdown: String, fallback_title: String) -> CoreImportedNoteText {
    import_html(title.as_deref(), &markdown, &fallback_title)
}

#[cfg(test)]
mod fixture_tests;
