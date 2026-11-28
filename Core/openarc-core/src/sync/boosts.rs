//! Site boosts in sync (protocol version 6): the limits a boost must keep, the server's boosts as this
//! device last read them, and those boosts with this device's queued writes on top.

use std::collections::{HashMap, HashSet};

use openarc_sync_protocol as protocol;

use super::model::*;
use super::text::{order, same};
use super::uuid;

const FONT_FAMILY_LIMIT: usize = 256;

/// A boost or a write the server would refuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidBoost;

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

fn within(value: f64, low: f64, high: f64) -> bool {
    (low..=high).contains(&value)
}

/// Whether the server accepts the style: each number within the bounds sync allows.
pub fn style_is_syncable(style: &CoreSyncBoostStyle) -> bool {
    style.font_family.as_deref().is_none_or(|font| (1..=FONT_FAMILY_LIMIT).contains(&utf16_len(font)))
        && style.text_zoom.is_none_or(|zoom| within(zoom, 0.25, 4.0))
        && style.colors.as_ref().is_none_or(|colors| {
            within(colors.contrast, 0.0, 4.0)
                && within(colors.brightness, 0.0, 4.0)
                && within(colors.original_saturation, 0.0, 1.0)
                && colors.tint.as_ref().is_none_or(|tint| {
                    within(tint.hue, 0.0, 360.0)
                        && within(tint.saturation, 0.0, 1.0)
                        && within(tint.secondary_hue_offset, -360.0, 360.0)
                })
        })
}

/// `nil` when nothing differs from the site's own look.
pub fn non_empty_style(style: CoreSyncBoostStyle) -> Option<CoreSyncBoostStyle> {
    if style.colors.is_none() && style.font_family.is_none() && style.text_case.is_none() && style.text_zoom.is_none() {
        None
    } else {
        Some(style)
    }
}

/// Whether the server accepts the boost, in UTF-16 code units as it counts them.
pub fn record_is_syncable(record: &CoreSyncBoostRecord) -> bool {
    (1..=protocol::BOOST_HOST_LIMIT).contains(&utf16_len(&record.host))
        && utf16_len(&record.css) <= protocol::BOOST_CODE_LIMIT
        && utf16_len(&record.java_script) <= protocol::BOOST_CODE_LIMIT
        && record.zapped_selectors.len() <= protocol::BOOST_SELECTOR_COUNT_LIMIT
        && record
            .zapped_selectors
            .iter()
            .all(|selector| (1..=protocol::BOOST_SELECTOR_LIMIT).contains(&utf16_len(selector)))
        && record.title.as_deref().is_none_or(|title| (1..=protocol::BOOST_TITLE_LIMIT).contains(&utf16_len(title)))
        && record.style.as_ref().is_none_or(style_is_syncable)
}

pub fn validate_operation(operation: &CoreSyncBoostOperation) -> Result<(), InvalidBoost> {
    if !(1..=200).contains(&utf16_len(operation.entity_id())) {
        return Err(InvalidBoost);
    }
    if let CoreSyncBoostOperation::Upsert { record, .. } = operation
        && !record_is_syncable(record)
    {
        return Err(InvalidBoost);
    }
    Ok(())
}

/// A queued row's identity must be a UUID; a bad identity and bad content fail apart.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InvalidMutation {
    Identity,
    Content,
}

pub fn validate_mutation(id: &str, operations: &[CoreSyncBoostOperation]) -> Result<(), InvalidMutation> {
    if !uuid::is_valid(id) {
        return Err(InvalidMutation::Identity);
    }
    if !(1..=1000).contains(&operations.len()) {
        return Err(InvalidMutation::Content);
    }
    operations.iter().try_for_each(validate_operation).map_err(|_| InvalidMutation::Content)
}

/// The record a boost event carries, when it is whole.
pub fn event_record(data: &CoreSyncEventBoostData) -> Option<CoreSyncBoostRecord> {
    Some(CoreSyncBoostRecord {
        host: data.host.clone()?,
        is_enabled: data.is_enabled?,
        css: data.css.clone()?,
        java_script: data.java_script.clone()?,
        zapped_selectors: data.zapped_selectors.clone()?,
        title: data.title.clone(),
        style: data.style.clone().and_then(non_empty_style),
    })
}

// MARK: - Baseline

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSyncBoostBaselineEntry {
    pub server_seq: i64,
    /// `None` once deleted.
    pub record: Option<CoreSyncBoostRecord>,
}

/// The server's boosts as this device last read them. Deletions stay forever.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreSyncBoostBaseline {
    pub entries: HashMap<String, CoreSyncBoostBaselineEntry>,
}

