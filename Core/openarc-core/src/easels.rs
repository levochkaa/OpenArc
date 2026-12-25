//! Easels: canvases of text, shapes, pictures and page captures that live in the sidebar as pinned tabs at
//! `openarc://easel/<id>`. The core keeps the document, its stored format (`Easels/<id>/easel.json`, as Swift's
//! synthesized `Codable` and `JSONEncoder` wrote it with ISO 8601 dates), and the store's file rules. The
//! platform draws the canvas, with its palette and type, and keeps the files.

use serde_json::Value;

use crate::bytes::Bytes;
use crate::sync::json::{self, Json, Keyed, Object};
use crate::sync::mobile_tabs::{date, date_string};
use crate::sync::text::trim;

pub mod export;
pub mod geometry;
pub mod share;
pub mod text;
pub use geometry::*;
pub use text::*;

const SCHEME: &str = "openarc";
const HOST: &str = "easel";
/// The document is this many points wide and scales with the view.
const WIDTH: f64 = 1000.0;

// MARK: - Model

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreEaselColor {
    Black,
    Yellow,
    Pink,
    Red,
    LightGreen,
    DarkGreen,
    White,
    Gray,
    Purple,
    LightBlue,
    DarkBlue,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreEaselPalette {
    Vibrant,
    Chill,
}

/// Paragraph styles from the largest to body text.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreEaselTextStyle {
    Ultra,
    H0,
    H1,
    H2,
    Body,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreEaselFont {
    Clean,
    Hip,
    Fancy,
    Mono,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreEaselShapeKind {
    Rectangle,
    Circle,
    Arrow,
    Freehand,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Copy, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselRect {
    pub x: f64,
    pub y: f64,
    pub width: f64,
    pub height: f64,
}

/// Formatting over part of a text, in UTF-16 code units.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselTextFormat {
    pub location: u32,
    pub length: u32,
    pub bold: bool,
    pub italic: bool,
    pub underline: bool,
    pub strikethrough: bool,
    pub link: Option<String>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselText {
    pub string: String,
    pub style: CoreEaselTextStyle,
    pub font: CoreEaselFont,
    /// The text that names the Easel.
    pub is_title: bool,
    /// Bold, italic, underlined, struck-through and linked parts, in order.
    pub formats: Vec<CoreEaselTextFormat>,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselShape {
    pub kind: CoreEaselShapeKind,
    pub color: CoreEaselColor,
    /// A drawing's points, each from 0 to 1 within the frame.
    pub points: Vec<CoreEaselPoint>,
    /// An arrow's tail and tip, each from 0 to 1 within the frame.
    pub arrow_start: CoreEaselPoint,
    pub arrow_end: CoreEaselPoint,
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselImage {
    /// The picture's file in the Easel's folder.
    pub file_name: String,
    pub alt_text: Option<String>,
}

/// Part of a page: its picture, where it came from, and whether it refreshes from the open page.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselCapture {
    pub file_name: String,
    pub url_string: String,
    pub title: String,
    /// The outlined part of the page's visible area, each value from 0 to 1.
    pub region: CoreEaselRect,
    pub is_live: bool,
    /// Seconds since 2001.
    pub captured_at: f64,
}

/// A pasted address shown as a card: the page's title, summary and picture.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselLink {
    pub url_string: String,
    pub title: String,
    pub summary: Option<String>,
    /// The page's picture in the Easel's folder, once fetched.
    pub file_name: Option<String>,
    /// The page's video to embed (`og:video`), when it has one.
    pub video_url_string: Option<String>,
    /// Shown as the live page, or its video, instead of the card.
    pub is_live: bool,
}

#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreEaselContent {
    Text { text: CoreEaselText },
    Shape { shape: CoreEaselShape },
    Image { image: CoreEaselImage },
    Capture { capture: CoreEaselCapture },
    Link { link: CoreEaselLink },
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselObject {
    pub id: String,
    /// In Easel points.
    pub frame: CoreEaselRect,
    pub content: CoreEaselContent,
}

/// An Easel; dates are seconds since 2001, and objects run back to front.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselDocument {
    pub id: String,
    pub palette: CoreEaselPalette,
    pub uses_alignment_guides: bool,
    pub created_at: f64,
    pub modified_at: f64,
    pub objects: Vec<CoreEaselObject>,
}

macro_rules! raw_names {
    ($type:ty, $($case:ident => $name:literal),+ $(,)?) => {
        impl $type {
            pub(crate) fn raw(self) -> &'static str {
                match self { $(Self::$case => $name),+ }
            }

            fn of(raw: &str) -> Option<Self> {
                match raw { $($name => Some(Self::$case),)+ _ => None }
            }
        }
    };
}

raw_names!(CoreEaselColor, Black => "black", Yellow => "yellow", Pink => "pink", Red => "red", LightGreen => "lightGreen",
    DarkGreen => "darkGreen", White => "white", Gray => "gray", Purple => "purple", LightBlue => "lightBlue",
    DarkBlue => "darkBlue");
raw_names!(CoreEaselPalette, Vibrant => "vibrant", Chill => "chill");
raw_names!(CoreEaselTextStyle, Ultra => "ultra", H0 => "h0", H1 => "h1", H2 => "h2", Body => "body");
raw_names!(CoreEaselFont, Clean => "clean", Hip => "hip", Fancy => "fancy", Mono => "mono");
raw_names!(CoreEaselShapeKind, Rectangle => "rectangle", Circle => "circle", Arrow => "arrow", Freehand => "freehand");

// MARK: - Addresses

/// The Easel's address.
#[uniffi::export(name = "core_easel_url")]
pub fn easel_url(easel_id: String) -> String {
    format!("{SCHEME}://{HOST}/{easel_id}")
}

/// The Easel's identity in an address: up to 64 letters, digits and dashes; `None` for any other address.
#[uniffi::export(name = "core_easel_id")]
pub fn easel_id(url_string: Option<String>) -> Option<String> {
    let url_string = url_string?;
    // Most addresses are web pages: the scheme, everything before the first colon, settles them unparsed.
    let scheme = url_string.as_bytes().get(..=SCHEME.len())?;
    if !scheme[..SCHEME.len()].eq_ignore_ascii_case(SCHEME.as_bytes()) || scheme[SCHEME.len()] != b':' {
        return None;
    }
    let components = crate::web::components::UrlComponents::parse(&url_string)?;
    if components.scheme()?.to_lowercase() != SCHEME || components.host()?.to_lowercase() != HOST {
        return None;
    }
    let path = components.path();
    let id = path.trim_matches('/');
    let characters = crate::import::foundation::characters(id);
    let valid = !id.is_empty()
        && !id.contains('/')
        && characters.len() <= 64
        && characters.iter().all(|character| character == &"-" || is_letter_or_number(character));
    valid.then(|| id.to_owned())
}

/// Swift's `Character.isLetter || isNumber`: the first scalar's general category is a letter or a number.
fn is_letter_or_number(character: &str) -> bool {
    use icu_properties::CodePointMapData;
    use icu_properties::props::GeneralCategory::*;
    let Some(first) = character.chars().next() else { return false };
    matches!(
        CodePointMapData::<icu_properties::props::GeneralCategory>::new().get(first),
        UppercaseLetter
            | LowercaseLetter
            | TitlecaseLetter
            | ModifierLetter
            | OtherLetter
            | DecimalNumber
            | LetterNumber
            | OtherNumber
    )
}

// MARK: - Document

/// Where a new Easel puts its title, in Easel points.
const TITLE_FRAME: CoreEaselRect = CoreEaselRect { x: 200.0, y: 35.0, width: 600.0, height: 72.0 };

/// The document's width in Easel points.
#[uniffi::export(name = "core_easel_width")]
pub fn easel_width() -> f64 {
    WIDTH
}

/// A new Easel at `now` (seconds since 2001) holding only its title, `default_title` without one.
#[uniffi::export(name = "core_easel_new")]
pub fn easel_new(
    id: String,
    title_object_id: String,
    title: Option<String>,
    now: f64,
    default_title: String,
) -> CoreEaselDocument {
    CoreEaselDocument {
        id,
        palette: CoreEaselPalette::Vibrant,
        uses_alignment_guides: true,
        created_at: now,
        modified_at: now,
        objects: vec![CoreEaselObject {
            id: title_object_id,
            frame: TITLE_FRAME,
            content: CoreEaselContent::Text {
                text: CoreEaselText {
                    string: title.unwrap_or(default_title),
                    style: CoreEaselTextStyle::H2,
                    font: CoreEaselFont::Clean,
                    is_title: true,
                    formats: Vec::new(),
                },
            },
        }],
    }
}

/// The Easel's name: the first line of its title text that has words, trimmed, or `default_title`. A name goes in
/// labels of one line, where a second one would show cut off.
#[uniffi::export(name = "core_easel_title")]
pub fn easel_title(title_text: Option<String>, default_title: String) -> String {
    let title = title_text.as_deref().into_iter().flat_map(str::lines).map(trim).find(|line| !line.is_empty());
    let title = title.unwrap_or_default();
    if title.is_empty() { default_title } else { title.to_owned() }
}

/// A picture's text description holds at most this many characters.
const ALT_TEXT_LIMIT: usize = 1000;

/// A picture's text description as typed: one paragraph, its whitespace runs single spaces, at most 1,000
/// characters; `None` when nothing is left, which removes the description.
#[uniffi::export(name = "core_easel_alt_text")]
pub fn easel_alt_text(typed: String) -> Option<String> {
    let words: Vec<&str> =
        typed.split(|c: char| c.is_whitespace() || c.is_control()).filter(|w| !w.is_empty()).collect();
    let joined = words.join(" ");
    let text: String = joined.chars().take(ALT_TEXT_LIMIT).collect();
    let text = text.trim_end().to_owned();
    (!text.is_empty()).then_some(text)
}

/// The picture's text description, `None` for anything that is not a picture or has none.
pub fn easel_object_alt_text(object: &CoreEaselObject) -> Option<&str> {
    match &object.content {
        CoreEaselContent::Image { image } => image.alt_text.as_deref().filter(|text| !text.is_empty()),
        _ => None,
    }
}

fn file_names(content: &CoreEaselContent) -> Vec<&str> {
    match content {
        CoreEaselContent::Image { image } => vec![image.file_name.as_str()],
        CoreEaselContent::Capture { capture } => vec![capture.file_name.as_str()],
        CoreEaselContent::Link { link } => link.file_name.as_deref().into_iter().collect(),
        _ => Vec::new(),
    }
}

/// The pictures the Easel keeps in its folder, sorted.
#[uniffi::export(name = "core_easel_file_names")]
pub fn easel_file_names(document: CoreEaselDocument) -> Vec<String> {
    let mut names: Vec<String> =
        document.objects.iter().flat_map(|object| file_names(&object.content)).map(str::to_owned).collect();
    names.sort();
    names.dedup();
    names
}

/// A picture file in an Easel's folder and how long ago it was made, in seconds.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselFile {
    pub name: String,
    pub age: f64,
}

