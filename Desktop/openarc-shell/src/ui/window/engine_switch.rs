//! A window's tabs move to the engine pages open on after a switch (docs/engine-switching.md), as the Mac app's
//! `moveTabsToActiveEngine` moves them.

use gpui::{Context, Window};

use super::BrowserWindow;

impl BrowserWindow {
    /// Each tab whose page another engine draws gets a page on the active one at its address: the old page closes, and
    /// the new one loads shown or in the background as the old one was. Tabs without a page get one when they wake.
    pub(crate) fn move_pages_to_active_engine(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(engines) = crate::engine::engines() else { return };
        let target = engines.kind_for_new_page(self.windows.incognito);
        let moving: Vec<String> = self
            .pages
            .iter()
            .filter(|(_, live)| engines.kind_of(live.page) != target)
            .map(|(tab, _)| tab.clone())
            .collect();
        if moving.is_empty() {
            return;
        }
        log::info!("moving {} tabs to {}", moving.len(), target.key());
        for tab in &moving {
            self.unload_page(tab);
        }
        for tab in &moving {
            self.load_page(tab, true, window, cx);
        }
        self.show_current_tab(window, cx);
    }
}