impl CoreSyncBoostBaseline {
    /// Keeps only the deletions, for a rebuild from cursor zero.
    pub fn tombstones(&self) -> Self {
        Self {
            entries: self
                .entries
                .iter()
                .filter(|(_, entry)| entry.record.is_none())
                .map(|(id, entry)| (id.clone(), entry.clone()))
                .collect(),
        }
    }

    /// Applies boost events in sequence order; a tombstone is permanent even against a later upsert.
    pub fn apply(&mut self, events: &[CoreSyncEvent]) -> Result<(), super::outbox::CoreSyncError> {
        let mut ordered: Vec<&CoreSyncEvent> = events.iter().collect();
        ordered.sort_by_key(|event| event.server_seq);
        for event in ordered.into_iter().filter(|event| event.entity_type == BOOST_ENTITY_TYPE) {
            if event.server_seq < 0 {
                return Err(super::outbox::CoreSyncError::InvalidEvent);
            }
            let current = self.entries.get(&event.entity_id);
            if event.server_seq <= current.map_or(-1, |entry| entry.server_seq) {
                continue;
            }
            match (event.op.as_str(), &event.data) {
                ("delete", CoreSyncEventData::Deleted { .. }) => {
                    self.entries.insert(
                        event.entity_id.clone(),
                        CoreSyncBoostBaselineEntry { server_seq: event.server_seq, record: None },
                    );
                }
                ("upsert", CoreSyncEventData::Boost { data }) => {
                    let Some(record) = event_record(data) else {
                        return Err(super::outbox::CoreSyncError::InvalidEvent);
                    };
                    if current.is_some_and(|entry| entry.record.is_none()) {
                        continue;
                    }
                    self.entries.insert(
                        event.entity_id.clone(),
                        CoreSyncBoostBaselineEntry { server_seq: event.server_seq, record: Some(record) },
                    );
                }
                _ => return Err(super::outbox::CoreSyncError::InvalidEvent),
            }
        }
        Ok(())
    }
}

// MARK: - State

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSyncBoostLive {
    /// The server sequence, or above every sequence for a queued write, so the newest write of a host wins.
    pub rank: i64,
    pub record: CoreSyncBoostRecord,
}

/// The server's boosts with this device's queued boost writes on top: what the device shows once those
/// writes are accepted.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreSyncBoostState {
    pub live: HashMap<String, CoreSyncBoostLive>,
    pub deleted: Vec<String>,
}

impl CoreSyncBoostState {
    pub fn new(baseline: &CoreSyncBoostBaseline, pending: &[CoreQueuedMutation]) -> Self {
        let mut live = HashMap::new();
        let mut deleted = HashSet::new();
        for (id, entry) in &baseline.entries {
            match &entry.record {
                Some(record) => {
                    live.insert(id.clone(), CoreSyncBoostLive { rank: entry.server_seq, record: record.clone() });
                }
                None => {
                    deleted.insert(id.clone());
                }
            }
        }
        let mut rank = i64::from(i32::MAX);
        for mutation in pending {
            let CoreQueuedMutation::Boosts { operations, .. } = mutation else { continue };
            for operation in operations {
                rank += 1;
                match operation {
                    CoreSyncBoostOperation::Upsert { id, record } => {
                        if deleted.contains(id) {
                            continue;
                        }
                        live.insert(id.clone(), CoreSyncBoostLive { rank, record: record.clone() });
                    }
                    CoreSyncBoostOperation::Delete { id } => {
                        live.remove(id);
                        deleted.insert(id.clone());
                    }
                }
            }
        }
        let mut deleted: Vec<String> = deleted.into_iter().collect();
        deleted.sort();
        Self { live, deleted }
    }

    /// One boost per host, the most recently written, ordered by host. Two devices can each create a
    /// boost for one host before they hear of the other.
    pub fn winners(&self) -> Vec<CoreSyncBoostEntry> {
        let mut best: Vec<(&str, &CoreSyncBoostLive)> = Vec::new();
        let mut ids: Vec<&String> = self.live.keys().collect();
        ids.sort();
        for id in ids {
            let live = &self.live[id];
            match best.iter_mut().find(|(_, current)| same(&current.record.host, &live.record.host)) {
                Some(slot) => {
                    if slot.1.rank > live.rank || (slot.1.rank == live.rank && order(slot.0, id).is_gt()) {
                        continue;
                    }
                    *slot = (id.as_str(), live);
                }
                None => best.push((id.as_str(), live)),
            }
        }
        best.sort_by(|left, right| order(&left.1.record.host, &right.1.record.host));
        best.into_iter()
            .map(|(id, live)| CoreSyncBoostEntry { id: id.to_owned(), record: live.record.clone() })
            .collect()
    }