/// The pictures to delete: ones the Easel no longer names, older than ten minutes, since an undo may bring back
/// the object of a newer one.
#[uniffi::export(name = "core_easel_unused_files")]
pub fn easel_unused_files(document: CoreEaselDocument, files: Vec<CoreEaselFile>) -> Vec<String> {
    let used = easel_file_names(document);
    files.into_iter().filter(|file| !used.contains(&file.name) && file.age > 600.0).map(|file| file.name).collect()
}

// MARK: - Stored format

fn number(value: &Value) -> json::Decoded<f64> {
    json::double(value)
}

/// `CGPoint`'s `Codable`: `[x, y]`.
fn point(value: &Value) -> json::Decoded<CoreEaselPoint> {
    let items = value.as_array().map_or_else(|| json::error("expected a point"), Ok)?;
    let (Some(x), Some(y)) = (items.first(), items.get(1)) else { return json::error("short point") };
    Ok(CoreEaselPoint { x: number(x)?, y: number(y)? })
}

/// `CGRect`'s `Codable`: `[[x, y], [width, height]]`.
fn rect(value: &Value) -> json::Decoded<CoreEaselRect> {
    let items = value.as_array().map_or_else(|| json::error("expected a rectangle"), Ok)?;
    let (Some(origin), Some(size)) = (items.first(), items.get(1)) else { return json::error("short rectangle") };
    let (origin, size) = (point(origin)?, point(size)?);
    Ok(CoreEaselRect { x: origin.x, y: origin.y, width: size.x, height: size.y })
}

