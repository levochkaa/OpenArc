//! A secondary window's session, beside the primary database, as in the Mac app.

use std::{fs, io::ErrorKind, path::Path};

use anyhow::{Context as _, Result, ensure};
use openarc_core::profiles::check_profile_database;

use super::{DATABASE_FILE_NAME, ProfileStorage, prepare_restore_points};

impl ProfileStorage {
    /// The caller has selected a registered profile. Never substitute the primary session if this one fails.
    pub(crate) fn open_profile(session_directory: &Path, directory: &str) -> Result<Self> {
        ensure!(secondary_directory(directory), "invalid secondary profile directory");
        ensure!(session_directory.is_absolute(), "expected an absolute session directory");
        let root = fs::symlink_metadata(session_directory)?;
        ensure!(root.is_dir() && !is_link(&root), "invalid session directory");
        // NOFOLLOW also checks ancestors on macOS, where /var is a link to /private/var.
        #[cfg(unix)]
        let session_directory = session_directory.canonicalize()?;
        let folder = session_directory.join(directory);
        ensure!(folder.to_str().is_some(), "invalid session path");
        if !checked_entry(&folder, &root, true)? {
            fs::create_dir(&folder)?;
            ensure!(checked_entry(&folder, &root, true)?, "missing profile directory");
        }
        let database = folder.join(DATABASE_FILE_NAME);
        let exists = checked_entry(&database, &root, false)?;
        for suffix in ["-wal", "-shm", "-journal", ".restoring"] {
            let sidecar = folder.join(format!("{DATABASE_FILE_NAME}{suffix}"));
            ensure!(!checked_entry(&sidecar, &root, false)? || exists, "orphaned database sidecar");
        }
        if !cfg!(target_os = "macos") {
            checked_entry(&folder.join("today-groups.json"), &root, false)?;
        }
        if exists {
            check_profile_database(&database, true).with_context(|| format!("checking {}", database.display()))?;
        }
        // A pending restore replaces the database before the store opens. Check its source first.
        let points = folder.join("Restore Points");
        if checked_entry(&points, &root, true)? {
            let pending = points.join("restore-pending");
            if checked_entry(&pending, &root, false)? {
                let name = fs::read_to_string(&pending)?;
                ensure!(
                    name.ends_with(".sqlite") && openarc_core::store::snapshots::date(&name).is_some(),
                    "invalid restore point"
                );
                let snapshot = points.join(name);
                ensure!(checked_entry(&snapshot, &root, false)?, "missing restore point");
                for suffix in ["-wal", "-shm", "-journal"] {
                    let mut file = snapshot.clone().into_os_string();
                    file.push(suffix);
                    ensure!(!checked_entry(Path::new(&file), &root, false)?, "restore point is not standalone");
                }
                check_profile_database(&snapshot, false)?;
            }
        }
        prepare_restore_points(&database)?;
        Self::open_database(&folder, directory)
    }
}

/// Only the directory names allocated by CoreProfileStore, never a display name or a relative path.
pub(crate) fn secondary_directory(directory: &str) -> bool {
    directory.strip_prefix("Profile ").is_some_and(|index| {
        !index.is_empty() && !index.starts_with('0') && index.bytes().all(|byte| byte.is_ascii_digit())
    })
}

fn is_link(metadata: &fs::Metadata) -> bool {
    #[cfg(windows)]
    {
        use std::os::windows::fs::MetadataExt;
        // FILE_ATTRIBUTE_REPARSE_POINT includes directory junctions.
        metadata.file_attributes() & 0x400 != 0
    }
    #[cfg(not(windows))]
    metadata.is_symlink()
}

