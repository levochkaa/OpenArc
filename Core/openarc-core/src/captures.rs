//! Captures saved to the Library: PNG files in one folder and `Captures.json`, an index of where each came
//! from, written as `JSONEncoder` wrote it (pretty, sorted keys, ISO 8601 dates, slashes escaped).

use crate::bytes::Bytes;
use std::fs;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value};

use crate::import::foundation as f;

const INDEX: &str = "Captures.json";

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreCaptureKind {
    Area,
    Image,
    FullPage,
}

impl CoreCaptureKind {
    fn raw(self) -> &'static str {
        match self {
            Self::Area => "area",
            Self::Image => "image",
            Self::FullPage => "fullPage",
        }
    }

    fn from_raw(raw: &str) -> Option<Self> {
        match raw {
            "area" => Some(Self::Area),
            "image" => Some(Self::Image),
            "fullPage" => Some(Self::FullPage),
            _ => None,
        }
    }
}

/// A picture saved from a capture, with the page it came from.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreCapture {
    /// An upper-case UUID; the file is `<id>.png`.
    pub id: String,
    /// Seconds since 1970.
    pub created_at: f64,
    pub kind: CoreCaptureKind,
    pub page_url: Option<String>,
    pub title: Option<String>,
}

fn file_name(capture: &CoreCapture) -> String {
    format!("{}.png", capture.id)
}

/// The index as `JSONDecoder` reads `[BrowserCapture]`: one bad entry refuses the whole file.
fn decode(bytes: &[u8]) -> Option<Vec<CoreCapture>> {
    let value: Value = serde_json::from_slice(bytes).ok()?;
    value
        .as_array()?
        .iter()
        .map(|entry| {
            let entry = entry.as_object()?;
            let id = entry.get("id")?.as_str()?;
            if !crate::sync::uuid::is_valid(id) {
                return None;
            }
            let optional = |key: &str| match entry.get(key) {
                None | Some(Value::Null) => Some(None),
                Some(Value::String(text)) => Some(Some(text.clone())),
                Some(_) => None,
            };
            Some(CoreCapture {
                id: f::uppercased(id),
                created_at: crate::sync::dates::parse(entry.get("createdAt")?.as_str()?)?,
                kind: CoreCaptureKind::from_raw(entry.get("kind")?.as_str()?)?,
                page_url: optional("pageURL")?,
                title: optional("title")?,
            })
        })
        .collect()
}

fn encode(captures: &[CoreCapture]) -> String {
    let list = captures
        .iter()
        .map(|capture| {
            let mut entry = Map::new();
            entry.insert("createdAt".to_owned(), Value::from(crate::sync::dates::format(capture.created_at)));
            entry.insert("id".to_owned(), Value::from(capture.id.clone()));
            entry.insert("kind".to_owned(), Value::from(capture.kind.raw()));
            if let Some(page) = &capture.page_url {
                entry.insert("pageURL".to_owned(), Value::from(page.clone()));
            }
            if let Some(title) = &capture.title {
                entry.insert("title".to_owned(), Value::from(title.clone()));
            }
            Value::Object(entry)
        })
        .collect();
    crate::bookmarks::pretty::write_escaping_slashes(&Value::Array(list))
}

fn write_atomically(path: &Path, bytes: &[u8]) -> bool {
    let temporary = path.with_file_name(format!(".{}.saving", crate::sync::uuid::random()));
    if fs::write(&temporary, bytes).is_err() {
        return false;
    }
    if fs::rename(&temporary, path).is_err() {
        let _ = fs::remove_file(&temporary);
        return false;
    }
    true
}

/// A Library folder of captures.
#[derive(uniffi::Object)]
pub struct CoreCaptureStore {
    directory: PathBuf,
    lock: Mutex<()>,
}

impl CoreCaptureStore {
    fn file(&self, capture: &CoreCapture) -> PathBuf {
        self.directory.join(file_name(capture))
    }

