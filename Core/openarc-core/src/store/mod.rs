//! The profile's SQLite database: the session the sidebar shows, its preferences, the tab archive, notes,
//! and the sync state (account, cursor, outbox, baselines). Every write is one transaction, so the session
//! and the sync rows it queues commit together or not at all.
//!
//! The schema and migrations are GRDB's (`migrations`), so the file the app has kept since its first
//! version opens here, and other connections in the process (GRDB's, a test's) can share it.

mod archive_rows;
mod migrations;
pub mod records;
pub(crate) mod session_rows;
pub mod snapshots;
mod sync_rows;

#[cfg(test)]
mod folder_state_tests;
#[cfg(test)]
mod join_tests;
#[cfg(test)]
mod tests;

use crate::bytes::Bytes;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex, MutexGuard};

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use crate::sync::archive;
use crate::sync::boosts::{CoreSyncBoostState, InvalidMutation};
use crate::sync::codec::{self, QueueRowError};
use crate::sync::json::{self, Format};
use crate::sync::mobile_tabs::CoreSyncMobileTabState;
use crate::sync::model::*;
use crate::sync::outbox::CoreSyncReplayMemo;
use crate::sync::text::same;

use records::*;

pub use migrations::identifiers as migration_identifiers;

const TEMPORARY_TAB_LIFETIME: &str = "browser.settings.temporaryTabLifetime";
const AUTOMATIC_TAB_ARCHIVAL_ENABLED: &str = "browser.settings.automaticTabArchivalEnabled";
const SYNC_CURSOR: &str = "browser.sync.cursor";
const TAB_LIFETIMES: [&str; 5] = ["12h", "24h", "3d", "7d", "30d"];

/// Why a store call failed. The apps map each case to their own error types.
#[derive(Clone, Debug, PartialEq, Eq, thiserror::Error, uniffi::Error)]
pub enum CoreStoreError {
    #[error("the profile has no sync account")]
    OwnerNotBound,
    #[error("the profile belongs to another sync account")]
    OwnerMismatch,
    #[error("invalid sync cursor")]
    InvalidCursor,
    #[error("the stored sync account is unreadable")]
    InvalidStoredOwner,
    #[error("sync needs a new sign-in")]
    AuthenticationRequired,
    #[error("the stored sign-in state is unreadable")]
    InvalidAuthenticationState,
    #[error("unsupported sync protocol version {version}")]
    UnsupportedProtocolVersion { version: i64 },
    #[error("the queued row has another protocol version")]
    ProtocolVersionMismatch,
    #[error("a queued row's identity does not match its payload")]
    InvalidMutationIdentity,
    #[error("a sync write is too large")]
    MutationTooLarge,
    #[error("queued legacy rows must drain first")]
    BootstrapRequiresLegacyDrain,
    #[error("expiry needs its bootstrap first")]
    ExpiryBootstrapRequired,
    #[error("a queued row with this identity differs")]
    MutationIdentityConflict,
    #[error("invalid limit")]
    InvalidLimit,
    #[error("invalid sync event")]
    InvalidEvent,
    #[error("invalid expiry request")]
    InvalidExpiry,
    #[error("the expiry candidates changed")]
    CandidatesChanged,
    #[error("invalid boost write")]
    InvalidBoost,
    #[error("invalid mobile tab write")]
    InvalidMobileTab,
    #[error("the archive entry was restored already")]
    ArchiveAlreadyRestored,
    #[error("another archive entry has this identity")]
    ArchiveIdConflict,
    #[error("the archive entry is missing")]
    ArchiveEntryMissing,
    #[error("invalid archive entry")]
    InvalidArchiveEntry,
    #[error("invalid archive transition")]
    InvalidArchiveTransition,
    #[error("invalid archive cursor")]
    InvalidArchiveCursor,
    #[error("invalid archive limit")]
    InvalidArchiveLimit,
    #[error("invalid archive query")]
    InvalidArchiveQuery,
    #[error("invalid archive boundary")]
    InvalidArchiveBoundary,
    #[error("the restored tab needs a fresh identity")]
    RestoredTabIdNotFresh,
    #[error("archive actions need a local write")]
    ArchiveRequiresLocalWrite,
    #[error("a move names one item twice")]
    DuplicateMoveIds,
    #[error("a synced profile cannot import sessions")]
    SyncedProfile,
    #[error("invalid stored setting")]
    InvalidSettings,
    /// The app's import callback failed; the app keeps its own error.
    #[error("the session import failed")]
    ImportFailed,
    #[error("unreadable stored data: {reason}")]
    InvalidStoredData { reason: String },
    /// SQLite's extended result code and message.
    #[error("SQLite error {code}: {reason}")]
    Database { code: i32, reason: String },
}

impl CoreStoreError {
    pub(crate) fn stored(error: json::DecodeError) -> Self {
        Self::InvalidStoredData { reason: error.0 }
    }

    fn queue_row(error: QueueRowError, version: i64) -> Self {
        match error {
            QueueRowError::UnsupportedProtocolVersion(version) => Self::UnsupportedProtocolVersion { version },
            QueueRowError::InvalidMutationIdentity => Self::InvalidMutationIdentity,
            QueueRowError::Invalid(message) => match version {
                5 => Self::InvalidExpiry,
                6 => Self::InvalidBoost,
                7 => Self::InvalidMobileTab,
                _ => Self::InvalidStoredData { reason: message },
            },
        }
    }
}

impl From<rusqlite::Error> for CoreStoreError {
    fn from(error: rusqlite::Error) -> Self {
        match &error {
            rusqlite::Error::SqliteFailure(failure, message) => Self::Database {
                code: failure.extended_code,
                reason: message.clone().unwrap_or_else(|| error.to_string()),
            },
            rusqlite::Error::InvalidColumnType(..)
            | rusqlite::Error::FromSqlConversionFailure(..)
            | rusqlite::Error::IntegralValueOutOfRange(..) => Self::InvalidStoredData { reason: error.to_string() },
            _ => Self::Database { code: 1, reason: error.to_string() },
        }
    }
}

pub type Result<T> = std::result::Result<T, CoreStoreError>;

/// Builds the session an import adds, inside the import's transaction.
#[uniffi::export(with_foreign)]
pub trait CoreSessionImport: Send + Sync {
    /// The session to store, given the stored one. An error cancels the import.
    fn snapshot(&self, stored: Option<CoreSessionSnapshot>)
    -> std::result::Result<CoreSessionSnapshot, CoreStoreError>;
}

