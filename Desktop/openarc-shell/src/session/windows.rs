//! Several windows of one profile: each window keeps a session of its own with the same Spaces, folders and tabs,
//! and follows what another window changes, as the Mac app's windows follow each other's saved session
//! (`BrowserProfileWindowGroup`). Which Space and tab a window shows stays its own.

use std::collections::HashMap;

use openarc_core::{sync::model::CoreSessionSnapshot, today_groups::CoreTodayGroup};

use super::{Session, Tab, TabId};

impl Session {
    /// A window opened beside another shows no tab at first: the tabs' pages are in the other window until one is
    /// picked here, as the Mac app's additional window restores every tab without its page.
    pub fn show_nothing(&mut self) {
        self.shown.clear();
        self.selection_history.clear();
    }

    /// The tab the selected Space shows next when the one shown here went: the core's choice for the Space.
    pub fn next_shown_tab(&self) -> Option<TabId> {
        self.tab_list().space_shown_tab(self.selected_space.clone(), None, Vec::new())
    }

    /// Takes the Spaces, folders and tabs another window of the profile now has. What this window shows stays,
    /// unless it is gone; tabs keep what their pages here last reported.
    pub fn follow_peer(&mut self, snapshot: CoreSessionSnapshot, today_groups: Vec<CoreTodayGroup>) {
        let reported: HashMap<TabId, (bool, bool, bool)> = self
            .tabs
            .iter()
            .map(|tab| (tab.id().to_owned(), (tab.loading, tab.can_go_back, tab.can_go_forward)))
            .collect();
        if let Some(spaces) = snapshot.spaces.filter(|spaces| !spaces.is_empty()) {
            self.spaces = spaces;
        }
        self.folders = snapshot.pinned_tab_folders.unwrap_or_default();
        self.split_groups = snapshot.split_groups;
        self.tabs = snapshot
            .tabs
            .into_iter()
            .filter(|record| record.id.as_deref().is_some_and(|id| !id.is_empty()))
            .map(|record| {
                let (loading, can_go_back, can_go_forward) =
                    record.id.as_deref().and_then(|id| reported.get(id)).copied().unwrap_or_default();
                Tab { record, loading, can_go_back, can_go_forward }
            })
            .collect();
        if !self.spaces.iter().any(|space| space.id == self.selected_space) {
            self.selected_space = self.spaces[0].id.clone();
        }
        let spaces: Vec<String> = self.spaces.iter().map(|space| space.id.clone()).collect();
        let tabs: std::collections::HashSet<TabId> = self.tabs.iter().map(|tab| tab.id().to_owned()).collect();
        self.shown.retain(|space, tab| spaces.contains(space) && tabs.contains(tab));
        self.selection_history.retain(|tab| tabs.contains(tab));
        self.unloaded.retain(|tab| tabs.contains(tab));
        self.set_today_groups(today_groups);
    }
}

#[cfg(test)]
mod tests {
    use openarc_core::sync::model::{CoreTabPlacement, CoreTabSnapshot};

    use super::*;

    fn tab(id: &str, url: &str) -> CoreTabSnapshot {
        CoreTabSnapshot {
            id: Some(id.to_owned()),
            url_string: url.to_owned(),
            pinned_url_string: None,
            user_title_override: None,
            placement: CoreTabPlacement::Temporary,
            space_id: Some(openarc_core::sync::model::DEFAULT_SPACE_ID.to_owned()),
            pinned_folder_id: None,
            pinned_sibling_rank: None,
            last_activity_timestamp: Some(1.),
            page_title: None,
            system_image_name: None,
        }
    }

    fn session(tabs: Vec<CoreTabSnapshot>) -> Session {
        let mut session = Session::new(Some(CoreSessionSnapshot { tabs, ..Default::default() }));
        let space = session.spaces[0].clone();
        session.spaces = vec![space];
        session
    }

    #[test]
    fn a_new_window_shows_no_tab() {
        let mut session = session(vec![tab("a", "https://a.test/"), tab("b", "https://b.test/")]);
        session.select_tab("a");
        session.show_nothing();
        assert!(session.shown_tab().is_none());
    }

    #[test]
    fn following_a_peer_keeps_what_this_window_shows() {
        let mut main = session(vec![tab("a", "https://a.test/"), tab("b", "https://b.test/")]);
        let mut other = session(vec![tab("a", "https://a.test/"), tab("b", "https://b.test/")]);
        other.select_tab("b");
        other.set_loading("b", true, true, false);
        main.select_tab("a");
        main.open_tab("https://c.test/");
        other.follow_peer(main.snapshot(), Vec::new());
        assert_eq!(other.shown_tab().map(Tab::id), Some("b"));
        assert_eq!(other.tabs().len(), 3);
        let b = other.tab("b").unwrap();
        assert!(b.loading && b.can_go_back);
    }

    #[test]
    fn a_tab_another_window_closed_leaves_this_one() {
        let mut main = session(vec![tab("a", "https://a.test/"), tab("b", "https://b.test/")]);
        let mut other = session(vec![tab("a", "https://a.test/"), tab("b", "https://b.test/")]);
        other.select_tab("b");
        main.close_tab("b");
        other.follow_peer(main.snapshot(), Vec::new());
        assert!(other.tab("b").is_none());
        assert!(other.shown_tab().is_none());
    }
}
