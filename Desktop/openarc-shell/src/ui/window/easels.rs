//! Easels in the window, as the Mac app's `BrowserChromeModel+Easels`: a tab at `openarc://easel/<id>` shows the
//! Easel's canvas in its page's place and loads no page; its row takes the Easel's title, and a rename of the row
//! renames the Easel. New Easel pins a tab at the end of the Space's pinned rows with the title ready to type.

use gpui::{AnyElement, AppContext as _, Context, Entity, Pixels, Subscription, Window, prelude::*};

use super::BrowserWindow;
use crate::ui::settings::ts;
use crate::{
    easels,
    engine::PageId,
    ui::easel_editor::{EaselEvent, EaselView, LinkPages},
};

/// The Easels the window shows, and their editors.
#[derive(Default)]
pub(super) struct EaselsState {
    /// The editors of the Easel tabs on screen, by tab, with the title the tab's row showed when the two were last
    /// matched.
    editors: Vec<(String, Entity<EaselView>, Subscription, Option<String>)>,
    /// Refreshes the live captures of the Easels on screen while any shows one.
    live_task: Option<gpui::Task<()>>,
    /// Live captures waiting for their page's picture, by Easel and object.
    refreshing: std::collections::HashSet<(String, String)>,
}

/// How often a live capture asks its page for a new picture (`easelLiveCaptureInterval`).
const LIVE_CAPTURE_INTERVAL: std::time::Duration = std::time::Duration::from_secs(5);

impl BrowserWindow {
    /// The Easel a tab shows, if it shows one, by its address now (`easelID(forTabID:)`): a pinned Easel's tab taken
    /// to a web page shows that page, back on its pinned Easel once it goes home.
    pub(super) fn easel_of_tab(&self, tab: &str) -> Option<String> {
        if self.is_spaceless() {
            return None;
        }
        easels::easel_id(self.session.tab(tab)?.url())
    }

    fn easel_tabs(&self, easel_id: &str) -> Vec<String> {
        let url = easels::url(easel_id);
        self.session
            .tabs()
            .iter()
            .filter(|tab| tab.url() == url || tab.record.pinned_url_string.as_deref() == Some(url.as_str()))
            .map(|tab| tab.id().to_owned())
            .collect()
    }

    /// New Easel: a pinned tab at the end of the current Space's pinned rows, shown, with its title ready to type.
    pub(super) fn new_easel(&mut self, _: &super::NewEasel, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_spaceless() {
            return;
        }
        if self.command_bar.is_some() {
            self.dismiss_command_bar(window, cx);
        }
        let document = easels::new_document(None);
        self.easels.borrow_mut().save(&document);
        self.open_easel_tab(&document.id, window, cx);
    }

