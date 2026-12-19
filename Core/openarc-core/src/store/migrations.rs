//! The schema's history, as GRDB's `DatabaseMigrator` applied it: the same migration identifiers in
//! `grdb_migrations`, the same SQL, and the same rules: each migration commits alone with foreign keys off
//! and checks them before it commits. A database any version of the app created opens and upgrades here.

use rusqlite::{Connection, OptionalExtension, Transaction, TransactionBehavior, params};

use super::archive_rows;
use super::{CoreStoreError, Result};

pub const SPLIT_GROUPS_TABLE: &str = "browser_tab_split_groups";
pub const SYNC_REQUIRES_SIGN_IN: &str = "browser.sync.requiresSignIn";
/// "1" from the binding of an account until the first account state is stored: the session is still this
/// device's own, and nothing of it was sent.
pub const SYNC_JOIN_PENDING: &str = "browser.sync.joinPending";
/// Whether folders sync open or closed: absent while the server never carried it, "offered" once a pull
/// said it does, "on" once the profile gave the account its own folders' state and writes it, "away" when
/// that server stopped carrying it and "back" when it carries it again.
pub const SYNC_FOLDER_STATE: &str = "browser.sync.folderState";
/// The folders (a JSON array of identities) opened or closed here while the server could not take it.
pub const SYNC_FOLDER_STATE_OWED: &str = "browser.sync.folderStateOwed";
/// The queued rows (a JSON array of mutation identities) rewritten without folder state.
pub const SYNC_FOLDER_STATE_WITHHELD: &str = "browser.sync.folderStateWithheld";
/// The queued rows (a JSON array of mutation identities) the server applied before they were rewritten; the
/// next pull, which brings what they did, drops them.
pub const SYNC_ROWS_APPLIED: &str = "browser.sync.rowsApplied";

type Migration = fn(&Transaction) -> Result<()>;

const MIGRATIONS: &[(&str, Migration)] = &[
    ("createSessionTables", create_session_tables),
    ("addPinnedTabFolders", add_pinned_tab_folders),
    ("addPinnedTabFolderParents", |db| {
        sql(db, "ALTER TABLE browser_pinned_tab_folders ADD COLUMN parent_folder_id TEXT")
    }),
    ("addPinnedURLString", |db| sql(db, "ALTER TABLE browser_tabs ADD COLUMN pinned_url_string TEXT")),
    ("bindProfileSyncOwner", bind_profile_sync_owner),
    ("addDurableSyncOutbox", add_durable_sync_outbox),
    ("addVersionedSyncOutbox", add_versioned_sync_outbox),
    ("addFolderSyncOutbox", add_folder_sync_outbox),
    ("distinguishSyncPauseFromLogout", distinguish_sync_pause_from_logout),
    ("addLocalTabArchive", add_local_tab_archive),
    ("separateArchiveContentFromReceipts", archive_rows::migrate_archive_content),
    ("addSyncExpiryRecovery", add_sync_expiry_recovery),
    ("addExpirySyncOutbox", add_expiry_sync_outbox),
    ("addAutomaticExpiryAttempts", add_automatic_expiry_attempts),
    ("addTabSplitGroups", add_tab_split_groups),
    ("addTabPageTitles", |db| sql(db, "ALTER TABLE browser_tabs ADD COLUMN page_title TEXT")),
    ("addTabIcons", |db| sql(db, "ALTER TABLE browser_tabs ADD COLUMN system_image_name TEXT")),
    ("addSpaceColors", |db| sql(db, "ALTER TABLE browser_spaces ADD COLUMN color_name TEXT")),
    ("addSpaceProfiles", |db| sql(db, "ALTER TABLE browser_spaces ADD COLUMN profile_directory TEXT")),
    ("addBoostSyncOutbox", add_boost_sync_outbox),
    ("addNotes", add_notes),
    ("addMobileTabSync", add_mobile_tab_sync),
];

/// The identifiers in order.
pub fn identifiers() -> impl Iterator<Item = &'static str> {
    MIGRATIONS.iter().map(|(identifier, _)| *identifier)
}

/// Applies the migrations the database lacks, up to and including `last` (all when `None`).
pub fn migrate(connection: &mut Connection, last: Option<&str>) -> Result<()> {
    connection.execute_batch("CREATE TABLE IF NOT EXISTS grdb_migrations (identifier TEXT NOT NULL PRIMARY KEY)")?;
    let applied: Vec<String> = {
        let mut statement = connection.prepare("SELECT identifier FROM grdb_migrations")?;
        statement.query_map([], |row| row.get(0))?.collect::<rusqlite::Result<_>>()?
    };
    for (identifier, migration) in MIGRATIONS {
        if !applied.iter().any(|done| done == identifier) {
            run(connection, identifier, *migration)?;
        }
        if last == Some(*identifier) {
            break;
        }
    }
    Ok(())
}

