//! What the importers took from Foundation and GRDB, with their rules: values from `JSONSerialization` read as
//! Swift casts them (`as? String`, `as? Double`), trimming and case mapping as `String` does them, file dates,
//! and databases read from a private copy.

use std::cmp::Ordering;
use std::fs;
use std::path::{Path, PathBuf};
use std::time::UNIX_EPOCH;

use rusqlite::types::ValueRef;
use rusqlite::{Connection, Row};
use serde_json::{Map, Value};

use crate::sync::text;

pub type Object = Map<String, Value>;

// MARK: - JSONSerialization values

/// `JSONSerialization.jsonObject(with:)`: a UTF-8 document, with or without a byte order mark.
pub fn parse_json(bytes: &[u8]) -> Option<Value> {
    crate::foundation_json::parse(bytes, false)
}

/// `value as? String`.
pub fn string(value: Option<&Value>) -> Option<&str> {
    value?.as_str()
}

/// `value as? [String: Any]`.
pub fn object(value: Option<&Value>) -> Option<&Object> {
    value?.as_object()
}

/// `value as? [Any]`.
pub fn array(value: Option<&Value>) -> Option<&Vec<Value>> {
    value?.as_array()
}

/// `value as? [Any] ?? []`.
pub fn list(value: Option<&Value>) -> &[Value] {
    array(value).map_or(&[], Vec::as_slice)
}

/// `value as? Double`: a number, or a Boolean as 0 or 1, as `NSNumber` bridges them.
pub fn double(value: Option<&Value>) -> Option<f64> {
    match value? {
        Value::Number(number) => number.as_f64(),
        Value::Bool(flag) => Some(if *flag { 1.0 } else { 0.0 }),
        _ => None,
    }
}

/// `value as? Int`: a number that is a whole one and fits, or a Boolean.
pub fn int(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Number(number) => number.as_i64().or_else(|| {
            let double = number.as_f64()?;
            (double.fract() == 0.0 && (-9.223_372_036_854_776e18..9.223_372_036_854_776e18).contains(&double))
                .then_some(double as i64)
        }),
        Value::Bool(flag) => Some(i64::from(*flag)),
        _ => None,
    }
}

/// `value as? Bool`: a Boolean, or the numbers 0 and 1.
pub fn boolean(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => match number.as_f64() {
            Some(0.0) => Some(false),
            Some(1.0) => Some(true),
            _ => None,
        },
        _ => None,
    }
}

// MARK: - Strings

pub use crate::sync::text::{is_whitespace, is_whitespace_or_newline, trim};

/// The text trimmed, or `None` when nothing is left.
pub fn trimmed(text: &str) -> Option<String> {
    let trimmed = trim(text);
    (!trimmed.is_empty()).then(|| trimmed.to_owned())
}

/// The text's characters, as Swift counts them: grapheme clusters.
pub fn characters(text: &str) -> Vec<&str> {
    use unicode_segmentation::UnicodeSegmentation;
    text.graphemes(true).collect()
}

/// `String.lowercased()`: each character's own mapping, with no context such as a final sigma.
pub fn lowercased(text: &str) -> String {
    if text.is_ascii() { text.to_ascii_lowercase() } else { text.chars().flat_map(char::to_lowercase).collect() }
}

/// `String.uppercased()`.
pub fn uppercased(text: &str) -> String {
    if text.is_ascii() { text.to_ascii_uppercase() } else { text.chars().flat_map(char::to_uppercase).collect() }
}

/// `String.count`: the extended grapheme clusters.
pub fn character_count(text: &str) -> usize {
    use unicode_segmentation::UnicodeSegmentation;
    text.graphemes(true).count()
}

/// Whether every scalar is ASCII, as `unicodeScalars.allSatisfy(\.isASCII)` checks.
pub fn is_ascii(text: &str) -> bool {
    text.is_ascii()
}

/// Swift's `<` on strings, for sorting names.
pub fn precedes(left: &str, right: &str) -> bool {
    text::order(left, right) == Ordering::Less
}

