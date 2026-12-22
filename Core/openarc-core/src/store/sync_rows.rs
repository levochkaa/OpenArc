//! The sync rows: the account, the outbox of immutable push rows, the baselines of acknowledged server
//! state, and the archive entries expiry recovery imports. Every function runs inside the caller's
//! transaction.

use crate::bytes::Bytes;
use std::collections::{HashMap, HashSet};
use std::sync::Arc;

use rusqlite::{Connection, OptionalExtension, params};

use crate::sync::boosts::{CoreSyncBoostBaseline, CoreSyncBoostState};
use crate::sync::codec;
use crate::sync::json::{Format, Json};
use crate::sync::mobile_tabs::{CoreSyncMobileTabBaseline, CoreSyncMobileTabState};
use crate::sync::model::*;
use crate::sync::outbox::{self, Baseline, CoreSyncBaseline, CoreSyncQueuedRowIdentity, CoreSyncReplayMemo};
use crate::sync::text::{order, same};
use crate::sync::{archive, dates, expiry, folders, semantic, uuid};
use crate::web::owner::normalized_base_url;

use super::records::*;
use super::{CoreStoreError, Item, Result, archive_rows, migrations, session_rows};

/// The server caps inflated JSON at 8 MiB; rows keep room for their envelope.
const BODY_LIMIT: usize = 8 * 1024 * 1024;

// MARK: - Account

pub fn stored_owner(db: &Connection) -> Result<Option<CoreSyncOwner>> {
    let row: Option<(String, String)> = db
        .query_row("SELECT base_url, user_id FROM browser_sync_state WHERE id = 1", [], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let Some((base_url, user_id)) = row else { return Ok(None) };
    let base_url = normalized_base_url(&base_url).ok_or(CoreStoreError::InvalidStoredOwner)?;
    Ok(Some(CoreSyncOwner { base_url, user_id }))
}

pub fn same_owner(left: &CoreSyncOwner, right: &CoreSyncOwner) -> bool {
    left.base_url == right.base_url && same(&left.user_id, &right.user_id)
}

pub fn require_owner(db: &Connection, owner: &CoreSyncOwner) -> Result<()> {
    let stored = stored_owner(db)?.ok_or(CoreStoreError::OwnerNotBound)?;
    if !same_owner(&stored, owner) {
        return Err(CoreStoreError::OwnerMismatch);
    }
    Ok(())
}

pub fn requires_sign_in(db: &Connection) -> Result<bool> {
    let value: Option<String> = db
        .query_row("SELECT value FROM browser_preferences WHERE key = ?", [migrations::SYNC_REQUIRES_SIGN_IN], |row| {
            row.get(0)
        })
        .optional()?;
    match value.as_deref() {
        Some("0") => Ok(false),
        Some("1") => Ok(true),
        _ => Err(CoreStoreError::InvalidAuthenticationState),
    }
}

/// A 0/1 column of the sync state; false without a state row.
pub fn flag(db: &Connection, column: &str) -> Result<bool> {
    let value: Option<bool> = db
        .query_row(&format!("SELECT {column} FROM browser_sync_state WHERE id = 1"), [], |row| row.get(0))
        .optional()?;
    Ok(value == Some(true))
}

pub fn folder_sync_enabled(db: &Connection) -> Result<bool> {
    let version: Option<i64> = db
        .query_row("SELECT new_mutation_version FROM browser_sync_state WHERE id = 1", [], |row| row.get(0))
        .optional()?;
    Ok(version == Some(4))
}

pub fn pull_protocol_version(db: &Connection) -> Result<i64> {
    Ok(if flag(db, "mobile_tab_sync_enabled")? {
        7
    } else if flag(db, "boost_sync_enabled")? {
        6
    } else if flag(db, "expiry_recovery_enabled")? {
        5
    } else if folder_sync_enabled(db)? {
        4
    } else {
        2
    })
}

pub fn revision(db: &Connection, owner: &CoreSyncOwner, column: &str) -> Result<i64> {
    require_owner(db, owner)?;
    let value: Option<i64> = db
        .query_row(&format!("SELECT {column} FROM browser_sync_state WHERE id = 1"), [], |row| row.get(0))
        .optional()?;
    Ok(value.unwrap_or(0))
}

/// Tells whether the database changed: `data_version` moves with another connection's commits, `total_changes`
/// with each row this connection writes, and `schema_version` with DDL on this connection.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct ChangeMark {
    data_version: i64,
    total_changes: i64,
    schema_version: i64,
}

pub fn change_mark(db: &Connection) -> Result<ChangeMark> {
    Ok(ChangeMark {
        data_version: db.query_row("PRAGMA data_version", [], |row| row.get(0))?,
        total_changes: db.query_row("SELECT total_changes()", [], |row| row.get(0))?,
        schema_version: db.query_row("PRAGMA schema_version", [], |row| row.get(0))?,
    })
}

// MARK: - Baselines

pub fn stored_baseline_bytes(db: &Connection) -> Result<Option<Vec<u8>>> {
    Ok(db.query_row("SELECT payload FROM browser_sync_baseline WHERE id = 1", [], |row| row.get(0)).optional()?)
}

pub fn read_baseline(db: &Connection) -> Result<Baseline> {
    let payload = stored_baseline_bytes(db)?.ok_or(CoreStoreError::OwnerNotBound)?;
    Ok(codec::outbox_baseline(&payload).map_err(CoreStoreError::stored)?.into())
}

/// Writes nothing when the row already holds `payload`.
fn write_payload(db: &Connection, table: &str, payload: Vec<u8>) -> Result<()> {
    db.execute(
        &format!(
            "INSERT INTO {table} (id, payload) VALUES (1, ?) ON CONFLICT(id) DO UPDATE SET payload = excluded.payload
WHERE payload IS NOT excluded.payload"
        ),
        [payload],
    )?;
    Ok(())
}

pub fn write_baseline(db: &Connection, baseline: &Baseline) -> Result<()> {
    let payload = codec::outbox_baseline_json(&CoreSyncBaseline::from(baseline.clone()))
        .write(Format::DEFAULT)
        .map_err(|_| CoreStoreError::InvalidEvent)?;
    write_payload(db, "browser_sync_baseline", payload)
}

pub fn read_boost_baseline(db: &Connection) -> Result<CoreSyncBoostBaseline> {
    let payload: Option<Vec<u8>> = db
        .query_row("SELECT payload FROM browser_sync_boost_baseline WHERE id = 1", [], |row| row.get(0))
        .optional()?;
    payload.map_or(Ok(CoreSyncBoostBaseline::default()), |payload| {
        codec::boost_baseline(&payload).map_err(CoreStoreError::stored)
    })
}

fn write_boost_baseline(db: &Connection, baseline: &CoreSyncBoostBaseline) -> Result<()> {
    let payload =
        codec::boost_baseline_json(baseline).write(Format::DEFAULT).map_err(|_| CoreStoreError::InvalidBoost)?;
    write_payload(db, "browser_sync_boost_baseline", payload)
}

pub fn read_mobile_tab_baseline(db: &Connection) -> Result<CoreSyncMobileTabBaseline> {
    let payload: Option<Vec<u8>> = db
        .query_row("SELECT payload FROM browser_sync_mobile_tab_baseline WHERE id = 1", [], |row| row.get(0))
        .optional()?;
    payload.map_or(Ok(CoreSyncMobileTabBaseline::default()), |payload| {
        codec::mobile_tab_baseline(&payload).map_err(CoreStoreError::stored)
    })
}

