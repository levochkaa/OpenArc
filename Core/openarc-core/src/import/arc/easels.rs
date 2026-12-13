//! Easels exported from Arc: a folder per Easel with `easel.json` and its pictures in `images/`, alone, inside
//! a folder of several (with `index.html` and a viewer), or in a ZIP of either. `easel.json` keeps each object's
//! frame as fractions of the document's width and a `zIndex`; its content is text, rich text, a shape, a
//! picture, a web capture, a live browser or a link card. OpenArc's own export has the same folders with its stored
//! format in `easel.json`. Each Easel becomes an OpenArc Easel with new identities, its pictures read alongside.

use std::collections::HashMap;
use std::io::Read;
use std::path::{Component, Path, PathBuf};

use serde_json::{Map, Value};

use crate::bytes::Bytes;
use crate::easels::*;
use crate::import::foundation::{self as f};

/// The document is this many points wide; the export keeps frames as fractions of it.
const WIDTH: f64 = 1000.0;
/// Where a title goes when the Easel has none of its own, and the room it takes above the rest.
const TITLE_FRAME: CoreEaselRect = CoreEaselRect { x: 200.0, y: 35.0, width: 600.0, height: 72.0 };
const TITLE_ROOM: f64 = 120.0;
/// Pictures larger than this are left out.
const MAXIMUM_IMAGE_BYTES: u64 = 64 << 20;
/// Seconds from 1970 to 2001.
const SINCE_2001: f64 = 978_307_200.0;

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreImportedEaselFile {
    pub file_name: String,
    pub data: Bytes,
}

/// An exported Easel, ready for the store: its document and the pictures it names.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreImportedEasel {
    pub title: String,
    pub document: CoreEaselDocument,
    pub files: Vec<CoreImportedEaselFile>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreEaselImportError {
    #[error("no exported Easel was found there")]
    Missing,
    #[error("the export cannot be read")]
    Unreadable,
}

/// Where an export's files come from: a folder on disk or a ZIP.
trait Source {
    /// Every file's path, relative to the export's top, with `/` between parts.
    fn paths(&self) -> Vec<String>;
    fn read(&self, path: &str) -> Option<Vec<u8>>;
}

struct Folder(PathBuf);

impl Source for Folder {
    fn paths(&self) -> Vec<String> {
        let mut paths = Vec::new();
        let mut pending = vec![(self.0.clone(), String::new(), 0)];
        while let Some((folder, prefix, depth)) = pending.pop() {
            let Ok(listing) = std::fs::read_dir(&folder) else { continue };
            for entry in listing.filter_map(Result::ok) {
                let name = entry.file_name().to_string_lossy().into_owned();
                let path = if prefix.is_empty() { name.clone() } else { format!("{prefix}/{name}") };
                let Ok(kind) = entry.file_type() else { continue };
                if kind.is_dir() && depth < 4 {
                    pending.push((entry.path(), path, depth + 1));
                } else if kind.is_file() {
                    paths.push(path);
                }
            }
        }
        paths.sort();
        paths
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let root = self.0.canonicalize().ok()?;
        let file = root.join(path).canonicalize().ok()?;
        if !file.starts_with(root) || !file.is_file() || std::fs::metadata(&file).ok()?.len() > MAXIMUM_IMAGE_BYTES {
            return None;
        }
        std::fs::read(file).ok()
    }
}

struct Zip(std::sync::Mutex<zip::ZipArchive<std::fs::File>>);

impl Source for Zip {
    fn paths(&self) -> Vec<String> {
        let Ok(archive) = self.0.lock() else { return Vec::new() };
        let mut paths: Vec<String> =
            archive.file_names().filter(|name| !name.ends_with('/')).map(str::to_owned).collect();
        paths.sort();
        paths
    }

    fn read(&self, path: &str) -> Option<Vec<u8>> {
        let mut archive = self.0.lock().ok()?;
        let file = archive.by_name(path).ok()?;
        if file.size() > MAXIMUM_IMAGE_BYTES {
            return None;
        }
        let mut data = Vec::new();
        file.take(MAXIMUM_IMAGE_BYTES).read_to_end(&mut data).ok()?;
        Some(data)
    }
}

