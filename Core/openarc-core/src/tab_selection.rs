//! Which tab a window shows next. A Space's rows run pinned tabs first, then temporary tabs; Favorites have
//! no row. Closing the shown tab moves to its split pane, else to the latest selected tab still in the
//! sidebar, else to the row that takes its place. Tabs and Spaces are named by their local IDs.
//!
//! The window's tabs live in a `CoreTabList` the app keeps in step by replacing the range that changed, so
//! a choice reads them without crossing the bridge again.

use std::sync::{Arc, Mutex, MutexGuard, PoisonError};

use unicode_segmentation::UnicodeSegmentation;

use crate::fasthash::{FastMap, FastSet};
use crate::split_view::{CoreSplitTab, sibling_after_closing};
use crate::sync::model::{CoreTabPlacement, CoreTabSplitGroup};
use crate::sync::text::{canonical, has_prefix, same};

/// A tab as the window's choices read it.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreListedTab {
    pub tab: CoreSplitTab,
    /// The engine finished creating its page.
    pub ready: bool,
    /// Seconds on one clock.
    pub last_activity: f64,
    /// The page it shows.
    pub url: String,
    /// The page a pinned tab or Favorite comes back to.
    pub pinned_url: Option<String>,
}

/// A listed tab on the heap, so inserting or removing a row moves pointers, not records.
pub(crate) type Listed = Box<CoreListedTab>;

/// The Space's rows in sidebar order. `extra` joins its section's end when no tab of the Space has its ID.
fn sidebar_tabs<'a>(tabs: &'a [Listed], space_id: &str, extra: Option<&'a CoreSplitTab>) -> Vec<&'a CoreSplitTab> {
    let mut space_tabs: Vec<&CoreSplitTab> = tabs
        .iter()
        .map(|listed| &listed.tab)
        .filter(|tab| tab.placement != CoreTabPlacement::App && same(&tab.space_id, space_id))
        .collect();
    if let Some(extra) = extra
        && !space_tabs.iter().any(|tab| same(&tab.id, &extra.id))
    {
        space_tabs.push(extra);
    }
    let pinned = space_tabs.iter().filter(|tab| tab.placement == CoreTabPlacement::SpacePinned);
    let temporary = space_tabs.iter().filter(|tab| tab.placement == CoreTabPlacement::Temporary);
    pinned.chain(temporary).copied().collect()
}

fn canonical_set(ids: &[String]) -> FastSet<String> {
    ids.iter().map(|id| canonical(id).into_owned()).collect()
}

/// The split pane that takes over, read from the closing tab's group only.
fn split_sibling(
    tabs: &[Listed],
    groups: &[CoreTabSplitGroup],
    closing: &CoreSplitTab,
    excluded: &[String],
) -> Option<String> {
    let group = groups.iter().find(|group| group.tab_ids.iter().any(|id| same(id, &closing.sync_id)))?;
    let members = canonical_set(&group.tab_ids);
    let candidates: Vec<CoreSplitTab> = tabs
        .iter()
        .filter(|listed| members.contains(canonical(&listed.tab.sync_id).as_ref()))
        .map(|listed| listed.tab.clone())
        .collect();
    sibling_after_closing(std::slice::from_ref(group), &candidates, closing, excluded)
}

