//! Easels saved as web pages: Share ▸ Export as Web Page… writes one Easel's folder (`index.html`, `easel.json` and
//! its pictures in `images/`, the faces in `fonts/`), and the Library's Export All Easels writes a ZIP of such
//! folders under one folder, with an `index.html` that lists them and a README. The page runs no script, so it opens
//! in any browser and on any host of plain web pages; `easel.json` is the stored format, so OpenArc imports it back.

use std::collections::HashSet;
use std::io::Write;
use std::path::{Path, PathBuf};

use openarc_sync_protocol::easel::page;
pub use openarc_sync_protocol::easel::page::FONT_FILES;

use super::*;

const FONTS_LICENSE: &str = include_str!("export_fonts_license.txt");
/// A folder name holds at most this many characters.
const NAME_LIMIT: usize = 80;

/// The words the pages carry, in the app's language. `footer` already names the date.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreEaselExportStrings {
    /// The name of an Easel without a title.
    pub untitled: String,
    /// Under each Easel, such as "Saved from OpenArc on 13 December 2026".
    pub footer: String,
    /// The link from an Easel back to the list, in an export of all of them.
    pub all_easels: String,
    /// The list's heading.
    pub index_title: String,
    /// Under the list's heading, such as "3 Easels, saved from OpenArc on 13 December 2026."
    pub index_summary: String,
    /// The page's language, such as `en`.
    pub language: String,
}

#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreEaselExportError {
    #[error("the Easel is gone")]
    Missing,
    #[error("the export could not be written: {message}")]
    Unwritable { message: String },
}

impl From<std::io::Error> for CoreEaselExportError {
    fn from(error: std::io::Error) -> Self {
        Self::Unwritable { message: error.to_string() }
    }
}

impl From<zip::result::ZipError> for CoreEaselExportError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Unwritable { message: error.to_string() }
    }
}

/// Where the files go: a folder on disk, or a ZIP.
trait Sink {
    fn file(&mut self, path: &str, bytes: &[u8], compress: bool) -> Result<(), CoreEaselExportError>;
}

struct Folder(PathBuf);

impl Sink for Folder {
    fn file(&mut self, path: &str, bytes: &[u8], _: bool) -> Result<(), CoreEaselExportError> {
        let target = self.0.join(path);
        if let Some(parent) = target.parent() {
            std::fs::create_dir_all(parent)?;
        }
        std::fs::write(target, bytes)?;
        Ok(())
    }
}

struct Zip(zip::ZipWriter<std::fs::File>);

impl Sink for Zip {
    fn file(&mut self, path: &str, bytes: &[u8], compress: bool) -> Result<(), CoreEaselExportError> {
        let method = if compress { zip::CompressionMethod::Deflated } else { zip::CompressionMethod::Stored };
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(method)
            .large_file(true)
            .unix_permissions(0o644);
        self.0.start_file(path, options)?;
        self.0.write_all(bytes)?;
        Ok(())
    }
}

/// A file name as a URL path segment.
fn url_segment(name: &str) -> String {
    let mut encoded = String::with_capacity(name.len());
    for byte in name.bytes() {
        if byte.is_ascii_alphanumeric() || matches!(byte, b'.' | b'-' | b'_' | b'~') {
            encoded.push(byte as char);
        } else {
            encoded.push_str(&format!("%{byte:02X}"));
        }
    }
    encoded
}

/// A folder name for an Easel: its title without characters file systems refuse, at most 80 characters, unique
/// among `taken` (compared without case).
pub fn folder_name(title: &str, untitled: &str, taken: &mut HashSet<String>) -> String {
    let cleaned: String =
        title
            .chars()
            .map(|c| {
                if c.is_control() || matches!(c, '/' | '\\' | ':' | '*' | '?' | '"' | '<' | '>' | '|') {
                    '-'
                } else {
                    c
                }
            })
            .take(NAME_LIMIT)
            .collect();
    let cleaned = cleaned.trim_matches(|c: char| c.is_whitespace() || c == '.');
    let base = if cleaned.is_empty() { untitled } else { cleaned };
    let mut name = base.to_owned();
    let mut number = 2;
    while !taken.insert(name.to_lowercase()) || name.eq_ignore_ascii_case("fonts") {
        name = format!("{base} {number}");
        number += 1;
    }
    name
}

/// The Easel's name: its title text, or `untitled`.
pub fn document_title(document: &CoreEaselDocument, untitled: &str) -> String {
    let title = document.objects.iter().find_map(|object| match &object.content {
        CoreEaselContent::Text { text } if text.is_title => Some(text.string.clone()),
        _ => None,
    });
    easel_title(title, untitled.to_owned())
}

