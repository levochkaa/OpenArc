//! Dated copies of a profile's database, restored from Help > Restore Data. One is taken at launch, at most
//! once a day. A restore happens at the next launch, before the database opens, and first keeps a copy of
//! what it replaces, so it can be undone the same way.

use std::fs;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use rusqlite::Connection;

use crate::import::foundation as f;

const KEPT: usize = 10;
const MINIMUM_INTERVAL: f64 = 24.0 * 60.0 * 60.0;
const PENDING: &str = "restore-pending";

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreSnapshotError {
    #[error("{reason}")]
    Failed { reason: String },
}

impl CoreSnapshotError {
    fn from(error: impl std::fmt::Display) -> Self {
        Self::Failed { reason: error.to_string() }
    }
}

type Result<T> = std::result::Result<T, CoreSnapshotError>;

/// A snapshot's file name for a time: `yyyy-MM-dd-HH-mm-ss` in UTC.
pub fn name(seconds_since_1970: f64) -> String {
    let iso = crate::sync::dates::format(seconds_since_1970);
    format!("{}.sqlite", iso.trim_end_matches('Z').replace(['T', ':'], "-"))
}

/// The time a snapshot's name gives, as `DateFormatter` reads `yyyy-MM-dd-HH-mm-ss` in UTC.
pub fn date(file_name: &str) -> Option<f64> {
    let stem = file_name.strip_suffix(".sqlite").unwrap_or(file_name);
    let fields: Vec<&str> = stem.split('-').collect();
    if fields.len() != 6
        || fields.iter().any(|field| field.is_empty() || !field.bytes().all(|byte| byte.is_ascii_digit()))
    {
        return None;
    }
    let numbers: Vec<i64> = fields.iter().map(|field| field.parse().ok()).collect::<Option<_>>()?;
    let (year, month, day, hour, minute, second) =
        (numbers[0], numbers[1], numbers[2], numbers[3], numbers[4], numbers[5]);
    let leap = (year % 4 == 0 && year % 100 != 0) || year % 400 == 0;
    let days_in_month = match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if leap => 29,
        2 => 28,
        _ => return None,
    };
    if !(1..=days_in_month).contains(&day) || hour > 23 || minute > 59 || second > 59 {
        return None;
    }
    crate::sync::dates::parse(&format!("{year:04}-{month:02}-{day:02}T{hour:02}:{minute:02}:{second:02}Z"))
}

/// A profile database's restore points, in `Restore Points` beside it.
#[derive(uniffi::Object)]
pub struct CoreSessionSnapshots {
    database: PathBuf,
}

impl CoreSessionSnapshots {
    fn directory(&self) -> PathBuf {
        self.database.parent().map_or_else(|| PathBuf::from("Restore Points"), |parent| parent.join("Restore Points"))
    }

    fn files(&self) -> Vec<PathBuf> {
        let mut names: Vec<String> = f::names(&self.directory())
            .unwrap_or_default()
            .into_iter()
            .filter(|name| Path::new(name).extension().is_some_and(|extension| extension == "sqlite"))
            .collect();
        names.sort_by(|left, right| right.cmp(left));
        names.into_iter().map(|name| self.directory().join(name)).collect()
    }

    fn take(&self, now: f64) -> Result<()> {
        if !f::exists(&self.database) {
            return Ok(());
        }
        let directory = self.directory();
        fs::create_dir_all(&directory).map_err(CoreSnapshotError::from)?;
        let target = directory.join(name(now));
        if f::exists(&target) {
            return Ok(());
        }
        let mut partial = target.clone().into_os_string();
        partial.push(".partial");
        let partial = PathBuf::from(partial);
        let _ = fs::remove_file(&partial);
        // VACUUM INTO includes what's still in the write-ahead log, and writes one self-contained file.
        let connection = Connection::open(&self.database).map_err(CoreSnapshotError::from)?;
        connection.execute("VACUUM INTO ?", [partial.to_string_lossy().as_ref()]).map_err(CoreSnapshotError::from)?;
        drop(connection);
        fs::rename(&partial, &target).map_err(CoreSnapshotError::from)?;
        for old in self.files().into_iter().skip(KEPT) {
            let _ = fs::remove_file(old);
        }
        Ok(())
    }

    fn take_if_due(&self, now: f64) -> Result<()> {
        let newest =
            self.files().first().and_then(|file| file.file_name().and_then(|name| date(&name.to_string_lossy())));
        if newest.is_some_and(|newest| now - newest < MINIMUM_INTERVAL) {
            return Ok(());
        }
        self.take(now)
    }

