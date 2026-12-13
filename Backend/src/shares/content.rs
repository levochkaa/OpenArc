//! What a share may hold, checked and cleaned before it is stored. The
//! request schema has already checked types and lengths.

use base64::Engine;
use base64::engine::general_purpose::STANDARD;
use serde_json::{Map, Value, json};
use sha2::{Digest, Sha256};

/// Folders inside folders, at most this deep.
pub const MAX_FOLDER_DEPTH: usize = 8;
/// A favicon or Space icon as PNG bytes, at most this large.
pub const MAX_IMAGE_BYTES: usize = 12 * 1024;
/// The stored content, at most this large.
pub const MAX_CONTENT_BYTES: usize = 2 * 1024 * 1024;
const PNG_PREFIX: &str = "data:image/png;base64,";
const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Kind {
    Space,
    Folder,
    Split,
    Quote,
    Easel,
    Boost,
}

impl Kind {
    pub fn parse(name: &str) -> Option<Self> {
        match name {
            "space" => Some(Self::Space),
            "folder" => Some(Self::Folder),
            "split" => Some(Self::Split),
            "quote" => Some(Self::Quote),
            "easel" => Some(Self::Easel),
            "boost" => Some(Self::Boost),
            _ => None,
        }
    }

    pub fn name(self) -> &'static str {
        match self {
            Self::Space => "space",
            Self::Folder => "folder",
            Self::Split => "split",
            Self::Quote => "quote",
            Self::Easel => "easel",
            Self::Boost => "boost",
        }
    }

    /// The page's path segment: `/q/` for quotes, `/s/` for the rest.
    pub fn path(self) -> &'static str {
        match self {
            Self::Space | Self::Folder | Self::Split | Self::Easel | Self::Boost => "s",
            Self::Quote => "q",
        }
    }
}

/// A shared Easel's picture, served beside its page.
#[derive(Debug, PartialEq)]
pub struct Image {
    pub name: String,
    pub content_type: &'static str,
    pub data: Vec<u8>,
}

/// A share ready to store.
#[derive(Debug, PartialEq)]
pub struct Normalized {
    pub kind: Kind,
    pub source_id: String,
    pub title: String,
    pub excerpt: Option<String>,
    pub item_count: i32,
    pub content: Value,
    /// An Easel's pictures; empty for the other kinds.
    pub images: Vec<Image>,
}

/// Checks a parsed publish request and returns what to store, or why not.
pub fn normalize(request: &Value) -> Result<Normalized, String> {
    let kind = Kind::parse(text(request, "kind").unwrap_or_default()).ok_or("kind: Invalid option")?;
    let normalized = match kind {
        Kind::Quote => quote(request)?,
        Kind::Space | Kind::Folder => collection(kind, request)?,
        Kind::Split => split(request)?,
        Kind::Easel => easel(request)?,
        Kind::Boost => boost(request)?,
    };
    if normalized.content.to_string().len() > MAX_CONTENT_BYTES {
        return Err("body: Shared content is too large".to_string());
    }
    Ok(normalized)
}

/// Split snapshots contain links, not the sidebar's tab IDs, parent IDs or metadata.
fn split(request: &Value) -> Result<Normalized, String> {
    let source_id = text(request, "sourceID")
        .filter(|id| !id.is_empty() && id.trim() == *id && !id.chars().any(char::is_control))
        .ok_or("sourceID: Expected a Split View identifier")?;
    let title = split_title(text(request, "title")).ok_or("title: Expected a title")?;
    let orientation = text(request, "orientation").ok_or("orientation: Required")?;
    let panes = request["panes"].as_array().ok_or("panes: Required")?;
    let count = panes.len();
    let focused = request["focusedIndex"]
        .as_f64()
        .filter(|&index| index < count as f64)
        .ok_or("focusedIndex: Expected a pane in this Split View")? as usize;
    let fractions = match request.get("fractions") {
        None => vec![1.0 / count as f64; count],
        Some(values) => split_fractions(values, count).ok_or("fractions: Expected one positive size per pane")?,
    };
    let mut stored = Vec::with_capacity(count);
    for (index, pane) in panes.iter().enumerate() {
        let url = text(pane, "url")
            .and_then(split_url)
            .ok_or_else(|| format!("panes.{index}.url: Expected an HTTP or HTTPS URL without credentials"))?;
        let mut entry = json!({"url": url.as_str()});
        if pane.get("title").is_some() {
            let name =
                split_title(text(pane, "title")).ok_or_else(|| format!("panes.{index}.title: Expected a title"))?;
            entry["title"] = json!(name);
        }
        stored.push(entry);
    }
    let content = json!({
        "title": title, "orientation": orientation, "focusedIndex": focused,
        "fractions": fractions, "panes": stored
    });
    Ok(Normalized {
        kind: Kind::Split,
        source_id: source_id.to_owned(),
        title: title.to_owned(),
        excerpt: None,
        item_count: count as i32,
        content,
        images: Vec::new(),
    })
}

