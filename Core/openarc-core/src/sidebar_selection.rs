//! Tabs picked together in the sidebar. A Command-click adds a tab to the pick or takes it out; the first one picks
//! the shown tab too, as it already looks picked. A Shift-click adds every tab from the pick's anchor (or the shown
//! tab) to the clicked one, in the order the rows show. A plain click starts over and shows the tab. Only rows the
//! list shows can be picked: a Favorite, a tab inside a closed folder or a closed pinned section, never. The pick
//! carries its tabs through a drag, ⌘W archives them, and New Folder gathers them.

use crate::sync::text::same;

/// The tabs picked in a window's sidebar and the one a Shift-click counts from.
#[derive(Clone, Debug, Default, PartialEq, Eq, uniffi::Record)]
pub struct CoreSidebarPick {
    /// In the order the rows show.
    pub tab_ids: Vec<String>,
    pub anchor_id: Option<String>,
}

/// How a row was clicked.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSidebarClick {
    /// No modifier: the pick starts over and the tab shows.
    Plain,
    /// Command: the tab joins the pick or leaves it.
    Toggle,
    /// Shift: the tabs from the anchor to the clicked one join the pick.
    Extend,
}

/// A click's result: the pick after it, and whether the clicked tab shows.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSidebarClickResult {
    pub pick: CoreSidebarPick,
    pub shows_tab: bool,
}

fn contains(ids: &[String], id: &str) -> bool {
    ids.iter().any(|candidate| same(candidate, id))
}

/// `ids` in the order of `visible`, any not listed there after them in their own order.
fn ordered(ids: Vec<String>, visible: &[String]) -> Vec<String> {
    let mut result: Vec<String> = visible.iter().filter(|id| contains(&ids, id)).cloned().collect();
    for id in ids {
        if !contains(&result, &id) {
            result.push(id);
        }
    }
    result
}

/// A click on the row of `clicked`. `favorite` is a Favorite's tile, which picks nothing; `visible` lists the tab
/// rows the selected Space shows, in order; `shown` is the tab on screen.
#[uniffi::export(name = "core_sidebar_pick_click")]
pub fn pick_click(
    pick: CoreSidebarPick,
    click: CoreSidebarClick,
    clicked: String,
    favorite: bool,
    shown: Option<String>,
    visible: Vec<String>,
) -> CoreSidebarClickResult {
    if favorite || click == CoreSidebarClick::Plain {
        let anchor_id = (!favorite).then_some(clicked);
        return CoreSidebarClickResult { pick: CoreSidebarPick { tab_ids: Vec::new(), anchor_id }, shows_tab: true };
    }
    let mut tab_ids = pick.tab_ids;
    let mut anchor_id = pick.anchor_id;
    match click {
        CoreSidebarClick::Extend => {
            let Some(end) = visible.iter().position(|id| same(id, &clicked)) else {
                return CoreSidebarClickResult { pick: CoreSidebarPick { tab_ids, anchor_id }, shows_tab: false };
            };
            let anchor = anchor_id.clone().or(shown).unwrap_or_else(|| clicked.clone());
            let start = visible.iter().position(|id| same(id, &anchor)).unwrap_or(end);
            for id in &visible[start.min(end)..=start.max(end)] {
                if !contains(&tab_ids, id) {
                    tab_ids.push(id.clone());
                }
            }
            anchor_id = Some(anchor);
        }
        CoreSidebarClick::Toggle => {
            let toggle = |id: &str, tab_ids: &mut Vec<String>, anchor_id: &mut Option<String>| {
                if !contains(&visible, id) {
                    return;
                }
                if let Some(index) = tab_ids.iter().position(|candidate| same(candidate, id)) {
                    tab_ids.remove(index);
                } else {
                    tab_ids.push(id.to_owned());
                    anchor_id.get_or_insert_with(|| id.to_owned());
                }
                if tab_ids.is_empty() {
                    *anchor_id = None;
                }
            };
            // The shown tab already looks picked, so the first Command-click starts the pick with it: dragging
            // either tab moves both.
            if tab_ids.is_empty()
                && let Some(shown) = shown.filter(|shown| !same(shown, &clicked) && contains(&visible, shown))
            {
                toggle(&shown, &mut tab_ids, &mut anchor_id);
            }
            toggle(&clicked, &mut tab_ids, &mut anchor_id);
        }
        CoreSidebarClick::Plain => unreachable!(),
    }
    CoreSidebarClickResult {
        pick: CoreSidebarPick { tab_ids: ordered(tab_ids, &visible), anchor_id },
        shows_tab: false,
    }
}

