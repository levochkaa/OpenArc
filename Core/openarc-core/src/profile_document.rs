//! The rules of a phone's or tablet's profile document (`BrowserMobileProfileDocument`): which sessions it
//! accepts, how an edit becomes the next session, when a tab's activity moves, which Today tabs Auto-Archive
//! takes, and how this device's mobile tabs meet the synced ones. The platform keeps the store, the write
//! buffer, sync scheduling, timers and observers.

use std::borrow::Cow;
use std::collections::{HashMap, HashSet};

use crate::store::session_rows::same_snapshot;
use crate::sync::dates;
use crate::sync::folders;
use crate::sync::mobile_tabs::{CoreSyncMobileTabState, latest, record_is_syncable, whole_second};
use crate::sync::model::*;
use crate::sync::text::{canonical, same};

/// The session version the app writes.
pub const CURRENT_VERSION: i64 = 4;
/// The most Today tabs one Auto-Archive pass takes.
const ARCHIVE_PASS_LIMIT: usize = 100;
/// The longest mobile tab title the server takes, in UTF-16 code units.
const MOBILE_TAB_TITLE_LIMIT: usize = 1024;

#[uniffi::export(name = "core_session_snapshot_current_version")]
pub fn current_version() -> i64 {
    CURRENT_VERSION
}

fn has_valid_structure(snapshot: &CoreSessionSnapshot) -> bool {
    let mut tab_ids = HashSet::new();
    for tab in &snapshot.tabs {
        let Some(id) = &tab.id else { return false };
        if id.is_empty() || !tab_ids.insert(canonical(id)) {
            return false;
        }
    }
    let mut space_ids = HashSet::new();
    for space in snapshot.spaces.iter().flatten() {
        if space.id.is_empty() || !space_ids.insert(canonical(&space.id)) {
            return false;
        }
    }
    let folders = snapshot.pinned_tab_folders.as_deref().unwrap_or_default();
    let mut by_id = HashMap::new();
    for folder in folders {
        if folder.id.is_empty() || by_id.insert(canonical(&folder.id), folder).is_some() {
            return false;
        }
    }
    for folder in folders {
        if !space_ids.contains(&canonical(&folder.space_id)) {
            return false;
        }
        let mut parent = folder.parent_folder_id.as_deref();
        let mut visited = HashSet::from([canonical(&folder.id)]);
        while let Some(id) = parent {
            let id = canonical(id);
            let Some(value) = by_id.get(&id) else { return false };
            if !visited.insert(id) || !same(&value.space_id, &folder.space_id) {
                return false;
            }
            parent = value.parent_folder_id.as_deref();
        }
    }
    snapshot.tabs.iter().all(|tab| {
        !tab.url_string.is_empty()
            && (tab.placement == CoreTabPlacement::App
                || tab.space_id.as_deref().is_some_and(|space| space_ids.contains(&canonical(space))))
            && tab.pinned_folder_id.as_deref().is_none_or(|folder| {
                tab.placement == CoreTabPlacement::SpacePinned
                    && match (by_id.get(&canonical(folder)), tab.space_id.as_deref()) {
                        (Some(folder), Some(space)) => same(&folder.space_id, space),
                        (Some(_), None) | (None, Some(_)) => false,
                        (None, None) => true,
                    }
            })
    })
}

/// Whether the document takes this session: a known version, unique non-empty identities, folders in their
/// own Space without cycles, and tabs in existing Spaces and folders.
#[uniffi::export(name = "core_profile_document_is_valid")]
pub fn is_valid(snapshot: CoreSessionSnapshot, version: i64) -> bool {
    (1..=CURRENT_VERSION).contains(&version) && has_valid_structure(&snapshot)
}

/// The activity date a tab shown at `now` (seconds since 1970) records: the second it falls in, as
/// `ISO8601DateFormatter` writes it, or `None` when the tab already has that second or a later one.
#[uniffi::export(name = "core_profile_document_activity")]
pub fn activity(previous: Option<f64>, now: f64) -> Option<String> {
    if !now.is_finite() {
        return None;
    }
    let second = now.floor();
    if previous.is_some_and(|previous| previous.is_finite() && second <= previous) {
        return None;
    }
    Some(dates::format(second))
}

fn activity_patch(id: &str, date: String) -> CoreFolderOperation {
    CoreFolderOperation::PatchTab {
        id: id.to_owned(),
        fields: CoreSyncTabPatch { last_activity_at: CorePatch::Set { value: date }, ..Default::default() },
    }
}