    pub fn knows(&self, id: &str) -> bool {
        self.live.contains_key(id) || self.deleted.iter().any(|deleted| deleted == id)
    }

    pub fn live_ids(&self, host: &str) -> Vec<String> {
        let mut ids: Vec<String> =
            self.live.iter().filter(|(_, live)| same(&live.record.host, host)).map(|(id, _)| id.clone()).collect();
        ids.sort_by(|left, right| order(left, right));
        ids
    }

    /// Writes that bring local boosts the server has not seen into sync. A local boost for a host the
    /// server already has replaces that boost's content: enabling sync is the latest write.
    pub fn adoption_operations(&self, local: &[CoreSyncBoostEntry]) -> Vec<CoreSyncBoostOperation> {
        let winners = self.winners();
        let mut operations = Vec::new();
        let mut adopted_hosts: Vec<&str> = Vec::new();
        for entry in local.iter().filter(|entry| !self.knows(&entry.id) && record_is_syncable(&entry.record)) {
            if adopted_hosts.iter().any(|host| same(host, &entry.record.host)) {
                continue;
            }
            adopted_hosts.push(&entry.record.host);
            match winners.iter().find(|winner| same(&winner.record.host, &entry.record.host)) {
                Some(winner) => {
                    if winner.record != entry.record {
                        operations.push(CoreSyncBoostOperation::Upsert {
                            id: winner.id.clone(),
                            record: entry.record.clone(),
                        });
                    }
                }
                None => operations
                    .push(CoreSyncBoostOperation::Upsert { id: entry.id.clone(), record: entry.record.clone() }),
            }
        }
        operations
    }
}

// MARK: - Exports

#[uniffi::export(name = "core_sync_boost_record_is_syncable")]
pub fn sync_boost_record_is_syncable(record: CoreSyncBoostRecord) -> bool {
    record_is_syncable(&record)
}

#[uniffi::export(name = "core_sync_boost_style_is_syncable")]
pub fn sync_boost_style_is_syncable(style: CoreSyncBoostStyle) -> bool {
    style_is_syncable(&style)
}

#[uniffi::export(name = "core_sync_boost_operation_is_valid")]
pub fn sync_boost_operation_is_valid(operation: CoreSyncBoostOperation) -> bool {
    validate_operation(&operation).is_ok()
}

/// Whether a boost row's identity is a UUID, and whether its content is valid.
#[uniffi::export(name = "core_sync_boost_mutation_check")]
pub fn sync_boost_mutation_check(id: String, operations: Vec<CoreSyncBoostOperation>) -> CoreSyncMutationCheck {
    CoreSyncMutationCheck::of(validate_mutation(&id, &operations))
}

#[uniffi::export(name = "core_sync_boost_event_record")]
pub fn sync_boost_event_record(data: CoreSyncEventBoostData) -> Option<CoreSyncBoostRecord> {
    event_record(&data)
}

#[uniffi::export(name = "core_sync_boost_baseline_apply")]
pub fn sync_boost_baseline_apply(
    baseline: CoreSyncBoostBaseline,
    events: Vec<CoreSyncEvent>,
) -> Result<CoreSyncBoostBaseline, super::outbox::CoreSyncError> {
    let mut baseline = baseline;
    baseline.apply(&events)?;
    Ok(baseline)
}

#[uniffi::export(name = "core_sync_boost_state")]
pub fn sync_boost_state(baseline: CoreSyncBoostBaseline, pending: Vec<CoreQueuedMutation>) -> CoreSyncBoostState {
    CoreSyncBoostState::new(&baseline, &pending)
}

#[uniffi::export(name = "core_sync_boost_winners")]
pub fn sync_boost_winners(state: CoreSyncBoostState) -> Vec<CoreSyncBoostEntry> {
    state.winners()
}

#[uniffi::export(name = "core_sync_boost_live_ids")]
pub fn sync_boost_live_ids(state: CoreSyncBoostState, host: String) -> Vec<String> {
    state.live_ids(&host)
}

#[uniffi::export(name = "core_sync_boost_adoption_operations")]
pub fn sync_boost_adoption_operations(
    state: CoreSyncBoostState,
    local: Vec<CoreSyncBoostEntry>,
) -> Vec<CoreSyncBoostOperation> {
    state.adoption_operations(&local)
}

/// A queued row's check: whether its identity and its content are valid.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreSyncMutationCheck {
    Valid,
    InvalidIdentity,
    InvalidContent,
}

impl CoreSyncMutationCheck {
    pub fn of(result: Result<(), InvalidMutation>) -> Self {
        match result {
            Ok(()) => Self::Valid,
            Err(InvalidMutation::Identity) => Self::InvalidIdentity,
            Err(InvalidMutation::Content) => Self::InvalidContent,
        }
    }
}