    /// Entries whose file is gone are left out.
    fn load(&self) -> Vec<CoreCapture> {
        let Some(captures) = f::contents(&self.directory.join(INDEX)).as_deref().and_then(decode) else {
            return Vec::new();
        };
        captures.into_iter().filter(|capture| f::exists(&self.file(capture))).collect()
    }

    fn write_index(&self, captures: &[CoreCapture]) -> bool {
        fs::create_dir_all(&self.directory).is_ok()
            && write_atomically(&self.directory.join(INDEX), encode(captures).as_bytes())
    }

    fn guard(&self) -> std::sync::MutexGuard<'_, ()> {
        self.lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner)
    }
}

#[uniffi::export]
impl CoreCaptureStore {
    #[uniffi::constructor]
    pub fn new(directory: String) -> Arc<Self> {
        Arc::new(Self { directory: PathBuf::from(directory), lock: Mutex::new(()) })
    }

    /// The captures, newest first.
    pub fn captures(&self) -> Vec<CoreCapture> {
        let _guard = self.guard();
        let mut captures = self.load();
        captures
            .sort_by(|left, right| right.created_at.partial_cmp(&left.created_at).unwrap_or(std::cmp::Ordering::Equal));
        captures
    }

    /// The capture a file of the folder belongs to.
    pub fn capture_for_file(&self, path: String) -> Option<CoreCapture> {
        let path = Path::new(&path);
        let folder = path.parent().map(f::standardized)?;
        if folder != f::standardized(&self.directory) {
            return None;
        }
        let name = path.file_name()?.to_string_lossy().into_owned();
        let _guard = self.guard();
        self.load().into_iter().find(|capture| file_name(capture) == name)
    }

    /// Saves a capture's picture and records it; `now` is in seconds since 1970.
    pub fn save(
        &self,
        png: Bytes,
        kind: CoreCaptureKind,
        page_url: Option<String>,
        title: Option<String>,
        now: f64,
    ) -> Option<CoreCapture> {
        let capture = CoreCapture { id: crate::sync::uuid::random(), created_at: now, kind, page_url, title };
        let _guard = self.guard();
        let saved = fs::create_dir_all(&self.directory).is_ok() && write_atomically(&self.file(&capture), &png) && {
            let mut index = self.load();
            index.push(capture.clone());
            self.write_index(&index)
        };
        if !saved {
            let _ = fs::remove_file(self.file(&capture));
            return None;
        }
        Some(capture)
    }

    /// Replaces the picture of a saved capture, after an edit.
    pub fn replace_png(&self, png: Bytes, capture: CoreCapture) -> bool {
        let _guard = self.guard();
        write_atomically(&self.file(&capture), &png)
    }

    pub fn delete(&self, capture: CoreCapture) {
        let _guard = self.guard();
        let _ = fs::remove_file(self.file(&capture));
        let index: Vec<CoreCapture> = self.load().into_iter().filter(|entry| entry.id != capture.id).collect();
        let _ = self.write_index(&index);
    }
}

