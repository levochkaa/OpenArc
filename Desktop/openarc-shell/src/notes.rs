//! Notes: rich-text notes kept as Markdown in the profile's session database, opened in tabs at
//! `openarc://notes/<id>`, as the Mac app keeps them (`BrowserNotesStore`). The Rust core reads and writes their
//! Markdown, finds them by their words and gives their addresses; this keeps a profile's notes and writes every
//! change at once. No GPUI here, so it is tested on its own.

pub mod document;

use std::{
    collections::{HashMap, HashSet},
    rc::Rc,
    sync::Arc,
    time::{SystemTime, UNIX_EPOCH},
};

use openarc_core::{
    notes::{self as core_notes, CoreNoteText, CoreNotesIndex},
    store::records::CoreNote,
};

use crate::session::SessionStorage;

/// The title of a note without one, and its title field's placeholder.
pub fn untitled() -> &'static str {
    crate::ui::settings::ts("browser.notes.untitled")
}

/// A note: its title and its body as Markdown; pictures live beside it, named in the Markdown as
/// `note-image:<id>`.
#[derive(Clone, Debug, PartialEq)]
pub struct Note {
    pub id: String,
    pub title: String,
    pub markdown: String,
    /// Seconds since 1970, as the session database keeps them.
    pub created_at: f64,
    pub updated_at: f64,
}

impl Note {
    /// The title, or "Untitled" for a note without one.
    pub fn display_title(&self) -> String {
        core_notes::display_title(&self.title, untitled())
    }

    /// No title and no text: closing it deletes it.
    pub fn is_empty(&self) -> bool {
        core_notes::is_empty(&self.title, &self.markdown)
    }

    pub fn image_ids(&self) -> Vec<String> {
        core_notes::markdown::image_ids(&self.markdown)
    }

    fn text(&self) -> CoreNoteText {
        CoreNoteText {
            id: self.id.clone(),
            title: self.title.clone(),
            markdown: self.markdown.clone(),
            updated_at: self.updated_at,
        }
    }

    fn record(&self) -> CoreNote {
        CoreNote {
            id: self.id.clone(),
            title: self.title.clone(),
            markdown: self.markdown.clone(),
            created_at: self.created_at,
            updated_at: self.updated_at,
        }
    }
}

/// The note a tab address shows, if it is a note address.
pub fn note_id(url: &str) -> Option<String> {
    core_notes::note_id(url)
}

pub fn url(note_id: &str) -> String {
    core_notes::url_string(note_id)
}

fn now() -> f64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0., |duration| duration.as_secs_f64())
}

/// A profile's notes. Every change is written at once.
pub struct NotesStore {
    storage: Option<Rc<dyn SessionStorage>>,
    notes: HashMap<String, Note>,
    images: HashMap<String, Option<Arc<Vec<u8>>>>,
    /// The notes by their words, in the Rust core.
    index: Arc<CoreNotesIndex>,
}

impl NotesStore {
    pub fn new(storage: Option<Rc<dyn SessionStorage>>) -> Self {
        let index = CoreNotesIndex::new(untitled().to_owned());
        let mut notes = HashMap::new();
        if let Some(storage) = &storage {
            match storage.load_notes() {
                Ok(loaded) => {
                    for record in loaded {
                        let note = Note {
                            id: record.id,
                            title: record.title,
                            markdown: record.markdown,
                            created_at: record.created_at,
                            updated_at: record.updated_at,
                        };
                        index.set(note.text());
                        notes.insert(note.id.clone(), note);
                    }
                }
                Err(error) => log::error!("loading the notes failed: {error:#}"),
            }
        }
        Self { storage, notes, images: HashMap::new(), index }
    }

    pub fn note(&self, id: &str) -> Option<&Note> {
        self.notes.get(id)
    }

    /// How many notes the profile keeps.
    pub fn count(&self) -> usize {
        self.notes.len()
    }

    /// Every note, the latest edited first.
    pub fn notes(&self) -> Vec<&Note> {
        let mut notes: Vec<&Note> = self.notes.values().collect();
        notes.sort_by(|left, right| right.updated_at.total_cmp(&left.updated_at).then_with(|| left.id.cmp(&right.id)));
        notes
    }

    /// An empty note.
    pub fn create(&mut self) -> Option<Note> {
        let now = now();
        let note = Note {
            id: crate::session::new_id(),
            title: String::new(),
            markdown: String::new(),
            created_at: now,
            updated_at: now,
        };
        if !self.write(&note, HashMap::new()) {
            return None;
        }
        self.notes.insert(note.id.clone(), note.clone());
        self.index.set(note.text());
        Some(note)
    }

