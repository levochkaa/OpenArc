//! Mobile tabs in sync (protocol version 7): the tabs of the account's phones and tablets, one list apart
//! from the Spaces. Every mobile device shows the same tabs; computers only read them. A deleted identity
//! never comes back.
//!
//! Dates are seconds since 2001, as `Date` keeps them, so a record crosses to Swift without rounding. On
//! the wire they are ISO 8601 strings: whole seconds out, and in also the server's fractional seconds.

use std::collections::{HashMap, HashSet};

use super::dates;
use super::model::*;
use super::outbox::CoreSyncError;
use super::text::{order, same};
use super::uuid;

/// Seconds from 1970 to 2001.
pub const REFERENCE_DATE_SINCE_1970: f64 = 978_307_200.0;

const URL_LIMIT: usize = 8192;
const TITLE_LIMIT: usize = 1024;

/// A write the server would refuse.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct InvalidMobileTab;

fn utf16_len(text: &str) -> usize {
    text.encode_utf16().count()
}

/// The date rounded down to its second, as the record keeps dates it makes.
pub fn whole_second(date: f64) -> f64 {
    let seconds = date + REFERENCE_DATE_SINCE_1970;
    if seconds.is_finite() { seconds.floor() - REFERENCE_DATE_SINCE_1970 } else { date }
}

/// `ISO8601DateFormatter` with `.withInternetDateTime`: whole seconds, UTC.
pub fn date_string(date: f64) -> String {
    dates::format(whole_second(date) + REFERENCE_DATE_SINCE_1970)
}

/// Reads what `ISO8601DateFormatter` with `.withInternetDateTime`, then with `.withFractionalSeconds` too,
/// reads on macOS 26 (ICU underneath): fields of one or more digits, an hour up to 24 and a day that
/// overflows its month, the calendar that counts days before 15 October 1582 as Julian ones, milliseconds
/// (more fraction digits are cut), and `Z`, `GMT`, `UTC` or an offset, with anything after it ignored.
pub fn date(text: &str) -> Option<f64> {
    let mut reader = dates::Reader::new(text);
    let year = reader.digits(Some(10))?;
    reader.expect(b'-')?;
    let month = reader.digits(Some(10))?;
    reader.expect(b'-')?;
    let day = reader.digits(Some(10))?;
    reader.expect(b'T')?;
    let hour = reader.digits(Some(10))?;
    reader.expect(b':')?;
    let minute = reader.digits(Some(10))?;
    reader.expect(b':')?;
    let second = reader.digits(Some(10))?;
    if !(1..=12).contains(&month) || !(1..=31).contains(&day) || hour > 24 || minute > 59 || second > 59 {
        return None;
    }
    let mut milliseconds = 0;
    if reader.peek() == Some(b'.') {
        reader.index += 1;
        let start = reader.index;
        while reader.peek().is_some_and(|byte| byte.is_ascii_digit()) {
            reader.index += 1;
        }
        let digits = &text.as_bytes()[start..reader.index];
        if digits.is_empty() {
            return None;
        }
        for position in 0..3 {
            milliseconds = milliseconds * 10 + digits.get(position).map_or(0, |digit| i64::from(digit - b'0'));
        }
    }
    if reader.peek() == Some(b' ') {
        reader.index += 1;
    }
    let offset = zone(&mut reader)?;
    let julian_day = dates::calendar_day(day, month, year)?;
    let since_1970 = (julian_day - 2_440_588) * 86_400 + hour * 3600 + minute * 60 + second - offset;
    let udate = (since_1970 * 1000 + milliseconds) as f64;
    Some(udate / 1000.0 - REFERENCE_DATE_SINCE_1970)
}

