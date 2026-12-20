//! The Library's Media: pictures saved to the person's folders and the window's captures, newest first, as tiles
//! two to a row, as the AppKit Library's `mediaRows` and `BrowserLibraryMediaTile` show them.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
    sync::{Arc, OnceLock},
    time::SystemTime,
};

use gpui::RenderImage;

/// The tiles: 132 pt squares 16 pt apart, smaller when two do not fit (`mediaTileSize`, `mediaTileGap`).
pub const TILE_SIZE: f32 = 132.;
pub const TILE_GAP: f32 = 16.;
/// The most pictures listed.
const LIMIT: usize = 120;
/// What counts as a picture, by extension (the Mac app asks the file's type for an image).
#[cfg(not(target_os = "macos"))]
const PICTURES: &[&str] =
    &["png", "jpg", "jpeg", "gif", "heic", "heif", "webp", "tif", "tiff", "bmp", "avif", "jxl", "ico", "svg", "raw"];

static CAPTURES: OnceLock<PathBuf> = OnceLock::new();

/// Where the window's captures are kept, beside the session: once at launch.
pub fn set_captures(directory: PathBuf) {
    let _ = CAPTURES.set(directory);
}

/// Where the window's captures are kept, once launch set it.
pub fn captures_directory() -> Option<PathBuf> {
    CAPTURES.get().cloned()
}

/// The folders Media looks in, the ones Settings hides left out (`hiddenMediaSources`): Documents, Desktop, where
/// screenshots go, the captures and the download folder; each once.
pub fn folders() -> Vec<PathBuf> {
    let hidden = openarc_native::defaults_strings("browser.settings.hiddenMediaSources");
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    let screenshots = openarc_native::defaults_string(Some("com.apple.screencapture"), "location")
        .filter(|location| !location.is_empty())
        .map(|location| match location.strip_prefix("~/") {
            Some(rest) => home.join(rest),
            None => PathBuf::from(location),
        })
        .unwrap_or_else(|| home.join("Desktop"));
    let downloads = crate::ui::downloads::folder().0;
    let sources = [
        ("documents", Some(home.join("Documents"))),
        ("desktop", Some(home.join("Desktop"))),
        ("screenshots", Some(screenshots)),
        ("captures", CAPTURES.get().cloned()),
        ("downloads", Some(downloads)),
    ];
    let mut folders: Vec<PathBuf> = Vec::new();
    for (source, folder) in sources {
        if let Some(folder) = folder
            && !hidden.iter().any(|name| name == source)
            && !folders.contains(&folder)
        {
            folders.push(folder);
        }
    }
    folders
}

/// The pictures in these folders, newest first, not looking into subfolders; a query keeps the names that have it.
pub fn files(folders: &[PathBuf], query: &str) -> Vec<PathBuf> {
    let query = query.to_lowercase();
    let mut found: Vec<(PathBuf, SystemTime)> = Vec::new();
    for folder in folders {
        let Ok(entries) = std::fs::read_dir(folder) else { continue };
        for entry in entries.flatten() {
            let path = entry.path();
            let name = entry.file_name().to_string_lossy().to_lowercase();
            if name.starts_with('.') || !is_picture(&path) || (!query.is_empty() && !name.contains(&query)) {
                continue;
            }
            let Ok(metadata) = entry.metadata() else { continue };
            if metadata.is_file() {
                found.push((path, metadata.modified().unwrap_or(SystemTime::UNIX_EPOCH)));
            }
        }
    }
    found.sort_by(|a, b| b.1.cmp(&a.1));
    found.into_iter().take(LIMIT).map(|(path, _)| path).collect()
}

pub fn is_picture(path: &Path) -> bool {
    #[cfg(target_os = "macos")]
    return path.to_str().is_some_and(|name| openarc_native::is_picture(name, false));
    #[cfg(not(target_os = "macos"))]
    path.extension().and_then(|extension| extension.to_str()).is_some_and(picture_extension)
}

pub(super) fn picture_extension(extension: &str) -> bool {
    #[cfg(target_os = "macos")]
    return !extension.is_empty() && openarc_native::is_picture(extension, true);
    #[cfg(not(target_os = "macos"))]
    PICTURES.contains(&extension.to_lowercase().as_str())
}

