//! Today groups: Today tabs held together under a heading, as Tidy Tabs makes them, or in a folder that opens and
//! closes, as New Folder on a Today tab makes it. The rules and the stored format are the Rust core's
//! (`today_groups`), as the Mac app's `BrowserChromeModel+TodayGroups` uses them; groups keep tabs by their sync
//! identities, which are the shell's tab ids.

use openarc_core::{
    sidebar::{CoreSidebarContainer, CoreSidebarSection},
    sync::model::CoreTabPlacement,
    today_groups::{
        CoreTidyGroup, CoreTodayGroup, CoreTodayGroupEdit, CoreTodaySpace, CoreTodayTab, folder_created, groups_pruned,
        groups_regrouped, groups_tidied, tab_moved_to_folder, tab_removed_from_group,
    },
};

use super::{Session, TabId, default_folder_title, new_id};

/// Tidy Tabs' Undo name (`BrowserStrings.maxTidyTabs`).
pub const TIDY_TABS: &str = "browser.max.tidy_tabs";

/// A Today folder's row id in the sidebar, apart from a pinned folder's.
pub const TODAY_FOLDER_PREFIX: &str = "today:";

/// The Agents heading exists only in the sidebar. It has no stored group.
pub const AGENTS_HEADING: &str = "agent";

/// A row of a Space's Today, as the Mac app lists them: a group's heading or folder before its first tab, and the
/// tabs, those in a folder indented.
#[derive(Clone, Debug, PartialEq)]
pub enum TodayRow {
    Tab {
        id: TabId,
        indent: usize,
    },
    Folder {
        id: String,
        title: String,
        expanded: bool,
    },
    /// A Tidy Tabs heading; `run` counts the group's earlier runs, so each run's heading has an id of its own.
    Heading {
        id: String,
        title: String,
        run: usize,
    },
}

impl Session {
    pub fn today_groups(&self) -> &[CoreTodayGroup] {
        &self.today_groups
    }

    /// The groups as stored, at launch: they take what Today holds now.
    pub fn set_today_groups(&mut self, groups: Vec<CoreTodayGroup>) {
        self.today_groups = groups;
        self.today_seen = self.today_spaces();
        self.prune_today_groups();
    }

    /// A Space's Today tabs, in sidebar order.
    fn today_tabs(&self, space_id: &str) -> Vec<CoreTodayTab> {
        self.rows(space_id)
            .temporary
            .into_iter()
            .map(|id| CoreTodayTab { sync_id: id.clone(), id, space_id: space_id.to_owned() })
            .collect()
    }

    fn all_today_tabs(&self) -> Vec<CoreTodayTab> {
        self.spaces.iter().flat_map(|space| self.today_tabs(&space.id)).collect()
    }

    fn today_spaces(&self) -> Vec<CoreTodaySpace> {
        self.spaces
            .iter()
            .map(|space| CoreTodaySpace { space_id: space.id.clone(), sync_ids: self.rows(&space.id).temporary })
            .collect()
    }

    /// The group a Today tab is in.
    pub fn today_group_of(&self, tab_id: &str) -> Option<&CoreTodayGroup> {
        let tab = self.tab(tab_id).filter(|tab| tab.record.placement == CoreTabPlacement::Temporary)?;
        self.today_groups
            .iter()
            .find(|group| group.space_id == tab.space_id() && group.tab_sync_ids.iter().any(|id| id == tab_id))
    }

    /// A Space's Today rows: each run of a group's tabs under its heading or folder. A closed folder shows only
    /// its row, and the tab the Space shows.
    pub fn today_rows(&self, space_id: &str) -> Vec<TodayRow> {
        self.today_rows_with_agents(space_id, &std::collections::HashSet::new(), "")
    }