    /// A note from elsewhere (Import Notes): its title, Markdown, pictures and dates, now where none are given.
    pub fn add(
        &mut self,
        title: &str,
        markdown: &str,
        images: HashMap<String, Vec<u8>>,
        created_at: Option<f64>,
        updated_at: Option<f64>,
    ) -> Note {
        let now = now();
        let note = Note {
            id: crate::session::new_id(),
            title: title.to_owned(),
            markdown: markdown.to_owned(),
            created_at: created_at.unwrap_or(now),
            updated_at: updated_at.or(created_at).unwrap_or(now),
        };
        self.notes.insert(note.id.clone(), note.clone());
        self.index.set(note.text());
        self.write(&note, images);
        note
    }

    /// Saves an edit; `None` leaves that part as it is. An unchanged note is not written. Returns whether it changed.
    pub fn update(
        &mut self,
        id: &str,
        title: Option<&str>,
        markdown: Option<&str>,
        images: HashMap<String, Vec<u8>>,
    ) -> bool {
        let Some(note) = self.notes.get_mut(id) else { return false };
        let title = title.unwrap_or(&note.title).to_owned();
        let markdown = markdown.unwrap_or(&note.markdown).to_owned();
        if title == note.title && markdown == note.markdown && images.is_empty() {
            return false;
        }
        note.title = title;
        note.markdown = markdown;
        note.updated_at = now().max(note.updated_at);
        let note = note.clone();
        self.index.set(note.text());
        self.write(&note, images);
        true
    }

    /// Drops pictures the note no longer shows; its editor calls this when it closes.
    pub fn remove_unused_images(&mut self, id: &str) {
        let (Some(note), Some(storage)) = (self.notes.get(id), &self.storage) else { return };
        if let Err(error) = storage.delete_note_images(id, note.image_ids()) {
            log::error!("removing a note's pictures failed: {error:#}");
        }
    }

    /// A note as another window of the profile made or changed it, already written: this store shows it too.
    pub fn accept(&mut self, note: Note) {
        self.index.set(note.text());
        self.notes.insert(note.id.clone(), note);
    }

    /// A note another window of the profile deleted: this store forgets it.
    pub fn forget(&mut self, id: &str) {
        if let Some(note) = self.notes.remove(id) {
            self.index.remove(id.to_owned());
            for image in note.image_ids() {
                self.images.remove(&image);
            }
        }
    }

    /// Deletes a note for good. Returns whether it was there.
    pub fn delete(&mut self, id: &str) -> bool {
        let Some(note) = self.notes.remove(id) else { return false };
        self.index.remove(id.to_owned());
        for image in note.image_ids() {
            self.images.remove(&image);
        }
        if let Some(storage) = &self.storage
            && let Err(error) = storage.delete_note(id)
        {
            log::error!("deleting a note failed: {error:#}");
        }
        true
    }

    /// The notes among `closed` that are empty and shown in none of `open`: closing them deletes them.
    pub fn closed_empty(&self, closed: &HashSet<String>, open: &HashSet<String>) -> Vec<String> {
        let mut ids: Vec<String> = closed
            .iter()
            .filter(|id| !open.contains(*id) && self.notes.get(*id).is_some_and(Note::is_empty))
            .cloned()
            .collect();
        ids.sort();
        ids
    }

    /// A picture's bytes, read once.
    pub fn image_data(&mut self, id: &str) -> Option<Arc<Vec<u8>>> {
        if let Some(cached) = self.images.get(id) {
            return cached.clone();
        }
        let data = self.storage.as_ref().and_then(|storage| storage.load_note_image(id).ok().flatten()).map(Arc::new);
        self.images.insert(id.to_owned(), data.clone());
        data
    }

    /// Notes whose title or text hold every word of the query: title matches first, then the latest edited.
    pub fn search(&self, query: &str, limit: usize) -> Vec<&Note> {
        self.index
            .search(query.to_owned(), limit.min(u32::MAX as usize) as u32)
            .iter()
            .filter_map(|id| self.notes.get(id))
            .collect()
    }

    /// A line of the note's text around the query's first match, for a suggestion's detail.
    pub fn snippet(note: &Note, query: &str) -> Option<String> {
        core_notes::snippet(&note.markdown, query, 80)
    }