fn edit(
    snapshot: &CoreSessionSnapshot,
    version: i64,
    operations: &[CoreFolderOperation],
    today_transitions_at: Option<f64>,
    default_space_title: &str,
) -> Option<CoreSessionSnapshot> {
    let mut values = HashMap::new();
    for change in folders::canonical_changes(snapshot, default_space_title) {
        values.entry(key_of(&change)).or_insert(change);
    }
    let previous = values.clone();
    let mut deleted = HashSet::new();
    folders::apply(operations, &mut values, &mut deleted);
    if let Some(now) = today_transitions_at {
        // A tab that moved to Today starts its Auto-Archive time now.
        let activity: Vec<CoreFolderOperation> = snapshot
            .tabs
            .iter()
            .filter(|tab| tab.placement != CoreTabPlacement::Temporary)
            .filter_map(|tab| {
                let id = tab.id.as_deref()?;
                let moved = values.get(&key(CoreSyncEntityType::Tab, id))?.tab_data.as_ref()?.placement;
                (moved == CoreTabPlacement::Temporary)
                    .then(|| activity(tab.last_activity_timestamp, now).map(|date| activity_patch(id, date)))?
            })
            .collect();
        folders::apply(&activity, &mut values, &mut deleted);
    }
    values.retain(|key, value| value.op == CoreSyncOp::Upsert && !deleted.contains(key));
    if values == previous {
        return None;
    }
    let next = folders::snapshot(&values, Some(snapshot));
    let unchanged = version == CURRENT_VERSION && same_snapshot(&next, snapshot);
    (!unchanged && has_valid_structure(&next)).then_some(next)
}

/// The session after these edits, replayed as sync replays them, or `None` when they change nothing or would
/// leave a session the document rejects. With `today_transitions_at` (seconds since 1970), tabs the edits
/// move to Today record that time as their activity. `version` is the current session's.
#[uniffi::export(name = "core_profile_document_apply")]
pub fn apply(
    snapshot: CoreSessionSnapshot,
    version: i64,
    operations: Vec<CoreFolderOperation>,
    today_transitions_at: Option<f64>,
    default_space_title: String,
) -> Option<CoreSessionSnapshot> {
    edit(&snapshot, version, &operations, today_transitions_at, &default_space_title)
}

/// The session after the tabs were shown at `now` (seconds since 1970), or `None` when no tab's activity moves.
#[uniffi::export(name = "core_profile_document_record_activity")]
pub fn record_activity(
    snapshot: CoreSessionSnapshot,
    version: i64,
    tab_ids: Vec<String>,
    now: f64,
    default_space_title: String,
) -> Option<CoreSessionSnapshot> {
    let shown: HashSet<_> = tab_ids.iter().map(|id| canonical(id)).collect();
    let operations: Vec<CoreFolderOperation> = snapshot
        .tabs
        .iter()
        .filter_map(|tab| {
            let id = tab.id.as_deref().filter(|id| shown.contains(&canonical(id)))?;
            activity(tab.last_activity_timestamp, now).map(|date| activity_patch(id, date))
        })
        .collect();
    if operations.is_empty() {
        return None;
    }
    edit(&snapshot, version, &operations, None, &default_space_title)
}

fn cutoff(now: f64, inactive_for_seconds: i64) -> f64 {
    now - inactive_for_seconds as f64
}

/// Whether a tab still counts as expired: in Today, and last shown at or before the cutoff.
#[uniffi::export(name = "core_profile_document_is_expired")]
pub fn is_expired(tab: CoreTabSnapshot, now: f64, inactive_for_seconds: i64) -> bool {
    tab.placement == CoreTabPlacement::Temporary
        && tab
            .last_activity_timestamp
            .is_some_and(|activity| activity.is_finite() && activity <= cutoff(now, inactive_for_seconds))
}

/// The Today tabs Auto-Archive takes in one pass, in session order: unprotected, and last shown at or before
/// `inactive_for_seconds` before `now` (seconds since 1970), never in the future.
#[uniffi::export(name = "core_profile_document_expired_tabs")]
pub fn expired_tabs(
    snapshot: CoreSessionSnapshot,
    protected_tab_ids: Vec<String>,
    now: f64,
    inactive_for_seconds: i64,
) -> Vec<String> {
    let protected: HashSet<_> = protected_tab_ids.iter().map(|id| canonical(id)).collect();
    let cutoff = cutoff(now, inactive_for_seconds);
    snapshot
        .tabs
        .into_iter()
        .filter(|tab| {
            tab.placement == CoreTabPlacement::Temporary
                && tab.id.as_deref().is_some_and(|id| !protected.contains(&canonical(id)))
                && tab
                    .last_activity_timestamp
                    .is_some_and(|activity| activity.is_finite() && activity <= now && activity <= cutoff)
        })
        .take(ARCHIVE_PASS_LIMIT)
        .filter_map(|tab| tab.id)
        .collect()
}

// MARK: - Mobile tabs

/// The synced records by identity, matched as Swift's `Dictionary` matches string keys.
fn live_records(state: &CoreSyncMobileTabState) -> HashMap<Cow<'_, str>, &CoreSyncMobileTabRecord> {
    state.live.iter().map(|(id, record)| (canonical(id), record)).collect()
}

