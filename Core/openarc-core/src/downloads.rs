//! Downloads: the Mac's kept history of finished downloads and the list a window shows, and the files and
//! manifest of a phone's or tablet's downloads. The platform runs the transfers, moves the files, and writes
//! what the core encodes.

use std::collections::HashSet;

use icu_properties::CodePointMapData;
use icu_properties::props::GeneralCategory;
use serde_json::Value;
use unicode_segmentation::UnicodeSegmentation;

use crate::bytes::Bytes;
use crate::sync::json::{self, Json, Keyed, Object};
use crate::sync::text::is_whitespace_or_newline;
use crate::web::components::UrlComponents;

/// Seconds from 1970 to 2001.
const SINCE_1970: f64 = crate::sync::mobile_tabs::REFERENCE_DATE_SINCE_1970;
/// The most finished downloads the history keeps.
const MAXIMUM_HISTORY_ITEMS: usize = 300;
/// The longest file name a phone keeps, in UTF-8 bytes.
const MAXIMUM_MOBILE_FILENAME_BYTES: usize = 200;

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreDownloadState {
    InProgress,
    Completed,
    Canceled,
    Interrupted,
}

impl CoreDownloadState {
    fn is_finished(self) -> bool {
        self != Self::InProgress
    }

    fn raw(self) -> &'static str {
        match self {
            Self::InProgress => "inProgress",
            Self::Completed => "completed",
            Self::Canceled => "canceled",
            Self::Interrupted => "interrupted",
        }
    }

    fn of(raw: &str) -> Option<Self> {
        Some(match raw {
            "inProgress" => Self::InProgress,
            "completed" => Self::Completed,
            "canceled" => Self::Canceled,
            "interrupted" => Self::Interrupted,
            _ => return None,
        })
    }
}

/// A download in a window's list. Dates are seconds since 2001, as `Date` keeps them; the history file holds
/// seconds since 1970.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreDownloadItem {
    pub id: String,
    pub file_name: String,
    pub url_string: String,
    pub full_path: Option<String>,
    pub received_bytes: i64,
    pub total_bytes: i64,
    pub current_speed_bytes_per_second: i64,
    pub state: CoreDownloadState,
    pub started_at: f64,
    pub updated_at: f64,
    pub finished_at: Option<f64>,
}

/// What the engine reports about a download.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreDownloadUpdate {
    pub id: String,
    pub file_name: String,
    pub url_string: String,
    pub full_path: Option<String>,
    pub received_bytes: i64,
    pub total_bytes: i64,
    pub current_speed_bytes_per_second: i64,
    pub state: CoreDownloadState,
}

// MARK: - History file

fn item(value: &Value) -> json::Decoded<CoreDownloadItem> {
    let keys = Keyed::of(value)?;
    Ok(CoreDownloadItem {
        id: keys.decode("id", json::string)?,
        file_name: keys.decode("fileName", json::string)?,
        url_string: keys.decode("urlString", json::string)?,
        full_path: keys.decode_if_present("fullPath", json::string)?,
        received_bytes: keys.decode("receivedBytes", json::integer)?,
        total_bytes: keys.decode("totalBytes", json::integer)?,
        current_speed_bytes_per_second: keys.decode("currentSpeedBytesPerSecond", json::integer)?,
        state: keys.decode("state", |value| {
            value.as_str().and_then(CoreDownloadState::of).map_or_else(|| json::error("unknown state"), Ok)
        })?,
        started_at: keys.decode("startedAt", json::double)? - SINCE_1970,
        updated_at: keys.decode("updatedAt", json::double)? - SINCE_1970,
        finished_at: keys.decode_if_present("finishedAt", json::double)?.map(|date| date - SINCE_1970),
    })
}

