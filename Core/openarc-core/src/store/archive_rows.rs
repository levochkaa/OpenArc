//! The tab archive's rows: entries with their search fields, and the receipts that outlive them.

use rusqlite::{Connection, OptionalExtension, Row, params};

use crate::sync::archive;
use crate::sync::codec;
use crate::sync::json::{self, Format};
use crate::sync::model::*;
use crate::sync::text::{fold_search, same};

use super::records::{CoreTabArchiveCursor, CoreTabArchivePage};
use super::{CoreStoreError, Result};

/// The entry a row holds, checked against the row's own identity and date.
pub fn decode_entry(id: &str, payload: &[u8], archived_at: f64) -> Result<CoreTabArchiveEntry> {
    let value = json::parse(payload).map_err(CoreStoreError::stored)?;
    let entry = codec::archive_entry_value(&value).map_err(CoreStoreError::stored)?;
    archive::validate(&entry).map_err(|_| CoreStoreError::InvalidArchiveEntry)?;
    if !same(&entry.id, id) || entry.archived_at != archived_at {
        return Err(CoreStoreError::InvalidArchiveEntry);
    }
    Ok(entry)
}

fn entry_from_row(row: &Row) -> rusqlite::Result<(String, Vec<u8>, f64)> {
    Ok((row.get("id")?, row.get("payload")?, row.get("archived_at")?))
}

pub fn fingerprint(entry: &CoreTabArchiveEntry) -> Result<Vec<u8>> {
    archive::fingerprint(entry).map(|digest| digest.to_vec()).map_err(|_| CoreStoreError::InvalidArchiveEntry)
}

pub fn insert_content(db: &Connection, entry: &CoreTabArchiveEntry, sequence: Option<i64>) -> Result<()> {
    let payload =
        codec::archive_entry(entry).write(Format::DEFAULT).map_err(|_| CoreStoreError::InvalidArchiveEntry)?;
    db.execute(
        "INSERT INTO browser_tab_archive
    (insertion_sequence, id, payload, archived_at, search_url, search_user_title, search_title)
VALUES (?, ?, ?, ?, ?, ?, ?)",
        params![
            sequence,
            entry.id,
            payload,
            entry.archived_at,
            fold_search(&search_urls(entry)),
            fold_search(&search_user_titles(entry)),
            fold_search(&search_titles(entry)),
        ],
    )?;
    Ok(())
}

/// A deleted Space or folder is found by any of its tabs, one per line, and by its own name.
fn search_urls(entry: &CoreTabArchiveEntry) -> String {
    match &entry.group {
        Some(group) => group
            .tabs
            .iter()
            .flat_map(|tab| std::iter::once(tab.url_string.as_str()).chain(tab.pinned_url_string.as_deref()))
            .collect::<Vec<_>>()
            .join("\n"),
        None => entry.tab.url_string.clone(),
    }
}

fn search_user_titles(entry: &CoreTabArchiveEntry) -> String {
    match &entry.group {
        Some(group) => {
            group.tabs.iter().filter_map(|tab| tab.user_title_override.as_deref()).collect::<Vec<_>>().join("\n")
        }
        None => entry.tab.user_title_override.clone().unwrap_or_default(),
    }
}

fn search_titles(entry: &CoreTabArchiveEntry) -> String {
    let title = entry.title.clone().unwrap_or_default();
    match &entry.group {
        Some(group) => std::iter::once(title.as_str())
            .chain(group.folders.iter().map(|folder| folder.title.as_str()))
            .chain(group.tabs.iter().filter_map(|tab| tab.page_title.as_deref()))
            .collect::<Vec<_>>()
            .join("\n"),
        None => title,
    }
}

/// Records the receipt and stores the entry.
pub fn insert_entry(db: &Connection, entry: &CoreTabArchiveEntry) -> Result<()> {
    db.execute(
        "INSERT INTO browser_tab_archive_receipts (id, entry_digest) VALUES (?, ?)",
        params![entry.id, fingerprint(entry)?],
    )?;
    insert_content(db, entry, None)
}

pub fn load_entry(db: &Connection, id: &str) -> Result<Option<CoreTabArchiveEntry>> {
    let row = db
        .query_row("SELECT id, payload, archived_at FROM browser_tab_archive WHERE id = ?", [id], entry_from_row)
        .optional()?;
    row.map(|(id, payload, archived_at)| decode_entry(&id, &payload, archived_at)).transpose()
}

/// Extended grapheme clusters, as Swift's `String.count` counts them, closely enough for a length limit:
/// marks, joiners and variation selectors join the character before, and regional indicators pair up.
fn character_count(text: &str) -> usize {
    use icu_properties::CodePointMapData;
    use icu_properties::props::GeneralCategory;
    let categories = CodePointMapData::<GeneralCategory>::new();
    let mut count = 0;
    let mut joins_next = false;
    let mut open_flag = false;
    for character in text.chars() {
        let code = u32::from(character);
        let extends = matches!(
            categories.get(character),
            GeneralCategory::NonspacingMark | GeneralCategory::EnclosingMark | GeneralCategory::SpacingMark
        ) || (0xFE00..=0xFE0F).contains(&code)
            || (0xE0100..=0xE01EF).contains(&code)
            || (0x1F3FB..=0x1F3FF).contains(&code)
            || code == 0x200D;
        let regional = (0x1F1E6..=0x1F1FF).contains(&code);
        if !(extends || joins_next || (regional && open_flag)) || count == 0 {
            count += 1;
        }
        open_flag = regional && !open_flag;
        joins_next = code == 0x200D;
    }
    count
}