fn split_title(value: Option<&str>) -> Option<&str> {
    let value = value?;
    (!value.trim().is_empty() && !value.chars().any(char::is_control)).then_some(value.trim())
}

fn split_fractions(values: &Value, count: usize) -> Option<Vec<f64>> {
    let mut sizes = values.as_array()?.iter().map(Value::as_f64).collect::<Option<Vec<_>>>()?;
    if sizes.len() != count || sizes.iter().any(|n| !n.is_finite() || *n <= 0.0) {
        return None;
    }
    let total: f64 = sizes.iter().sum();
    if !total.is_finite() {
        return None;
    }
    for size in &mut sizes {
        *size /= total;
        // Even finite positive values can round to zero after division.
        if !size.is_finite() || *size <= 0.0 {
            return None;
        }
    }
    Some(sizes)
}

/// Do not let URL parsing silently discard whitespace, backslashes or empty credentials.
pub(super) fn split_url(value: &str) -> Option<url::Url> {
    if value.chars().any(|c| c.is_whitespace() || c.is_control() || c == '\\') {
        return None;
    }
    let (scheme, rest) = value.split_once("://")?;
    if !scheme.eq_ignore_ascii_case("https") && !scheme.eq_ignore_ascii_case("http") {
        return None;
    }
    let authority = rest.split(['/', '?', '#']).next()?;
    if authority.is_empty() || authority.contains('@') {
        return None;
    }
    let url = url::Url::parse(value).ok()?;
    (matches!(url.scheme(), "http" | "https")
        && url.host_str().is_some()
        && url.username().is_empty()
        && url.password().is_none()
        && url.as_str().len() <= 8192)
        .then_some(url)
}

fn collection(kind: Kind, request: &Value) -> Result<Normalized, String> {
    let title = line(text(request, "title")).ok_or("title: Required")?;
    let mut content = Map::new();
    content.insert("title".to_string(), json!(title));
    if let Some(icon) = text(request, "icon") {
        content.insert("icon".to_string(), json!(icon_name(icon).ok_or("icon: Invalid icon")?));
    }
    if let Some(image) = text(request, "iconImage") {
        content.insert("iconImage".to_string(), json!(png(image).ok_or("iconImage: Expected a small PNG")?));
    }
    let colors = request.get("colors").and_then(Value::as_array).cloned().unwrap_or_default();
    for (index, color) in colors.iter().enumerate() {
        if !color.as_str().is_some_and(is_hex_color) {
            return Err(format!("colors.{index}: Expected #RRGGBB"));
        }
    }
    content.insert(
        "colors".to_string(),
        Value::Array(colors.iter().filter_map(Value::as_str).map(|color| json!(color.to_uppercase())).collect()),
    );

    let items = request.get("items").and_then(Value::as_array).cloned().unwrap_or_default();
    let mut depths: Vec<Option<usize>> = Vec::with_capacity(items.len());
    let mut stored = Vec::with_capacity(items.len());
    let mut tab_count = 0;
    for (index, item) in items.iter().enumerate() {
        let path = |field: &str| format!("items.{index}.{field}");
        let parent = item.get("parent").and_then(Value::as_f64).map(|parent| parent as usize);
        let depth = match parent {
            None => 0,
            Some(parent) if parent < index => match depths[parent] {
                Some(depth) if depth < MAX_FOLDER_DEPTH => depth + 1,
                Some(_) => return Err(format!("{}: Folders are nested too deep", path("parent"))),
                None => return Err(format!("{}: Expected an earlier folder", path("parent"))),
            },
            Some(_) => return Err(format!("{}: Expected an earlier folder", path("parent"))),
        };
        let mut entry = Map::new();
        let is_folder = text(item, "type") == Some("folder");
        entry.insert("type".to_string(), json!(if is_folder { "folder" } else { "tab" }));
        if let Some(title) = line(text(item, "title")) {
            entry.insert("title".to_string(), json!(title));
        }
        if let Some(parent) = parent {
            entry.insert("parent".to_string(), json!(parent));
        }
        if is_folder {
            if text(item, "url").is_some() || text(item, "favicon").is_some() {
                return Err(format!("{}: A folder has no address", path("url")));
            }
            if let Some(icon) = text(item, "icon") {
                entry.insert(
                    "icon".to_string(),
                    json!(icon_name(icon).ok_or(format!("{}: Invalid icon", path("icon")))?),
                );
            }
            depths.push(Some(depth));
        } else {
            let url = text(item, "url").ok_or(format!("{}: Required", path("url")))?;
            entry.insert(
                "url".to_string(),
                json!(web_url(url).ok_or(format!("{}: Expected a web address", path("url")))?),
            );
            if let Some(favicon) = text(item, "favicon") {
                entry.insert(
                    "favicon".to_string(),
                    json!(png(favicon).ok_or(format!("{}: Expected a small PNG", path("favicon")))?),
                );
            }
            if text(item, "icon").is_some() {
                return Err(format!("{}: A tab has no folder icon", path("icon")));
            }
            depths.push(None);
            tab_count += 1;
        }
        stored.push(Value::Object(entry));
    }
    if tab_count == 0 {
        return Err("items: Share at least one tab".to_string());
    }
    content.insert("items".to_string(), Value::Array(stored));
    Ok(Normalized {
        kind,
        source_id: text(request, "sourceID").unwrap_or_default().to_string(),
        title,
        excerpt: None,
        item_count: tab_count,
        content: Value::Object(content),
        images: Vec::new(),
    })
}