/// The Easels of an export at `path` (a folder or a ZIP), in the order of their folders. `now` is in seconds
/// since 2001; `new_id` makes identities.
pub fn read(
    path: &Path,
    now: f64,
    new_id: &mut dyn FnMut() -> String,
) -> Result<Vec<CoreImportedEasel>, CoreEaselImportError> {
    let source: Box<dyn Source> = if path.is_dir() {
        Box::new(Folder(path.to_path_buf()))
    } else {
        let file = std::fs::File::open(path).map_err(|_| CoreEaselImportError::Unreadable)?;
        let archive = zip::ZipArchive::new(file).map_err(|_| CoreEaselImportError::Unreadable)?;
        Box::new(Zip(std::sync::Mutex::new(archive)))
    };
    let paths = source.paths();
    let documents: Vec<&String> = paths
        .iter()
        .filter(|path| path.rsplit('/').next() == Some("easel.json"))
        // A ZIP made by the Finder carries resource forks under `__MACOSX`.
        .filter(|path| !path.split('/').any(|part| part == "__MACOSX"))
        .collect();
    if documents.is_empty() {
        return Err(CoreEaselImportError::Missing);
    }
    let fallback_title = path.file_stem().map(|stem| stem.to_string_lossy().into_owned()).unwrap_or_default();
    let mut easels = Vec::new();
    for document in documents {
        let folder = document.rsplit_once('/').map_or("", |(folder, _)| folder);
        let title = folder.rsplit('/').next().filter(|name| !name.is_empty()).unwrap_or(&fallback_title).to_owned();
        let Some(data) = source.read(document) else { continue };
        // OpenArc's own export keeps its stored format; the other browser's has its own.
        if let Some(stored) = easel_document_read(Bytes(data.clone())) {
            easels.push(own_easel(stored, &title, folder, source.as_ref(), new_id));
            continue;
        }
        let Some(root) = f::parse_json(&data) else { continue };
        if let Some(easel) = easel(&root, &title, folder, source.as_ref(), now, new_id) {
            easels.push(easel);
        }
    }
    if easels.is_empty() { Err(CoreEaselImportError::Unreadable) } else { Ok(easels) }
}

/// An Easel OpenArc exported: its document with new identities, its pictures read from `images/` by the names it
/// keeps, its title from its title text.
fn own_easel(
    mut document: CoreEaselDocument,
    folder_title: &str,
    folder: &str,
    source: &dyn Source,
    new_id: &mut dyn FnMut() -> String,
) -> CoreImportedEasel {
    document.id = new_id();
    let mut files = Vec::new();
    let mut title = None;
    for object in &mut document.objects {
        object.id = new_id();
        let name = match &object.content {
            CoreEaselContent::Image { image } => Some(image.file_name.clone()),
            CoreEaselContent::Capture { capture } => Some(capture.file_name.clone()),
            CoreEaselContent::Link { link } => link.file_name.clone(),
            CoreEaselContent::Text { text } => {
                if text.is_title {
                    title = f::trimmed(&text.string);
                }
                None
            }
            CoreEaselContent::Shape { .. } => None,
        };
        let Some(name) = name.filter(|name| safe_relative(name).is_some_and(|safe| !safe.contains('/'))) else {
            continue;
        };
        if files.iter().any(|file: &CoreImportedEaselFile| file.file_name == name) {
            continue;
        }
        let path = if folder.is_empty() { format!("images/{name}") } else { format!("{folder}/images/{name}") };
        if let Some(data) = source.read(&path) {
            files.push(CoreImportedEaselFile { file_name: name, data: Bytes(data) });
        }
    }
    CoreImportedEasel { title: title.unwrap_or_else(|| folder_title.to_owned()), document, files }
}