fn write_mobile_tab_baseline(db: &Connection, baseline: &CoreSyncMobileTabBaseline) -> Result<()> {
    let payload = codec::mobile_tab_baseline_json(baseline)
        .write(Format::DEFAULT)
        .map_err(|_| CoreStoreError::InvalidMobileTab)?;
    write_payload(db, "browser_sync_mobile_tab_baseline", payload)
}

/// Boost events go to their own baseline; a change bumps the boost revision.
pub fn apply_boost_events(db: &Connection, events: &[CoreSyncEvent]) -> Result<()> {
    if !events.iter().any(|event| event.entity_type == BOOST_ENTITY_TYPE) {
        return Ok(());
    }
    let previous = read_boost_baseline(db)?;
    let mut baseline = previous.clone();
    baseline.apply(events).map_err(|_| CoreStoreError::InvalidEvent)?;
    if baseline == previous {
        return Ok(());
    }
    write_boost_baseline(db, &baseline)?;
    db.execute("UPDATE browser_sync_state SET boost_revision = boost_revision + 1 WHERE id = 1", [])?;
    Ok(())
}

/// Mobile tab events go to their own baseline; a change bumps the mobile tab revision.
pub fn apply_mobile_tab_events(db: &Connection, events: &[CoreSyncEvent]) -> Result<()> {
    if !events.iter().any(|event| event.entity_type == MOBILE_TAB_ENTITY_TYPE) {
        return Ok(());
    }
    let previous = read_mobile_tab_baseline(db)?;
    let mut baseline = previous.clone();
    baseline.apply(events).map_err(|_| CoreStoreError::InvalidEvent)?;
    if baseline == previous {
        return Ok(());
    }
    write_mobile_tab_baseline(db, &baseline)?;
    db.execute("UPDATE browser_sync_state SET mobile_tab_revision = mobile_tab_revision + 1 WHERE id = 1", [])?;
    Ok(())
}

// MARK: - Outbox

pub fn queue_count_except(db: &Connection, id: &str) -> Result<i64> {
    Ok(db.query_row("SELECT COUNT(*) FROM browser_sync_outbox WHERE mutation_id != ?", [id], |row| row.get(0))?)
}

/// Queued rows in FIFO order, with their stored bytes.
pub fn read_queue(db: &Connection, limit: Option<i64>) -> Result<Vec<(CoreQueuedMutation, CoreSyncQueuedRowIdentity)>> {
    let mut statement = db.prepare(
        "SELECT mutation_id, payload, protocol_version FROM browser_sync_outbox ORDER BY position ASC LIMIT ?",
    )?;
    let rows: Vec<(String, Vec<u8>, i64)> = statement
        .query_map([limit.unwrap_or(-1)], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?)))?
        .collect::<rusqlite::Result<_>>()?;
    rows.into_iter()
        .map(|(id, payload, version)| {
            let mutation =
                codec::queued_mutation(version, &payload).map_err(|error| CoreStoreError::queue_row(error, version))?;
            if !same(mutation.id(), &id) {
                return Err(CoreStoreError::InvalidMutationIdentity);
            }
            Ok((mutation, CoreSyncQueuedRowIdentity { protocol_version: version, payload: Bytes(payload) }))
        })
        .collect()
}

fn item_json(item: &Item) -> Json {
    match item {
        Item::Change(change) => codec::change_json(change),
        Item::Semantic(operation) => codec::semantic_operation_json(operation),
        Item::Folder(operation) => codec::folder_operation_json(operation),
        Item::Boost(operation) => codec::boost_operation_json(operation),
        Item::MobileTab(operation) => codec::mobile_tab_operation_json(operation),
    }
}

/// Splits items into rows of at most 1,000 under the body limit, counting escaped UTF-8 item bytes.
fn chunks(items: Vec<Item>) -> Result<Vec<Vec<Item>>> {
    let maximum = BODY_LIMIT - 1024;
    let mut chunks = Vec::new();
    let mut current = Vec::new();
    let mut current_bytes = 0;
    for item in items {
        let bytes = item_json(&item).write(Format::DEFAULT).map_err(|_| CoreStoreError::MutationTooLarge)?.len();
        if bytes > maximum {
            return Err(CoreStoreError::MutationTooLarge);
        }
        if !current.is_empty() && (current.len() == 1000 || current_bytes + bytes + 1 > maximum) {
            chunks.push(std::mem::take(&mut current));
            current_bytes = 0;
        }
        current.push(item);
        current_bytes += bytes + 1;
    }
    if !current.is_empty() {
        chunks.push(current);
    }
    Ok(chunks)
}

/// Queues the items as new rows, each with a fresh identity.
pub fn append(db: &Connection, items: Vec<Item>) -> Result<()> {
    for chunk in chunks(items)? {
        let id = uuid::random();
        let mutation = match chunk.first() {
            None => continue,
            Some(Item::Change(_)) => CoreQueuedMutation::Legacy {
                id,
                changes: chunk
                    .into_iter()
                    .filter_map(|item| if let Item::Change(change) = item { Some(change) } else { None })
                    .collect(),
            },
            Some(Item::Semantic(_)) => CoreQueuedMutation::Semantic {
                id,
                operations: chunk
                    .into_iter()
                    .filter_map(|item| if let Item::Semantic(operation) = item { Some(operation) } else { None })
                    .collect(),
            },
            Some(Item::Folder(_)) => CoreQueuedMutation::Folders {
                id,
                operations: chunk
                    .into_iter()
                    .filter_map(|item| if let Item::Folder(operation) = item { Some(operation) } else { None })
                    .collect(),
            },
            Some(Item::Boost(_)) => CoreQueuedMutation::Boosts {
                id,
                operations: chunk
                    .into_iter()
                    .filter_map(|item| if let Item::Boost(operation) = item { Some(operation) } else { None })
                    .collect(),
            },
            Some(Item::MobileTab(_)) => CoreQueuedMutation::MobileTabs {
                id,
                operations: chunk
                    .into_iter()
                    .filter_map(|item| if let Item::MobileTab(operation) = item { Some(operation) } else { None })
                    .collect(),
            },
        };
        insert_row(db, &mutation)?;
    }
    Ok(())
}

fn insert_row(db: &Connection, mutation: &CoreQueuedMutation) -> Result<()> {
    let payload = codec::queued_mutation_json(mutation)
        .write(codec::queued_mutation_format(mutation))
        .map_err(|_| CoreStoreError::MutationTooLarge)?;
    db.execute(
        "INSERT INTO browser_sync_outbox (mutation_id, payload, protocol_version) VALUES (?, ?, ?)",
        params![mutation.id(), payload, mutation.protocol_version()],
    )?;
    Ok(())
}

/// Old owner-bound profiles have no trustworthy remote baseline: seed the current records once and replay
/// from zero. Earlier offline deletions cannot be recovered.
pub fn initialize_outbox(db: &Connection, default_space_title: &str) -> Result<()> {
    let count: i64 = db.query_row("SELECT COUNT(*) FROM browser_sync_baseline", [], |row| row.get(0))?;
    if count != 0 {
        return Ok(());
    }
    let snapshot = session_rows::read(db)?.unwrap_or_default();
    append(db, outbox::changes(None, &snapshot, default_space_title).into_iter().map(Item::Change).collect())?;
    write_baseline(db, &Baseline::default())?;
    db.execute("UPDATE browser_sync_state SET cursor = 0 WHERE id = 1", [])?;
    Ok(())
}

// MARK: - Joining an account