    fn open_easel_tab(&mut self, easel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_library(cx);
        let title = self.easels.borrow_mut().document(easel_id).map(|document| easels::title(&document));
        let tab = self.session.open_pinned_tab_last(&easels::url(easel_id));
        if let Some(title) = title {
            // The Easel names its tab: no step of its own for Undo.
            self.session.set_user_title_now(&tab, &title);
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    /// Selects the Easel's tab, or pins a new one for it in the current Space.
    pub(super) fn open_easel(&mut self, easel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_spaceless() {
            return;
        }
        if self.easels.borrow_mut().document(easel_id).is_none() {
            return;
        }
        self.close_library(cx);
        match self.easel_tabs(easel_id).first().cloned() {
            Some(tab) => self.select_tab(&tab, window, cx),
            None => self.open_easel_tab(easel_id, window, cx),
        }
    }

    /// Remove Easel from Sidebar: its tab goes for good, pinned or not; the Easel stays in the Library.
    pub(super) fn remove_easel_tab(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        // Closing a pinned tab or a Favorite keeps its row.
        self.unload_page(tab);
        if self.session.remove_tab(tab) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    /// Delete Easel: the drawing and every tab that shows it.
    pub(super) fn delete_easel(&mut self, easel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_spaceless() {
            return;
        }
        for tab in self.easel_tabs(easel_id) {
            self.remove_easel_tab(&tab, window, cx);
        }
        self.easels.borrow_mut().delete(easel_id);
        cx.notify();
    }

    /// Delete Easel asks first: the drawing cannot come back.
    pub(super) fn confirm_delete_easel(&mut self, easel_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let easel_id = easel_id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let question = openarc_native::Confirmation {
                title: ts("browser.easel.delete_title"),
                message: ts("browser.easel.delete_message"),
                confirm: ts("browser.easel.delete_confirm"),
                cancel: ts("browser.action.cancel"),
                suppression: None,
            };
            if crate::ui::dialogs::confirm_removal(cx, &question, "trash").await.0 {
                this.update_in(cx, |this, window, cx| this.delete_easel(&easel_id, window, cx)).ok();
            }
        })
        .detach();
    }

    /// Window ▸ View Easels…: the Library's Easels.
    pub(super) fn view_easels(&mut self, _: &super::ViewEasels, window: &mut Window, cx: &mut Context<Self>) {
        self.open_library(super::library::LibrarySection::Easels, window, cx);
        cx.notify();
    }

    /// Makes the editors of the Easel tabs on screen and lets those of tabs that left go.
    pub(super) fn sync_easel_editors(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut wanted: Vec<(String, String)> = Vec::new();
        if let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            for tab in self.session.shown_split_panes(&shown) {
                if let Some(easel) = self.easel_of_tab(&tab) {
                    wanted.push((tab, easel));
                }
            }
        }
        let mut kept = Vec::new();
        for entry in std::mem::take(&mut self.easels_state.editors) {
            let (tab, editor) = (&entry.0, &entry.1);
            if wanted.iter().any(|(wanted_tab, easel)| wanted_tab == tab && *easel == editor.read(cx).easel_id) {
                kept.push(entry);
            } else {
                // Text being typed stays; live link cards' pages close.
                let closing = editor.update(cx, |editor, cx| {
                    editor.finish_typing(cx);
                    editor.release_pages()
                });
                self.closing.extend(closing);
            }
        }
        self.easels_state.editors = kept;
        for (tab, easel_id) in wanted {
            if self.easels_state.editors.iter().any(|(existing, _, _, _)| *existing == tab) {
                continue;
            }
            let store = self.easels.clone();
            // Live link cards open their pages in the profile of the Easel's Space.
            let profile = self
                .session
                .tab(&tab)
                .filter(|row| !row.is_favorite())
                .and_then(|row| self.session.space_profile(row.space_id()));
            let pages = LinkPages {
                engine: self.engine.clone(),
                profile_path: crate::profiles::path(profile.as_deref()),
                reserve: super::reserve_shortcuts,
            };
            let editor = cx.new(|cx| {
                let mut editor = EaselView::new(easel_id.clone(), store, cx);
                editor.set_pages(pages, cx);
                editor
            });
            let event_tab = tab.clone();
            let subscription = cx.subscribe_in(&editor, window, move |this, editor, event, window, cx| {
                this.easel_event(&event_tab, editor, event, window, cx)
            });
            self.easels_state.editors.push((tab.clone(), editor.clone(), subscription, None));
            // The Easel shown takes the keyboard; a new one's title waits selected for typing.
            if self.session.shown_tab().is_some_and(|shown| shown.id() == tab) && self.command_bar.is_none() {
                editor.update(cx, |editor, cx| editor.focus(window, cx));
            }
        }
        self.sync_easel_titles(window, cx);
        self.update_live_captures(cx);
    }

    /// The Easels on screen with a live capture refresh them now and every 5 s, as the Mac app's `BrowserEaselView`
    /// keeps its timer while it shows one.
    fn update_live_captures(&mut self, cx: &mut Context<Self>) {
        if self.shown_live_captures(cx).is_empty() {
            self.easels_state.live_task = None;
            return;
        }
        if self.easels_state.live_task.is_some() {
            return;
        }
        self.refresh_live_captures(cx);
        self.easels_state.live_task = Some(cx.spawn(async move |this, cx| {
            loop {
                cx.background_executor().timer(LIVE_CAPTURE_INTERVAL).await;
                let going = this
                    .update(cx, |this, cx| {
                        let shows = !this.shown_live_captures(cx).is_empty();
                        if shows {
                            this.refresh_live_captures(cx);
                        }
                        shows
                    })
                    .unwrap_or(false);
                if !going {
                    break;
                }
            }
        }));
    }