/// The pick once the sidebar changed: only tabs still among `listed` (the selected Space's pinned and other tabs)
/// stay, and the anchor only while its tab does.
#[uniffi::export(name = "core_sidebar_pick_kept")]
pub fn pick_kept(pick: CoreSidebarPick, listed: Vec<String>) -> CoreSidebarPick {
    CoreSidebarPick {
        tab_ids: pick.tab_ids.into_iter().filter(|id| contains(&listed, id)).collect(),
        anchor_id: pick.anchor_id.filter(|id| contains(&listed, id)),
    }
}

/// The tabs New Folder from `clicked`'s menu gathers: the pick, the shown tab and the clicked one, those of them
/// among `listed` (the selected Space's pinned and other tabs), in `listed`'s order.
#[uniffi::export(name = "core_sidebar_folder_creation_tabs")]
pub fn folder_creation_tabs(
    pick: CoreSidebarPick,
    clicked: String,
    shown: Option<String>,
    listed: Vec<String>,
) -> Vec<String> {
    let mut chosen = pick.tab_ids;
    chosen.extend(shown);
    chosen.push(clicked);
    listed.into_iter().filter(|id| contains(&chosen, id)).collect()
}

/// What a drag from `dragged`'s row carries: the whole pick when the tab is in it; else the tab, or every pane of
/// its Split View (`split`, empty for none), and the pick goes.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSidebarDragTabs {
    pub tab_ids: Vec<String>,
    pub keeps_pick: bool,
}

#[uniffi::export(name = "core_sidebar_drag_tabs")]
pub fn drag_tabs(pick: CoreSidebarPick, dragged: String, split: Vec<String>) -> CoreSidebarDragTabs {
    if contains(&pick.tab_ids, &dragged) {
        return CoreSidebarDragTabs { tab_ids: pick.tab_ids, keeps_pick: true };
    }
    let tab_ids = if split.is_empty() { vec![dragged] } else { split };
    CoreSidebarDragTabs { tab_ids, keeps_pick: false }
}