/// A profile's database, open for one process. Calls run one at a time.
#[derive(uniffi::Object)]
pub struct CoreSessionStore {
    connection: Mutex<Connection>,
    /// The last queue replay; used only inside writes, which run one at a time.
    memo: Arc<CoreSyncReplayMemo>,
    default_space_title: String,
    path: String,
    /// The Spaces the join renamed, until the service hands them to the app.
    join_renames: Mutex<Vec<CoreSyncSpaceRename>>,
    /// Whether this store kept its restore point for the join already: a retried pull keeps no second one.
    join_restore_point_kept: AtomicBool,
    /// The database as the last empty pull left it, when storing that pull changed nothing.
    settled: Mutex<Option<sync_rows::ChangeMark>>,
}

impl CoreSessionStore {
    /// A desktop feed needs a signed-in owner in this same read. The phone's local publication
    /// still reads its own baseline while offline.
    pub(crate) fn mobile_tab_state(&self, owner: Option<&CoreSyncOwner>) -> Result<Option<CoreSyncMobileTabState>> {
        self.read(|db| {
            let Some(stored) = sync_rows::stored_owner(db)? else { return Ok(None) };
            if let Some(owner) = owner
                && (!sync_rows::same_owner(&stored, owner)
                    || sync_rows::requires_sign_in(db)?
                    || sync_rows::flag(db, "paused")?)
            {
                return Ok(None);
            }
            if !sync_rows::flag(db, "mobile_tab_sync_enabled")? {
                return Ok(None);
            }
            let pending: Vec<CoreQueuedMutation> =
                sync_rows::read_queue(db, None)?.into_iter().map(|row| row.0).collect();
            Ok(Some(CoreSyncMobileTabState::new(&sync_rows::read_mobile_tab_baseline(db)?, &pending)))
        })
    }

    fn connection(&self) -> MutexGuard<'_, Connection> {
        self.connection.lock().unwrap_or_else(|poisoned| poisoned.into_inner())
    }

    fn write<T>(&self, body: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        let mut connection = self.connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let value = body(&transaction)?;
        transaction.commit()?;
        Ok(value)
    }

    fn write_with_settled<T>(
        &self,
        body: impl FnOnce(&Transaction) -> Result<(T, Option<sync_rows::ChangeMark>)>,
    ) -> Result<T> {
        let mut connection = self.connection();
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Deferred)?;
        let (value, settled) = body(&transaction)?;
        transaction.commit()?;
        *self.settled.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) = settled;
        Ok(value)
    }

    fn read<T>(&self, body: impl FnOnce(&Transaction) -> Result<T>) -> Result<T> {
        self.write(body)
    }

    /// Opens the database at `path` with migrations limited to `last` (tests reopen old schemas).
    pub fn open_migrated(path: &str, default_space_title: &str, last: Option<&str>) -> Result<Arc<Self>> {
        if let Some(parent) = Path::new(path).parent() {
            std::fs::create_dir_all(parent)
                .map_err(|error| CoreStoreError::Database { code: 14, reason: error.to_string() })?;
        }
        let mut connection = Connection::open(path)?;
        // GRDB's defaults: foreign keys on, and a busy database fails at once.
        connection.busy_timeout(std::time::Duration::ZERO)?;
        connection.execute_batch("PRAGMA foreign_keys = ON")?;
        migrations::migrate(&mut connection, last)?;
        let store = Arc::new(Self {
            connection: Mutex::new(connection),
            memo: CoreSyncReplayMemo::new(),
            default_space_title: default_space_title.to_owned(),
            path: path.to_owned(),
            join_renames: Mutex::default(),
            join_restore_point_kept: AtomicBool::new(false),
            settled: Mutex::default(),
        });
        if last.is_none() {
            store.write(|db| {
                if sync_rows::stored_owner(db)?.is_some() {
                    sync_rows::initialize_outbox(db, &store.default_space_title)?;
                }
                Ok(())
            })?;
        }
        Ok(store)
    }
}

fn preference(db: &Connection, key: &str) -> Result<Option<String>> {
    Ok(db.query_row("SELECT value FROM browser_preferences WHERE key = ?", [key], |row| row.get(0)).optional()?)
}

fn upsert_preference(db: &Connection, key: &str, value: &str) -> Result<()> {
    db.execute(
        "INSERT INTO browser_preferences (key, value) VALUES (?, ?)
ON CONFLICT(key) DO UPDATE SET value = excluded.value",
        params![key, value],
    )?;
    Ok(())
}

fn validate_write(write: &CoreSessionWrite) -> Result<()> {
    if let CoreSessionWriteOrigin::Local { sync_move: Some(items) } = &write.origin {
        let duplicate = items.iter().enumerate().any(|(index, item)| {
            items[..index]
                .iter()
                .any(|other| other.entity_type == item.entity_type && same(&other.entity_id, &item.entity_id))
        });
        if duplicate {
            return Err(CoreStoreError::DuplicateMoveIds);
        }
    }
    let local = matches!(write.origin, CoreSessionWriteOrigin::Local { .. });
    if write.archive_projection_snapshot.is_some() {
        if !local {
            return Err(CoreStoreError::ArchiveRequiresLocalWrite);
        }
        if !matches!(write.archive_action, Some(CoreTabArchiveAction::Insert { .. })) {
            return Err(CoreStoreError::InvalidArchiveTransition);
        }
    }
    let Some(action) = &write.archive_action else { return Ok(()) };
    if !local {
        return Err(CoreStoreError::ArchiveRequiresLocalWrite);
    }
    let has_tab = |id: &str| -> Vec<&CoreTabSnapshot> {
        write.snapshot.tabs.iter().filter(|tab| tab.id.as_deref().is_some_and(|tab_id| same(tab_id, id))).collect()
    };
    match action {
        CoreTabArchiveAction::Insert { entry } => {
            archive::validate(entry).map_err(|_| CoreStoreError::InvalidArchiveEntry)?;
            if archive::archived_tab_ids(entry).iter().any(|id| !has_tab(id).is_empty()) {
                return Err(CoreStoreError::InvalidArchiveTransition);
            }
        }
        CoreTabArchiveAction::Restore { archive_id, tab_id } => {
            let matching = has_tab(tab_id);
            if archive_id.is_empty()
                || tab_id.is_empty()
                || matching.len() != 1
                || matching[0].placement == CoreTabPlacement::App
            {
                return Err(CoreStoreError::InvalidArchiveTransition);
            }
        }
    }
    Ok(())
}

