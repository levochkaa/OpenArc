//! The local tab archive's records: an entry's rules and the digest its receipt keeps, and the rules of
//! Split View groups.

use std::collections::{HashMap, HashSet};

use sha2::{Digest, Sha256};

use crate::split_view::{self, CoreSplitTab};

use super::codec;
use super::json::Format;
use super::model::*;
use super::text::{canonical, same};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidEntry;

pub fn validate(entry: &CoreTabArchiveEntry) -> Result<(), InvalidEntry> {
    let tab_id = entry.tab.id.as_deref().unwrap_or_default();
    if entry.id.is_empty()
        || tab_id.is_empty()
        || entry.tab.placement != CoreTabPlacement::Temporary
        || entry.tab.url_string.is_empty()
        || !entry.archived_at.is_finite()
    {
        return Err(InvalidEntry);
    }
    if let Some(group) = &entry.group {
        let mut ids = HashSet::new();
        let tabs_valid = group.tabs.iter().all(|tab| {
            tab.id.as_deref().is_some_and(|id| !id.is_empty() && !same(id, tab_id) && ids.insert(canonical(id)))
                && !tab.url_string.is_empty()
                && tab.placement != CoreTabPlacement::App
                && (group.kind == CoreTabArchiveGroupKind::Space || tab.placement == CoreTabPlacement::SpacePinned)
        });
        if group.tabs.is_empty()
            || !tabs_valid
            || !valid_splits(group)
            || group.folders.iter().any(|folder| folder.id.is_empty())
            || (group.kind == CoreTabArchiveGroupKind::Space) != group.space.is_some()
            || (group.kind == CoreTabArchiveGroupKind::Folder && group.folders.is_empty())
        {
            return Err(InvalidEntry);
        }
    }
    Ok(())
}

/// The ids of the tabs that leave the session with the entry: the closed tab, or every tab of a deleted Space or
/// folder.
pub fn archived_tab_ids(entry: &CoreTabArchiveEntry) -> Vec<String> {
    match &entry.group {
        Some(group) => group.tabs.iter().filter_map(|tab| tab.id.clone()).collect(),
        None => entry.tab.id.clone().into_iter().collect(),
    }
}

/// The folder `folder_id` and every folder inside it, the folder first, the rest in session order.
fn folder_subtree<'a>(folders: &'a [CoreFolderSnapshot], folder_id: &str) -> Vec<&'a CoreFolderSnapshot> {
    let mut ids: Vec<&str> = vec![folder_id];
    loop {
        let before = ids.len();
        for folder in folders {
            if !ids.iter().any(|id| same(id, &folder.id))
                && folder.parent_folder_id.as_deref().is_some_and(|parent| ids.iter().any(|id| same(id, parent)))
            {
                ids.push(&folder.id);
            }
        }
        if ids.len() == before {
            break;
        }
    }
    let Some(root) = folders.iter().find(|folder| same(&folder.id, folder_id)) else { return Vec::new() };
    std::iter::once(root)
        .chain(
            folders.iter().filter(|folder| !same(&folder.id, folder_id) && ids.iter().any(|id| same(id, &folder.id))),
        )
        .collect()
}

/// Apply the same container and membership rules as the sidebar. Never copy a partial group's
/// title, icon or focus into the archive of a different container.
fn contained_splits(groups: &[CoreTabSplitGroup], tabs: &[CoreTabSnapshot]) -> Vec<CoreTabSplitGroup> {
    if groups.is_empty() {
        return Vec::new();
    }
    let members: Vec<_> = tabs
        .iter()
        .filter_map(|tab| {
            let id = tab.id.clone()?;
            Some(CoreSplitTab {
                id: id.clone(),
                sync_id: id,
                space_id: tab.space_id.clone().unwrap_or_else(|| DEFAULT_SPACE_ID.into()),
                placement: tab.placement,
                pinned_folder_id: tab.pinned_folder_id.clone(),
            })
        })
        .collect();
    // validated keeps the original order, but can shorten a split when a member is missing.
    let mut originals = groups.iter();
    split_view::validated(groups, &members)
        .into_iter()
        .filter(|split| {
            !split.id.is_empty()
                && originals.find(|old| old.id == split.id).is_some_and(|old| old.tab_ids == split.tab_ids)
        })
        .collect()
}

