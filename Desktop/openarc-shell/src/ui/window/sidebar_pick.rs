//! Tabs picked together in the sidebar, as the AppKit sidebar's `selectedSidebarTabIDs`: Command-click adds a tab or
//! takes it out, Shift-click adds the rows from the anchor, a plain click starts over. The rules are the core's
//! (`openarc_core::sidebar_selection`); this keeps the window's pick and reads the rows the list shows. Picked rows
//! show the selection's fill at 0.82 of its strength; a drag from one carries them all, ⌘W archives them and New
//! Folder gathers them.

use gpui::{Context, Modifiers, Window};
use openarc_core::sidebar_selection::{
    self, CoreSidebarClick, CoreSidebarDragTabs, CoreSidebarPick, archive_tabs, folder_creation_tabs, pick_click,
};

use super::BrowserWindow;
use crate::session::{SidebarRow, TabId};

/// How much of the selection's fill a picked row that is not the one shown takes.
pub(super) const PICKED_FILL_SCALE: f32 = 0.82;

impl BrowserWindow {
    /// The selected Space's tab rows as the list shows them: its pinned rows unless the section is closed (a tab in
    /// a closed folder has none), then its other tabs.
    pub(super) fn pick_visible_rows(&self) -> Vec<TabId> {
        let space = self.session.selected_space();
        let rows = self.session.rows(&space.id);
        let mut ids: Vec<TabId> = if space.is_pinned_section_collapsed {
            Vec::new()
        } else {
            rows.pinned
                .into_iter()
                .filter_map(|row| match row {
                    SidebarRow::Tab { id, .. } => Some(id),
                    SidebarRow::Folder { .. } => None,
                })
                .collect()
        };
        ids.extend(rows.temporary);
        ids
    }

    /// Every pinned and other tab of the selected Space, shown or not.
    fn pick_listed(&self) -> Vec<TabId> {
        let space = self.session.selected_space().id.clone();
        let pinned = self.session.tabs().iter().filter(|tab| tab.is_pinned() && tab.space_id() == space);
        let mut ids: Vec<TabId> = pinned.map(|tab| tab.id().to_owned()).collect();
        ids.extend(self.session.rows(&space).temporary);
        ids
    }

    /// The pick keeps only tabs still in the selected Space's list, as the AppKit sidebar trims it on every change.
    pub(super) fn keep_pick(&mut self) {
        if self.sidebar_pick.tab_ids.is_empty() {
            // Only an anchor: it stays while its tab is a row of the selected Space, read without listing the rows.
            let space = self.session.selected_space().id.clone();
            let listed =
                |id: &String| self.session.tab(id).is_some_and(|tab| !tab.is_favorite() && tab.space_id() == space);
            if !self.sidebar_pick.anchor_id.as_ref().is_none_or(listed) {
                self.sidebar_pick.anchor_id = None;
            }
            return;
        }
        let kept = sidebar_selection::pick_kept(self.sidebar_pick.clone(), self.pick_listed());
        self.sidebar_pick = kept;
    }

    pub(super) fn is_picked(&self, tab: &str) -> bool {
        self.sidebar_pick.tab_ids.iter().any(|id| id == tab)
    }

    pub(super) fn clear_pick(&mut self) {
        self.sidebar_pick = CoreSidebarPick::default();
    }

    /// A click on a tab's row: with Command or Shift it changes the pick and returns true; a plain one starts the
    /// pick over from the tab and returns false, so the row goes on to show it.
    pub(super) fn pick_on_click(&mut self, tab: &str, modifiers: &Modifiers, cx: &mut Context<Self>) -> bool {
        let click = if modifiers.shift {
            CoreSidebarClick::Extend
        } else if modifiers.platform {
            CoreSidebarClick::Toggle
        } else {
            CoreSidebarClick::Plain
        };
        let favorite = self.session.tab(tab).is_some_and(|tab| tab.is_favorite());
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned()).filter(|_| !self.opens_new_tab());
        let result =
            pick_click(self.sidebar_pick.clone(), click, tab.to_owned(), favorite, shown, self.pick_visible_rows());
        self.sidebar_pick = result.pick;
        cx.notify();
        !result.shows_tab
    }

    /// What a drag from `tab`'s row carries: the pick when the tab is in it, else the tab (the pick then goes).
    pub(super) fn drag_tabs_of(&self, tab: &str) -> CoreSidebarDragTabs {
        sidebar_selection::drag_tabs(self.sidebar_pick.clone(), tab.to_owned(), Vec::new())
    }

    /// The tabs New Folder in `clicked`'s menu gathers: the pick, the tab shown and the clicked one; none for a
    /// Favorite.
    pub(super) fn picked_folder_tabs(&self, clicked: &str) -> Vec<TabId> {
        if self.session.tab(clicked).is_none_or(|tab| tab.is_favorite()) {
            return Vec::new();
        }
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        folder_creation_tabs(self.sidebar_pick.clone(), clicked.to_owned(), shown, self.pick_listed())
    }

    /// The tabs ⌘W archives: the pick of several, else the tab shown.
    pub(super) fn tabs_to_archive(&self) -> Vec<TabId> {
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        let open = self.session.tabs().iter().map(|tab| tab.id().to_owned()).collect();
        archive_tabs(self.sidebar_pick.clone(), shown, open)
    }

    /// ⌘W with several tabs picked archives them all and returns true.
    pub(super) fn archive_picked(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        let tabs = self.tabs_to_archive();
        if tabs.len() < 2 {
            return false;
        }
        // One Undo brings them all back.
        self.session.begin_undo_batch(crate::session::ARCHIVE_TAB);
        for tab in &tabs {
            self.close_tab_id(tab, window, cx);
        }
        self.session.end_undo_batch();
        // The pick keeps what is still listed, as AppKit's `sidebarMultiSelection` does: a pinned tab ⌘W only
        // unloads stays picked.
        self.keep_pick();
        cx.notify();
        true
    }
}