fn tab_after_closing(
    tabs: &[Listed],
    groups: &[CoreTabSplitGroup],
    history: &[String],
    closing: Option<&CoreSplitTab>,
    selected_space_id: Option<&str>,
    excluded: &[String],
) -> Option<String> {
    let Some(closing) = closing else {
        return sidebar_tabs(tabs, selected_space_id?, None).first().map(|tab| tab.id.clone());
    };
    if let Some(sibling) = split_sibling(tabs, groups, closing, excluded) {
        return Some(sibling);
    }
    let excluded = canonical_set(excluded);
    let visible: Vec<&CoreSplitTab> = sidebar_tabs(tabs, &closing.space_id, None)
        .into_iter()
        .filter(|tab| !excluded.contains(canonical(&tab.id).as_ref()))
        .collect();
    let recent = canonical_set(history);
    let recent_visible: FastSet<String> = visible
        .iter()
        .map(|tab| canonical(&tab.id))
        .filter(|id| recent.contains(id.as_ref()))
        .map(std::borrow::Cow::into_owned)
        .collect();
    if let Some(previous) =
        history.iter().rev().find(|id| recent_visible.contains(canonical(id).as_ref()) && !same(id, &closing.id))
    {
        return Some(previous.clone());
    }
    let first = || visible.first().map(|tab| tab.id.clone());
    let Some(index) =
        sidebar_tabs(tabs, &closing.space_id, Some(closing)).iter().position(|tab| same(&tab.id, &closing.id))
    else {
        return first();
    };
    visible
        .get(index)
        .or_else(|| index.checked_sub(1).and_then(|before| visible.get(before)))
        .map_or_else(first, |tab| Some(tab.id.clone()))
}

/// A Space whose shown tab is chosen again, after a restore or a remote change.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSpaceTabChoice {
    pub space_id: String,
    /// The tab it shows now, kept while it has a row.
    pub current: Option<String>,
    /// The row it showed, as recorded.
    pub index: Option<i64>,
    /// Old sessions recorded one index into all tabs, for the selected Space only.
    pub window_index: Option<i64>,
}

fn space_selected_tabs(tabs: &[Listed], spaces: &[CoreSpaceTabChoice], without_page: &[String]) -> Vec<Option<String>> {
    let without_page = canonical_set(without_page);
    let row = |index: Option<i64>| index.and_then(|index| usize::try_from(index).ok());
    spaces
        .iter()
        .map(|space| {
            let visible = sidebar_tabs(tabs, &space.space_id, None);
            if let Some(current) = &space.current
                && visible.iter().any(|tab| same(&tab.id, current))
            {
                return Some(current.clone());
            }
            let window = || {
                let tab = &tabs.get(row(space.window_index)?)?.tab;
                same(&tab.space_id, &space.space_id).then(|| tab.id.clone())
            };
            row(space.index).and_then(|index| visible.get(index)).map(|tab| tab.id.clone()).or_else(window).or_else(
                || {
                    visible
                        .iter()
                        .find(|tab| !without_page.contains(canonical(&tab.id).as_ref()))
                        .map(|tab| tab.id.clone())
                },
            )
        })
        .collect()
}

fn space_shown_tab(
    tabs: &[Listed],
    space_id: &str,
    remembered: Option<String>,
    without_page: &[String],
) -> Option<String> {
    if let Some(remembered) = remembered
        && tabs.iter().any(|listed| same(&listed.tab.id, &remembered) && same(&listed.tab.space_id, space_id))
    {
        return Some(remembered);
    }
    let without_page = canonical_set(without_page);
    sidebar_tabs(tabs, space_id, None)
        .into_iter()
        .find(|tab| !without_page.contains(canonical(&tab.id).as_ref()))
        .map(|tab| tab.id.clone())
}

/// A Space and the tab it shows or remembers.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreSpaceShownTab {
    pub space_id: String,
    pub tab_id: Option<String>,
}

fn space_selected_tab_indices(tabs: &[Listed], spaces: &[CoreSpaceShownTab]) -> Vec<Option<u32>> {
    spaces
        .iter()
        .map(|space| {
            let selected = space.tab_id.as_deref()?;
            sidebar_tabs(tabs, &space.space_id, None)
                .iter()
                .position(|tab| same(&tab.id, selected))
                .and_then(|index| u32::try_from(index).ok())
        })
        .collect()
}

pub const WARM_TAB_LIMIT: usize = 4;

