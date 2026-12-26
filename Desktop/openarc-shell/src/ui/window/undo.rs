//! Edit ▸ Undo and Redo of the person's tab actions, as the Mac app's `BrowserUndoCommandTarget` routes them: a page
//! field typed in after the latest step undoes its own typing; otherwise the window undoes its browser steps
//! (`session/undo.rs` keeps them), naming them in the menu ("Undo Archive Tab"). The shell's editors with the
//! keyboard undo their own first.

use std::{cell::Cell, collections::HashMap};

use gpui::{Context, Focusable as _, InteractiveElement as _, Window};

use super::BrowserWindow;
use crate::clock::Instant;
use crate::{
    session::{Session, UndoStep},
    ui::{settings::strings::t, small_window::PanelRestore, text_services},
};

thread_local! {
    /// When a key was last typed into a page (or another view that is not GPUI's).
    static PAGE_TYPED_AT: Cell<Option<Instant>> = const { Cell::new(None) };
    /// The steps' names in the app's language, kept for the menus' titles.
    static NAMES: std::cell::RefCell<HashMap<&'static str, &'static str>> = std::cell::RefCell::new(HashMap::new());
}

/// Starts noting typing in pages, once for the app.
fn watch_page_typing() {
    thread_local!(static WATCHING: Cell<bool> = const { Cell::new(false) });
    if !WATCHING.with(|watching| watching.replace(true)) {
        openarc_native::commands::watch_page_typing(|| PAGE_TYPED_AT.with(|typed| typed.set(Some(Instant::now()))));
    }
}