fn run(connection: &mut Connection, identifier: &str, migration: Migration) -> Result<()> {
    connection.execute_batch("PRAGMA foreign_keys = OFF")?;
    let result = (|| {
        let transaction = connection.transaction_with_behavior(TransactionBehavior::Immediate)?;
        migration(&transaction)?;
        transaction.execute("INSERT INTO grdb_migrations (identifier) VALUES (?)", [identifier])?;
        let violation: Option<String> =
            transaction.query_row("PRAGMA foreign_key_check", [], |row| row.get(0)).optional()?;
        if violation.is_some() {
            return Err(CoreStoreError::Database {
                code: 787,
                reason: format!("FOREIGN KEY constraint violation in migration {identifier}"),
            });
        }
        transaction.commit()?;
        Ok(())
    })();
    connection.execute_batch("PRAGMA foreign_keys = ON")?;
    result
}

fn sql(db: &Transaction, text: &str) -> Result<()> {
    db.execute_batch(text)?;
    Ok(())
}

fn sequence(db: &Transaction) -> Result<Option<i64>> {
    Ok(db
        .query_row("SELECT seq FROM sqlite_sequence WHERE name = 'browser_sync_outbox'", [], |row| row.get(0))
        .optional()?)
}

/// Keeps the outbox's high-water mark across a table copy, so consumed positions never come back.
fn restore_sequence(db: &Transaction, sequence: Option<i64>) -> Result<()> {
    if let Some(sequence) = sequence {
        db.execute("DELETE FROM sqlite_sequence WHERE name = 'browser_sync_outbox'", [])?;
        db.execute("INSERT INTO sqlite_sequence (name, seq) VALUES ('browser_sync_outbox', ?)", [sequence])?;
    }
    Ok(())
}

fn create_session_tables(db: &Transaction) -> Result<()> {
    sql(
        db,
        r#"CREATE TABLE IF NOT EXISTS "browser_spaces" ("id" TEXT PRIMARY KEY, "title" TEXT NOT NULL, "system_image_name" TEXT NOT NULL, "is_pinned_section_collapsed" BOOLEAN NOT NULL DEFAULT 0, "selected_tab_index" INTEGER, "position" INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS "browser_tabs" ("id" TEXT PRIMARY KEY, "url_string" TEXT NOT NULL, "user_title_override" TEXT, "placement" TEXT NOT NULL, "space_id" TEXT, "last_activity_timestamp" DOUBLE, "position" INTEGER NOT NULL);
CREATE TABLE IF NOT EXISTS "browser_preferences" ("key" TEXT PRIMARY KEY, "value" TEXT NOT NULL)"#,
    )
}

fn add_pinned_tab_folders(db: &Transaction) -> Result<()> {
    sql(
        db,
        r#"CREATE TABLE IF NOT EXISTS "browser_pinned_tab_folders" ("id" TEXT PRIMARY KEY, "space_id" TEXT NOT NULL, "title" TEXT NOT NULL, "system_image_name" TEXT, "is_expanded" BOOLEAN NOT NULL DEFAULT 1, "position" INTEGER NOT NULL);
ALTER TABLE browser_tabs ADD COLUMN pinned_folder_id TEXT"#,
    )
}

fn bind_profile_sync_owner(db: &Transaction) -> Result<()> {
    sql(
        db,
        "CREATE TABLE browser_sync_state (
    id INTEGER PRIMARY KEY CHECK (id = 1),
    base_url TEXT NOT NULL,
    user_id TEXT NOT NULL,
    cursor INTEGER NOT NULL DEFAULT 0 CHECK (cursor >= 0),
    paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0, 1))
)",
    )
}

fn add_durable_sync_outbox(db: &Transaction) -> Result<()> {
    sql(
        db,
        "CREATE TABLE browser_sync_baseline (
    id INTEGER PRIMARY KEY CHECK (id = 1), payload BLOB NOT NULL
)",
    )?;
    sql(
        db,
        "CREATE TABLE browser_sync_outbox (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    mutation_id TEXT NOT NULL UNIQUE,
    payload BLOB NOT NULL
)",
    )
}

fn add_versioned_sync_outbox(db: &Transaction) -> Result<()> {
    // ALTER leaves existing UUIDs, FIFO positions and immutable BLOBs untouched.
    sql(
        db,
        "ALTER TABLE browser_sync_outbox ADD COLUMN protocol_version INTEGER NOT NULL DEFAULT 2 CHECK (protocol_version IN (2, 3))",
    )?;
    sql(
        db,
        "ALTER TABLE browser_sync_state ADD COLUMN new_mutation_version INTEGER NOT NULL DEFAULT 2 CHECK (new_mutation_version IN (2, 3))",
    )
}