    fn apply_pending_restore(&self, now: f64) -> Result<()> {
        let pending = self.directory().join(PENDING);
        let Some(name) = fs::read(&pending).ok().and_then(|bytes| String::from_utf8(bytes).ok()) else { return Ok(()) };
        // Once only, whatever happens next: a bad restore mustn't repeat at every launch.
        fs::remove_file(&pending).map_err(CoreSnapshotError::from)?;
        let base = Path::new(&name).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or(name);
        let snapshot = self.directory().join(base);
        if !f::exists(&snapshot) {
            return Ok(());
        }
        let mut staged = self.database.clone().into_os_string();
        staged.push(".restoring");
        let staged = PathBuf::from(staged);
        let _ = fs::remove_file(&staged);
        fs::copy(&snapshot, &staged).map_err(CoreSnapshotError::from)?;
        // After staging, since making room may remove the oldest copy, which could be this one.
        self.take(now)?;
        for suffix in ["-wal", "-shm"] {
            let mut path = self.database.clone().into_os_string();
            path.push(suffix);
            let _ = fs::remove_file(path);
        }
        fs::rename(&staged, &self.database).map_err(CoreSnapshotError::from)
    }
}

#[uniffi::export]
impl CoreSessionSnapshots {
    #[uniffi::constructor]
    pub fn new(database: String) -> Arc<Self> {
        Arc::new(Self { database: PathBuf::from(database) })
    }

    /// The restore points folder.
    pub fn directory_path(&self) -> String {
        self.directory().to_string_lossy().into_owned()
    }

    /// The snapshots, newest first.
    pub fn snapshots(&self) -> Vec<String> {
        self.files().into_iter().map(|file| file.to_string_lossy().into_owned()).collect()
    }

    /// What launch does first: a pending restore, then a snapshot when the newest is a day old. `now` is in
    /// seconds since 1970.
    pub fn prepare_for_launch(&self, now: f64) -> Result<()> {
        self.apply_pending_restore(now)?;
        self.take_if_due(now)
    }

    /// The next launch puts this snapshot in place.
    pub fn schedule_restore(&self, snapshot: String) -> Result<()> {
        let name = Path::new(&snapshot).file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let pending = self.directory().join(PENDING);
        let staged = self.directory().join(format!(".{PENDING}.saving"));
        fs::write(&staged, name).map_err(CoreSnapshotError::from)?;
        fs::rename(&staged, &pending).map_err(CoreSnapshotError::from)
    }

    pub fn take_snapshot(&self, now: f64) -> Result<()> {
        self.take(now)
    }
}

