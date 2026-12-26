//! Closing one tab as a person does (Close Tab, a row's ×, Archive Tab): the page may ask to stay first, as a form
//! with unsaved changes does (`beforeunload`). The tab keeps its row until the page has gone; the engine gives up on
//! a page that does not answer. Tabs that leave many at once, by themselves or for an agent are not asked, nor are
//! pages of an engine that cannot ask.

use gpui::{Context, Window};

use super::BrowserWindow;
use crate::{engine::PageId, session::TabId};

pub(super) struct Asked {
    tab: TabId,
    /// The shell shows the page's question (Windows and Linux): another Close asks anew.
    asks: bool,
}

impl BrowserWindow {
    pub(super) fn close_tab_asking(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        let page = self.pages.get(tab).map(|live| live.page).filter(|_| self.crashes.code(tab).is_none());
        let Some(page) = page else { return self.close_tab_id(tab, window, cx) };
        // Its answer is on the way.
        if self.asked_closes.get(&page).is_some_and(|asked| !asked.asks) {
            return;
        }
        if !self.engine.close_asking(page) {
            return self.close_tab_id(tab, window, cx);
        }
        self.asked_closes.insert(page, Asked { tab: tab.to_owned(), asks: false });
    }

    pub(super) fn page_asks_before_closing(&mut self, page: PageId) {
        if let Some(asked) = self.asked_closes.get_mut(&page) {
            asked.asks = true;
        }
    }

    /// The page the person closed has gone, and its tab goes with it.
    pub(super) fn finish_asked_close(&mut self, page: PageId, window: &mut Window, cx: &mut Context<Self>) {
        let Some(asked) = self.asked_closes.remove(&page) else { return };
        if self.pages.get(&asked.tab).is_some_and(|live| live.page == page) {
            self.close_tab_id(&asked.tab, window, cx);
        }
    }
}
