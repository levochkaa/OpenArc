//! Split View groups: tabs shown side by side, as the Mac app's `BrowserChromeModel+SplitGroups` keeps them. The
//! rules (one group a tab, the same Space and container, at most four panes, at least two) are the Rust core's
//! (`split_view`); groups keep tabs by their sync identities, which are the shell's tab ids.

use openarc_core::{
    split_view::{MAXIMUM_PANES, moving_pane, removing, validated},
    sync::model::{CoreTabSplitGroup, CoreTabSplitOrientation},
};

use super::{Session, TabId, new_id, split_tab};

pub use openarc_core::split_view::CoreSplitInsertion as SplitInsertion;

impl Session {
    fn groups(&self) -> Vec<CoreTabSplitGroup> {
        self.split_groups.clone().unwrap_or_default()
    }

    /// The groups as the rules allow them now, after tabs moved or closed.
    pub fn prune_split_groups(&mut self) {
        if self.split_groups.as_ref().is_none_or(Vec::is_empty) {
            return;
        }
        let tabs: Vec<_> = self.tabs.iter().map(split_tab).collect();
        self.split_groups = Some(validated(&self.groups(), &tabs));
    }

    /// The Split View a tab is a pane of.
    pub fn split_group_of(&self, tab_id: &str) -> Option<CoreTabSplitGroup> {
        self.split_groups.as_ref()?.iter().find(|group| group.tab_ids.iter().any(|id| id == tab_id)).cloned()
    }

    /// The panes a tab shows with: its Split View's, in pane order, or the tab alone.
    pub fn split_panes(&self, tab_id: &str) -> Vec<TabId> {
        self.split_group_of(tab_id).map_or_else(|| vec![tab_id.to_owned()], |group| group.tab_ids)
    }

    /// Today treats a split as one row at its first sidebar slot, even after its panes were reordered.
    pub fn temporary_neighbors(&self, tab_id: &str) -> (Vec<TabId>, Vec<TabId>) {
        let Some(tab) = self.tab(tab_id) else { return Default::default() };
        let mut today = self.rows(tab.space_id()).temporary;
        let own = self.split_panes(tab_id);
        let Some(index) = today.iter().position(|id| own.contains(id)) else { return Default::default() };
        let mut below = today.split_off(index);
        below.retain(|id| !own.contains(id));
        (today, below)
    }

    /// A new Today row below the original (first in Today for pinned panes). Ask every opening hook
    /// before creating any tabs, so cancellation cannot leave a partial copy.
    pub fn duplicate_split(&mut self, tab_id: &str) -> bool {
        let Some(mut copy) = self.split_group_of(tab_id) else { return false };
        if !copy.tab_ids.iter().all(|id| self.can_duplicate(id)) {
            return false;
        }
        let urls: Option<Vec<_>> =
            copy.tab_ids.iter().map(|id| self.opening_url(self.tab(id)?.url()).map(|url| url.into_owned())).collect();
        let Some(urls) = urls else { return false };
        let today = self.selected_rows().temporary;
        let index = today.iter().rposition(|id| copy.tab_ids.contains(id)).map_or(0, |last| last + 1);
        let focused = copy.tab_ids.iter().position(|id| Some(id) == copy.focused_tab_id.as_ref()).unwrap_or(0);
        copy.id = new_id();
        copy.tab_ids = urls
            .iter()
            .map(|url| {
                self.creating(super::undo::NEW_TAB, |session| {
                    let id = session.open_page_tab(url, true);
                    if let Some(before) = today.get(index) {
                        session.move_tab_before_now(&id, before);
                    }
                    Some(id)
                })
                .expect("preflighted pane")
            })
            .collect();
        let focus = copy.tab_ids[focused].clone();
        copy.focused_tab_id = Some(focus.clone());
        self.split_groups.get_or_insert_default().push(copy);
        self.prune_split_groups();
        self.select_tab(&focus);
        true
    }