impl CoreSessionStore {
    /// Closes several background tabs in one local edit. Each has its own Archive receipt, but
    /// other windows and sync must see only the final session. A stale row or receipt cancels them all.
    pub fn archive_temporary_tabs(&self, mut next: CoreSessionSnapshot, entries: &[CoreTabArchiveEntry]) -> Result<()> {
        use crate::sync::text::canonical;
        use std::collections::HashMap;

        let invalid = || CoreStoreError::InvalidArchiveTransition;
        let mut closing = HashMap::with_capacity(entries.len());
        for entry in entries {
            archive::validate(entry).map_err(|_| CoreStoreError::InvalidArchiveEntry)?;
            let id = entry.tab.id.as_deref().ok_or_else(invalid)?;
            if entry.group.is_some()
                || entry.tab.placement != CoreTabPlacement::Temporary
                || closing.insert(canonical(id), &entry.tab).is_some()
            {
                return Err(invalid());
            }
        }
        if closing.is_empty() {
            return Err(invalid());
        }
        self.write(|db| {
            let mut expected = session_rows::read(db)?.ok_or_else(invalid)?;
            if expected
                .split_groups
                .iter()
                .flatten()
                .flat_map(|group| &group.tab_ids)
                .any(|id| closing.contains_key(canonical(id).as_ref()))
            {
                return Err(invalid());
            }
            let mut kept = Vec::with_capacity(expected.tabs.len());
            for tab in expected.tabs {
                if let Some(record) = tab.id.as_deref().and_then(|id| closing.remove(canonical(id).as_ref())) {
                    if !session_rows::same_tab(&tab, record)
                        || tab.page_title != record.page_title
                        || tab.system_image_name != record.system_image_name
                    {
                        return Err(invalid());
                    }
                } else {
                    kept.push(tab);
                }
            }
            expected.tabs = kept;
            // An active window can advance its shown tab's activity before the next autosave.
            // Accept only forward progress. In particular, do not write over a newer stored tab.
            for (old, new) in expected.tabs.iter_mut().zip(&next.tabs) {
                if new.last_activity_timestamp > old.last_activity_timestamp {
                    old.last_activity_timestamp = new.last_activity_timestamp;
                }
            }
            // Removing rows can shift selection indices. Empty lists have no rows in SQLite.
            for (old, new) in expected.spaces.iter_mut().flatten().zip(next.spaces.iter().flatten()) {
                old.selected_tab_index = new.selected_tab_index;
            }
            next.pinned_tab_folders = next.pinned_tab_folders.filter(|rows| !rows.is_empty());
            next.split_groups = next.split_groups.filter(|rows| !rows.is_empty());
            if !closing.is_empty()
                || expected.split_groups.is_some() != next.split_groups.is_some()
                || !session_rows::is_stored_unchanged(&expected, &next)
            {
                return Err(invalid());
            }
            for entry in entries {
                archive_rows::insert_entry(db, entry)?;
            }
            sync_rows::save_local_snapshot(db, &next, None, &self.default_space_title)
        })
    }

    /// Whether storing an empty pull that ended at `cursor` would change nothing. The stored session is computed
    /// from the database alone, so this holds while nobody wrote to it since an empty pull last changed nothing.
    pub(crate) fn empty_pull_is_settled(
        &self,
        owner: CoreSyncOwner,
        cursor: i64,
        enable_semantic_mutations: bool,
        folder_state_offered: bool,
    ) -> Result<bool> {
        if cursor < 0 {
            return Err(CoreStoreError::InvalidCursor);
        }
        if !self.join_renames.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).is_empty() {
            return Ok(false);
        }
        let Some(settled) = *self.settled.lock().unwrap_or_else(|poisoned| poisoned.into_inner()) else {
            return Ok(false);
        };
        self.read(|db| {
            sync_rows::require_owner(db, &owner)?;
            if sync_rows::change_mark(db)? != settled
                || sync_rows::folder_state_after_offer(db, folder_state_offered)?.is_some()
            {
                return Ok(false);
            }
            Ok(db.query_row(
                "SELECT cursor >= ?1 AND (new_mutation_version >= 3 OR NOT ?2) FROM browser_sync_state WHERE id = 1",
                params![cursor, enable_semantic_mutations],
                |row| row.get(0),
            )?)
        })
    }
}

#[uniffi::export]
impl CoreSessionStore {
    /// Opens or creates the database at `path` and brings its schema up to date. `default_space_title`
    /// names the Space that tabs without one belong to, in the app's language.
    #[uniffi::constructor]
    pub fn new(path: String, default_space_title: String) -> Result<Arc<Self>> {
        Self::open_migrated(&path, &default_space_title, None)
    }

    // MARK: Session

    pub fn load_snapshot(&self) -> Result<Option<CoreSessionSnapshot>> {
        self.read(|db| session_rows::read(db))
    }

    pub fn has_completed_session_import(&self, identifier: String) -> Result<bool> {
        self.read(|db| Ok(preference(db, &format!("session_import:{identifier}"))?.as_deref() == Some("1")))
    }

    /// Imports a session once: the marker and the imported state commit together, so a retry after a
    /// crash cannot bring back tabs the user has since closed. Returns whether it imported.
    pub fn import_session_once(&self, identifier: String, import: Arc<dyn CoreSessionImport>) -> Result<bool> {
        self.write(|db| {
            let key = format!("session_import:{identifier}");
            if preference(db, &key)?.as_deref() == Some("1") {
                return Ok(false);
            }
            // Import precedes account binding: identities that may have tombstones need their own merge.
            if sync_rows::stored_owner(db)?.is_some() {
                return Err(CoreStoreError::SyncedProfile);
            }
            let snapshot = import.snapshot(session_rows::read(db)?)?;
            sync_rows::save_local_snapshot(db, &snapshot, None, &self.default_space_title)?;
            db.execute("INSERT OR REPLACE INTO browser_preferences (key, value) VALUES (?, '1')", [key])?;
            Ok(true)
        })
    }

    /// Commits the whole ordered batch or nothing.
    pub fn write_session_batch(&self, writes: Vec<CoreSessionWrite>) -> Result<()> {
        if writes.is_empty() {
            return Ok(());
        }
        writes.iter().try_for_each(validate_write)?;
        self.write(|db| {
            for write in &writes {
                if let Some(action) = &write.archive_action
                    && !sync_rows::apply_archive_action(
                        db,
                        action,
                        &write.snapshot,
                        write.archive_projection_snapshot.as_ref(),
                    )?
                {
                    // A receipt retry must not replay an old full session over later edits.
                    continue;
                }
                match &write.origin {
                    CoreSessionWriteOrigin::Local { sync_move } => {
                        sync_rows::save_local_snapshot(
                            db,
                            &write.snapshot,
                            sync_move.as_deref(),
                            &self.default_space_title,
                        )?;
                    }
                    CoreSessionWriteOrigin::RemoteProjection => session_rows::write(db, &write.snapshot)?,
                }
                if let Some(CoreTabArchiveAction::Restore { tab_id, .. }) = &write.archive_action {
                    // Permanent remote tombstones may filter the destination: never consume an entry
                    // without its new tab.
                    let restored = session_rows::read(db)?.is_some_and(|snapshot| {
                        snapshot.tabs.iter().any(|tab| tab.id.as_deref().is_some_and(|id| same(id, tab_id)))
                    });
                    if !restored {
                        return Err(CoreStoreError::InvalidArchiveTransition);
                    }
                }
            }
            Ok(())
        })
    }

