//! A phone or tablet window's tab lists: the order its switcher lists tabs in, and an iPad sidebar's rows.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};

use crate::sync::model::{CoreSessionSnapshot, CoreTabPlacement};

/// A tab the switcher may list.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSwitcherTab {
    pub id: String,
    /// Not pinned and not an app tab.
    pub temporary: bool,
    /// A saved tab this window has not loaded.
    pub unloaded: bool,
    /// Seconds since 1970 the tab was last used, 0 when the profile has no record.
    pub activity: f64,
}

/// The switcher's tabs, the oldest first, as positions in `tabs`: the ones this window showed, by last
/// selection, after them the rest by activity and then by their order. Pinned and app tabs come only when this
/// window showed and loaded them. `recent` lists the shown tabs, the latest first.
#[uniffi::export(name = "core_mobile_switcher_order")]
pub fn mobile_switcher_order(tabs: Vec<CoreSwitcherTab>, recent: Vec<String>) -> Vec<u32> {
    let mut rank = HashMap::new();
    for (index, id) in recent.iter().enumerate() {
        rank.entry(id.as_str()).or_insert(index);
    }
    let mut order = HashMap::new();
    for (index, tab) in tabs.iter().enumerate() {
        order.entry(tab.id.as_str()).or_insert(index);
    }
    let mut listed: Vec<u32> = (0..tabs.len() as u32)
        .filter(|&index| {
            let tab = &tabs[index as usize];
            tab.temporary || (rank.contains_key(tab.id.as_str()) && !tab.unloaded)
        })
        .collect();
    listed.sort_by(|&lhs, &rhs| {
        let (lhs, rhs) = (&tabs[lhs as usize], &tabs[rhs as usize]);
        match (rank.get(lhs.id.as_str()), rank.get(rhs.id.as_str())) {
            (Some(left), Some(right)) => right.cmp(left),
            (None, Some(_)) => Ordering::Less,
            (Some(_), None) => Ordering::Greater,
            (None, None) => {
                if lhs.activity == rhs.activity {
                    order[lhs.id.as_str()].cmp(&order[rhs.id.as_str()])
                } else {
                    lhs.activity.partial_cmp(&rhs.activity).unwrap_or(Ordering::Equal)
                }
            }
        }
    });
    listed
}

/// A row of an iPad's sidebar.
#[derive(Clone, Debug, PartialEq, uniffi::Enum)]
pub enum CoreIpadSidebarRow {
    Tab { id: String, depth: u32 },
    Folder { id: String, depth: u32 },
}

/// An iPad sidebar's rows for a Space, in three sections: app tabs, pinned tabs and folders in their tree, and
/// Today. Only `available` tabs show, and only inside folders that are open in the session or in `expanded`.
#[uniffi::export(name = "core_ipad_sidebar_rows")]
pub fn ipad_sidebar_rows(
    snapshot: CoreSessionSnapshot,
    default_space_title: String,
    space_id: Option<String>,
    available: Vec<String>,
    expanded: Vec<String>,
) -> Vec<Vec<CoreIpadSidebarRow>> {
    let mut folders = HashMap::new();
    for folder in snapshot.pinned_tab_folders.iter().flatten() {
        folders.entry(folder.id.as_str()).or_insert(folder);
    }
    let available: HashSet<&str> = available.iter().map(String::as_str).collect();
    let expanded: HashSet<&str> = expanded.iter().map(String::as_str).collect();
    // How deep a row under `parent` sits, or `None` when a folder above it is closed.
    let depth = |parent: Option<&str>| -> Option<u32> {
        let mut next = parent;
        let mut depth = 0;
        let mut seen = HashSet::new();
        while let Some(id) = next {
            let folder =
                folders.get(id).filter(|folder| seen.insert(id) && (folder.is_expanded || expanded.contains(id)))?;
            depth += 1;
            next = folder.parent_folder_id.as_deref();
        }
        Some(depth)
    };
    let mut sections = vec![Vec::new(), Vec::new(), Vec::new()];
    for change in crate::sync::folders::canonical_changes(&snapshot, &default_space_title) {
        if let Some(folder) = change.folder_data.as_ref().filter(|folder| Some(&folder.space_id) == space_id.as_ref())
            && let Some(depth) = depth(folder.parent_folder_id.as_deref())
        {
            sections[1].push(CoreIpadSidebarRow::Folder { id: change.entity_id, depth });
        } else if let Some(tab) = &change.tab_data
            && available.contains(change.entity_id.as_str())
        {
            match tab.placement {
                CoreTabPlacement::App => sections[0].push(CoreIpadSidebarRow::Tab { id: change.entity_id, depth: 0 }),
                CoreTabPlacement::SpacePinned => {
                    if let Some(depth) = depth(tab.pinned_folder_id.as_deref()) {
                        sections[1].push(CoreIpadSidebarRow::Tab { id: change.entity_id, depth });
                    }
                }
                CoreTabPlacement::Temporary => {
                    sections[2].push(CoreIpadSidebarRow::Tab { id: change.entity_id, depth: 0 })
                }
            }
        }
    }
    sections
}

#[cfg(test)]
mod fixture_tests;