fn quote(request: &Value) -> Result<Normalized, String> {
    let quote = paragraphs(text(request, "text").unwrap_or_default()).ok_or("text: Required")?;
    let url = web_url(text(request, "url").unwrap_or_default()).ok_or("url: Expected a web address")?;
    let mut content = Map::new();
    content.insert("text".to_string(), json!(quote));
    let title = line(text(request, "title"));
    if let Some(title) = &title {
        content.insert("title".to_string(), json!(title));
    }
    content.insert("url".to_string(), json!(url));
    if let Some(favicon) = text(request, "favicon") {
        content.insert("favicon".to_string(), json!(png(favicon).ok_or("favicon: Expected a small PNG")?));
    }
    // The same quote from the same page keeps its link.
    let digest = hex::encode(Sha256::digest(format!("{url}\n{quote}").as_bytes()));
    Ok(Normalized {
        kind: Kind::Quote,
        source_id: digest[..32].to_string(),
        title: title.unwrap_or_else(|| host(&url).unwrap_or_else(|| url.clone())),
        excerpt: Some(excerpt(&quote, 140)),
        item_count: 0,
        content: Value::Object(content),
        images: Vec::new(),
    })
}

/// A shared Easel's pictures, each at most this large, and all together.
pub use openarc_sync_protocol::easel::{
    SHARE_IMAGE_LIMIT as MAX_EASEL_IMAGE_BYTES, SHARE_IMAGES_LIMIT as MAX_EASEL_IMAGES_BYTES,
};

/// A picture's name as the page links it: letters, digits, dots, dashes and underscores.
pub fn is_image_name(name: &str) -> bool {
    !name.is_empty()
        && name.len() <= 100
        && !name.starts_with('.')
        && name.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_'))
}

/// A data URL of a PNG, JPEG, GIF or WebP picture whose bytes say so: its type and bytes.
fn picture(value: &str) -> Option<(&'static str, Vec<u8>)> {
    let (header, encoded) = value.strip_prefix("data:")?.split_once(";base64,")?;
    let bytes = STANDARD.decode(encoded).ok()?;
    let content_type = match header {
        "image/png" if bytes.starts_with(PNG_SIGNATURE) => "image/png",
        "image/jpeg" if bytes.starts_with(&[0xFF, 0xD8, 0xFF]) => "image/jpeg",
        "image/gif" if bytes.starts_with(b"GIF87a") || bytes.starts_with(b"GIF89a") => "image/gif",
        "image/webp" if bytes.len() > 12 && &bytes[..4] == b"RIFF" && &bytes[8..12] == b"WEBP" => "image/webp",
        _ => return None,
    };
    Some((content_type, bytes))
}

/// An address an Easel's text may link to: a web address or mail.
fn text_link(value: &str) -> Option<String> {
    if let Some(url) = web_url(value) {
        return Some(url);
    }
    let url = url::Url::parse(value.trim()).ok()?;
    (url.scheme() == "mailto").then(|| url.to_string())
}