/// A mobile tab's title as the page reports it: trimmed, `None` when empty, and cut to the server's limit.
/// A cut through a surrogate pair keeps the whole title, as `String(_: Substring.UTF16View)` does.
#[uniffi::export(name = "core_mobile_tab_title")]
pub fn mobile_tab_title(title: String) -> Option<String> {
    let title = crate::import::foundation::trimmed(&title)?;
    let units: Vec<u16> = title.encode_utf16().take(MOBILE_TAB_TITLE_LIMIT + 1).collect();
    if units.len() <= MOBILE_TAB_TITLE_LIMIT {
        return Some(title);
    }
    Some(String::from_utf16(&units[..MOBILE_TAB_TITLE_LIMIT]).unwrap_or(title))
}

/// A mobile tab after it opened another page at `now` (seconds since 2001): the title waits for the page.
#[uniffi::export(name = "core_mobile_tab_navigated")]
pub fn mobile_tab_navigated(record: CoreSyncMobileTabRecord, url_string: String, now: f64) -> CoreSyncMobileTabRecord {
    CoreSyncMobileTabRecord {
        url_string,
        title: None,
        last_activity_at: latest(record.last_activity_at, Some(now)),
        ..record
    }
}

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreMobileTabActivity {
    pub tabs: Vec<CoreSyncMobileTabEntry>,
    /// The tabs whose activity moved, in list order.
    pub changed: Vec<String>,
}

/// The mobile tabs after the ones in `ids` were shown at `now` (seconds since 2001), in whole seconds; `None`
/// when no tab's activity moves.
#[uniffi::export(name = "core_mobile_tabs_record_activity")]
pub fn mobile_tabs_record_activity(
    mut tabs: Vec<CoreSyncMobileTabEntry>,
    ids: Vec<String>,
    now: f64,
) -> Option<CoreMobileTabActivity> {
    if !(now + crate::sync::mobile_tabs::REFERENCE_DATE_SINCE_1970).is_finite() {
        return None;
    }
    let second = whole_second(now);
    let shown: HashSet<_> = ids.iter().map(|id| canonical(id)).collect();
    let mut changed = Vec::new();
    for tab in &mut tabs {
        if !shown.contains(&canonical(&tab.id)) || tab.record.last_activity_at.is_some_and(|last| last >= second) {
            continue;
        }
        tab.record.last_activity_at = Some(second);
        changed.push(tab.id.clone());
    }
    (!changed.is_empty()).then_some(CoreMobileTabActivity { tabs, changed })
}

/// The upserts that sync this device's changed mobile tabs: those sync can take, has not deleted, and does
/// not already hold as they are.
#[uniffi::export(name = "core_mobile_tabs_pending_upserts")]
pub fn mobile_tabs_pending_upserts(
    tabs: Vec<CoreSyncMobileTabEntry>,
    changed: Vec<String>,
    state: CoreSyncMobileTabState,
) -> Vec<CoreSyncMobileTabOperation> {
    let changed: HashSet<_> = changed.iter().map(|id| canonical(id)).collect();
    let deleted: HashSet<_> = state.deleted.iter().map(|id| canonical(id)).collect();
    let live = live_records(&state);
    tabs.into_iter()
        .filter(|entry| {
            changed.contains(&canonical(&entry.id))
                && record_is_syncable(&entry.record)
                && !deleted.contains(&canonical(&entry.id))
                && live.get(&canonical(&entry.id)).copied() != Some(&entry.record)
        })
        .map(|entry| CoreSyncMobileTabOperation::Upsert { id: entry.id, record: entry.record })
        .collect()
}

/// This device's mobile tabs with the synced ones: a tab changed elsewhere takes the synced record (keeping
/// the later activity), one closed elsewhere goes, and a new one joins the end. A tab sync has not heard of
/// stays.
#[uniffi::export(name = "core_mobile_tabs_merge")]
pub fn mobile_tabs_merge(
    tabs: Vec<CoreSyncMobileTabEntry>,
    state: CoreSyncMobileTabState,
) -> Vec<CoreSyncMobileTabEntry> {
    let deleted: HashSet<_> = state.deleted.iter().map(|id| canonical(id)).collect();
    let live = live_records(&state);
    let mut merged: Vec<CoreSyncMobileTabEntry> = tabs
        .into_iter()
        .filter(|entry| !deleted.contains(&canonical(&entry.id)))
        .map(|entry| match live.get(&canonical(&entry.id)) {
            Some(record) => CoreSyncMobileTabEntry {
                record: CoreSyncMobileTabRecord {
                    last_activity_at: latest(record.last_activity_at, entry.record.last_activity_at),
                    ..(*record).clone()
                },
                id: entry.id,
            },
            None => entry,
        })
        .collect();
    let known: HashSet<String> = merged.iter().map(|entry| canonical(&entry.id).into_owned()).collect();
    merged.extend(state.entries().into_iter().filter(|entry| !known.contains(canonical(&entry.id).as_ref())));
    merged
}

#[cfg(test)]
mod fixture_tests;
