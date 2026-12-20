//! File ▸ Import Notes… and Export Notes…, as the Mac app's `BrowserNotesImport` and `BrowserNotesExport` do them:
//! Markdown, text and HTML files, folders of them and zip archives become notes of the window's profile, one of
//! them opening; every note becomes a Markdown file in a chosen folder, its title the first line, its pictures in
//! `attachments/`. The Rust core names the files and reads and writes the Markdown.

use std::{
    collections::HashMap,
    path::{Path, PathBuf},
};

use gpui::{Context, Window};
#[cfg(target_os = "macos")]
use openarc_core::notes::markdown::{CoreNoteBlock, CoreNoteParagraph, CoreNoteRun};
use openarc_core::notes::{self as core_notes, CoreNoteExportImage, markdown::IMAGE_SCHEME};

use super::super::BrowserWindow;
use crate::{
    notes::{self, Note, untitled},
    ui::settings::strings::t,
};

gpui::actions!(openarc, [ImportNotes, ExportNotes]);

/// The pictures of an exported note go here, beside the Markdown files.
const ATTACHMENTS: &str = "attachments";
/// The files Import Notes reads (`BrowserNotesImport.fileExtensions`), and the archives it opens.
const NOTE_EXTENSIONS: [&str; 6] = ["md", "markdown", "txt", "text", "html", "htm"];
const PICTURE_EXTENSIONS: [&str; 7] = ["png", "jpg", "jpeg", "gif", "heic", "tiff", "webp"];

/// A note read from a file.
#[derive(Clone, Debug, Default, PartialEq)]
pub(crate) struct ImportedNote {
    pub title: String,
    pub markdown: String,
    pub images: HashMap<String, Vec<u8>>,
    pub created_at: Option<f64>,
    pub updated_at: Option<f64>,
}

async fn show_result(cx: &mut gpui::AsyncWindowContext, title: &str, message: &str) {
    #[cfg(target_os = "macos")]
    cx.update(|window, _| {
        if let Some(view) = crate::platform::native_view(window) {
            // SAFETY: this window still owns its view.
            unsafe { openarc_native::commands::alert_sheet(view, title, message) };
        }
    })
    .ok();
    #[cfg(not(target_os = "macos"))]
    crate::ui::dialogs::alert(cx, title, message, &[]).await;
}

/// The Mac panel accepts files and folders together. The Windows and Linux pickers take one kind at a time.
async fn choose_paths(cx: &mut gpui::AsyncWindowContext, importing: bool) -> Option<Vec<PathBuf>> {
    let (prompt, message) = if importing {
        (t("browser.notes.import_prompt"), t("browser.notes.import_message"))
    } else {
        (t("browser.notes.export_prompt"), t("browser.notes.export_message"))
    };
    #[cfg(target_os = "macos")]
    {
        let (sender, chosen) = async_channel::bounded(1);
        cx.update(|window, _| {
            let Some(view) = crate::platform::native_view(window) else { return };
            let mut extensions = NOTE_EXTENSIONS.to_vec();
            extensions.push("zip");
            let panel = openarc_native::commands::OpenPanel {
                files: importing.then_some(extensions.as_slice()),
                multiple: importing,
                prompt: &prompt,
                message: &message,
            };
            // SAFETY: the window's own view, on the main thread.
            unsafe {
                openarc_native::commands::open_panel_sheet(view, &panel, move |paths| {
                    sender.try_send(paths).ok();
                });
            }
        })
        .ok()?;
        Some(chosen.recv().await.ok()??.into_iter().map(PathBuf::from).collect())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let directories = if importing {
            let buttons = [t("browser.menu.file"), t("browser.bookmarks.folder_field"), t("browser.action.cancel")];
            match crate::ui::dialogs::choose(cx, &prompt, &message, &buttons.each_ref().map(String::as_str), 2).await? {
                0 => false,
                1 => true,
                _ => return None,
            }
        } else {
            true
        };
        let options = gpui::PathPromptOptions {
            files: !directories,
            directories,
            multiple: importing,
            prompt: Some(prompt.into()),
        };
        let title = if directories { t("browser.bookmarks.folder_field") } else { t("browser.menu.file") };
        crate::ui::dialogs::paths::choose(cx, options, &title, &message).await
    }
}