    /// Find the row that requested the new Space. It may have dissolved while the form was open.
    pub fn split_anchor(&self, group_id: &str) -> Option<TabId> {
        self.split_groups.as_ref()?.iter().find(|group| group.id == group_id)?.tab_ids.first().cloned()
    }

    /// The panes shown with a tab: its Split View's, without the pinned ones closed back to their rows, whose pages
    /// are gone; the tab itself always.
    pub fn shown_split_panes(&self, tab_id: &str) -> Vec<TabId> {
        let mut panes = self.split_panes(tab_id);
        panes.retain(|id| id == tab_id || !self.unloaded.contains(id));
        panes
    }

    /// Hand off a small window only when the shown tab can take another pane.
    pub(crate) fn split_with_small_window(&mut self, url: &str) -> bool {
        if url.is_empty() || url == "about:blank" {
            return false;
        }
        let Some(anchor) = self.shown_tab().map(|tab| tab.id().to_owned()) else { return false };
        if self.split_panes(&anchor).len() >= MAXIMUM_PANES {
            return false;
        }
        let opened = self.open_tab(url);
        self.open_in_split_at(&opened, &anchor, SplitInsertion::After, CoreTabSplitOrientation::Horizontal).is_some()
    }

    /// Whether Open in Split View would take `tab_id` beside `anchor_id`.
    pub fn can_open_in_split(&self, tab_id: &str, anchor_id: &str) -> bool {
        if tab_id == anchor_id || self.tab(tab_id).is_none() || self.tab(anchor_id).is_none() {
            return false;
        }
        let panes = self.split_panes(anchor_id);
        !panes.iter().any(|id| id == tab_id) && panes.len() < MAXIMUM_PANES
    }

    /// Open in Split View: `tab_id` joins `anchor_id`'s Split View as its last pane, or makes one with it side by
    /// side, moved to right after the anchor's last pane in the sidebar and shown. A Favorite keeps its tile: a
    /// copy of its page joins instead, as the Mac app's `openInSplitView` does.
    pub fn open_in_split(&mut self, tab_id: &str, anchor_id: &str) -> Option<TabId> {
        self.open_in_split_at(tab_id, anchor_id, SplitInsertion::End, CoreTabSplitOrientation::Horizontal)
    }

    /// As [`Self::open_in_split`], with the new pane before or after the anchor's (a tab dropped on a page's
    /// edge); `orientation` applies when this makes the split, an existing one keeping its own.
    pub(crate) fn open_in_split_at_now(
        &mut self,
        tab_id: &str,
        anchor_id: &str,
        insertion: SplitInsertion,
        orientation: CoreTabSplitOrientation,
    ) -> Option<TabId> {
        if !self.can_open_in_split(tab_id, anchor_id) {
            return None;
        }
        let anchor_id =
            if self.tab(anchor_id)?.is_favorite() { self.duplicate_tab(anchor_id)? } else { anchor_id.to_owned() };
        let tab_id = if self.tab(tab_id)?.is_favorite() { self.duplicate_tab(tab_id)? } else { tab_id.to_owned() };
        let existing = self.split_group_of(&anchor_id);
        let panes = existing.as_ref().map_or_else(|| vec![anchor_id.clone()], |group| group.tab_ids.clone());
        let last = panes.last()?.clone();
        let mut groups = removing(&self.groups(), &tab_id);
        self.place_after(&tab_id, &last);
        match existing.and_then(|existing| groups.iter_mut().find(|group| group.id == existing.id)) {
            Some(group) => {
                let at = group.tab_ids.iter().position(|id| *id == anchor_id).unwrap_or(group.tab_ids.len() - 1);
                match insertion {
                    SplitInsertion::End => group.tab_ids.push(tab_id.clone()),
                    SplitInsertion::Before => group.tab_ids.insert(at, tab_id.clone()),
                    SplitInsertion::After => group.tab_ids.insert(at + 1, tab_id.clone()),
                }
                group.fractions = None;
                group.focused_tab_id = Some(tab_id.clone());
            }
            None => groups.push(CoreTabSplitGroup {
                id: new_id(),
                tab_ids: if insertion == SplitInsertion::Before {
                    vec![tab_id.clone(), anchor_id]
                } else {
                    vec![anchor_id, tab_id.clone()]
                },
                orientation,
                fractions: None,
                focused_tab_id: Some(tab_id.clone()),
                title: None,
                system_image_name: None,
            }),
        }
        self.split_groups = Some(groups);
        self.prune_split_groups();
        self.select_tab(&tab_id);
        Some(tab_id)
    }