    // MARK: Archive

    pub fn load_archive_entry(&self, id: String) -> Result<Option<CoreTabArchiveEntry>> {
        self.read(|db| archive_rows::load_entry(db, &id))
    }

    pub fn load_archive_page(
        &self,
        query: String,
        cursor: Option<CoreTabArchiveCursor>,
        limit: i64,
    ) -> Result<CoreTabArchivePage> {
        self.read(|db| archive_rows::read_page(db, &query, cursor.as_ref(), limit))
    }

    /// Adds entries brought from another browser, in one transaction, skipping any this archive held before
    /// (a receipt outlives a removed entry, so a second import brings nothing back). Returns how many it added.
    pub fn import_archive_entries(&self, entries: Vec<CoreTabArchiveEntry>) -> Result<u32> {
        let entries: Vec<CoreTabArchiveEntry> =
            entries.into_iter().filter(|entry| archive::validate(entry).is_ok()).collect();
        if entries.is_empty() {
            return Ok(0);
        }
        self.write(|db| {
            let mut added = 0;
            for entry in &entries {
                let known: bool = db.query_row(
                    "SELECT EXISTS (SELECT 1 FROM browser_tab_archive_receipts WHERE id = ?)",
                    [&entry.id],
                    |row| row.get(0),
                )?;
                if !known {
                    archive_rows::insert_entry(db, entry)?;
                    added += 1;
                }
            }
            Ok(added)
        })
    }

    /// The durable insertion high-water mark, captured before Clear is confirmed.
    pub fn archive_clear_boundary(&self) -> Result<i64> {
        self.read(|db| {
            Ok(db
                .query_row("SELECT seq FROM sqlite_sequence WHERE name = 'browser_tab_archive'", [], |row| row.get(0))
                .optional()?
                .unwrap_or(0))
        })
    }

    /// Keeps a page that never was a tab in the Archive, as a small window's page once the window closes: no tab
    /// leaves the session with it.
    pub fn archive_page(&self, entry: CoreTabArchiveEntry) -> Result<()> {
        archive::validate(&entry).map_err(|_| CoreStoreError::InvalidArchiveEntry)?;
        self.write(|db| archive_rows::insert_entry(db, &entry))
    }

    pub fn remove_archive_entry(&self, id: String) -> Result<bool> {
        if id.is_empty() {
            return Err(CoreStoreError::InvalidArchiveEntry);
        }
        self.write(|db| Ok(db.execute("DELETE FROM browser_tab_archive WHERE id = ?", [id])? > 0))
    }

    pub fn clear_archive(&self, boundary: i64) -> Result<i64> {
        if boundary < 0 {
            return Err(CoreStoreError::InvalidArchiveBoundary);
        }
        self.write(|db| {
            Ok(db.execute("DELETE FROM browser_tab_archive WHERE insertion_sequence <= ?", [boundary])? as i64)
        })
    }

    // MARK: Preferences

    pub fn preference(&self, key: String) -> Result<Option<String>> {
        self.read(|db| preference(db, &key))
    }

    /// Sets or, with `None`, removes a preference.
    pub fn set_preference(&self, key: String, value: Option<String>) -> Result<()> {
        self.write(|db| {
            match value {
                Some(value) => upsert_preference(db, &key, &value)?,
                None => {
                    db.execute("DELETE FROM browser_preferences WHERE key = ?", [key])?;
                }
            }
            Ok(())
        })
    }

    pub fn load_automatic_tab_archival_settings(&self) -> Result<CoreAutomaticArchivalSettings> {
        self.read(|db| {
            let enabled = preference(db, AUTOMATIC_TAB_ARCHIVAL_ENABLED)?;
            let lifetime = preference(db, TEMPORARY_TAB_LIFETIME)?;
            if !matches!(enabled.as_deref(), None | Some("0") | Some("1"))
                || lifetime.as_deref().is_some_and(|raw| !TAB_LIFETIMES.contains(&raw))
            {
                return Err(CoreStoreError::InvalidSettings);
            }
            Ok(CoreAutomaticArchivalSettings { enabled: enabled.as_deref() == Some("1"), lifetime })
        })
    }

    pub fn save_automatic_tab_archival(&self, enabled: bool, lifetime: String) -> Result<()> {
        self.write(|db| {
            upsert_preference(db, AUTOMATIC_TAB_ARCHIVAL_ENABLED, if enabled { "1" } else { "0" })?;
            upsert_preference(db, TEMPORARY_TAB_LIFETIME, &lifetime)
        })
    }

    /// The pre-account cursor; once an account is bound, only a response proven to be its own moves it.
    pub fn save_legacy_sync_cursor(&self, cursor: i64) -> Result<()> {
        self.write(|db| {
            if sync_rows::stored_owner(db)?.is_none() {
                upsert_preference(db, SYNC_CURSOR, &cursor.to_string())?;
            }
            Ok(())
        })
    }

    // MARK: Notes

    pub fn load_notes(&self) -> Result<Vec<CoreNote>> {
        self.read(|db| {
            let mut statement = db.prepare("SELECT id, title, markdown, created_at, updated_at FROM browser_notes")?;
            Ok(statement
                .query_map([], |row| {
                    Ok(CoreNote {
                        id: row.get(0)?,
                        title: row.get(1)?,
                        markdown: row.get(2)?,
                        created_at: row.get(3)?,
                        updated_at: row.get(4)?,
                    })
                })?
                .collect::<rusqlite::Result<_>>()?)
        })
    }

    pub fn save_note(&self, note: CoreNote) -> Result<()> {
        self.write(|db| {
            db.execute(
                "INSERT INTO browser_notes (id, title, markdown, created_at, updated_at) VALUES (?, ?, ?, ?, ?)
ON CONFLICT(id) DO UPDATE SET title = excluded.title, markdown = excluded.markdown,
    updated_at = excluded.updated_at",
                params![note.id, note.title, note.markdown, note.created_at, note.updated_at],
            )?;
            Ok(())
        })
    }

    pub fn delete_note(&self, id: String) -> Result<()> {
        self.write(|db| {
            db.execute("DELETE FROM browser_notes WHERE id = ?", [&id])?;
            db.execute("DELETE FROM browser_note_images WHERE note_id = ?", [&id])?;
            Ok(())
        })
    }

    pub fn load_note_image(&self, id: String) -> Result<Option<Bytes>> {
        self.read(|db| {
            Ok(db.query_row("SELECT data FROM browser_note_images WHERE id = ?", [id], |row| row.get(0)).optional()?)
        })
    }

