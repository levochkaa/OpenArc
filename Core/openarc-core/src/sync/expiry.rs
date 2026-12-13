//! Automatic tab expiry in sync (protocol version 5): conditional requests to expire temporary tabs, and
//! the archive entries the server's recovery copies and this device's queued writes give back.

use super::boosts::InvalidMutation;
use super::dates;
use super::model::*;
use super::outbox::CoreSyncError;
use super::text::{same, same_option};
use super::uuid;

/// The largest integer a JavaScript number holds exactly.
pub const MAX_SAFE_INTEGER: i64 = 9_007_199_254_740_991;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidExpiry;

pub fn validate_operation(operation: &CoreSyncExpiryOperation) -> Result<(), InvalidExpiry> {
    if operation.entity_id.is_empty()
        || operation.expected_server_seq <= 0
        || operation.expected_server_seq > MAX_SAFE_INTEGER
        || !super::is_sync_expiry_interval(operation.inactive_for_seconds)
    {
        return Err(InvalidExpiry);
    }
    Ok(())
}

pub fn validate_mutation(id: &str, operations: &[CoreSyncExpiryOperation]) -> Result<(), InvalidMutation> {
    if !uuid::is_valid(id) {
        return Err(InvalidMutation::Identity);
    }
    let unique = operations.iter().enumerate().all(|(index, operation)| {
        operations[..index].iter().all(|other| !same(&other.entity_id, &operation.entity_id))
    });
    if operations.is_empty() || operations.len() > 100 || !unique {
        return Err(InvalidMutation::Content);
    }
    operations.iter().try_for_each(validate_operation).map_err(|_| InvalidMutation::Content)
}

/// The archive entry the server's recovery copy of an expired tab gives, named `id`.
pub fn archive_entry(
    recovery: &CoreSyncAutoArchive,
    event: &CoreSyncEvent,
    id: &str,
) -> Result<CoreTabArchiveEntry, CoreSyncError> {
    let tab = &recovery.tab;
    let deleted_matches =
        matches!(&event.data, CoreSyncEventData::Deleted { id: deleted, .. } if same(deleted, &event.entity_id));
    let valid = event.entity_type == "tab"
        && event.op == "delete"
        && same(&tab.id, &event.entity_id)
        && deleted_matches
        && recovery.source_server_seq > 0
        && recovery.source_server_seq < event.server_seq
        && tab.placement == Some(CoreTabPlacement::Temporary);
    let (true, Some(space_id), Some(rank), Some(url)) = (valid, &tab.space_id, tab.rank, &tab.url_string) else {
        return Err(CoreSyncError::InvalidEvent);
    };
    let (Some(archived_at), Some(activity)) =
        (dates::parse(&recovery.archived_at), tab.last_activity_at.as_deref().and_then(dates::parse))
    else {
        return Err(CoreSyncError::InvalidEvent);
    };
    if space_id.is_empty() || !rank.is_finite() || url.is_empty() || !archived_at.is_finite() || !activity.is_finite() {
        return Err(CoreSyncError::InvalidEvent);
    }
    let entry = CoreTabArchiveEntry {
        id: id.to_owned(),
        tab: CoreTabSnapshot {
            id: Some(tab.id.clone()),
            url_string: url.clone(),
            pinned_url_string: tab.pinned_url_string.clone(),
            user_title_override: tab.user_title_override.clone(),
            placement: CoreTabPlacement::Temporary,
            space_id: Some(space_id.clone()),
            pinned_folder_id: None,
            pinned_sibling_rank: None,
            last_activity_timestamp: Some(activity),
            page_title: None,
            system_image_name: None,
        },
        archived_at,
        title: tab.title.clone(),
        // Keep the recovery codec stable. The local archive adds its close kind on import.
        closed_by: None,
        group: None,
    };
    super::archive::validate(&entry).map_err(|_| CoreSyncError::InvalidEvent)?;
    Ok(entry)
}

#[derive(Clone, Debug)]
struct Content {
    url: String,
    user_title: Option<String>,
    title: Option<String>,
}

impl PartialEq for Content {
    fn eq(&self, other: &Self) -> bool {
        same(&self.url, &other.url)
            && same_option(self.user_title.as_deref(), other.user_title.as_deref())
            && same_option(self.title.as_deref(), other.title.as_deref())
    }
}

impl Content {
    fn apply(&mut self, patch: &CoreSyncTabPatch) {
        if let Some(url) = &patch.url_string {
            self.url = url.clone();
        }
        self.user_title = patch.user_title_override.applied(self.user_title.as_deref());
        self.title = patch.title.applied(self.title.as_deref());
    }

    fn created(data: &CoreSyncTabCreate) -> Self {
        Self { url: data.url_string.clone(), user_title: data.user_title_override.clone(), title: data.title.clone() }
    }
}

