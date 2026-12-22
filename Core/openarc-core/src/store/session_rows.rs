//! The session's rows: Spaces, pinned folders, tabs and Split View groups, in sidebar order.

use std::collections::HashSet;

use rusqlite::{Connection, OptionalExtension, params};

use crate::sync::archive;
use crate::sync::codec;
use crate::sync::json::{self, Format};
use crate::sync::model::*;
use crate::sync::text::{canonical, same, same_option};
use crate::sync::uuid;

use super::Result;
use super::migrations::SPLIT_GROUPS_TABLE;

pub fn has_column(db: &Connection, table: &str, column: &str) -> Result<bool> {
    let mut statement = db.prepare(&format!("PRAGMA table_info(\"{table}\")"))?;
    let names: Vec<String> = statement.query_map([], |row| row.get("name"))?.collect::<rusqlite::Result<_>>()?;
    Ok(names.iter().any(|name| name == column))
}

pub fn table_exists(db: &Connection, table: &str) -> Result<bool> {
    Ok(db
        .query_row("SELECT 1 FROM sqlite_master WHERE type = 'table' AND name = ?", [table], |_| Ok(()))
        .optional()?
        .is_some())
}

fn placement(raw: &str) -> CoreTabPlacement {
    match raw {
        "spacePinned" => CoreTabPlacement::SpacePinned,
        "app" => CoreTabPlacement::App,
        _ => CoreTabPlacement::Temporary,
    }
}

/// The stored session, or `None` when there are neither tabs nor Spaces.
pub fn read(db: &Connection) -> Result<Option<CoreSessionSnapshot>> {
    let page_titles = has_column(db, "browser_tabs", "page_title")?;
    let icons = has_column(db, "browser_tabs", "system_image_name")?;
    let tabs: Vec<CoreTabSnapshot> = {
        let mut statement = db.prepare(&format!(
            "SELECT id, url_string, pinned_url_string, user_title_override, placement, space_id,
       pinned_folder_id, last_activity_timestamp, pinned_sibling_rank{}{}
FROM browser_tabs
ORDER BY position ASC",
            if page_titles { ", page_title" } else { "" },
            if icons { ", system_image_name" } else { "" },
        ))?;
        statement
            .query_map([], |row| {
                Ok(CoreTabSnapshot {
                    id: row.get("id")?,
                    url_string: row.get("url_string")?,
                    pinned_url_string: row.get("pinned_url_string")?,
                    user_title_override: row.get("user_title_override")?,
                    placement: placement(&row.get::<_, String>("placement")?),
                    space_id: row.get("space_id")?,
                    pinned_folder_id: row.get("pinned_folder_id")?,
                    last_activity_timestamp: row.get("last_activity_timestamp")?,
                    pinned_sibling_rank: row.get("pinned_sibling_rank")?,
                    page_title: if page_titles { row.get("page_title")? } else { None },
                    system_image_name: if icons { row.get("system_image_name")? } else { None },
                })
            })?
            .collect::<rusqlite::Result<_>>()?
    };
    let space_count: i64 = db.query_row("SELECT COUNT(*) FROM browser_spaces", [], |row| row.get(0))?;
    if tabs.is_empty() && space_count == 0 {
        return Ok(None);
    }
    let colors = has_column(db, "browser_spaces", "color_name")?;
    let profiles = has_column(db, "browser_spaces", "profile_directory")?;
    let spaces: Vec<CoreSpaceSnapshot> = {
        let mut statement = db.prepare(&format!(
            "SELECT id, title, system_image_name, is_pinned_section_collapsed, selected_tab_index{}{}
FROM browser_spaces
ORDER BY position ASC",
            if colors { ", color_name" } else { "" },
            if profiles { ", profile_directory" } else { "" },
        ))?;
        statement
            .query_map([], |row| {
                Ok(CoreSpaceSnapshot {
                    id: row.get("id")?,
                    title: row.get("title")?,
                    system_image_name: row.get("system_image_name")?,
                    is_pinned_section_collapsed: row.get("is_pinned_section_collapsed")?,
                    selected_tab_index: row.get("selected_tab_index")?,
                    color_name: if colors { row.get("color_name")? } else { None },
                    profile_directory: if profiles { row.get("profile_directory")? } else { None },
                })
            })?
            .collect::<rusqlite::Result<_>>()?
    };
    let folders: Vec<CoreFolderSnapshot> = {
        let mut statement = db.prepare(
            "SELECT id, space_id, parent_folder_id, title, system_image_name, is_expanded, pinned_sibling_rank
FROM browser_pinned_tab_folders
ORDER BY position ASC",
        )?;
        statement
            .query_map([], |row| {
                Ok(CoreFolderSnapshot {
                    id: row.get("id")?,
                    space_id: row.get("space_id")?,
                    parent_folder_id: row.get("parent_folder_id")?,
                    title: row.get("title")?,
                    system_image_name: row.get("system_image_name")?,
                    is_expanded: row.get("is_expanded")?,
                    pinned_sibling_rank: row.get("pinned_sibling_rank")?,
                })
            })?
            .collect::<rusqlite::Result<_>>()?
    };
    let groups = read_split_groups(db)?;
    Ok(Some(CoreSessionSnapshot {
        spaces: (!spaces.is_empty()).then_some(spaces),
        pinned_tab_folders: (!folders.is_empty()).then_some(folders),
        tabs,
        split_groups: (!groups.is_empty()).then_some(groups),
    }))
}