    fn write(&mut self, note: &Note, images: HashMap<String, Vec<u8>>) -> bool {
        for (id, data) in &images {
            self.images.insert(id.clone(), Some(Arc::new(data.clone())));
        }
        let Some(storage) = &self.storage else { return true };
        let saved = storage
            .save_note(note.record())
            .and_then(|()| if images.is_empty() { Ok(()) } else { storage.save_note_images(images, &note.id) });
        if let Err(error) = saved {
            log::error!("saving a note failed: {error:#}");
            return false;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use super::*;

    #[derive(Default)]
    struct Memory {
        read_only: bool,
        notes: RefCell<HashMap<String, CoreNote>>,
        images: RefCell<HashMap<String, (String, Vec<u8>)>>,
    }

    impl SessionStorage for Memory {
        fn load(&self) -> anyhow::Result<Option<openarc_core::sync::model::CoreSessionSnapshot>> {
            Ok(None)
        }

        fn save(&self, _: openarc_core::sync::model::CoreSessionSnapshot) -> anyhow::Result<()> {
            Ok(())
        }

        fn load_notes(&self) -> anyhow::Result<Vec<CoreNote>> {
            Ok(self.notes.borrow().values().cloned().collect())
        }

        fn save_note(&self, note: CoreNote) -> anyhow::Result<()> {
            anyhow::ensure!(!self.read_only, "read only");
            self.notes.borrow_mut().insert(note.id.clone(), note);
            Ok(())
        }

        fn delete_note(&self, id: &str) -> anyhow::Result<()> {
            self.notes.borrow_mut().remove(id);
            self.images.borrow_mut().retain(|_, (note, _)| note != id);
            Ok(())
        }

        fn load_note_image(&self, id: &str) -> anyhow::Result<Option<Vec<u8>>> {
            Ok(self.images.borrow().get(id).map(|(_, data)| data.clone()))
        }

        fn save_note_images(&self, images: HashMap<String, Vec<u8>>, note_id: &str) -> anyhow::Result<()> {
            for (id, data) in images {
                self.images.borrow_mut().insert(id, (note_id.to_owned(), data));
            }
            Ok(())
        }

        fn delete_note_images(&self, note_id: &str, keeping: Vec<String>) -> anyhow::Result<()> {
            self.images.borrow_mut().retain(|id, (note, _)| note != note_id || keeping.contains(id));
            Ok(())
        }
    }

    #[test]
    fn failed_creation_does_not_leave_a_phantom_note() {
        let memory = Rc::new(Memory { read_only: true, ..Memory::default() });
        let mut store = NotesStore::new(Some(memory));
        assert!(store.create().is_none());
        assert_eq!(store.count(), 0);
        assert!(NotesStore::new(None).create().is_some());
    }

    #[test]
    fn notes_are_written_and_read_back() {
        let memory = Rc::new(Memory::default());
        let mut store = NotesStore::new(Some(memory.clone()));
        let note = store.create().unwrap();
        assert!(note.is_empty());
        assert_eq!(note.display_title(), "Untitled");
        assert!(store.update(&note.id, Some("Groceries"), Some("- eggs\n- **butter**"), HashMap::new()));
        assert!(!store.update(&note.id, Some("Groceries"), None, HashMap::new()));
        let reopened = NotesStore::new(Some(memory.clone()));
        let read = reopened.note(&note.id).expect("the note was kept");
        assert_eq!(read.title, "Groceries");
        assert_eq!(read.markdown, "- eggs\n- **butter**");
        assert_eq!(reopened.search("butter", 5).len(), 1);
        assert_eq!(reopened.search("groc", 5)[0].id, note.id);
        assert_eq!(NotesStore::snippet(read, "butter").as_deref(), Some("eggs butter"));
    }

    #[test]
    fn deleting_takes_the_pictures() {
        let memory = Rc::new(Memory::default());
        let mut store = NotesStore::new(Some(memory.clone()));
        let note = store.create().unwrap();
        let images = HashMap::from([("A1".to_owned(), vec![1, 2, 3]), ("B2".to_owned(), vec![4])]);
        store.update(&note.id, None, Some("![](note-image:A1)"), images);
        assert_eq!(store.image_data("A1").as_deref(), Some(&vec![1, 2, 3]));
        store.remove_unused_images(&note.id);
        assert!(memory.images.borrow().contains_key("A1"));
        assert!(!memory.images.borrow().contains_key("B2"));
        assert!(store.delete(&note.id));
        assert!(memory.notes.borrow().is_empty() && memory.images.borrow().is_empty());
    }

    #[test]
    fn only_closed_empty_notes_go() {
        let mut store = NotesStore::new(None);
        let empty = store.create().unwrap();
        let written = store.create().unwrap();
        store.update(&written.id, Some("Kept"), None, HashMap::new());
        let closed = HashSet::from([empty.id.clone(), written.id.clone()]);
        assert_eq!(store.closed_empty(&closed, &HashSet::new()), vec![empty.id.clone()]);
        assert!(store.closed_empty(&closed, &HashSet::from([empty.id.clone()])).is_empty());
    }

    #[test]
    fn note_addresses_round_trip() {
        let id = "6FC74A43-7FF3-4B6B-9E64-0A1B2C3D4E5F";
        assert_eq!(note_id(&url(id)).as_deref(), Some(id));
        assert_eq!(note_id("https://example.com"), None);
    }
}