fn numbers(value: Option<&Value>) -> Vec<f64> {
    value.and_then(Value::as_array).map(|items| items.iter().filter_map(Value::as_f64).collect()).unwrap_or_default()
}

/// A shared Easel: its objects as the request lists them, links checked, pictures the request does not carry left
/// out, and the pictures themselves checked against their types and sizes.
fn easel(request: &Value) -> Result<Normalized, String> {
    let title = line(text(request, "title")).ok_or("title: Required")?;
    let mut images = Vec::new();
    let mut total = 0;
    for (index, image) in request.get("images").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let name = text(image, "name").unwrap_or_default();
        if !is_image_name(name) {
            return Err(format!("images.{index}.name: Expected a plain file name"));
        }
        if images.iter().any(|kept: &Image| kept.name == name) {
            return Err(format!("images.{index}.name: Named twice"));
        }
        let (content_type, data) = picture(text(image, "data").unwrap_or_default())
            .ok_or(format!("images.{index}.data: Expected a PNG, JPEG, GIF or WebP data URL"))?;
        if data.len() > MAX_EASEL_IMAGE_BYTES {
            return Err(format!("images.{index}.data: The picture is too large"));
        }
        total += data.len();
        if total > MAX_EASEL_IMAGES_BYTES {
            return Err("images: The pictures are too large together".to_string());
        }
        images.push(Image { name: name.to_string(), content_type, data });
    }
    let has_image =
        |name: Option<&str>| name.filter(|name| images.iter().any(|image| image.name == *name)).map(str::to_owned);
    let mut objects = Vec::new();
    for (index, object) in request.get("objects").and_then(Value::as_array).into_iter().flatten().enumerate() {
        let frame = numbers(object.get("frame"));
        if frame.len() != 4 || frame[2] < 0.0 || frame[3] < 0.0 {
            return Err(format!("objects.{index}.frame: Expected [x, y, width, height]"));
        }
        let mut entry = Map::new();
        let kind = text(object, "type").unwrap_or_default();
        entry.insert("type".to_string(), json!(kind));
        entry.insert("frame".to_string(), json!(frame));
        match kind {
            "text" => {
                for key in ["string", "style", "font"] {
                    entry.insert(key.to_string(), json!(text(object, key).unwrap_or_default()));
                }
                let formats: Vec<Value> = object
                    .get("formats")
                    .and_then(Value::as_array)
                    .into_iter()
                    .flatten()
                    .map(|format| {
                        let mut format = format.clone();
                        if let Some(link) = format.get("link").and_then(Value::as_str).map(text_link) {
                            format["link"] = link.map_or(Value::Null, Value::String);
                        }
                        format
                    })
                    .collect();
                entry.insert("formats".to_string(), Value::Array(formats));
            }
            "shape" => {
                for key in ["kind", "color", "points", "arrowStart", "arrowEnd"] {
                    entry.insert(key.to_string(), object.get(key).cloned().unwrap_or(Value::Null));
                }
            }
            _ => {
                if let Some(name) = has_image(text(object, "image")) {
                    entry.insert("image".to_string(), json!(name));
                }
                if kind == "image" {
                    if let Some(alt) = line(text(object, "alt")) {
                        entry.insert("alt".to_string(), json!(alt));
                    }
                } else {
                    let url = web_url(text(object, "url").unwrap_or_default())
                        .ok_or(format!("objects.{index}.url: Expected a web address"))?;
                    entry.insert("url".to_string(), json!(url));
                    entry.insert("title".to_string(), json!(line(text(object, "title")).unwrap_or_default()));
                    if let Some(summary) = line(text(object, "summary")) {
                        entry.insert("summary".to_string(), json!(summary));
                    }
                }
            }
        }
        objects.push(Value::Object(entry));
    }
    // Only pictures on the board belong to the public link.
    images.retain(|image| objects.iter().any(|object| text(object, "image") == Some(image.name.as_str())));
    let count = i32::try_from(objects.len()).unwrap_or(i32::MAX);
    Ok(Normalized {
        kind: Kind::Easel,
        source_id: text(request, "sourceID").unwrap_or_default().to_string(),
        title: title.clone(),
        excerpt: None,
        item_count: count,
        content: json!({"title": title, "palette": text(request, "palette").unwrap_or("vibrant"), "objects": objects}),
        images,
    })
}