/// When read() returns None, a projection still needs to remove any orphaned folders or groups.
pub(super) fn has_orphaned_rows(db: &Connection) -> Result<bool> {
    let any =
        |table: &str| db.query_row(&format!("SELECT EXISTS(SELECT 1 FROM {table})"), [], |row| row.get::<_, bool>(0));
    Ok(any("browser_pinned_tab_folders")? || (table_exists(db, SPLIT_GROUPS_TABLE)? && any(SPLIT_GROUPS_TABLE)?))
}

/// A malformed stored group is dropped instead of failing the session.
pub fn read_split_groups(db: &Connection) -> Result<Vec<CoreTabSplitGroup>> {
    if !table_exists(db, SPLIT_GROUPS_TABLE)? {
        return Ok(Vec::new());
    }
    let mut statement = db.prepare(&format!("SELECT id, payload FROM {SPLIT_GROUPS_TABLE} ORDER BY position ASC"))?;
    let rows: Vec<(String, Vec<u8>)> =
        statement.query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?.collect::<rusqlite::Result<_>>()?;
    Ok(rows
        .into_iter()
        .filter_map(|(id, payload)| {
            let group = codec::split_group(&json::parse(&payload).ok()?).ok()?;
            same(&group.id, &id).then_some(group)
        })
        .collect())
}

/// A session without split state keeps the stored groups. Either way only members still present
/// survive, and a group needs two of them.
fn write_split_groups(db: &Connection, snapshot: &CoreSessionSnapshot) -> Result<()> {
    if !table_exists(db, SPLIT_GROUPS_TABLE)? {
        return Ok(());
    }
    let groups = match &snapshot.split_groups {
        Some(groups) => groups.clone(),
        None => read_split_groups(db)?,
    };
    let tab_ids: HashSet<String> = snapshot.tabs.iter().filter_map(|tab| tab.id.clone()).collect();
    db.execute(&format!("DELETE FROM {SPLIT_GROUPS_TABLE}"), [])?;
    let mut seen: Vec<String> = Vec::new();
    let mut claimed: HashSet<String> = HashSet::new();
    let mut position = 0_i64;
    for group in groups {
        if seen.iter().any(|id| same(id, &group.id)) {
            continue;
        }
        seen.push(group.id.clone());
        let available: HashSet<String> = tab_ids.difference(&claimed).cloned().collect();
        let Some(kept) = archive::keeping(&group, &available) else { continue };
        claimed.extend(kept.tab_ids.iter().cloned());
        let payload = codec::split_group_json(&kept).write(Format::DEFAULT).unwrap_or_default();
        db.execute(
            &format!("INSERT INTO {SPLIT_GROUPS_TABLE} (id, position, payload) VALUES (?, ?, ?)"),
            params![kept.id, position, payload],
        )?;
        position += 1;
    }
    Ok(())
}