    /// The same with the tabs agents' sessions own (`agents`) last, in their own order, under one heading named
    /// `agents_title` whatever group they are in, as the Mac app's sidebar lists them.
    pub fn today_rows_with_agents(
        &self,
        space_id: &str,
        agents: &std::collections::HashSet<TabId>,
        agents_title: &str,
    ) -> Vec<TodayRow> {
        let shown = self.shown.get(space_id);
        let mut rows = Vec::new();
        let mut previous: Option<&str> = None;
        let mut runs: std::collections::HashMap<&str, usize> = std::collections::HashMap::new();
        let (own, others): (Vec<TabId>, Vec<TabId>) =
            self.rows(space_id).temporary.into_iter().partition(|id| agents.contains(id));
        for id in others {
            let group = self
                .today_groups
                .iter()
                .find(|group| group.space_id == space_id && group.tab_sync_ids.iter().any(|member| *member == id));
            if let Some(group) = group
                && previous != Some(group.id.as_str())
            {
                if group.is_folder == Some(true) {
                    rows.push(TodayRow::Folder {
                        id: format!("{TODAY_FOLDER_PREFIX}{}", group.id),
                        title: group.title.clone(),
                        expanded: group.is_collapsed != Some(true),
                    });
                } else {
                    let run = runs.entry(group.id.as_str()).or_default();
                    rows.push(TodayRow::Heading { id: group.id.clone(), title: group.title.clone(), run: *run });
                    *run += 1;
                }
            }
            previous = group.map(|group| group.id.as_str());
            let in_folder = group.is_some_and(|group| group.is_folder == Some(true));
            if in_folder && group.is_some_and(|group| group.is_collapsed == Some(true)) && shown != Some(&id) {
                continue;
            }
            rows.push(TodayRow::Tab { id, indent: usize::from(in_folder) });
        }
        if !own.is_empty() {
            rows.push(TodayRow::Heading { id: AGENTS_HEADING.to_owned(), title: agents_title.to_owned(), run: 0 });
            rows.extend(own.into_iter().map(|id| TodayRow::Tab { id, indent: 0 }));
        }
        rows
    }

    /// A Space's Today folders, in sidebar order: their ids and titles.
    pub fn today_folders(&self, space_id: &str) -> Vec<(String, String)> {
        self.today_rows(space_id)
            .into_iter()
            .filter_map(|row| match row {
                TodayRow::Folder { id, title, .. } => {
                    Some((id.strip_prefix(TODAY_FOLDER_PREFIX).unwrap_or(&id).to_owned(), title))
                }
                _ => None,
            })
            .collect()
    }

    /// The tabs New Folder takes from a Today tab's menu, in Today's order.
    pub fn today_folder_tabs(&self, clicked: &str) -> Vec<TabId> {
        let Some(tab) = self.tab(clicked).filter(|tab| tab.record.placement == CoreTabPlacement::Temporary) else {
            return Vec::new();
        };
        let chosen = self.folder_creation_tabs(clicked);
        self.rows(tab.space_id()).temporary.into_iter().filter(|id| chosen.contains(id)).collect()
    }

    /// New Folder in Today: the tabs leave their groups and move together into a new open folder where the first
    /// of them was. Returns the folder's row id.
    pub fn create_today_folder(&mut self, tab_ids: &[TabId]) -> Option<String> {
        let space = self.tab(tab_ids.first()?)?.space_id().to_owned();
        let plan = folder_created(self.today_groups.clone(), self.today_tabs(&space), tab_ids.to_vec())?;
        self.today_groups = plan.edit.groups;
        self.reorder_today(&space, &plan.edit.order);
        let folder = CoreTodayGroup {
            id: new_id(),
            space_id: space,
            title: default_folder_title(),
            tab_sync_ids: plan.member_sync_ids,
            is_folder: Some(true),
            is_collapsed: None,
        };
        let id = format!("{TODAY_FOLDER_PREFIX}{}", folder.id);
        self.today_groups.retain(|group| !group.tab_sync_ids.is_empty());
        self.today_groups.push(folder);
        self.today_seen = self.today_spaces();
        Some(id)
    }

    /// Move to Folder: the tab goes to the end of a Today folder of its Space, which opens.
    pub fn move_tab_to_today_folder(&mut self, tab_id: &str, folder_id: &str) -> bool {
        let Some(edit) = tab_moved_to_folder(
            self.today_groups.clone(),
            self.all_today_tabs(),
            tab_id.to_owned(),
            folder_id.to_owned(),
        ) else {
            return false;
        };
        self.apply_today_edit(tab_id, edit)
    }