/// `URL(string:)?.scheme`: the scheme an address starts with, when it parses.
pub fn url_scheme(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    crate::web::components::UrlComponents::parse(text)?.scheme()
}

/// `URL(string:)?.absoluteString`: the address with what it may not hold as typed percent-encoded.
pub fn url_string(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    crate::web::components::UrlComponents::parse(text)?.string()
}

/// `URL(string:)?.host`.
pub fn url_host(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    crate::web::components::UrlComponents::parse(text)?.url_host()
}

// MARK: - Files

/// Seconds since 1970 the file or folder was last changed, as `FileManager` reports it: Foundation counts the
/// seconds and nanoseconds from 2001, so the value rounds as a `Date` does.
pub fn modification_date(path: &Path) -> Option<f64> {
    const SINCE_2001: i64 = 978_307_200;
    let modified = fs::metadata(path).ok()?.modified().ok()?;
    let (seconds, nanoseconds) = match modified.duration_since(UNIX_EPOCH) {
        Ok(duration) => (duration.as_secs() as i64, duration.subsec_nanos()),
        Err(error) => {
            let before = error.duration();
            let nanoseconds = before.subsec_nanos();
            let seconds = -(before.as_secs() as i64) - i64::from(nanoseconds > 0);
            (seconds, if nanoseconds > 0 { 1_000_000_000 - nanoseconds } else { 0 })
        }
    };
    Some(((seconds - SINCE_2001) as f64 + f64::from(nanoseconds) / 1e9) + SINCE_2001 as f64)
}

/// `FileManager.fileExists(atPath:)`, which follows links.
pub fn exists(path: &Path) -> bool {
    path.exists()
}

/// `contentsOfDirectory(atPath:)`: every name in the folder, hidden ones too; `None` when it cannot be listed.
pub fn names(directory: &Path) -> Option<Vec<String>> {
    let entries = fs::read_dir(directory).ok()?;
    Some(entries.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).collect())
}

/// The folders in a folder, hidden ones left out, in no particular order.
pub fn subdirectories(directory: &Path) -> Vec<PathBuf> {
    let Ok(entries) = fs::read_dir(directory) else { return Vec::new() };
    entries
        .filter_map(|entry| {
            let entry = entry.ok()?;
            let name = entry.file_name().into_string().ok()?;
            (!name.starts_with('.') && entry.path().is_dir()).then(|| entry.path())
        })
        .collect()
}

/// The file's contents, as `FileManager.contents(atPath:)` reads them.
pub fn contents(path: &Path) -> Option<Vec<u8>> {
    if path.is_dir() {
        return None;
    }
    fs::read(path).ok()
}

/// `URL.standardizedFileURL.path`: `.` and `..` resolved without touching the disk, no trailing slash.
pub fn standardized(path: &Path) -> String {
    let mut parts: Vec<&str> = Vec::new();
    let text = path.to_string_lossy();
    for part in text.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !text.starts_with('/') {
                    parts.push("..");
                }
            }
            part => parts.push(part),
        }
    }
    let joined = parts.join("/");
    if text.starts_with('/') { format!("/{joined}") } else { joined }
}

// MARK: - Databases

/// Opens a copy of a database with its write-ahead log, in a folder only this user can read, and removes it
/// afterwards, as the browser that owns the file may be running and holding it.
pub fn read_copy<T>(original: &Path, read: impl FnOnce(&Connection) -> rusqlite::Result<T>) -> Option<T> {
    let directory = std::env::temp_dir().join(format!("OpenArcImport-{}", crate::sync::uuid::random()));
    let result = (|| {
        create_private_directory(&directory)?;
        let copy = directory.join("database");
        fs::copy(original, &copy).ok()?;
        for suffix in ["-wal", "-shm"] {
            let mut from = original.as_os_str().to_owned();
            from.push(suffix);
            let mut to = copy.as_os_str().to_owned();
            to.push(suffix);
            let _ = fs::copy(from, to);
        }
        let connection = Connection::open(&copy).ok()?;
        let value = read(&connection).ok();
        let _ = connection.close();
        value
    })();
    let _ = fs::remove_dir_all(&directory);
    result
}