/// One `easel.json`; pictures are read relative to `folder` in `source`.
fn easel(
    root: &Value,
    folder_title: &str,
    folder: &str,
    source: &dyn Source,
    now: f64,
    new_id: &mut dyn FnMut() -> String,
) -> Option<CoreImportedEasel> {
    let root = root.as_object()?;
    let title = ["title", "name"]
        .iter()
        .find_map(|key| f::string(root.get(*key)).and_then(f::trimmed))
        .unwrap_or_else(|| folder_title.to_owned());
    let title_object = f::string(root.get("titleObjectID")).or_else(|| f::string(root.get("titleObjectId")));
    let mut files: Vec<CoreImportedEaselFile> = Vec::new();
    let mut names: HashMap<String, String> = HashMap::new();
    let mut picture = |src: Option<&str>| -> Option<String> {
        let src = src?.trim();
        if let Some(name) = names.get(src) {
            return Some(name.clone());
        }
        let relative = safe_relative(src)?;
        let full = if folder.is_empty() { relative.clone() } else { format!("{folder}/{relative}") };
        let data = source.read(&full)?;
        let name = file_name(&relative, files.len());
        files.push(CoreImportedEaselFile { file_name: name.clone(), data: Bytes(data) });
        names.insert(src.to_owned(), name.clone());
        Some(name)
    };
    let mut ordered: Vec<(f64, usize, &Map<String, Value>)> = f::list(root.get("objects"))
        .iter()
        .enumerate()
        .filter_map(|(index, object)| {
            let object = object.as_object()?;
            Some((f::double(object.get("zIndex")).unwrap_or(index as f64), index, object))
        })
        .collect();
    ordered.sort_by(|left, right| left.0.total_cmp(&right.0).then(left.1.cmp(&right.1)));
    let mut objects = Vec::new();
    let mut has_title = false;
    for (_, _, object) in ordered {
        let Some(frame) = frame(object.get("frame")) else { continue };
        let Some(content_value) = f::object(object.get("content")) else { continue };
        let Some(mut content) = content(content_value, &mut picture, now) else { continue };
        if let CoreEaselContent::Text { text } = &mut content
            && !has_title
        {
            let id = f::string(object.get("id"));
            let marked = f::boolean(content_value.get("isTitle")) == Some(true)
                || (title_object.is_some() && id == title_object);
            if marked || (title_object.is_none() && text.string.trim() == title) {
                text.is_title = true;
                has_title = true;
            }
        }
        objects.push(CoreEaselObject { id: new_id(), frame, content });
    }
    if !has_title {
        for object in &mut objects {
            object.frame.y += TITLE_ROOM;
        }
        objects.insert(
            0,
            CoreEaselObject {
                id: new_id(),
                frame: TITLE_FRAME,
                content: CoreEaselContent::Text {
                    text: CoreEaselText {
                        string: title.clone(),
                        style: CoreEaselTextStyle::H2,
                        font: CoreEaselFont::Clean,
                        is_title: true,
                        formats: Vec::new(),
                    },
                },
            },
        );
    }
    let palette = match f::string(root.get("palette")) {
        Some("vibrant") => CoreEaselPalette::Vibrant,
        _ => CoreEaselPalette::Chill,
    };
    let date = |key: &str| {
        f::double(root.get(key)).map(|seconds| if seconds > 1.5e9 { seconds - SINCE_2001 } else { seconds })
    };
    let created_at = date("createdAt").or_else(|| date("dateCreated")).unwrap_or(now);
    let modified_at = date("modifiedAt").or_else(|| date("lastModified")).unwrap_or(created_at.max(now));
    Some(CoreImportedEasel {
        title,
        document: CoreEaselDocument {
            id: new_id(),
            palette,
            uses_alignment_guides: true,
            created_at,
            modified_at,
            objects,
        },
        files,
    })
}

/// A frame of fractions of the width, in points.
fn frame(value: Option<&Value>) -> Option<CoreEaselRect> {
    let frame = f::object(value)?;
    let number = |key: &str| f::double(frame.get(key)).filter(|value| value.is_finite());
    let rect = CoreEaselRect {
        x: number("x")? * WIDTH,
        y: number("y")? * WIDTH,
        width: number("width")? * WIDTH,
        height: number("height")? * WIDTH,
    };
    (rect.width > 0.0 && rect.height > 0.0).then_some(rect)
}

fn point(value: Option<&Value>) -> Option<CoreEaselPoint> {
    let point = f::object(value)?;
    Some(CoreEaselPoint { x: f::double(point.get("x"))?, y: f::double(point.get("y"))? })
}

fn style(raw: Option<&str>) -> CoreEaselTextStyle {
    match raw {
        Some("ultra") => CoreEaselTextStyle::Ultra,
        Some("h0") => CoreEaselTextStyle::H0,
        Some("h1") => CoreEaselTextStyle::H1,
        Some("h2") => CoreEaselTextStyle::H2,
        _ => CoreEaselTextStyle::Body,
    }
}