/// Media includes Downloads. The tray and Media must apply the same read and decode limits.
pub(super) fn small_picture(path: &Path, pixels: u32) -> Option<image::DynamicImage> {
    #[cfg(target_os = "macos")]
    {
        match openarc_native::thumbnail_png(&path.to_string_lossy(), pixels as i32) {
            Some(png) => image::load_from_memory(&png).ok(),
            None => Some(image::load_from_memory(&std::fs::read(path).ok()?).ok()?.thumbnail(pixels, pixels)),
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let png = openarc_native::quick_look_thumbnail_png(path.to_str()?, f64::from(pixels), 1.)?;
        image::load_from_memory_with_format(&png, image::ImageFormat::Png).ok()
    }
}

/// A picture made small for its tile, at most 400 pixels a side.
pub fn thumbnail(path: &Path) -> Option<Arc<RenderImage>> {
    let image = small_picture(path, 400)?;
    let mut pixels = image.into_rgba8();
    // GPUI takes BGRA.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(pixels)])))
}

/// The thumbnails made so far, `None` for a file that would not read.
pub type Thumbnails = HashMap<PathBuf, Option<Arc<RenderImage>>>;

/// Media's pictures as read last, and the read that runs. The folders are read off the main thread, one read at a
/// time: macOS holds a read of Documents, Desktop or Downloads while it asks the person for access to them.
#[derive(Default)]
pub struct MediaList {
    /// The query the pictures were read for, with them, and whether a later `forget` asks for them again.
    read: Option<(String, Vec<PathBuf>)>,
    stale: bool,
    /// Bumped by `forget`, so a read that began before it leaves the pictures stale.
    generation: u64,
    /// The generation of the read that runs.
    reading: Option<u64>,
}

impl MediaList {
    /// The read to run in the background for `query`: `None` while the pictures shown are this query's, or while a
    /// read runs (the next one starts when it ends).
    pub fn read(&mut self, query: &str) -> Option<impl Future<Output = (String, Vec<PathBuf>)> + Send + 'static> {
        let current = !self.stale && self.read.as_ref().is_some_and(|(read, _)| read == query);
        if current || self.reading.is_some() {
            return None;
        }
        self.reading = Some(self.generation);
        let (query, folders) = (query.to_owned(), folders());
        Some(async move {
            let found = files(&folders, &query);
            (query, found)
        })
    }

    /// A read ended with these pictures.
    pub fn finish(&mut self, query: String, found: Vec<PathBuf>) {
        let generation = self.reading.take();
        self.stale = generation != Some(self.generation);
        self.read = Some((query, found));
    }

    /// The pictures read last, kept until a read brings new ones.
    pub fn files(&self) -> Vec<PathBuf> {
        self.read.as_ref().map(|(_, found)| found.clone()).unwrap_or_default()
    }

    /// The folders may have changed: the next look reads them again.
    pub fn forget(&mut self) {
        self.stale = true;
        self.generation += 1;
    }
}

#[cfg(test)]
mod tests {
    use super::{MediaList, files};

    #[test]
    fn media_reads_once_at_a_time_and_again_when_forgotten() {
        let mut list = MediaList::default();
        assert!(list.read("").is_some());
        // One read at a time, whatever the query.
        assert!(list.read("").is_none());
        assert!(list.read("cat").is_none());
        list.finish(String::new(), vec!["a.png".into()]);
        assert_eq!(list.files(), [std::path::PathBuf::from("a.png")]);
        assert!(list.read("").is_none());
        // Another query reads again, the pictures read last showing meanwhile.
        assert!(list.read("cat").is_some());
        assert_eq!(list.files(), [std::path::PathBuf::from("a.png")]);
        // A forget while a read runs leaves its pictures stale: the next look reads again.
        list.forget();
        list.finish("cat".into(), Vec::new());
        assert!(list.read("cat").is_some());
        list.finish("cat".into(), Vec::new());
        assert!(list.read("cat").is_none());
    }

    #[test]
    fn media_lists_pictures_newest_first_and_by_name() {
        let folder = std::env::temp_dir().join(format!("openarc-media-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("inside")).unwrap();
        for (name, age) in [("old.png", 30), ("new.JPG", 1), ("notes.txt", 0), (".hidden.png", 0)] {
            let path = folder.join(name);
            std::fs::write(&path, b"x").unwrap();
            let when = std::time::SystemTime::now() - std::time::Duration::from_secs(age);
            std::fs::File::options().write(true).open(&path).unwrap().set_modified(when).unwrap();
        }
        std::fs::write(folder.join("inside/deep.png"), b"x").unwrap();
        let names = |found: Vec<std::path::PathBuf>| -> Vec<String> {
            found.iter().map(|path| path.file_name().unwrap().to_string_lossy().into_owned()).collect()
        };
        assert_eq!(names(files(std::slice::from_ref(&folder), "")), ["new.JPG", "old.png"]);
        assert_eq!(names(files(std::slice::from_ref(&folder), "OLD")), ["old.png"]);
        #[cfg(target_os = "macos")]
        {
            for ext in ["icns", "psd", "dng", "heic"] {
                let name = format!("camera.{ext}");
                std::fs::write(folder.join(&name), b"x").unwrap();
                assert!(super::picture_extension(ext));
                assert!(names(files(std::slice::from_ref(&folder), "camera")).contains(&name));
            }
        }
        std::fs::remove_dir_all(&folder).ok();
    }
}