fn localized(key: &'static str) -> &'static str {
    NAMES.with(|names| *names.borrow_mut().entry(key).or_insert_with(|| Box::leak(t(key).into_boxed_str())))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum UndoTarget {
    Browser,
    GtkEditor,
}

fn unhandled_undo_target(gtk: bool, focus: Option<&str>) -> Option<UndoTarget> {
    match focus {
        Some("page") => Some(UndoTarget::Browser),
        Some("editor") if gtk => Some(UndoTarget::GtkEditor),
        _ => None,
    }
}

impl BrowserWindow {
    /// On Windows and Linux an editor can return Ctrl+Z after exhausting its
    /// history. Let only an ordinary page with no editor or frame focused fall
    /// through. A delayed answer must never undo a newer browser action.
    pub(super) fn unhandled_page_undo(
        &mut self,
        page: crate::engine::PageId,
        redo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        // A bare GtkWindow doesn't have a menu accelerator for WebKit's Undo
        // and Redo editing commands. It can return the key even over a field.
        let gtk = cfg!(target_os = "linux") && self.engine.page_engine_name(page) == "webkit";
        if self.shown_page() != Some(page)
            || self.command_bar.is_some()
            || (!gtk && self.session.undo_name(redo).is_none())
        {
            return;
        }
        let changed = self.session.undo_changed_at();
        let focused = window.focused(cx);
        let (sender, receiver) = async_channel::bounded(1);
        self.engine.evaluate(
            page,
            r#"(() => {
                const e = document.activeElement;
                return document.designMode !== 'on' && e && !e.isContentEditable &&
                    (e === document.body || e === document.documentElement || e.matches('a[href], button'))
                    ? 'page' : 'editor';
            })()"#,
            Box::new(move |result| {
                sender.try_send(result).ok();
            }),
        );
        cx.spawn_in(window, async move |this, cx| {
            let result = receiver.recv().await.ok().flatten();
            let Some(target) = unhandled_undo_target(gtk, result.as_deref()) else { return };
            this.update_in(cx, |this, window, cx| {
                if this.shown_page() == Some(page)
                    && this.command_bar.is_none()
                    && this.session.undo_changed_at() == changed
                    && window.focused(cx) == focused
                {
                    match target {
                        UndoTarget::Browser => this.undo_browser_step(redo, window, cx),
                        UndoTarget::GtkEditor => {
                            this.engine.send_action(page, if redo { "redo:" } else { "undo:" });
                        }
                    }
                }
            })
            .ok();
        })
        .detach();
    }

    /// The page with the keyboard was typed in after the latest step, so it undoes its own typing.
    fn page_typed_since_step(&self, window: &Window, cx: &gpui::App) -> bool {
        let page_has_keyboard = self
            .session
            .shown_tab()
            .and_then(|tab| self.pages.get(tab.id()))
            .is_some_and(|live| live.surface.focus_handle(cx).is_focused(window));
        let typed = PAGE_TYPED_AT.with(Cell::get);
        page_has_keyboard
            && typed.is_some_and(|typed| self.session.undo_changed_at().is_none_or(|changed| typed > changed))
    }

    /// Edit's Undo and Redo for this window when no editor of the shell has the keyboard: the browser steps by
    /// name, unless the page with the keyboard was typed in after the latest one or there is none, when the page
    /// takes them.
    pub(super) fn show_browser_undo(&self, editor_has_keyboard: bool, window: &Window, cx: &gpui::App) {
        watch_page_typing();
        if editor_has_keyboard {
            text_services::set_browser_undo_route(false, false, cx);
            return;
        }
        let page = self.page_typed_since_step(window, cx);
        let undo = self.session.undo_name(false).filter(|_| !page).map(localized);
        let redo = self.session.undo_name(true).filter(|_| !page).map(localized);
        text_services::set_undo_names(undo, redo, cx);
        text_services::set_browser_undo_route(undo.is_some(), redo.is_some(), cx);
    }

    /// Undo (or Redo) the latest browser step.
    pub(super) fn browser_undo(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        // The page took the keyboard and was typed in since the menu was set: its own typing goes back.
        if self.page_typed_since_step(window, cx) {
            if let Some(page) = self.shown_page_id() {
                self.engine.send_action(page, if redo { "redo:" } else { "undo:" });
            }
            return;
        }
        self.undo_browser_step(redo, window, cx);
    }

    /// An explicit command bar row names a browser step even when the page has an editable selection.
    pub(super) fn undo_browser_step(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        let Some(entry) = self.session.take_undo(redo) else { return };
        if let UndoStep::RestoreGroup { archive_id: Some(id), .. } = &entry.step
            && let Some(store) = self.storage.as_ref().and_then(|storage| storage.core_store())
            && matches!(store.load_archive_entry(id.clone()), Ok(None))
        {
            // Restore or Clear already consumed the entry. Do not block earlier actions.
            self.session.finish_undo(redo, &entry, None);
            cx.notify();
            return;
        }
        let inverse = self.perform_undo_step(entry.step.clone(), window, cx);
        if inverse.is_none() && matches!(&entry.step, UndoStep::RestoreGroup { .. } | UndoStep::DeleteGroup { .. }) {
            self.session.retry_container_undo(redo, entry);
            cx.notify();
            return;
        }
        if let Some(UndoStep::Close { tab, archives: true }) = &inverse
            && let Some(restored) = self.session.tab(tab)
            && restored.space_id() != self.session.selected_space().id
            && let Some(space) = self.session.spaces().iter().find(|space| space.id == restored.space_id())
        {
            self.show_action_note(
                crate::ui::settings::tf("browser.toast.restored_tab_to", &[&space.title]),
                t("browser.toast.go_to_space"),
                super::page_note::NoteAction::GoToSpace { space: space.id.clone(), tab: tab.clone() },
                cx,
            );
        }
        self.session.finish_undo(redo, &entry, inverse);
        // A restored Peek already selected and saved its owner before opening the panel.
        // A stale card leaves the current page and its keyboard focus alone.
        if !matches!(entry.step, UndoStep::ReopenSmallWindow { .. } | UndoStep::ReopenPeek { .. }) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
        cx.notify();
    }

    /// Performs a step; its inverse, for the other stack.
    fn perform_undo_step(&mut self, step: UndoStep, window: &mut Window, cx: &mut Context<Self>) -> Option<UndoStep> {
        match step {
            UndoStep::RemoveEmptySpace { space, previous } => {
                let leaving = self.session.selected_space().id.clone();
                if self.session.undo_space_creation(&space, &previous) {
                    self.space_selected(leaving, window, cx);
                }
                None
            }
            UndoStep::Close { tab, archives } => {
                self.session.tab(&tab)?;
                if archives {
                    self.close_tab_id(&tab, window, cx);
                } else {
                    self.remove_tab_with_undo(&tab, window, cx);
                }
                self.session.take_closed_while_applying().map(UndoStep::Reopen)
            }
            UndoStep::Reopen(closed) => {
                if closed.archive_id.is_some() {
                    super::windows::archive_edited(cx);
                }
                let id = match self.session.reopen_closed(self.storage.as_deref(), &closed) {
                    Ok(id) => id?,
                    Err(error) => {
                        log::error!("bringing the closed tab back failed: {error:#}");
                        return None;
                    }
                };
                Some(UndoStep::Close { tab: id, archives: closed.archive_id.is_some() })
            }
            UndoStep::Arrange { target, changed } => {
                let before = self.session.tab_profiles();
                let inverse = self.session.apply_arrangement_and_invert(target, changed);
                self.unload_changed_profiles(&before);
                Some(inverse)
            }
            UndoStep::ReopenPeek { tab, directory, url } => {
                // Never steal the tab back from another window or replace a newer card on it.
                let source = self.pages.get(&tab)?.page;
                if self.session.tab_profile(self.session.tab(&tab)?) == directory && self.peek_page(&tab).is_none() {
                    self.restore_peek(&tab, source, url, window, cx);
                }
                None
            }
            UndoStep::ReopenSmallWindow { archive_id, profile } => {
                self.restore_panel(&archive_id, &profile, cx);
                None
            }
            UndoStep::RestoreGroup { group, archive_id } => {
                let id = self.restore_container(&group, archive_id.as_deref(), window, cx)?;
                Some(UndoStep::DeleteGroup { kind: group.kind, id })
            }
            UndoStep::DeleteGroup { kind, id } => {
                let (group, archive_id) = self.delete_container_to_archive(kind, &id, false, window, cx)?;
                Some(UndoStep::RestoreGroup { group: Box::new(group), archive_id })
            }
            UndoStep::Steps(steps) => UndoStep::perform_batch(steps, |step| self.perform_undo_step(step, window, cx)),
        }
    }

    /// False means that this step expired and the command can try an earlier close.
    pub(super) fn restore_last_closed_panel(&mut self, cx: &mut Context<Self>) -> bool {
        let Some((id, profile)) = self.session.closed_panel() else { return true };
        let result = self.restore_panel(id, profile, cx);
        let handled = finish_panel_restore(&mut self.session, result);
        cx.notify();
        handled
    }

    fn restore_panel(&self, id: &str, profile: &str, cx: &mut Context<Self>) -> PanelRestore {
        let Some(store) = self.archive_store() else { return PanelRestore::Stale };
        let entry = match store.load_archive_entry(id.to_owned()) {
            Ok(Some(entry)) => entry,
            Ok(None) => return PanelRestore::Stale, // Archive or Clear consumed it.
            Err(_) => return PanelRestore::Retry,
        };
        let Some(space_id) = entry.tab.space_id else { return PanelRestore::Stale };
        if entry.group.is_some() || !self.session.spaces().iter().any(|space| space.id == space_id) {
            return PanelRestore::Stale;
        }
        let source = crate::ui::small_window_source::SmallWindowSource::Browser {
            owner: cx.entity_id(),
            storage: self.storage.clone(),
            space_id,
            profile: profile.to_owned(),
        };
        crate::ui::small_window::reopen_from_archive(source, entry.tab.url_string, id, cx)
    }

    /// The actions of this file, on the window's root: the shell's editors with the keyboard take them first.
    pub(super) fn undo_actions(root: gpui::Stateful<gpui::Div>, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        root.on_action(cx.listener(|this, _: &text_services::Undo, window, cx| this.browser_undo(false, window, cx)))
            .on_action(cx.listener(|this, _: &text_services::Redo, window, cx| this.browser_undo(true, window, cx)))
    }
}

