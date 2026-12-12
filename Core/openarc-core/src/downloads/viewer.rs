//! Which finished downloads open in the app's file viewer, and which go to the app the system has for them.
//!
//! The viewer shows a file in a page of the window's engine, so what it takes depends on that engine: what the engine
//! plays or shows as a document of its own, with no script in it. HTML, SVG and XML would run the file's own script,
//! so they never open there; a file the engine would download again instead of showing never does either. Every
//! other file (a disk image, an archive, an app, a document) opens in the app the system has for it.

/// The engine that would show the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreFileViewerEngine {
    /// The Chrome engine (Chromium with its proprietary codecs and PDF viewer).
    Chromium,
    /// WebKit on Apple's systems.
    WebKit,
    /// The system's web view on Windows and Linux.
    SystemWebView,
    /// Ladybird, which shows none of them.
    Ladybird,
}

/// What the viewer shows a file as.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreFileViewerKind {
    Video,
    Audio,
    Image,
    Pdf,
}

const VIDEO: &[&str] = &["mp4", "m4v", "webm", "ogv"];
const AUDIO: &[&str] = &["mp3", "m4a", "aac", "wav", "ogg", "oga", "opus", "flac", "weba"];
const IMAGE: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "avif", "bmp", "ico"];
/// What WebKit on Apple's systems shows beyond those: QuickTime movies and the pictures the system decodes.
const WEBKIT_VIDEO: &[&str] = &["mov"];
const WEBKIT_IMAGE: &[&str] = &["heic", "heif", "tif", "tiff"];
/// What every system web view on Windows and Linux shows.
const SYSTEM_VIDEO: &[&str] = &["mp4", "webm"];
const SYSTEM_AUDIO: &[&str] = &["mp3", "wav", "ogg"];
const SYSTEM_IMAGE: &[&str] = &["png", "jpg", "jpeg", "gif", "webp", "bmp"];

/// How the viewer shows `file_name` in `engine`, by its extension; `None` when it opens in the system's app.
pub fn kind(file_name: &str, engine: CoreFileViewerEngine) -> Option<CoreFileViewerKind> {
    let (stem, extension) = file_name.rsplit_once('.')?;
    if stem.is_empty() {
        return None;
    }
    let extension = extension.to_ascii_lowercase();
    let has = |list: &[&str]| list.contains(&extension.as_str());
    match engine {
        CoreFileViewerEngine::Ladybird => None,
        CoreFileViewerEngine::SystemWebView => {
            if has(SYSTEM_VIDEO) {
                Some(CoreFileViewerKind::Video)
            } else if has(SYSTEM_AUDIO) {
                Some(CoreFileViewerKind::Audio)
            } else if has(SYSTEM_IMAGE) {
                Some(CoreFileViewerKind::Image)
            } else {
                None
            }
        }
        CoreFileViewerEngine::Chromium | CoreFileViewerEngine::WebKit => {
            let webkit = engine == CoreFileViewerEngine::WebKit;
            if has(VIDEO) || webkit && has(WEBKIT_VIDEO) {
                Some(CoreFileViewerKind::Video)
            } else if has(AUDIO) {
                Some(CoreFileViewerKind::Audio)
            } else if has(IMAGE) || webkit && has(WEBKIT_IMAGE) {
                Some(CoreFileViewerKind::Image)
            } else if extension == "pdf" {
                Some(CoreFileViewerKind::Pdf)
            } else {
                None
            }
        }
    }
}

/// [`kind`] for the platforms' bindings.
#[uniffi::export(name = "core_file_viewer_kind")]
pub fn file_viewer_kind(file_name: String, engine: CoreFileViewerEngine) -> Option<CoreFileViewerKind> {
    kind(&file_name, engine)
}

/// The files of `names` the viewer shows in `engine`, as indexes into it: the viewer's arrows go through these.
#[uniffi::export(name = "core_file_viewer_files")]
pub fn viewer_files(names: Vec<String>, engine: CoreFileViewerEngine) -> Vec<u32> {
    names.iter().enumerate().filter(|(_, name)| kind(name, engine).is_some()).map(|(index, _)| index as u32).collect()
}

#[cfg(test)]
mod tests {
    use super::CoreFileViewerEngine::{Chromium, Ladybird, SystemWebView, WebKit};
    use super::CoreFileViewerKind::{Audio, Image, Pdf, Video};
    use super::*;

    #[test]
    fn media_pictures_and_pdfs_open_in_the_viewer() {
        assert_eq!(kind("Screen Recording.MP4", Chromium), Some(Video));
        assert_eq!(kind("clip.webm", WebKit), Some(Video));
        assert_eq!(kind("song.m4a", Chromium), Some(Audio));
        assert_eq!(kind("photo.JPG", Chromium), Some(Image));
        assert_eq!(kind("paper.pdf", WebKit), Some(Pdf));
    }

    #[test]
    fn apps_archives_and_documents_open_in_the_system_app() {
        for name in ["Installer.dmg", "archive.zip", "Tool.app", "notes.txt", "sheet.xlsx", "page.html", "logo.svg"] {
            for engine in [Chromium, WebKit, SystemWebView, Ladybird] {
                assert_eq!(kind(name, engine), None, "{name}");
            }
        }
        assert_eq!(kind("README", Chromium), None);
        assert_eq!(kind(".mp4", Chromium), None);
    }

    #[test]
    fn each_engine_takes_what_it_shows() {
        assert_eq!(kind("movie.mov", WebKit), Some(Video));
        assert_eq!(kind("movie.mov", Chromium), None);
        assert_eq!(kind("photo.heic", WebKit), Some(Image));
        assert_eq!(kind("photo.heic", Chromium), None);
        assert_eq!(kind("paper.pdf", SystemWebView), None);
        assert_eq!(kind("clip.mp4", SystemWebView), Some(Video));
        assert_eq!(kind("clip.mp4", Ladybird), None);
    }

    #[test]
    fn the_arrows_go_through_the_files_the_viewer_shows() {
        let names = ["a.zip", "b.mp4", "c.dmg", "d.png"].map(str::to_owned).to_vec();
        assert_eq!(viewer_files(names, Chromium), [1, 3]);
    }
}
