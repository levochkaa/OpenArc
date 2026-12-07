//! What plugins (`crate::plugins`) do to the window's tabs, as the Mac app's `BrowserPlugins` asks its models:
//! `tabs.group` makes a Today folder of them, `tabs.move` moves them within their section.

use gpui::Context;

use super::BrowserWindow;
use crate::session::TabId;

impl BrowserWindow {
    /// `tabs.group`: a Today folder of the tabs in their Space, its id.
    pub(crate) fn plugin_group(&mut self, tabs: &[TabId], cx: &mut Context<Self>) -> Option<String> {
        let folder = self.session.create_today_folder(tabs)?;
        self.schedule_save(cx);
        cx.notify();
        Some(folder)
    }

    /// `tabs.move`: the tabs go to `index` among the other tabs of the first one's section (its Space's unpinned
    /// tabs), in their order.
    pub(crate) fn plugin_move(&mut self, tabs: &[TabId], index: usize, cx: &mut Context<Self>) -> bool {
        let Some(space) = tabs.first().and_then(|tab| self.session.tab(tab)).map(|tab| tab.space_id().to_owned())
        else {
            return false;
        };
        let others: Vec<TabId> =
            self.session.rows(&space).temporary.into_iter().filter(|tab| !tabs.contains(tab)).collect();
        let Some(target) = others.get(index).cloned() else { return false };
        let mut moved = false;
        for tab in tabs {
            moved |= self.session.move_tab_before(tab, &target);
        }
        if moved {
            self.schedule_save(cx);
            cx.notify();
        }
        moved
    }
}