fn item_json(item: &CoreDownloadItem) -> Json {
    Object::new()
        .put("id", Json::string(&item.id))
        .put("fileName", Json::string(&item.file_name))
        .put("urlString", Json::string(&item.url_string))
        .put_some("fullPath", item.full_path.as_deref().map(Json::string))
        .put("receivedBytes", Json::Int(item.received_bytes))
        .put("totalBytes", Json::Int(item.total_bytes))
        .put("currentSpeedBytesPerSecond", Json::Int(item.current_speed_bytes_per_second))
        .put("state", Json::string(item.state.raw()))
        .put("startedAt", Json::Double(item.started_at + SINCE_1970))
        .put("updatedAt", Json::Double(item.updated_at + SINCE_1970))
        .put_some("finishedAt", item.finished_at.map(|date| Json::Double(date + SINCE_1970)))
        .build()
}

fn read_history(data: &[u8]) -> Vec<CoreDownloadItem> {
    json::parse(data)
        .and_then(|value| json::array(&value, item))
        .unwrap_or_default()
        .into_iter()
        .filter(|item| item.state.is_finished())
        .collect()
}

/// The finished downloads a history file keeps; an unreadable file keeps none. The engine numbers downloads
/// anew at each launch, so each kept one gets an identity of its own.
#[uniffi::export(name = "core_download_history_read")]
pub fn history_read(data: Bytes) -> Vec<CoreDownloadItem> {
    read_history(&data)
        .into_iter()
        .map(|item| CoreDownloadItem { id: format!("kept-{}", crate::sync::uuid::random()), ..item })
        .collect()
}

/// The history file, as `JSONEncoder` writes it with dates in seconds since 1970; `None` when a date is not
/// finite, which `JSONEncoder` refuses.
#[uniffi::export(name = "core_download_history_write")]
pub fn history_write(items: Vec<CoreDownloadItem>) -> Option<Bytes> {
    Json::Array(items.iter().map(item_json).collect()).write(json::Format::DEFAULT).ok().map(Bytes)
}

/// Swift's `sort`, which keeps equal elements in order, by start, the latest first.
fn latest_first(items: &mut [CoreDownloadItem]) {
    items.sort_by(|left, right| {
        if left.started_at > right.started_at {
            std::cmp::Ordering::Less
        } else if right.started_at > left.started_at {
            std::cmp::Ordering::Greater
        } else {
            std::cmp::Ordering::Equal
        }
    });
}

/// The history after a finished download: it goes first, without its speed, and replaces an earlier record of
/// it; the latest started come first, up to 300. `None` while it runs.
#[uniffi::export(name = "core_download_history_record")]
pub fn history_record(mut items: Vec<CoreDownloadItem>, item: CoreDownloadItem) -> Option<Vec<CoreDownloadItem>> {
    if !item.state.is_finished() {
        return None;
    }
    let item = CoreDownloadItem { current_speed_bytes_per_second: 0, ..item };
    items.retain(|other| other.id != item.id);
    items.insert(0, item);
    latest_first(&mut items);
    items.truncate(MAXIMUM_HISTORY_ITEMS);
    Some(items)
}

// MARK: - A window's list

/// `(path as NSString).lastPathComponent`.
fn path_last_component(path: &str) -> String {
    crate::extensions::manifest::last_path_component(path)
}

/// Windows also separates a saved file's path with backslashes. Keep URL paths and Unix file names literal.
fn saved_file_name(path: &str) -> String {
    if cfg!(windows) && path.contains('\\') {
        path_last_component(&path.replace('\\', "/"))
    } else {
        path_last_component(path)
    }
}

/// `URL(string:)?.lastPathComponent`.
fn url_last_component(text: &str) -> Option<String> {
    if text.is_empty() {
        return None;
    }
    let path = UrlComponents::parse(text)?.path();
    Some(if path.is_empty() { String::new() } else { path_last_component(&path) })
}

/// The name a download shows: the page's suggestion, trimmed, else the address's last part, else
/// `default_name`.
fn file_name(suggested: &str, url_string: &str, default_name: &str) -> String {
    let trimmed = crate::sync::text::trim(suggested);
    if !trimmed.is_empty() {
        return trimmed.to_owned();
    }
    url_last_component(url_string).filter(|name| !name.is_empty()).unwrap_or_else(|| default_name.to_owned())
}

