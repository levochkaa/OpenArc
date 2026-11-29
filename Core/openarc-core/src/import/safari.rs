//! The ZIP Safari writes with File > Export Browsing Data: `Bookmarks.html`, one `History.json` per Safari
//! profile and `Passwords.csv`. Files are told apart by type and content rather than by name.

use crate::bytes::Bytes;
use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::path::Path;

use serde_json::Value;

use super::foundation::{self as f};
use super::*;

const MAXIMUM_HISTORY_FILE_SIZE: u64 = 512 * 1024 * 1024;
const MAXIMUM_PASSWORDS_FILE_SIZE: u64 = 64 * 1024 * 1024;

// MARK: - History

/// Entries of a history file, whose metadata says `"data_type": "history"`; `None` for any other JSON. The
/// file is read as `JSONDecoder` reads it: an entry without an address, or a field of the wrong type, refuses
/// the whole file.
pub fn history_documents(data: &[u8]) -> Option<Vec<CoreSearchDocument>> {
    let file = serde_json::from_slice::<Value>(data).ok()?;
    let file = file.as_object()?;
    let metadata = file.get("metadata")?.as_object()?;
    if metadata.get("data_type")?.as_str()? != "history" {
        return None;
    }
    let entries = match file.get("history") {
        None | Some(Value::Null) => return Some(Vec::new()),
        Some(Value::Array(entries)) => entries,
        Some(_) => return None,
    };
    let optional_double = |value: Option<&Value>| -> Result<Option<f64>, ()> {
        match value {
            None | Some(Value::Null) => Ok(None),
            Some(Value::Number(number)) => number.as_f64().map(Some).ok_or(()),
            Some(_) => Err(()),
        }
    };
    let mut documents = Vec::new();
    for entry in entries {
        let entry = entry.as_object()?;
        let url = entry.get("url")?.as_str()?;
        let title = match entry.get("title") {
            None | Some(Value::Null) => None,
            Some(Value::String(title)) => Some(title.as_str()),
            Some(_) => return None,
        };
        let time = optional_double(entry.get("time_usec")).ok()?;
        let visits = optional_double(entry.get("visit_count")).ok()?;
        let Some(scheme) = f::url_scheme(url).map(|scheme| f::lowercased(&scheme)) else { continue };
        if !matches!(scheme.as_str(), "http" | "https" | "file") {
            continue;
        }
        let visits = visits.unwrap_or(1.0);
        documents.push(CoreSearchDocument {
            title: title.unwrap_or_default().to_owned(),
            url_string: url.to_owned(),
            visit_count: if visits.is_finite() { (visits.trunc().clamp(-9.2e18, 9.2e18) as i64).max(1) } else { 1 },
            typed_count: 0,
            last_visit: time.unwrap_or(0.0) / 1_000_000.0,
        });
    }
    Some(documents)
}

/// Pages from every profile's history, a page visited in several counted once.
fn merged_history(lists: Vec<Vec<CoreSearchDocument>>, limit: i64) -> Vec<CoreSearchDocument> {
    let mut by_url: HashMap<String, CoreSearchDocument> = HashMap::new();
    for document in lists.into_iter().flatten() {
        let Some(existing) = by_url.get_mut(&document.url_string) else {
            by_url.insert(document.url_string.clone(), document);
            continue;
        };
        existing.visit_count += document.visit_count;
        if document.last_visit > existing.last_visit {
            existing.last_visit = document.last_visit;
            if !document.title.is_empty() {
                existing.title = document.title;
            }
        }
    }
    let mut values: Vec<CoreSearchDocument> = by_url.into_values().collect();
    // Pages visited at the same moment keep the order of their addresses, so no hash order leaks out.
    values.sort_by(|left, right| {
        right
            .last_visit
            .partial_cmp(&left.last_visit)
            .unwrap_or(std::cmp::Ordering::Equal)
            .then_with(|| crate::sync::text::order(&left.url_string, &right.url_string))
    });
    values.truncate(limit.max(0) as usize);
    values
}