fn font(raw: Option<&str>) -> CoreEaselFont {
    match raw {
        Some("hip") => CoreEaselFont::Hip,
        Some("fancy") => CoreEaselFont::Fancy,
        Some("mono") => CoreEaselFont::Mono,
        _ => CoreEaselFont::Clean,
    }
}

fn color(raw: Option<&str>, kind: CoreEaselShapeKind) -> CoreEaselColor {
    match raw {
        Some("black") => CoreEaselColor::Black,
        Some("yellow") => CoreEaselColor::Yellow,
        Some("pink") => CoreEaselColor::Pink,
        Some("red") => CoreEaselColor::Red,
        Some("lightGreen") => CoreEaselColor::LightGreen,
        Some("darkGreen") => CoreEaselColor::DarkGreen,
        Some("white") => CoreEaselColor::White,
        Some("gray") => CoreEaselColor::Gray,
        Some("purple") => CoreEaselColor::Purple,
        Some("lightBlue") => CoreEaselColor::LightBlue,
        Some("darkBlue") => CoreEaselColor::DarkBlue,
        // Each shape's own color when it names none.
        _ => match kind {
            CoreEaselShapeKind::Rectangle => CoreEaselColor::LightGreen,
            CoreEaselShapeKind::Circle => CoreEaselColor::Red,
            CoreEaselShapeKind::Arrow => CoreEaselColor::LightBlue,
            CoreEaselShapeKind::Freehand => CoreEaselColor::Black,
        },
    }
}

fn content(
    content: &Map<String, Value>,
    picture: &mut dyn FnMut(Option<&str>) -> Option<String>,
    now: f64,
) -> Option<CoreEaselContent> {
    let text = |key: &str| f::string(content.get(key)).and_then(f::trimmed);
    let nested_src = |key: &str| f::object(content.get(key)).and_then(|image| f::string(image.get("src")));
    Some(match f::string(content.get("type"))? {
        "text" => CoreEaselContent::Text {
            text: CoreEaselText {
                string: f::string(content.get("string"))?.to_owned(),
                style: style(f::string(content.get("paragraphStyle"))),
                font: font(f::string(content.get("fontFamily"))),
                is_title: false,
                formats: Vec::new(),
            },
        },
        "richText" => rich_text(content)?,
        "shape" => {
            let kind = match f::string(content.get("kind"))? {
                "rectangle" => CoreEaselShapeKind::Rectangle,
                "circle" => CoreEaselShapeKind::Circle,
                "arrow" => CoreEaselShapeKind::Arrow,
                "freehand" => CoreEaselShapeKind::Freehand,
                _ => return None,
            };
            let arrow = f::object(content.get("arrow"));
            let end =
                |key: &str, default: CoreEaselPoint| point(arrow.and_then(|arrow| arrow.get(key))).unwrap_or(default);
            CoreEaselContent::Shape {
                shape: CoreEaselShape {
                    kind,
                    color: color(f::string(content.get("color")), kind),
                    points: f::list(content.get("points")).iter().filter_map(|value| point(Some(value))).collect(),
                    arrow_start: end("start", CoreEaselPoint { x: 0.0, y: 0.0 }),
                    arrow_end: end("end", CoreEaselPoint { x: 1.0, y: 1.0 }),
                },
            }
        }
        "image" => CoreEaselContent::Image {
            image: CoreEaselImage { file_name: picture(f::string(content.get("src")))?, alt_text: text("altText") },
        },
        "webCard" => {
            let url = text("url").filter(|url| web_address(url))?;
            let title = text("title").unwrap_or_else(|| url.clone());
            match picture(nested_src("image")) {
                Some(file_name) => CoreEaselContent::Capture {
                    capture: CoreEaselCapture {
                        file_name,
                        url_string: url,
                        title,
                        region: CoreEaselRect { x: 0.0, y: 0.0, width: 1.0, height: 1.0 },
                        is_live: false,
                        captured_at: now,
                    },
                },
                None => link(url, title, None, None, None, false),
            }
        }
        "browser" => {
            let url = text("url").filter(|url| web_address(url))?;
            link(url.clone(), url, None, None, None, true)
        }
        "link" => {
            let url = text("source").or_else(|| text("url")).filter(|url| web_address(url))?;
            let video =
                f::object(content.get("video")).and_then(|video| f::string(video.get("url"))).map(str::to_owned);
            link(
                url.clone(),
                text("title").unwrap_or(url),
                text("description"),
                picture(nested_src("image")),
                video.filter(|video| web_address(video)),
                false,
            )
        }
        _ => return None,
    })
}