impl BrowserWindow {
    /// Export Notes…: a folder chosen in a sheet, a file for each note, then the Finder shows the first.
    pub(in super::super) fn export_notes(&mut self, _: &ExportNotes, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_incognito() {
            return;
        }
        let profile = self.session.window_profile().to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let Some(folder) = choose_paths(cx, false).await.and_then(|paths| paths.into_iter().next()) else { return };
            let Ok(Some((notes, images))) = this.update(cx, |this, cx| {
                if this.is_incognito() || this.session.window_profile() != profile {
                    return None;
                }
                let notes: Vec<Note> = this.notes.notes().into_iter().cloned().collect();
                if notes.is_empty() {
                    this.show_page_tool_note(t("browser.toast.no_notes"), cx);
                    return None;
                }
                let images: HashMap<String, Vec<u8>> = notes
                    .iter()
                    .flat_map(Note::image_ids)
                    .filter_map(|id| this.notes.image_data(&id).map(|data| (id, data.as_ref().clone())))
                    .collect();
                this.show_page_tool_note(t("browser.toast.exporting_notes"), cx);
                Some((notes, images))
            }) else {
                return;
            };
            let result = cx
                .background_executor()
                .spawn(async move { export(&notes, |id| images.get(id).cloned(), &folder) })
                .await;
            this.update(cx, |this, cx| {
                if this.session.window_profile() != profile {
                    return;
                }
                match result {
                    Ok(files) => {
                        this.show_page_tool_note(counted("browser.notes.exported", files.len()), cx);
                        if let Some(file) = files.first() {
                            cx.reveal_path(file);
                        }
                    }
                    Err(error) => this.show_action_note(
                        t("browser.toast.export_failed"),
                        t("browser.toast.show_details"),
                        super::super::page_note::NoteAction::ExportError(error.to_string()),
                        cx,
                    ),
                }
            })
            .ok();
        })
        .detach();
    }

    /// Import Notes…: files, folders or archives chosen in a sheet become notes; the first new one opens.
    pub(in super::super) fn import_notes(&mut self, _: &ImportNotes, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_incognito() {
            return;
        }
        let profile = self.session.window_profile().to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let Some(paths) = choose_paths(cx, true).await else { return };
            // The Mac's HTML reader uses AppKit on the main thread.
            #[cfg(target_os = "macos")]
            let result = import(&paths);
            #[cfg(not(target_os = "macos"))]
            let result = cx.background_executor().spawn(async move { import(&paths) }).await;
            let (title, message) = match result {
                Ok(imported) => {
                    let count = imported.len();
                    let Ok(true) = this.update_in(cx, |this, window, cx| {
                        if this.is_incognito() || this.session.window_profile() != profile {
                            return false;
                        }
                        this.add_imported_notes(imported, window, cx);
                        true
                    }) else {
                        return;
                    };
                    if count == 0 {
                        (t("browser.notes.nothing_to_import"), String::new())
                    } else {
                        (counted("browser.notes.imported", count), String::new())
                    }
                }
                Err(error) => (t("browser.notes.transfer_failed"), error.to_string()),
            };
            show_result(cx, &title, &message).await;
        })
        .detach();
    }

    fn add_imported_notes(&mut self, imported: Vec<ImportedNote>, window: &mut Window, cx: &mut Context<Self>) {
        let mut first = None;
        for note in imported {
            let note = self.notes.add(&note.title, &note.markdown, note.images, note.created_at, note.updated_at);
            self.share_note(&note.id, cx);
            first.get_or_insert(note.id);
        }
        if let Some(first) = first {
            self.open_note(&first, window, cx);
        }
        cx.notify();
    }
}

/// "Imported 3 notes.", "Exported 1 note.".
fn counted(key: &str, count: usize) -> String {
    if count == 1 { t(&format!("{key}_one")) } else { t(key).replace("%d", &count.to_string()) }
}