/// A shared Boost: the site it is for and what it changes there, without whether it is on.
fn boost(request: &Value) -> Result<Normalized, String> {
    let mut boost = request.get("boost").and_then(Value::as_object).cloned().ok_or("boost: Required")?;
    boost.remove("isEnabled");
    let host = text(request.get("boost").unwrap_or(&Value::Null), "host")
        .map(|host| host.trim().trim_end_matches('.').to_lowercase())
        .filter(|host| {
            !host.is_empty() && host.bytes().all(|byte| byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-'))
        })
        .ok_or("boost.host: Expected a site's host")?;
    boost.insert("host".to_string(), json!(host));
    match boost.get("title").and_then(Value::as_str).and_then(|title| line(Some(title))) {
        Some(title) => boost.insert("title".to_string(), json!(title)),
        None => boost.remove("title"),
    };
    let title = boost.get("title").and_then(Value::as_str).map_or_else(|| host.clone(), str::to_owned);
    Ok(Normalized {
        kind: Kind::Boost,
        source_id: text(request, "sourceID").unwrap_or_default().to_string(),
        title,
        excerpt: Some(host),
        item_count: 1,
        content: Value::Object(boost),
        images: Vec::new(),
    })
}

fn text<'a>(value: &'a Value, key: &str) -> Option<&'a str> {
    value.get(key).and_then(Value::as_str)
}

/// One line: whitespace runs and control characters become single spaces.
fn line(value: Option<&str>) -> Option<String> {
    let text = value?.split(|c: char| c.is_whitespace() || c.is_control()).filter(|word| !word.is_empty());
    let joined = text.collect::<Vec<_>>().join(" ");
    (!joined.is_empty()).then_some(joined)
}

/// Paragraphs kept, each on one line, with one blank line at most between them.
fn paragraphs(value: &str) -> Option<String> {
    let lines: Vec<String> = value.lines().map(|text| line(Some(text)).unwrap_or_default()).collect();
    let mut kept: Vec<String> = Vec::new();
    for text in lines {
        if text.is_empty() && kept.last().is_none_or(String::is_empty) {
            continue;
        }
        kept.push(text);
    }
    while kept.last().is_some_and(String::is_empty) {
        kept.pop();
    }
    (!kept.is_empty()).then(|| kept.join("\n"))
}

pub fn excerpt(text: &str, limit: usize) -> String {
    let single = line(Some(text)).unwrap_or_default();
    if single.chars().count() <= limit {
        return single;
    }
    let cut: String = single.chars().take(limit).collect();
    let cut = cut.rsplit_once(' ').map_or(cut.as_str(), |(head, _)| head).trim_end();
    format!("{cut}…")
}

/// An http or https address, as the URL parser writes it.
pub fn web_url(value: &str) -> Option<String> {
    let url = url::Url::parse(value.trim()).ok()?;
    (matches!(url.scheme(), "http" | "https") && url.host_str().is_some()).then(|| url.to_string())
}

pub fn host(value: &str) -> Option<String> {
    let url = url::Url::parse(value).ok()?;
    let host = url.host_str()?;
    Some(host.strip_prefix("www.").unwrap_or(host).to_string())
}

/// An emoji, or a symbol name such as `book.closed.fill`.
fn icon_name(value: &str) -> Option<String> {
    let value = value.trim();
    let symbol = value
        .split('.')
        .all(|part| !part.is_empty() && part.bytes().all(|byte| byte.is_ascii_lowercase() || byte.is_ascii_digit()));
    let emoji = !value.is_ascii() && value.chars().count() <= 16 && !value.chars().any(char::is_whitespace);
    (symbol || emoji).then(|| value.to_string())
}

fn is_hex_color(value: &str) -> bool {
    value.len() == 7 && value.starts_with('#') && value[1..].bytes().all(|byte| byte.is_ascii_hexdigit())
}