    /// Whether a tab dropped in the middle of `anchor_id`'s pane would take its place: any tab but a Favorite.
    pub fn can_replace_split_pane(&self, anchor_id: &str, tab_id: &str) -> bool {
        anchor_id != tab_id
            && self.split_group_of(anchor_id).is_some()
            && self.tab(tab_id).is_some_and(|tab| !tab.is_favorite())
    }

    /// A tab dropped in the middle of a pane takes that pane's place, keeping its size; the pane's tab stays in the
    /// sidebar, after the split, as the Mac app's `replaceSplitPane`. A pane of the same split swaps places instead.
    pub(crate) fn replace_split_pane_now(&mut self, anchor_id: &str, tab_id: &str) -> bool {
        if !self.can_replace_split_pane(anchor_id, tab_id) {
            return false;
        }
        let Some(group) = self.split_group_of(anchor_id) else { return false };
        let Some(index) = group.tab_ids.iter().position(|id| id == anchor_id) else { return false };
        if group.tab_ids.iter().any(|id| id == tab_id) {
            return self.move_split_pane(tab_id, index);
        }
        let mut groups = removing(&self.groups(), tab_id);
        self.place_after(tab_id, anchor_id);
        let Some(slot) = groups.iter_mut().find(|candidate| candidate.id == group.id) else { return false };
        slot.tab_ids[index] = tab_id.to_owned();
        slot.focused_tab_id = Some(tab_id.to_owned());
        let last = slot.tab_ids.last().cloned();
        self.split_groups = Some(groups);
        if let Some(last) = last {
            self.place_after(anchor_id, &last);
        }
        self.prune_split_groups();
        self.select_tab(tab_id);
        true
    }

    /// Separate: a tab leaves its Split View, which dissolves below two panes.
    pub(crate) fn separate_tab_now(&mut self, tab_id: &str) -> bool {
        if self.split_group_of(tab_id).is_none() {
            return false;
        }
        self.split_groups = Some(removing(&self.groups(), tab_id));
        true
    }

    /// Separate all: the Split View goes; its tabs stay.
    pub(crate) fn separate_group_now(&mut self, group_id: &str) -> bool {
        let mut groups = self.groups();
        let before = groups.len();
        groups.retain(|group| group.id != group_id);
        let changed = groups.len() != before;
        self.split_groups = Some(groups);
        changed
    }

    /// The pane the window acts on in a Split View.
    pub fn set_split_focus(&mut self, tab_id: &str) {
        if let Some(groups) = &mut self.split_groups
            && let Some(group) = groups.iter_mut().find(|group| group.tab_ids.iter().any(|id| id == tab_id))
        {
            group.focused_tab_id = Some(tab_id.to_owned());
        }
    }

    /// The panes' sizes after a divider moved, as fractions of the room they share.
    pub fn set_split_fractions(&mut self, group_id: &str, fractions: Vec<f64>) -> bool {
        match self.split_groups.as_mut().and_then(|groups| groups.iter_mut().find(|group| group.id == group_id)) {
            Some(group) if group.fractions.as_ref() != Some(&fractions) => {
                group.fractions = Some(fractions);
                true
            }
            _ => false,
        }
    }

