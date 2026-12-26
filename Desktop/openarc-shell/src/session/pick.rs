//! Several sidebar tabs moved at once, as a drag of the tabs picked together moves them: one plan of the core for
//! all of them, so they land side by side in their sidebar order (`commitSidebarDrop` with the whole payload).

use std::collections::HashMap;

use openarc_core::sidebar::{
    CoreSidebarContainer, CoreSidebarDrop, CoreSidebarItem, CoreSidebarMovePlan, CoreSidebarTab, sidebar_move_plan,
};

use super::{Session, Tab, TabId};

impl Session {
    /// The core's plan for `tabs` going into `container` before `before` (last without), `primary` the one held.
    /// Each keeps its own Space unless the container has one; none when the drop is not possible or changes nothing,
    /// as for several tabs into the Favorites.
    fn tabs_plan(
        &self,
        primary: &str,
        tabs: &[TabId],
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> Option<CoreSidebarMovePlan> {
        let (_, placement, folder) = self.drop_placement(primary, &container)?;
        let mut changes_more = false;
        let mut moved = Vec::with_capacity(tabs.len());
        for id in tabs {
            let tab = self.tab(id)?;
            changes_more |= tab.record.placement != placement;
            moved.push(CoreSidebarTab {
                id: id.clone(),
                space_id: container.space_id.clone().unwrap_or_else(|| tab.space_id().to_owned()),
                placement,
                pinned_folder_id: folder.clone(),
                pinned_sibling_rank: tab.record.pinned_sibling_rank,
            });
        }
        let drop = CoreSidebarDrop {
            primary: CoreSidebarItem::Tab { id: primary.to_owned() },
            tab_ids: tabs.to_vec(),
            container,
            before_item: before,
        };
        sidebar_move_plan(self.layout(), drop, Some(moved), changes_more)
    }

    /// Whether a drag carrying `tabs`, held by `primary`, can let them go into `container` before `before`.
    pub fn can_drop_tabs_into(
        &self,
        primary: &str,
        tabs: &[TabId],
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> bool {
        match tabs {
            [] => false,
            [single] => self.can_drop_tab_into(single, container, before),
            _ => self.tabs_plan(primary, tabs, container, before).is_some(),
        }
    }

    /// A drag let `tabs` go into `container`, before `before` or last, as the core plans the drop. Returns whether
    /// they moved.
    pub fn drop_tabs_into(
        &mut self,
        primary: &str,
        tabs: &[TabId],
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> bool {
        if let [single] = tabs {
            return self.drop_tab_into(single, container, before);
        }
        self.recording(super::undo::MOVE, |session| session.drop_tabs_into_now(primary, tabs, container, before))
    }

    fn drop_tabs_into_now(
        &mut self,
        primary: &str,
        tabs: &[TabId],
        container: CoreSidebarContainer,
        before: Option<CoreSidebarItem>,
    ) -> bool {
        let Some(plan) = self.tabs_plan(primary, tabs, container, before) else { return false };
        for tab in tabs {
            self.note_sync_move(openarc_core::sync::model::CoreSyncEntityType::Tab, tab);
        }
        let mut remaining: HashMap<String, Tab> = self.tabs.drain(..).map(|tab| (tab.id().to_owned(), tab)).collect();
        for planned in plan.tabs {
            if let Some(mut tab) = remaining.remove(&planned.id) {
                // The page it comes back to follows the section, as for one tab.
                if tab.record.placement != planned.placement {
                    tab.record.pinned_url_string = openarc_core::pinned_url::pinned_url_after_move(
                        tab.record.placement,
                        tab.record.pinned_url_string.clone(),
                        tab.record.url_string.clone(),
                        planned.placement,
                    );
                }
                tab.record.placement = planned.placement;
                tab.record.space_id = Some(planned.space_id);
                tab.record.pinned_folder_id = planned.pinned_folder_id;
                tab.record.pinned_sibling_rank = planned.pinned_sibling_rank;
                self.tabs.push(tab);
            }
        }
        self.tabs.extend(remaining.into_values());
        for planned in plan.folders {
            if let Some(folder) = self.folders.iter_mut().find(|folder| folder.id == planned.id) {
                folder.parent_folder_id = planned.parent_folder_id;
                folder.pinned_sibling_rank = planned.pinned_sibling_rank;
            }
        }
        true
    }

    /// Several tabs let go on a Space's icon go to the top of their sections there in their order, as Move to takes
    /// each. Returns whether any moved.
    pub fn move_tabs_to_space(&mut self, tabs: &[TabId], space_id: &str) -> bool {
        // One Undo brings them all back.
        self.begin_undo_batch(super::undo::MOVE);
        let mut moved = false;
        for id in tabs.iter().rev() {
            moved |= self.move_tab_to_space(id, space_id);
        }
        self.end_undo_batch();
        moved
    }
}

#[cfg(test)]
mod tests {
    use openarc_core::sidebar::CoreSidebarSection;

    use super::*;

    #[test]
    fn several_tabs_land_together_in_their_order() {
        let mut session = Session::new(None);
        for url in ["https://a.example/", "https://b.example/", "https://c.example/", "https://d.example/"] {
            session.open_page_tab(url, true);
        }
        let space = session.selected_space().id.clone();
        let rows = session.selected_rows().temporary;
        let url = |session: &Session, id: &str| session.tab(id).unwrap().url().to_owned();
        let pinned = CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space.clone()),
            folder_id: None,
        };
        // The first and third rows, held by the third, become pinned in their order.
        let picked = vec![rows[0].clone(), rows[2].clone()];
        assert!(session.can_drop_tabs_into(&rows[2], &picked, pinned.clone(), None));
        assert!(session.drop_tabs_into(&rows[2], &picked, pinned.clone(), None));
        let pinned_rows: Vec<String> = session
            .sidebar_items(pinned)
            .into_iter()
            .map(|item| match item {
                CoreSidebarItem::Tab { id } => url(&session, &id),
                CoreSidebarItem::Folder { id } => id,
            })
            .collect();
        assert_eq!(pinned_rows, vec![url(&session, &rows[0]), url(&session, &rows[2])]);
        // Several tabs never become Favorites together.
        let app = CoreSidebarContainer { section: CoreSidebarSection::App, space_id: None, folder_id: None };
        assert!(!session.can_drop_tabs_into(&rows[1], &[rows[1].clone(), rows[3].clone()], app, None));
    }

    #[test]
    fn a_folder_moves_with_everything_in_it() {
        let mut session = Session::new(None);
        for url in ["https://a.example/", "https://b.example/", "https://c.example/"] {
            session.open_page_tab(url, true);
        }
        let space = session.selected_space().id.clone();
        let rows = session.selected_rows().temporary;
        let pinned = |folder: Option<&String>| CoreSidebarContainer {
            section: CoreSidebarSection::SpacePinned,
            space_id: Some(space.clone()),
            folder_id: folder.cloned(),
        };
        let tab = |id: &String| CoreSidebarItem::Tab { id: id.clone() };
        let folder = |id: &String| CoreSidebarItem::Folder { id: id.clone() };
        assert!(session.drop_tab_into(&rows[0], pinned(None), None));
        let outer = session.create_folder(std::slice::from_ref(&rows[1])).unwrap();
        let inner = session.create_folder(std::slice::from_ref(&rows[2])).unwrap();
        // Before the first pinned tab, then into the other folder, its own tab staying in it.
        assert!(session.drop_folder_into(&outer, pinned(None), Some(tab(&rows[0]))));
        assert_eq!(session.sidebar_items(pinned(None)).first(), Some(&folder(&outer)));
        assert!(session.drop_folder_into(&inner, pinned(Some(&outer)), Some(tab(&rows[1]))));
        assert_eq!(session.sidebar_items(pinned(Some(&outer))), vec![folder(&inner), tab(&rows[1])]);
        assert_eq!(session.folder_tabs(&inner), vec![rows[2].clone()]);
        // Never into itself or a folder in it, nor among Today's tabs, nor where it is.
        assert!(!session.can_drop_folder_into(&outer, pinned(Some(&inner)), None));
        let today = CoreSidebarContainer {
            section: CoreSidebarSection::Temporary,
            space_id: Some(space.clone()),
            folder_id: None,
        };
        assert!(!session.can_drop_folder_into(&outer, today, None));
        assert!(!session.can_drop_folder_into(&outer, pinned(None), Some(tab(&rows[0]))));
    }
}