fn valid_splits(group: &CoreTabArchiveGroup) -> bool {
    let splits = group.split_groups.as_deref().unwrap_or_default();
    let kept = contained_splits(splits, &group.tabs);
    kept.len() == splits.len()
        && kept.iter().zip(splits).all(|(valid, split)| {
            valid.focused_tab_id == split.focused_tab_id && valid.fractions.is_some() == split.fractions.is_some()
        })
}

/// Delete Space or Delete Folder: the entry that keeps what goes, made from the session before it goes. The
/// group's tabs are a Space's tabs but its Favorites, or a folder's pinned tabs and those of the folders inside it.
/// `None` when the session has no such Space or folder; an entry whose group has no tab is not valid to archive,
/// though it still serves Undo.
#[uniffi::export(name = "core_tab_archive_group_entry")]
pub fn tab_archive_group_entry(
    snapshot: CoreSessionSnapshot,
    kind: CoreTabArchiveGroupKind,
    container_id: String,
    entry_id: String,
    archived_at: f64,
) -> Option<CoreTabArchiveEntry> {
    let all_folders = snapshot.pinned_tab_folders.unwrap_or_default();
    let spaces = snapshot.spaces.unwrap_or_default();
    let (title, icon, space, space_index, folders, space_id): (
        String,
        Option<String>,
        _,
        _,
        Vec<CoreFolderSnapshot>,
        String,
    ) = match kind {
        CoreTabArchiveGroupKind::Space => {
            let index = spaces.iter().position(|space| same(&space.id, &container_id))?;
            let space = spaces[index].clone();
            let folders = all_folders.iter().filter(|folder| same(&folder.space_id, &container_id)).cloned().collect();
            (
                space.title.clone(),
                Some(space.system_image_name.clone()),
                Some(space.clone()),
                Some(index as u32),
                folders,
                space.id,
            )
        }
        CoreTabArchiveGroupKind::Folder => {
            let folders: Vec<CoreFolderSnapshot> =
                folder_subtree(&all_folders, &container_id).into_iter().cloned().collect();
            let root = folders.first()?.clone();
            (root.title, root.system_image_name, None, None, folders, root.space_id)
        }
    };
    let tabs: Vec<CoreTabSnapshot> = snapshot
        .tabs
        .iter()
        .filter(|tab| match kind {
            CoreTabArchiveGroupKind::Space => {
                tab.placement != CoreTabPlacement::App
                    && same(tab.space_id.as_deref().unwrap_or(DEFAULT_SPACE_ID), &space_id)
            }
            CoreTabArchiveGroupKind::Folder => {
                tab.placement == CoreTabPlacement::SpacePinned
                    && tab
                        .pinned_folder_id
                        .as_deref()
                        .is_some_and(|folder_id| folders.iter().any(|folder| same(&folder.id, folder_id)))
            }
        })
        .cloned()
        .collect();
    let splits = contained_splits(snapshot.split_groups.as_deref().unwrap_or_default(), &tabs);
    let split_groups = (!splits.is_empty()).then_some(splits);
    let first = tabs.first();
    let tab = CoreTabSnapshot {
        id: Some(entry_id.clone()),
        url_string: first
            .map(|tab| tab.pinned_url_string.clone().unwrap_or_else(|| tab.url_string.clone()))
            .unwrap_or_default(),
        pinned_url_string: None,
        user_title_override: None,
        placement: CoreTabPlacement::Temporary,
        space_id: Some(space_id),
        pinned_folder_id: None,
        pinned_sibling_rank: None,
        last_activity_timestamp: Some(archived_at),
        page_title: first.and_then(|tab| tab.page_title.clone()),
        system_image_name: first.and_then(|tab| tab.system_image_name.clone()),
    };
    Some(CoreTabArchiveEntry {
        id: entry_id,
        tab,
        archived_at,
        title: Some(title.clone()),
        closed_by: Some(CoreTabArchiveCloseKind::DeletedContainer),
        group: Some(CoreTabArchiveGroup {
            kind,
            title,
            system_image_name: icon,
            space,
            space_index,
            folders,
            tabs,
            split_groups,
        }),
    })
}