/// A data URL of a PNG no larger than [`MAX_IMAGE_BYTES`].
fn png(value: &str) -> Option<String> {
    let encoded = value.strip_prefix(PNG_PREFIX)?;
    let bytes = STANDARD.decode(encoded).ok()?;
    (bytes.len() <= MAX_IMAGE_BYTES && bytes.starts_with(PNG_SIGNATURE)).then(|| value.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::requests::SHARE_PUBLISH_REQUEST;

    fn split_request() -> Value {
        json!({"kind":"split", "sourceID":"private-group", "title":"Pair", "orientation":"horizontal",
            "focusedIndex":1, "panes":[{"title":"One","url":"https://one.example"},{"url":"http://two.example/"}]})
    }

    #[test]
    fn split_snapshot_keeps_only_the_ordered_panes_and_layout() {
        let mut request = split_request();
        let first = parse(request.clone()).unwrap();
        assert_eq!(first.kind, Kind::Split);
        assert_eq!(first.source_id, "private-group");
        assert_eq!(first.item_count, 2);
        assert_eq!(
            first.content,
            json!({"title":"Pair","orientation":"horizontal","focusedIndex":1,
            "fractions":[0.5,0.5], "panes":[{"title":"One","url":"https://one.example/"},{"url":"http://two.example/"}]})
        );
        request["orientation"] = json!("vertical");
        request["panes"]
            .as_array_mut()
            .unwrap()
            .extend([json!({"url":"https://one.example"}), json!({"url":"https://two.example"})]);
        request["fractions"] = json!([1, 2, 3, 4]);
        request["focusedIndex"] = json!(3);
        let four = parse(request).unwrap();
        assert_eq!(four.content["fractions"], json!([0.1, 0.2, 0.3, 0.4]));
        assert_eq!(four.item_count, 4);
        assert_eq!(four.content["focusedIndex"], 3);
    }

    #[test]
    fn split_requires_its_own_group_and_all_layout_fields_except_fractions() {
        for key in ["sourceID", "title", "orientation", "focusedIndex", "panes"] {
            let mut body = split_request();
            body.as_object_mut().unwrap().remove(key);
            assert!(parse(body).is_err(), "{key}");
        }
        let mut three = split_request();
        three["panes"].as_array_mut().unwrap().push(json!({"url": "https://third.example/"}));
        three["focusedIndex"] = json!(2);
        let content = parse(three).unwrap().content;
        assert_eq!(content["fractions"], json!(vec![1.0 / 3.0; 3]));
    }

    #[test]
    fn split_rejects_extra_data_bad_pane_counts_and_unsafe_links() {
        let pane = json!({"url":"https://one.example"});
        for (key, value) in [
            ("sourceID", json!(" ")),
            ("sourceID", json!("a\u{0}b")),
            ("title", json!("\t")),
            ("title", json!("a".repeat(301))),
            ("orientation", json!("both")),
            ("focusedIndex", json!(2)),
            ("focusedIndex", json!(-1)),
            ("focusedIndex", json!(0.5)),
            ("panes", json!([pane])),
            ("panes", json!([pane, pane, pane, pane, pane])),
            ("items", json!([pane])),
            ("boost", json!({"javaScript":"void 0"})),
        ] {
            let mut body = split_request();
            body[key] = value;
            assert!(parse(body).is_err(), "{key}");
        }
        for (key, value) in [
            ("title", " "),
            ("title", "Line\nBreak"),
            ("tabID", "local"),
            ("parent", "other"),
            ("command", "Open"),
            ("favicon", "data:"),
        ] {
            let mut body = split_request();
            body["panes"][0][key] = json!(value);
            assert!(parse(body).is_err(), "{key}");
        }
        for url in [
            "file:///home",
            "openarc://share/abcdefghij",
            "javascript:void(0)",
            "data:text/plain,hello",
            "https://example.com/a b",
            "https://a\nb/",
            "https:///example.com",
            "https://@example.com",
            "https://user@example.com",
            "https://name:pass@example.com/",
            "https://example.com\\x",
            "//example.com",
            "https:example.com",
            "https:example.com/path://other",
            "https://",
            &format!("https://example.com/{}", "x".repeat(8192)),
        ] {
            let mut body = split_request();
            body["panes"][0]["url"] = json!(url);
            assert!(parse(body).is_err());
        }
    }

    #[test]
    fn split_rejects_lost_or_invalid_sizes_instead_of_dropping_a_pane() {
        for sizes in [
            json!([1]),
            json!([1, 2, 3]),
            json!([0, 1]),
            json!([-1, 2]),
            json!([null, 1]),
            json!(["2", 1]),
            json!([1e308, 1e308]),
            json!([1e-300, 1e308]),
            json!(null),
        ] {
            let mut body = split_request();
            body["fractions"] = sizes.clone();
            assert!(parse(body).is_err(), "{sizes}");
        }
    }

    fn png_url() -> String {
        format!("{PNG_PREFIX}{}", STANDARD.encode(b"\x89PNG\r\n\x1a\nrest"))
    }

    fn parse(value: Value) -> Result<Normalized, String> {
        let parsed = SHARE_PUBLISH_REQUEST.parse(&value).map_err(|issues| crate::schema::format_issues(&issues))?;
        normalize(&parsed)
    }

    fn space(items: Value) -> Value {
        json!({"kind": "space", "sourceID": "S1", "title": "  Reading\nlist ", "icon": "📚",
               "colors": ["#3139fb"], "items": items})
    }

    #[test]
    fn a_space_keeps_its_tree_and_counts_its_tabs() {
        let share = parse(space(json!([
            {"type": "folder", "title": "News", "icon": "newspaper"},
            {"type": "tab", "title": "Paper", "url": "https://example.com/a b", "parent": 0, "favicon": png_url()},
            {"type": "folder", "title": "Deep", "parent": 0},
            {"type": "tab", "url": "http://example.org", "parent": 2},
            {"type": "tab", "title": "Top", "url": "https://top.example"},
        ])))
        .unwrap();
        assert_eq!(share.kind, Kind::Space);
        assert_eq!(share.title, "Reading list");
        assert_eq!(share.item_count, 3);
        assert_eq!(share.source_id, "S1");
        assert_eq!(share.content["colors"], json!(["#3139FB"]));
        assert_eq!(share.content["items"][1]["url"], "https://example.com/a%20b");
        assert_eq!(share.content["items"][1]["parent"], 0);
        assert_eq!(share.content["items"][3]["url"], "http://example.org/");
        assert!(share.content["items"][3].get("title").is_none());
    }

    #[test]
    fn collections_reject_what_a_page_cannot_show() {
        let error = |items: Value| parse(space(items)).unwrap_err();
        assert!(error(json!([{"type": "tab", "url": "javascript:alert(1)"}])).contains("items.0.url"));
        assert!(error(json!([{"type": "tab", "url": "file:///etc/passwd"}])).contains("web address"));
        assert!(error(json!([{"type": "folder", "title": "Empty"}])).contains("at least one tab"));
        assert!(error(json!([{"type": "tab", "url": "https://a.example", "parent": 0}])).contains("earlier folder"));
        assert!(
            error(json!([{"type": "tab", "url": "https://a.example"}, {"type": "tab", "url": "https://b.example", "parent": 0}]))
                .contains("earlier folder")
        );
        assert!(
            error(json!([{"type": "tab", "url": "https://a.example", "favicon": "data:image/svg+xml,<svg/>"}]))
                .contains("PNG")
        );
        let big = format!("{PNG_PREFIX}{}", STANDARD.encode([PNG_SIGNATURE, &[0; MAX_IMAGE_BYTES - 7]].concat()));
        assert!(error(json!([{"type": "tab", "url": "https://a.example", "favicon": big}])).contains("PNG"));
        let mut deep = vec![json!({"type": "folder", "title": "0"})];
        for depth in 1..=MAX_FOLDER_DEPTH + 1 {
            deep.push(json!({"type": "folder", "title": depth.to_string(), "parent": depth - 1}));
        }
        deep.push(json!({"type": "tab", "url": "https://a.example"}));
        assert!(error(Value::Array(deep)).contains("too deep"));
        let mut bad_color = space(json!([{"type": "tab", "url": "https://a.example"}]));
        bad_color["colors"] = json!(["red1234"]);
        assert!(parse(bad_color).unwrap_err().contains("colors.0"));
        let mut bad_icon = space(json!([{"type": "tab", "url": "https://a.example"}]));
        bad_icon["icon"] = json!("<script>");
        assert!(parse(bad_icon).unwrap_err().contains("icon"));
    }

    #[test]
    fn a_quote_keeps_paragraphs_and_the_same_quote_keeps_its_source() {
        let request = json!({"kind": "quote", "text": "  First   line\r\n\r\n\r\nSecond\tline \n", "title": "A page",
                             "url": "https://www.example.com/post#:~:text=First%20line,Second%20line"});
        let share = parse(request.clone()).unwrap();
        assert_eq!(share.content["text"], "First line\n\nSecond line");
        assert_eq!(share.title, "A page");
        assert_eq!(share.excerpt.as_deref(), Some("First line Second line"));
        assert_eq!(share.source_id, parse(request).unwrap().source_id);
        let untitled = parse(json!({"kind": "quote", "text": "Words", "url": "https://www.example.com/"})).unwrap();
        assert_eq!(untitled.title, "example.com");
        assert!(parse(json!({"kind": "quote", "text": " \n ", "url": "https://example.com/"})).is_err());
        assert!(parse(json!({"kind": "quote", "text": "Words", "url": "data:text/html,hi"})).is_err());
    }

    fn data_url(kind: &str, bytes: &[u8]) -> String {
        format!("data:{kind};base64,{}", STANDARD.encode(bytes))
    }

    #[test]
    fn an_easel_keeps_its_objects_checks_links_and_carries_only_its_pictures() {
        let share = parse(json!({
            "kind": "easel", "sourceID": "E1", "title": " Trip\nplans ", "palette": "chill",
            "objects": [
                {"type": "text", "frame": [200, 35, 600, 72], "string": "Hi", "style": "h2", "font": "hip",
                 "formats": [{"location": 0, "length": 2, "link": "javascript:alert(1)"},
                             {"location": 0, "length": 1, "bold": true, "link": "https://example.com"}]},
                {"type": "image", "frame": [0, 200, 300, 200], "image": "p.png", "alt": " A  barn "},
                {"type": "image", "frame": [0, 500, 300, 200], "image": "gone.png"},
                {"type": "link", "frame": [400, 200, 300, 300], "url": "https://example.com/post", "title": "Post"},
                {"type": "shape", "frame": [10, 120, 100, 50], "kind": "arrow", "color": "red"},
            ],
            "images": [{"name": "p.png", "data": data_url("image/png", b"\x89PNG\r\n\x1a\nrest")}],
        }))
        .unwrap();
        assert_eq!(share.kind, Kind::Easel);
        assert_eq!(share.title, "Trip plans");
        assert_eq!(share.item_count, 5);
        let objects = &share.content["objects"];
        assert_eq!(objects[0]["formats"][0]["link"], Value::Null);
        assert_eq!(objects[0]["formats"][1]["link"], "https://example.com/");
        assert_eq!(objects[1]["image"], "p.png");
        assert_eq!(objects[1]["alt"], "A barn");
        assert!(objects[2].get("image").is_none());
        assert_eq!(objects[4]["arrowEnd"], json!([1.0, 1.0]));
        assert_eq!(share.images.len(), 1);
        assert_eq!(share.images[0].content_type, "image/png");
    }

    #[test]
    fn an_easel_refuses_pictures_that_are_not_what_they_say() {
        let easel = |images: Value| {
            parse(json!({"kind": "easel", "sourceID": "E1", "title": "T", "palette": "vibrant", "objects": [],
                         "images": images}))
        };
        assert!(
            easel(json!([{"name": "a.png", "data": data_url("image/png", b"GIF89a")}]))
                .unwrap_err()
                .contains("images.0.data")
        );
        assert!(
            easel(json!([{"name": "../a.png", "data": data_url("image/gif", b"GIF89a")}]))
                .unwrap_err()
                .contains("images.0.name")
        );
        assert!(easel(json!([{"name": "a.svg", "data": data_url("image/svg+xml", b"<svg/>")}])).is_err());
        let big = [b"\xFF\xD8\xFF".as_slice(), &vec![0; MAX_EASEL_IMAGE_BYTES]].concat();
        assert!(easel(json!([{"name": "a.jpg", "data": data_url("image/jpeg", &big)}])).is_err());
        let link = parse(json!({"kind": "easel", "sourceID": "E1", "title": "T", "palette": "vibrant",
                                "objects": [{"type": "link", "frame": [0, 0, 1, 1], "url": "file:///etc/passwd"}]}));
        assert!(link.unwrap_err().contains("objects.0.url"));
    }

    #[test]
    fn a_boost_keeps_its_site_and_changes_without_whether_it_is_on() {
        let share = parse(json!({
            "kind": "boost", "sourceID": "B1",
            "boost": {"host": "Example.COM.", "isEnabled": false, "css": "a {}", "javaScript": "", "zappedSelectors": ["#ad"],
                      "title": "  ", "style": {"fontFamily": "Georgia"}},
        }))
        .unwrap();
        assert_eq!(share.kind, Kind::Boost);
        assert_eq!(share.title, "example.com");
        assert_eq!(share.content["host"], "example.com");
        assert!(share.content.get("isEnabled").is_none());
        assert!(share.content.get("title").is_none());
        assert_eq!(share.content["style"]["fontFamily"], "Georgia");
        let bad = parse(json!({"kind": "boost", "sourceID": "B1",
                               "boost": {"host": "a b", "isEnabled": true, "css": "", "javaScript": "", "zappedSelectors": []}}));
        assert!(bad.unwrap_err().contains("boost.host"));
    }

    #[test]
    fn excerpts_end_on_a_word() {
        assert_eq!(excerpt("one two three", 20), "one two three");
        assert_eq!(excerpt("one two three", 9), "one two…");
    }
}