/// The Easel as the page draws it, its pictures at `images/<name>` where `has_picture` says the file was kept.
pub fn page_of(document: &CoreEaselDocument, title: &str, has_picture: &dyn Fn(&str) -> bool) -> page::Page {
    let src =
        |name: &str| (plain_file_name(name) && has_picture(name)).then(|| format!("images/{}", url_segment(name)));
    let objects = document
        .objects
        .iter()
        .map(|object| page::Object {
            frame: page::Rect {
                x: object.frame.x,
                y: object.frame.y,
                width: object.frame.width,
                height: object.frame.height,
            },
            content: match &object.content {
                CoreEaselContent::Text { text } => page::Content::Text {
                    string: text.string.clone(),
                    style: text.style.raw().to_owned(),
                    font: text.font.raw().to_owned(),
                    formats: text
                        .formats
                        .iter()
                        .map(|format| page::Format {
                            location: format.location,
                            length: format.length,
                            bold: format.bold,
                            italic: format.italic,
                            underline: format.underline,
                            strikethrough: format.strikethrough,
                            link: format.link.clone(),
                        })
                        .collect(),
                },
                CoreEaselContent::Shape { shape } => page::Content::Shape {
                    kind: shape.kind.raw().to_owned(),
                    color: shape.color.raw().to_owned(),
                    points: shape.points.iter().map(|point| (point.x, point.y)).collect(),
                    arrow_start: (shape.arrow_start.x, shape.arrow_start.y),
                    arrow_end: (shape.arrow_end.x, shape.arrow_end.y),
                },
                CoreEaselContent::Image { image } => {
                    page::Content::Image { src: src(&image.file_name), alt: image.alt_text.clone() }
                }
                CoreEaselContent::Capture { capture } => page::Content::Capture {
                    src: src(&capture.file_name),
                    url: capture.url_string.clone(),
                    title: capture.title.clone(),
                },
                CoreEaselContent::Link { link } => page::Content::Link {
                    url: link.url_string.clone(),
                    title: link.title.clone(),
                    summary: link.summary.clone(),
                    src: link.file_name.as_deref().and_then(src),
                },
            },
        })
        .collect();
    page::Page { title: title.to_owned(), palette: document.palette.raw().to_owned(), objects }
}

fn read_document(easels: &Path, id: &str) -> Option<CoreEaselDocument> {
    if easel_id(Some(easel_url(id.to_owned()))).as_deref() != Some(id) {
        return None;
    }
    easel_document_read(Bytes(std::fs::read(easels.join(id).join("easel.json")).ok()?))
        .filter(|document| document.id == id)
}

/// One Easel's folder under `prefix` (empty, or ending in `/`): its page, document and pictures. `fonts` is where the
/// page finds the faces.
fn write_easel(
    sink: &mut dyn Sink,
    easels: &Path,
    document: &CoreEaselDocument,
    prefix: &str,
    fonts: &str,
    back_link: Option<&str>,
    strings: &CoreEaselExportStrings,
) -> Result<(), CoreEaselExportError> {
    let images = easels.join(&document.id).join("images");
    let mut kept = HashSet::new();
    for name in easel_file_names(document.clone()) {
        if !plain_file_name(&name) {
            continue;
        }
        if let Ok(bytes) = std::fs::read(images.join(&name)) {
            sink.file(&format!("{prefix}images/{name}"), &bytes, false)?;
            kept.insert(name);
        }
    }
    let title = document_title(document, &strings.untitled);
    let page = page_of(document, &title, &|name| kept.contains(name));
    let header = back_link
        .map(|label| {
            format!("<nav class=\"page-header\"><a href=\"../index.html\">← {}</a></nav>\n", page::escape(label))
        })
        .unwrap_or_default();
    let footer = format!("<footer class=\"page-footer\">{}</footer>\n", page::escape(&strings.footer));
    let html = page::document(
        &page,
        &page::Options { fonts: Some(fonts), lang: &strings.language, header: &header, footer: &footer, head: "" },
    );
    sink.file(&format!("{prefix}index.html"), html.as_bytes(), true)?;
    let json = easel_document_write(document.clone()).ok_or(CoreEaselExportError::Missing)?;
    sink.file(&format!("{prefix}easel.json"), &json.0, true)?;
    Ok(())
}