fn add_folder_sync_outbox(db: &Transaction) -> Result<()> {
    sql(db, "ALTER TABLE browser_tabs ADD COLUMN pinned_sibling_rank DOUBLE")?;
    sql(db, "ALTER TABLE browser_pinned_tab_folders ADD COLUMN pinned_sibling_rank DOUBLE")?;
    // SQLite cannot widen a CHECK constraint in place. Copy immutable payload BLOBs and FIFO positions
    // directly, including deleted-row sequence history, without decoding any existing mutation.
    let sequence = sequence(db)?;
    sql(
        db,
        "CREATE TABLE browser_sync_outbox_v4 (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    mutation_id TEXT NOT NULL UNIQUE,
    payload BLOB NOT NULL,
    protocol_version INTEGER NOT NULL DEFAULT 2 CHECK (protocol_version IN (2, 3, 4))
);
INSERT INTO browser_sync_outbox_v4 (position, mutation_id, payload, protocol_version)
    SELECT position, mutation_id, payload, protocol_version FROM browser_sync_outbox ORDER BY position;
DROP TABLE browser_sync_outbox;
ALTER TABLE browser_sync_outbox_v4 RENAME TO browser_sync_outbox;
CREATE TABLE browser_sync_state_v4 (
    id INTEGER PRIMARY KEY CHECK (id = 1), base_url TEXT NOT NULL, user_id TEXT NOT NULL,
    cursor INTEGER NOT NULL DEFAULT 0 CHECK (cursor >= 0),
    paused INTEGER NOT NULL DEFAULT 0 CHECK (paused IN (0, 1)),
    new_mutation_version INTEGER NOT NULL DEFAULT 2 CHECK (new_mutation_version IN (2, 3, 4))
);
INSERT INTO browser_sync_state_v4 SELECT id, base_url, user_id, cursor, paused, new_mutation_version FROM browser_sync_state;
DROP TABLE browser_sync_state;
ALTER TABLE browser_sync_state_v4 RENAME TO browser_sync_state;",
    )?;
    restore_sequence(db, sequence)
}

fn distinguish_sync_pause_from_logout(db: &Transaction) -> Result<()> {
    // Old paused records cannot distinguish Pause from failed logout. Keep their stricter
    // reauthentication policy through the upgrade.
    db.execute(
        "INSERT INTO browser_preferences (key, value)
VALUES (?, CASE WHEN EXISTS (SELECT 1 FROM browser_sync_state WHERE paused = 1) THEN '1' ELSE '0' END)",
        params![SYNC_REQUIRES_SIGN_IN],
    )?;
    Ok(())
}

fn add_local_tab_archive(db: &Transaction) -> Result<()> {
    // Consumed entries retain the chosen fresh tab ID as an idempotency receipt. They are excluded from
    // archive reads, never synced.
    sql(
        db,
        "CREATE TABLE browser_tab_archive (
    id TEXT PRIMARY KEY NOT NULL,
    payload BLOB NOT NULL,
    archived_at DOUBLE NOT NULL,
    restored_tab_id TEXT
);
CREATE INDEX browser_tab_archive_active_order
    ON browser_tab_archive (archived_at DESC, id DESC) WHERE restored_tab_id IS NULL;",
    )
}

fn add_sync_expiry_recovery(db: &Transaction) -> Result<()> {
    sql(
        db,
        "ALTER TABLE browser_sync_state ADD COLUMN expiry_recovery_enabled INTEGER NOT NULL DEFAULT 0 CHECK (expiry_recovery_enabled IN (0, 1));
ALTER TABLE browser_sync_state ADD COLUMN archive_revision INTEGER NOT NULL DEFAULT 0;
CREATE TABLE browser_sync_expiry_imports (
    event_id TEXT PRIMARY KEY NOT NULL, payload_digest BLOB NOT NULL
);",
    )
}

fn add_expiry_sync_outbox(db: &Transaction) -> Result<()> {
    // Preserve original request bytes and consumed-row high-water marks. The ordinary-write version CHECK
    // remains 2/3/4 on sync_state.
    let sequence = sequence(db)?;
    sql(
        db,
        "CREATE TABLE browser_sync_outbox_v5 (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    mutation_id TEXT NOT NULL UNIQUE,
    payload BLOB NOT NULL,
    protocol_version INTEGER NOT NULL DEFAULT 2 CHECK (protocol_version IN (2, 3, 4, 5))
);
INSERT INTO browser_sync_outbox_v5 (position, mutation_id, payload, protocol_version)
    SELECT position, mutation_id, payload, protocol_version FROM browser_sync_outbox ORDER BY position;
DROP TABLE browser_sync_outbox;
ALTER TABLE browser_sync_outbox_v5 RENAME TO browser_sync_outbox;",
    )?;
    restore_sequence(db, sequence)
}

