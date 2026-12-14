//! Notes in the window, as the Mac app's `BrowserChromeModel+Notes`: a tab at `openarc://notes/<id>` shows the
//! note's editor in its page's place, no page loads for it, it takes the note's title, and a note left closed and
//! empty is deleted. New Note puts an empty one in a new tab at the top of Today.

use std::{collections::HashSet, time::Duration};

use gpui::{AnyElement, AppContext as _, Context, Entity, Pixels, Subscription, Task, Window, prelude::*};

use super::BrowserWindow;
use crate::{
    notes::{self, NotesStore},
    ui::{
        note_editor::{NoteEditor, NoteEditorEvent},
        theme::Theme,
    },
};

/// How long a note must stay closed before an empty one is deleted: a tab can leave the window for a moment.
const EMPTY_NOTE_GRACE: Duration = Duration::from_secs(1);

/// The notes the window shows, and their editors.
#[derive(Default)]
pub(super) struct NotesState {
    /// The editors of the note tabs on screen, by tab.
    editors: Vec<(String, Entity<NoteEditor>, Subscription)>,
    /// The notes the window's tabs show.
    open: HashSet<String>,
    cleanup: Option<Task<()>>,
}

impl BrowserWindow {
    /// The note a tab shows, if it shows one.
    pub(super) fn note_of_tab(&self, tab: &str) -> Option<String> {
        self.session.tab(tab).and_then(|tab| notes::note_id(tab.url()))
    }