fn raw<T>(of: fn(&str) -> Option<T>) -> impl Fn(&Value) -> json::Decoded<T> {
    move |value| value.as_str().and_then(of).map_or_else(|| json::error("unknown case"), Ok)
}

/// An ISO 8601 date as `JSONDecoder`'s `.iso8601` reads it on macOS 26, in seconds since 2001.
fn iso_date(value: &Value) -> json::Decoded<f64> {
    date(&json::string(value)?).map_or_else(|| json::error("bad date"), Ok)
}

/// A synthesized `Codable` case: a single key naming the case, holding `{"_0": value}`.
fn case(value: &Value) -> json::Decoded<(&str, &Value)> {
    let object = value.as_object().map_or_else(|| json::error("expected an object"), Ok)?;
    let mut entries = object.iter();
    let (Some((name, payload)), None) = (entries.next(), entries.next()) else {
        return json::error("one case expected");
    };
    Ok((name.as_str(), Keyed::of(payload)?.decode("_0", Ok)?))
}

fn text_format(value: &Value) -> json::Decoded<CoreEaselTextFormat> {
    let keys = Keyed::of(value)?;
    let flag = |key: &str| keys.decode_if_present(key, json::boolean).map(Option::unwrap_or_default);
    let count = |key: &str| {
        keys.decode(key, json::integer)
            .and_then(|value| u32::try_from(value).map_or_else(|_| json::error("bad range"), Ok))
    };
    Ok(CoreEaselTextFormat {
        location: count("location")?,
        length: count("length")?,
        bold: flag("bold")?,
        italic: flag("italic")?,
        underline: flag("underline")?,
        strikethrough: flag("strikethrough")?,
        link: keys.decode_if_present("link", json::string)?,
    })
}