    pub fn save_note_images(&self, images: std::collections::HashMap<String, Bytes>, note_id: String) -> Result<()> {
        if images.is_empty() {
            return Ok(());
        }
        self.write(|db| {
            for (id, data) in &images {
                db.execute(
                    "INSERT OR REPLACE INTO browser_note_images (id, note_id, data) VALUES (?, ?, ?)",
                    params![id, note_id, data],
                )?;
            }
            Ok(())
        })
    }

    pub fn delete_note_images(&self, note_id: String, keeping: Vec<String>) -> Result<()> {
        self.write(|db| {
            let stored: Vec<String> = {
                let mut statement = db.prepare("SELECT id FROM browser_note_images WHERE note_id = ?")?;
                statement.query_map([&note_id], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?
            };
            for id in stored.iter().filter(|id| !keeping.iter().any(|kept| same(kept, id))) {
                db.execute("DELETE FROM browser_note_images WHERE id = ?", [id])?;
            }
            Ok(())
        })
    }

    // MARK: Sync account

    pub fn sync_owner(&self) -> Result<Option<CoreSyncOwner>> {
        self.read(|db| sync_rows::stored_owner(db))
    }

    /// Binds the profile to an account; the first binding seeds the outbox with the stored session.
    pub fn bind_sync_owner(&self, owner: CoreSyncOwner) -> Result<()> {
        self.write(|db| {
            if sync_rows::requires_sign_in(db)? {
                return Err(CoreStoreError::AuthenticationRequired);
            }
            if let Some(existing) = sync_rows::stored_owner(db)? {
                if !sync_rows::same_owner(&existing, &owner) {
                    return Err(CoreStoreError::OwnerMismatch);
                }
                return sync_rows::initialize_outbox(db, &self.default_space_title);
            }
            db.execute(
                "INSERT INTO browser_sync_state (id, base_url, user_id, cursor, paused) VALUES (1, ?, ?, 0, 0)",
                params![owner.base_url, owner.user_id],
            )?;
            // A v1 cursor has no proven server or account: never give it to a new owner.
            db.execute("UPDATE browser_preferences SET value = '0' WHERE key = ?", [SYNC_CURSOR])?;
            sync_rows::set_join_pending(db, true)?;
            sync_rows::initialize_outbox(db, &self.default_space_title)
        })
    }

    pub fn sync_cursor(&self, owner: CoreSyncOwner) -> Result<i64> {
        self.read(|db| {
            sync_rows::require_owner(db, &owner)?;
            Ok(db
                .query_row("SELECT cursor FROM browser_sync_state WHERE id = 1", [], |row| row.get(0))
                .optional()?
                .unwrap_or(0))
        })
    }

    pub fn save_sync_cursor(&self, cursor: i64, owner: CoreSyncOwner) -> Result<()> {
        if cursor < 0 {
            return Err(CoreStoreError::InvalidCursor);
        }
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            db.execute("UPDATE browser_sync_state SET cursor = MAX(cursor, ?) WHERE id = 1", [cursor])?;
            Ok(())
        })
    }

    pub fn pause_sync(&self) -> Result<()> {
        self.write(|db| {
            if sync_rows::requires_sign_in(db)? {
                return Err(CoreStoreError::AuthenticationRequired);
            }
            db.execute("UPDATE browser_sync_state SET paused = 1 WHERE id = 1", [])?;
            Ok(())
        })
    }

    /// Independent of the account: a logout before adoption must also quarantine credentials the
    /// keychain failed to remove.
    pub fn requires_sync_sign_in(&self) -> Result<bool> {
        self.read(|db| sync_rows::requires_sign_in(db))
    }

    pub fn require_sync_sign_in(&self) -> Result<()> {
        self.write(|db| {
            db.execute(
                "INSERT OR REPLACE INTO browser_preferences (key, value) VALUES (?, '1')",
                [migrations::SYNC_REQUIRES_SIGN_IN],
            )?;
            db.execute("UPDATE browser_sync_state SET paused = 1 WHERE id = 1", [])?;
            Ok(())
        })
    }

    /// Unbinds the profile from a deleted account: its owner, cursor, outbox and baselines go, so the next
    /// account adopts the profile from scratch. Spaces, tabs, folders, boosts and the archive stay. Sign-in
    /// stays required until `allow_sync_sign_in` confirms the credentials are gone.
    pub fn forget_sync_account(&self) -> Result<()> {
        self.write(|db| {
            db.execute(
                "INSERT OR REPLACE INTO browser_preferences (key, value) VALUES (?, '1')",
                [migrations::SYNC_REQUIRES_SIGN_IN],
            )?;
            db.execute_batch(
                "DELETE FROM browser_sync_state;
DELETE FROM browser_sync_baseline;
DELETE FROM browser_sync_outbox;
DELETE FROM browser_sync_expiry_imports;
DELETE FROM browser_sync_automatic_expiry;
DELETE FROM browser_sync_boost_baseline;
DELETE FROM browser_sync_mobile_tab_baseline;",
            )?;
            db.execute("UPDATE browser_preferences SET value = '0' WHERE key = ?", [SYNC_CURSOR])?;
            sync_rows::set_join_pending(db, false)?;
            sync_rows::forget_folder_state(db)?;
            Ok(())
        })
    }

    /// Ends the sign-in requirement of a profile no account owns, once its credentials are removed.
    pub fn allow_sync_sign_in(&self) -> Result<()> {
        self.write(|db| {
            if sync_rows::stored_owner(db)?.is_some() {
                return Err(CoreStoreError::OwnerMismatch);
            }
            db.execute(
                "UPDATE browser_preferences SET value = '0' WHERE key = ?",
                [migrations::SYNC_REQUIRES_SIGN_IN],
            )?;
            Ok(())
        })
    }

    /// Only a newly authenticated, durably saved credential clears a logout. It never adopts an unbound
    /// local profile.
    pub fn complete_sync_authentication(&self, owner: CoreSyncOwner) -> Result<()> {
        self.write(|db| {
            sync_rows::requires_sign_in(db)?;
            if let Some(existing) = sync_rows::stored_owner(db)? {
                if !sync_rows::same_owner(&existing, &owner) {
                    return Err(CoreStoreError::OwnerMismatch);
                }
                db.execute("UPDATE browser_sync_state SET paused = 0 WHERE id = 1", [])?;
            }
            db.execute(
                "UPDATE browser_preferences SET value = '0' WHERE key = ?",
                [migrations::SYNC_REQUIRES_SIGN_IN],
            )?;
            Ok(())
        })
    }

    pub fn is_sync_paused(&self, owner: CoreSyncOwner) -> Result<bool> {
        self.read(|db| {
            sync_rows::require_owner(db, &owner)?;
            Ok(db
                .query_row("SELECT paused FROM browser_sync_state WHERE id = 1", [], |row| row.get(0))
                .optional()?
                .unwrap_or(false))
        })
    }

    pub fn resume_sync(&self, owner: CoreSyncOwner) -> Result<()> {
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            if sync_rows::requires_sign_in(db)? {
                return Err(CoreStoreError::AuthenticationRequired);
            }
            db.execute("UPDATE browser_sync_state SET paused = 0 WHERE id = 1", [])?;
            Ok(())
        })
    }

    // MARK: Sync queue and baselines

    pub fn load_snapshot_for_sync(&self, owner: CoreSyncOwner) -> Result<Option<CoreSessionSnapshot>> {
        self.read(|db| {
            sync_rows::require_owner(db, &owner)?;
            session_rows::read(db)
        })
    }

    pub fn pending_sync_queue(&self, owner: CoreSyncOwner, limit: i64) -> Result<Vec<CoreQueuedMutation>> {
        if limit <= 0 {
            return Err(CoreStoreError::InvalidLimit);
        }
        self.read(|db| {
            sync_rows::require_owner(db, &owner)?;
            Ok(sync_rows::read_queue(db, Some(limit))?.into_iter().map(|(mutation, _)| mutation).collect())
        })
    }

    /// Queues an expiry request without hiding its tab or changing the baseline. A retry reuses the
    /// queued row unchanged; once an ACK removes it, each new sweep needs a fresh identity.
    pub fn enqueue_sync_expiry(
        &self,
        id: String,
        operations: Vec<CoreSyncExpiryOperation>,
        owner: CoreSyncOwner,
        automatic_baseline: Option<Bytes>,
    ) -> Result<()> {
        self.write(|db| sync_rows::enqueue_expiry(db, id, operations, &owner, automatic_baseline.map(Vec::from)))
    }

    /// Tabs that automatic expiry may ask the server to expire: canonical temporary tabs inactive both on
    /// the server and here for the whole interval, a hundred at most, starting after `after`.
    #[allow(clippy::too_many_arguments)]
    pub fn sync_expiry_candidates(
        &self,
        owner: CoreSyncOwner,
        state: CoreSyncExpirySchedulingState,
        now: f64,
        ignoring_mutation_id: Option<String>,
        after: Option<CoreSyncExpiryCandidateCursor>,
        excluding: Vec<CoreSyncExpiryCandidateCursor>,
        validating_entity_ids: Option<Vec<String>>,
    ) -> Result<CoreSyncExpiryCandidateBatch> {
        self.read(|db| {
            sync_rows::expiry_candidates(
                db,
                &owner,
                &state,
                now,
                ignoring_mutation_id.as_deref(),
                after.as_ref(),
                &excluding,
                validating_entity_ids.as_deref(),
            )
        })
    }

    pub fn automatic_expiry_needs_validation(&self, id: String, owner: CoreSyncOwner) -> Result<bool> {
        self.read(|db| {
            sync_rows::require_owner(db, &owner)?;
            let attempted: Option<bool> = db
                .query_row("SELECT attempted FROM browser_sync_automatic_expiry WHERE mutation_id=?", [id], |row| {
                    row.get(0)
                })
                .optional()?;
            Ok(attempted == Some(false))
        })
    }

    /// Only never-attempted automatic requests can go without an ACK; invalidating any member cancels the
    /// batch. Returns whether the request stays to be sent.
    pub fn prepare_automatic_expiry(&self, id: String, baseline: Option<Bytes>, owner: CoreSyncOwner) -> Result<bool> {
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            let attempted: Option<bool> = db
                .query_row("SELECT attempted FROM browser_sync_automatic_expiry WHERE mutation_id=?", [&id], |row| {
                    row.get(0)
                })
                .optional()?;
            if attempted != Some(false) {
                return Ok(true);
            }
            if let Some(baseline) = &baseline
                && sync_rows::stored_baseline_bytes(db)?.as_ref() == Some(baseline)
                && sync_rows::queue_count_except(db, &id)? == 0
            {
                db.execute("UPDATE browser_sync_automatic_expiry SET attempted=1 WHERE mutation_id=?", [&id])?;
                return Ok(true);
            }
            db.execute("DELETE FROM browser_sync_outbox WHERE mutation_id=?", [&id])?;
            db.execute("DELETE FROM browser_sync_automatic_expiry WHERE mutation_id=?", [&id])?;
            Ok(false)
        })
    }

    pub fn enable_semantic_sync_mutations(&self, owner: CoreSyncOwner) -> Result<()> {
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            db.execute(
                "UPDATE browser_sync_state SET new_mutation_version = MAX(new_mutation_version, 3) WHERE id = 1",
                [],
            )?;
            Ok(())
        })
    }

    /// The protocol version pulls read at: the newest bootstrap this profile completed.
    pub fn sync_pull_protocol_version(&self, owner: CoreSyncOwner) -> Result<i64> {
        self.read(|db| {
            sync_rows::require_owner(db, &owner)?;
            sync_rows::pull_protocol_version(db)
        })
    }

    pub fn sync_archive_revision(&self, owner: CoreSyncOwner) -> Result<i64> {
        self.read(|db| sync_rows::revision(db, &owner, "archive_revision"))
    }

    pub fn sync_boost_revision(&self, owner: CoreSyncOwner) -> Result<i64> {
        self.read(|db| sync_rows::revision(db, &owner, "boost_revision"))
    }

    pub fn sync_mobile_tab_revision(&self, owner: CoreSyncOwner) -> Result<i64> {
        self.read(|db| sync_rows::revision(db, &owner, "mobile_tab_revision"))
    }

    /// After every page of an explicit pull from cursor zero at `protocol_version` (4 to 7). Local boosts
    /// and mobile tabs the server has not seen are queued in the same transaction.
    pub fn complete_sync_bootstrap(
        &self,
        events: Vec<CoreSyncEvent>,
        cursor: i64,
        owner: CoreSyncOwner,
        protocol_version: i64,
        local_boosts: Vec<CoreSyncBoostEntry>,
        local_mobile_tabs: Vec<CoreSyncMobileTabEntry>,
    ) -> Result<CoreSessionSnapshot> {
        if cursor < 0 {
            return Err(CoreStoreError::InvalidCursor);
        }
        self.write(|db| {
            sync_rows::complete_bootstrap(
                db,
                &events,
                cursor,
                &owner,
                protocol_version,
                local_boosts,
                local_mobile_tabs,
                &self.default_space_title,
                &self.memo,
            )
        })
    }

    /// The server no longer offers boosts: pulls read at version 5 until it does, then bootstrap boosts
    /// again. The boost baseline and queued rows stay.
    pub fn suspend_boost_sync(&self, owner: CoreSyncOwner) -> Result<()> {
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            db.execute("UPDATE browser_sync_state SET boost_sync_enabled = 0, boost_revision = boost_revision + 1 WHERE id = 1", [])?;
            Ok(())
        })
    }

    pub fn suspend_mobile_tab_sync(&self, owner: CoreSyncOwner) -> Result<()> {
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            db.execute(
                "UPDATE browser_sync_state SET mobile_tab_sync_enabled = 0, mobile_tab_revision = mobile_tab_revision + 1
WHERE id = 1",
                [],
            )?;
            Ok(())
        })
    }

    /// The synced boosts with queued writes on top; `None` until the account's server carries boosts.
    pub fn load_sync_boost_state(&self) -> Result<Option<CoreSyncBoostState>> {
        self.read(|db| {
            if sync_rows::stored_owner(db)?.is_none() || !sync_rows::flag(db, "boost_sync_enabled")? {
                return Ok(None);
            }
            let pending: Vec<CoreQueuedMutation> =
                sync_rows::read_queue(db, None)?.into_iter().map(|row| row.0).collect();
            Ok(Some(CoreSyncBoostState::new(&sync_rows::read_boost_baseline(db)?, &pending)))
        })
    }

    /// Queues boost writes. False, writing nothing, until boost sync started: its first upload takes every
    /// local boost.
    pub fn enqueue_sync_boosts(&self, operations: Vec<CoreSyncBoostOperation>) -> Result<bool> {
        if operations.is_empty() {
            return Ok(true);
        }
        for operation in &operations {
            crate::sync::boosts::validate_operation(operation).map_err(|_| CoreStoreError::InvalidBoost)?;
        }
        self.write(|db| {
            if sync_rows::stored_owner(db)?.is_none() || !sync_rows::flag(db, "boost_sync_enabled")? {
                return Ok(false);
            }
            sync_rows::append(db, operations.into_iter().map(Item::Boost).collect())?;
            db.execute("UPDATE browser_sync_state SET boost_revision = boost_revision + 1 WHERE id = 1", [])?;
            Ok(true)
        })
    }

    /// The synced mobile tabs with queued writes on top; `None` until the account's server carries them.
    pub fn load_sync_mobile_tab_state(&self) -> Result<Option<CoreSyncMobileTabState>> {
        self.mobile_tab_state(None)
    }

    /// This device's own mobile tabs; `None` before the first save.
    pub fn load_mobile_tabs(&self) -> Result<Option<Vec<CoreSyncMobileTabEntry>>> {
        self.read(|db| {
            let payload: Option<Vec<u8>> = db
                .query_row("SELECT payload FROM browser_mobile_tabs WHERE id = 1", [], |row| row.get(0))
                .optional()?;
            payload
                .map(|payload| {
                    let value = json::parse(&payload).map_err(CoreStoreError::stored)?;
                    json::array(&value, codec::mobile_tab_entry).map_err(CoreStoreError::stored)
                })
                .transpose()
        })
    }

    /// Saves this device's mobile tabs and, in the same transaction, queues their sync writes and archives
    /// or restores a closed tab. Writes are queued only once mobile tab sync started. Returns whether
    /// anything was queued.
    pub fn save_mobile_tabs(
        &self,
        tabs: Vec<CoreSyncMobileTabEntry>,
        operations: Vec<CoreSyncMobileTabOperation>,
        archiving: Option<CoreTabArchiveEntry>,
        restoring_archive_id: Option<String>,
    ) -> Result<bool> {
        for operation in &operations {
            crate::sync::mobile_tabs::validate_operation(operation).map_err(|_| CoreStoreError::InvalidMobileTab)?;
        }
        if let Some(entry) = &archiving {
            archive::validate(entry).map_err(|_| CoreStoreError::InvalidArchiveEntry)?;
        }
        self.write(|db| {
            if let Some(entry) = &archiving {
                archive_rows::insert_entry(db, entry)?;
            }
            if let Some(archive_id) = &restoring_archive_id {
                let restored =
                    archive_rows::load_entry(db, archive_id)?.ok_or(CoreStoreError::ArchiveEntryMissing)?;
                let Some(tab_id) = tabs.last().map(|tab| tab.id.clone()) else {
                    return Err(CoreStoreError::RestoredTabIdNotFresh);
                };
                if restored.group.is_some() {
                    return Err(CoreStoreError::InvalidArchiveTransition);
                }
                if restored.tab.id.as_deref().is_some_and(|id| same(id, &tab_id)) {
                    return Err(CoreStoreError::RestoredTabIdNotFresh);
                }
                db.execute(
                    "UPDATE browser_tab_archive_receipts SET restored_tab_id = ? WHERE id = ? AND restored_tab_id IS NULL",
                    params![tab_id, archive_id],
                )?;
                db.execute("DELETE FROM browser_tab_archive WHERE id = ?", [archive_id])?;
            }
            let payload = Json::Array(tabs.iter().map(codec::mobile_tab_entry_json).collect())
                .write(Format::DEFAULT)
                .map_err(|_| CoreStoreError::InvalidMobileTab)?;
            db.execute(
                "INSERT INTO browser_mobile_tabs (id, payload) VALUES (1, ?) ON CONFLICT(id) DO UPDATE SET payload = excluded.payload",
                [payload],
            )?;
            if operations.is_empty() || sync_rows::stored_owner(db)?.is_none() || !sync_rows::flag(db, "mobile_tab_sync_enabled")? {
                return Ok(false);
            }
            sync_rows::append(db, operations.into_iter().map(Item::MobileTab).collect())?;
            db.execute("UPDATE browser_sync_state SET mobile_tab_revision = mobile_tab_revision + 1 WHERE id = 1", [])?;
            Ok(true)
        })
    }

    /// How many queue replays this store skipped; tests read it.
    pub fn sync_replay_reuses(&self) -> u64 {
        let _connection = self.connection();
        self.memo.reuses()
    }

    /// Takes an acknowledged row off the queue with the events its receipt carried, and returns the
    /// session to show. A duplicate ACK after the row is gone changes nothing.
    pub fn acknowledge_sync_mutation(
        &self,
        id: String,
        protocol_version: i64,
        events: Vec<CoreSyncEvent>,
        owner: CoreSyncOwner,
    ) -> Result<CoreSessionSnapshot> {
        self.write(|db| sync_rows::acknowledge(db, &id, protocol_version, &events, &owner, &self.memo))
    }

    /// Applies pulled events, moves the cursor, and returns the session to show.
    pub fn apply_remote_sync_events(
        &self,
        events: Vec<CoreSyncEvent>,
        cursor: i64,
        owner: CoreSyncOwner,
        enable_semantic_mutations: bool,
    ) -> Result<CoreSessionSnapshot> {
        if cursor < 0 {
            return Err(CoreStoreError::InvalidCursor);
        }
        let (snapshot, renames) = self.write_with_settled(|db| {
            sync_rows::require_owner(db, &owner)?;
            let before = events.is_empty().then(|| sync_rows::change_mark(db)).transpose()?;
            sync_rows::import_expiry_recovery(db, &events, &owner)?;
            let mut baseline = sync_rows::read_baseline(db)?;
            let joins = sync_rows::begin_join(db, &baseline)?;
            let space_events: Vec<CoreSyncEvent> =
                events.iter().filter(|event| event.belongs_to_spaces()).cloned().collect();
            baseline.apply(&space_events).map_err(|_| CoreStoreError::InvalidEvent)?;
            let renames =
                if joins { sync_rows::join_account(db, &mut baseline, &self.default_space_title)? } else { Vec::new() };
            sync_rows::drop_applied_rows(db)?;
            sync_rows::adopt_folder_state(db, &baseline, session_rows::read(db)?.as_ref())?;
            sync_rows::apply_boost_events(db, &events)?;
            sync_rows::apply_mobile_tab_events(db, &events)?;
            let snapshot = sync_rows::write_projection(db, &baseline, &self.memo)?;
            db.execute("UPDATE browser_sync_state SET cursor = ?1 WHERE id = 1 AND cursor < ?1", [cursor])?;
            if enable_semantic_mutations {
                db.execute(
                    "UPDATE browser_sync_state SET new_mutation_version = 3 WHERE id = 1 AND new_mutation_version < 3",
                    [],
                )?;
            }
            let settled = if let Some(before) = before
                && (!snapshot.tabs.is_empty() || snapshot.spaces.is_some())
                && sync_rows::change_mark(db)? == before
            {
                Some(before)
            } else {
                None
            };
            Ok(((snapshot, renames), settled))
        })?;
        if !renames.is_empty() {
            self.join_renames.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).extend(renames);
        }
        Ok(snapshot)
    }

    /// Whether the pull about to be stored said its server carries folder state (`docs/sync-folders.md`). The
    /// pull's own transaction then starts writing it, or this stops it.
    pub fn set_sync_folder_state_offered(&self, owner: CoreSyncOwner, offered: bool) -> Result<()> {
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            sync_rows::set_folder_state_offered(db, offered)
        })
    }

    /// Rewrites the queued row `mutation_id` for a server that does not carry folder state: it goes on without
    /// the state, or goes away if it held nothing else, and the state is owed to the account.
    pub fn withhold_sync_folder_state(&self, owner: CoreSyncOwner, mutation_id: String) -> Result<()> {
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            sync_rows::withhold_folder_state(db, &mutation_id)
        })
    }

    /// The server refused the queued row `mutation_id`: its identity already has a receipt for other content.
    /// True when the row was rewritten without folder state, which means the server applied it as it was; the
    /// row then waits, unsent, for the next pull to drop it. False for any other row.
    pub fn note_sync_row_conflict(&self, owner: CoreSyncOwner, mutation_id: String) -> Result<bool> {
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            sync_rows::note_row_conflict(db, &mutation_id)
        })
    }

    /// Whether the server already applied the queued row `mutation_id` and the next pull is to drop it.
    pub fn sync_row_awaits_pull(&self, owner: CoreSyncOwner, mutation_id: String) -> Result<bool> {
        self.read(|db| {
            sync_rows::require_owner(db, &owner)?;
            sync_rows::row_awaits_pull(db, &mutation_id)
        })
    }

    /// The Spaces that took a new identity when this device joined its account, once: the app moves what it
    /// keeps by Space before it shows the joined session.
    pub fn take_sync_space_renames(&self) -> Vec<CoreSyncSpaceRename> {
        std::mem::take(&mut *self.join_renames.lock().unwrap_or_else(|poisoned| poisoned.into_inner()))
    }

    /// Before the first account state is stored over a session of this device's own: keeps a restore point
    /// (`CoreSessionSnapshots`) of the profile as it is, so whatever the join does to the session can be
    /// undone from Restore Data. Returns whether it kept one. `now` is in seconds since 1970.
    pub fn keep_sync_join_restore_point(&self, owner: CoreSyncOwner, now: f64) -> Result<bool> {
        let due = self.read(|db| {
            sync_rows::require_owner(db, &owner)?;
            Ok(sync_rows::join_pending(db)? && session_rows::read(db)?.is_some())
        })?;
        if !due || self.join_restore_point_kept.load(Ordering::Relaxed) {
            return Ok(false);
        }
        let now = if now.is_finite() {
            now
        } else {
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |now| now.as_secs_f64())
        };
        // No write runs while the copy is made.
        let _connection = self.connection();
        snapshots::CoreSessionSnapshots::new(self.path.clone())
            .take_snapshot(now)
            .map_err(|error| CoreStoreError::Database { code: 1, reason: format!("restore point: {error}") })?;
        self.join_restore_point_kept.store(true, Ordering::Relaxed);
        Ok(true)
    }

    pub fn save_sync_snapshot(
        &self,
        snapshot: CoreSessionSnapshot,
        cursor: Option<i64>,
        owner: CoreSyncOwner,
    ) -> Result<()> {
        if cursor.is_some_and(|cursor| cursor < 0) {
            return Err(CoreStoreError::InvalidCursor);
        }
        self.write(|db| {
            sync_rows::require_owner(db, &owner)?;
            session_rows::write(db, &snapshot)?;
            if let Some(cursor) = cursor {
                db.execute("UPDATE browser_sync_state SET cursor = MAX(cursor, ?) WHERE id = 1", [cursor])?;
            }
            Ok(())
        })
    }
}

/// An item of a queued row, for chunking writes into rows.
pub(crate) enum Item {
    Change(CoreSyncChange),
    Semantic(CoreSemanticOperation),
    Folder(CoreFolderOperation),
    Boost(CoreSyncBoostOperation),
    MobileTab(CoreSyncMobileTabOperation),
}

use json::Json;

impl From<InvalidMutation> for CoreStoreError {
    fn from(error: InvalidMutation) -> Self {
        match error {
            InvalidMutation::Identity => Self::InvalidMutationIdentity,
            InvalidMutation::Content => Self::InvalidExpiry,
        }
    }
}

/// Whether a session would show differently after storing `projection` over `previous`.
#[uniffi::export(name = "core_session_unchanged_by_projection")]
pub fn session_unchanged_by_projection(previous: CoreSessionSnapshot, projection: CoreSessionSnapshot) -> bool {
    session_rows::is_unchanged_by_projection(&previous, &projection)
}

/// The migration identifiers, in order; tests read them.
#[uniffi::export(name = "core_session_store_migrations")]
pub fn session_store_migrations() -> Vec<String> {
    migrations::identifiers().map(str::to_owned).collect()
}