    /// Side by side or one above the other.
    pub(crate) fn set_split_orientation_now(&mut self, group_id: &str, orientation: CoreTabSplitOrientation) -> bool {
        match self.split_groups.as_mut().and_then(|groups| groups.iter_mut().find(|group| group.id == group_id)) {
            Some(group) if group.orientation != orientation => {
                group.orientation = orientation;
                true
            }
            _ => false,
        }
    }

    /// Rename Split View…: the title trimmed, at most 80 characters; empty restores the pane chips.
    pub(crate) fn set_split_title_now(&mut self, group_id: &str, title: Option<&str>) -> bool {
        let value = title
            .map(str::trim)
            .filter(|title| !title.is_empty())
            .map(|title| title.chars().take(80).collect::<String>());
        match self.split_groups.as_mut().and_then(|groups| groups.iter_mut().find(|group| group.id == group_id)) {
            Some(group) if group.title != value => {
                group.title = value;
                true
            }
            _ => false,
        }
    }

    /// Change Icon on a split row; `None` is No Icon.
    pub fn set_split_icon(&mut self, group_id: &str, icon: Option<String>) -> bool {
        match self.split_groups.as_mut().and_then(|groups| groups.iter_mut().find(|group| group.id == group_id)) {
            Some(group) if group.system_image_name != icon => {
                group.system_image_name = icon;
                true
            }
            _ => false,
        }
    }

    /// Move to on a split row: every pane goes to the Space, in pane order, and the split stays together.
    pub(crate) fn move_split_to_space_now(&mut self, tab_id: &str, space_id: &str) -> bool {
        let Some(group) = self.split_group_of(tab_id) else { return false };
        if group.tab_ids.len() < 2 {
            return false;
        }
        let mut moved = false;
        for pane in group.tab_ids.iter().rev() {
            moved |= self.move_tab_to_space(pane, space_id);
        }
        self.prune_split_groups();
        // Each move prepends a pane and selects it. The first pane in layout order need not be the one in use.
        if moved
            && let Some(focus) = group.focused_tab_id
            && group.tab_ids.contains(&focus)
            && !self.unloaded.contains(&focus)
            && self.tab(&focus).is_some_and(|tab| tab.space_id() == space_id)
        {
            self.shown.insert(space_id.to_owned(), focus);
        }
        moved
    }