/// A download after the engine reports on it at `now` (seconds since 2001); `existing` is the list's entry
/// for it, if any, and a new one goes first in the list. The file on disk has the name that counts; negative
/// counts read as zero.
#[uniffi::export(name = "core_download_applied")]
pub fn download_applied(
    existing: Option<CoreDownloadItem>,
    update: CoreDownloadUpdate,
    now: f64,
    default_file_name: String,
) -> CoreDownloadItem {
    let saved = update.full_path.as_deref().map(saved_file_name).unwrap_or_default();
    let file_name =
        if saved.is_empty() { file_name(&update.file_name, &update.url_string, &default_file_name) } else { saved };
    let finished = update.state.is_finished();
    let Some(mut item) = existing else {
        return CoreDownloadItem {
            id: update.id,
            file_name,
            url_string: update.url_string,
            full_path: update.full_path,
            received_bytes: update.received_bytes.max(0),
            total_bytes: update.total_bytes.max(0),
            current_speed_bytes_per_second: update.current_speed_bytes_per_second.max(0),
            state: update.state,
            started_at: now,
            updated_at: now,
            finished_at: finished.then_some(now),
        };
    };
    item.file_name = file_name;
    item.url_string = update.url_string;
    if update.full_path.is_some() {
        item.full_path = update.full_path;
    }
    item.received_bytes = update.received_bytes.max(0);
    item.total_bytes = update.total_bytes.max(0);
    item.current_speed_bytes_per_second = update.current_speed_bytes_per_second.max(0);
    item.state = update.state;
    item.updated_at = now;
    if finished && item.finished_at.is_none() {
        item.finished_at = Some(now);
    } else if !finished {
        item.finished_at = None;
    }
    item
}

/// The list with what other windows of the profile finished, and without finished downloads a clear made in
/// one of them dropped; the latest started first.
#[uniffi::export(name = "core_downloads_merge_history")]
pub fn downloads_merge_history(items: Vec<CoreDownloadItem>, history: Vec<CoreDownloadItem>) -> Vec<CoreDownloadItem> {
    let recorded: HashSet<&str> = history.iter().map(|item| item.id.as_str()).collect();
    let mut merged: Vec<CoreDownloadItem> =
        items.into_iter().filter(|item| !item.state.is_finished() || recorded.contains(item.id.as_str())).collect();
    let known: HashSet<String> = merged.iter().map(|item| item.id.clone()).collect();
    merged.extend(history.into_iter().filter(|item| !known.contains(&item.id)));
    latest_first(&mut merged);
    merged
}

/// How far a download is, from 0 to 1; `None` when its size is unknown.
#[uniffi::export(name = "core_download_progress")]
pub fn download_progress(received_bytes: i64, total_bytes: i64) -> Option<f64> {
    (total_bytes > 0).then(|| (received_bytes as f64 / total_bytes as f64).clamp(0.0, 1.0))
}

// MARK: - A phone's downloads

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreMobileDownloadStatus {
    Downloading,
    Saving,
    Completed,
    Cancelled,
    Failed,
}

impl CoreMobileDownloadStatus {
    fn raw(self) -> &'static str {
        match self {
            Self::Downloading => "downloading",
            Self::Saving => "saving",
            Self::Completed => "completed",
            Self::Cancelled => "cancelled",
            Self::Failed => "failed",
        }
    }

    fn of(raw: &str) -> Option<Self> {
        Some(match raw {
            "downloading" => Self::Downloading,
            "saving" => Self::Saving,
            "completed" => Self::Completed,
            "cancelled" => Self::Cancelled,
            "failed" => Self::Failed,
            _ => return None,
        })
    }
}

/// A download a phone keeps. `id` is a UUID in upper case; `source_url` is an absolute address: the file's, or its
/// page's for a file the page made itself (`is_generated`), which has no address to keep.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreMobileDownload {
    pub id: String,
    pub filename: String,
    pub source_url: Option<String>,
    pub status: CoreMobileDownloadStatus,
    pub received_bytes: i64,
    pub total_bytes: Option<i64>,
    pub error: Option<String>,
    pub is_generated: bool,
}

