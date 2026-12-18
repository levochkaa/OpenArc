//! Easels: canvases of text, shapes, pictures and page captures, opened in pinned tabs at `openarc://easel/<id>`.
//! They live where the Mac app keeps them (`BrowserEaselStore`): `Easels/<id>/easel.json` beside the session, and
//! their pictures in `Easels/<id>/images`. The Rust core reads and writes the document and holds the editor's
//! geometry; this keeps the files and edits a document with undo. No GPUI here, so it is tested on its own.

pub mod editor;

use std::{
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, OnceLock},
    time::{SystemTime, UNIX_EPOCH},
};

use openarc_core::{
    bytes::Bytes,
    easels::{self as core, CoreEaselContent, CoreEaselDocument, CoreEaselFile, CoreEaselObject},
};

/// The name of an Easel whose title is empty.
pub fn untitled() -> &'static str {
    crate::ui::settings::ts("browser.easel.untitled")
}

/// Seconds between 1970 and 2001, where the Easel's dates count from.
const REFERENCE_DATE: f64 = 978_307_200.;

static DIRECTORY: OnceLock<PathBuf> = OnceLock::new();

/// Where the app's Easels are: `Easels` beside the session. Set once at launch.
pub fn set_directory(directory: PathBuf) {
    let _ = DIRECTORY.set(directory);
}

pub fn directory() -> Option<PathBuf> {
    DIRECTORY.get().cloned()
}

/// The Easel a tab address shows, if it is an Easel address.
pub fn easel_id(url: &str) -> Option<String> {
    core::easel_id(Some(url.to_owned()))
}

pub fn url(easel_id: &str) -> String {
    core::easel_url(easel_id.to_owned())
}

/// Now, in seconds since 2001.
pub fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |duration| duration.as_secs_f64()) - REFERENCE_DATE
}

/// The text that names the Easel.
pub fn title_object(document: &CoreEaselDocument) -> Option<&CoreEaselObject> {
    document.objects.iter().find(|object| matches!(&object.content, CoreEaselContent::Text { text } if text.is_title))
}

/// The Easel's name: its title's words, or "Untitled Easel".
pub fn title(document: &CoreEaselDocument) -> String {
    let text = title_object(document).and_then(|object| match &object.content {
        CoreEaselContent::Text { text } => Some(text.string.clone()),
        _ => None,
    });
    core::easel_title(text, untitled().to_owned())
}

/// Where the content ends, in Easel points.
pub fn content_bottom(document: &CoreEaselDocument) -> f64 {
    document.objects.iter().map(|object| object.frame.max_y()).fold(0., f64::max)
}

/// A new Easel holding only its title, "Untitled Easel" without one.
pub fn new_document(title: Option<String>) -> CoreEaselDocument {
    core::easel_new(crate::session::new_id(), crate::session::new_id(), title, now(), untitled().to_owned())
}

/// The app's Easels on disk. Every change is written at once.
pub struct EaselStore {
    directory: Option<PathBuf>,
    documents: HashMap<String, CoreEaselDocument>,
    /// Pictures read or written, by `<easel>/<file>`.
    images: HashMap<String, Option<Arc<Vec<u8>>>>,
    loaded_all: bool,
    /// Bumped by every change, so views read again.
    pub revision: u64,
    /// The revision each picture was last written at, by `<easel>/<file>`: a view drops a picture it decoded before.
    written: HashMap<String, u64>,
}

impl EaselStore {
    /// The store in `directory`; `None` keeps everything in memory, as in tests.
    pub fn new(directory: Option<PathBuf>) -> Self {
        Self {
            directory,
            documents: HashMap::new(),
            images: HashMap::new(),
            loaded_all: false,
            revision: 0,
            written: HashMap::new(),
        }
    }

    /// The folder of an Easel whose identity is safe as a folder name.
    fn folder(&self, id: &str) -> Option<PathBuf> {
        (easel_id(&url(id)).as_deref() == Some(id))
            .then(|| self.directory.as_ref().map(|directory| directory.join(id)))?
    }

