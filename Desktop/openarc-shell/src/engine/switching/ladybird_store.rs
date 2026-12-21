//! Ladybird has one persistent profile. Clear it only on the confirmed restart,
//! after the previous host has released the store and before spawning another one.

use std::{
    fs,
    path::{Path, PathBuf},
    time::{Duration, Instant},
};

use anyhow::{Context, Result, ensure};

use crate::session::profile::checked_entry;

use super::{EngineKind, PageEngines, ladybird_data_path};

pub(crate) const CLEAR_ARG: &str = "--openarc-shell-clear-ladybird=";

impl PageEngines {
    pub(crate) fn ladybird_store(&self, directory: &str) -> Option<PathBuf> {
        if self.active() != EngineKind::Ladybird || !EngineKind::Ladybird.supports_window_profile(directory) {
            return None;
        }
        self.setup.cache_root.as_deref().map(|root| ladybird_data_path(Path::new(root)))
    }
}

fn checked_root(root: &Path) -> Result<fs::Metadata> {
    ensure!(root.is_absolute(), "expected an absolute profile path");
    let owner = fs::symlink_metadata(root)?;
    ensure!(
        checked_entry(root, &owner, true)? && checked_entry(&root.join("data"), &owner, true)?,
        "missing Ladybird store"
    );
    Ok(owner)
}

/// Neither the command line alone nor a leftover marker is consent. A different
/// runtime suffix gets a different store, even if it sees the same switch.
fn authorize(root: &Path) -> Result<String> {
    checked_root(root)?;
    let token = crate::session::new_id();
    fs::File::create_new(root.join(format!(".clear-sites-{token}")))?;
    Ok(format!("{CLEAR_ARG}{token}"))
}

/// Pass the single-use argument to the restart helper only after confirmation.
pub(crate) fn restart(root: &Path, launch: impl FnOnce(&str) -> std::io::Result<()>) -> Result<()> {
    let argument = authorize(root)?;
    if let Err(error) = launch(&argument) {
        let token = &argument[CLEAR_ARG.len()..];
        fs::remove_file(root.join(format!(".clear-sites-{token}"))).context("cannot cancel Ladybird cleanup")?;
        return Err(error.into());
    }
    Ok(())
}

pub(crate) fn on_start(cache_root: &Path, args: &[String]) -> Result<()> {
    let Some(token) = args.iter().find_map(|arg| arg.strip_prefix(CLEAR_ARG)) else { return Ok(()) };
    ensure!(super::argument_engine(args) == Some(EngineKind::Ladybird), "unexpected engine");
    let root = ladybird_data_path(cache_root);
    consume(&root, token)
}