fn warm_tab_ids(tabs: &[Listed], spaces: &[CoreSpaceShownTab], selected_space_id: Option<&str>) -> Vec<String> {
    let mut warm: Vec<&Listed> = spaces
        .iter()
        .filter(|space| !selected_space_id.is_some_and(|selected| same(&space.space_id, selected)))
        .filter_map(|space| {
            let id = space.tab_id.as_deref()?;
            tabs.iter().find(|listed| same(&listed.tab.id, id))
        })
        .filter(|listed| listed.ready)
        .collect();
    warm.sort_by(|left, right| right.last_activity.total_cmp(&left.last_activity));
    warm.into_iter().take(WARM_TAB_LIMIT).map(|listed| listed.tab.id.clone()).collect()
}

/// A tab as extensions see it; its index is its place in the report.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreExtensionTabReport {
    /// The tab's place in the list.
    pub position: u32,
    pub is_active: bool,
    pub is_pinned: bool,
}

fn extension_tab_reports(tabs: &[Listed], selected_tab_id: Option<&str>) -> Vec<CoreExtensionTabReport> {
    tabs.iter()
        .enumerate()
        .filter(|(_, listed)| listed.ready)
        .map(|(position, listed)| CoreExtensionTabReport {
            position: u32::try_from(position).unwrap_or(u32::MAX),
            is_active: selected_tab_id.is_some_and(|selected| same(&listed.tab.id, selected)),
            is_pinned: listed.tab.placement != CoreTabPlacement::Temporary,
        })
        .collect()
}

/// A card of the tab switcher: a tab, or a Split View with its panes in pane order.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreSwitcherCard {
    /// The tab's place in the list.
    pub position: u32,
    /// The panes' places in the list when the tab is in a Split View of more than one pane.
    pub panes: Vec<u32>,
}

/// The first place of each tab ID, by canonical ID.
fn first_positions<'a>(
    tabs: &'a [Listed],
    key: impl Fn(&'a CoreSplitTab) -> &'a str,
) -> FastMap<std::borrow::Cow<'a, str>, usize> {
    let mut positions = FastMap::default();
    for (position, listed) in tabs.iter().enumerate() {
        positions.entry(canonical(key(&listed.tab))).or_insert(position);
    }
    positions
}

fn switcher_cards(
    tabs: &[Listed],
    selected: Option<&str>,
    recent: &[String],
    unavailable: &[String],
    groups: &[CoreTabSplitGroup],
    limit: usize,
) -> Vec<CoreSwitcherCard> {
    let unavailable = canonical_set(unavailable);
    let by_id = first_positions(tabs, |tab| &tab.id);
    let by_sync_id = first_positions(tabs, |tab| &tab.sync_id);
    let position = |id: &str| by_id.get(canonical(id).as_ref()).copied();
    // Every pane shown with a tab, or the tab alone outside a split.
    let panes = |id: &str| -> Vec<String> {
        let group = position(id).and_then(|position| {
            let sync_id = &tabs[position].tab.sync_id;
            groups.iter().find(|group| group.tab_ids.iter().any(|member| same(member, sync_id)))
        });
        match group {
            Some(group) => group
                .tab_ids
                .iter()
                .filter_map(|member| by_sync_id.get(canonical(member).as_ref()).map(|&at| tabs[at].tab.id.clone()))
                .collect(),
            None => vec![id.to_owned()],
        }
    };
    let Some(selected) =
        selected.filter(|selected| position(selected).is_some() && !unavailable.contains(canonical(selected).as_ref()))
    else {
        return Vec::new();
    };
    let mut seen: FastSet<String> = FastSet::default();
    let mut ordered: Vec<String> = Vec::new();
    let append = |id: &str, seen: &mut FastSet<String>, ordered: &mut Vec<String>| {
        let key = canonical(id);
        if unavailable.contains(key.as_ref()) || !seen.insert(key.into_owned()) {
            return;
        }
        // A Split View is one card: its other panes are not listed again.
        seen.extend(panes(id).iter().map(|pane| canonical(pane).into_owned()));
        ordered.push(id.to_owned());
    };
    append(selected, &mut seen, &mut ordered);
    for id in recent {
        append(id, &mut seen, &mut ordered);
    }
    let mut rest: Vec<&Listed> = tabs
        .iter()
        .filter(|listed| {
            let key = canonical(&listed.tab.id);
            !seen.contains(key.as_ref()) && !unavailable.contains(key.as_ref())
        })
        .collect();
    rest.sort_by(|left, right| right.last_activity.total_cmp(&left.last_activity));
    for listed in rest {
        append(&listed.tab.id, &mut seen, &mut ordered);
    }
    let place = |at: usize| u32::try_from(at).unwrap_or(u32::MAX);
    ordered
        .iter()
        .filter_map(|id| position(id))
        .take(limit)
        .map(|at| {
            let panes = panes(&tabs[at].tab.id);
            CoreSwitcherCard {
                position: place(at),
                panes: if panes.len() > 1 {
                    panes.iter().filter_map(|pane| position(pane)).map(place).collect()
                } else {
                    Vec::new()
                },
            }
        })
        .collect()
}