/// Replaces the stored session. Tabs without an identity get a fresh one.
pub fn write(db: &Connection, snapshot: &CoreSessionSnapshot) -> Result<()> {
    db.execute_batch("DELETE FROM browser_spaces; DELETE FROM browser_pinned_tab_folders; DELETE FROM browser_tabs;")?;
    let colors = has_column(db, "browser_spaces", "color_name")?;
    let profiles = has_column(db, "browser_spaces", "profile_directory")?;
    {
        let mut insert = db.prepare(
            "INSERT INTO browser_spaces (
  id, title, system_image_name, is_pinned_section_collapsed, selected_tab_index, position
)
VALUES (?, ?, ?, ?, ?, ?)",
        )?;
        for (index, space) in snapshot.spaces.iter().flatten().enumerate() {
            insert.execute(params![
                space.id,
                space.title,
                space.system_image_name,
                space.is_pinned_section_collapsed,
                space.selected_tab_index,
                index as i64,
            ])?;
            if colors && let Some(color) = &space.color_name {
                db.execute("UPDATE browser_spaces SET color_name = ? WHERE id = ?", params![color, space.id])?;
            }
            if profiles && let Some(profile) = &space.profile_directory {
                db.execute("UPDATE browser_spaces SET profile_directory = ? WHERE id = ?", params![profile, space.id])?;
            }
        }
    }
    {
        let mut insert = db.prepare(
            "INSERT INTO browser_pinned_tab_folders (
  id, space_id, parent_folder_id, title, system_image_name, is_expanded, position, pinned_sibling_rank
)
VALUES (?, ?, ?, ?, ?, ?, ?, ?)",
        )?;
        for (index, folder) in snapshot.pinned_tab_folders.iter().flatten().enumerate() {
            insert.execute(params![
                folder.id,
                folder.space_id,
                folder.parent_folder_id,
                folder.title,
                folder.system_image_name,
                folder.is_expanded,
                index as i64,
                folder.pinned_sibling_rank,
            ])?;
        }
    }
    let page_titles = has_column(db, "browser_tabs", "page_title")?;
    let icons = has_column(db, "browser_tabs", "system_image_name")?;
    {
        let mut insert = db.prepare(
            "INSERT INTO browser_tabs (
  id, url_string, pinned_url_string, user_title_override, placement, space_id,
  pinned_folder_id, last_activity_timestamp, position, pinned_sibling_rank
)
VALUES (?, ?, ?, ?, ?, ?, ?, ?, ?, ?)",
        )?;
        for (index, tab) in snapshot.tabs.iter().enumerate() {
            let id = tab.id.clone().unwrap_or_else(uuid::random);
            insert.execute(params![
                id,
                tab.url_string,
                tab.pinned_url_string,
                tab.user_title_override,
                codec::placement_raw(tab.placement),
                tab.space_id,
                tab.pinned_folder_id,
                tab.last_activity_timestamp,
                index as i64,
                tab.pinned_sibling_rank,
            ])?;
            if page_titles && let Some(title) = &tab.page_title {
                db.execute("UPDATE browser_tabs SET page_title = ? WHERE id = ?", params![title, id])?;
            }
            if icons && let Some(icon) = &tab.system_image_name {
                db.execute("UPDATE browser_tabs SET system_image_name = ? WHERE id = ?", params![icon, id])?;
            }
        }
    }
    write_split_groups(db, snapshot)
}

// MARK: - Swift equality

fn number(left: Option<f64>, right: Option<f64>) -> bool {
    left == right
}

/// `BrowserSpaceSessionSnapshot ==`: the color and profile are local and left out.
pub fn same_space(left: &CoreSpaceSnapshot, right: &CoreSpaceSnapshot) -> bool {
    same(&left.id, &right.id)
        && same(&left.title, &right.title)
        && same(&left.system_image_name, &right.system_image_name)
        && left.is_pinned_section_collapsed == right.is_pinned_section_collapsed
        && left.selected_tab_index == right.selected_tab_index
}

pub fn same_folder(left: &CoreFolderSnapshot, right: &CoreFolderSnapshot) -> bool {
    same(&left.id, &right.id)
        && same(&left.space_id, &right.space_id)
        && same_option(left.parent_folder_id.as_deref(), right.parent_folder_id.as_deref())
        && same(&left.title, &right.title)
        && same_option(left.system_image_name.as_deref(), right.system_image_name.as_deref())
        && left.is_expanded == right.is_expanded
        && number(left.pinned_sibling_rank, right.pinned_sibling_rank)
}