/// The time a snapshot was taken, read from its name, in seconds since 1970.
#[uniffi::export(name = "core_session_snapshot_date")]
pub fn session_snapshot_date(file_name: String) -> Option<f64> {
    date(&file_name)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn names_and_dates_round_trip() {
        assert_eq!(name(1_795_867_200.75), "2026-11-28-12-00-00.sqlite");
        assert_eq!(date("2026-11-28-12-00-00.sqlite"), Some(1_795_867_200.0));
        assert_eq!(date("2026-02-30-12-00-00.sqlite"), None);
        assert_eq!(date("2026-11-28-12-00.sqlite"), None);
    }

    const START: f64 = 1_795_867_200.0;
    const DAY: f64 = 86_400.0;

    /// A database holding `value`, with its restore points; the folder is removed with the returned guard.
    fn database(value: &str) -> (Arc<CoreSessionSnapshots>, PathBuf, Scratch) {
        let directory = std::env::temp_dir().join(format!("openarc-snapshots-{}", crate::sync::uuid::random()));
        fs::create_dir_all(&directory).unwrap();
        let database = directory.join("OpenArc.sqlite");
        let connection = Connection::open(&database).unwrap();
        connection.execute("CREATE TABLE t (v TEXT)", []).unwrap();
        connection.execute("INSERT INTO t VALUES (?)", [value]).unwrap();
        drop(connection);
        (CoreSessionSnapshots::new(database.to_string_lossy().into_owned()), database, Scratch(directory))
    }

    struct Scratch(PathBuf);

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    fn value(database: impl AsRef<Path>) -> String {
        Connection::open(database).unwrap().query_row("SELECT v FROM t", [], |row| row.get(0)).unwrap()
    }

    fn set(value: &str, database: &Path) {
        Connection::open(database).unwrap().execute("UPDATE t SET v = ?", [value]).unwrap();
    }

    #[test]
    fn launch_keeps_a_copy_a_day_and_restores_a_scheduled_one() {
        let (snapshots, database, _scratch) = database("first");
        snapshots.prepare_for_launch(START).unwrap();
        snapshots.prepare_for_launch(START + 3600.0).unwrap();
        assert_eq!(snapshots.snapshots().len(), 1);
        set("second", &database);
        snapshots.schedule_restore(snapshots.snapshots()[0].clone()).unwrap();
        snapshots.prepare_for_launch(START + 7200.0).unwrap();
        assert_eq!(value(&database), "first");
        assert_eq!(snapshots.snapshots().len(), 2, "The restore kept what it replaced");
    }

    #[test]
    fn a_copy_is_taken_once_a_day_and_the_newest_is_first() {
        let (snapshots, _, _scratch) = database("a");
        snapshots.prepare_for_launch(START).unwrap();
        snapshots.prepare_for_launch(START + 3600.0).unwrap();
        assert_eq!(snapshots.snapshots().len(), 1);
        snapshots.prepare_for_launch(START + 25.0 * 3600.0).unwrap();
        let copies = snapshots.snapshots();
        assert_eq!(copies.len(), 2);
        let newest = Path::new(&copies[0]).file_name().unwrap().to_string_lossy().into_owned();
        assert_eq!(session_snapshot_date(newest), Some(START + 25.0 * 3600.0));
    }

    #[test]
    fn a_new_profile_has_nothing_to_copy() {
        let directory = std::env::temp_dir().join(format!("openarc-snapshots-{}", crate::sync::uuid::random()));
        let snapshots = CoreSessionSnapshots::new(directory.join("OpenArc.sqlite").to_string_lossy().into_owned());
        snapshots.prepare_for_launch(START).unwrap();
        assert!(snapshots.snapshots().is_empty());
        assert!(!directory.exists(), "Nothing is made for a profile without a database");
    }

    #[test]
    fn only_the_last_copies_stay() {
        let (snapshots, _, _scratch) = database("a");
        for day in 0..KEPT + 3 {
            snapshots.take_snapshot(START + day as f64 * DAY).unwrap();
        }
        let copies = snapshots.snapshots();
        assert_eq!(copies.len(), KEPT);
        assert!(copies[0].ends_with(&name(START + (KEPT + 2) as f64 * DAY)), "The newest are the ones kept");
    }

    #[test]
    fn a_restore_happens_once_at_the_next_launch_and_keeps_the_way_back() {
        let (snapshots, database, _scratch) = database("old");
        snapshots.take_snapshot(START).unwrap();
        let copy = snapshots.snapshots()[0].clone();
        set("new", &database);

        snapshots.schedule_restore(copy).unwrap();
        assert_eq!(value(&database), "new", "Nothing changes until the next launch");
        snapshots.prepare_for_launch(START + 60.0).unwrap();
        assert_eq!(value(&database), "old");
        let copies = snapshots.snapshots();
        assert_eq!(copies.len(), 2);
        assert_eq!(value(&copies[0]), "new", "The way back");

        set("later", &database);
        snapshots.prepare_for_launch(START + 120.0).unwrap();
        assert_eq!(value(&database), "later", "It does not repeat");
    }

    #[test]
    fn the_oldest_copy_can_be_restored_though_its_place_is_needed() {
        let (snapshots, database, _scratch) = database("oldest");
        snapshots.take_snapshot(START).unwrap();
        let oldest = snapshots.snapshots()[0].clone();
        set("newer", &database);
        for day in 1..KEPT {
            snapshots.take_snapshot(START + day as f64 * DAY).unwrap();
        }
        snapshots.schedule_restore(oldest).unwrap();
        snapshots.prepare_for_launch(START + 20.0 * DAY).unwrap();
        assert_eq!(value(&database), "oldest");
    }

    #[test]
    fn a_missing_copy_or_one_outside_the_folder_leaves_the_session_alone() {
        let (snapshots, database, scratch) = database("kept");
        fs::create_dir_all(snapshots.directory()).unwrap();
        // A name that points out of the restore points: only its last part is looked for, inside them.
        let outside = scratch.0.join("gone.sqlite");
        fs::copy(&database, &outside).unwrap();
        set("elsewhere", &outside);
        snapshots
            .schedule_restore(snapshots.directory().join("../gone.sqlite").to_string_lossy().into_owned())
            .unwrap();
        snapshots.prepare_for_launch(START).unwrap();
        assert_eq!(value(&database), "kept");
        assert_eq!(value(&outside), "elsewhere");
        assert!(!snapshots.directory().join(PENDING).exists(), "The request is spent");
    }
}