/// Content queued or shown on this device that differs from the server's copy, as extra entries. This
/// recovers content even when an older version already hid the tab; the live session never changes.
pub fn local_entries(
    canonical: &CoreTabArchiveEntry,
    pending: &[CoreQueuedMutation],
    local: Option<&CoreSessionSnapshot>,
) -> Vec<CoreTabArchiveEntry> {
    let tab_id = canonical.tab.id.clone().unwrap_or_default();
    let original = Content {
        url: canonical.tab.url_string.clone(),
        user_title: canonical.tab.user_title_override.clone(),
        title: canonical.title.clone(),
    };
    let mut queued = original.clone();
    for mutation in pending {
        match mutation {
            CoreQueuedMutation::Legacy { changes, .. } => {
                for change in changes.iter().filter(|change| {
                    change.entity_type == CoreSyncEntityType::Tab
                        && same(&change.entity_id, &tab_id)
                        && change.op == CoreSyncOp::Upsert
                }) {
                    if let Some(tab) = &change.tab_data {
                        queued = Content {
                            url: tab.url_string.clone(),
                            user_title: tab.user_title_override.clone(),
                            title: tab.title.clone(),
                        };
                    }
                }
            }
            CoreQueuedMutation::Semantic { operations, .. } => {
                for operation in operations {
                    match operation {
                        CoreSemanticOperation::PatchTab { id, fields } if same(id, &tab_id) => queued.apply(fields),
                        CoreSemanticOperation::CreateTab { id, data, .. } if same(id, &tab_id) => {
                            queued = Content::created(data);
                        }
                        _ => {}
                    }
                }
            }
            CoreQueuedMutation::Folders { operations, .. } => {
                for operation in operations {
                    match operation {
                        CoreFolderOperation::PatchTab { id, fields } if same(id, &tab_id) => queued.apply(fields),
                        CoreFolderOperation::CreateTab { id, data, .. } if same(id, &tab_id) => {
                            queued = Content::created(&data.base);
                        }
                        _ => {}
                    }
                }
            }
            // Expiry carries a condition; boosts and mobile tabs no Space tab content.
            CoreQueuedMutation::Expiry { .. }
            | CoreQueuedMutation::Boosts { .. }
            | CoreQueuedMutation::MobileTabs { .. } => {}
        }
    }
    let mut contents = Vec::new();
    if queued != original {
        contents.push(queued.clone());
    }
    let local_tab =
        local.and_then(|local| local.tabs.iter().find(|tab| tab.id.as_deref().is_some_and(|id| same(id, &tab_id))));
    // Icons are local; an archived tab keeps this device's.
    let icon = local_tab.and_then(|tab| tab.system_image_name.clone());
    if let Some(tab) = local_tab {
        // The session keeps the user's title, but the page title lives in sync metadata: do not make a
        // second variant from its absence.
        let current = Content {
            url: tab.url_string.clone(),
            user_title: tab.user_title_override.clone(),
            title: queued.title.clone(),
        };
        if current != original && !contents.contains(&current) {
            contents.push(current);
        }
    }
    contents
        .into_iter()
        .enumerate()
        .map(|(index, content)| CoreTabArchiveEntry {
            id: format!("{}-local-{index}", canonical.id),
            tab: CoreTabSnapshot {
                id: Some(tab_id.clone()),
                url_string: content.url,
                pinned_url_string: None,
                user_title_override: content.user_title,
                placement: CoreTabPlacement::Temporary,
                space_id: canonical.tab.space_id.clone(),
                pinned_folder_id: None,
                pinned_sibling_rank: None,
                last_activity_timestamp: canonical.tab.last_activity_timestamp,
                page_title: None,
                system_image_name: icon.clone(),
            },
            archived_at: canonical.archived_at,
            title: content.title,
            closed_by: canonical.closed_by,
            group: None,
        })
        .collect()
}

// MARK: - Exports

#[uniffi::export(name = "core_sync_expiry_operation_is_valid")]
pub fn sync_expiry_operation_is_valid(operation: CoreSyncExpiryOperation) -> bool {
    validate_operation(&operation).is_ok()
}

#[uniffi::export(name = "core_sync_expiry_mutation_check")]
pub fn sync_expiry_mutation_check(
    id: String,
    operations: Vec<CoreSyncExpiryOperation>,
) -> super::boosts::CoreSyncMutationCheck {
    super::boosts::CoreSyncMutationCheck::of(validate_mutation(&id, &operations))
}

#[uniffi::export(name = "core_sync_expiry_archive_entry")]
pub fn sync_expiry_archive_entry(
    recovery: CoreSyncAutoArchive,
    event: CoreSyncEvent,
    id: String,
) -> Result<CoreTabArchiveEntry, CoreSyncError> {
    let mut entry = archive_entry(&recovery, &event, &id)?;
    entry.closed_by = Some(CoreTabArchiveCloseKind::Automatic);
    Ok(entry)
}

#[uniffi::export(name = "core_sync_expiry_local_entries")]
pub fn sync_expiry_local_entries(
    canonical: CoreTabArchiveEntry,
    pending: Vec<CoreQueuedMutation>,
    local: Option<CoreSessionSnapshot>,
) -> Vec<CoreTabArchiveEntry> {
    local_entries(&canonical, &pending, local.as_ref())
}