    pub fn document(&mut self, id: &str) -> Option<CoreEaselDocument> {
        if let Some(document) = self.documents.get(id) {
            return Some(document.clone());
        }
        let data = std::fs::read(self.folder(id)?.join("easel.json")).ok()?;
        let document = core::easel_document_read(Bytes(data)).filter(|document| document.id == id)?;
        self.documents.insert(id.to_owned(), document.clone());
        Some(document)
    }

    /// Every Easel, the latest changed first.
    pub fn all_documents(&mut self) -> Vec<CoreEaselDocument> {
        if !self.loaded_all {
            self.loaded_all = true;
            let folders = self.directory.as_ref().and_then(|directory| std::fs::read_dir(directory).ok());
            for entry in folders.into_iter().flatten().flatten() {
                let name = entry.file_name().to_string_lossy().into_owned();
                if !self.documents.contains_key(&name) {
                    let _ = self.document(&name);
                }
            }
        }
        let mut documents: Vec<CoreEaselDocument> = self.documents.values().cloned().collect();
        documents.sort_by(|left, right| right.modified_at.total_cmp(&left.modified_at).then(left.id.cmp(&right.id)));
        documents
    }

    /// Writes the document; an unchanged one is not written.
    pub fn save(&mut self, document: &CoreEaselDocument) {
        if self.documents.get(&document.id) == Some(document) {
            return;
        }
        self.documents.insert(document.id.clone(), document.clone());
        self.revision += 1;
        let Some(folder) = self.folder(&document.id) else { return };
        let Some(data) = core::easel_document_write(document.clone()) else { return };
        let written =
            std::fs::create_dir_all(&folder).and_then(|()| write_atomically(&folder.join("easel.json"), &data.0));
        if let Err(error) = written {
            log::error!("saving an Easel failed: {error}");
        }
        self.remove_unused_files(document);
    }

    /// Deletes the drawing and its pictures.
    pub fn delete(&mut self, id: &str) {
        self.documents.remove(id);
        let prefix = format!("{id}/");
        self.images.retain(|key, _| !key.starts_with(&prefix));
        self.written.retain(|key, _| !key.starts_with(&prefix));
        self.revision += 1;
        if let Some(folder) = self.folder(id) {
            let _ = std::fs::remove_dir_all(folder);
        }
    }

    /// Keeps a picture for an Easel and returns its file name.
    pub fn add_image(&mut self, data: Vec<u8>, easel_id: &str, extension: &str) -> String {
        let name = format!("{}.{extension}", crate::session::new_id());
        self.write_image(data, &name, easel_id);
        name
    }

    /// Replaces a picture's file, as a live capture refreshes.
    pub fn write_image(&mut self, data: Vec<u8>, name: &str, easel_id: &str) {
        if !core::plain_file_name(name) {
            return;
        }
        if let Some(images) = self.folder(easel_id).map(|folder| folder.join("images")) {
            let written = std::fs::create_dir_all(&images).and_then(|()| write_atomically(&images.join(name), &data));
            if let Err(error) = written {
                log::error!("saving an Easel's picture failed: {error}");
            }
        }
        self.images.insert(format!("{easel_id}/{name}"), Some(Arc::new(data)));
        self.revision += 1;
        self.written.insert(format!("{easel_id}/{name}"), self.revision);
    }

    /// Whether a picture was written after `revision`, as a live capture rewrites its file.
    pub fn written_since(&self, name: &str, easel_id: &str, revision: u64) -> bool {
        self.written.get(&format!("{easel_id}/{name}")).is_some_and(|written| *written > revision)
    }

    /// A picture's bytes, read once.
    pub fn image_data(&mut self, name: &str, easel_id: &str) -> Option<Arc<Vec<u8>>> {
        if !core::plain_file_name(name) {
            return None;
        }
        let key = format!("{easel_id}/{name}");
        if let Some(cached) = self.images.get(&key) {
            return cached.clone();
        }
        let data =
            self.folder(easel_id).and_then(|folder| std::fs::read(folder.join("images").join(name)).ok()).map(Arc::new);
        self.images.insert(key, data.clone());
        data
    }