    /// The live captures of the Easels on screen: each one's Easel and object, and the capture.
    fn shown_live_captures(&self, cx: &Context<Self>) -> Vec<(String, String, openarc_core::easels::CoreEaselCapture)> {
        let mut captures = Vec::new();
        for (_, editor, _, _) in &self.easels_state.editors {
            let easel_id = editor.read(cx).easel_id.clone();
            let Some(document) = self.easels.borrow_mut().document(&easel_id) else { continue };
            for object in &document.objects {
                if let openarc_core::easels::CoreEaselContent::Capture { capture } = &object.content
                    && capture.is_live
                {
                    captures.push((easel_id.clone(), object.id.clone(), capture.clone()));
                }
            }
        }
        captures
    }

    /// Asks each live capture's page for a new picture of its part, when that page is open in this window, as the
    /// Mac app's `refreshLiveCapture`; the picture replaces the capture's file and the canvas draws it.
    fn refresh_live_captures(&mut self, cx: &mut Context<Self>) {
        for (easel_id, object_id, capture) in self.shown_live_captures(cx) {
            let key = (easel_id.clone(), object_id);
            if self.easels_state.refreshing.contains(&key) {
                continue;
            }
            let page = self
                .session
                .tabs()
                .iter()
                .filter(|tab| tab.url() == capture.url_string)
                .find_map(|tab| self.pages.get(tab.id()).map(|live| live.page));
            let Some(page) = page else { continue };
            self.easels_state.refreshing.insert(key.clone());
            let region = capture.region;
            let fraction = [region.x, region.y, region.width, region.height];
            // The engine may answer at once, inside this update: the answer waits for the next turn.
            let (sender, receiver) = async_channel::bounded(1);
            self.engine.capture_region(
                page,
                fraction,
                Box::new(move |png| {
                    sender.try_send(png).ok();
                }),
            );
            let file_name = capture.file_name.clone();
            cx.spawn(async move |this, cx| {
                let png = receiver.recv().await.ok().flatten();
                this.update(cx, |this, cx| {
                    this.easels_state.refreshing.remove(&key);
                    let Some(png) = png.filter(|png| crate::ui::favicons::decode(png).is_some()) else { return };
                    this.easels.borrow_mut().write_image(png, &file_name, &key.0);
                    this.reload_easel_editors(&key.0, cx);
                })
                .ok();
            })
            .detach();
        }
    }