/// A deleted Space or folder brought back, with new ids for the Space, its folders and its tabs.
#[derive(Clone, Debug, uniffi::Record)]
pub struct CoreTabArchiveGroupRestore {
    pub space: Option<CoreSpaceSnapshot>,
    pub folders: Vec<CoreFolderSnapshot>,
    pub tabs: Vec<CoreTabSnapshot>,
    pub split_groups: Vec<CoreTabSplitGroup>,
    /// When the first Today row is a split, show its remembered pane on opening the restored Space.
    pub focused_today_tab_id: Option<String>,
}

/// Restore or Undo of a deleted Space or folder. `fresh_ids` gives new ids in order: the Space's (a Space only),
/// then one per folder, one per tab and one per split. A Space comes back as itself. A folder comes back in
/// `space_id`, inside `parent_folder_id` if given, else at the top level. Folders and tabs keep their order, ranks
/// and titles; Today tabs come back as just used, so they are not archived again at once. `None` without enough
/// ids, or for a folder without a Space to go to.
#[uniffi::export(name = "core_tab_archive_group_restore")]
pub fn tab_archive_group_restore(
    group: CoreTabArchiveGroup,
    fresh_ids: Vec<String>,
    space_id: Option<String>,
    parent_folder_id: Option<String>,
    now: f64,
) -> Option<CoreTabArchiveGroupRestore> {
    let space_count = usize::from(group.kind == CoreTabArchiveGroupKind::Space);
    let splits = group.split_groups.as_deref().unwrap_or_default();
    if fresh_ids.len() < space_count + group.folders.len() + group.tabs.len() + splits.len()
        || fresh_ids.iter().any(String::is_empty)
        || !valid_splits(&group)
    {
        return None;
    }
    // Old identities can have permanent sync tombstones. Reuse would silently drop the restored rows.
    let mut used = HashSet::new();
    for id in group
        .space
        .iter()
        .map(|space| &space.id)
        .chain(group.folders.iter().map(|folder| &folder.id))
        .chain(group.tabs.iter().filter_map(|tab| tab.id.as_ref()))
        .chain(splits.iter().map(|split| &split.id))
    {
        used.insert(canonical(id));
    }
    if !now.is_finite() || fresh_ids.iter().any(|id| !used.insert(canonical(id))) {
        return None;
    }
    let mut ids = fresh_ids.into_iter();
    let (mut space, space_id) = match group.kind {
        CoreTabArchiveGroupKind::Space => {
            let space = group.space.clone()?;
            let id = ids.next()?;
            (Some(CoreSpaceSnapshot { id: id.clone(), selected_tab_index: None, ..space }), id)
        }
        CoreTabArchiveGroupKind::Folder => (None, space_id.filter(|id| !id.is_empty())?),
    };
    let folder_ids: Vec<(String, String)> =
        group.folders.iter().map(|folder| (folder.id.clone(), ids.next().unwrap_or_default())).collect();
    let mapped = |old: &str| folder_ids.iter().find(|(from, _)| same(from, old)).map(|(_, to)| to.clone());
    let folders = group
        .folders
        .iter()
        .enumerate()
        .map(|(index, folder)| CoreFolderSnapshot {
            id: folder_ids[index].1.clone(),
            space_id: space_id.clone(),
            parent_folder_id: if group.kind == CoreTabArchiveGroupKind::Folder && index == 0 {
                parent_folder_id.clone()
            } else {
                folder.parent_folder_id.as_deref().and_then(mapped)
            },
            ..folder.clone()
        })
        .collect();
    let tabs: Vec<_> = group
        .tabs
        .iter()
        .map(|tab| {
            let folder = tab.pinned_folder_id.as_deref().and_then(mapped);
            let pinned = tab.placement == CoreTabPlacement::SpacePinned;
            CoreTabSnapshot {
                id: ids.next(),
                space_id: Some(space_id.clone()),
                pinned_folder_id: if pinned { folder } else { None },
                last_activity_timestamp: if pinned { tab.last_activity_timestamp } else { Some(now) },
                ..tab.clone()
            }
        })
        .collect();
    let tab_ids: HashMap<_, _> = group
        .tabs
        .iter()
        .zip(&tabs)
        .filter_map(|(old, new)| Some((canonical(old.id.as_deref()?), new.id.as_ref()?)))
        .collect();
    let remap = |old: &String| tab_ids.get(&canonical(old)).map(|id| (*id).clone());
    let mut split_groups = Vec::with_capacity(splits.len());
    for split in splits {
        split_groups.push(CoreTabSplitGroup {
            id: ids.next()?,
            tab_ids: split.tab_ids.iter().map(remap).collect::<Option<_>>()?,
            focused_tab_id: split.focused_tab_id.as_ref().and_then(remap),
            ..split.clone()
        });
    }
    let focused_today_tab_id = tabs
        .iter()
        .find(|tab| tab.placement == CoreTabPlacement::Temporary)
        .and_then(|tab| tab.id.as_ref())
        .and_then(|first| split_groups.iter().find(|split| split.tab_ids.contains(first)))
        .and_then(|split| split.focused_tab_id.clone());
    if let (Some(space), Some(focused)) = (&mut space, &focused_today_tab_id) {
        // The first save precedes the live selection. Session indices count pinned rows before Today.
        let pinned = tabs.iter().filter(|tab| tab.placement == CoreTabPlacement::SpacePinned).count();
        space.selected_tab_index = tabs
            .iter()
            .filter(|tab| tab.placement == CoreTabPlacement::Temporary)
            .position(|tab| tab.id.as_ref() == Some(focused))
            .map(|index| (pinned + index) as i64);
    }
    Some(CoreTabArchiveGroupRestore { space, folders, tabs, split_groups, focused_today_tab_id })
}