fn text_format_json(format: &CoreEaselTextFormat) -> Json {
    Object::new()
        .put("bold", Json::Bool(format.bold))
        .put("italic", Json::Bool(format.italic))
        .put("length", Json::Int(i64::from(format.length)))
        .put_some("link", format.link.as_deref().map(Json::string))
        .put("location", Json::Int(i64::from(format.location)))
        .put("strikethrough", Json::Bool(format.strikethrough))
        .put("underline", Json::Bool(format.underline))
        .build()
}

/// Picture references are single file names on every platform.
pub fn plain_file_name(name: &str) -> bool {
    !name.is_empty() && name != "." && name != ".." && !name.contains(['/', '\\', ':', '\0'])
}

#[uniffi::export(name = "core_easel_is_picture_name")]
pub fn is_picture_name(name: String) -> bool {
    plain_file_name(&name)
}

fn picture_name(value: &Value) -> json::Decoded<String> {
    let name = json::string(value)?;
    // Older documents preserve an empty reference for a missing picture. It is never a file name.
    if name.is_empty() || plain_file_name(&name) { Ok(name) } else { json::error("invalid picture name") }
}

fn content(value: &Value) -> json::Decoded<CoreEaselContent> {
    let (name, payload) = case(value)?;
    let keys = Keyed::of(payload)?;
    Ok(match name {
        "text" => CoreEaselContent::Text {
            text: CoreEaselText {
                string: keys.decode("string", json::string)?,
                style: keys.decode("style", raw(CoreEaselTextStyle::of))?,
                font: keys.decode("font", raw(CoreEaselFont::of))?,
                is_title: keys.decode("isTitle", json::boolean)?,
                formats: keys
                    .decode_if_present("formats", |value| json::array(value, text_format))?
                    .unwrap_or_default(),
            },
        },
        "shape" => CoreEaselContent::Shape {
            shape: CoreEaselShape {
                kind: keys.decode("kind", raw(CoreEaselShapeKind::of))?,
                color: keys.decode("color", raw(CoreEaselColor::of))?,
                points: keys.decode("points", |value| json::array(value, point))?,
                arrow_start: keys.decode("arrowStart", point)?,
                arrow_end: keys.decode("arrowEnd", point)?,
            },
        },
        "image" => CoreEaselContent::Image {
            image: CoreEaselImage {
                file_name: keys.decode("fileName", picture_name)?,
                alt_text: keys.decode_if_present("altText", json::string)?,
            },
        },
        "capture" => CoreEaselContent::Capture {
            capture: CoreEaselCapture {
                file_name: keys.decode("fileName", picture_name)?,
                url_string: keys.decode("urlString", json::string)?,
                title: keys.decode("title", json::string)?,
                region: keys.decode("region", rect)?,
                is_live: keys.decode("isLive", json::boolean)?,
                captured_at: keys.decode("capturedAt", iso_date)?,
            },
        },
        "link" => CoreEaselContent::Link {
            link: CoreEaselLink {
                url_string: keys.decode("urlString", json::string)?,
                title: keys.decode("title", json::string)?,
                summary: keys.decode_if_present("summary", json::string)?,
                file_name: keys.decode_if_present("fileName", picture_name)?,
                video_url_string: keys.decode_if_present("videoURLString", json::string)?,
                is_live: keys.decode_if_present("isLive", json::boolean)?.unwrap_or_default(),
            },
        },
        _ => return json::error("unknown content"),
    })
}