/// Only a missing path can be created. An error inspecting an existing entry is a hard failure.
pub(crate) fn checked_entry(path: &Path, _root: &fs::Metadata, directory: bool) -> Result<bool> {
    let metadata = match fs::symlink_metadata(path) {
        Err(error) if error.kind() == ErrorKind::NotFound => return Ok(false),
        result => result?,
    };
    ensure!(
        !is_link(&metadata) && if directory { metadata.is_dir() } else { metadata.is_file() },
        "invalid session entry: {}",
        path.display()
    );
    #[cfg(unix)]
    {
        use std::os::unix::fs::MetadataExt;
        ensure!(metadata.uid() == _root.uid(), "different session owner");
        ensure!(directory || metadata.nlink() == 1, "linked session file");
    }
    #[cfg(windows)]
    ensure!(directory || openarc_native::single_link_file(path)?, "linked session file");
    Ok(true)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::session::{Session, SessionStorage, TodayGroupsPlace, new_id};

    fn temporary() -> std::path::PathBuf {
        let path = std::env::temp_dir().join(format!("openarc-profile-{}", new_id()));
        fs::create_dir(&path).unwrap();
        path.canonicalize().unwrap()
    }

    #[test]
    fn opening_two_profiles_never_touches_the_primary_database() {
        let root = temporary();
        let primary = root.join(DATABASE_FILE_NAME);
        fs::write(&primary, b"leave this alone").unwrap();
        let path = root.join("Profile 1").join(DATABASE_FILE_NAME);
        let first = ProfileStorage::open_profile(&root, "Profile 1").unwrap();
        assert_eq!(first.database_path().as_deref(), Some(path.as_path()));
        let mut session = Session::for_profile("Profile 1", first.load().unwrap());
        session.open_tab("https://one.example/");
        first.save(session.snapshot()).unwrap();
        let second = ProfileStorage::open_profile(&root, "Profile 2").unwrap();
        assert!(second.load().unwrap().is_none());
        match (&first.today_groups, &second.today_groups) {
            (TodayGroupsPlace::Defaults(a), TodayGroupsPlace::Defaults(b)) => {
                assert!(a.starts_with("browser.max.todayGroups.Profile 1"));
                assert!(b.starts_with("browser.max.todayGroups.Profile 2"));
            }
            (TodayGroupsPlace::File(a), TodayGroupsPlace::File(b)) => {
                assert_eq!(a, &root.join("Profile 1/today-groups.json"));
                assert_eq!(b, &root.join("Profile 2/today-groups.json"));
            }
            _ => panic!("inconsistent Today storage"),
        }
        drop((first, second));
        let reopened = ProfileStorage::open_profile(&root, "Profile 1").unwrap();
        let session = Session::for_profile("Profile 1", reopened.load().unwrap());
        assert_eq!(session.window_profile(), "Profile 1");
        assert_eq!(session.tabs()[0].url(), "https://one.example/");
        assert_eq!(fs::read(primary).unwrap(), b"leave this alone");
        drop(reopened);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_pending_restore_must_be_an_actual_session_in_the_profile_directory() {
        use crate::session::{CoreSessionStore, DEFAULT_SPACE_TITLE};

        let root = temporary();
        let folder = root.join("Profile 1");
        let points = folder.join("Restore Points");
        fs::create_dir_all(&points).unwrap();
        let marker = points.join("restore-pending");
        let name = "2026-12-13-12-00-00.sqlite";
        let snapshot = points.join(name);
        fs::write(&marker, name).unwrap();
        fs::write(&snapshot, []).unwrap();
        assert!(ProfileStorage::open_profile(&root, "Profile 1").is_err());
        assert!(marker.exists());
        assert!(!folder.join(DATABASE_FILE_NAME).exists());
        let store = CoreSessionStore::new(snapshot.to_str().unwrap().to_owned(), DEFAULT_SPACE_TITLE.into()).unwrap();
        store.set_preference("marker".into(), Some("restored".into())).unwrap();
        drop(store);
        let profile = ProfileStorage::open_profile(&root, "Profile 1").unwrap();
        assert_eq!(profile.preference("marker").as_deref(), Some("restored"));
        assert!(!marker.exists());
        assert!(!root.join(DATABASE_FILE_NAME).exists());
        drop(profile);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_bad_profile_or_invalid_file_cannot_open_a_primary_session() {
        let root = temporary();
        for directory in [
            "",
            ".",
            "..",
            "Default",
            "Profile 0",
            "Profile 01",
            "Profile 1.",
            "Profile 1/..",
            "Profile 1\\bad",
            "Profile 2:stream",
            "Other",
        ] {
            assert!(ProfileStorage::open_profile(&root, directory).is_err(), "{directory}");
        }
        assert_eq!(fs::read_dir(&root).unwrap().count(), 0);
        let folder = root.join("Profile 1");
        let path = folder.join(DATABASE_FILE_NAME);
        fs::write(&folder, b"file").unwrap();
        assert!(ProfileStorage::open_profile(&root, "Profile 1").is_err());
        fs::remove_file(&folder).unwrap();
        fs::create_dir_all(&path).unwrap();
        assert!(ProfileStorage::open_profile(&root, "Profile 1").is_err());
        fs::remove_dir(&path).unwrap();
        fs::write(&path, b"not a session").unwrap();
        assert!(ProfileStorage::open_profile(&root, "Profile 1").is_err());
        assert_eq!(fs::read(&path).unwrap(), b"not a session");
        assert!(!folder.join("Restore Points").exists());
        assert!(!root.join(DATABASE_FILE_NAME).exists());
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn a_hard_link_cannot_share_the_primary_session() {
        let root = temporary();
        let folder = root.join("Profile 1");
        fs::create_dir(&folder).unwrap();
        let primary = root.join(DATABASE_FILE_NAME);
        drop(ProfileStorage::open(&root).unwrap());
        let untouched = fs::read(&primary).unwrap();
        let database = folder.join(DATABASE_FILE_NAME);
        fs::hard_link(&primary, &database).unwrap();
        assert!(checked_entry(&database, &root.metadata().unwrap(), false).is_err());
        assert!(ProfileStorage::open_profile(&root, "Profile 1").is_err());
        assert_eq!(fs::read(&primary).unwrap(), untouched);
        fs::remove_file(&database).unwrap();
        assert!(checked_entry(&primary, &root.metadata().unwrap(), false).unwrap());
        fs::remove_dir_all(root).unwrap();
    }

    #[cfg(unix)]
    #[test]
    fn a_link_cannot_redirect_a_session_or_pending_restore() {
        use std::os::unix::fs::symlink;
        let root = temporary();
        let folder = root.join("Profile 1");
        let primary = root.join(DATABASE_FILE_NAME);
        drop(ProfileStorage::open(&root).unwrap());
        let untouched = fs::read(&primary).unwrap();
        symlink(&root, &folder).unwrap();
        assert!(ProfileStorage::open_profile(&root, "Profile 1").is_err());
        fs::remove_file(&folder).unwrap();
        fs::create_dir(&folder).unwrap();
        for file in
            [DATABASE_FILE_NAME, "OpenArc.sqlite-wal", "OpenArc.sqlite-shm", "OpenArc.sqlite-journal", "Restore Points"]
        {
            let link = folder.join(file);
            symlink(&primary, &link).unwrap();
            assert!(ProfileStorage::open_profile(&root, "Profile 1").is_err());
            fs::remove_file(link).unwrap();
        }
        let database = folder.join(DATABASE_FILE_NAME);
        let points = folder.join("Restore Points");
        fs::create_dir(&points).unwrap();
        let target = "2026-12-13-12-00-00.sqlite";
        fs::write(points.join("restore-pending"), target).unwrap();
        symlink(&primary, points.join(target)).unwrap();
        assert!(ProfileStorage::open_profile(&root, "Profile 1").is_err());
        assert!(!database.exists());
        assert_eq!(fs::read(primary).unwrap(), untouched);
        fs::remove_dir_all(root).unwrap();
    }
}