/// Writes each note to `folder` and returns the files written.
pub(crate) fn export(
    notes: &[Note],
    image_data: impl Fn(&str) -> Option<Vec<u8>>,
    folder: &Path,
) -> std::io::Result<Vec<PathBuf>> {
    std::fs::create_dir_all(folder)?;
    let existing: Vec<String> =
        std::fs::read_dir(folder)?.filter_map(|entry| entry.ok()?.file_name().into_string().ok()).collect();
    let names = core_notes::notes_export_file_names(
        notes.iter().map(|note| note.title.clone()).collect(),
        existing,
        untitled().to_owned(),
    );
    let mut written = Vec::new();
    for (note, name) in notes.iter().zip(names) {
        let file = folder.join(name);
        let mut images = Vec::new();
        for id in note.image_ids() {
            let Some(data) = image_data(&id) else { continue };
            let attachments = folder.join(ATTACHMENTS);
            std::fs::create_dir_all(&attachments)?;
            let extension =
                core_notes::notes_export_image_extension(data.iter().take(4).copied().collect::<Vec<_>>().into());
            let file_name = format!("{id}.{extension}");
            std::fs::write(attachments.join(&file_name), &data)?;
            images.push(CoreNoteExportImage { id, file_name });
        }
        let body = core_notes::notes_export_body(note.markdown.clone(), images);
        std::fs::write(&file, core_notes::notes_export_document(note.display_title(), body))?;
        #[cfg(not(target_os = "macos"))]
        if let Ok(elapsed) = std::time::Duration::try_from_secs_f64(note.updated_at)
            && let Some(time) = std::time::UNIX_EPOCH.checked_add(elapsed)
            && let Ok(output) = std::fs::File::options().write(true).open(&file)
        {
            let _ = output.set_modified(time);
        }
        #[cfg(target_os = "macos")]
        openarc_native::commands::set_file_dates(&file.to_string_lossy(), note.created_at, note.updated_at);
        written.push(file);
    }
    Ok(written)
}

/// Every note in these files, folders and archives.
pub(crate) fn import(paths: &[PathBuf]) -> std::io::Result<Vec<ImportedNote>> {
    let mut notes = Vec::new();
    for path in paths {
        if path.is_dir() {
            notes.extend(import_folder(path)?);
        } else if extension(path) == "zip" {
            let unpacked = std::env::temp_dir().join(format!("OpenArc-Notes-{}", crate::session::new_id()));
            std::fs::create_dir(&unpacked)?;
            let unzipped = core_notes::transfer::unzip(path, &unpacked, &NOTE_EXTENSIONS, &PICTURE_EXTENSIONS)
                .and_then(|()| import_folder(&unpacked));
            let _ = std::fs::remove_dir_all(&unpacked);
            notes.extend(unzipped?);
        } else if NOTE_EXTENSIONS.contains(&extension(path).as_str())
            && let Some(note) = note_from_file(path)?
        {
            notes.push(note);
        }
    }
    Ok(notes)
}

fn extension(path: &Path) -> String {
    path.extension().map(|extension| extension.to_string_lossy().to_lowercase()).unwrap_or_default()
}

/// The note files in a folder and the folders in it, skipping hidden ones, in the Finder's order of their paths.
fn import_folder(folder: &Path) -> std::io::Result<Vec<ImportedNote>> {
    let mut files = Vec::new();
    let mut pending = vec![folder.to_owned()];
    while let Some(directory) = pending.pop() {
        for entry in std::fs::read_dir(&directory)? {
            let entry = entry?;
            if entry.file_type()?.is_symlink() {
                continue;
            }
            let path = entry.path();
            if path.file_name().is_some_and(|name| name.to_string_lossy().starts_with('.')) {
                continue;
            }
            if path.is_dir() {
                pending.push(path);
            } else if NOTE_EXTENSIONS.contains(&extension(&path).as_str()) {
                files.push(path);
            }
        }
    }
    files.sort_by_key(|path| finder_order_key(&path.to_string_lossy()));
    let mut notes = Vec::new();
    for file in files {
        if let Some(note) = note_from_file(&file)? {
            notes.push(note);
        }
    }
    Ok(notes)
}

/// A key that sorts as `localizedStandardCompare` does for plain names: case aside, and numbers by their value.
fn finder_order_key(text: &str) -> Vec<(u8, u64, String)> {
    let mut key = Vec::new();
    let mut digits = String::new();
    let mut letters = String::new();
    for character in text.chars().chain(std::iter::once('\0')) {
        if character.is_ascii_digit() {
            if !letters.is_empty() {
                key.push((1, 0, std::mem::take(&mut letters)));
            }
            digits.push(character);
        } else {
            if !digits.is_empty() {
                key.push((0, digits.parse().unwrap_or(u64::MAX), std::mem::take(&mut digits)));
            }
            if character != '\0' {
                letters.extend(character.to_lowercase());
            }
        }
    }
    if !letters.is_empty() {
        key.push((1, 0, letters));
    }
    key
}