    fn easel_event(
        &mut self,
        tab: &str,
        editor: &Entity<EaselView>,
        event: &EaselEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        match event {
            EaselEvent::Changed => {
                self.sync_easel_titles(window, cx);
                // Another editor of the same Easel, as in a Split View, shows the change.
                let easel = editor.read(cx).easel_id.clone();
                for (_, other, _, _) in &self.easels_state.editors {
                    if other != editor && other.read(cx).easel_id == easel {
                        other.update(cx, |other, cx| other.reload(cx));
                    }
                }
            }
            EaselEvent::OpenPage(url) => {
                if !url.starts_with("http") {
                    return;
                }
                // Beside the Easel in a Split View where one fits, else in a new tab.
                let page = self.session.open_tab_at_top(url);
                if !self.session.can_open_in_split(&page, tab) || self.session.open_in_split(&page, tab).is_none() {
                    self.select_tab(&page, window, cx);
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            EaselEvent::ShareLink(easel) => {
                let easel = easel.clone();
                self.share(crate::share::ShareKind::Easel, &easel, window, cx);
            }
            EaselEvent::OpenLink(url) => {
                // A link card's page or a text's link, in a new tab.
                self.session.open_tab(url);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            EaselEvent::Capture => {
                // Part of the page beside the Easel, outlined, joins it; without a page beside it, a split opens
                // with the command bar to pick one, as the Mac app does.
                let easel = editor.read(cx).easel_id.clone();
                let easel_url = easels::url(&easel);
                let beside = self
                    .session
                    .shown_split_panes(tab)
                    .into_iter()
                    .find(|pane| self.session.tab(pane).is_some_and(|pane| pane.url() != easel_url));
                match beside {
                    Some(page) if self.pages.contains_key(&page) => self.begin_easel_capture(easel, &page, window, cx),
                    _ => {
                        self.pending_split_anchor = Some(tab.to_owned());
                        window.dispatch_action(Box::new(super::NewTab), cx);
                    }
                }
            }
        }
        cx.notify();
    }

    /// Every editor of the Easel shows it again, after a change made outside them.
    pub(super) fn reload_easel_editors(&self, easel_id: &str, cx: &mut Context<Self>) {
        for (_, editor, _, _) in &self.easels_state.editors {
            if editor.read(cx).easel_id == easel_id {
                editor.update(cx, |editor, cx| editor.reload(cx));
            }
        }
    }

    /// The sidebar row follows the Easel's title, and the title follows a rename of the row: whichever changed since
    /// they were last matched wins.
    pub(super) fn sync_easel_titles(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let mut changed = false;
        for index in 0..self.easels_state.editors.len() {
            let (tab, editor, _, synced) = &self.easels_state.editors[index];
            let Some(title) = editor.read(cx).title() else { continue };
            let Some(row) = self.session.tab(tab) else { continue };
            let row_title = row.record.user_title_override.clone();
            let (tab, editor, synced) = (tab.clone(), editor.clone(), synced.clone());
            if let Some(row_title) =
                row_title.filter(|row_title| *row_title != title && Some(row_title) != synced.as_ref())
            {
                self.easels_state.editors[index].3 = Some(row_title.clone());
                editor.update(cx, |editor, cx| editor.set_title(&row_title, window, cx));
                continue;
            }
            self.easels_state.editors[index].3 = Some(title.clone());
            if self.session.tab(&tab).and_then(|row| row.record.user_title_override.as_deref()) != Some(title.as_str())
            {
                changed |= self.session.set_user_title_now(&tab, &title);
            }
        }
        if changed {
            self.schedule_save(cx);
            cx.notify();
        }
    }

    /// The engine made or closed a page: a live link card's is the Easel's to place or let go.
    pub(super) fn easel_page_event(&mut self, page: PageId, closed: bool, cx: &mut Context<Self>) {
        for (_, editor, _, _) in &self.easels_state.editors {
            editor.update(cx, |editor, _| if closed { editor.page_closed(page) } else { editor.page_created(page) });
        }
    }

    pub(super) fn easel_editor(&self, tab: &str) -> Option<Entity<EaselView>> {
        self.easels_state.editors.iter().find(|(id, _, _, _)| id == tab).map(|(_, editor, _, _)| editor.clone())
    }

    /// Puts the keyboard in the shown tab's Easel; false when it shows none.
    pub(super) fn focus_shown_easel(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let Some(shown) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return false };
        let Some(editor) = self.easel_editor(&shown) else { return false };
        editor.update(cx, |editor, cx| {
            if !editor.contains_focus(window) {
                editor.focus(window, cx);
            }
        });
        true
    }

    /// The Easel's canvas in a tab's page area of this size, for an Easel tab.
    pub(super) fn easel_element(
        &self,
        tab: &str,
        size: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let editor = self.easel_editor(tab)?;
        let rounded = !self.windows.fills_screen;
        editor.update(cx, |editor, cx| {
            if editor.size != size || editor.rounded != rounded {
                editor.size = size;
                editor.rounded = rounded;
                cx.notify();
            }
        });
        Some(self.tab_previews.drawn(tab, editor.into_any_element()))
    }

    /// Keeps the text being typed in every Easel on screen, as at quit.
    pub(crate) fn save_easels(&mut self, cx: &mut Context<Self>) {
        let editors: Vec<Entity<EaselView>> = self.easels_state.editors.iter().map(|entry| entry.1.clone()).collect();
        for editor in editors {
            editor.update(cx, |editor, cx| editor.finish_typing(cx));
        }
    }

    /// A window closing with an Easel still on screen never switches away from its editor.
    pub(super) fn close_easel_pages(&mut self, cx: &mut gpui::App) {
        for (_, editor, _, _) in self.easels_state.editors.drain(..) {
            self.closing.extend(editor.update(cx, |editor, _| editor.release_pages()));
        }
    }

    /// The Library's Easels: each one's id and title, the latest changed first, matching the search.
    pub(super) fn library_easels(&self, query: &str) -> Vec<(String, String)> {
        self.easels
            .borrow_mut()
            .all_documents()
            .iter()
            .map(|document| (document.id.clone(), easels::title(document)))
            .filter(|(_, title)| query.is_empty() || title.to_lowercase().contains(query))
            .collect()
    }
}