fn object(value: &Value) -> json::Decoded<CoreEaselObject> {
    let keys = Keyed::of(value)?;
    Ok(CoreEaselObject {
        id: keys.decode("id", json::string)?,
        frame: keys.decode("frame", rect)?,
        content: keys.decode("content", content)?,
    })
}

/// An Easel as stored; `None` when it does not read.
#[uniffi::export(name = "core_easel_document_read")]
pub fn easel_document_read(data: Bytes) -> Option<CoreEaselDocument> {
    let value = json::parse(&data).ok()?;
    let keys = Keyed::of(&value).ok()?;
    Some(CoreEaselDocument {
        id: keys.decode("id", json::string).ok()?,
        palette: keys.decode("palette", raw(CoreEaselPalette::of)).ok()?,
        uses_alignment_guides: keys.decode("usesAlignmentGuides", json::boolean).ok()?,
        created_at: keys.decode("createdAt", iso_date).ok()?,
        modified_at: keys.decode("modifiedAt", iso_date).ok()?,
        objects: keys.decode("objects", |value| json::array(value, object)).ok()?,
    })
}

fn point_json(point: &CoreEaselPoint) -> Json {
    Json::Array(vec![Json::Double(point.x), Json::Double(point.y)])
}

fn rect_json(rect: &CoreEaselRect) -> Json {
    Json::Array(vec![
        point_json(&CoreEaselPoint { x: rect.x, y: rect.y }),
        point_json(&CoreEaselPoint { x: rect.width, y: rect.height }),
    ])
}

fn content_json(content: &CoreEaselContent) -> Json {
    let (name, payload) = match content {
        CoreEaselContent::Text { text } => (
            "text",
            Object::new()
                .put("string", Json::string(&text.string))
                .put("style", Json::string(text.style.raw()))
                .put("font", Json::string(text.font.raw()))
                .put("isTitle", Json::Bool(text.is_title))
                .put_some(
                    "formats",
                    (!text.formats.is_empty())
                        .then(|| Json::Array(text.formats.iter().map(text_format_json).collect())),
                )
                .build(),
        ),
        CoreEaselContent::Shape { shape } => (
            "shape",
            Object::new()
                .put("kind", Json::string(shape.kind.raw()))
                .put("color", Json::string(shape.color.raw()))
                .put("points", Json::Array(shape.points.iter().map(point_json).collect()))
                .put("arrowStart", point_json(&shape.arrow_start))
                .put("arrowEnd", point_json(&shape.arrow_end))
                .build(),
        ),
        CoreEaselContent::Image { image } => (
            "image",
            Object::new()
                .put("fileName", Json::string(&image.file_name))
                .put_some("altText", image.alt_text.as_deref().map(Json::string))
                .build(),
        ),
        CoreEaselContent::Capture { capture } => (
            "capture",
            Object::new()
                .put("fileName", Json::string(&capture.file_name))
                .put("urlString", Json::string(&capture.url_string))
                .put("title", Json::string(&capture.title))
                .put("region", rect_json(&capture.region))
                .put("isLive", Json::Bool(capture.is_live))
                .put("capturedAt", Json::string(&date_string(capture.captured_at)))
                .build(),
        ),
        CoreEaselContent::Link { link } => (
            "link",
            Object::new()
                .put("urlString", Json::string(&link.url_string))
                .put("title", Json::string(&link.title))
                .put_some("summary", link.summary.as_deref().map(Json::string))
                .put_some("fileName", link.file_name.as_deref().map(Json::string))
                .put_some("videoURLString", link.video_url_string.as_deref().map(Json::string))
                .put_some("isLive", link.is_live.then_some(Json::Bool(true)))
                .build(),
        ),
    };
    Object::new().put(name, Object::new().put("_0", payload).build()).build()
}