fn link(
    url_string: String,
    title: String,
    summary: Option<String>,
    file_name: Option<String>,
    video_url_string: Option<String>,
    is_live: bool,
) -> CoreEaselContent {
    CoreEaselContent::Link { link: CoreEaselLink { url_string, title, summary, file_name, video_url_string, is_live } }
}

/// Rich text as one text: its inline formats kept, its first heading as the text's style; lists stay plain
/// lines.
fn rich_text(content: &Map<String, Value>) -> Option<CoreEaselContent> {
    let string = f::string(content.get("text"))?.to_owned();
    let length = string.encode_utf16().count() as f64;
    let mut style = CoreEaselTextStyle::Body;
    let mut formats = Vec::new();
    for format in f::list(content.get("formats")).iter().filter_map(Value::as_object) {
        let Some(kind) = f::string(format.get("type")) else { continue };
        let location = f::double(format.get("location")).unwrap_or(0.0).clamp(0.0, length);
        let span = f::double(format.get("length")).unwrap_or(0.0).clamp(0.0, length - location);
        let mut run = CoreEaselTextFormat {
            location: location as u32,
            length: span as u32,
            bold: false,
            italic: false,
            underline: false,
            strikethrough: false,
            link: None,
        };
        match kind {
            "h1" | "h2" | "h3" => {
                if style == CoreEaselTextStyle::Body {
                    style = if kind == "h1" { CoreEaselTextStyle::H1 } else { CoreEaselTextStyle::H2 };
                }
                continue;
            }
            "bold" => run.bold = true,
            "italic" => run.italic = true,
            "underline" => run.underline = true,
            "strikethrough" => run.strikethrough = true,
            "link" => {
                run.link = f::string(format.get("url")).map(str::to_owned).filter(|url| web_address(url));
                if run.link.is_none() {
                    continue;
                }
            }
            _ => continue,
        }
        if run.length > 0 {
            formats.push(run);
        }
    }
    formats.sort_by_key(|format| format.location);
    Some(CoreEaselContent::Text {
        text: CoreEaselText { string, style, font: CoreEaselFont::Clean, is_title: false, formats },
    })
}

fn web_address(url: &str) -> bool {
    matches!(f::url_scheme(url).as_deref(), Some("http" | "https" | "mailto"))
}