    /// A pane moved to another place in its Split View, keeping its size.
    pub fn move_split_pane(&mut self, tab_id: &str, to: usize) -> bool {
        let Some(group) = self.split_group_of(tab_id) else { return false };
        let Some(from) = group.tab_ids.iter().position(|id| id == tab_id) else { return false };
        let Some(moved) = moving_pane(&group, from, to) else { return false };
        if let Some(groups) = &mut self.split_groups
            && let Some(slot) = groups.iter_mut().find(|candidate| candidate.id == group.id)
        {
            *slot = moved;
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::super::tests::sample;

    #[test]
    fn an_empty_split_saves_only_chosen_pages_and_keeps_the_first_on_its_side() {
        use super::{CoreTabSplitOrientation::*, Session, SplitInsertion::*};
        use openarc_core::split_view::split_prompt;
        for orientation in [Vertical, Horizontal] {
            for side in [Before, After] {
                let mut session = Session::new(None);
                let prompt = split_prompt(0, 0, side, true).unwrap();
                assert!(session.snapshot().tabs.is_empty());
                let first = session.open_tab_at_top("https://first.example/");
                let single = session.snapshot();
                assert_eq!(single.tabs.len(), 1);
                assert!(single.split_groups.unwrap_or_default().is_empty());
                let second = session.open_tab("https://second.example/");
                session.open_in_split_at_now(&second, &first, prompt.other_pane.unwrap(), orientation).unwrap();
                let group = session.split_group_of(&first).unwrap();
                assert_eq!(group.orientation, orientation);
                assert_eq!(group.tab_ids[prompt.placeholder_index as usize], first);
                assert_eq!(group.focused_tab_id.as_deref(), Some(second.as_str()));
                let restored = Session::new(Some(session.snapshot()));
                assert_eq!(restored.split_panes(&first), group.tab_ids);
                assert_eq!(restored.tabs().len(), 2);
            }
        }
    }

    #[test]
    fn small_window_split_survives_restore_and_rejects_a_full_group() {
        let mut session = sample();
        assert!(!session.split_with_small_window("about:blank"));
        assert!(session.split_with_small_window("http://[::1]:47731/A.html"));
        let restored = super::Session::new(Some(session.snapshot()));
        let panes = restored.split_panes("b");
        assert_eq!(panes.len(), 2);
        assert_eq!(restored.tab(&panes[1]).unwrap().url(), "http://[::1]:47731/A.html");
        assert!(session.split_with_small_window("https://third.test"));
        assert!(session.split_with_small_window("https://fourth.test"));
        let count = session.tabs().len();
        assert!(!session.split_with_small_window("https://fifth.test"));
        assert_eq!(session.tabs().len(), count);
    }

    #[test]
    fn open_in_split_pairs_two_tabs_and_shows_the_new_pane() {
        let mut session = sample();
        let added = session.open_in_split("c", "b").expect("a split");
        assert_eq!(added, "c");
        assert_eq!(session.split_panes("b"), vec!["b".to_owned(), "c".to_owned()]);
        assert_eq!(session.shown_tab().map(super::super::Tab::id), Some("c"));
        // A third pane joins the same group; a tab already in it cannot join again.
        assert!(!session.can_open_in_split("b", "c"));
        let third = session.open_tab("https://e.example/");
        session.open_in_split(&third, "b").unwrap();
        assert_eq!(session.split_panes("c").len(), 3);
        // Separating two of three leaves no group.
        assert!(session.separate_tab(&third));
        assert!(session.separate_tab("c"));
        assert_eq!(session.split_panes("b"), vec!["b".to_owned()]);
    }

    #[test]
    fn a_tab_dropped_in_a_pane_takes_its_place() {
        let mut session = sample();
        session.open_in_split("c", "b").unwrap();
        let third = session.open_tab("https://e.example/");
        assert!(session.replace_split_pane("c", &third));
        let panes = session.split_panes(&third);
        assert_eq!(panes.len(), 2);
        assert_eq!(panes[1], third);
        assert!(!panes.contains(&"c".to_owned()));
        assert!(session.tab("c").is_some());
    }

    #[test]
    fn duplicate_keeps_pane_order_sizes_and_focus_in_a_new_row() {
        let mut session = sample();
        session.open_in_split("c", "b").unwrap();
        let original = session.split_group_of("b").unwrap();
        session.set_split_orientation(&original.id, super::CoreTabSplitOrientation::Vertical);
        session.set_split_fractions(&original.id, vec![0.4, 0.6]);
        session.set_split_title(&original.id, Some("Reading"));
        session.set_split_icon(&original.id, Some("book".into()));
        session.move_split_pane("c", 0);
        let after = session.open_tab("https://after.example/");
        assert!(session.duplicate_split("b"));
        let selected = session.shown_tab().unwrap();
        let copy = session.split_group_of(selected.id()).unwrap();
        assert_ne!(copy.id, original.id);
        assert_eq!(copy.focused_tab_id.as_deref(), Some(selected.id()));
        assert_eq!(selected.id(), copy.tab_ids[0]);
        assert_eq!(copy.orientation, super::CoreTabSplitOrientation::Vertical);
        assert_eq!(copy.fractions, Some(vec![0.6, 0.4]));
        assert_eq!(copy.title.as_deref(), Some("Reading"));
        assert_eq!(copy.system_image_name.as_deref(), Some("book"));
        assert_eq!(
            copy.tab_ids.iter().map(|id| session.tab(id).unwrap().url()).collect::<Vec<_>>(),
            ["https://c.example/", "https://b.example/"]
        );
        assert_eq!(session.selected_rows().temporary, ["b", "c", &copy.tab_ids[0], &copy.tab_ids[1], &after]);
        assert_eq!(session.split_panes("b"), ["c", "b"]);
    }

    #[test]
    fn canceled_pane_leaves_no_partial_split() {
        let mut session = sample();
        session.open_in_split("c", "b").unwrap();
        super::super::set_tab_opening_hook(Some(Box::new(|url| {
            if url == "https://c.example/" { super::super::TabOpening::Cancel } else { super::super::TabOpening::Open }
        })));
        let duplicated = session.duplicate_split("b");
        super::super::set_tab_opening_hook(None);
        assert!(!duplicated);
        assert_eq!(session.selected_rows().temporary, ["b", "c"]);
    }

    #[test]
    fn archive_targets_skip_every_pane_even_in_reverse_order() {
        let mut session = sample();
        let third = session.open_tab("https://third.example/");
        session.open_in_split(&third, "c").unwrap();
        session.move_split_pane(&third, 0);
        let after = session.open_tab("https://after.example/");
        for pane in ["c", &third] {
            let (above, below) = session.temporary_neighbors(pane);
            assert_eq!(above, ["b"]);
            assert_eq!(below, [after.as_str()]);
        }
        session.close_tab("b");
        session.close_tab(&after);
        assert_eq!(session.temporary_neighbors(&third), (vec![], vec![]));
        assert!(session.tab("a").unwrap().is_pinned());
        assert_eq!(session.tab("d").unwrap().space_id(), "home");
    }

    #[test]
    fn split_menu_move_and_undo_change_both_profiles_and_keep_pane_order() {
        use crate::session::UndoStep;
        let mut session = sample();
        session.set_space_profile("home", "Other");
        session.open_in_split("c", "b").unwrap();
        session.move_split_pane("c", 0);
        let group = session.split_group_of("c").unwrap();
        let before = session.tab_profiles();
        assert!(session.move_split_to_space("c", "home"));
        let mut changed = session.changed_profiles(&before);
        changed.sort();
        assert_eq!(changed, ["b", "c"]);
        assert_eq!(session.split_panes("c"), group.tab_ids);
        let after = session.tab_profiles();
        let entry = session.take_undo(false).unwrap();
        let UndoStep::Arrange { target, changed } = entry.step else { panic!("expected one move") };
        session.apply_arrangement(&target, &changed);
        assert!(session.changed_profiles(&before).is_empty());
        assert_eq!(session.changed_profiles(&after).len(), 2);
        assert_eq!(session.split_panes("c"), group.tab_ids);
    }

    #[test]
    fn moving_a_split_uses_the_focused_pane_not_the_first_and_undo_returns_to_it() {
        use crate::session::UndoStep;

        for active in [true, false] {
            for new_space in [true, false] {
                let mut session = sample();
                session.open_in_split("c", "b").unwrap();
                session.move_split_pane("c", 0);
                session.select_tab("b");
                if !active {
                    session.select_tab("a");
                }
                let group = session.split_group_of("b").unwrap();
                assert_eq!(group.tab_ids, ["c", "b"]);
                assert_eq!(group.focused_tab_id.as_deref(), Some("b"));
                let destination = if new_space {
                    let space = session.create_space("Reading", None, None).unwrap();
                    session.record_space_created(&space, "work");
                    space
                } else {
                    "home".to_owned()
                };

                // The row menu passes its first pane even when another pane has the keyboard.
                assert!(session.move_split_to_space("c", &destination));
                assert_eq!(session.selected_space().id, if new_space { &destination } else { "work" });
                session.select_space(&destination);
                assert_eq!(session.shown_tab().unwrap().id(), "b");
                assert_eq!(session.split_panes("c"), group.tab_ids);
                let mut restored = crate::session::Session::new(Some(session.snapshot()));
                restored.select_space(&destination);
                assert_eq!(restored.shown_tab().unwrap().id(), "b");

                let entry = session.take_undo(false).unwrap();
                let UndoStep::Arrange { target, changed } = &entry.step else { panic!("expected move") };
                session.apply_arrangement(target, changed);
                session.finish_undo(false, &entry, None);
                if new_space {
                    let entry = session.take_undo(false).unwrap();
                    let UndoStep::RemoveEmptySpace { space, previous } = &entry.step else {
                        panic!("expected new Space")
                    };
                    assert!(session.undo_space_creation(space, previous));
                } else {
                    session.select_space("work");
                }
                assert_eq!(session.shown_tab().unwrap().id(), "b");
                assert_eq!(session.split_panes("b"), group.tab_ids);
                assert_eq!(session.split_group_of("b").unwrap().focused_tab_id, group.focused_tab_id);
            }
        }
    }

    #[test]
    fn undoing_a_split_move_preserves_a_newer_selection_in_the_source() {
        use crate::session::UndoStep;

        let mut session = sample();
        let other = session.open_page_tab("https://other.test/", true);
        session.open_in_split("c", "b").unwrap();
        session.select_tab("b");
        assert!(session.move_split_to_space("b", "home"));
        let later = if session.shown_tab().unwrap().id() == other { "a" } else { &other };
        session.select_tab(later);
        let entry = session.take_undo(false).unwrap();
        let UndoStep::Arrange { target, changed } = entry.step else { panic!("expected move") };
        session.apply_arrangement(&target, &changed);
        assert_eq!(session.shown_tab().unwrap().id(), later);
        assert_eq!(session.tab("b").unwrap().space_id(), "work");
    }

    #[test]
    fn new_space_takes_the_requested_group_only() {
        let mut session = sample();
        session.open_in_split("c", "b").unwrap();
        let group = session.split_group_of("c").unwrap();
        let space = session.create_space("Reading", None, None).unwrap();
        assert_eq!(session.split_anchor("gone"), None);
        let first = session.split_anchor(&group.id).unwrap();
        assert!(session.move_split_to_space(&first, &space));
        assert_eq!(session.selected_rows().temporary, ["b", "c"]);
        assert_eq!(session.split_group_of("c").unwrap().id, group.id);
    }

    #[test]
    fn a_split_renames_and_moves_to_another_space_whole() {
        let mut session = sample();
        session.open_in_split("c", "b").unwrap();
        let group = session.split_group_of("b").unwrap().id;
        assert!(session.set_split_title(&group, Some("  Reading  ")));
        assert_eq!(session.split_group_of("b").unwrap().title.as_deref(), Some("Reading"));
        assert!(session.set_split_title(&group, Some(" ")));
        assert_eq!(session.split_group_of("b").unwrap().title, None);
        assert!(session.move_split_to_space("b", "home"));
        assert_eq!(session.tab("b").unwrap().space_id(), "home");
        assert_eq!(session.split_panes("c"), vec!["b".to_owned(), "c".to_owned()]);
    }

    #[test]
    fn a_closed_pinned_pane_stays_in_its_split_unshown() {
        let mut session = sample();
        session.open_in_split("b", "a").unwrap();
        session.select_tab("a");
        assert_eq!(session.split_group_of("b").unwrap().focused_tab_id.as_deref(), Some("a"));
        session.close_tab("a");
        assert_eq!(session.shown_tab().unwrap().id(), "b");
        assert_eq!(session.split_group_of("b").unwrap().focused_tab_id.as_deref(), Some("b"));
        assert_eq!(session.split_panes("b"), vec!["a".to_owned(), "b".to_owned()]);
        assert_eq!(session.shown_split_panes("b"), vec!["b".to_owned()]);
        // Shown again, it loads and its Split View shows whole.
        session.select_tab("a");
        assert_eq!(session.shown_split_panes("b").len(), 2);
    }

    #[test]
    fn a_closed_pane_leaves_its_split() {
        let mut session = sample();
        session.open_in_split("c", "b").unwrap();
        session.close_tab("c");
        assert!(session.split_group_of("b").is_none());
    }
}