    /// A Space's Today tabs Tidy Tabs sorts: those in no folder, in sidebar order, as the Mac app leaves the
    /// person's own folders alone.
    pub fn tidy_candidates(&self, space_id: &str) -> Vec<TabId> {
        self.rows(space_id)
            .temporary
            .into_iter()
            .filter(|id| self.today_group_of(id).is_none_or(|group| group.is_folder != Some(true)))
            .collect()
    }

    /// Tidy Tabs: the Space's Today tabs under the headings proposed, each a title and its tabs, after the tabs in
    /// none, as one Undo step (`applyTodayGroups`). The Space's earlier headings go; folders stay. False when a
    /// proposal names no tab of the Space.
    pub fn apply_tidy_groups(&mut self, space_id: &str, proposals: Vec<(String, Vec<TabId>)>) -> bool {
        let ids = proposals.iter().map(|_| new_id()).collect();
        let proposals = proposals.into_iter().map(|(title, tab_ids)| CoreTidyGroup { title, tab_ids }).collect();
        let Some(edit) = groups_tidied(self.today_tabs(space_id), space_id.to_owned(), proposals, ids) else {
            return false;
        };
        if edit.groups.is_empty() {
            return false;
        }
        self.recording(TIDY_TABS, |session| session.reorder_today(space_id, &edit.order));
        self.today_groups = groups_regrouped(self.today_groups.clone(), space_id.to_owned(), edit.groups);
        self.today_seen = self.today_spaces();
        true
    }

    /// Puts a Today tab right below another of its Space's, as Instant Links places each tab it opens.
    pub fn place_today_tab_after(&mut self, tab_id: &str, previous: &str) -> bool {
        let Some(space) = self.tab(previous).map(|tab| tab.space_id().to_owned()) else { return false };
        let mut order: Vec<TabId> = self.rows(&space).temporary.into_iter().filter(|id| id != tab_id).collect();
        let Some(at) = order.iter().position(|id| id == previous) else { return false };
        if self.tab(tab_id).is_none_or(|tab| tab.space_id() != space) {
            return false;
        }
        order.insert(at + 1, tab_id.to_owned());
        self.reorder_today(&space, &order);
        self.today_seen = self.today_spaces();
        true
    }

    /// A Today folder of these tabs, named `title`, as Instant Links makes one for what it opened. Returns its row id.
    pub fn create_named_today_folder(&mut self, tab_ids: &[TabId], title: &str) -> Option<String> {
        let id = self.create_today_folder(tab_ids)?;
        self.rename_today_group(&id, title);
        Some(id)
    }

    /// Remove from Folder or Group: the tab goes right below its group.
    pub fn remove_tab_from_today_group(&mut self, tab_id: &str) -> bool {
        let Some(edit) = tab_removed_from_group(self.today_groups.clone(), self.all_today_tabs(), tab_id.to_owned())
        else {
            return false;
        };
        self.apply_today_edit(tab_id, edit)
    }

    fn apply_today_edit(&mut self, tab_id: &str, edit: CoreTodayGroupEdit) -> bool {
        let Some(space) = self.tab(tab_id).map(|tab| tab.space_id().to_owned()) else { return false };
        self.today_groups = edit.groups;
        self.reorder_today(&space, &edit.order);
        self.today_groups.retain(|group| !group.tab_sync_ids.is_empty());
        self.today_seen = self.today_spaces();
        true
    }

    /// A Today folder opens or closes.
    pub fn toggle_today_folder(&mut self, id: &str) -> bool {
        let id = id.strip_prefix(TODAY_FOLDER_PREFIX).unwrap_or(id);
        let Some(group) = self.today_groups.iter_mut().find(|group| group.id == id) else { return false };
        group.is_collapsed = Some(group.is_collapsed != Some(true));
        true
    }

    /// Remove Folder or Ungroup: the heading or folder goes; its tabs stay where they are.
    pub fn ungroup_today_group(&mut self, id: &str) -> bool {
        let id = id.strip_prefix(TODAY_FOLDER_PREFIX).unwrap_or(id);
        let before = self.today_groups.len();
        self.today_groups.retain(|group| group.id != id);
        self.today_groups.len() != before
    }