fn consume(root: &Path, token: &str) -> Result<()> {
    ensure!(token.len() == 36 && token.bytes().all(|b| b.is_ascii_hexdigit() || b == b'-'), "invalid restart token");
    let owner = checked_root(root)?;
    let marker = root.join(format!(".clear-sites-{token}"));
    ensure!(checked_entry(&marker, &owner, false)?, "no matching Ladybird restart");
    fs::remove_file(marker)?;

    // The host can outlive the shell briefly on Windows and Linux. Use the same
    // exclusive lock as LibWebView::FileSystemStore, including on the Mac.
    let files = root.join("data/FileSystem");
    let lock = files.join("Lock");
    ensure!(checked_entry(&files, &owner, true)? && checked_entry(&lock, &owner, false)?, "no file system lock");
    let lease = fs::File::options().read(true).write(true).open(lock)?;
    let deadline = Instant::now() + Duration::from_secs(3);
    loop {
        match lease.try_lock() {
            Ok(()) => break,
            Err(fs::TryLockError::WouldBlock) if Instant::now() < deadline => {
                std::thread::sleep(Duration::from_millis(50))
            }
            Err(error) => return Err(error.into()),
        }
    }

    // No paths come from a page, a profile name, or the marker. Validate the
    // whole deletion set before writing, including all SQLite sidecars.
    let database = root.join("data/Ladybird.db");
    ensure!(checked_entry(&database, &owner, false)?, "missing Ladybird database");
    for suffix in ["-wal", "-shm", "-journal"] {
        checked_entry(&root.join(format!("data/Ladybird.db{suffix}")), &owner, false)?;
    }
    let mut directories = Vec::new();
    let mut site_files = Vec::new();
    let cache = root.join("cache");
    if checked_entry(&cache, &owner, true)? {
        if checked_entry(&cache.join("RequestServer"), &owner, true)? {
            directories.push(cache.join("RequestServer/Sites"));
        }
        directories.push(cache.join("Cache"));
        site_files.push(cache.join("alt-svc-cache.txt"));
    }
    directories.extend([root.join("data/ServiceWorkers"), files.join("files"), files.join("swap")]);
    for suffix in ["", "-wal", "-shm", "-journal"] {
        site_files.push(files.join(format!("Index.db{suffix}")));
    }
    for path in &directories {
        checked_entry(path, &owner, true)?;
    }
    for path in &site_files {
        checked_entry(path, &owner, false)?;
    }
    // SQLite NOFOLLOW also checks ancestors on macOS, where /var is a link.
    #[cfg(unix)]
    let database = database.canonicalize()?;
    openarc_core::ladybird_store::clear_site_data(&database).context("cannot clear Ladybird database")?;
    for path in site_files {
        if checked_entry(&path, &owner, false)? {
            fs::remove_file(path)?;
        }
    }
    for path in directories {
        if checked_entry(&path, &owner, true)? {
            fs::remove_dir_all(path)?;
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    struct Fixture(PathBuf);

    impl Fixture {
        fn new() -> Self {
            let root = std::env::temp_dir().join(format!("openarc-ladybird-{}", crate::session::new_id()));
            let profile = root.join("Ladybird-check");
            fs::create_dir_all(profile.join("data/FileSystem")).unwrap();
            fs::write(profile.join("data/FileSystem/Lock"), []).unwrap();
            fs::write(profile.join("data/Ladybird.db"), b"unrecognized database").unwrap();
            fs::create_dir_all(profile.join("cache/RequestServer/Sites")).unwrap();
            fs::write(profile.join("cache/RequestServer/Sites/cache-entry"), b"untouched").unwrap();
            Self(root)
        }

        fn store(&self) -> PathBuf {
            self.0.join("Ladybird-check")
        }

        fn run(&self, argument: String) -> Result<()> {
            on_start(&self.0.join("CEF-check"), &["--openarc-engine=ladybird".into(), argument])
        }
    }

    impl Drop for Fixture {
        fn drop(&mut self) {
            fs::remove_dir_all(&self.0).unwrap();
        }
    }

    #[test]
    fn failed_restart_revokes_only_its_own_marker() {
        let fixture = Fixture::new();
        let root = fixture.store();
        let other = authorize(&root).unwrap();
        let mut attempted = String::new();
        let result = restart(&root, |arg| {
            attempted = arg.to_owned();
            Err(std::io::Error::other("helper failed"))
        });
        assert!(result.is_err());
        let marker = |arg: &str| root.join(format!(".clear-sites-{}", arg.strip_prefix(CLEAR_ARG).unwrap()));
        assert!(!marker(&attempted).exists());
        assert!(marker(&other).exists());
    }

    #[test]
    fn restart_needs_both_the_switch_and_its_single_use_marker_in_the_same_store() {
        let fixture = Fixture::new();
        let argument = authorize(&fixture.store()).unwrap();
        let token = argument.strip_prefix(CLEAR_ARG).unwrap();
        let marker = fixture.store().join(format!(".clear-sites-{token}"));
        on_start(&fixture.0.join("CEF-check"), &[]).unwrap();
        assert!(on_start(&fixture.0.join("CEF-check"), &["--openarc-engine=webkit".into(), argument.clone()]).is_err());
        assert!(Fixture::new().run(argument.clone()).is_err());
        assert!(fixture.run(format!("{CLEAR_ARG}../unexpected")).is_err());
        assert!(marker.exists());
        assert!(fixture.run(argument.clone()).is_err()); // Not a Ladybird database.
        assert!(!marker.exists());
        assert!(fixture.run(argument).is_err());
        assert_eq!(fs::read(fixture.store().join("cache/RequestServer/Sites/cache-entry")).unwrap(), b"untouched");
    }

    #[test]
    fn a_running_host_keeps_its_store() {
        let fixture = Fixture::new();
        let lock =
            fs::File::options().read(true).write(true).open(fixture.store().join("data/FileSystem/Lock")).unwrap();
        lock.try_lock().unwrap();
        let error = fixture.run(authorize(&fixture.store()).unwrap()).unwrap_err();
        assert!(matches!(error.downcast_ref::<fs::TryLockError>(), Some(fs::TryLockError::WouldBlock)));
    }

    #[cfg(unix)]
    #[test]
    fn linked_profile_cache_and_sidecars_are_never_followed() {
        use std::os::unix::fs::symlink;
        let fixture = Fixture::new();
        let other = Fixture::new();
        let alias = fixture.0.join("Ladybird-linked");
        symlink(other.store(), &alias).unwrap();
        assert!(authorize(&alias).is_err());
        let file = other.store().join("data/Ladybird.db");
        for sidecar in ["data/Ladybird.db-wal", "data/Ladybird.db-shm", "data/Ladybird.db-journal"] {
            let path = fixture.store().join(sidecar);
            fs::hard_link(&file, &path).unwrap();
            let error = fixture.run(authorize(&fixture.store()).unwrap()).unwrap_err();
            assert!(error.to_string().contains("linked session file"));
            fs::remove_file(path).unwrap();
        }
        let cache = fixture.store().join("cache/RequestServer");
        fs::rename(&cache, fixture.store().join("cache/old")).unwrap();
        symlink(other.store(), &cache).unwrap();
        let error = fixture.run(authorize(&fixture.store()).unwrap()).unwrap_err();
        assert!(error.to_string().contains("invalid session entry"));
        assert_eq!(fs::read(file).unwrap(), b"unrecognized database");
    }
}