/// The tabs ⌘W archives: the pick when it holds more than one tab still open (`open`), else the shown tab.
#[uniffi::export(name = "core_sidebar_archive_tabs")]
pub fn archive_tabs(pick: CoreSidebarPick, shown: Option<String>, open: Vec<String>) -> Vec<String> {
    let picked: Vec<String> = open.into_iter().filter(|id| contains(&pick.tab_ids, id)).collect();
    if picked.len() > 1 {
        return picked;
    }
    shown.into_iter().collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(names: &[&str]) -> Vec<String> {
        names.iter().map(|name| (*name).to_owned()).collect()
    }

    fn pick(names: &[&str], anchor: Option<&str>) -> CoreSidebarPick {
        CoreSidebarPick { tab_ids: ids(names), anchor_id: anchor.map(str::to_owned) }
    }

    #[test]
    fn command_clicks_start_with_the_shown_tab_and_toggle() {
        let visible = ids(&["a", "b", "x", "y"]);
        let first =
            pick_click(pick(&[], None), CoreSidebarClick::Toggle, "x".into(), false, Some("a".into()), visible.clone());
        assert_eq!(first.pick, pick(&["a", "x"], Some("a")));
        assert!(!first.shows_tab);
        let second =
            pick_click(first.pick, CoreSidebarClick::Toggle, "a".into(), false, Some("a".into()), visible.clone());
        assert_eq!(second.pick, pick(&["x"], Some("a")));
        let third = pick_click(second.pick, CoreSidebarClick::Toggle, "x".into(), false, Some("a".into()), visible);
        assert_eq!(third.pick, pick(&[], None));
    }

    #[test]
    fn a_shift_click_adds_the_rows_from_the_anchor() {
        let visible = ids(&["a", "b", "x", "y"]);
        let extended =
            pick_click(pick(&["a"], Some("a")), CoreSidebarClick::Extend, "y".into(), false, None, visible.clone());
        assert_eq!(extended.pick, pick(&["a", "b", "x", "y"], Some("a")));
        // Without an anchor the shown tab is where it counts from, upward too.
        let upward =
            pick_click(pick(&[], None), CoreSidebarClick::Extend, "a".into(), false, Some("x".into()), visible);
        assert_eq!(upward.pick, pick(&["a", "b", "x"], Some("x")));
    }

    #[test]
    fn rows_the_list_does_not_show_are_never_picked() {
        let visible = ids(&["a", "b"]);
        let toggled =
            pick_click(pick(&[], None), CoreSidebarClick::Toggle, "hidden".into(), false, None, visible.clone());
        assert_eq!(toggled.pick, pick(&[], None));
        let extended =
            pick_click(pick(&["a"], Some("a")), CoreSidebarClick::Extend, "hidden".into(), false, None, visible);
        assert_eq!(extended.pick, pick(&["a"], Some("a")));
    }

    #[test]
    fn a_plain_click_or_a_favorite_starts_over_and_shows_the_tab() {
        let plain = pick_click(pick(&["a", "b"], Some("a")), CoreSidebarClick::Plain, "b".into(), false, None, vec![]);
        assert_eq!(plain, CoreSidebarClickResult { pick: pick(&[], Some("b")), shows_tab: true });
        let favorite =
            pick_click(pick(&["a", "b"], Some("a")), CoreSidebarClick::Toggle, "f".into(), true, None, vec![]);
        assert_eq!(favorite, CoreSidebarClickResult { pick: pick(&[], None), shows_tab: true });
    }

    #[test]
    fn the_pick_keeps_only_listed_tabs() {
        assert_eq!(pick_kept(pick(&["a", "b"], Some("a")), ids(&["b", "c"])), pick(&["b"], None));
    }

    #[test]
    fn new_folder_gathers_the_pick_the_shown_and_the_clicked_tab() {
        let listed = ids(&["a", "b", "c", "d"]);
        assert_eq!(
            folder_creation_tabs(pick(&["d", "b"], None), "c".into(), Some("a".into()), listed.clone()),
            ids(&["a", "b", "c", "d"])
        );
        // A Favorite on screen is no row of the list.
        assert_eq!(folder_creation_tabs(pick(&[], None), "c".into(), Some("f".into()), listed), ids(&["c"]));
    }

    #[test]
    fn a_drag_carries_the_pick_or_the_tab_and_its_split() {
        assert_eq!(
            drag_tabs(pick(&["a", "b"], None), "b".into(), vec![]),
            CoreSidebarDragTabs { tab_ids: ids(&["a", "b"]), keeps_pick: true }
        );
        assert_eq!(
            drag_tabs(pick(&["a", "b"], None), "c".into(), ids(&["c", "d"])),
            CoreSidebarDragTabs { tab_ids: ids(&["c", "d"]), keeps_pick: false }
        );
        assert_eq!(
            drag_tabs(pick(&[], None), "c".into(), vec![]),
            CoreSidebarDragTabs { tab_ids: ids(&["c"]), keeps_pick: false }
        );
    }

    #[test]
    fn command_w_archives_the_pick_of_several_or_the_shown_tab() {
        let open = ids(&["a", "b", "c"]);
        assert_eq!(archive_tabs(pick(&["c", "a"], None), Some("b".into()), open.clone()), ids(&["a", "c"]));
        assert_eq!(archive_tabs(pick(&["c"], None), Some("b".into()), open.clone()), ids(&["b"]));
        assert_eq!(archive_tabs(pick(&["c", "gone"], None), None, open), Vec::<String>::new());
    }
}