    /// Rename in place: an empty title changes nothing.
    pub fn rename_today_group(&mut self, id: &str, title: &str) -> bool {
        let id = id.strip_prefix(TODAY_FOLDER_PREFIX).unwrap_or(id);
        let title = title.trim();
        match self.today_groups.iter_mut().find(|group| group.id == id) {
            Some(group) if !title.is_empty() && group.title != title => {
                group.title = title.to_owned();
                true
            }
            _ => false,
        }
    }

    pub fn today_group_title(&self, id: &str) -> Option<String> {
        let id = id.strip_prefix(TODAY_FOLDER_PREFIX).unwrap_or(id);
        self.today_groups.iter().find(|group| group.id == id).map(|group| group.title.clone())
    }

    /// The tabs Archive Tabs in Folder or Group closes.
    pub fn today_group_tabs(&self, id: &str) -> Vec<TabId> {
        let id = id.strip_prefix(TODAY_FOLDER_PREFIX).unwrap_or(id);
        let Some(group) = self.today_groups.iter().find(|group| group.id == id) else { return Vec::new() };
        self.tabs
            .iter()
            .filter(|tab| tab.record.placement == CoreTabPlacement::Temporary)
            .filter(|tab| group.tab_sync_ids.iter().any(|member| member == tab.id()))
            .map(|tab| tab.id().to_owned())
            .collect()
    }

    /// The selected Space's Today tabs last used `lifetime` seconds ago or longer, at most `limit`: the ones the
    /// window archives by itself when no account syncs the profile (`archiveExpiredTemporaryTabs`). The tabs the
    /// window shows (`visible`) stay.
    pub fn expired_today_tabs(&self, visible: &[TabId], lifetime: i64, now: f64, limit: usize) -> Vec<TabId> {
        self.tabs
            .iter()
            .filter(|tab| {
                tab.record.placement == CoreTabPlacement::Temporary
                    && tab.space_id() == self.selected_space
                    && !visible.iter().any(|shown| shown == tab.id())
                    && tab
                        .record
                        .last_activity_timestamp
                        .is_some_and(|activity| activity.is_finite() && activity <= now - lifetime as f64)
            })
            .take(limit)
            .map(|tab| tab.id().to_owned())
            .collect()
    }

    /// Keeps the groups true to Today after a change: tabs that left Today go, empty groups go, and a folder
    /// follows drags: a tab dragged out of it leaves, one dropped between two of its tabs joins. Returns whether
    /// the groups changed.
    pub fn prune_today_groups(&mut self) -> bool {
        let today = self.today_spaces();
        let previous = (today != self.today_seen).then(|| self.today_seen.clone());
        self.today_seen = today.clone();
        match groups_pruned(self.today_groups.clone(), today, previous) {
            Some(groups) => {
                self.today_groups = groups;
                true
            }
            None => false,
        }
    }