/// `Z`, `GMT` or `UTC` (any case) with an optional offset, or an offset: `±h`, `±hh`, `±hmm`, `±hhmm`,
/// or hours and minutes with colons, an optional `:ss` after. Two hour digits above 23 read as one.
fn zone(reader: &mut dates::Reader) -> Option<i64> {
    let first = reader.peek()?;
    if first == b'Z' || first == b'z' {
        return Some(0);
    }
    if first.is_ascii_alphabetic() {
        let name: Vec<u8> =
            (0..3).filter_map(|offset| reader.bytes.get(reader.index + offset)).map(u8::to_ascii_uppercase).collect();
        if name != b"GMT" && name != b"UTC" {
            return None;
        }
        reader.index += 3;
        if !matches!(reader.peek(), Some(b'+' | b'-')) {
            return Some(0);
        }
    }
    let positive = match reader.advance()? {
        b'+' => true,
        b'-' => false,
        _ => return None,
    };
    let start = reader.index;
    while reader.peek().is_some_and(|byte| byte.is_ascii_digit()) {
        reader.index += 1;
    }
    let digits: Vec<i64> = reader.bytes[start..reader.index].iter().map(|digit| i64::from(digit - b'0')).collect();
    let (hours, mut minutes, mut seconds) = match digits.len() {
        0 => return None,
        1 => (digits[0], 0, 0),
        2 if digits[0] * 10 + digits[1] > 23 => (digits[0], 0, 0),
        2 => (digits[0] * 10 + digits[1], 0, 0),
        3 => (digits[0], digits[1] * 10 + digits[2], 0),
        _ => (digits[0] * 10 + digits[1], digits[2] * 10 + digits[3], 0),
    };
    if digits.len() <= 2 && reader.peek() == Some(b':') {
        reader.index += 1;
        minutes = reader.digits(Some(2))?;
        if reader.peek() == Some(b':') {
            reader.index += 1;
            seconds = reader.digits(Some(2)).unwrap_or(0);
        }
    }
    let offset = hours * 3600 + minutes * 60 + seconds;
    Some(if positive { offset } else { -offset })
}

/// The later date, as Swift's `max` picks between two `Date`s: the second unless the first is later, so a
/// `NaN` second wins.
pub fn latest(left: Option<f64>, right: Option<f64>) -> Option<f64> {
    match (left, right) {
        (Some(left), Some(right)) => Some(if right < left { left } else { right }),
        (Some(left), None) => Some(left),
        (None, right) => right,
    }
}

/// A blank tab stays on its device until it opens a page.
pub fn record_is_syncable(record: &CoreSyncMobileTabRecord) -> bool {
    (1..=URL_LIMIT).contains(&utf16_len(&record.url_string))
        && !same(&record.url_string, "about:blank")
        && record.title.as_deref().is_none_or(|title| (1..=TITLE_LIMIT).contains(&utf16_len(title)))
        && record.created_at.is_finite()
        && record.last_activity_at.is_none_or(f64::is_finite)
}

pub fn validate_operation(operation: &CoreSyncMobileTabOperation) -> Result<(), InvalidMobileTab> {
    if !(1..=200).contains(&utf16_len(operation.entity_id())) {
        return Err(InvalidMobileTab);
    }
    if let CoreSyncMobileTabOperation::Upsert { record, .. } = operation
        && !record_is_syncable(record)
    {
        return Err(InvalidMobileTab);
    }
    Ok(())
}

pub fn validate_mutation(
    id: &str,
    operations: &[CoreSyncMobileTabOperation],
) -> Result<(), super::boosts::InvalidMutation> {
    if !uuid::is_valid(id) {
        return Err(super::boosts::InvalidMutation::Identity);
    }
    if !(1..=1000).contains(&operations.len()) {
        return Err(super::boosts::InvalidMutation::Content);
    }
    operations.iter().try_for_each(validate_operation).map_err(|_| super::boosts::InvalidMutation::Content)
}

/// The record a mobile tab event carries, when it has an address and a creation date.
pub fn event_record(data: &CoreSyncEventMobileTabData) -> Option<CoreSyncMobileTabRecord> {
    let url_string = data.url_string.clone()?;
    let created_at = date(data.created_at.as_deref()?)?;
    Some(CoreSyncMobileTabRecord {
        url_string,
        title: data.title.clone(),
        created_at: whole_second(created_at),
        last_activity_at: data.last_activity_at.as_deref().and_then(date).map(whole_second),
    })
}

// MARK: - Baseline

#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSyncMobileTabBaselineEntry {
    pub server_seq: i64,
    /// `None` once deleted.
    pub record: Option<CoreSyncMobileTabRecord>,
}