/// How an entry came to the Archive, for its filter: an entry from before this was kept reads as closed by hand.
#[uniffi::export(name = "core_tab_archive_entry_close_kind")]
pub fn tab_archive_entry_close_kind(entry: CoreTabArchiveEntry) -> CoreTabArchiveCloseKind {
    if entry.group.is_some() {
        return CoreTabArchiveCloseKind::DeletedContainer;
    }
    entry.closed_by.unwrap_or(if entry.id.starts_with("sync-expiry-") {
        CoreTabArchiveCloseKind::Automatic
    } else {
        CoreTabArchiveCloseKind::Manual
    })
}

/// SHA-256 of the entry as `JSONEncoder` with `[.sortedKeys, .withoutEscapingSlashes]` writes it. Stored
/// receipts hold these digests, so the bytes must stay Swift's.
pub fn fingerprint(entry: &CoreTabArchiveEntry) -> Result<[u8; 32], InvalidEntry> {
    let bytes = codec::archive_entry(entry).write(Format::SORTED_UNESCAPED).map_err(|_| InvalidEntry)?;
    Ok(Sha256::digest(bytes).into())
}

pub fn sha256(bytes: &[u8]) -> [u8; 32] {
    Sha256::digest(bytes).into()
}

/// Pane fractions must name every pane, be finite and positive, and sum to 1.
pub fn valid_fractions(fractions: Option<Vec<f64>>, count: usize) -> Option<Vec<f64>> {
    let fractions = fractions?;
    if fractions.len() != count
        || count <= 1
        || !fractions.iter().all(|fraction| fraction.is_finite() && *fraction > 0.0)
    {
        return None;
    }
    let total: f64 = fractions.iter().sum();
    if !total.is_finite() || total <= 0.0 {
        return None;
    }
    Some(fractions.iter().map(|fraction| fraction / total).collect())
}