/// A window's tabs in model order.
#[derive(Default, uniffi::Object)]
pub struct CoreTabList {
    tabs: Mutex<Vec<Listed>>,
}

impl CoreTabList {
    fn tabs(&self) -> MutexGuard<'_, Vec<Listed>> {
        self.tabs.lock().unwrap_or_else(PoisonError::into_inner)
    }
}

#[uniffi::export]
impl CoreTabList {
    #[uniffi::constructor]
    pub fn new() -> Arc<Self> {
        Arc::new(Self::default())
    }

    /// Tabs `start..end` replaced by `tabs`; the range is cut to the list.
    pub fn replace(&self, start: u32, end: u32, tabs: Vec<CoreListedTab>) {
        let mut list = self.tabs();
        let end = (end as usize).min(list.len());
        let start = (start as usize).min(end);
        list.splice(start..end, tabs.into_iter().map(Box::new));
    }

    pub fn count(&self) -> u32 {
        u32::try_from(self.tabs().len()).unwrap_or(u32::MAX)
    }

    /// The tabs' IDs in order, for checks.
    pub fn ids(&self) -> Vec<String> {
        self.tabs().iter().map(|listed| listed.tab.id.clone()).collect()
    }

    /// The tab to show after `closing` goes: its split pane, else the latest selected tab with a row in its
    /// Space, else the row now at its place, else the row before. Without `closing`, the selected Space's
    /// first row. `excluded` tabs cannot take over, such as ones closing with it.
    pub fn tab_after_closing(
        &self,
        split_groups: Vec<CoreTabSplitGroup>,
        selection_history: Vec<String>,
        closing: Option<CoreSplitTab>,
        selected_space_id: Option<String>,
        excluded: Vec<String>,
    ) -> Option<String> {
        tab_after_closing(
            &self.tabs(),
            &split_groups,
            &selection_history,
            closing.as_ref(),
            selected_space_id.as_deref(),
            &excluded,
        )
    }

    /// Each Space's shown tab: the current one while it has a row, else the recorded row, else the recorded
    /// window position when that tab is the Space's, else the first row with a page.
    pub fn space_selected_tabs(
        &self,
        spaces: Vec<CoreSpaceTabChoice>,
        without_page: Vec<String>,
    ) -> Vec<Option<String>> {
        space_selected_tabs(&self.tabs(), &spaces, &without_page)
    }

    /// The tab a Space shows when it is selected: its remembered tab while that tab is still in the Space,
    /// else its first row with a page.
    pub fn space_shown_tab(
        &self,
        space_id: String,
        remembered: Option<String>,
        without_page: Vec<String>,
    ) -> Option<String> {
        space_shown_tab(&self.tabs(), &space_id, remembered, &without_page)
    }