/// The server's mobile tabs as this device last read them. Deletions stay forever.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreSyncMobileTabBaseline {
    pub entries: HashMap<String, CoreSyncMobileTabBaselineEntry>,
}

impl CoreSyncMobileTabBaseline {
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

    pub fn apply(&mut self, events: &[CoreSyncEvent]) -> Result<(), CoreSyncError> {
        let mut ordered: Vec<&CoreSyncEvent> = events.iter().collect();
        ordered.sort_by_key(|event| event.server_seq);
        for event in ordered.into_iter().filter(|event| event.entity_type == MOBILE_TAB_ENTITY_TYPE) {
            if event.server_seq < 0 {
                return Err(CoreSyncError::InvalidEvent);
            }
            let current = self.entries.get(&event.entity_id);
            if event.server_seq <= current.map_or(-1, |entry| entry.server_seq) {
                continue;
            }
            match (event.op.as_str(), &event.data) {
                ("delete", CoreSyncEventData::Deleted { .. }) => {
                    self.entries.insert(
                        event.entity_id.clone(),
                        CoreSyncMobileTabBaselineEntry { server_seq: event.server_seq, record: None },
                    );
                }
                ("upsert", CoreSyncEventData::MobileTab { data }) => {
                    let Some(record) = event_record(data) else {
                        return Err(CoreSyncError::InvalidEvent);
                    };
                    if current.is_some_and(|entry| entry.record.is_none()) {
                        continue;
                    }
                    self.entries.insert(
                        event.entity_id.clone(),
                        CoreSyncMobileTabBaselineEntry { server_seq: event.server_seq, record: Some(record) },
                    );
                }
                _ => return Err(CoreSyncError::InvalidEvent),
            }
        }
        Ok(())
    }
}

// MARK: - State

/// The server's mobile tabs with this device's queued writes on top: what the device shows once those
/// writes are accepted.
#[derive(Clone, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreSyncMobileTabState {
    pub live: HashMap<String, CoreSyncMobileTabRecord>,
    pub deleted: Vec<String>,
}