fn is_control(character: char) -> bool {
    matches!(
        CodePointMapData::<GeneralCategory>::new().get(character),
        GeneralCategory::Control | GeneralCategory::Format
    )
}

/// The name a phone saves a download under: the suggestion's last path part without control and format
/// characters or colons, trimmed of whitespace and dots, cut to 200 UTF-8 bytes between characters, and
/// `Download` when nothing is left.
#[uniffi::export(name = "core_mobile_download_safe_filename")]
pub fn mobile_download_safe_filename(suggested: String) -> String {
    let unified = suggested.replace('\\', "/");
    let last = unified.rsplit('/').next().unwrap_or_default();
    let allowed: String = last.chars().filter(|character| !is_control(*character) && *character != ':').collect();
    let trimmed = allowed.trim_matches(|character| is_whitespace_or_newline(character) || character == '.');
    let mut result = String::new();
    for character in trimmed.graphemes(true) {
        if result.len() + character.len() > MAXIMUM_MOBILE_FILENAME_BYTES {
            break;
        }
        result.push_str(character);
    }
    if result.is_empty() { "Download".to_owned() } else { result }
}

/// Where the ending of a file's name begins, its dot included.
fn ending(name: &str) -> Option<&str> {
    let dot = name.rfind('.').filter(|dot| *dot > 0)?;
    let ending = &name[dot + 1..];
    (!ending.is_empty() && !ending.contains(char::is_whitespace)).then(|| &name[dot..])
}

/// The name a phone gives a download the person renames: what they typed as a safe name. The ending decides what opens
/// the file, so one they left out comes back. None when nothing was typed or the name stays the same.
#[uniffi::export(name = "core_mobile_download_renamed")]
pub fn mobile_download_renamed(filename: String, typed: String) -> Option<String> {
    let text = typed.trim_matches(|character| is_whitespace_or_newline(character) || character == '.');
    if text.is_empty() {
        return None;
    }
    // A slash is part of what they typed, not a folder.
    let mut name = mobile_download_safe_filename(text.replace(['/', '\\'], "-"));
    if let (None, Some(ending)) = (ending(&name), ending(&filename)) {
        let mut end = name.len().min(MAXIMUM_MOBILE_FILENAME_BYTES.saturating_sub(ending.len()));
        while !name.is_char_boundary(end) {
            end -= 1;
        }
        name = mobile_download_safe_filename(format!("{}{ending}", &name[..end]));
    }
    (name != filename).then_some(name)
}

/// What a phone's list of downloads can be narrowed to, in the order its buttons stand.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreMobileDownloadKind {
    App,
    Image,
    Video,
    Audio,
    Pdf,
    Document,
    Other,
}

/// By the name's ending, as what opens the file is.
#[uniffi::export(name = "core_mobile_download_kind")]
pub fn mobile_download_kind(filename: String) -> CoreMobileDownloadKind {
    let ending = ending(&filename).unwrap_or_default().trim_start_matches('.').to_ascii_lowercase();
    match ending.as_str() {
        "apk" | "apks" | "apkm" | "xapk" | "aab" | "ipa" | "dmg" | "pkg" | "exe" | "msi" | "msix" | "appx" | "deb"
        | "rpm" | "appimage" | "flatpak" | "snap" => CoreMobileDownloadKind::App,
        "jpg" | "jpeg" | "jfif" | "png" | "gif" | "webp" | "avif" | "heic" | "heif" | "jxl" | "bmp" | "tif"
        | "tiff" | "svg" | "ico" | "psd" | "dng" | "raw" => CoreMobileDownloadKind::Image,
        "mp4" | "m4v" | "mov" | "webm" | "mkv" | "avi" | "3gp" | "3g2" | "mpg" | "mpeg" | "ogv" | "wmv" | "flv"
        | "ts" | "m2ts" => CoreMobileDownloadKind::Video,
        "mp3" | "m4a" | "m4b" | "aac" | "flac" | "wav" | "ogg" | "oga" | "opus" | "wma" | "aif" | "aiff" | "amr"
        | "mid" | "midi" => CoreMobileDownloadKind::Audio,
        "pdf" => CoreMobileDownloadKind::Pdf,
        "doc" | "docx" | "docm" | "dot" | "dotx" | "xls" | "xlsx" | "xlsm" | "ppt" | "pptx" | "ppsx" | "odt"
        | "ods" | "odp" | "pages" | "numbers" | "key" | "rtf" | "txt" | "text" | "log" | "md" | "csv" | "tsv"
        | "json" | "xml" | "yaml" | "yml" | "html" | "htm" | "xhtml" | "mhtml" | "epub" | "mobi" | "azw3" | "fb2"
        | "djvu" | "tex" | "ics" | "vcf" => CoreMobileDownloadKind::Document,
        _ => CoreMobileDownloadKind::Other,
    }
}