/// Capture Full Page's `Page.captureScreenshot` parameters from the page's `Page.getLayoutMetrics` answer: the
/// whole content, in device-independent pixels (CSS pixels times the page's zoom), captured beyond the viewport.
/// `None` when the answer has no content size or it is empty.
#[uniffi::export(name = "core_capture_full_page_screenshot_params")]
pub fn full_page_screenshot_params(layout_metrics: String) -> Option<String> {
    let metrics: Value = serde_json::from_str(&layout_metrics).ok()?;
    let content = metrics.get("cssContentSize").or_else(|| metrics.get("contentSize"))?;
    let zoom = metrics
        .get("cssVisualViewport")
        .and_then(|viewport| viewport.get("zoom"))
        .and_then(Value::as_f64)
        .filter(|zoom| *zoom > 0.)
        .unwrap_or(1.);
    let width = content.get("width")?.as_f64()? * zoom;
    let height = content.get("height")?.as_f64()? * zoom;
    if width <= 0. || height <= 0. {
        return None;
    }
    Some(
        serde_json::json!({
            "format": "png",
            "fromSurface": true,
            "captureBeyondViewport": true,
            "clip": { "x": 0, "y": 0, "width": width, "height": height, "scale": 1 },
        })
        .to_string(),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_full_page_capture_clips_the_content_at_the_page_zoom() {
        let params = full_page_screenshot_params(
            r#"{"cssContentSize":{"x":0,"y":0,"width":800,"height":3000},"cssVisualViewport":{"zoom":1.25}}"#.into(),
        )
        .unwrap();
        let params: Value = serde_json::from_str(&params).unwrap();
        assert_eq!(params["clip"]["width"], 1000.0);
        assert_eq!(params["clip"]["height"], 3750.0);
        assert_eq!(params["captureBeyondViewport"], true);
        assert_eq!(params["format"], "png");
        let plain =
            full_page_screenshot_params(r#"{"contentSize":{"width":10,"height":20}}"#.into()).unwrap();
        assert_eq!(serde_json::from_str::<Value>(&plain).unwrap()["clip"]["height"], 20.0);
        assert!(full_page_screenshot_params(r#"{"cssContentSize":{"width":0,"height":20}}"#.into()).is_none());
        assert!(full_page_screenshot_params("not json".into()).is_none());
    }

    #[test]
    fn the_index_reads_and_writes_as_jsonencoder_did() {
        let written = "[\n  {\n    \"createdAt\" : \"2026-11-18T11:06:40Z\",\n    \"id\" : \"6F1C0000-0000-0000-0000-000000000002\",\n    \"kind\" : \"area\",\n    \"pageURL\" : \"https:\\/\\/a.example\\/x?q=1\"\n  }\n]";
        let captures = decode(written.as_bytes()).unwrap();
        assert_eq!(captures[0].created_at, 1_795_000_000.0);
        assert_eq!(encode(&captures), written);
        assert_eq!(encode(&[]), "[\n\n]");
        assert!(decode(br#"[{"id": "x", "createdAt": "2026-11-18T11:06:40Z", "kind": "area"}]"#).is_none());
    }
}

#[cfg(test)]
mod fixture_tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn numbers_as_doubles(value: &Value) -> Value {
        match value {
            Value::Number(number) => json!(number.as_f64()),
            Value::Array(items) => Value::Array(items.iter().map(numbers_as_doubles).collect()),
            Value::Object(object) => {
                Value::Object(object.iter().map(|(key, value)| (key.clone(), numbers_as_doubles(value))).collect())
            }
            other => other.clone(),
        }
    }

    /// The index as Swift's `JSONEncoder` wrote 200 random lists and `JSONDecoder` read 8 files
    /// (`tests/fixtures/capture-index.json.gz`).
    #[test]
    fn the_index_matches_what_swift_wrote_and_read() {
        let path = crate::manifest_dir().join("tests/fixtures/capture-index.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        for entry in fixture["encoded"].as_array().unwrap() {
            let bytes = entry["bytes"].as_str().unwrap();
            let captures = decode(bytes.as_bytes()).expect("a list Swift wrote reads back");
            assert_eq!(encode(&captures), bytes);
        }
        for (input, answer) in fixture["inputs"].as_array().unwrap().iter().zip(fixture["decoded"].as_array().unwrap())
        {
            let found = decode(input.as_str().unwrap().as_bytes()).map(|captures| {
                captures
                    .iter()
                    .map(|capture| {
                        json!({"id": capture.id, "createdAt": capture.created_at, "kind": capture.kind.raw(),
                               "pageURL": capture.page_url, "title": capture.title})
                    })
                    .collect::<Vec<_>>()
            });
            assert_eq!(numbers_as_doubles(&json!(found)), numbers_as_doubles(answer), "{input}");
        }
    }
}