impl CoreSyncMobileTabState {
    pub fn new(baseline: &CoreSyncMobileTabBaseline, pending: &[CoreQueuedMutation]) -> Self {
        let mut live: HashMap<String, CoreSyncMobileTabRecord> = HashMap::new();
        let mut deleted = HashSet::new();
        for (id, entry) in &baseline.entries {
            match &entry.record {
                Some(record) => {
                    live.insert(id.clone(), record.clone());
                }
                None => {
                    deleted.insert(id.clone());
                }
            }
        }
        for mutation in pending {
            let CoreQueuedMutation::MobileTabs { operations, .. } = mutation else { continue };
            for operation in operations {
                match operation {
                    CoreSyncMobileTabOperation::Upsert { id, record } => {
                        if deleted.contains(id) {
                            continue;
                        }
                        let mut record = record.clone();
                        record.last_activity_at =
                            latest(record.last_activity_at, live.get(id).and_then(|current| current.last_activity_at));
                        live.insert(id.clone(), record);
                    }
                    CoreSyncMobileTabOperation::Delete { id } => {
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

    /// Live tabs, the oldest first.
    pub fn entries(&self) -> Vec<CoreSyncMobileTabEntry> {
        let mut entries: Vec<CoreSyncMobileTabEntry> = self
            .live
            .iter()
            .map(|(id, record)| CoreSyncMobileTabEntry { id: id.clone(), record: record.clone() })
            .collect();
        entries.sort_by(|left, right| {
            if left.record.created_at == right.record.created_at {
                order(&left.id, &right.id)
            } else {
                left.record.created_at.total_cmp(&right.record.created_at)
            }
        });
        entries
    }

    pub fn knows(&self, id: &str) -> bool {
        self.live.contains_key(id) || self.deleted.iter().any(|deleted| deleted == id)
    }

    /// Uploads local tabs the server has not seen, when mobile tab sync starts.
    pub fn adoption_operations(&self, local: &[CoreSyncMobileTabEntry]) -> Vec<CoreSyncMobileTabOperation> {
        local
            .iter()
            .filter(|entry| !self.knows(&entry.id) && record_is_syncable(&entry.record))
            .map(|entry| CoreSyncMobileTabOperation::Upsert { id: entry.id.clone(), record: entry.record.clone() })
            .collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn dates_read_whole_and_fractional_seconds() {
        let base = date("2026-11-28T12:00:00Z").unwrap();
        assert_eq!(base + REFERENCE_DATE_SINCE_1970, 1_795_867_200.0);
        assert_eq!(date("2026-11-28T15:00:00+03:00"), Some(base));
        assert_eq!(date("2026-11-28T12:00:00.250Z"), Some(1_795_867_200_250.0 / 1000.0 - REFERENCE_DATE_SINCE_1970));
        assert_eq!(date("2026-11-28T12:00:00.123456Z"), date("2026-11-28T12:00:00.123Z"));
        assert_eq!(date("2026-02-30T12:00:00Z"), date("2026-03-02T12:00:00Z"));
        assert_eq!(date("2026-11-28T12:00:60Z"), None);
        assert_eq!(date("2026-11-28 12:00:00Z"), None);
        assert_eq!(date_string(base + 0.75), "2026-11-28T12:00:00Z");
    }
}

// MARK: - Exports

#[uniffi::export(name = "core_sync_mobile_tab_record_is_syncable")]
pub fn sync_mobile_tab_record_is_syncable(record: CoreSyncMobileTabRecord) -> bool {
    record_is_syncable(&record)
}

#[uniffi::export(name = "core_sync_mobile_tab_operation_is_valid")]
pub fn sync_mobile_tab_operation_is_valid(operation: CoreSyncMobileTabOperation) -> bool {
    validate_operation(&operation).is_ok()
}

#[uniffi::export(name = "core_sync_mobile_tab_mutation_check")]
pub fn sync_mobile_tab_mutation_check(
    id: String,
    operations: Vec<CoreSyncMobileTabOperation>,
) -> super::boosts::CoreSyncMutationCheck {
    super::boosts::CoreSyncMutationCheck::of(validate_mutation(&id, &operations))
}

#[uniffi::export(name = "core_sync_mobile_tab_event_record")]
pub fn sync_mobile_tab_event_record(data: CoreSyncEventMobileTabData) -> Option<CoreSyncMobileTabRecord> {
    event_record(&data)
}

/// `ISO8601DateFormatter`'s reading of a mobile tab date, in seconds since 2001.
#[uniffi::export(name = "core_sync_mobile_tab_date")]
pub fn sync_mobile_tab_date(text: String) -> Option<f64> {
    date(&text)
}

/// A mobile tab date as the wire carries it: whole seconds, UTC.
#[uniffi::export(name = "core_sync_mobile_tab_date_string")]
pub fn sync_mobile_tab_date_string(date: f64) -> String {
    date_string(date)
}

#[uniffi::export(name = "core_sync_mobile_tab_baseline_apply")]
pub fn sync_mobile_tab_baseline_apply(
    baseline: CoreSyncMobileTabBaseline,
    events: Vec<CoreSyncEvent>,
) -> Result<CoreSyncMobileTabBaseline, CoreSyncError> {
    let mut baseline = baseline;
    baseline.apply(&events)?;
    Ok(baseline)
}

#[uniffi::export(name = "core_sync_mobile_tab_state")]
pub fn sync_mobile_tab_state(
    baseline: CoreSyncMobileTabBaseline,
    pending: Vec<CoreQueuedMutation>,
) -> CoreSyncMobileTabState {
    CoreSyncMobileTabState::new(&baseline, &pending)
}

#[uniffi::export(name = "core_sync_mobile_tab_entries")]
pub fn sync_mobile_tab_entries(state: CoreSyncMobileTabState) -> Vec<CoreSyncMobileTabEntry> {
    state.entries()
}

#[uniffi::export(name = "core_sync_mobile_tab_adoption_operations")]
pub fn sync_mobile_tab_adoption_operations(
    state: CoreSyncMobileTabState,
    local: Vec<CoreSyncMobileTabEntry>,
) -> Vec<CoreSyncMobileTabOperation> {
    state.adoption_operations(&local)
}