/// `UUID(uuidString:)?.uuidString`.
fn uuid(text: &str) -> Option<String> {
    crate::sync::uuid::is_valid(text).then(|| text.to_ascii_uppercase())
}

fn mobile_download(value: &Value) -> json::Decoded<CoreMobileDownload> {
    let keys = Keyed::of(value)?;
    Ok(CoreMobileDownload {
        id: keys.decode("id", |value| {
            json::string(value).and_then(|text| uuid(&text).map_or_else(|| json::error("bad UUID"), Ok))
        })?,
        filename: keys.decode("filename", json::string)?,
        source_url: keys.decode_if_present("sourceURL", |value| {
            json::string(value).and_then(|text| {
                crate::import::foundation::url_string(&text).map_or_else(|| json::error("bad URL"), Ok)
            })
        })?,
        status: keys.decode("status", |value| {
            value.as_str().and_then(CoreMobileDownloadStatus::of).map_or_else(|| json::error("unknown status"), Ok)
        })?,
        received_bytes: keys.decode("receivedBytes", json::integer)?,
        total_bytes: keys.decode_if_present("totalBytes", json::integer)?,
        error: keys.decode_if_present("error", json::string)?,
        is_generated: keys.decode_if_present("isGenerated", json::boolean)?.unwrap_or_default(),
    })
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreMobileDownloadManifestError {
    #[error("invalid download manifest")]
    Invalid,
}

/// The downloads a phone's manifest keeps: version 1, distinct identities, and only completed downloads whose
/// name is safe, whose size is whole and which carry no error.
#[uniffi::export(name = "core_mobile_download_manifest_read")]
pub fn mobile_download_manifest_read(data: Bytes) -> Result<Vec<CoreMobileDownload>, CoreMobileDownloadManifestError> {
    let invalid = |_| CoreMobileDownloadManifestError::Invalid;
    let value = json::parse(&data).map_err(invalid)?;
    let keys = Keyed::of(&value).map_err(invalid)?;
    let version = keys.decode("version", json::integer).map_err(invalid)?;
    let entries = keys.decode("entries", |value| json::array(value, mobile_download)).map_err(invalid)?;
    let ids: HashSet<&str> = entries.iter().map(|entry| entry.id.as_str()).collect();
    let valid = version == 1
        && ids.len() == entries.len()
        && entries.iter().all(|entry| {
            entry.status == CoreMobileDownloadStatus::Completed
                && entry.filename == mobile_download_safe_filename(entry.filename.clone())
                && entry.received_bytes >= 0
                && entry.total_bytes == Some(entry.received_bytes)
                && entry.error.is_none()
        });
    if valid { Ok(entries) } else { Err(CoreMobileDownloadManifestError::Invalid) }
}

fn mobile_download_json(entry: &CoreMobileDownload) -> Json {
    Object::new()
        .put("id", Json::string(&entry.id))
        .put("filename", Json::string(&entry.filename))
        .put_some("sourceURL", entry.source_url.as_deref().map(Json::string))
        .put("status", Json::string(entry.status.raw()))
        .put("receivedBytes", Json::Int(entry.received_bytes))
        .put_some("totalBytes", entry.total_bytes.map(Json::Int))
        .put_some("error", entry.error.as_deref().map(Json::string))
        .put_some("isGenerated", entry.is_generated.then_some(Json::Bool(true)))
        .build()
}

/// The manifest, as `JSONEncoder` writes it.
#[uniffi::export(name = "core_mobile_download_manifest_write")]
pub fn mobile_download_manifest_write(entries: Vec<CoreMobileDownload>) -> Bytes {
    let manifest = Object::new()
        .put("version", Json::Int(1))
        .put("entries", Json::Array(entries.iter().map(mobile_download_json).collect()))
        .build();
    Bytes(manifest.write(json::Format::DEFAULT).expect("a manifest has no floating-point numbers"))
}

/// The address a phone keeps as a download's source: the page's, else the request's, when it is a web page
/// with a host or `about:blank`. A generated transfer's blob or data address is never kept.
#[uniffi::export(name = "core_mobile_download_source_url")]
pub fn mobile_download_source_url(source_url: Option<String>, request_url: Option<String>) -> Option<String> {
    [source_url, request_url].into_iter().flatten().find_map(|text| {
        let components = UrlComponents::parse(&text)?;
        let absolute = components.string()?;
        match components.scheme()?.to_ascii_lowercase().as_str() {
            "http" | "https" => components.url_host().is_some_and(|host| !host.is_empty()).then_some(absolute),
            "about" => (absolute.to_lowercase().split('#').next() == Some("about:blank")).then_some(absolute),
            _ => None,
        }
    })
}

pub mod viewer;

#[cfg(test)]
mod fixture_tests;

#[cfg(test)]
mod rename_tests {
    use super::*;

    fn renamed(filename: &str, typed: &str) -> Option<String> {
        mobile_download_renamed(filename.to_owned(), typed.to_owned())
    }

    #[test]
    fn a_new_name_keeps_the_ending_the_person_left_out() {
        for (filename, typed, want) in [
            ("report.pdf", "Invoice.pdf", Some("Invoice.pdf")),
            ("report.pdf", " Invoice ", Some("Invoice.pdf")),
            ("report.pdf", "Invoice.", Some("Invoice.pdf")),
            ("report.pdf", "No. 5 of May", Some("No. 5 of May.pdf")),
            ("page.htm", "page.html", Some("page.html")),
            ("README", "notes", Some("notes")),
            ("README", "notes.txt", Some("notes.txt")),
            ("report.pdf", "1/2", Some("1-2.pdf")),
            ("report.pdf", "a:b\u{202e}", Some("ab.pdf")),
            ("report.pdf", "report", None),
            ("report.pdf", "report.pdf", None),
            ("report.pdf", " . ", None),
            ("report.pdf", "", None),
        ] {
            assert_eq!(renamed(filename, typed).as_deref(), want, "{filename} to {typed:?}");
        }
    }

    #[test]
    fn a_name_s_ending_says_its_kind() {
        for (filename, kind) in [
            ("OpenArc.apk", CoreMobileDownloadKind::App),
            ("IMG_2041.JPG", CoreMobileDownloadKind::Image),
            ("talk.mp4", CoreMobileDownloadKind::Video),
            ("song.mp3", CoreMobileDownloadKind::Audio),
            ("report.final.pdf", CoreMobileDownloadKind::Pdf),
            ("sheet.xlsx", CoreMobileDownloadKind::Document),
            ("holiday.zip", CoreMobileDownloadKind::Other),
            ("pdf", CoreMobileDownloadKind::Other),
            (".pdf", CoreMobileDownloadKind::Other),
        ] {
            assert_eq!(mobile_download_kind(filename.to_owned()), kind, "{filename}");
        }
    }

    #[test]
    fn a_long_name_is_cut_before_its_ending() {
        let name = renamed("report.pdf", &"é".repeat(150)).unwrap();
        assert_eq!(name.len(), MAXIMUM_MOBILE_FILENAME_BYTES);
        assert!(name.ends_with("é.pdf"));
        assert_eq!(mobile_download_safe_filename(name.clone()), name);
    }
}