pub fn read_page(
    db: &Connection,
    query: &str,
    cursor: Option<&CoreTabArchiveCursor>,
    limit: i64,
) -> Result<CoreTabArchivePage> {
    if !(1..=100).contains(&limit) {
        return Err(CoreStoreError::InvalidArchiveLimit);
    }
    if query.len() > 4096 || character_count(query) > 256 {
        return Err(CoreStoreError::InvalidArchiveQuery);
    }
    if let Some(cursor) = cursor
        && (!cursor.archived_at.is_finite() || cursor.id.is_empty())
    {
        return Err(CoreStoreError::InvalidArchiveCursor);
    }
    let mut predicates = Vec::new();
    let mut arguments: Vec<rusqlite::types::Value> = Vec::new();
    if !query.is_empty() {
        let folded = fold_search(query);
        predicates.push("(instr(search_url, ?) > 0 OR instr(search_user_title, ?) > 0 OR instr(search_title, ?) > 0)");
        for _ in 0..3 {
            arguments.push(folded.clone().into());
        }
    }
    if let Some(cursor) = cursor {
        predicates.push("(archived_at < ? OR (archived_at = ? AND id < ?))");
        arguments.push(cursor.archived_at.into());
        arguments.push(cursor.archived_at.into());
        arguments.push(cursor.id.clone().into());
    }
    let filter = if predicates.is_empty() { String::new() } else { format!(" WHERE {}", predicates.join(" AND ")) };
    arguments.push((limit + 1).into());
    let mut statement = db.prepare(&format!(
        "SELECT id, payload, archived_at FROM browser_tab_archive{filter} ORDER BY archived_at DESC, id DESC LIMIT ?"
    ))?;
    let rows: Vec<(String, Vec<u8>, f64)> =
        statement.query_map(rusqlite::params_from_iter(arguments), entry_from_row)?.collect::<rusqlite::Result<_>>()?;
    let entries = rows
        .iter()
        .take(limit as usize)
        .map(|(id, payload, archived_at)| decode_entry(id, payload, *archived_at))
        .collect::<Result<Vec<_>>>()?;
    let next_cursor = (rows.len() as i64 > limit)
        .then(|| {
            entries.last().map(|entry| CoreTabArchiveCursor { archived_at: entry.archived_at, id: entry.id.clone() })
        })
        .flatten();
    Ok(CoreTabArchivePage { entries, next_cursor })
}

/// A legacy archive row: rowid, id, payload, date, and the tab that restored it.
type LegacyRow = (i64, String, Vec<u8>, f64, Option<String>);

/// The `separateArchiveContentFromReceipts` migration: each legacy entry gets a receipt, and the entries
/// not yet restored keep their content and insertion order.
pub fn migrate_archive_content(db: &rusqlite::Transaction) -> Result<()> {
    db.execute_batch(
        "ALTER TABLE browser_tab_archive RENAME TO browser_tab_archive_legacy;
DROP INDEX browser_tab_archive_active_order;
CREATE TABLE browser_tab_archive_receipts (
    id TEXT PRIMARY KEY NOT NULL,
    entry_digest BLOB NOT NULL CHECK (length(entry_digest) = 32),
    restored_tab_id TEXT CHECK (restored_tab_id IS NULL OR length(restored_tab_id) > 0)
);
CREATE TABLE browser_tab_archive (
    insertion_sequence INTEGER PRIMARY KEY AUTOINCREMENT,
    id TEXT NOT NULL UNIQUE REFERENCES browser_tab_archive_receipts(id),
    payload BLOB NOT NULL,
    archived_at DOUBLE NOT NULL,
    search_url TEXT NOT NULL,
    search_user_title TEXT NOT NULL,
    search_title TEXT NOT NULL
);
CREATE INDEX browser_tab_archive_active_order ON browser_tab_archive (archived_at DESC, id DESC);",
    )?;
    let high_water: i64 = db
        .query_row("SELECT MAX(rowid) FROM browser_tab_archive_legacy", [], |row| row.get::<_, Option<i64>>(0))?
        .unwrap_or(0);
    let rows: Vec<LegacyRow> = {
        let mut statement = db.prepare(
            "SELECT rowid, id, payload, archived_at, restored_tab_id FROM browser_tab_archive_legacy ORDER BY rowid",
        )?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?, row.get(2)?, row.get(3)?, row.get(4)?)))?
            .collect::<rusqlite::Result<_>>()?
    };
    for (rowid, id, payload, archived_at, restored_id) in rows {
        let entry = decode_entry(&id, &payload, archived_at)?;
        db.execute(
            "INSERT INTO browser_tab_archive_receipts (id, entry_digest, restored_tab_id) VALUES (?, ?, ?)",
            params![entry.id, fingerprint(&entry)?, restored_id],
        )?;
        if restored_id.is_none() {
            insert_content(db, &entry, Some(rowid))?;
        }
    }
    // Keep the high-water mark even when the last legacy rows were consumed.
    db.execute("DELETE FROM sqlite_sequence WHERE name = 'browser_tab_archive'", [])?;
    db.execute("INSERT INTO sqlite_sequence (name, seq) VALUES ('browser_tab_archive', ?)", [high_water])?;
    db.execute("DROP TABLE browser_tab_archive_legacy", [])?;
    Ok(())
}