pub fn join_pending(db: &Connection) -> Result<bool> {
    let value: Option<String> = db
        .query_row("SELECT value FROM browser_preferences WHERE key = ?", [migrations::SYNC_JOIN_PENDING], |row| {
            row.get(0)
        })
        .optional()?;
    Ok(value.as_deref() == Some("1"))
}

pub fn set_join_pending(db: &Connection, pending: bool) -> Result<()> {
    if pending {
        db.execute(
            "INSERT OR REPLACE INTO browser_preferences (key, value) VALUES (?, '1')",
            [migrations::SYNC_JOIN_PENDING],
        )?;
    } else {
        db.execute("DELETE FROM browser_preferences WHERE key = ?", [migrations::SYNC_JOIN_PENDING])?;
    }
    Ok(())
}

/// Whether the account state about to be stored is this profile's first, and ends the wait for it. `baseline`
/// is the stored one, before the new events. A profile that stored account state before (an older version of
/// the app took it through its first pull) joined then.
pub fn begin_join(db: &Connection, baseline: &Baseline) -> Result<bool> {
    if !join_pending(db)? {
        return Ok(false);
    }
    set_join_pending(db, false)?;
    let cursor: i64 = db
        .query_row("SELECT cursor FROM browser_sync_state WHERE id = 1", [], |row| row.get(0))
        .optional()?
        .unwrap_or(0);
    Ok(cursor == 0 && baseline.entities.is_empty())
}

/// Joins this device's own session to the account whose state `baseline` holds now, before the first
/// projection. Nothing was sent yet: a push needs a stored pull first. So the queue can start over from the
/// session, and does in two cases:
/// - A Space took a new identity (`outbox::joined_session` has the rule).
/// - The queue holds deletions. They were made before the device saw the account, so they name its own
///   entities. One of those shares its identity with every fresh profile, the first Space: sent, its deletion
///   would delete the account's Space of that identity with every tab in it.
///
/// The new queue holds the session's records and no deletion, and the deletions noted in the baseline since
/// the binding go with the old one, so they hide nothing of the account's.
pub fn join_account(
    db: &Connection,
    baseline: &mut Baseline,
    default_space_title: &str,
) -> Result<Vec<CoreSyncSpaceRename>> {
    let mut deletes = false;
    for (mutation, _) in read_queue(db, None)? {
        let CoreQueuedMutation::Legacy { changes, .. } = mutation else { return Ok(Vec::new()) };
        deletes |= changes.iter().any(|change| change.op == CoreSyncOp::Delete);
    }
    let local = session_rows::read(db)?;
    let joined =
        local.as_ref().and_then(|local| outbox::joined_session(local, baseline, default_space_title, uuid::random));
    if joined.is_none() && !deletes {
        return Ok(Vec::new());
    }
    let mut renames = Vec::new();
    if let Some(joined) = joined {
        session_rows::write(db, &joined.snapshot)?;
        renames = joined.renames.into_iter().map(|(from, to)| CoreSyncSpaceRename { from, to }).collect();
    }
    let stored = session_rows::read(db)?.unwrap_or_default();
    db.execute("DELETE FROM browser_sync_outbox", [])?;
    append(db, outbox::changes(None, &stored, default_space_title).into_iter().map(Item::Change).collect())?;
    let entities = &baseline.entities;
    baseline.deleted.retain(|key| entities.get(key).is_some_and(|entity| entity.change.op == CoreSyncOp::Delete));
    Ok(renames)
}

// MARK: - Folder state

/// Where the profile stands with folder state (`migrations::SYNC_FOLDER_STATE`): absent while the server
/// never offered it, `offered` once a pull said the server carries it, `on` once the profile writes it,
/// `away` when the server of a profile that wrote it stopped carrying it, `back` when it offers it again.
fn folder_state(db: &Connection) -> Result<Option<String>> {
    preference(db, migrations::SYNC_FOLDER_STATE)
}

fn preference(db: &Connection, key: &str) -> Result<Option<String>> {
    Ok(db.query_row("SELECT value FROM browser_preferences WHERE key = ?", [key], |row| row.get(0)).optional()?)
}

fn set_preference(db: &Connection, key: &str, value: Option<&str>) -> Result<()> {
    match value {
        Some(value) => {
            db.execute("INSERT OR REPLACE INTO browser_preferences (key, value) VALUES (?, ?)", [key, value])?
        }
        None => db.execute("DELETE FROM browser_preferences WHERE key = ?", [key])?,
    };
    Ok(())
}

/// Whether this profile's rows say if a folder is open, and its folders are as the account has them.
pub fn folder_state_enabled(db: &Connection) -> Result<bool> {
    Ok(folder_state(db)?.as_deref() == Some("on"))
}

/// The folder state to store once a pull said whether the server carries it; `None` when it stays as it is.
pub fn folder_state_after_offer(db: &Connection, offered: bool) -> Result<Option<Option<&'static str>>> {
    Ok(match (folder_state(db)?.as_deref(), offered) {
        (None, true) => Some(Some("offered")),
        (Some("away"), true) => Some(Some("back")),
        (Some("offered"), false) => Some(None),
        (Some("on" | "back"), false) => Some(Some("away")),
        _ => None,
    })
}

/// What the pull about to be stored said of the server: it carries folder state, or it does not (any more).
pub fn set_folder_state_offered(db: &Connection, offered: bool) -> Result<()> {
    match folder_state_after_offer(db, offered)? {
        Some(next) => set_preference(db, migrations::SYNC_FOLDER_STATE, next),
        None => Ok(()),
    }
}

/// Forgets folder state with the account.
pub fn forget_folder_state(db: &Connection) -> Result<()> {
    for key in [
        migrations::SYNC_FOLDER_STATE,
        migrations::SYNC_FOLDER_STATE_OWED,
        migrations::SYNC_FOLDER_STATE_WITHHELD,
        migrations::SYNC_ROWS_APPLIED,
    ] {
        set_preference(db, key, None)?;
    }
    Ok(())
}

/// A set of identities kept under a preference as a JSON array.
fn identities(db: &Connection, key: &str) -> Result<HashSet<String>> {
    Ok(preference(db, key)?.and_then(|ids| serde_json::from_str(&ids).ok()).unwrap_or_default())
}

fn set_identities(db: &Connection, key: &str, ids: HashSet<String>) -> Result<()> {
    if ids.is_empty() {
        return set_preference(db, key, None);
    }
    let mut ids: Vec<String> = ids.into_iter().collect();
    ids.sort();
    set_preference(db, key, Some(&serde_json::to_string(&ids).unwrap_or_default()))
}

fn add_identities(db: &Connection, key: &str, ids: impl IntoIterator<Item = String>) -> Result<()> {
    let mut known = identities(db, key)?;
    let count = known.len();
    known.extend(ids);
    if known.len() == count { Ok(()) } else { set_identities(db, key, known) }
}

/// Whether the identity was in the set, which no longer has it.
fn remove_identity(db: &Connection, key: &str, id: &str) -> Result<bool> {
    let mut known = identities(db, key)?;
    if !known.remove(id) {
        return Ok(false);
    }
    set_identities(db, key, known)?;
    Ok(true)
}

/// The folders whose state the person set here while the server could not take it.
fn owed_folder_states(db: &Connection) -> Result<HashSet<String>> {
    identities(db, migrations::SYNC_FOLDER_STATE_OWED)
}

fn owe_folder_states(db: &Connection, ids: impl IntoIterator<Item = String>) -> Result<()> {
    add_identities(db, migrations::SYNC_FOLDER_STATE_OWED, ids)
}