/// The Easel as `JSONEncoder` with sorted keys and ISO 8601 dates writes it; `None` for a number that is not
/// finite, which `JSONEncoder` refuses.
#[uniffi::export(name = "core_easel_document_write")]
pub fn easel_document_write(document: CoreEaselDocument) -> Option<Bytes> {
    let objects = document.objects.iter().map(|object| {
        Object::new()
            .put("id", Json::string(&object.id))
            .put("frame", rect_json(&object.frame))
            .put("content", content_json(&object.content))
            .build()
    });
    Object::new()
        .put("id", Json::string(&document.id))
        .put("palette", Json::string(document.palette.raw()))
        .put("usesAlignmentGuides", Json::Bool(document.uses_alignment_guides))
        .put("createdAt", Json::string(&date_string(document.created_at)))
        .put("modifiedAt", Json::string(&date_string(document.modified_at)))
        .put("objects", Json::Array(objects.collect()))
        .build()
        .write(json::Format::SORTED)
        .ok()
        .map(Bytes)
}

#[cfg(test)]
mod fixture_tests;

#[cfg(test)]
mod alt_text_tests {
    use super::*;

    #[test]
    fn an_easel_is_named_after_its_titles_first_line() {
        let name = |text: &str| easel_title(Some(text.to_owned()), "Untitled Easel".to_owned());
        assert_eq!(name("Moodboard\n• eggs\n• milk"), "Moodboard");
        assert_eq!(name(" \n\n  Trip to Oslo  \r\nin May"), "Trip to Oslo");
        assert_eq!(name(" \n "), "Untitled Easel");
        assert_eq!(easel_title(None, "Untitled Easel".to_owned()), "Untitled Easel");
    }

    #[test]
    fn descriptions_are_one_trimmed_paragraph_or_none() {
        assert_eq!(easel_alt_text("  A red\n\tbarn  ".into()).as_deref(), Some("A red barn"));
        assert_eq!(easel_alt_text(" \n ".into()), None);
        assert_eq!(easel_alt_text("é".repeat(1200)).map(|text| text.chars().count()), Some(1000));
    }

    #[test]
    fn stored_picture_references_stay_in_their_own_folder() {
        assert_eq!(picture_name(&Value::String(String::new())).unwrap(), "");
        assert!(!is_picture_name(String::new()));
        for name in [".", "..", "../other.png", "/other.png", r"..\other.png", "C:other.png", "a\0b"] {
            assert!(!is_picture_name(name.into()));
            assert!(picture_name(&Value::String(name.into())).is_err());
        }
        assert_eq!(picture_name(&Value::String("A barn.png".into())).unwrap(), "A barn.png");
    }

    #[test]
    fn descriptions_survive_the_stored_format() {
        let mut document = easel_new("E".into(), "T".into(), Some("Title".into()), 0., "Untitled".into());
        document.objects.push(CoreEaselObject {
            id: "P".into(),
            frame: CoreEaselRect { x: 0., y: 200., width: 100., height: 100. },
            content: CoreEaselContent::Image {
                image: CoreEaselImage { file_name: "p.png".into(), alt_text: Some("A barn".into()) },
            },
        });
        let read = easel_document_read(easel_document_write(document.clone()).unwrap()).unwrap();
        assert_eq!(read, document);
        assert_eq!(easel_object_alt_text(&read.objects[1]), Some("A barn"));
        assert_eq!(easel_object_alt_text(&read.objects[0]), None);
    }
}