// MARK: - Passwords

/// Passwords from the `Title,URL,Username,Password,Notes,OTPAuth` file, found by their column names.
pub fn logins(data: &[u8]) -> Vec<CoreImportedLogin> {
    let Ok(text) = std::str::from_utf8(data) else { return Vec::new() };
    let rows = csv_rows(text);
    let Some(header) = rows.first() else { return Vec::new() };
    let header: Vec<String> = header.iter().map(|field| f::lowercased(field.trim_matches(f::is_whitespace))).collect();
    let column = |name: &str| header.iter().position(|field| field == name);
    let (Some(url), Some(username), Some(password)) = (column("url"), column("username"), column("password")) else {
        return Vec::new();
    };
    rows[1..]
        .iter()
        .filter_map(|row| {
            if row.len() <= url.max(username).max(password) || row[password].is_empty() {
                return None;
            }
            let origin = super::password_origin(&row[url])?;
            Some(CoreImportedLogin { origin, username: row[username].clone(), password: row[password].clone() })
        })
        .collect()
}

/// `Character.isNewline`; a CR LF pair is one character.
fn is_newline(character: char) -> bool {
    matches!(character, '\n' | '\u{B}' | '\u{C}' | '\r' | '\u{85}' | '\u{2028}' | '\u{2029}')
}

/// Fields of a comma-separated text, with quoted fields holding commas, line breaks and doubled quotes.
pub fn csv_rows(text: &str) -> Vec<Vec<String>> {
    let mut rows = Vec::new();
    let mut row: Vec<String> = Vec::new();
    let mut field = String::new();
    let mut quoted = false;
    let mut characters = text.chars().peekable();
    let is_blank = |row: &[String]| row.len() == 1 && row[0].is_empty();
    while let Some(character) = characters.next() {
        // A carriage return and line feed are one character, as Swift reads text.
        let pair = character == '\r' && characters.peek() == Some(&'\n');
        if pair {
            characters.next();
        }
        if quoted {
            if character == '"' {
                if characters.peek() == Some(&'"') {
                    field.push('"');
                    characters.next();
                } else {
                    quoted = false;
                }
            } else {
                field.push(character);
                if pair {
                    field.push('\n');
                }
            }
        } else if character == '"' {
            quoted = true;
        } else if character == ',' {
            row.push(std::mem::take(&mut field));
        } else if is_newline(character) {
            row.push(std::mem::take(&mut field));
            if !is_blank(&row) {
                rows.push(std::mem::take(&mut row));
            }
            row.clear();
        } else if character != '\u{FEFF}' {
            field.push(character);
        }
    }
    row.push(field);
    if !is_blank(&row) {
        rows.push(row);
    }
    rows
}

// MARK: - The archive

/// Calls `body` with each file of the type, leaving out the system's resource forks and files over the size
/// limit. `false` when the archive cannot be opened.
fn each_file(archive: &Path, extension: &str, maximum_size: u64, mut body: impl FnMut(Vec<u8>)) -> bool {
    let Ok(file) = File::open(archive) else { return false };
    let Ok(mut zip) = zip::ZipArchive::new(file) else { return false };
    for index in 0..zip.len() {
        let Ok(mut entry) = zip.by_index(index) else { continue };
        if entry.is_dir() || entry.is_symlink() {
            continue;
        }
        let path = entry.name().to_owned();
        let name = path.trim_end_matches('/').rsplit('/').next().unwrap_or_default();
        let matches_extension = name
            .rsplit_once('.')
            .filter(|(stem, _)| !stem.is_empty())
            .is_some_and(|(_, found)| found.eq_ignore_ascii_case(extension));
        if !matches_extension || name.starts_with('.') || path.starts_with("__MACOSX/") || entry.size() > maximum_size {
            continue;
        }
        let mut data = Vec::with_capacity(entry.size() as usize);
        if entry.read_to_end(&mut data).is_err() {
            continue;
        }
        body(data);
    }
    true
}