/// The faces at `fonts` (paths the platform found) and their license, under `prefix`.
fn write_fonts(sink: &mut dyn Sink, fonts: &[String], prefix: &str) -> Result<(), CoreEaselExportError> {
    let mut wrote = false;
    for path in fonts {
        let path = Path::new(path);
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else { continue };
        if !page::FONT_FILES.contains(&name) {
            continue;
        }
        if let Ok(bytes) = std::fs::read(path) {
            sink.file(&format!("{prefix}fonts/{name}"), &bytes, true)?;
            wrote = true;
        }
    }
    if wrote {
        sink.file(&format!("{prefix}fonts/OFL.txt"), FONTS_LICENSE.as_bytes(), true)?;
    }
    Ok(())
}

/// Writes into a new folder beside `destination`, then puts it in its place, so a failure leaves no half export
/// and a replaced folder goes only once the new one is whole.
fn replace_folder(
    destination: &Path,
    write: impl FnOnce(&mut Folder) -> Result<(), CoreEaselExportError>,
) -> Result<(), CoreEaselExportError> {
    let partial = destination.with_file_name(format!(".{}.partial", crate::chat::files::uuid()));
    std::fs::create_dir(&partial)?;
    let mut folder = Folder(partial.clone());
    let result = write(&mut folder).and_then(|()| {
        if destination.is_dir() {
            std::fs::remove_dir_all(destination)?;
        } else if destination.exists() {
            std::fs::remove_file(destination)?;
        }
        std::fs::rename(&partial, destination)?;
        Ok(())
    });
    if result.is_err() {
        let _ = std::fs::remove_dir_all(&partial);
    }
    result
}

/// Export as Web Page…: the Easel `easel_id` of the store at `easels_directory` as the folder `destination`, which
/// replaces anything there. `fonts` are the paths of the faces the app ships.
#[uniffi::export(name = "core_easel_export_page")]
pub fn easel_export_page(
    easels_directory: String,
    easel_id: String,
    destination: String,
    fonts: Vec<String>,
    strings: CoreEaselExportStrings,
) -> Result<(), CoreEaselExportError> {
    let easels = Path::new(&easels_directory);
    let document = read_document(easels, &easel_id).ok_or(CoreEaselExportError::Missing)?;
    replace_folder(Path::new(&destination), |folder| {
        write_fonts(folder, &fonts, "")?;
        write_easel(folder, easels, &document, "", "fonts/", None, &strings)
    })
}

fn readme(count: usize, strings: &CoreEaselExportStrings) -> String {
    format!(
        "# {title}\n\n{summary}\n\n\
         ## Viewing them\n\n\
         Open `index.html` for the list, or the `index.html` in an Easel's folder for that Easel alone. The pages run \
         no script and need nothing installed. Links and the pages they open load from the web.\n\n\
         To put the Easels online, upload this whole folder, `fonts` included, to any host of plain web pages, such as \
         GitHub Pages, Netlify or Cloudflare Pages. To keep them private, zip the folder and send it.\n\n\
         ## What is here\n\n\
         - `index.html`: the list of the {count} Easels.\n\
         - `<Easel name>/index.html`: one Easel as a web page.\n\
         - `<Easel name>/easel.json`: the same Easel as OpenArc stores it. File ▸ Import Easel… in OpenArc brings it \
         back, pictures and all.\n\
         - `<Easel name>/images/`: the Easel's pictures, captures and link pictures.\n\
         - `fonts/`: the faces the Easels' text is set in, with their license.\n",
        title = strings.index_title,
        summary = strings.index_summary,
    )
}