fn add_automatic_expiry_attempts(db: &Transaction) -> Result<()> {
    // Absence means a legacy or explicit request: never assume it was unsent.
    sql(
        db,
        "CREATE TABLE browser_sync_automatic_expiry (
    mutation_id TEXT PRIMARY KEY NOT NULL,
    attempted INTEGER NOT NULL CHECK(attempted IN (0,1))
);",
    )
}

fn add_tab_split_groups(db: &Transaction) -> Result<()> {
    // Local Split View groups. The payload is a validated JSON group whose members are tab IDs; sync never
    // reads or writes this table.
    sql(
        db,
        &format!(
            "CREATE TABLE {SPLIT_GROUPS_TABLE} (
    id TEXT PRIMARY KEY NOT NULL,
    position INTEGER NOT NULL,
    payload BLOB NOT NULL
);"
        ),
    )
}

fn add_boost_sync_outbox(db: &Transaction) -> Result<()> {
    // Version 6 rows carry boost writes. Copy rows byte for byte, as the version 5 migration did, keeping
    // consumed-row high-water marks.
    let sequence = sequence(db)?;
    sql(
        db,
        "CREATE TABLE browser_sync_outbox_v6 (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    mutation_id TEXT NOT NULL UNIQUE,
    payload BLOB NOT NULL,
    protocol_version INTEGER NOT NULL DEFAULT 2 CHECK (protocol_version IN (2, 3, 4, 5, 6))
);
INSERT INTO browser_sync_outbox_v6 (position, mutation_id, payload, protocol_version)
    SELECT position, mutation_id, payload, protocol_version FROM browser_sync_outbox ORDER BY position;
DROP TABLE browser_sync_outbox;
ALTER TABLE browser_sync_outbox_v6 RENAME TO browser_sync_outbox;
ALTER TABLE browser_sync_state ADD COLUMN boost_sync_enabled INTEGER NOT NULL DEFAULT 0 CHECK (boost_sync_enabled IN (0, 1));
ALTER TABLE browser_sync_state ADD COLUMN boost_revision INTEGER NOT NULL DEFAULT 0;
CREATE TABLE browser_sync_boost_baseline (
    id INTEGER PRIMARY KEY CHECK (id = 1), payload BLOB NOT NULL
);",
    )?;
    restore_sequence(db, sequence)
}

fn add_notes(db: &Transaction) -> Result<()> {
    // Notes and their images, local only; tabs show them at openarc://notes/<id>.
    sql(
        db,
        "CREATE TABLE browser_notes (
    id TEXT PRIMARY KEY NOT NULL,
    title TEXT NOT NULL,
    markdown TEXT NOT NULL,
    created_at DOUBLE NOT NULL,
    updated_at DOUBLE NOT NULL
);
CREATE TABLE browser_note_images (
    id TEXT PRIMARY KEY NOT NULL,
    note_id TEXT NOT NULL,
    data BLOB NOT NULL
);
CREATE INDEX browser_note_images_note_id ON browser_note_images (note_id);",
    )
}

fn add_mobile_tab_sync(db: &Transaction) -> Result<()> {
    // Version 7 rows carry mobile tab writes. Copy rows byte for byte, as the version 6 migration did,
    // keeping consumed-row high-water marks.
    let sequence = sequence(db)?;
    sql(
        db,
        "CREATE TABLE browser_sync_outbox_v7 (
    position INTEGER PRIMARY KEY AUTOINCREMENT,
    mutation_id TEXT NOT NULL UNIQUE,
    payload BLOB NOT NULL,
    protocol_version INTEGER NOT NULL DEFAULT 2 CHECK (protocol_version IN (2, 3, 4, 5, 6, 7))
);
INSERT INTO browser_sync_outbox_v7 (position, mutation_id, payload, protocol_version)
    SELECT position, mutation_id, payload, protocol_version FROM browser_sync_outbox ORDER BY position;
DROP TABLE browser_sync_outbox;
ALTER TABLE browser_sync_outbox_v7 RENAME TO browser_sync_outbox;
ALTER TABLE browser_sync_state ADD COLUMN mobile_tab_sync_enabled INTEGER NOT NULL DEFAULT 0 CHECK (mobile_tab_sync_enabled IN (0, 1));
ALTER TABLE browser_sync_state ADD COLUMN mobile_tab_revision INTEGER NOT NULL DEFAULT 0;
CREATE TABLE browser_sync_mobile_tab_baseline (
    id INTEGER PRIMARY KEY CHECK (id = 1), payload BLOB NOT NULL
);
CREATE TABLE browser_mobile_tabs (
    id INTEGER PRIMARY KEY CHECK (id = 1), payload BLOB NOT NULL
);",
    )?;
    restore_sequence(db, sequence)
}