    /// Puts a Space's Today tabs in this order.
    fn reorder_today(&mut self, space_id: &str, order: &[String]) {
        for id in order {
            let container = CoreSidebarContainer {
                section: CoreSidebarSection::Temporary,
                space_id: Some(space_id.to_owned()),
                folder_id: None,
            };
            self.drop_tab(id, container, None, space_id.to_owned(), CoreTabPlacement::Temporary, None);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::{super::tests::sample, *};

    /// The sample with three Today tabs in "work".
    fn three_today_tabs() -> (Session, Vec<TabId>) {
        let mut session = sample();
        session.open_tab("https://e.example/");
        let today = session.rows("work").temporary;
        (session, today)
    }

    #[test]
    fn a_today_folder_takes_its_tabs_and_closes_to_the_shown_one() {
        let (mut session, today) = three_today_tabs();
        assert_eq!(today.len(), 3);
        // The menu passes them in Today's order.
        let chosen = vec![today[0].clone(), today[2].clone()];
        let folder = session.create_today_folder(&chosen).expect("a folder");
        // The folder's row comes where the first was, its tabs together under it, indented.
        let rows = session.today_rows("work");
        let at = rows.iter().position(|row| matches!(row, TodayRow::Folder { id, .. } if *id == folder)).unwrap();
        assert_eq!(rows[at + 1], TodayRow::Tab { id: today[0].clone(), indent: 1 });
        assert_eq!(rows[at + 2], TodayRow::Tab { id: today[2].clone(), indent: 1 });
        assert_eq!(session.today_folders("work").len(), 1);
        // Closed, it shows only the tab the Space shows.
        session.shown.insert("work".into(), today[2].clone());
        assert!(session.toggle_today_folder(&folder));
        let closed = session.today_rows("work");
        assert!(!closed.contains(&TodayRow::Tab { id: today[0].clone(), indent: 1 }));
        assert!(closed.contains(&TodayRow::Tab { id: today[2].clone(), indent: 1 }));
        // A tab taken out goes right below the folder; the last one out leaves no folder.
        assert!(session.remove_tab_from_today_group(&today[0]));
        assert!(session.today_group_of(&today[0]).is_none());
        assert!(session.remove_tab_from_today_group(&today[2]));
        assert!(session.today_folders("work").is_empty());
    }

    #[test]
    fn tidy_tabs_puts_the_proposed_groups_under_headings_after_the_rest() {
        let (mut session, today) = three_today_tabs();
        let proposals = vec![("Reading".to_owned(), vec![today[0].clone(), today[2].clone()])];
        assert!(session.apply_tidy_groups("work", proposals));
        let rows = session.rows("work").temporary;
        assert_eq!(rows.len(), today.len());
        assert_eq!(&rows[rows.len() - 2..], &[today[0].clone(), today[2].clone()]);
        let heading = session.today_group_of(&today[0]).expect("grouped");
        assert_eq!(heading.title, "Reading");
        assert_eq!(heading.is_folder, None);
        assert_eq!(session.tidy_candidates("work").len(), today.len());
        // A proposal naming no tab of the Space changes nothing.
        assert!(!session.apply_tidy_groups("work", vec![("None".to_owned(), vec!["missing".to_owned()])]));
    }

    #[test]
    fn the_tabs_agents_own_come_last_under_one_heading_whatever_their_group() {
        let (mut session, today) = three_today_tabs();
        // The first two share a Tidy Tabs heading; an agent's session owns the first.
        assert!(
            session.apply_tidy_groups("work", vec![("Reading".to_owned(), vec![today[0].clone(), today[1].clone()])])
        );
        let order = session.rows("work").temporary;
        let agents: std::collections::HashSet<TabId> = [today[0].clone()].into();
        let rows = session.today_rows_with_agents("work", &agents, "Agents");
        let reading = session.today_group_of(&today[1]).expect("grouped").id.clone();
        assert_eq!(
            rows,
            vec![
                TodayRow::Tab { id: today[2].clone(), indent: 0 },
                TodayRow::Heading { id: reading, title: "Reading".to_owned(), run: 0 },
                TodayRow::Tab { id: today[1].clone(), indent: 0 },
                TodayRow::Heading { id: AGENTS_HEADING.to_owned(), title: "Agents".to_owned(), run: 0 },
                TodayRow::Tab { id: today[0].clone(), indent: 0 },
            ]
        );
        // The list itself keeps its order: a handoff or the session's end puts the row back where it was.
        assert_eq!(session.rows("work").temporary, order);
        assert_eq!(session.today_rows_with_agents("work", &Default::default(), "Agents"), session.today_rows("work"));
        // Every tab an agent's: one heading over all of them, in their order.
        let all: std::collections::HashSet<TabId> = today.iter().cloned().collect();
        let rows = session.today_rows_with_agents("work", &all, "Agents");
        assert_eq!(rows.len(), today.len() + 1);
        assert!(matches!(&rows[0], TodayRow::Heading { id, .. } if id == AGENTS_HEADING));
        assert_eq!(rows[1..], order.into_iter().map(|id| TodayRow::Tab { id, indent: 0 }).collect::<Vec<_>>());
    }

    #[test]
    fn a_closed_tab_leaves_its_group() {
        let (mut session, today) = three_today_tabs();
        let folder = session.create_today_folder(&[today[0].clone(), today[1].clone()]).unwrap();
        session.close_tab(&today[0]);
        assert!(session.prune_today_groups());
        assert_eq!(session.today_group_tabs(&folder), vec![today[1].clone()]);
        assert!(session.rename_today_group(&folder, "  Reading "));
        assert_eq!(session.today_group_title(&folder).as_deref(), Some("Reading"));
        assert!(session.ungroup_today_group(&folder));
        assert!(session.today_groups().is_empty());
    }
}