/// The server answered that the row's identity already has a receipt for other content. For a row rewritten
/// without folder state that means the server applied the row as it was before: sending what is left would
/// run its operations a second time, over what other devices did since. True when it is such a row; it then
/// stays in the queue, unsent, until the next pull, which brings what it did and drops it.
pub fn note_row_conflict(db: &Connection, id: &str) -> Result<bool> {
    if row_awaits_pull(db, id)? {
        return Ok(true);
    }
    if !remove_identity(db, migrations::SYNC_FOLDER_STATE_WITHHELD, id)? {
        return Ok(false);
    }
    add_identities(db, migrations::SYNC_ROWS_APPLIED, [id.to_owned()])?;
    Ok(true)
}

/// Whether the server already applied the queued row and a pull is to drop it.
pub fn row_awaits_pull(db: &Connection, id: &str) -> Result<bool> {
    Ok(identities(db, migrations::SYNC_ROWS_APPLIED)?.contains(id))
}

/// In a pull's transaction: drops the rows the server had applied before they were rewritten. The pull read
/// the log to its end after the server said so, so the baseline now holds what those rows did.
pub fn drop_applied_rows(db: &Connection) -> Result<()> {
    for id in identities(db, migrations::SYNC_ROWS_APPLIED)? {
        db.execute("DELETE FROM browser_sync_outbox WHERE mutation_id = ?", [id])?;
    }
    set_preference(db, migrations::SYNC_ROWS_APPLIED, None)
}

/// Starts (or resumes) writing folder state, once the server offers it and the profile writes version 4
/// rows. The device gives the account what `folders::state_adoption_operations` says of `local`, the session
/// before this pull's projection. Folders the pull brings are not in `local`, so a new device says nothing
/// of the folders it was just given.
pub fn adopt_folder_state(db: &Connection, baseline: &Baseline, local: Option<&CoreSessionSnapshot>) -> Result<()> {
    if !matches!(folder_state(db)?.as_deref(), Some("offered" | "back")) || !folder_sync_enabled(db)? {
        return Ok(());
    }
    if let Some(local) = local {
        let pending: Vec<CoreQueuedMutation> = read_queue(db, None)?.into_iter().map(|row| row.0).collect();
        let values = outbox::effective_changes(baseline, &pending);
        let owed = owed_folder_states(db)?;
        let operations = folders::state_adoption_operations(local, &values, &owed);
        append(db, operations.into_iter().map(Item::Folder).collect())?;
    }
    set_preference(db, migrations::SYNC_FOLDER_STATE_OWED, None)?;
    set_preference(db, migrations::SYNC_FOLDER_STATE, Some("on"))
}