/// `BrowserTabSessionSnapshotTab ==`: the page title and icon are display data and left out.
pub fn same_tab(left: &CoreTabSnapshot, right: &CoreTabSnapshot) -> bool {
    same_option(left.id.as_deref(), right.id.as_deref())
        && same(&left.url_string, &right.url_string)
        && same_option(left.pinned_url_string.as_deref(), right.pinned_url_string.as_deref())
        && same_option(left.user_title_override.as_deref(), right.user_title_override.as_deref())
        && left.placement == right.placement
        && same_option(left.space_id.as_deref(), right.space_id.as_deref())
        && same_option(left.pinned_folder_id.as_deref(), right.pinned_folder_id.as_deref())
        && number(left.pinned_sibling_rank, right.pinned_sibling_rank)
        && number(left.last_activity_timestamp, right.last_activity_timestamp)
}

pub(super) fn same_group(left: &CoreTabSplitGroup, right: &CoreTabSplitGroup) -> bool {
    same(&left.id, &right.id)
        && left.tab_ids.len() == right.tab_ids.len()
        && left.tab_ids.iter().zip(&right.tab_ids).all(|(left, right)| same(left, right))
        && left.orientation == right.orientation
        && left.fractions == right.fractions
        && same_option(left.focused_tab_id.as_deref(), right.focused_tab_id.as_deref())
        && same_option(left.title.as_deref(), right.title.as_deref())
        && same_option(left.system_image_name.as_deref(), right.system_image_name.as_deref())
}

fn same_list<T>(left: &Option<Vec<T>>, right: &Option<Vec<T>>, equal: impl Fn(&T, &T) -> bool) -> bool {
    match (left, right) {
        (None, None) => true,
        (Some(left), Some(right)) => {
            left.len() == right.len() && left.iter().zip(right).all(|(left, right)| equal(left, right))
        }
        _ => false,
    }
}

fn same_sidebar(left: &CoreSessionSnapshot, right: &CoreSessionSnapshot) -> bool {
    same_list(&left.spaces, &right.spaces, same_space)
        && same_list(&left.pinned_tab_folders, &right.pinned_tab_folders, same_folder)
        && left.tabs.len() == right.tabs.len()
        && left.tabs.iter().zip(&right.tabs).all(|(left, right)| same_tab(left, right))
}

/// Session equality including split groups.
pub fn same_snapshot(left: &CoreSessionSnapshot, right: &CoreSessionSnapshot) -> bool {
    same_sidebar(left, right) && same_list(&left.split_groups, &right.split_groups, same_group)
}

/// For write_split_groups to leave every group intact, each must have a distinct ID and at least
/// two members. A tab ID can occur only once across all groups, including within a single group.
fn split_groups_unchanged(groups: &[CoreTabSplitGroup], tabs: &[CoreTabSnapshot]) -> bool {
    let mut available: HashSet<&str> = tabs.iter().filter_map(|tab| tab.id.as_deref()).collect();
    let mut seen = HashSet::new();
    groups.iter().all(|group| {
        seen.insert(canonical(&group.id))
            && group.tab_ids.len() >= 2
            && group.tab_ids.iter().all(|id| available.remove(id.as_str()))
    })
}

/// Whether storing the projection leaves local display fields and split groups intact. The sidebar
/// comparison checks both lengths before the pairs below are compared.
pub fn is_stored_unchanged(stored: &CoreSessionSnapshot, next: &CoreSessionSnapshot) -> bool {
    is_unchanged_by_projection(stored, next)
        && stored.tabs.iter().zip(&next.tabs).all(|(left, right)| {
            same_option(left.page_title.as_deref(), right.page_title.as_deref())
                && same_option(left.system_image_name.as_deref(), right.system_image_name.as_deref())
        })
        && stored.spaces.iter().flatten().zip(next.spaces.iter().flatten()).all(|(left, right)| {
            same_option(left.color_name.as_deref(), right.color_name.as_deref())
                && same_option(left.profile_directory.as_deref(), right.profile_directory.as_deref())
        })
        && (next.split_groups.is_some()
            || stored.split_groups.as_deref().is_none_or(|groups| split_groups_unchanged(groups, &next.tabs)))
}

/// A projection without split state leaves the stored groups in place.
pub fn is_unchanged_by_projection(previous: &CoreSessionSnapshot, projection: &CoreSessionSnapshot) -> bool {
    if projection.split_groups.is_some() {
        same_snapshot(previous, projection)
    } else {
        same_sidebar(previous, projection)
    }
}