/// `None` when the archive cannot be opened or holds no bookmarks file.
pub fn archive_bookmark_items(archive: &Path, untitled_folder: &str) -> Option<Vec<CoreBookmarkImportItem>> {
    let mut found = false;
    let mut result: Option<Vec<CoreBookmarkImportItem>> = None;
    each_file(archive, "html", super::netscape::MAXIMUM_FILE_SIZE as u64, |data| {
        found = true;
        let items = super::netscape::bookmark_items(&data, untitled_folder);
        if !items.is_empty() && result.is_none() {
            result = Some(items);
        }
    });
    result.or_else(|| found.then(Vec::new))
}

pub fn archive_history(archive: &Path, limit: i64) -> Vec<CoreSearchDocument> {
    let mut lists = Vec::new();
    each_file(archive, "json", MAXIMUM_HISTORY_FILE_SIZE, |data| {
        if let Some(documents) = history_documents(&data) {
            lists.push(documents);
        }
    });
    merged_history(lists, limit)
}

pub fn archive_logins(archive: &Path) -> Vec<CoreImportedLogin> {
    let mut result: Vec<CoreImportedLogin> = Vec::new();
    each_file(archive, "csv", MAXIMUM_PASSWORDS_FILE_SIZE, |data| {
        for entry in logins(&data) {
            let known = result.iter().any(|login| {
                crate::sync::text::same(&login.origin, &entry.origin)
                    && crate::sync::text::same(&login.username, &entry.username)
            });
            if !known {
                result.push(entry);
            }
        }
    });
    result
}

// MARK: - Exports

#[uniffi::export(name = "core_import_safari_history_documents")]
pub fn import_safari_history_documents(data: Bytes) -> Option<Vec<CoreSearchDocument>> {
    history_documents(&data)
}

#[uniffi::export(name = "core_import_safari_logins")]
pub fn import_safari_logins(data: Bytes) -> Vec<CoreImportedLogin> {
    logins(&data)
}

#[uniffi::export(name = "core_import_csv_rows")]
pub fn import_csv_rows(text: String) -> Vec<Vec<String>> {
    csv_rows(&text)
}

#[uniffi::export(name = "core_import_safari_archive_bookmarks")]
pub fn import_safari_archive_bookmarks(
    archive: String,
    untitled_folder: String,
) -> Option<Vec<CoreBookmarkImportItem>> {
    archive_bookmark_items(Path::new(&archive), &untitled_folder)
}

#[uniffi::export(name = "core_import_safari_archive_history")]
pub fn import_safari_archive_history(archive: String, limit: i64) -> Vec<CoreSearchDocument> {
    archive_history(Path::new(&archive), limit)
}

#[uniffi::export(name = "core_import_safari_archive_logins")]
pub fn import_safari_archive_logins(archive: String) -> Vec<CoreImportedLogin> {
    archive_logins(Path::new(&archive))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn csv_fields_hold_quotes_commas_and_line_breaks() {
        let rows = csv_rows("\u{FEFF}Title,URL\r\n\"a,b\",\"x\"\"y\"\r\n\"multi\nline\",z\n\n");
        assert_eq!(rows, vec![vec!["Title", "URL"], vec!["a,b", "x\"y"], vec!["multi\nline", "z"]]);
    }

    #[test]
    fn history_files_need_every_entry_whole() {
        let file = br#"{"metadata": {"data_type": "history"}, "history": [{"url": "https://a.example", "time_usec": 2.5e6, "visit_count": 3.0}]}"#;
        let documents = history_documents(file).unwrap();
        assert_eq!(documents[0].visit_count, 3);
        assert_eq!(documents[0].last_visit, 2.5);
        assert!(history_documents(br#"{"metadata": {"data_type": "history"}, "history": [{"title": "x"}]}"#).is_none());
        assert!(history_documents(br#"{"metadata": {"data_type": "bookmarks"}}"#).is_none());
    }
}