/// A note from one file: HTML through the system's reader, anything else as Markdown with its pictures beside it.
fn note_from_file(file: &Path) -> std::io::Result<Option<ImportedNote>> {
    let data = std::fs::read(file)?;
    let name = file.file_stem().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
    let mut note = match extension(file).as_str() {
        "htm" | "html" => note_from_html(&data, &name, file.parent()),
        _ => {
            let text =
                String::from_utf8(data.clone()).unwrap_or_else(|_| data.iter().map(|byte| char::from(*byte)).collect());
            Some(note_from_markdown(&text, &name, file.parent()))
        }
    };
    if let Some(note) = &mut note
        && let Ok(metadata) = std::fs::metadata(file)
    {
        let seconds = |time: std::io::Result<std::time::SystemTime>| {
            time.ok()?.duration_since(std::time::UNIX_EPOCH).ok().map(|since| since.as_secs_f64())
        };
        note.created_at = seconds(metadata.created());
        note.updated_at = seconds(metadata.modified());
    }
    Ok(note)
}

/// A Markdown note: the first line's heading is its title, else the file's name; pictures beside the file become
/// the note's own.
pub(crate) fn note_from_markdown(text: &str, fallback_title: &str, folder: Option<&Path>) -> ImportedNote {
    let imported = core_notes::notes_import_markdown(text.to_owned(), fallback_title.to_owned());
    let mut markdown = imported.markdown;
    let mut images = HashMap::new();
    if let Some(folder) = folder {
        let references = core_notes::notes_local_image_references(markdown.clone());
        for reference in references.into_iter().rev() {
            let Some(data) = image_beside_note(folder, &reference.path) else { continue };
            let id = crate::session::new_id();
            let start = notes::document::utf16_to_byte(&markdown, reference.location as usize);
            let end = notes::document::utf16_to_byte(&markdown, (reference.location + reference.length) as usize);
            markdown.replace_range(start..end, &format!("![]({IMAGE_SCHEME}:{id})"));
            images.insert(id, data);
        }
    }
    ImportedNote { title: imported.title, markdown, images, created_at: None, updated_at: None }
}

fn image_beside_note(folder: &Path, path: &str) -> Option<Vec<u8>> {
    let path = percent_decoded(path);
    if path.starts_with(['/', '\\']) || path.contains(':') {
        return None;
    }
    let root = folder.canonicalize().ok()?;
    let file = root.join(path).canonicalize().ok()?;
    if !file.starts_with(&root) || !PICTURE_EXTENSIONS.contains(&extension(&file).as_str()) {
        return None;
    }
    std::fs::read(file).ok().filter(|data| !data.is_empty())
}

fn percent_decoded(text: &str) -> String {
    let bytes = text.as_bytes();
    let mut out = Vec::with_capacity(bytes.len());
    let mut index = 0;
    while index < bytes.len() {
        if bytes[index] == b'%'
            && let Some(value) = text.get(index + 1..index + 3).and_then(|hex| u8::from_str_radix(hex, 16).ok())
        {
            out.push(value);
            index += 3;
            continue;
        }
        out.push(bytes[index]);
        index += 1;
    }
    String::from_utf8(out).unwrap_or_else(|_| text.to_owned())
}

/// An HTML note: its `<title>` or first heading names it.
fn note_from_html(data: &[u8], fallback_title: &str, folder: Option<&Path>) -> Option<ImportedNote> {
    #[cfg(target_os = "macos")]
    if let Some(note) = native_html(data, fallback_title) {
        return Some(note);
    }
    let mut images = HashMap::new();
    let note = core_notes::transfer::html(data, fallback_title, |source| {
        let data = if source.starts_with("data:image/") {
            openarc_core::base64::decode(source.split_once(";base64,")?.1)?
        } else {
            image_beside_note(folder?, source)?
        };
        let id = crate::session::new_id();
        images.insert(id.clone(), data);
        Some(id)
    });
    Some(ImportedNote { title: note.title, markdown: note.markdown, images, ..Default::default() })
}

