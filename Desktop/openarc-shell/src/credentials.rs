//! Where the shell keeps its secrets (the account's session, saved sign-ins, the dictation key): the system's
//! credential store through GPUI (the Keychain, Credential Manager, the Secret Service), or, in headless mode, a file
//! in the profile.
//!
//! A machine nobody sits at has no unlocked keyring: the Secret Service there is missing, or locked behind a prompt
//! on a display nobody sees. The headless browser keeps its secrets in `Headless Credentials.json` in the data
//! folder instead, readable by this user alone. That protects them as the profile's cookies are protected there (the
//! engine runs with `--password-store=basic`), and no better: whoever reads this user's files reads them.

use std::{
    collections::BTreeMap,
    path::{Path, PathBuf},
    sync::{Mutex, OnceLock},
};

use anyhow::{Context as _, Result};
use gpui::{App, Task};
use serde_json::{Value, json};

/// A credential store in one JSON file: each key's username and secret, the secret in hexadecimal.
pub(crate) struct FileStore {
    path: PathBuf,
    /// One writer at a time; the file is read again for each call, so two processes on it lose no item they did not
    /// both change.
    lock: Mutex<()>,
}

type Items = BTreeMap<String, (String, Vec<u8>)>;

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|byte| format!("{byte:02x}")).collect()
}

fn unhex(text: &str) -> Option<Vec<u8>> {
    if text.len() % 2 != 0 || !text.is_ascii() {
        return None;
    }
    (0..text.len()).step_by(2).map(|index| u8::from_str_radix(&text[index..index + 2], 16).ok()).collect()
}

impl FileStore {
    pub(crate) fn new(path: PathBuf) -> Self {
        Self { path, lock: Mutex::new(()) }
    }

    fn load(&self) -> Result<Items> {
        let data = match std::fs::read(&self.path) {
            Ok(data) => data,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(Items::new()),
            Err(error) => return Err(error).with_context(|| format!("cannot read {}", self.path.display())),
        };
        let value: Value =
            serde_json::from_slice(&data).with_context(|| format!("{} is not JSON", self.path.display()))?;
        let mut items = Items::new();
        for (key, item) in value.get("items").and_then(Value::as_object).into_iter().flatten() {
            let username = item.get("username").and_then(Value::as_str).unwrap_or_default();
            if let Some(secret) = item.get("secret").and_then(Value::as_str).and_then(unhex) {
                items.insert(key.clone(), (username.to_owned(), secret));
            }
        }
        Ok(items)
    }

    /// Writes the file whole beside itself, readable by this user alone from its first byte, then moves it in place.
    fn save(&self, items: &Items) -> Result<()> {
        let stored: serde_json::Map<String, Value> = items
            .iter()
            .map(|(key, (username, secret))| (key.clone(), json!({ "username": username, "secret": hex(secret) })))
            .collect();
        let text = serde_json::to_vec_pretty(&json!({ "version": 1, "items": stored }))?;
        if let Some(folder) = self.path.parent() {
            std::fs::create_dir_all(folder)?;
        }
        let partial = self.path.with_extension("json.partial");
        std::fs::remove_file(&partial).ok();
        let mut options = std::fs::OpenOptions::new();
        options.write(true).create_new(true);
        #[cfg(unix)]
        std::os::unix::fs::OpenOptionsExt::mode(&mut options, 0o600);
        let written = options
            .open(&partial)
            .and_then(|mut file| std::io::Write::write_all(&mut file, &text))
            .and_then(|()| std::fs::rename(&partial, &self.path));
        if written.is_err() {
            std::fs::remove_file(&partial).ok();
        }
        written.with_context(|| format!("cannot write {}", self.path.display()))
    }

    fn change(&self, edit: impl FnOnce(&mut Items)) -> Result<()> {
        let _guard = self.lock.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
        let mut items = self.load()?;
        edit(&mut items);
        self.save(&items)
    }

    /// The username and secret kept under `key`.
    pub(crate) fn read(&self, key: &str) -> Result<Option<(String, Vec<u8>)>> {
        Ok(self.load()?.remove(key))
    }

    pub(crate) fn write(&self, key: &str, username: &str, secret: &[u8]) -> Result<()> {
        self.change(|items| {
            items.insert(key.to_owned(), (username.to_owned(), secret.to_vec()));
        })
    }

    pub(crate) fn delete(&self, key: &str) -> Result<()> {
        self.change(|items| {
            items.remove(key);
        })
    }