/// Rewrites a queued row for a server that does not carry folder state, which refuses the field: the row
/// goes on without it, and a row that only set states goes away. The folders stay as the person left them
/// here, and their state is owed to the account: it goes up when a server carries it again. Rows behind
/// this one are not held up.
///
/// The row keeps its identity. If the server applied it as it was and the answer was lost, the identity has
/// a receipt for the other content and the server refuses the rewritten row (`note_row_conflict`) instead
/// of running its operations again.
pub fn withhold_folder_state(db: &Connection, id: &str) -> Result<()> {
    let row: Option<(Vec<u8>, i64)> = db
        .query_row("SELECT payload, protocol_version FROM browser_sync_outbox WHERE mutation_id = ?", [id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    let Some((payload, version)) = row else { return Ok(()) };
    let mutation =
        codec::queued_mutation(version, &payload).map_err(|error| CoreStoreError::queue_row(error, version))?;
    let CoreQueuedMutation::Folders { operations, .. } = mutation else { return Ok(()) };
    if !folders::carries_state(&operations) {
        return Ok(());
    }
    let (operations, owed) = folders::without_state(operations);
    owe_folder_states(db, owed)?;
    // A row with state means the profile wrote it; until a pull offers it again, each device keeps its own.
    set_preference(db, migrations::SYNC_FOLDER_STATE, Some("away"))?;
    if operations.is_empty() {
        db.execute("DELETE FROM browser_sync_outbox WHERE mutation_id = ?", [id])?;
        return Ok(());
    }
    let rewritten = CoreQueuedMutation::Folders { id: id.to_owned(), operations };
    let payload = codec::queued_mutation_json(&rewritten)
        .write(codec::queued_mutation_format(&rewritten))
        .map_err(|_| CoreStoreError::MutationTooLarge)?;
    db.execute("UPDATE browser_sync_outbox SET payload = ? WHERE mutation_id = ?", params![payload, id])?;
    add_identities(db, migrations::SYNC_FOLDER_STATE_WITHHELD, [id.to_owned()])
}

// MARK: - Projection

/// Stores the session the baseline and the queue project, and the baseline. An ACK of a change already
/// shown projects the stored session again and skips the rewrite.
pub fn write_projection(
    db: &Connection,
    baseline: &Baseline,
    memo: &Arc<CoreSyncReplayMemo>,
) -> Result<CoreSessionSnapshot> {
    let local = session_rows::read(db)?;
    let (pending, rows): (Vec<CoreQueuedMutation>, Vec<CoreSyncQueuedRowIdentity>) =
        read_queue(db, None)?.into_iter().unzip();
    // Each ACK removes the head row; the memo lets it skip replaying the rest.
    let values = outbox::effective_changes_reusing(baseline, &pending, rows, memo);
    let mut projected = if folder_sync_enabled(db)? {
        folders::snapshot(&values, local.as_ref())
    } else {
        outbox::snapshot(&values, local.as_ref())
    };
    // A folder is open or closed as the account has it, once the profile syncs that. Until then, and for a
    // folder the account has no state for (an old client made it), a folder this device shows keeps its
    // state, and one new to it arrives closed, so a first sync does not unfold every folder of every Space.
    if let Some(folders) = &mut projected.pinned_tab_folders {
        let stateful = folder_state_enabled(db)?;
        let known: HashMap<&str, bool> = local
            .iter()
            .flat_map(|local| local.pinned_tab_folders.iter().flatten())
            .map(|folder| (folder.id.as_str(), folder.is_expanded))
            .collect();
        for folder in folders.iter_mut() {
            match known.get(folder.id.as_str()) {
                Some(shown) if !stateful => folder.is_expanded = *shown,
                Some(_) => {}
                None => {
                    let stated = values
                        .get(&key(CoreSyncEntityType::Folder, &folder.id))
                        .and_then(|change| change.folder_data.as_ref())
                        .is_some_and(|data| data.is_expanded.is_some());
                    if !stated {
                        folder.is_expanded = false;
                    }
                }
            }
        }
    }
    write_baseline(db, baseline)?;
    match local {
        Some(local) if session_rows::is_stored_unchanged(&local, &projected) => return Ok(local),
        // SQLite can dirty a page even when an unconditional DELETE finds no rows.
        // The caller still presents the empty snapshot, just as after a full write.
        None if projected.tabs.is_empty()
            && projected.spaces.is_none()
            && projected.pinned_tab_folders.is_none()
            && projected.split_groups.is_none()
            && !session_rows::has_orphaned_rows(db)? =>
        {
            return Ok(projected);
        }
        _ => {}
    }
    session_rows::write(db, &projected)?;
    Ok(projected)
}

/// Stores a session edited on this device and, with an account, queues its changes in the profile's
/// protocol version. Deletes become tombstones in the baseline at once.
pub fn save_local_snapshot(
    db: &Connection,
    snapshot: &CoreSessionSnapshot,
    sync_move: Option<&[CoreSyncEntityRef]>,
    default_space_title: &str,
) -> Result<()> {
    let previous = session_rows::read(db)?;
    if stored_owner(db)?.is_none() {
        return session_rows::write(db, snapshot);
    }
    let mut baseline = read_baseline(db)?;
    let filtered = outbox::removing_deleted_entities(snapshot, &baseline.deleted);
    session_rows::write(db, &filtered)?;
    // Read back generated legacy tab IDs before making the immutable payload.
    let normalized = session_rows::read(db)?.unwrap_or_default();
    let version: i64 = db
        .query_row("SELECT new_mutation_version FROM browser_sync_state WHERE id = 1", [], |row| row.get(0))
        .optional()?
        .unwrap_or(2);
    let unchanged = previous.as_ref().is_some_and(|previous| session_rows::same_snapshot(previous, &normalized));
    match version {
        2 => {
            let pending: Vec<CoreQueuedMutation> = read_queue(db, None)?.into_iter().map(|row| row.0).collect();
            let changes =
                outbox::rebased_changes(previous.as_ref(), &normalized, &baseline, &pending, default_space_title);
            for change in changes.iter().filter(|change| change.op == CoreSyncOp::Delete) {
                baseline.deleted.insert(key_of(change));
            }
            append(db, changes.into_iter().map(Item::Change).collect())?;
        }
        3 => {
            // Version 3 cannot name a folder root: infer its tab movements instead of reading an empty tab
            // hint as no move.
            let tab_ids: Option<Vec<String>> = sync_move.and_then(|items| {
                let tab_ids: Vec<String> = items
                    .iter()
                    .filter(|item| item.entity_type == CoreSyncEntityType::Tab)
                    .map(|item| item.entity_id.clone())
                    .collect();
                (!tab_ids.is_empty() && items.iter().all(|item| item.entity_type == CoreSyncEntityType::Tab))
                    .then_some(tab_ids)
            });
            let previous = previous.unwrap_or_default();
            let hints =
                tab_ids.map(|ids| if session_rows::same_snapshot(&previous, &normalized) { Vec::new() } else { ids });
            let operations = semantic::operations(Some(&previous), &normalized, hints.as_deref(), default_space_title);
            for operation in &operations {
                match operation {
                    CoreSemanticOperation::DeleteSpace { id } => {
                        baseline.deleted.insert(key(CoreSyncEntityType::Space, id));
                    }
                    CoreSemanticOperation::DeleteTab { id } => {
                        baseline.deleted.insert(key(CoreSyncEntityType::Tab, id));
                    }
                    _ => {}
                }
            }
            append(db, operations.into_iter().map(Item::Semantic).collect())?;
        }
        4 => {
            if matches!(folder_state(db)?.as_deref(), Some("away" | "back")) {
                // No row can say it now: a folder opened or closed here is owed to the account.
                let was: HashMap<&str, bool> = previous
                    .iter()
                    .flat_map(|previous| previous.pinned_tab_folders.iter().flatten())
                    .map(|folder| (folder.id.as_str(), folder.is_expanded))
                    .collect();
                let toggled = normalized
                    .pinned_tab_folders
                    .iter()
                    .flatten()
                    .filter(|folder| was.get(folder.id.as_str()).is_some_and(|open| *open != folder.is_expanded))
                    .map(|folder| folder.id.clone());
                owe_folder_states(db, toggled)?;
            }
            let hints = sync_move.map(|items| if unchanged { Vec::new() } else { items.to_vec() });
            let operations = folders::operations_with_state(
                previous.as_ref(),
                &normalized,
                hints.as_deref(),
                default_space_title,
                folder_state_enabled(db)?,
            );
            for operation in &operations {
                let reference = match operation {
                    CoreFolderOperation::DeleteSpace { id } => Some((CoreSyncEntityType::Space, id)),
                    CoreFolderOperation::DeleteTab { id } => Some((CoreSyncEntityType::Tab, id)),
                    CoreFolderOperation::DeleteFolder { id } => Some((CoreSyncEntityType::Folder, id)),
                    _ => None,
                };
                if let Some((entity_type, id)) = reference {
                    baseline.deleted.insert(key(entity_type, id));
                }
            }
            append(db, operations.into_iter().map(Item::Folder).collect())?;
        }
        version => return Err(CoreStoreError::UnsupportedProtocolVersion { version }),
    }
    write_baseline(db, &baseline)
}

// MARK: - Acknowledgements and pulls

pub fn acknowledge(
    db: &Connection,
    id: &str,
    protocol_version: i64,
    events: &[CoreSyncEvent],
    owner: &CoreSyncOwner,
    memo: &Arc<CoreSyncReplayMemo>,
) -> Result<CoreSessionSnapshot> {
    require_owner(db, owner)?;
    let stored: Option<i64> = db
        .query_row("SELECT protocol_version FROM browser_sync_outbox WHERE mutation_id = ?", [id], |row| row.get(0))
        .optional()?;
    let Some(stored) = stored else {
        // A duplicate ACK cannot bring in unproven events after its row is gone.
        return Ok(session_rows::read(db)?.unwrap_or_default());
    };
    if stored != protocol_version {
        return Err(CoreStoreError::ProtocolVersionMismatch);
    }
    import_expiry_recovery(db, events, owner)?;
    let mut baseline = read_baseline(db)?;
    let space_events: Vec<CoreSyncEvent> = events.iter().filter(|event| event.belongs_to_spaces()).cloned().collect();
    baseline.apply(&space_events).map_err(|_| CoreStoreError::InvalidEvent)?;
    apply_boost_events(db, events)?;
    apply_mobile_tab_events(db, events)?;
    if stored == 6 {
        // The queued write left the overlay even when the server kept a newer state.
        db.execute("UPDATE browser_sync_state SET boost_revision = boost_revision + 1 WHERE id = 1", [])?;
    }
    if stored == 7 {
        db.execute("UPDATE browser_sync_state SET mobile_tab_revision = mobile_tab_revision + 1 WHERE id = 1", [])?;
    }
    db.execute("DELETE FROM browser_sync_outbox WHERE mutation_id = ?", [id])?;
    db.execute("DELETE FROM browser_sync_automatic_expiry WHERE mutation_id = ?", [id])?;
    remove_identity(db, migrations::SYNC_FOLDER_STATE_WITHHELD, id)?;
    write_projection(db, &baseline, memo)
}

#[allow(clippy::too_many_arguments)]
pub fn complete_bootstrap(
    db: &Connection,
    events: &[CoreSyncEvent],
    cursor: i64,
    owner: &CoreSyncOwner,
    protocol_version: i64,
    local_boosts: Vec<CoreSyncBoostEntry>,
    local_mobile_tabs: Vec<CoreSyncMobileTabEntry>,
    default_space_title: &str,
    memo: &Arc<CoreSyncReplayMemo>,
) -> Result<CoreSessionSnapshot> {
    require_owner(db, owner)?;
    drop_applied_rows(db)?;
    let pending: Vec<CoreQueuedMutation> = read_queue(db, None)?.into_iter().map(|row| row.0).collect();
    if !pending.iter().all(|mutation| (4..=7).contains(&mutation.protocol_version())) {
        return Err(CoreStoreError::BootstrapRequiresLegacyDrain);
    }
    let local = session_rows::read(db)?.unwrap_or_default();
    let previous = read_baseline(db)?;
    // A session with anything in it joins at its first version 2 pull, which leaves legacy rows to drain
    // before this point; only an empty one gets here first, and it has nothing to rename.
    begin_join(db, &previous)?;
    import_expiry_recovery(db, events, owner)?;
    let mut baseline = Baseline { entities: HashMap::new(), deleted: previous.deleted };
    let space_events: Vec<CoreSyncEvent> = events.iter().filter(|event| event.belongs_to_spaces()).cloned().collect();
    baseline.apply(&space_events).map_err(|_| CoreStoreError::InvalidEvent)?;
    if protocol_version >= 6 {
        // Rebuild from zero, keeping deletions this device already knows.
        let mut boosts = read_boost_baseline(db)?.tombstones();
        boosts.apply(events).map_err(|_| CoreStoreError::InvalidEvent)?;
        write_boost_baseline(db, &boosts)?;
        let state = CoreSyncBoostState::new(&boosts, &pending);
        append(db, state.adoption_operations(&local_boosts).into_iter().map(Item::Boost).collect())?;
        db.execute(
            "UPDATE browser_sync_state SET boost_sync_enabled = 1, boost_revision = boost_revision + 1 WHERE id = 1",
            [],
        )?;
    }
    if protocol_version >= 7 {
        let mut tabs = read_mobile_tab_baseline(db)?.tombstones();
        tabs.apply(events).map_err(|_| CoreStoreError::InvalidEvent)?;
        write_mobile_tab_baseline(db, &tabs)?;
        let state = CoreSyncMobileTabState::new(&tabs, &pending);
        append(db, state.adoption_operations(&local_mobile_tabs).into_iter().map(Item::MobileTab).collect())?;
        db.execute(
            "UPDATE browser_sync_state SET mobile_tab_sync_enabled = 1, mobile_tab_revision = mobile_tab_revision + 1
WHERE id = 1",
            [],
        )?;
    }
    if !folder_sync_enabled(db)? {
        let values = outbox::effective_changes(&baseline, &pending);
        // The folders this device made go up with their state when the server carries it.
        let adoption = folders::adoption_operations_with_state(
            &local,
            &values,
            &baseline.deleted,
            default_space_title,
            matches!(folder_state(db)?.as_deref(), Some("offered" | "on" | "back")),
        );
        append(db, adoption.into_iter().map(Item::Folder).collect())?;
    }
    db.execute("UPDATE browser_sync_state SET new_mutation_version = 4, cursor = ? WHERE id = 1", [cursor])?;
    adopt_folder_state(db, &baseline, Some(&local))?;
    db.execute("UPDATE browser_sync_state SET expiry_recovery_enabled = ? WHERE id = 1", [protocol_version >= 5])?;
    write_projection(db, &baseline, memo)
}

// MARK: - Expiry

pub fn enqueue_expiry(
    db: &Connection,
    id: String,
    operations: Vec<CoreSyncExpiryOperation>,
    owner: &CoreSyncOwner,
    automatic_baseline: Option<Vec<u8>>,
) -> Result<()> {
    require_owner(db, owner)?;
    if !folder_sync_enabled(db)? || !flag(db, "expiry_recovery_enabled")? {
        return Err(CoreStoreError::ExpiryBootstrapRequired);
    }
    expiry::validate_mutation(&id, &operations)?;
    if let Some(automatic) = &automatic_baseline {
        let count: i64 = db.query_row("SELECT COUNT(*) FROM browser_sync_outbox", [], |row| row.get(0))?;
        if count != 0 || stored_baseline_bytes(db)?.as_ref() != Some(automatic) {
            return Err(CoreStoreError::CandidatesChanged);
        }
    }
    let mutation = CoreQueuedMutation::Expiry { id: id.clone(), operations };
    let existing: Option<(i64, Vec<u8>)> = db
        .query_row("SELECT protocol_version, payload FROM browser_sync_outbox WHERE mutation_id = ?", [&id], |row| {
            Ok((row.get(0)?, row.get(1)?))
        })
        .optional()?;
    if let Some((version, payload)) = existing {
        let stored =
            codec::queued_mutation(version, &payload).map_err(|error| CoreStoreError::queue_row(error, version))?;
        let identical = match (&stored, &mutation) {
            (
                CoreQueuedMutation::Expiry { id: stored_id, operations: stored_operations },
                CoreQueuedMutation::Expiry { operations, .. },
            ) => {
                same(stored_id, &id)
                    && stored_operations.len() == operations.len()
                    && stored_operations.iter().zip(operations).all(|(left, right)| {
                        same(&left.entity_id, &right.entity_id)
                            && left.expected_server_seq == right.expected_server_seq
                            && left.inactive_for_seconds == right.inactive_for_seconds
                    })
            }
            _ => false,
        };
        if version != 5 || !identical {
            return Err(CoreStoreError::MutationIdentityConflict);
        }
        return Ok(());
    }
    // Measure the body as the transport sends it, escaped slashes included.
    let wire = codec::push_request_json(&mutation, "00000000-0000-4000-8000-000000000000")
        .write(Format::DEFAULT)
        .map_err(|_| CoreStoreError::MutationTooLarge)?;
    if wire.len() > BODY_LIMIT {
        return Err(CoreStoreError::MutationTooLarge);
    }
    insert_row(db, &mutation)?;
    if automatic_baseline.is_some() {
        db.execute("INSERT INTO browser_sync_automatic_expiry (mutation_id, attempted) VALUES (?, 0)", [&id])?;
    }
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub fn expiry_candidates(
    db: &Connection,
    owner: &CoreSyncOwner,
    state: &CoreSyncExpirySchedulingState,
    now: f64,
    ignoring_mutation_id: Option<&str>,
    after: Option<&CoreSyncExpiryCandidateCursor>,
    excluding: &[CoreSyncExpiryCandidateCursor],
    validating_entity_ids: Option<&[String]>,
) -> Result<CoreSyncExpiryCandidateBatch> {
    match stored_owner(db) {
        Ok(Some(stored)) if same_owner(&stored, owner) => {}
        _ => return Err(CoreStoreError::OwnerMismatch),
    }
    let payload = stored_baseline_bytes(db)?.unwrap_or_default();
    let empty = CoreSyncExpiryCandidateBatch { baseline: Bytes(payload.clone()), operations: Vec::new() };
    let Some(seconds) = state.inactive_for_seconds else { return Ok(empty) };
    if !now.is_finite()
        || !crate::sync::is_sync_expiry_interval(seconds)
        || validating_entity_ids.is_some_and(|ids| ids.len() > 100)
        || queue_count_except(db, ignoring_mutation_id.unwrap_or_default())? != 0
    {
        return Ok(empty);
    }
    let baseline: Baseline = codec::outbox_baseline(&payload).map_err(CoreStoreError::stored)?.into();
    let local: HashMap<String, (String, Option<f64>)> = {
        let mut statement = db.prepare("SELECT id, placement, last_activity_timestamp FROM browser_tabs")?;
        statement
            .query_map([], |row| {
                Ok((row.get::<_, Option<String>>(0)?, row.get::<_, String>(1)?, row.get::<_, Option<f64>>(2)?))
            })?
            .collect::<rusqlite::Result<Vec<_>>>()?
            .into_iter()
            .filter_map(|(id, placement, activity)| id.map(|id| (id, (placement, activity))))
            .collect()
    };
    let cutoff = now - seconds as f64;
    let contains = |list: &[String], id: &str| list.iter().any(|other| same(other, id));
    let mut candidates: Vec<&outbox::CoreSyncBaselineEntity> = baseline
        .entities
        .iter()
        .filter(|(key, entity)| {
            let change = &entity.change;
            let Some(tab) = &change.tab_data else { return false };
            let activity = dates::projected_timestamp(tab.last_activity_at.as_deref(), None);
            !baseline.deleted.contains(*key)
                && entity.server_seq > 0
                && change.entity_type == CoreSyncEntityType::Tab
                && change.op == CoreSyncOp::Upsert
                && validating_entity_ids.is_none_or(|ids| contains(ids, &change.entity_id))
                && !excluding
                    .iter()
                    .any(|cursor| cursor.server_seq == entity.server_seq && same(&cursor.entity_id, &change.entity_id))
                && !contains(&state.protected_tab_ids, &change.entity_id)
                && tab.placement == CoreTabPlacement::Temporary
                && activity.is_some_and(|activity| activity.is_finite() && activity <= cutoff)
                && local.get(&change.entity_id).is_some_and(|(placement, activity)| {
                    placement == "temporary"
                        && activity.is_some_and(|activity| activity.is_finite() && activity <= cutoff)
                })
        })
        .map(|(_, entity)| entity)
        .collect();
    candidates.sort_by(|left, right| {
        left.server_seq.cmp(&right.server_seq).then_with(|| order(&left.change.entity_id, &right.change.entity_id))
    });
    // Rotate before limiting the batch: rejected unchanged candidates cannot keep the first hundred places.
    let start = after
        .and_then(|cursor| {
            candidates.iter().position(|candidate| {
                candidate.server_seq > cursor.server_seq
                    || (candidate.server_seq == cursor.server_seq
                        && order(&candidate.change.entity_id, &cursor.entity_id).is_gt())
            })
        })
        .unwrap_or(0);
    let operations = candidates[start..]
        .iter()
        .chain(candidates[..start].iter())
        .take(100)
        .map(|entity| CoreSyncExpiryOperation {
            entity_id: entity.change.entity_id.clone(),
            expected_server_seq: entity.server_seq,
            inactive_for_seconds: seconds,
        })
        .collect();
    Ok(CoreSyncExpiryCandidateBatch { baseline: Bytes(payload), operations })
}

/// Imports the archive entries expired tabs' recovery copies give, once per event. Must precede baseline
/// deletion and queue removal in the same transaction; the receipt survives a local Clear or Restore and a
/// rebootstrap.
pub fn import_expiry_recovery(db: &Connection, events: &[CoreSyncEvent], owner: &CoreSyncOwner) -> Result<()> {
    let mut ordered: Vec<&CoreSyncEvent> = events.iter().collect();
    ordered.sort_by_key(|event| event.server_seq);
    let mut context: Option<(Option<CoreSessionSnapshot>, Vec<CoreQueuedMutation>)> = None;
    for event in ordered {
        let CoreSyncEventData::Deleted { auto_archive: Some(recovery), .. } = &event.data else { continue };
        let identity = Json::Array(vec![
            Json::string(&owner.base_url),
            Json::string(&owner.user_id),
            Json::String(event.server_seq.to_string()),
            Json::string(&event.entity_id),
        ])
        .write(Format::SORTED)
        .map_err(|_| CoreStoreError::InvalidEvent)?;
        let event_id = format!("sync-expiry-{}", hex(&archive::sha256(&identity)));
        let mut canonical =
            expiry::archive_entry(recovery, event, &event_id).map_err(|_| CoreStoreError::InvalidEvent)?;
        canonical.closed_by = Some(CoreTabArchiveCloseKind::Automatic);
        let digest = archive::sha256(
            &codec::auto_archive_json(recovery).write(Format::SORTED).map_err(|_| CoreStoreError::InvalidEvent)?,
        );
        let previous: Option<Vec<u8>> = db
            .query_row(
                "SELECT payload_digest FROM browser_sync_expiry_imports WHERE event_id = ?",
                [&event_id],
                |row| row.get(0),
            )
            .optional()?;
        if let Some(previous) = previous {
            if previous != digest {
                return Err(CoreStoreError::InvalidEvent);
            }
            continue;
        }
        if context.is_none() {
            let pending = read_queue(db, None)?.into_iter().map(|row| row.0).collect();
            context = Some((session_rows::read(db)?, pending));
        }
        let (local, pending) = context.as_ref().expect("read above");
        let mut entries = vec![canonical.clone()];
        entries.extend(expiry::local_entries(&canonical, pending, local.as_ref()));
        for entry in &entries {
            archive::validate(entry).map_err(|_| CoreStoreError::InvalidArchiveEntry)?;
            archive_rows::insert_entry(db, entry)?;
        }
        db.execute(
            "INSERT INTO browser_sync_expiry_imports (event_id, payload_digest) VALUES (?, ?)",
            params![event_id, digest.to_vec()],
        )?;
        db.execute("UPDATE browser_sync_state SET archive_revision = archive_revision + 1 WHERE id = 1", [])?;
    }
    Ok(())
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

// MARK: - Archive actions

/// Returns false only for an exact action already committed. Its effects and the following session and
/// outbox write share the caller's transaction.
pub fn apply_archive_action(
    db: &Connection,
    action: &CoreTabArchiveAction,
    snapshot: &CoreSessionSnapshot,
    projection: Option<&CoreSessionSnapshot>,
) -> Result<bool> {
    let has = |snapshot: &CoreSessionSnapshot, id: &str| {
        snapshot.tabs.iter().any(|tab| tab.id.as_deref().is_some_and(|tab_id| same(tab_id, id)))
    };
    match action {
        CoreTabArchiveAction::Insert { entry } => {
            let fingerprint = archive_rows::fingerprint(entry)?;
            let existing: Option<Vec<u8>> = db
                .query_row("SELECT entry_digest FROM browser_tab_archive_receipts WHERE id = ?", [&entry.id], |row| {
                    row.get(0)
                })
                .optional()?;
            if let Some(existing) = existing {
                if existing != fingerprint {
                    return Err(CoreStoreError::ArchiveIdConflict);
                }
                return Ok(false);
            }
            if let Some(projection) = projection {
                // The receipt is checked first: replaying this preclose session after an insert would
                // bring its tab back.
                session_rows::write(db, projection)?;
            }
            let tab_id = entry.tab.id.as_deref().unwrap_or_default();
            let previous = session_rows::read(db)?;
            let valid = match &entry.group {
                // A deleted Space's or folder's tabs leave the session now. The group holds them as the window had
                // them, which may be newer than the last save, so a tab opened a moment ago need not be saved yet.
                Some(group) => {
                    let removed = archive::archived_tab_ids(entry);
                    let belongs = |tab: &CoreTabSnapshot| match &group.space {
                        Some(space) => {
                            tab.placement != CoreTabPlacement::App
                                && same(tab.space_id.as_deref().unwrap_or(DEFAULT_SPACE_ID), &space.id)
                        }
                        None => {
                            tab.placement == CoreTabPlacement::SpacePinned
                                && tab
                                    .pinned_folder_id
                                    .as_deref()
                                    .is_some_and(|id| group.folders.iter().any(|folder| same(id, &folder.id)))
                        }
                    };
                    // A stale window must not discard a tab added by sync or a peer after the prompt.
                    !removed.iter().any(|id| has(snapshot, id))
                        && !snapshot.tabs.iter().any(belongs)
                        && !snapshot
                            .spaces
                            .iter()
                            .flatten()
                            .any(|space| group.space.as_ref().is_some_and(|old| same(&old.id, &space.id)))
                        && !snapshot
                            .pinned_tab_folders
                            .iter()
                            .flatten()
                            .any(|folder| group.folders.iter().any(|old| same(&old.id, &folder.id)))
                        && previous.iter().flat_map(|session| &session.tabs).filter(|tab| belongs(tab)).all(|tab| {
                            tab.id
                                .as_deref()
                                .is_some_and(|id| has(snapshot, id) || removed.iter().any(|old| same(old, id)))
                        })
                }
                None => {
                    previous.is_some_and(|previous| {
                        previous
                            .tabs
                            .iter()
                            .find(|tab| tab.id.as_deref().is_some_and(|id| same(id, tab_id)))
                            .is_some_and(|tab| session_rows::same_tab(tab, &entry.tab))
                    }) && !has(snapshot, tab_id)
                }
            };
            if !valid {
                return Err(CoreStoreError::InvalidArchiveTransition);
            }
            db.execute(
                "INSERT INTO browser_tab_archive_receipts (id, entry_digest) VALUES (?, ?)",
                params![entry.id, fingerprint],
            )?;
            archive_rows::insert_content(db, entry, None)?;
            Ok(true)
        }
        CoreTabArchiveAction::Restore { archive_id, tab_id } => {
            let receipt: Option<Option<String>> = db
                .query_row(
                    "SELECT restored_tab_id FROM browser_tab_archive_receipts WHERE id = ?",
                    [archive_id],
                    |row| row.get(0),
                )
                .optional()?;
            let Some(restored_id) = receipt else { return Err(CoreStoreError::ArchiveEntryMissing) };
            if let Some(restored_id) = restored_id {
                if !same(&restored_id, tab_id) {
                    return Err(CoreStoreError::ArchiveAlreadyRestored);
                }
                return Ok(false);
            }
            let entry = archive_rows::load_entry(db, archive_id)?.ok_or(CoreStoreError::ArchiveEntryMissing)?;
            if entry.tab.id.as_deref().is_some_and(|id| same(id, tab_id))
                || session_rows::read(db)?.is_some_and(|stored| has(&stored, tab_id))
            {
                return Err(CoreStoreError::RestoredTabIdNotFresh);
            }
            if stored_owner(db)?.is_some() && read_baseline(db)?.deleted.contains(&key(CoreSyncEntityType::Tab, tab_id))
            {
                return Err(CoreStoreError::RestoredTabIdNotFresh);
            }
            let restored = snapshot.tabs.iter().find(|tab| tab.id.as_deref().is_some_and(|id| same(id, tab_id)));
            let valid = if let Some(group) = &entry.group {
                let previous = session_rows::read(db)?.unwrap_or_default();
                if stored_owner(db)?.is_some() {
                    let deleted = read_baseline(db)?.deleted;
                    let removed = outbox::removed_entities(snapshot, &deleted);
                    if !removed.tabs.is_empty() || !removed.folders.is_empty() || !removed.spaces.is_empty() {
                        return Err(CoreStoreError::InvalidArchiveTransition);
                    }
                }
                group_restore_matches(group, tab_id, snapshot, &previous)
            } else {
                restored.is_some_and(|restored| {
                    restored.space_id.as_deref().is_some_and(|space_id| {
                        snapshot
                            .spaces
                            .as_ref()
                            .is_some_and(|spaces| spaces.iter().any(|space| same(&space.id, space_id)))
                    }) && restored.placement == CoreTabPlacement::Temporary
                        && restored.pinned_folder_id.is_none()
                        && same(&restored.url_string, &entry.tab.url_string)
                        && crate::sync::text::same_option(
                            restored.user_title_override.as_deref(),
                            entry.tab.user_title_override.as_deref(),
                        )
                })
            };
            if !valid {
                return Err(CoreStoreError::InvalidArchiveTransition);
            }
            db.execute(
                "UPDATE browser_tab_archive_receipts SET restored_tab_id = ? WHERE id = ? AND restored_tab_id IS NULL",
                params![tab_id, archive_id],
            )?;
            db.execute("DELETE FROM browser_tab_archive WHERE id = ?", [archive_id])?;
            Ok(true)
        }
    }
}

/// Both UIs append the restore plan before publishing the new sidebar. The first new tab identifies
/// the receipt. Check the complete plan so a partial restore cannot consume the only recovery copy.
fn group_restore_matches(
    group: &CoreTabArchiveGroup,
    tab_id: &str,
    snapshot: &CoreSessionSnapshot,
    previous: &CoreSessionSnapshot,
) -> bool {
    let all_folders = snapshot.pinned_tab_folders.as_deref().unwrap_or_default();
    let Some(start) = snapshot.tabs.len().checked_sub(group.tabs.len()) else { return false };
    let Some(folder_start) = all_folders.len().checked_sub(group.folders.len()) else { return false };
    let tabs = &snapshot.tabs[start..];
    let folders = &all_folders[folder_start..];
    let Some(first) = tabs.first() else { return false };
    let Some(space_id) = &first.space_id else { return false };
    let Some(space) = snapshot.spaces.iter().flatten().find(|space| same(&space.id, space_id)) else { return false };
    if !first.id.as_deref().is_some_and(|id| same(id, tab_id)) {
        return false;
    }
    let mut ids = Vec::new();
    if group.kind == CoreTabArchiveGroupKind::Space {
        if previous.spaces.iter().flatten().any(|old| same(&old.id, space_id)) {
            return false;
        }
        ids.push(space_id.clone());
    }
    for folder in folders {
        if previous.pinned_tab_folders.iter().flatten().any(|old| same(&old.id, &folder.id)) {
            return false;
        }
        ids.push(folder.id.clone());
    }
    for tab in tabs {
        let Some(id) = &tab.id else { return false };
        if previous.tabs.iter().any(|old| old.id.as_deref().is_some_and(|old| same(id, old))) {
            return false;
        }
        ids.push(id.clone());
    }
    let all_splits = snapshot.split_groups.as_deref().unwrap_or_default();
    let split_count = group.split_groups.as_ref().map_or(0, Vec::len);
    let Some(split_start) = all_splits.len().checked_sub(split_count) else { return false };
    let (existing, splits) = all_splits.split_at(split_start);
    for split in splits {
        // The session writer keeps the first group claiming an id or pane. A collision would
        // silently discard part of the restore after the receipt had been consumed.
        if previous.split_groups.iter().flatten().any(|old| same(&old.id, &split.id))
            || existing.iter().any(|other| {
                same(&other.id, &split.id)
                    || other.tab_ids.iter().any(|id| split.tab_ids.iter().any(|member| same(id, member)))
            })
        {
            return false;
        }
        ids.push(split.id.clone());
    }
    let now = tabs
        .iter()
        .find(|tab| tab.placement == CoreTabPlacement::Temporary)
        .and_then(|tab| tab.last_activity_timestamp)
        .unwrap_or_default();
    let Some(plan) = archive::tab_archive_group_restore(
        group.clone(),
        ids,
        Some(space_id.clone()),
        folders.first().and_then(|folder| folder.parent_folder_id.clone()),
        now,
    ) else {
        return false;
    };
    plan.space.as_ref().is_none_or(|expected| {
        session_rows::same_space(
            expected,
            &CoreSpaceSnapshot { selected_tab_index: expected.selected_tab_index, ..space.clone() },
        ) && expected.profile_directory == space.profile_directory
            && expected.color_name == space.color_name
    }) && plan.folders.iter().zip(folders).all(|(expected, actual)| session_rows::same_folder(expected, actual))
        && plan.tabs.iter().zip(tabs).all(|(expected, actual)| session_rows::same_tab(expected, actual))
        && plan.split_groups.iter().zip(splits).all(|(expected, actual)| session_rows::same_group(expected, actual))
}