#[cfg(target_os = "macos")]
fn native_html(data: &[u8], fallback_title: &str) -> Option<ImportedNote> {
    let json: serde_json::Value = serde_json::from_str(&openarc_native::commands::html_note_paragraphs(data)?).ok()?;
    let mut images = HashMap::new();
    for (id, base64) in json.get("images").and_then(|images| images.as_object()).into_iter().flatten() {
        if let Some(data) = base64.as_str().and_then(openarc_core::base64::decode) {
            images.insert(id.clone(), data);
        }
    }
    let paragraphs: Vec<CoreNoteParagraph> = json
        .get("paragraphs")
        .and_then(|paragraphs| paragraphs.as_array())
        .into_iter()
        .flatten()
        .map(|paragraph| {
            let level = paragraph.get("level").and_then(serde_json::Value::as_u64).unwrap_or(0) as u32;
            let block = match paragraph.get("block").and_then(serde_json::Value::as_str) {
                Some("heading") => CoreNoteBlock::Heading { level: level.clamp(1, 3) },
                Some("bulleted") => CoreNoteBlock::Bulleted { level },
                Some("numbered") => CoreNoteBlock::Numbered { level },
                _ => CoreNoteBlock::Paragraph,
            };
            let runs = paragraph
                .get("runs")
                .and_then(|runs| runs.as_array())
                .into_iter()
                .flatten()
                .map(|run| {
                    let flag = |key: &str| run.get(key).and_then(serde_json::Value::as_bool).unwrap_or(false);
                    let text = |key: &str| run.get(key).and_then(serde_json::Value::as_str).map(str::to_owned);
                    CoreNoteRun {
                        text: text("text").unwrap_or_default(),
                        bold: flag("bold"),
                        italic: flag("italic"),
                        underline: flag("underline"),
                        strike: flag("strike"),
                        link: text("link"),
                        image_id: text("image").filter(|id| images.contains_key(id)),
                    }
                })
                .collect();
            CoreNoteParagraph { block, runs }
        })
        .collect();
    let markdown = core_notes::note_markdown(paragraphs, false);
    let title = core_notes::notes_html_title(data.to_vec().into());
    let note = core_notes::notes_import_html(title, markdown, fallback_title.to_owned());
    Some(ImportedNote { title: note.title, markdown: note.markdown, images, created_at: None, updated_at: None })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn note(id: &str, title: &str, markdown: &str) -> Note {
        Note { id: id.into(), title: title.into(), markdown: markdown.into(), created_at: 1.0e9, updated_at: 1.1e9 }
    }

    #[test]
    fn exported_notes_come_back_as_they_were() {
        let folder = std::env::temp_dir().join(format!("openarc-notes-test-{}", crate::session::new_id()));
        let notes = [note("a", "First", "Some **bold** text"), note("b", "", "Untitled body")];
        let files = export(&notes, |_| None, &folder).unwrap();
        assert_eq!(files.len(), 2);
        let imported = import(&[folder.clone()]).unwrap();
        let _ = std::fs::remove_dir_all(&folder);
        let first = imported.iter().find(|note| note.title == "First").expect("the first note");
        assert_eq!(first.markdown.trim(), "Some **bold** text");
        assert!(first.updated_at.is_some());
    }

    #[test]
    fn a_picture_beside_a_markdown_file_becomes_the_notes_own() {
        let folder = std::env::temp_dir().join(format!("openarc-notes-test-{}", crate::session::new_id()));
        std::fs::create_dir_all(folder.join("attachments")).unwrap();
        std::fs::write(folder.join("attachments/p%20q.png"), b"\x89PNG....").unwrap();
        let note = note_from_markdown("# Title\n\n![](attachments/p%2520q.png)\n", "file", Some(&folder));
        let _ = std::fs::remove_dir_all(&folder);
        assert_eq!(note.title, "Title");
        assert_eq!(note.images.len(), 1);
        assert!(note.markdown.contains("note-image:"), "{}", note.markdown);
    }

    #[cfg(not(target_os = "macos"))]
    #[test]
    fn imports_html_with_local_and_embedded_pictures_only() {
        let folder = std::env::temp_dir().join(crate::session::new_id());
        std::fs::create_dir(&folder).unwrap();
        std::fs::write(folder.join("pic 1.png"), b"local").unwrap();
        let file = folder.join("file.html");
        std::fs::write(
            &file,
            r#"<h1>Title</h1><img src="pic%201.png"><img src="data:image/png;base64,YWJj">
              <img src="https://example.org/image.png" alt="external">"#,
        )
        .unwrap();
        let imported = import(&[file]).unwrap();
        std::fs::remove_dir_all(folder).unwrap();
        assert_eq!(imported[0].title, "Title");
        assert_eq!(imported[0].images.len(), 2);
        assert!(imported[0].images.values().any(|data| data == b"local"));
        assert!(imported[0].images.values().any(|data| data == b"abc"));
        assert!(imported[0].markdown.contains("external"));
    }

    #[test]
    fn files_sort_by_their_numbers() {
        let mut names = vec!["Note 10.md", "note 2.md", "Note 1.md"];
        names.sort_by_key(|name| finder_order_key(name));
        assert_eq!(names, ["Note 1.md", "note 2.md", "Note 10.md"]);
    }
}