/// A picture's path inside its Easel's folder: relative, with no way out of it.
fn safe_relative(src: &str) -> Option<String> {
    if src.is_empty() || src.contains("://") || src.starts_with("data:") {
        return None;
    }
    let decoded = crate::web::components::percent_decode(src, &[]).unwrap_or_else(|| src.to_owned());
    let path = Path::new(&decoded);
    let mut parts = Vec::new();
    for component in path.components() {
        match component {
            Component::Normal(part) => parts.push(part.to_string_lossy().into_owned()),
            Component::CurDir => {}
            _ => return None,
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// The picture's name in the new Easel's folder: its own name made safe, numbered so names stay apart.
fn file_name(relative: &str, index: usize) -> String {
    let name = relative.rsplit('/').next().unwrap_or(relative);
    let (stem, extension) = name.rsplit_once('.').unwrap_or((name, "png"));
    let safe = |text: &str, limit: usize| -> String {
        text.chars()
            .filter(|character| character.is_ascii_alphanumeric() || matches!(character, '-' | '_'))
            .take(limit)
            .collect()
    };
    let extension = safe(extension, 8);
    format!("{index}-{}.{}", safe(stem, 48), if extension.is_empty() { "png".to_owned() } else { extension })
}

#[cfg(test)]
mod tests {
    use std::io::Write;

    use serde_json::json;

    use super::*;

    fn counter() -> impl FnMut() -> String {
        let mut next = 0;
        move || {
            next += 1;
            format!("ID-{next}")
        }
    }

    fn export_json() -> Value {
        json!({
            "palette": "vibrant",
            "objects": [
                {"zIndex": 2, "frame": {"x": 0.1, "y": 0.2, "width": 0.3, "height": 0.1},
                 "content": {"type": "shape", "kind": "arrow", "arrow": {"start": {"x": 0, "y": 1}, "end": {"x": 1, "y": 0}}}},
                {"zIndex": 1, "frame": {"x": 0.2, "y": 0.035, "width": 0.6, "height": 0.072},
                 "content": {"type": "text", "string": "Trip", "paragraphStyle": "h2", "fontFamily": "hip"}},
                {"zIndex": 3, "frame": {"x": 0.5, "y": 0.5, "width": 0.2, "height": 0.2},
                 "content": {"type": "image", "src": "images/photo%201.png", "altText": "Beach"}},
                {"zIndex": 4, "frame": {"x": 0.1, "y": 0.6, "width": 0.4, "height": 0.1},
                 "content": {"type": "richText", "text": "Hello world", "formats": [
                     {"type": "bold", "location": 0, "length": 5},
                     {"type": "link", "location": 6, "length": 5, "url": "https://world.example/"},
                     {"type": "h1", "location": 0, "length": 11}]}},
                {"zIndex": 5, "frame": {"x": 0.1, "y": 0.8, "width": 0.4, "height": 0.2},
                 "content": {"type": "link", "source": "https://video.example/watch", "title": "Clip",
                             "description": "A clip", "image": {"src": "images/../../secret"},
                             "video": {"url": "https://video.example/embed"}}},
                {"zIndex": 6, "frame": {"x": 0.6, "y": 0.8, "width": 0.3, "height": 0.2},
                 "content": {"type": "webCard", "url": "https://card.example/", "title": "Card",
                             "image": {"src": "images/card.jpg"}}},
                {"zIndex": 7, "frame": {"x": 0.6, "y": 0.8, "width": 0.3, "height": 0.2},
                 "content": {"type": "browser", "url": "javascript:alert(1)"}}
            ]
        })
    }

    #[cfg(unix)]
    #[test]
    fn a_picture_link_cannot_leave_the_export() {
        let root = temporary("outside");
        let folder = root.join("Trip");
        write_easel(&folder);
        let picture = folder.join("images/photo 1.png");
        std::fs::rename(&picture, root.join("outside.png")).unwrap();
        std::os::unix::fs::symlink(root.join("outside.png"), picture).unwrap();
        let imported = read(&folder, 5.0, &mut counter()).unwrap();
        assert_eq!(imported[0].files.len(), 1);
        assert_eq!(imported[0].files[0].data.0, b"jpg-bytes");
        std::fs::remove_dir_all(root).unwrap();
    }

    fn write_easel(folder: &Path) {
        std::fs::create_dir_all(folder.join("images")).unwrap();
        std::fs::write(folder.join("easel.json"), export_json().to_string()).unwrap();
        std::fs::write(folder.join("images/photo 1.png"), b"png-bytes").unwrap();
        std::fs::write(folder.join("images/card.jpg"), b"jpg-bytes").unwrap();
    }

    fn temporary(name: &str) -> PathBuf {
        let nanos =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |since| since.as_nanos());
        let folder = std::env::temp_dir().join(format!("openarc-easel-import-{name}-{nanos}"));
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn an_exported_easel_becomes_a_document_with_its_pictures() {
        let root = temporary("folder");
        let folder = root.join("Trip");
        write_easel(&folder);
        let easels = read(&root, 5.0, &mut counter()).expect("easels");
        assert_eq!(easels.len(), 1);
        let easel = &easels[0];
        assert_eq!(easel.title, "Trip");
        assert_eq!(easel.document.palette, CoreEaselPalette::Vibrant);
        let objects = &easel.document.objects;
        assert_eq!(objects.len(), 6);
        // Back to front by zIndex; the text named like the Easel is its title.
        let CoreEaselContent::Text { text } = &objects[0].content else { panic!("title first") };
        assert!(text.is_title);
        assert_eq!((text.style, text.font), (CoreEaselTextStyle::H2, CoreEaselFont::Hip));
        assert_eq!(objects[0].frame, CoreEaselRect { x: 200.0, y: 35.0, width: 600.0, height: 72.0 });
        let CoreEaselContent::Shape { shape } = &objects[1].content else { panic!("an arrow") };
        assert_eq!(shape.color, CoreEaselColor::LightBlue);
        assert_eq!(shape.arrow_start, CoreEaselPoint { x: 0.0, y: 1.0 });
        let CoreEaselContent::Image { image } = &objects[2].content else { panic!("a picture") };
        assert_eq!(image.alt_text.as_deref(), Some("Beach"));
        let CoreEaselContent::Text { text } = &objects[3].content else { panic!("rich text") };
        assert_eq!(text.style, CoreEaselTextStyle::H1);
        assert_eq!(text.formats.len(), 2);
        assert_eq!(text.formats[1].link.as_deref(), Some("https://world.example/"));
        let CoreEaselContent::Link { link } = &objects[4].content else { panic!("a link") };
        // A picture outside the Easel's folder is not read.
        assert_eq!(link.file_name, None);
        assert_eq!(link.video_url_string.as_deref(), Some("https://video.example/embed"));
        let CoreEaselContent::Capture { capture } = &objects[5].content else { panic!("a capture") };
        assert_eq!(capture.url_string, "https://card.example/");
        let names: Vec<&str> = easel.files.iter().map(|file| file.file_name.as_str()).collect();
        assert_eq!(names, vec![image.file_name.as_str(), capture.file_name.as_str()]);
        assert_eq!(easel.files[0].data.0, b"png-bytes");
        assert!(easel_document_write(easel.document.clone()).is_some());
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn an_easel_openarc_exported_keeps_its_document_and_pictures() {
        let root = temporary("own");
        let folder = root.join("Plan");
        std::fs::create_dir_all(folder.join("images")).unwrap();
        let mut document =
            easel_new("OLD".to_owned(), "T".to_owned(), Some("Plan A".to_owned()), 1.0, "Untitled".to_owned());
        document.objects.push(CoreEaselObject {
            id: "P".to_owned(),
            frame: CoreEaselRect { x: 10.0, y: 200.0, width: 100.0, height: 100.0 },
            content: CoreEaselContent::Image {
                image: CoreEaselImage { file_name: "pic.png".to_owned(), alt_text: None },
            },
        });
        std::fs::write(folder.join("easel.json"), easel_document_write(document.clone()).unwrap().0).unwrap();
        std::fs::write(folder.join("images/pic.png"), b"png").unwrap();
        let easels = read(&root, 5.0, &mut counter()).expect("easels");
        assert_eq!(easels.len(), 1);
        assert_eq!(easels[0].title, "Plan A");
        assert_ne!(easels[0].document.id, "OLD");
        assert_eq!(easels[0].document.objects.len(), 2);
        assert_eq!(easels[0].files.len(), 1);
        assert_eq!(easels[0].files[0].file_name, "pic.png");
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_zip_of_several_easels_reads_each_and_adds_missing_titles() {
        let root = temporary("zip");
        let archive = root.join("Easels.zip");
        let mut writer = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
        let options = zip::write::SimpleFileOptions::default();
        for (name, body) in [
            ("Export/index.html", b"<html></html>".to_vec()),
            ("Export/First/easel.json", export_json().to_string().into_bytes()),
            ("Export/First/images/photo 1.png", b"png".to_vec()),
            (
                "Export/Second/easel.json",
                json!({"objects": [{"frame": {"x": 0, "y": 0, "width": 0.1, "height": 0.1},
                                    "content": {"type": "shape", "kind": "circle"}}]})
                .to_string()
                .into_bytes(),
            ),
            ("__MACOSX/Export/Second/._easel.json", b"junk".to_vec()),
        ] {
            writer.start_file(name, options).unwrap();
            writer.write_all(&body).unwrap();
        }
        writer.finish().unwrap();
        let easels = read(&archive, 5.0, &mut counter()).expect("easels");
        assert_eq!(easels.iter().map(|easel| easel.title.as_str()).collect::<Vec<_>>(), vec!["First", "Second"]);
        // "First" has no text named "First": a title is added above the rest.
        let first = &easels[0].document.objects;
        let CoreEaselContent::Text { text } = &first[0].content else { panic!("an added title") };
        assert!(text.is_title);
        assert_eq!(text.string, "First");
        assert_eq!(first[1].frame.y, 35.0 + TITLE_ROOM);
        assert_eq!(easels[1].document.objects.len(), 2);
        assert_eq!(read(&root.join("missing.zip"), 0.0, &mut counter()), Err(CoreEaselImportError::Unreadable));
        std::fs::remove_dir_all(&root).ok();
    }
}