    /// Pictures of deleted objects go once the Easel no longer names them and they are older than ten minutes: an
    /// undo may bring back the object of a newer one.
    fn remove_unused_files(&self, document: &CoreEaselDocument) {
        let Some(images) = self.folder(&document.id).map(|folder| folder.join("images")) else { return };
        let Ok(entries) = std::fs::read_dir(&images) else { return };
        let now = SystemTime::now();
        let files: Vec<CoreEaselFile> = entries
            .flatten()
            .map(|entry| {
                let created = entry.metadata().and_then(|metadata| metadata.created()).unwrap_or(UNIX_EPOCH);
                CoreEaselFile {
                    name: entry.file_name().to_string_lossy().into_owned(),
                    age: now.duration_since(created).map_or(0., |age| age.as_secs_f64()),
                }
            })
            .collect();
        for name in core::easel_unused_files(document.clone(), files) {
            let _ = std::fs::remove_file(images.join(name));
        }
    }
}

/// Writes through a file beside the target, then moves it in place, as `Data.write(options: .atomic)` does.
fn write_atomically(path: &std::path::Path, data: &[u8]) -> std::io::Result<()> {
    let temporary = path.with_extension(format!("tmp-{}", std::process::id()));
    std::fs::write(&temporary, data)?;
    std::fs::rename(&temporary, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch() -> PathBuf {
        let directory = std::env::temp_dir().join(format!("openarc-easels-{}", crate::session::new_id()));
        std::fs::create_dir_all(&directory).unwrap();
        directory
    }

    #[test]
    fn easels_are_written_and_read_back() {
        let directory = scratch();
        let mut store = EaselStore::new(Some(directory.clone()));
        let mut document = new_document(None);
        assert_eq!(title(&document), "Untitled Easel");
        store.save(&document);
        let picture = store.add_image(vec![1, 2, 3], &document.id, "png");
        document.objects.push(CoreEaselObject {
            id: "picture".to_owned(),
            frame: core::CoreEaselRect { x: 10., y: 200., width: 40., height: 30. },
            content: CoreEaselContent::Image {
                image: core::CoreEaselImage { file_name: picture.clone(), alt_text: None },
            },
        });
        document.modified_at += 1.;
        store.save(&document);
        let mut reopened = EaselStore::new(Some(directory.clone()));
        let all = reopened.all_documents();
        assert_eq!(all.len(), 1);
        // Dates keep whole seconds in the file.
        assert_eq!(all[0].objects, document.objects);
        assert_eq!(reopened.image_data(&picture, &document.id).as_deref(), Some(&vec![1, 2, 3]));
        assert_eq!(content_bottom(&all[0]), 230.);
        reopened.delete(&document.id);
        assert!(reopened.document(&document.id).is_none());
        assert!(reopened.image_data(&picture, &document.id).is_none());
        assert!(reopened.all_documents().is_empty());
        assert!(!directory.join(&document.id).exists());
        let _ = std::fs::remove_dir_all(directory);
    }

    #[test]
    fn easel_addresses_round_trip() {
        let id = "6FC74A43-7FF3-4B6B-9E64-0A1B2C3D4E5F";
        assert_eq!(easel_id(&url(id)).as_deref(), Some(id));
        assert_eq!(easel_id("https://example.com"), None);
        // An identity that is no folder name keeps no files.
        assert!(EaselStore::new(Some(scratch())).folder("../x").is_none());
    }

    #[test]
    fn missing_and_invalid_picture_names_never_reach_the_store() {
        let mut store = EaselStore::new(None);
        for name in ["", ".", "..", "../other.png", r"..\other.png"] {
            store.write_image(vec![1], name, "E");
            assert!(store.image_data(name, "E").is_none());
            assert!(!store.written_since(name, "E", 0));
        }
        assert!(store.images.is_empty());
    }

    #[test]
    fn a_rewritten_picture_is_read_again() {
        let mut store = EaselStore::new(None);
        store.write_image(vec![1], "capture.png", "E");
        let seen = store.revision;
        assert!(!store.written_since("capture.png", "E", seen));
        // A live capture writes a new picture under the same name.
        store.write_image(vec![2], "capture.png", "E");
        assert!(store.written_since("capture.png", "E", seen));
        assert!(!store.written_since("other.png", "E", seen));
        assert_eq!(store.image_data("capture.png", "E").as_deref(), Some(&vec![2]));
        store.delete("E");
        assert!(!store.written_since("capture.png", "E", seen));
        assert!(store.image_data("capture.png", "E").is_none());
    }
}