    /// Each shown tab's row index in its Space, as sessions record it.
    pub fn space_selected_tab_indices(&self, spaces: Vec<CoreSpaceShownTab>) -> Vec<Option<u32>> {
        space_selected_tab_indices(&self.tabs(), &spaces)
    }

    /// The shown tab of each other Space, most recently used first, up to four, so the engine keeps their
    /// pages ready for a switch.
    pub fn warm_tab_ids(&self, spaces: Vec<CoreSpaceShownTab>, selected_space_id: Option<String>) -> Vec<String> {
        warm_tab_ids(&self.tabs(), &spaces, selected_space_id.as_deref())
    }

    /// The tab switcher's cards, most recently used first: the shown tab, then `recent` (latest first), then
    /// the rest by last use, up to `limit`. Tabs in `unavailable` (closing, or pinned rows and Favorites
    /// without a page) are left out, and a Split View is one card. Empty when the shown tab is unavailable.
    pub fn switcher_cards(
        &self,
        selected_tab_id: Option<String>,
        recent: Vec<String>,
        unavailable: Vec<String>,
        split_groups: Vec<CoreTabSplitGroup>,
        limit: u32,
    ) -> Vec<CoreSwitcherCard> {
        switcher_cards(&self.tabs(), selected_tab_id.as_deref(), &recent, &unavailable, &split_groups, limit as usize)
    }

    /// The tabs whose folder or kept page changes, given the window's folders: a pinned tab keeps the page it
    /// comes back to and every other tab none, and a tab stays in a folder only as a pinned tab of that
    /// folder's Space.
    pub fn folder_fixes(
        &self,
        folders: Vec<crate::session_restore::CoreFolderPlace>,
    ) -> Vec<crate::session_restore::CoreTabFolderFix> {
        crate::session_restore::tab_folder_fixes(&folders, &self.tabs())
    }

    /// The tabs after moving some to a row index of a section; `None` when the move is not allowed. One tab
    /// moves to any section; several move only into pinned rows.
    pub fn tab_move(
        &self,
        context: crate::tab_moves::CoreTabMoveContext,
        request: crate::tab_moves::CoreTabMoveRequest,
    ) -> Option<crate::tab_moves::CoreTabMove> {
        crate::tab_moves::tab_move(&self.tabs(), &context, &request)
    }

    /// The tabs after the selected Space's `tab_ids` move into the new folder `folder_id`: they go, pinned rows
    /// first, where the first of them was pinned, or after the pinned rows.
    pub fn grouping_into_folder(
        &self,
        context: crate::tab_moves::CoreTabMoveContext,
        tab_ids: Vec<String>,
        folder_id: String,
    ) -> Option<crate::tab_moves::CoreTabMove> {
        crate::tab_moves::grouping_into_folder(&self.tabs(), &context, &tab_ids, &folder_id)
    }

    /// The finished pages in order. Pages still being created have nothing for an extension to reach.
    pub fn extension_tab_reports(&self, selected_tab_id: Option<String>) -> Vec<CoreExtensionTabReport> {
        extension_tab_reports(&self.tabs(), selected_tab_id.as_deref())
    }
}

/// The item `offset` steps from `index` among `count`, wrapping around; without an index, the first item
/// going forward and the last going back.
#[uniffi::export(name = "core_wrapped_index")]
pub fn wrapped_index(index: Option<u32>, offset: i64, count: u32) -> Option<u32> {
    if count == 0 {
        return None;
    }
    let count = i64::from(count);
    let wrapped = match index {
        Some(index) => (i64::from(index) + offset % count + count) % count,
        None if offset > 0 => 0,
        None => count - 1,
    };
    u32::try_from(wrapped).ok()
}

/// The Space selected after the one at `index` is deleted: the next one, else the previous one.
#[uniffi::export(name = "core_space_after_deleting")]
pub fn space_after_deleting(index: u32, count: u32) -> Option<u32> {
    if count <= 1 {
        return None;
    }
    if index + 1 < count { Some(index + 1) } else { index.checked_sub(1) }
}