    /// New Note: an empty note in a new tab at the top of Today, the keyboard in its title.
    pub(super) fn new_note(&mut self, _: &super::NewNote, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_bar.is_some() {
            self.dismiss_command_bar(window, cx);
        }
        let Some(note) = self.notes.create() else {
            self.show_page_tool_note(crate::ui::settings::t("browser.toast.note_failed"), cx);
            return;
        };
        self.share_note(&note.id, cx);
        let tab = self.session.open_tab_at_top(&notes::url(&note.id));
        self.session.set_title(&tab, &note.display_title());
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    /// New Note in Split View: an empty note beside the page on screen, or in a new tab where no pane fits.
    pub(super) fn new_note_in_split_view(
        &mut self,
        _: &super::NewNoteInSplitView,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let anchor = self.session.shown_tab().map(|tab| tab.id().to_owned());
        self.new_note(&super::NewNote, window, cx);
        let (Some(anchor), Some(note_tab)) = (anchor, self.session.shown_tab().map(|tab| tab.id().to_owned())) else {
            return;
        };
        if note_tab != anchor && self.session.can_open_in_split(&note_tab, &anchor) {
            self.session.open_in_split(&note_tab, &anchor);
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    /// Opens a note in this window: its tab when one shows it, else a new tab.
    pub(super) fn open_note(&mut self, note_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let showing = self
            .session
            .tabs()
            .iter()
            .filter(|tab| notes::note_id(tab.url()).as_deref() == Some(note_id))
            .map(|tab| (tab.id().to_owned(), tab.space_id() == self.session.selected_space().id))
            .collect::<Vec<_>>();
        let tab = showing.iter().find(|(_, here)| *here).or(showing.first()).map(|(tab, _)| tab.clone());
        match tab {
            Some(tab) => self.select_tab(&tab, window, cx),
            None => {
                let tab = self.session.open_tab_at_top(&notes::url(note_id));
                if let Some(note) = self.notes.note(note_id) {
                    self.session.set_title(&tab, &note.display_title());
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
        }
    }

    /// Gives each tab showing the note its title, as if its page reported it.
    fn refresh_note_titles(&mut self, note_id: &str) {
        let Some(title) = self.notes.note(note_id).map(notes::Note::display_title) else { return };
        let tabs: Vec<String> = self
            .session
            .tabs()
            .iter()
            .filter(|tab| notes::note_id(tab.url()).as_deref() == Some(note_id))
            .map(|tab| tab.id().to_owned())
            .collect();
        for tab in tabs {
            self.session.set_title(&tab, &title);
        }
    }

    /// Deletes a note for good; every tab showing it closes.
    fn delete_note(&mut self, note_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let tabs: Vec<String> = self
            .session
            .tabs()
            .iter()
            .filter(|tab| notes::note_id(tab.url()).as_deref() == Some(note_id))
            .map(|tab| tab.id().to_owned())
            .collect();
        self.notes.delete(note_id);
        for tab in tabs {
            self.close_tab_quietly(&tab, window, cx);
        }
        // The profile's other windows close their tabs of it too.
        for peer in super::windows::peers(cx.entity_id(), cx) {
            peer.update(cx, |view, window, cx| {
                view.notes.forget(note_id);
                let tabs: Vec<String> = view
                    .session
                    .tabs()
                    .iter()
                    .filter(|tab| notes::note_id(tab.url()).as_deref() == Some(note_id))
                    .map(|tab| tab.id().to_owned())
                    .collect();
                for tab in tabs {
                    view.close_tab_quietly(&tab, window, cx);
                }
            })
            .ok();
        }
    }

    /// The profile's other windows take a note's change, as the Mac app's windows share one store: their notes, the
    /// titles of their tabs of it, and their editors of it.
    pub(super) fn share_note(&self, note_id: &str, cx: &mut Context<Self>) {
        let Some(note) = self.notes.note(note_id).cloned() else { return };
        for peer in super::windows::peers(cx.entity_id(), cx) {
            let note = note.clone();
            peer.update(cx, |view, window, cx| {
                let id = note.id.clone();
                view.notes.accept(note);
                view.refresh_note_titles(&id);
                view.reload_editors(&id, None, window, cx);
                view.schedule_save(cx);
                cx.notify();
            })
            .ok();
        }
    }

    /// A note tab closing with nothing in its note leaves nothing to restore: it skips the Archive.
    /// Whether one of the window's note editors has the keyboard.
    pub(super) fn note_editor_has_focus(&self, window: &Window, cx: &gpui::App) -> bool {
        self.notes_state.editors.iter().any(|(_, editor, _)| editor.read(cx).contains_focus(window))
    }

    pub(super) fn is_empty_note_tab(&self, tab: &str) -> bool {
        self.note_of_tab(tab).is_some_and(|note| self.notes.note(&note).is_none_or(notes::Note::is_empty))
    }

    /// Makes the editors of the note tabs on screen, and lets those of tabs that left go, saving them.
    pub(super) fn sync_note_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut wanted: Vec<(String, String)> = Vec::new();
        if let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            for tab in self.session.shown_split_panes(&shown) {
                if let Some(note) = self.note_of_tab(&tab) {
                    wanted.push((tab, note));
                }
            }
        }
        let leaving: Vec<usize> = (0..self.notes_state.editors.len())
            .filter(|index| {
                let (tab, editor, _) = &self.notes_state.editors[*index];
                !wanted.iter().any(|(wanted_tab, note)| wanted_tab == tab && *note == editor.read(cx).note_id)
            })
            .collect();
        for index in leaving.into_iter().rev() {
            let (_, editor, _subscription) = self.notes_state.editors.remove(index);
            self.save_editor(&editor, cx);
            let note = editor.read(cx).note_id.clone();
            self.notes.remove_unused_images(&note);
        }
        let theme = Theme::for_window(window);
        for (tab, note_id) in wanted {
            if self.notes_state.editors.iter().any(|(existing, _, _)| *existing == tab) {
                continue;
            }
            let note = self.notes.note(&note_id).map(|note| (note.title.clone(), note.markdown.clone()));
            let store = self.notes_images();
            let editor = cx.new(|cx| {
                NoteEditor::new(
                    note_id.clone(),
                    note.as_ref().map(|(title, markdown)| (title.as_str(), markdown.as_str())),
                    store,
                    theme,
                    cx,
                )
            });
            let subscription = cx.subscribe_in(&editor, window, move |this, editor, event, window, cx| {
                this.note_edited(editor, event, window, cx)
            });
            self.notes_state.editors.push((tab.clone(), editor.clone(), subscription));
            // A note shown takes the keyboard, its title while it is empty.
            if self.session.shown_tab().is_some_and(|shown| shown.id() == tab) && self.command_bar.is_none() {
                editor.update(cx, |editor, cx| editor.focus(window, cx));
            }
        }
    }

    /// How an editor reads its note's pictures: from the profile's database, through a copy of the store's reader.
    fn notes_images(&self) -> impl Fn(&str) -> Option<std::sync::Arc<Vec<u8>>> + 'static {
        let storage = self.storage.clone();
        move |id| {
            storage.as_ref().and_then(|storage| storage.load_note_image(id).ok().flatten()).map(std::sync::Arc::new)
        }
    }

    fn note_edited(
        &mut self,
        editor: &Entity<NoteEditor>,
        event: &NoteEditorEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let note_id = editor.read(cx).note_id.clone();
        match event {
            NoteEditorEvent::TitleChanged(title) => {
                if self.notes.update(&note_id, Some(title), None, Default::default()) {
                    self.refresh_note_titles(&note_id);
                    self.schedule_save(cx);
                    self.reload_editors(&note_id, Some(editor), window, cx);
                    self.share_note(&note_id, cx);
                }
            }
            NoteEditorEvent::BodyChanged { markdown, images } => {
                if self.notes.update(&note_id, None, Some(markdown), images.clone()) {
                    self.reload_editors(&note_id, Some(editor), window, cx);
                    self.share_note(&note_id, cx);
                }
            }
            NoteEditorEvent::OpenLink(url) => {
                self.session.open_tab_at_top(url);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            NoteEditorEvent::Delete => self.delete_note(&note_id, window, cx),
        }
        cx.notify();
    }

    /// The window's editors of the note but the one it changed in show the change.
    fn reload_editors(
        &mut self,
        note_id: &str,
        origin: Option<&Entity<NoteEditor>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(note) = self.notes.note(note_id).cloned() else { return };
        for (_, editor, _) in &self.notes_state.editors {
            if Some(editor) != origin && editor.read(cx).note_id == note_id {
                editor.update(cx, |editor, cx| editor.reload(&note.title, &note.markdown, window, cx));
            }
        }
    }

    /// Puts the keyboard in the shown tab's note; false when it shows none.
    pub(super) fn focus_shown_note(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return false };
        let Some(editor) = self.note_editor(&shown) else { return false };
        editor.update(cx, |editor, cx| {
            if !editor.contains_focus(window) {
                editor.focus(window, cx);
            }
        });
        true
    }

    pub(super) fn note_editor(&self, tab: &str) -> Option<Entity<NoteEditor>> {
        self.notes_state.editors.iter().find(|(id, _, _)| id == tab).map(|(_, editor, _)| editor.clone())
    }

    /// The note's editor in a tab's page area of this size, for a note tab.
    pub(super) fn note_element(
        &self,
        tab: &str,
        size: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.note_editor(tab)?;
        editor.update(cx, |editor, cx| {
            if editor.size != size {
                editor.size = size;
                cx.notify();
            }
        });
        Some(self.tab_previews.drawn(tab, editor.into_any_element()))
    }

    /// Follows which notes the tabs show: a note closed everywhere and empty is deleted after a moment.
    pub(super) fn track_open_notes(&mut self, cx: &mut Context<Self>) {
        let open: HashSet<String> = self.session.tabs().iter().filter_map(|tab| notes::note_id(tab.url())).collect();
        if open == self.notes_state.open {
            return;
        }
        let closed: HashSet<String> = self.notes_state.open.difference(&open).cloned().collect();
        self.notes_state.open = open;
        if self.notes.closed_empty(&closed, &HashSet::new()).is_empty() {
            return;
        }
        self.notes_state.cleanup = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(EMPTY_NOTE_GRACE).await;
            this.update(cx, |this, _| {
                let open = this.notes_state.open.clone();
                for note in this.notes.closed_empty(&closed, &open) {
                    this.notes.delete(&note);
                }
            })
            .ok();
        }));
    }

    /// Notes whose title or text match typed text, for the command bar: the title, and a line around the match.
    pub(super) fn note_suggestions(&self, query: &str, limit: usize) -> Vec<(String, String, Option<String>)> {
        self.notes
            .search(query, limit)
            .into_iter()
            .map(|note| (note.id.clone(), note.display_title(), NotesStore::snippet(note, query)))
            .collect()
    }

    /// Saves an editor's text not saved yet, at once.
    fn save_editor(&mut self, editor: &Entity<NoteEditor>, cx: &mut Context<Self>) {
        let note_id = editor.read(cx).note_id.clone();
        if let Some((markdown, images)) = editor.update(cx, |editor, _| editor.take_unsaved()) {
            self.notes.update(&note_id, None, Some(&markdown), images);
        }
    }

    /// Saves every open editor's text, as at quit.
    pub(crate) fn save_notes(&mut self, cx: &mut Context<Self>) {
        let editors: Vec<Entity<NoteEditor>> =
            self.notes_state.editors.iter().map(|(_, editor, _)| editor.clone()).collect();
        for editor in editors {
            self.save_editor(&editor, cx);
        }
    }
}