/// A group as its initializer keeps it: valid fractions, and a focused tab that is a member.
pub fn normalized_group(group: CoreTabSplitGroup) -> CoreTabSplitGroup {
    let fractions = valid_fractions(group.fractions, group.tab_ids.len());
    let focused_tab_id = group.focused_tab_id.filter(|focused| group.tab_ids.iter().any(|id| same(id, focused)));
    CoreTabSplitGroup { fractions, focused_tab_id, ..group }
}

/// The group with only members still present, or `None` below two panes.
pub fn keeping(group: &CoreTabSplitGroup, existing: &HashSet<String>) -> Option<CoreTabSplitGroup> {
    let mut seen = HashSet::new();
    let members: Vec<String> =
        group.tab_ids.iter().filter(|id| existing.contains(*id) && seen.insert((*id).clone())).cloned().collect();
    if members.len() < 2 {
        return None;
    }
    if members == group.tab_ids {
        return Some(group.clone());
    }
    Some(normalized_group(CoreTabSplitGroup {
        id: group.id.clone(),
        tab_ids: members,
        orientation: group.orientation,
        fractions: None,
        focused_tab_id: group.focused_tab_id.clone(),
        title: group.title.clone(),
        system_image_name: group.system_image_name.clone(),
    }))
}

/// The Archive entry for a small window's page as the window closes: a Today tab of `space_id` with the page's address
/// and title, as if it had been one. `None` for a page with nothing to bring back (blank, an internal page, a sign-in
/// left half done is the caller's to leave out).
#[uniffi::export(name = "core_small_window_archive_entry")]
pub fn small_window_archive_entry(
    entry_id: String,
    tab_id: String,
    url: String,
    title: Option<String>,
    space_id: Option<String>,
    archived_at: f64,
) -> Option<CoreTabArchiveEntry> {
    let lowered = url.to_ascii_lowercase();
    if url.trim().is_empty() || !(lowered.starts_with("http://") || lowered.starts_with("https://")) {
        return None;
    }
    let title = title.map(|title| title.trim().to_owned()).filter(|title| !title.is_empty());
    let entry = CoreTabArchiveEntry {
        id: entry_id,
        tab: CoreTabSnapshot {
            id: Some(tab_id),
            url_string: url,
            pinned_url_string: None,
            user_title_override: None,
            placement: CoreTabPlacement::Temporary,
            space_id,
            pinned_folder_id: None,
            pinned_sibling_rank: None,
            last_activity_timestamp: Some(archived_at),
            page_title: title.clone(),
            system_image_name: None,
        },
        archived_at,
        title,
        closed_by: Some(CoreTabArchiveCloseKind::Manual),
        group: None,
    };
    validate(&entry).is_ok().then_some(entry)
}

#[uniffi::export(name = "core_tab_archive_entry_is_valid")]
pub fn tab_archive_entry_is_valid(entry: CoreTabArchiveEntry) -> bool {
    validate(&entry).is_ok()
}

/// Valid pane fractions, scaled to sum to 1, or `None`.
#[uniffi::export(name = "core_tab_split_valid_fractions")]
pub fn tab_split_valid_fractions(fractions: Option<Vec<f64>>, count: u32) -> Option<Vec<f64>> {
    valid_fractions(fractions, count as usize)
}

/// Foundation's case- and diacritic-insensitive folding of archive search text.
#[uniffi::export(name = "core_fold_search")]
pub fn core_fold_search(text: String) -> String {
    super::text::fold_search(&text)
}