/// A title as typed, without surrounding whitespace; `None` when nothing is left.
#[uniffi::export(name = "core_trimmed_title")]
pub fn trimmed_title(title: Option<String>) -> Option<String> {
    crate::import::foundation::trimmed(&title?)
}

/// Swift's `contains` on strings: a run of the text's characters equal to the needle's.
fn contains(text: &str, needle: &str) -> bool {
    if text.is_ascii() && needle.is_ascii() && !needle.contains(['\r', '\n']) {
        return text.contains(needle);
    }
    let text: Vec<&str> = text.graphemes(true).collect();
    let needle: Vec<&str> = needle.graphemes(true).collect();
    needle.is_empty()
        || text.windows(needle.len()).any(|window| window.iter().zip(&needle).all(|(left, right)| same(left, right)))
}

/// The language Chromium's translator takes for the preferred one. It names only Chinese with a region.
#[uniffi::export(name = "core_translation_language")]
pub fn translation_language(preferred: Option<String>) -> String {
    let Some(language) = preferred.filter(|language| !language.is_empty()) else {
        return "en".to_owned();
    };
    if has_prefix(&language, "zh") {
        let traditional = ["Hant", "TW", "HK"].iter().any(|region| contains(&language, region));
        return if traditional { "zh-TW" } else { "zh-CN" }.to_owned();
    }
    language.graphemes(true).take(2).collect()
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    fn strings(value: &Value) -> Vec<String> {
        value.as_array().unwrap().iter().map(|item| item.as_str().unwrap().to_owned()).collect()
    }

    fn sidebar_tab_ids(tabs: &[Listed], space_id: &str, extra: Option<&CoreSplitTab>) -> Vec<String> {
        sidebar_tabs(tabs, space_id, extra).into_iter().map(|tab| tab.id.clone()).collect()
    }

    fn placement(name: &str) -> CoreTabPlacement {
        match name {
            "app" => CoreTabPlacement::App,
            "spacePinned" => CoreTabPlacement::SpacePinned,
            _ => CoreTabPlacement::Temporary,
        }
    }

    /// The Swift model's choices for made-up windows (`tests/fixtures/tab-selection-cases.json.gz`).
    #[test]
    #[allow(clippy::too_many_lines)]
    fn choices_match_the_swift_model() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tab-selection-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let raw = case["tabs"].as_array().unwrap();
            let tabs: Vec<CoreListedTab> = raw
                .iter()
                .map(|tab| CoreListedTab {
                    tab: CoreSplitTab {
                        id: tab["id"].as_str().unwrap().to_owned(),
                        sync_id: tab["sync"].as_str().unwrap().to_owned(),
                        space_id: tab["space"].as_str().unwrap().to_owned(),
                        placement: placement(tab["placement"].as_str().unwrap()),
                        pinned_folder_id: None,
                    },
                    ready: tab["ready"].as_bool().unwrap(),
                    last_activity: tab["activity"].as_f64().unwrap(),
                    url: String::new(),
                    pinned_url: None,
                })
                .collect();
            let plain = tabs;
            let tabs: Vec<Listed> = plain.iter().cloned().map(Box::new).collect();
            let groups: Vec<CoreTabSplitGroup> = case["groups"]
                .as_array()
                .unwrap()
                .iter()
                .map(|group| CoreTabSplitGroup {
                    id: group["id"].as_str().unwrap().to_owned(),
                    tab_ids: strings(&group["members"]),
                    orientation: crate::sync::model::CoreTabSplitOrientation::Horizontal,
                    fractions: None,
                    focused_tab_id: None,
                    title: None,
                    system_image_name: None,
                })
                .collect();
            let spaces = case["spaces"].as_array().unwrap();
            let space_ids: Vec<String> = spaces.iter().map(|space| space["id"].as_str().unwrap().to_owned()).collect();
            let remembered: Vec<Option<String>> =
                spaces.iter().map(|space| space["selected"].as_str().map(str::to_owned)).collect();
            let selected_space = case["selectedSpace"].as_str().map(str::to_owned);
            let history = strings(&case["history"]);
            let closed_pinned = strings(&case["closedPinned"]);
            let without_page: Vec<String> = closed_pinned.iter().chain(&strings(&case["closedApp"])).cloned().collect();
            let mut excluded = strings(&case["excluded"]);
            excluded.extend(closed_pinned.iter().cloned());
            let index_of = |space: &str| {
                case["indices"]
                    .as_object()
                    .unwrap()
                    .iter()
                    .find(|(key, _)| same(key, space))
                    .map(|(_, index)| index.as_i64().unwrap())
            };
            let fallback = |tabs: Vec<CoreListedTab>, closing: Option<CoreSplitTab>, excluded: Vec<String>| {
                let list = CoreTabList::new();
                list.replace(0, 0, tabs);
                list.tab_after_closing(groups.clone(), history.clone(), closing, selected_space.clone(), excluded)
            };
            let after_close: Vec<Option<String>> = (0..tabs.len())
                .map(|index| {
                    let mut gone = plain.clone();
                    let closing = gone.remove(index);
                    fallback(gone, Some(closing.tab), Vec::new())
                })
                .collect();
            let dormant: Vec<Option<String>> = plain
                .iter()
                .map(|listed| fallback(plain.clone(), Some(listed.tab.clone()), excluded.clone()))
                .collect();
            let sidebar: Vec<Value> = want["sidebar"]
                .as_array()
                .unwrap()
                .iter()
                .map(|entry| {
                    let space = entry["space"].as_str().unwrap();
                    let with = if tabs.is_empty() {
                        Vec::new()
                    } else {
                        sidebar_tab_ids(&tabs, space, Some(&tabs[tabs.len() / 2].tab))
                    };
                    json!({"space": space, "ids": sidebar_tab_ids(&tabs, space, None), "with": with})
                })
                .collect();
            let choices = |restore: bool| {
                let spaces: Vec<CoreSpaceTabChoice> = space_ids
                    .iter()
                    .zip(&remembered)
                    .map(|(space, current)| CoreSpaceTabChoice {
                        space_id: space.clone(),
                        current: if restore { None } else { current.clone() },
                        index: index_of(space),
                        window_index: if restore
                            && selected_space.as_deref().is_some_and(|selected| same(selected, space))
                        {
                            case["legacy"].as_i64()
                        } else {
                            None
                        },
                    })
                    .collect();
                space_selected_tabs(&tabs, &spaces, if restore { &[] } else { &without_page[..] })
            };
            let shown: Vec<Option<String>> = ["a", "b", "\u{e9}"]
                .iter()
                .map(|space| {
                    let remembered =
                        space_ids.iter().position(|id| same(id, space)).and_then(|index| remembered[index].clone());
                    space_shown_tab(&tabs, space, remembered, &without_page)
                })
                .collect();
            let shown_tabs: Vec<CoreSpaceShownTab> = space_ids
                .iter()
                .zip(&remembered)
                .map(|(space, tab)| CoreSpaceShownTab { space_id: space.clone(), tab_id: tab.clone() })
                .collect();
            let indices = space_selected_tab_indices(&tabs, &shown_tabs);
            let adjacent: Vec<Option<u32>> = case["adjacent"]
                .as_array()
                .unwrap()
                .iter()
                .map(|item| {
                    let current = item[0].as_u64().map(|index| u32::try_from(index).unwrap());
                    wrapped_index(current, item[1].as_i64().unwrap(), u32::try_from(item[2].as_u64().unwrap()).unwrap())
                })
                .collect();
            let count = u32::try_from(space_ids.len()).unwrap();
            let delete_after = (count > 0)
                .then(|| {
                    let at = u32::try_from(case["deleteAt"].as_u64().unwrap()).unwrap().min(count - 1);
                    space_after_deleting(at, count).map(|index| space_ids[index as usize].clone())
                })
                .flatten();
            let got = json!({
                "unknown": fallback(plain.clone(), None, Vec::new()),
                "afterClose": after_close,
                "dormant": dormant,
                "sidebar": sidebar,
                "restored": choices(true),
                "remote": choices(false),
                "shown": shown,
                "indices": indices,
                "adjacent": adjacent,
                "deleteAfter": delete_after,
                "title": trimmed_title(case["title"].as_str().map(str::to_owned)),
                "language": translation_language(case["language"].as_str().map(str::to_owned)),
                "warm": warm_tab_ids(&tabs, &shown_tabs, selected_space.as_deref()),
                "reports": extension_tab_reports(&tabs, case["selectedTab"].as_str())
                    .into_iter()
                    .enumerate()
                    .map(|(index, report)| json!({
                        "id": tabs[report.position as usize].tab.id,
                        "index": index,
                        "active": report.is_active,
                        "pinned": report.is_pinned,
                    }))
                    .collect::<Vec<_>>(),
            });
            for (field, value) in got.as_object().unwrap() {
                if *value != want[field] {
                    failures.push(format!("case {number} {field}: {value} != {}", want[field]));
                }
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(20)].join("\n")
        );
    }

    /// The Swift model's tab switcher cards for made-up windows (`tests/fixtures/tab-switcher-cases.json.gz`).
    #[test]
    fn switcher_cards_match_the_swift_model() {
        let path = std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/fixtures/tab-switcher-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(std::fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let mut failures = Vec::new();
        for (number, (case, want)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"].as_array().unwrap())
            .enumerate()
        {
            let tabs: Vec<CoreListedTab> = case["tabs"]
                .as_array()
                .unwrap()
                .iter()
                .map(|tab| CoreListedTab {
                    tab: CoreSplitTab {
                        id: tab["id"].as_str().unwrap().to_owned(),
                        sync_id: tab["sync"].as_str().unwrap().to_owned(),
                        space_id: "space".to_owned(),
                        placement: CoreTabPlacement::Temporary,
                        pinned_folder_id: None,
                    },
                    ready: true,
                    last_activity: tab["activity"].as_f64().unwrap(),
                    url: String::new(),
                    pinned_url: None,
                })
                .collect();
            let groups: Vec<CoreTabSplitGroup> = case["groups"]
                .as_array()
                .unwrap()
                .iter()
                .map(|group| CoreTabSplitGroup {
                    id: group["id"].as_str().unwrap().to_owned(),
                    tab_ids: strings(&group["members"]),
                    orientation: crate::sync::model::CoreTabSplitOrientation::Horizontal,
                    fractions: None,
                    focused_tab_id: None,
                    title: None,
                    system_image_name: None,
                })
                .collect();
            let tabs: Vec<Listed> = tabs.into_iter().map(Box::new).collect();
            let mut unavailable = strings(&case["blocking"]);
            unavailable.extend(strings(&case["closedApp"]));
            unavailable.extend(strings(&case["closedPinned"]));
            let cards: Vec<Value> = switcher_cards(
                &tabs,
                case["selected"].as_str(),
                &strings(&case["recent"]),
                &unavailable,
                &groups,
                5,
            )
            .into_iter()
            .map(|card| {
                json!({
                    "id": tabs[card.position as usize].tab.id,
                    "panes": card.panes.iter().map(|&pane| tabs[pane as usize].tab.id.clone()).collect::<Vec<_>>(),
                })
            })
            .collect();
            if Value::from(cards.clone()) != want["cards"] {
                failures.push(format!("case {number}: {} != {}", Value::from(cards), want["cards"]));
            }
        }
        assert!(
            failures.is_empty(),
            "{} mismatches:\n{}",
            failures.len(),
            failures[..failures.len().min(20)].join("\n")
        );
    }
}