fn finish_panel_restore(session: &mut Session, result: PanelRestore) -> bool {
    if result != PanelRestore::Retry
        && let Some(entry) = session.take_undo(false)
    {
        session.finish_undo(false, &entry, None);
    }
    result != PanelRestore::Stale
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn unhandled_editor_undo_never_falls_through_to_closed_tabs() {
        for gtk in [false, true] {
            assert_eq!(unhandled_undo_target(gtk, Some("page")), Some(UndoTarget::Browser));
            assert_eq!(unhandled_undo_target(gtk, None), None);
            assert_eq!(unhandled_undo_target(gtk, Some("")), None);
        }
        assert_eq!(unhandled_undo_target(false, Some("editor")), None);
        assert_eq!(unhandled_undo_target(true, Some("editor")), Some(UndoTarget::GtkEditor));
    }

    #[test]
    fn an_expired_panel_yields_to_an_earlier_close_but_a_failed_write_can_retry() {
        let mut session = Session::new(None);
        session.record_small_window_closed("first".into(), "Default".into());
        session.record_small_window_closed("second".into(), "Profile 1".into());
        assert!(finish_panel_restore(&mut session, PanelRestore::Retry));
        assert_eq!(session.closed_panel(), Some(("second", "Profile 1")));
        assert!(!finish_panel_restore(&mut session, PanelRestore::Stale));
        assert_eq!(session.closed_panel(), Some(("first", "Default")));
        assert!(finish_panel_restore(&mut session, PanelRestore::Opened));
        assert!(session.undo_name(false).is_none());
    }
}