const INDEX_STYLE: &str = r#"
:root { color-scheme: light; }
* { box-sizing: border-box; }
body {
  margin: 0;
  background: #FFFCEC;
  color: #1B1D3A;
  font: 16px/1.45 -apple-system, BlinkMacSystemFont, "Segoe UI", system-ui, Roboto, sans-serif;
}
main { max-width: 680px; margin: 0 auto; padding: 56px 20px 48px; }
h1 { margin: 0; color: #3139FB; font: 800 clamp(34px, 7vw, 48px)/1.05 ui-rounded, "SF Pro Rounded", -apple-system, system-ui, sans-serif; }
p { margin: 12px 0 0; color: #5B5B6B; }
ul { list-style: none; margin: 32px 0 0; padding: 0; }
li a {
  display: block;
  padding: 14px 16px;
  border-radius: 9px;
  color: inherit;
  font-weight: 600;
  text-decoration: none;
  overflow-wrap: anywhere;
}
li a:hover { background: #F3EFD6; }
li a:focus-visible { outline: 3px solid #3139FB; outline-offset: 2px; }
"#;

fn index_html(entries: &[(String, String)], strings: &CoreEaselExportStrings) -> String {
    let mut list = String::new();
    for (folder, title) in entries {
        list.push_str(&format!(
            "<li><a href=\"{}/index.html\">{}</a></li>\n",
            url_segment(folder),
            page::escape(title)
        ));
    }
    format!(
        "<!doctype html>\n<html lang=\"{lang}\">\n<head>\n<meta charset=\"utf-8\">\n\
         <meta name=\"viewport\" content=\"width=device-width, initial-scale=1\">\n<title>{title}</title>\n\
         <style>{INDEX_STYLE}</style>\n</head>\n<body>\n<main>\n<h1>{title}</h1>\n<p>{summary}</p>\n<ul>\n{list}</ul>\n\
         </main>\n</body>\n</html>\n",
        lang = page::escape(&strings.language),
        title = page::escape(&strings.index_title),
        summary = page::escape(&strings.index_summary),
    )
}

/// Export All Easels: the Easels `easel_ids` (in the list's order) of the store at `easels_directory` as a ZIP at
/// `destination`, which replaces anything there; everything sits in one folder named as the ZIP. Returns how many
/// Easels it holds; Easels that no longer read are left out.
#[uniffi::export(name = "core_easel_export_all")]
pub fn easel_export_all(
    easels_directory: String,
    easel_ids: Vec<String>,
    destination: String,
    fonts: Vec<String>,
    strings: CoreEaselExportStrings,
) -> Result<u32, CoreEaselExportError> {
    let easels = Path::new(&easels_directory);
    let documents: Vec<CoreEaselDocument> = easel_ids.iter().filter_map(|id| read_document(easels, id)).collect();
    if documents.is_empty() {
        return Err(CoreEaselExportError::Missing);
    }
    let destination = Path::new(&destination);
    let root = destination
        .file_stem()
        .and_then(|stem| stem.to_str())
        .map(|stem| folder_name(stem, &strings.index_title, &mut HashSet::new()))
        .unwrap_or_else(|| strings.index_title.clone());
    let partial = destination.with_file_name(format!(".{}.partial", crate::chat::files::uuid()));
    let output = std::fs::File::create_new(&partial)?;
    let result = (|| {
        let mut zip = Zip(zip::ZipWriter::new(output));
        write_fonts(&mut zip, &fonts, &format!("{root}/"))?;
        let mut taken = HashSet::new();
        let mut entries = Vec::new();
        for document in &documents {
            let title = document_title(document, &strings.untitled);
            let folder = folder_name(&title, &strings.untitled, &mut taken);
            write_easel(
                &mut zip,
                easels,
                document,
                &format!("{root}/{folder}/"),
                "../fonts/",
                Some(&strings.all_easels),
                &strings,
            )?;
            entries.push((folder, title));
        }
        zip.file(&format!("{root}/index.html"), index_html(&entries, &strings).as_bytes(), true)?;
        zip.file(&format!("{root}/README.md"), readme(entries.len(), &strings).as_bytes(), true)?;
        zip.0.finish()?;
        std::fs::rename(&partial, destination)?;
        Ok(entries.len() as u32)
    })();
    if result.is_err() {
        let _ = std::fs::remove_file(&partial);
    }
    result
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    /// A folder of the test's own, emptied first.
    fn scratch(name: &str) -> PathBuf {
        let root = std::env::temp_dir().join(format!("openarc-easel-export-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        root
    }

    fn strings() -> CoreEaselExportStrings {
        CoreEaselExportStrings {
            untitled: "Untitled Easel".into(),
            footer: "Saved from OpenArc on 13 December 2026".into(),
            all_easels: "All Easels".into(),
            index_title: "Easels".into(),
            index_summary: "2 Easels, saved from OpenArc on 13 December 2026.".into(),
            language: "en".into(),
        }
    }

    /// A store with two Easels named alike, one with a picture and its description.
    fn store(root: &Path) -> PathBuf {
        let easels = root.join("Easels");
        for (id, picture) in [("A", true), ("B", false)] {
            let mut document = easel_new(id.into(), format!("{id}-title"), Some("Trip / Plans".into()), 0., "U".into());
            if picture {
                document.objects.push(CoreEaselObject {
                    id: "P".into(),
                    frame: CoreEaselRect { x: 0., y: 200., width: 100., height: 100. },
                    content: CoreEaselContent::Image {
                        image: CoreEaselImage { file_name: "p.png".into(), alt_text: Some("A red barn".into()) },
                    },
                });
                std::fs::create_dir_all(easels.join(id).join("images")).unwrap();
                std::fs::write(easels.join(id).join("images/p.png"), b"png").unwrap();
            }
            std::fs::create_dir_all(easels.join(id)).unwrap();
            std::fs::write(easels.join(id).join("easel.json"), easel_document_write(document).unwrap().0).unwrap();
        }
        let fonts = root.join("fonts");
        std::fs::create_dir_all(&fonts).unwrap();
        std::fs::write(fonts.join("Inter.ttf"), b"font").unwrap();
        easels
    }

    #[test]
    fn one_easel_becomes_a_folder_with_its_page_document_pictures_and_fonts() {
        let root = scratch("page");
        let easels = store(&root);
        let destination = root.join("Trip");
        let neighbor = root.join("Trip.partial");
        std::fs::create_dir(&neighbor).unwrap();
        std::fs::write(neighbor.join("unrelated"), b"keep").unwrap();
        std::fs::create_dir_all(&destination).unwrap();
        std::fs::write(destination.join("old.txt"), b"old").unwrap();
        let fonts = vec![root.join("fonts/Inter.ttf").to_string_lossy().into_owned()];
        easel_export_page(
            easels.to_string_lossy().into(),
            "A".into(),
            destination.to_string_lossy().into(),
            fonts,
            strings(),
        )
        .unwrap();
        assert!(!destination.join("old.txt").exists());
        assert_eq!(std::fs::read(neighbor.join("unrelated")).unwrap(), b"keep");
        let html = std::fs::read_to_string(destination.join("index.html")).unwrap();
        assert!(html.contains("<img src=\"images/p.png\" alt=\"A red barn\""));
        assert!(html.contains("url(\"fonts/Inter.ttf\")"));
        assert!(html.contains("Saved from OpenArc on 13 December 2026"));
        assert_eq!(std::fs::read(destination.join("images/p.png")).unwrap(), b"png");
        assert!(destination.join("fonts/OFL.txt").exists());
        let json = std::fs::read(destination.join("easel.json")).unwrap();
        assert_eq!(easel_document_read(Bytes(json)).unwrap().objects.len(), 2);
        assert!(matches!(
            easel_export_page(
                easels.to_string_lossy().into(),
                "Z".into(),
                destination.to_string_lossy().into(),
                vec![],
                strings()
            ),
            Err(CoreEaselExportError::Missing)
        ));
    }

    #[test]
    fn all_easels_become_one_zip_with_a_list_and_unique_folders() {
        let root = scratch("all");
        let easels = store(&root);
        let destination = root.join("My Easels.zip");
        let neighbor = root.join("My Easels.zip.partial");
        std::fs::write(&neighbor, b"keep").unwrap();
        let count = easel_export_all(
            easels.to_string_lossy().into(),
            vec!["A".into(), "B".into(), "gone".into()],
            destination.to_string_lossy().into(),
            vec![],
            strings(),
        )
        .unwrap();
        assert_eq!(count, 2);
        let mut archive = zip::ZipArchive::new(std::fs::File::open(&destination).unwrap()).unwrap();
        assert_eq!(std::fs::read(neighbor).unwrap(), b"keep");
        let names: Vec<String> = archive.file_names().map(str::to_owned).collect();
        for name in [
            "My Easels/index.html",
            "My Easels/README.md",
            "My Easels/Trip - Plans/index.html",
            "My Easels/Trip - Plans/easel.json",
            "My Easels/Trip - Plans/images/p.png",
            "My Easels/Trip - Plans 2/index.html",
        ] {
            assert!(names.iter().any(|candidate| candidate == name), "{name} in {names:?}");
        }
        let mut index = String::new();
        archive.by_name("My Easels/index.html").unwrap().read_to_string(&mut index).unwrap();
        assert!(index.contains("<a href=\"Trip%20-%20Plans%202/index.html\">Trip / Plans</a>"));
        let mut page = String::new();
        archive.by_name("My Easels/Trip - Plans/index.html").unwrap().read_to_string(&mut page).unwrap();
        assert!(page.contains("href=\"../index.html\">← All Easels</a>"));
        assert!(page.contains("url(\"../fonts/Inter.ttf\")"));
    }

    #[test]
    fn folder_names_drop_what_file_systems_refuse() {
        let mut taken = HashSet::new();
        assert_eq!(folder_name(" a:b? ", "U", &mut taken), "a-b-");
        assert_eq!(folder_name("A-B-", "U", &mut taken), "A-B- 2");
        assert_eq!(folder_name("...", "U", &mut taken), "U");
        assert_eq!(folder_name("fonts", "U", &mut taken), "fonts 2");
        assert_eq!(folder_name(&"x".repeat(200), "U", &mut taken).chars().count(), 80);
    }
}