    /// The keys that start with `prefix`, each with its username; never a secret.
    pub(crate) fn names(&self, prefix: &str) -> Vec<(String, String)> {
        match self.load() {
            Ok(items) => items
                .into_iter()
                .filter(|(key, _)| key.starts_with(prefix))
                .map(|(key, (username, _))| (key, username))
                .collect(),
            Err(error) => {
                log::warn!("cannot list the kept secrets: {error:#}");
                Vec::new()
            }
        }
    }

    pub(crate) fn path(&self) -> &Path {
        &self.path
    }
}

/// The headless browser's store; none when the system's credential store keeps the secrets.
pub(crate) fn file_store() -> Option<&'static FileStore> {
    static STORE: OnceLock<Option<FileStore>> = OnceLock::new();
    STORE
        .get_or_init(|| {
            crate::headless::enabled().then(|| {
                let store = FileStore::new(crate::launch::data_directory().join("Headless Credentials.json"));
                log::info!("secrets are kept in {}", store.path().display());
                store
            })
        })
        .as_ref()
}

/// The username and secret kept under `key`.
pub(crate) fn read(key: &str, cx: &App) -> Task<Result<Option<(String, Vec<u8>)>>> {
    match file_store() {
        Some(store) => Task::ready(store.read(key)),
        None => cx.read_credentials(key),
    }
}

pub(crate) fn write(key: &str, username: &str, secret: &[u8], cx: &App) -> Task<Result<()>> {
    match file_store() {
        Some(store) => Task::ready(store.write(key, username, secret)),
        None => cx.write_credentials(key, username, secret),
    }
}

pub(crate) fn delete(key: &str, cx: &App) -> Task<Result<()>> {
    match file_store() {
        Some(store) => Task::ready(store.delete(key)),
        None => cx.delete_credentials(key),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn store(name: &str) -> (FileStore, PathBuf) {
        let folder = std::env::temp_dir().join(format!("openarc-credentials-{name}-{}", std::process::id()));
        std::fs::remove_dir_all(&folder).ok();
        (FileStore::new(folder.join("Headless Credentials.json")), folder)
    }

    #[test]
    fn a_secret_reads_back_and_goes_when_deleted() {
        let (store, folder) = store("round-trip");
        assert_eq!(store.read("openarc-password:https://example.com").unwrap(), None);
        store.write("openarc-password:https://example.com", "ada", "p\u{e4}ss \"word\"\n".as_bytes()).unwrap();
        store.write("openarc-account://x/auth-session", "auth-session", &[0, 255, 16]).unwrap();
        assert_eq!(
            store.read("openarc-password:https://example.com").unwrap(),
            Some(("ada".to_owned(), "p\u{e4}ss \"word\"\n".as_bytes().to_vec()))
        );
        assert_eq!(
            store.read("openarc-account://x/auth-session").unwrap(),
            Some(("auth-session".to_owned(), vec![0, 255, 16]))
        );
        // A second store on the file sees what the first wrote: nothing is held in memory.
        let again = FileStore::new(store.path().to_owned());
        assert_eq!(
            again.names("openarc-password:"),
            vec![("openarc-password:https://example.com".to_owned(), "ada".to_owned())]
        );
        again.delete("openarc-password:https://example.com").unwrap();
        assert_eq!(store.read("openarc-password:https://example.com").unwrap(), None);
        assert!(store.names("openarc-password:").is_empty());
        std::fs::remove_dir_all(folder).ok();
    }

    #[cfg(unix)]
    #[test]
    fn only_this_user_reads_the_file() {
        use std::os::unix::fs::PermissionsExt as _;
        let (store, folder) = store("mode");
        store.write("key", "name", b"hunter2").unwrap();
        let mode = std::fs::metadata(store.path()).unwrap().permissions().mode();
        assert_eq!(mode & 0o777, 0o600);
        // Not as typed: a glance at the file, or a search of the disk for the password, does not show it.
        assert!(!std::fs::read_to_string(store.path()).unwrap().contains("hunter2"));
        std::fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn a_damaged_file_is_an_error_and_stays_as_it_is() {
        let (store, folder) = store("damaged");
        std::fs::create_dir_all(&folder).unwrap();
        std::fs::write(store.path(), b"{ not json").unwrap();
        assert!(store.read("key").is_err());
        assert!(store.write("key", "name", b"secret").is_err());
        assert_eq!(std::fs::read(store.path()).unwrap(), b"{ not json");
        std::fs::remove_dir_all(folder).ok();
    }

    #[test]
    fn hexadecimal_reads_back() {
        assert_eq!(unhex(&hex(&[0, 1, 254, 255])), Some(vec![0, 1, 254, 255]));
        assert_eq!(unhex("abc"), None);
        assert_eq!(unhex("zz"), None);
    }
}