fn create_private_directory(directory: &Path) -> Option<()> {
    let mut builder = fs::DirBuilder::new();
    builder.recursive(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    builder.create(directory).ok()
}

pub fn table_exists(db: &Connection, table: &str) -> rusqlite::Result<bool> {
    db.query_row(
        "SELECT EXISTS (SELECT 1 FROM sqlite_master WHERE type = 'table' AND LOWER(name) = LOWER(?))",
        [table],
        |row| row.get(0),
    )
}

pub fn columns(db: &Connection, table: &str) -> rusqlite::Result<Vec<String>> {
    let mut statement = db.prepare(&format!("PRAGMA table_info(\"{}\")", table.replace('"', "\"\"")))?;
    let names = statement.query_map([], |row| row.get::<_, String>(1))?.collect::<rusqlite::Result<_>>()?;
    Ok(names)
}

/// A column read as GRDB reads `String?`: text, or a blob that is UTF-8.
pub fn text(row: &Row, column: &str) -> Option<String> {
    match row.get_ref(column).ok()? {
        ValueRef::Text(bytes) => String::from_utf8(bytes.to_vec()).ok(),
        ValueRef::Blob(bytes) => String::from_utf8(bytes.to_vec()).ok(),
        _ => None,
    }
}

/// A column read as GRDB reads `Int64?`: an integer, or a real that is a whole number.
pub fn integer(row: &Row, column: &str) -> Option<i64> {
    match row.get_ref(column).ok()? {
        ValueRef::Integer(value) => Some(value),
        ValueRef::Real(value) if value.fract() == 0.0 && value.abs() < 9.2e18 => Some(value as i64),
        _ => None,
    }
}

/// A column read as GRDB reads `Double?`.
pub fn real(row: &Row, column: &str) -> Option<f64> {
    match row.get_ref(column).ok()? {
        ValueRef::Integer(value) => Some(value as f64),
        ValueRef::Real(value) => Some(value),
        _ => None,
    }
}

/// A column read as GRDB reads `Bool?`: an integer other than zero is true.
pub fn flag(row: &Row, column: &str) -> Option<bool> {
    match row.get_ref(column).ok()? {
        ValueRef::Integer(value) => Some(value != 0),
        ValueRef::Real(value) => Some(value != 0.0),
        _ => None,
    }
}

/// A column read as GRDB reads `Data?`: a blob, or text as its UTF-8 bytes.
pub fn blob(row: &Row, column: &str) -> Option<Vec<u8>> {
    match row.get_ref(column).ok()? {
        ValueRef::Blob(bytes) | ValueRef::Text(bytes) => Some(bytes.to_vec()),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn values_bridge_as_nsnumber_does() {
        let value = parse_json(br#"{"a": 1, "b": 2.0, "c": 2.5, "d": true, "e": "x"}"#).unwrap();
        let get = |key: &str| value.get(key);
        assert_eq!(int(get("a")), Some(1));
        assert_eq!(int(get("b")), Some(2));
        assert_eq!(int(get("c")), None);
        assert_eq!(double(get("d")), Some(1.0));
        assert_eq!(boolean(get("a")), Some(true));
        assert_eq!(boolean(get("c")), None);
        assert_eq!(string(get("e")), Some("x"));
        assert_eq!(string(get("a")), None);
    }

    #[test]
    fn strings_trim_and_map_case_as_swift_does() {
        assert_eq!(trim("\u{A0} a b\n\u{2028}\u{200B}"), "a b");
        assert_eq!(lowercased("ΣΑΣ"), "σασ");
        assert!(is_whitespace('\t'));
        assert!(!is_whitespace('\n'));
        assert_eq!(standardized(Path::new("/a/./b/../c/")), "/a/c");
    }
}
