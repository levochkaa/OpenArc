//! The browser's profiles: Chromium's `Local State` lists them, OpenArc keeps the names it gives in
//! `OpenArc Profile Names.json` (Chromium writes `Local State` back from its own copy while it runs, so a
//! name written only there does not last), and deleted profiles in `OpenArc Deleted Profiles.json`, so a
//! profile Chromium still lists stays gone. A backup zips a profile's folder with `Local State` and a
//! manifest.

use std::collections::HashSet;
use std::fs;
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use serde_json::{Map, Value, json};

use crate::bookmarks::pretty;
use crate::import::foundation as f;

pub const DEFAULT_DIRECTORY: &str = "Default";
pub const DEFAULT_NAME: &str = "Default";
const PLACEHOLDER_NAMES: &[&str] = &["Your Chromium", "Your OpenArc"];
const LOCAL_STATE: &str = "Local State";
const NAMES_FILE: &str = "OpenArc Profile Names.json";
const DELETED_FILE: &str = "OpenArc Deleted Profiles.json";

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreProfile {
    /// The profile's folder, such as `Default` or `Profile 2`, which identifies it.
    pub directory_name: String,
    pub name: String,
}

/// The name a profile shows: Chromium's placeholder names, or none, read as "Default" for the default profile.
pub fn display_name(directory_name: &str, name: &str) -> String {
    let trimmed = f::trim(name);
    if trimmed.is_empty() || (directory_name == DEFAULT_DIRECTORY && PLACEHOLDER_NAMES.contains(&trimmed)) {
        DEFAULT_NAME.to_owned()
    } else {
        trimmed.to_owned()
    }
}

fn is_profile_directory(name: &str) -> bool {
    name == DEFAULT_DIRECTORY || (name.starts_with("Profile ") && !name.contains(['/', '\\', ':', '\0']))
}

/// A JSON file's top-level object, as `JSONSerialization` reads it; empty when it is missing or not one.
fn read_object(path: &Path) -> Map<String, Value> {
    fs::read(path)
        .ok()
        .and_then(|bytes| f::parse_json(&bytes))
        .and_then(|value| value.as_object().cloned())
        .unwrap_or_default()
}

/// As `JSONSerialization` writes with `[.prettyPrinted, .sortedKeys]`, the file replaced at once.
fn write_object(root: &Path, path: &Path, object: Map<String, Value>) {
    if fs::create_dir_all(root).is_err() {
        return;
    }
    let text = pretty::write_escaping_slashes(&Value::Object(object));
    let mut partial = path.as_os_str().to_owned();
    partial.push(".openarc-partial");
    let partial = PathBuf::from(partial);
    if fs::write(&partial, text).is_ok() {
        let _ = fs::rename(&partial, path);
    }
}

/// `value as? [String]`: every element a string.
fn strings(value: Option<&Value>) -> Option<Vec<String>> {
    value?.as_array()?.iter().map(|item| item.as_str().map(str::to_owned)).collect()
}

/// The profiles of a Chromium user data folder.
#[derive(uniffi::Object)]
pub struct CoreProfileStore {
    root: PathBuf,
    profiles: Mutex<Vec<CoreProfile>>,
}

impl CoreProfileStore {
    fn local_state_path(&self) -> PathBuf {
        self.root.join(LOCAL_STATE)
    }

    fn local_state(&self) -> Map<String, Value> {
        read_object(&self.local_state_path())
    }

    fn write_local_state(&self, local_state: Map<String, Value>) {
        write_object(&self.root, &self.local_state_path(), local_state);
    }

    /// `profile.profiles_order`.
    fn profiles_order(local_state: &Map<String, Value>) -> Vec<String> {
        strings(local_state.get("profile").and_then(|section| section.get("profiles_order"))).unwrap_or_default()
    }

    fn info_cache(local_state: &Map<String, Value>) -> Map<String, Value> {
        local_state
            .get("profile")
            .and_then(|section| section.get("info_cache"))
            .and_then(Value::as_object)
            .cloned()
            .unwrap_or_default()
    }

    /// Folders absent from Local State should appear in the same order on every filesystem.
    fn existing_directories(&self) -> Vec<String> {
        let Ok(entries) = fs::read_dir(&self.root) else { return Vec::new() };
        let mut directories: Vec<_> = entries
            .filter_map(Result::ok)
            .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_dir()))
            .filter_map(|entry| entry.file_name().into_string().ok())
            .filter(|name| !name.starts_with('.') && is_profile_directory(name))
            .collect();
        directories.sort_by(|left, right| crate::sync::text::order(left, right).then_with(|| left.cmp(right)));
        directories
    }

    /// Names given in OpenArc, by folder.
    fn names(&self) -> Vec<(String, String)> {
        let object = read_object(&self.root.join(NAMES_FILE));
        let Some(names) = object.get("names").and_then(Value::as_object) else { return Vec::new() };
        if names.values().any(|value| !value.is_string()) {
            return Vec::new();
        }
        names
            .iter()
            .filter_map(|(key, value)| Some((key.clone(), value.as_str()?.to_owned())))
            .filter(|(key, value)| is_profile_directory(key) && !value.is_empty())
            .collect()
    }

    fn name(names: &[(String, String)], directory: &str) -> Option<String> {
        names.iter().find(|(key, _)| key == directory).map(|(_, value)| value.clone())
    }

    fn write_names(&self, names: &[(String, String)]) {
        let map: Map<String, Value> =
            names.iter().map(|(key, value)| (key.clone(), Value::String(value.clone()))).collect();
        let mut object = Map::new();
        object.insert("names".to_owned(), Value::Object(map));
        write_object(&self.root, &self.root.join(NAMES_FILE), object);
    }

    fn deleted_directories(&self) -> Vec<String> {
        let object = read_object(&self.root.join(DELETED_FILE));
        strings(object.get("directory_names"))
            .unwrap_or_default()
            .into_iter()
            .filter(|name| is_profile_directory(name))
            .collect()
    }

    fn record_deleted_directory(&self, directory: &str) -> bool {
        if !is_profile_directory(directory) || directory == DEFAULT_DIRECTORY {
            return false;
        }
        let mut directories: Vec<String> = self.deleted_directories();
        if directories.iter().any(|name| name == directory) {
            return false;
        }
        directories.push(directory.to_owned());
        let mut unique: Vec<String> = directories.into_iter().collect::<HashSet<_>>().into_iter().collect();
        unique.sort_by(|left, right| crate::sync::text::order(left, right));
        let mut object = Map::new();
        object.insert("directory_names".to_owned(), json!(unique));
        write_object(&self.root, &self.root.join(DELETED_FILE), object);
        true
    }

    fn remove_profiles(local_state: &mut Map<String, Value>, directories: &HashSet<String>) -> bool {
        let directories: HashSet<&String> = directories.iter().filter(|name| *name != DEFAULT_DIRECTORY).collect();
        if directories.is_empty() {
            return false;
        }
        let mut section = local_state.get("profile").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut info_cache = section.get("info_cache").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut changed = false;
        for directory in &directories {
            changed |= info_cache.remove(directory.as_str()).is_some();
        }
        let order = strings(section.get("profiles_order")).unwrap_or_default();
        let kept: Vec<String> = order.iter().filter(|name| !directories.contains(name)).cloned().collect();
        changed |= kept != order;
        if !changed {
            return false;
        }
        section.insert("info_cache".to_owned(), Value::Object(info_cache));
        section.insert("profiles_order".to_owned(), json!(kept));
        local_state.insert("profile".to_owned(), Value::Object(section));
        true
    }

    /// Adds Chromium's entry for a profile, keeping what is there.
    fn ensure_profile(local_state: &mut Map<String, Value>, profile: &CoreProfile, now: f64) -> bool {
        let mut changed = false;
        let mut section = local_state.get("profile").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut info_cache = section.get("info_cache").and_then(Value::as_object).cloned().unwrap_or_default();
        let mut entry = info_cache.get(&profile.directory_name).and_then(Value::as_object).cloned().unwrap_or_default();
        // Do not mark an imported custom name as generated when an older Local State omitted the flag.
        let generated = profile.directory_name != DEFAULT_DIRECTORY
            || entry
                .get("name")
                .and_then(Value::as_str)
                .is_none_or(|name| name == DEFAULT_NAME || PLACEHOLDER_NAMES.contains(&name));
        let defaults = [
            ("active_time", json!(now)),
            ("avatar_icon", json!("chrome://theme/IDR_PROFILE_AVATAR_0")),
            ("background_apps", json!(false)),
            ("gaia_given_name", json!("")),
            ("gaia_id", json!("")),
            ("gaia_name", json!("")),
            ("hosted_domain", json!("")),
            ("is_ephemeral", json!(false)),
            ("is_using_default_avatar", json!(true)),
            ("is_using_default_name", json!(generated)),
            ("name", json!(display_name(&profile.directory_name, &profile.name))),
            ("user_name", json!("")),
        ];
        for (key, value) in defaults {
            if !entry.contains_key(key) {
                entry.insert(key.to_owned(), value);
                changed = true;
            }
        }
        info_cache.insert(profile.directory_name.clone(), Value::Object(entry));
        section.insert("info_cache".to_owned(), Value::Object(info_cache));
        let mut order = strings(section.get("profiles_order")).unwrap_or_default();
        if !order.contains(&profile.directory_name) {
            order.push(profile.directory_name.clone());
            changed = true;
        }
        section.insert("profiles_order".to_owned(), json!(order));
        if !section.contains_key("show_picker_on_startup") {
            section.insert("show_picker_on_startup".to_owned(), json!(false));
            changed = true;
        }
        local_state.insert("profile".to_owned(), Value::Object(section));
        changed
    }

    fn listed(&self, local_state: &Map<String, Value>, deleted: &HashSet<String>) -> Vec<CoreProfile> {
        let info_cache = Self::info_cache(local_state);
        let names = self.names();
        let mut keys: Vec<&String> = info_cache.keys().collect();
        keys.sort_by(|left, right| crate::sync::text::order(left, right));
        let mut seen = HashSet::new();
        Self::profiles_order(local_state)
            .into_iter()
            .chain(keys.into_iter().cloned())
            .chain(self.existing_directories())
            .chain(std::iter::once(DEFAULT_DIRECTORY.to_owned()))
            .filter(|directory| seen.insert(directory.clone()))
            .filter(|directory| !deleted.contains(directory) && is_profile_directory(directory))
            .map(|directory| {
                let name = Self::name(&names, &directory)
                    .or_else(|| {
                        info_cache.get(&directory).and_then(|entry| {
                            let name = entry.get("name")?.as_str()?;
                            // Chromium localizes its generated label in the system language. The English
                            // placeholders already map to Default in display_name, including legacy files.
                            let generated = directory == DEFAULT_DIRECTORY
                                && entry.get("is_using_default_name").and_then(Value::as_bool) == Some(true)
                                && (name.contains("Chromium") || name.contains("OpenArc"))
                                && !PLACEHOLDER_NAMES.contains(&name);
                            Some(if generated { DEFAULT_NAME } else { name }.to_owned())
                        })
                    })
                    .unwrap_or_else(|| {
                        if directory == DEFAULT_DIRECTORY { DEFAULT_NAME.to_owned() } else { directory.clone() }
                    });
                CoreProfile { directory_name: directory, name }
            })
            .collect()
    }

    fn create_directory(&self, directory: &str) {
        let _ = fs::create_dir_all(self.root.join(directory));
    }

    pub(crate) fn refresh_at(&self, now: f64) {
        let mut local_state = self.local_state();
        let deleted: HashSet<String> = self.deleted_directories().into_iter().collect();
        let mut changed = Self::remove_profiles(&mut local_state, &deleted);
        let default = CoreProfile { directory_name: DEFAULT_DIRECTORY.to_owned(), name: DEFAULT_NAME.to_owned() };
        changed |= Self::ensure_profile(&mut local_state, &default, now);
        let listed = self.listed(&local_state, &deleted);
        if changed {
            self.write_local_state(local_state);
        }
        for directory in deleted.iter().filter(|name| *name != DEFAULT_DIRECTORY) {
            let path = self.root.join(directory);
            if path.exists() {
                let _ = fs::remove_dir_all(&path);
            }
        }
        let profiles = if listed.is_empty() { vec![default] } else { listed };
        for profile in &profiles {
            self.create_directory(&profile.directory_name);
        }
        *self.profiles.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = profiles;
    }

    pub(crate) fn create_at(&self, name: Option<String>, now: f64) -> CoreProfile {
        let mut local_state = self.local_state();
        let taken: HashSet<String> = Self::profiles_order(&local_state)
            .into_iter()
            .chain(self.existing_directories())
            .chain(self.deleted_directories())
            .collect();
        let index = (1..).find(|index| !taken.contains(&format!("Profile {index}"))).unwrap_or(1);
        let trimmed = name.as_deref().map(f::trim).unwrap_or_default().to_owned();
        let name = if trimmed.is_empty() { self.next_profile_name() } else { trimmed };
        let profile = CoreProfile { directory_name: format!("Profile {index}"), name };
        Self::ensure_profile(&mut local_state, &profile, now);
        self.write_local_state(local_state);
        let mut names = self.names();
        names.retain(|(key, _)| *key != profile.directory_name);
        names.push((profile.directory_name.clone(), profile.name.clone()));
        self.write_names(&names);
        self.create_directory(&profile.directory_name);
        self.refresh_at(now);
        self.profile(profile.directory_name.clone()).unwrap_or(profile)
    }

    /// Default counts as the first profile, so a new one starts at "Profile 2".
    fn next_profile_name(&self) -> String {
        let taken: HashSet<String> = self
            .profiles()
            .iter()
            .map(|profile| {
                crate::sync::text::canonical(&display_name(&profile.directory_name, &profile.name)).into_owned()
            })
            .collect();
        (2..).map(|index| format!("Profile {index}")).find(|name| !taken.contains(name)).unwrap_or_default()
    }

    fn now() -> f64 {
        std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0.0, |elapsed| elapsed.as_secs_f64())
    }
}

#[uniffi::export]
impl CoreProfileStore {
    /// The store for a Chromium user data folder, read at once.
    #[uniffi::constructor]
    pub fn new(root: String) -> Arc<Self> {
        let store = Arc::new(Self { root: PathBuf::from(root), profiles: Mutex::new(Vec::new()) });
        store.refresh();
        store
    }

    /// The profiles, in Chromium's order; never empty.
    pub fn profiles(&self) -> Vec<CoreProfile> {
        self.profiles.lock().unwrap_or_else(std::sync::PoisonError::into_inner).clone()
    }

    pub fn profile(&self, directory_name: String) -> Option<CoreProfile> {
        self.profiles().into_iter().find(|profile| profile.directory_name == directory_name)
    }

    /// Reads the profiles again: a deleted profile leaves `Local State` and the disk, and Default is listed.
    pub fn refresh(&self) {
        self.refresh_at(Self::now());
    }

    /// A new profile, named `name` when given, else the next free "Profile N".
    pub fn create_profile(&self, name: Option<String>) -> CoreProfile {
        self.create_at(name, Self::now())
    }

    /// Renames a profile everywhere OpenArc shows it; the folder keeps its name. `current_name` is the name
    /// the caller shows.
    pub fn rename_profile(&self, directory_name: String, current_name: String, name: String) -> bool {
        let trimmed = f::trim(&name).to_owned();
        if trimmed.is_empty() || self.profile(directory_name.clone()).is_none() {
            return false;
        }
        let mut names = self.names();
        let stored = Self::name(&names, &directory_name);
        if stored.as_deref().is_some_and(|stored| crate::sync::text::same(stored, &trimmed))
            && crate::sync::text::same(&current_name, &trimmed)
        {
            return false;
        }
        names.retain(|(key, _)| *key != directory_name);
        names.push((directory_name, trimmed));
        self.write_names(&names);
        self.refresh();
        true
    }

    /// Deletes a profile other than Default: its entry, its name and its folder. Whether anything was there.
    pub fn delete_profile(&self, directory_name: String) -> bool {
        if directory_name == DEFAULT_DIRECTORY || !is_profile_directory(&directory_name) {
            return false;
        }
        let mut local_state = self.local_state();
        let had_metadata = Self::remove_profiles(&mut local_state, &HashSet::from([directory_name.clone()]));
        self.write_local_state(local_state);
        let recorded = self.record_deleted_directory(&directory_name);
        let mut names = self.names();
        let count = names.len();
        names.retain(|(key, _)| *key != directory_name);
        if names.len() != count {
            self.write_names(&names);
        }
        let path = self.root.join(&directory_name);
        let had_directory = path.exists();
        if had_directory {
            let _ = fs::remove_dir_all(&path);
        }
        self.refresh();
        had_metadata || recorded || had_directory
    }
}

/// Check an existing file before opening a secondary profile for writing. The normal store
/// initializes an empty database and migrates older sessions, so it cannot itself identify
/// an unrelated SQLite file. Restore points, unlike a new database, must already be sessions.
pub fn check_profile_database(path: &Path, allow_empty: bool) -> Result<(), crate::store::CoreStoreError> {
    use crate::store::{CoreStoreError, migration_identifiers, session_rows::table_exists};
    use rusqlite::{Connection, OpenFlags};

    let invalid = || CoreStoreError::InvalidStoredData { reason: "not a supported session database".into() };
    let db = Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW)?;
    db.busy_timeout(std::time::Duration::ZERO)?;
    if allow_empty
        && !db.query_row("SELECT EXISTS(SELECT 1 FROM sqlite_master)", [], |row| row.get::<_, bool>(0))?
        && db.query_row("PRAGMA application_id", [], |row| row.get::<_, i64>(0))? == 0
        && db.query_row("PRAGMA user_version", [], |row| row.get::<_, i64>(0))? == 0
    {
        return Ok(());
    }
    for table in ["grdb_migrations", "browser_spaces", "browser_tabs", "browser_preferences"] {
        if !table_exists(&db, table)? {
            return Err(invalid());
        }
    }
    // A compatible older version has applied exactly a prefix of the known migrations.
    let mut statement = db.prepare("SELECT identifier FROM grdb_migrations")?;
    let mut applied =
        statement.query_map([], |row| row.get::<_, String>(0))?.collect::<rusqlite::Result<HashSet<_>>>()?;
    if applied.is_empty() {
        return Err(invalid());
    }
    for identifier in migration_identifiers().take(applied.len()) {
        if !applied.remove(identifier) {
            return Err(invalid());
        }
    }
    if !applied.is_empty() {
        return Err(invalid());
    }
    Ok(())
}

/// Profiles used by another profile's saved Spaces, including those with no open windows.
/// A profile's own Spaces go with it. Never create, migrate or wait on a session to check deletion.
/// If a session can't be inspected, protect all candidates until it can be read.
#[uniffi::export(name = "core_saved_space_profiles")]
pub fn saved_space_profiles(session_directory: String, directories: Vec<String>) -> Vec<String> {
    let mut used = HashSet::new();
    let root = PathBuf::from(session_directory);
    // SQLite's NOFOLLOW covers every component, including macOS's /var -> /private/var.
    // Resolve the trusted session root only. Profile subfolders and files must not be links.
    #[cfg(unix)]
    let root = match root.canonicalize() {
        Ok(path) => path,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Vec::new(),
        Err(_) => return directories,
    };
    for owner in std::iter::once(DEFAULT_DIRECTORY)
        .chain(directories.iter().map(String::as_str).filter(|name| *name != DEFAULT_DIRECTORY))
    {
        if !is_profile_directory(owner) || read_space_profiles(&root, owner, &mut used).is_none() {
            return directories;
        }
    }
    directories.into_iter().filter(|name| used.contains(name)).collect()
}

fn read_space_profiles(root: &Path, owner: &str, used: &mut HashSet<String>) -> Option<()> {
    use crate::store::session_rows::{has_column, table_exists};
    use rusqlite::{Connection, OpenFlags};

    let directory = if owner == DEFAULT_DIRECTORY {
        root.to_owned()
    } else {
        let directory = root.join(owner);
        match fs::symlink_metadata(&directory) {
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(()),
            Ok(meta) if meta.is_dir() => directory,
            _ => return None,
        }
    };
    let path = directory.join("OpenArc.sqlite");
    match fs::symlink_metadata(&path) {
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Some(()),
        Ok(meta) if meta.is_file() => {}
        _ => return None,
    }
    let db =
        Connection::open_with_flags(path, OpenFlags::SQLITE_OPEN_READ_ONLY | OpenFlags::SQLITE_OPEN_NOFOLLOW).ok()?;
    db.busy_timeout(std::time::Duration::ZERO).ok()?;
    if !table_exists(&db, "browser_spaces").ok()? {
        return None;
    }
    // Older sessions have Spaces but no per-Space profiles.
    if has_column(&db, "browser_spaces", "profile_directory").ok()? {
        let mut statement =
            db.prepare("SELECT DISTINCT profile_directory FROM browser_spaces WHERE profile_directory <> ?").ok()?;
        for name in statement.query_map([owner], |row| row.get::<_, String>(0)).ok()? {
            used.insert(name.ok()?);
        }
    }
    Some(())
}

/// The profiles Settings ▸ Profiles' Delete Unused Profiles takes, in `directories`' order: each but Default and the
/// window's own (`current`) that no Space or window uses (`used`, by directory name).
#[uniffi::export(name = "core_unused_profiles")]
pub fn unused_profiles(directories: Vec<String>, used: Vec<String>, current: String) -> Vec<String> {
    directories
        .into_iter()
        .filter(|directory| {
            is_profile_directory(directory)
                && directory != DEFAULT_DIRECTORY
                && *directory != current
                && !used.contains(directory)
        })
        .collect()
}

#[uniffi::export(name = "core_profile_display_name")]
pub fn profile_display_name(directory_name: String, name: String) -> String {
    display_name(&directory_name, &name)
}

// MARK: - Backups

#[derive(Debug, thiserror::Error, uniffi::Error)]
pub enum CoreProfileBackupError {
    #[error("Profile directory does not exist: {path}")]
    MissingProfileDirectory { path: String },
    #[error("Unable to create a unique backup name in {path}")]
    NoUniqueName { path: String },
    #[error("{reason}")]
    Failed { reason: String },
}

impl From<std::io::Error> for CoreProfileBackupError {
    fn from(error: std::io::Error) -> Self {
        Self::Failed { reason: error.to_string() }
    }
}

impl From<zip::result::ZipError> for CoreProfileBackupError {
    fn from(error: zip::result::ZipError) -> Self {
        Self::Failed { reason: error.to_string() }
    }
}

/// A file name part: letters, marks, digits, `.`, `_` and `-`, others as `-`, without leading or trailing
/// dots and dashes.
pub fn backup_name_component(value: &str) -> String {
    use icu_properties::CodePointMapData;
    use icu_properties::props::GeneralCategory::*;
    let categories = CodePointMapData::<icu_properties::props::GeneralCategory>::new();
    let replaced: String = value
        .chars()
        .map(|character| {
            let allowed = "._-".contains(character)
                || matches!(
                    categories.get(character),
                    UppercaseLetter
                        | LowercaseLetter
                        | TitlecaseLetter
                        | ModifierLetter
                        | OtherLetter
                        | NonspacingMark
                        | SpacingMark
                        | EnclosingMark
                        | DecimalNumber
                        | LetterNumber
                        | OtherNumber
                );
            if allowed { character } else { '-' }
        })
        .collect();
    let trimmed = replaced.trim_matches(['.', '-']);
    if trimmed.is_empty() { "Profile".to_owned() } else { trimmed.to_owned() }
}

/// `yyyyMMdd-HHmmss` in UTC.
pub fn backup_timestamp(seconds_since_1970: f64) -> String {
    let iso = crate::sync::dates::format(seconds_since_1970);
    let digits: String = iso.chars().filter(char::is_ascii_digit).collect();
    format!("{}-{}", &digits[..8], &digits[8..14])
}

/// The manifest a backup carries, as `JSONEncoder` writes it.
pub fn backup_manifest(directory_name: &str, display_name: &str, created_at: f64, app_version: &str) -> String {
    let escape = |text: &str| serde_json::to_string(text).unwrap_or_default().replace('/', "\\/");
    format!(
        "{{\"profileDirectoryName\":{},\"profileDisplayName\":{},\"createdAt\":{},\"appVersion\":{}}}",
        escape(directory_name),
        escape(display_name),
        escape(&crate::sync::dates::format(created_at)),
        escape(app_version)
    )
}

fn add_tree(
    writer: &mut zip::ZipWriter<fs::File>,
    source: &Path,
    name: &str,
    options: zip::write::SimpleFileOptions,
) -> Result<(), CoreProfileBackupError> {
    let metadata = fs::symlink_metadata(source)?;
    #[cfg(unix)]
    let mode = std::os::unix::fs::PermissionsExt::mode(&metadata.permissions());
    #[cfg(not(unix))]
    let mode = 0o644;
    let options = options.unix_permissions(mode & 0o7777);
    if metadata.file_type().is_symlink() {
        let target = fs::read_link(source)?;
        writer.add_symlink(name, target.to_string_lossy(), options)?;
    } else if metadata.is_dir() {
        writer.add_directory(format!("{name}/"), options)?;
        let mut entries: Vec<_> = fs::read_dir(source)?.filter_map(Result::ok).collect();
        entries.sort_by_key(|entry| entry.file_name());
        for entry in entries {
            let child = entry.file_name().to_string_lossy().into_owned();
            add_tree(writer, &entry.path(), &format!("{name}/{child}"), options)?;
        }
    } else if metadata.is_file() {
        writer.start_file(name, options)?;
        let mut file = fs::File::open(source)?;
        let mut buffer = vec![0; 1 << 16];
        loop {
            let read = file.read(&mut buffer)?;
            if read == 0 {
                break;
            }
            writer.write_all(&buffer[..read])?;
        }
    }
    Ok(())
}

/// Zips a profile's folder with `Local State` and a manifest into `backups`, named after the folder and the
/// time. Returns the archive's path.
pub fn create_backup(
    root: &Path,
    backups: &Path,
    directory_name: &str,
    display_name: &str,
    app_version: &str,
    now: f64,
) -> Result<PathBuf, CoreProfileBackupError> {
    let profile = root.join(directory_name);
    if !profile.is_dir() {
        return Err(CoreProfileBackupError::MissingProfileDirectory { path: profile.to_string_lossy().into_owned() });
    }
    fs::create_dir_all(backups)?;
    let base = format!("{}-{}", backup_name_component(directory_name), backup_timestamp(now));
    let destination = std::iter::once(String::new())
        .chain((2..=999).map(|number| format!("-{number}")))
        .map(|suffix| backups.join(format!("{base}{suffix}.zip")))
        .find(|candidate| !candidate.exists())
        .ok_or_else(|| CoreProfileBackupError::NoUniqueName { path: backups.to_string_lossy().into_owned() })?;
    let mut partial = destination.as_os_str().to_owned();
    partial.push(".partial");
    let partial = PathBuf::from(partial);
    let result = (|| {
        let mut writer = zip::ZipWriter::new(fs::File::create(&partial)?);
        let options = zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)
            .large_file(true);
        let local_state = root.join(LOCAL_STATE);
        if local_state.exists() {
            add_tree(&mut writer, &local_state, LOCAL_STATE, options)?;
        }
        add_tree(&mut writer, &profile, directory_name, options)?;
        writer.start_file("manifest.json", options.unix_permissions(0o644))?;
        writer.write_all(backup_manifest(directory_name, display_name, now, app_version).as_bytes())?;
        writer.finish()?;
        fs::rename(&partial, &destination)?;
        Ok(destination.clone())
    })();
    if result.is_err() {
        let _ = fs::remove_file(&partial);
    }
    result
}

#[uniffi::export(name = "core_profile_create_backup")]
pub fn profile_create_backup(
    root: String,
    backups: String,
    directory_name: String,
    display_name: String,
    app_version: String,
    now: f64,
) -> Result<String, CoreProfileBackupError> {
    create_backup(Path::new(&root), Path::new(&backups), &directory_name, &display_name, &app_version, now)
        .map(|path| path.to_string_lossy().into_owned())
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use serde_json::{Value, json};

    use super::*;

    #[test]
    fn additional_profile_databases_accept_old_and_new_sessions_without_migrating_them() {
        use crate::store::{CoreSessionStore, migration_identifiers};

        let root = std::env::temp_dir().join(format!("openarc-session-check-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let path = root.canonicalize().unwrap().join("OpenArc.sqlite");
        assert!(check_profile_database(&path, true).is_err());
        assert!(!path.exists());
        fs::write(&path, []).unwrap();
        check_profile_database(&path, true).unwrap();
        assert!(check_profile_database(&path, false).is_err());
        for migration in migration_identifiers() {
            drop(CoreSessionStore::open_migrated(path.to_str().unwrap(), "Space 1", Some(migration)).unwrap());
            let bytes = fs::read(&path).unwrap();
            check_profile_database(&path, false).unwrap();
            assert_eq!(fs::read(&path).unwrap(), bytes);
        }
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute("INSERT INTO grdb_migrations VALUES ('future')", []).unwrap();
        assert!(check_profile_database(&path, true).is_err());
        db.execute("DELETE FROM grdb_migrations WHERE identifier IN ('future','addSpaceProfiles')", []).unwrap();
        assert!(check_profile_database(&path, true).is_err());
        drop(db);
        fs::remove_file(&path).unwrap();
        let db = rusqlite::Connection::open(&path).unwrap();
        db.execute_batch("CREATE TABLE unrelated (id TEXT)").unwrap();
        drop(db);
        let bytes = fs::read(&path).unwrap();
        assert!(check_profile_database(&path, true).is_err());
        assert_eq!(fs::read(&path).unwrap(), bytes);
        fs::remove_dir_all(&root).unwrap();
    }

    #[test]
    fn saved_spaces_protect_other_profiles_even_after_their_windows_close() {
        let root = std::env::temp_dir().join(format!("openarc-saved-spaces-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let names = ["Default", "Profile 1", "Profile 2", "Profile 3"].map(String::from);
        let saved = || saved_space_profiles(root.to_string_lossy().into_owned(), names.to_vec());
        let candidates = |current: &str| unused_profiles(names.to_vec(), saved(), current.to_owned());
        assert!(saved().is_empty());
        assert!(!root.join("OpenArc.sqlite").exists());

        let open_session = |dir: &Path| {
            let db = rusqlite::Connection::open(dir.join("OpenArc.sqlite")).unwrap();
            db.execute_batch("CREATE TABLE browser_spaces (id INTEGER PRIMARY KEY, profile_directory TEXT)").unwrap();
            db
        };
        let default = open_session(&root);
        let other_dir = root.join("Profile 1");
        fs::create_dir(&other_dir).unwrap();
        let other = open_session(&other_dir);
        other.execute("INSERT INTO browser_spaces (profile_directory) VALUES ('Profile 1'), (NULL)", []).unwrap();
        assert_eq!(candidates("Profile 2"), ["Profile 1", "Profile 3"]);

        // Changes after showing the confirmation are visible to its second check.
        default.execute("INSERT INTO browser_spaces (profile_directory) VALUES ('Profile 1')", []).unwrap();
        assert_eq!(candidates("Profile 2"), ["Profile 3"]);
        other.execute("INSERT INTO browser_spaces (profile_directory) VALUES ('Profile 3')", []).unwrap();
        assert_eq!(candidates("Default"), ["Profile 2"]);
        assert!(candidates("Profile 2").is_empty());

        other.execute_batch("BEGIN EXCLUSIVE").unwrap();
        assert!(candidates("Default").is_empty());
        other.execute_batch("ROLLBACK").unwrap();
        assert_eq!(candidates("Default"), ["Profile 2"]);
        drop(other);
        fs::write(other_dir.join("OpenArc.sqlite"), b"unreadable session").unwrap();
        assert!(candidates("Default").is_empty());
        drop(default);
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn unused_profiles_leave_default_the_current_and_those_in_use() {
        let directories =
            ["Default", "Profile 1", "Profile 2", "Profile 3", "Profile 4", "Profile 5/other", r"Profile 6\other"]
                .map(String::from)
                .to_vec();
        let used = vec!["Profile 2".to_owned()];
        assert_eq!(unused_profiles(directories, used, "Profile 4".to_owned()), ["Profile 1", "Profile 3"]);
        assert!(unused_profiles(vec!["Default".to_owned()], Vec::new(), "Default".to_owned()).is_empty());
    }

    /// `Local State` with every `active_time` value replaced: Swift wrote its own clock's.
    fn without_times(text: &str) -> String {
        let key = "\"active_time\" : ";
        let mut output = String::new();
        let mut rest = text;
        while let Some(start) = rest.find(key) {
            output.push_str(&rest[..start + key.len()]);
            rest = &rest[start + key.len()..];
            let length = rest.find(|character: char| !"0123456789.e+-".contains(character)).unwrap_or(rest.len());
            output.push('T');
            rest = &rest[length..];
        }
        output.push_str(rest);
        output
    }

    fn state(store: &CoreProfileStore, root: &Path) -> Value {
        let read = |name: &str| fs::read_to_string(root.join(name)).ok();
        let mut directories: Vec<String> = fs::read_dir(root)
            .unwrap()
            .filter_map(Result::ok)
            .filter(|entry| entry.path().is_dir())
            .map(|entry| entry.file_name().to_string_lossy().into_owned())
            .collect();
        directories.sort();
        json!({
            "profiles": store.profiles().iter().map(|profile| json!({
                "dir": profile.directory_name, "name": profile.name,
                "display": display_name(&profile.directory_name, &profile.name),
            })).collect::<Vec<_>>(),
            "localState": read(LOCAL_STATE),
            "names": read(NAMES_FILE),
            "deleted": read(DELETED_FILE),
            "dirs": directories,
        })
    }

    #[test]
    fn generated_default_names_follow_the_app_language_without_hiding_renames() {
        let root = std::env::temp_dir().join(format!("openarc-profile-placeholder-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let store = CoreProfileStore { root: root.clone(), profiles: Mutex::new(Vec::new()) };
        let name = || store.profile(DEFAULT_DIRECTORY.to_owned()).unwrap().name;
        let mut entry = json!({"name": "Ваш Chromium"});
        let refresh = |entry: &Value| {
            store
                .write_local_state(json!({"profile": {"info_cache": {"Default": entry}}}).as_object().unwrap().clone());
            store.refresh();
            store.refresh();
        };
        refresh(&entry);
        assert_eq!(name(), "Ваш Chromium");
        entry["is_using_default_name"] = json!(false);
        refresh(&entry);
        assert_eq!(name(), "Ваш Chromium");
        entry["is_using_default_name"] = json!(true);
        refresh(&entry);
        assert_eq!(name(), DEFAULT_NAME);
        // Earlier versions filled in missing flags with true even for imported names.
        refresh(&json!({"name": "Работа", "is_using_default_name": true}));
        assert_eq!(name(), "Работа");
        refresh(&entry);
        assert!(store.rename_profile(DEFAULT_DIRECTORY.into(), name(), "Ваш Chromium".into()));
        store.refresh();
        assert_eq!(name(), "Ваш Chromium");
        fs::remove_dir_all(root).unwrap();
    }

    #[test]
    fn disk_only_profiles_follow_saved_profiles_in_a_stable_order() {
        let root = std::env::temp_dir().join(format!("openarc-profile-order-{}", std::process::id()));
        fs::create_dir(&root).unwrap();
        let mut folders = ["Profile 10", "Profile 2", "Profile B", "Profile Z", "Profile a", "Profile Я", "Profile ю"];
        for pass in 0..2 {
            let root = root.join(pass.to_string());
            fs::create_dir(&root).unwrap();
            for folder in folders {
                fs::create_dir(root.join(folder)).unwrap();
            }
            let store = CoreProfileStore { root: root.clone(), profiles: Mutex::new(Vec::new()) };
            let state = json!({"profile": {
                "profiles_order": ["Profile Я", "Default"],
                "info_cache": {"Profile B": {}}
            }});
            store.write_local_state(state.as_object().unwrap().clone());
            store.refresh();
            let names: Vec<_> = store.profiles().into_iter().map(|p| p.directory_name).collect();
            assert_eq!(
                names,
                ["Profile Я", "Default", "Profile B", "Profile 10", "Profile 2", "Profile Z", "Profile a", "Profile ю"]
            );
            folders.reverse();
        }
        fs::remove_dir_all(root).unwrap();
    }

    /// The profile lists and files the Swift store left after made-up changes
    /// (`tests/fixtures/profile-cases.json.gz`).
    #[test]
    fn changes_match_the_swift_store() {
        let path = crate::manifest_dir().join("tests/fixtures/profile-cases.json.gz");
        let mut text = String::new();
        flate2::read::GzDecoder::new(fs::File::open(path).unwrap()).read_to_string(&mut text).unwrap();
        let fixture: Value = serde_json::from_str(&text).unwrap();
        let scratch = std::env::temp_dir().join(format!("openarc-profiles-{}", std::process::id()));
        let mut failures = Vec::new();
        for (number, (case, steps)) in fixture["cases"]["cases"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"]["cases"].as_array().unwrap())
            .enumerate()
        {
            let root = scratch.join(format!("case-{number}"));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).unwrap();
            for (name, contents) in case["files"].as_object().unwrap() {
                fs::write(root.join(name), contents.as_str().unwrap()).unwrap();
            }
            for directory in case["dirs"].as_array().unwrap() {
                fs::create_dir_all(root.join(directory.as_str().unwrap())).unwrap();
            }
            let store = CoreProfileStore { root: root.clone(), profiles: Mutex::new(Vec::new()) };
            let now = 1_795_000_000.25;
            store.refresh_at(now);
            let mut got = vec![state(&store, &root)];
            for operation in case["ops"].as_array().unwrap() {
                let text = |key: &str| operation[key].as_str().unwrap_or_default().to_owned();
                let answer = match operation["op"].as_str().unwrap() {
                    "refresh" => {
                        store.refresh_at(now);
                        Value::Null
                    }
                    "create" => {
                        let profile = store.create_at(operation["name"].as_str().map(str::to_owned), now);
                        json!({"dir": profile.directory_name, "name": profile.name})
                    }
                    "rename" => json!(store.rename_profile(text("dir"), text("current"), text("name"))),
                    _ => json!(store.delete_profile(text("dir"))),
                };
                let mut step = state(&store, &root);
                step["answer"] = answer;
                got.push(step);
            }
            for (index, (mut left, right)) in got.into_iter().zip(steps.as_array().unwrap().iter().cloned()).enumerate()
            {
                let mut right = right;
                for value in [&mut left, &mut right] {
                    if let Some(text) = value["localState"].as_str() {
                        value["localState"] = json!(without_times(text));
                    }
                }
                if left != right {
                    failures.push(format!("case {number} step {index}: {left} != {right}"));
                }
            }
            let _ = fs::remove_dir_all(&root);
        }
        for (pair, want) in fixture["cases"]["displays"]
            .as_array()
            .unwrap()
            .iter()
            .zip(fixture["expected"]["displays"].as_array().unwrap())
        {
            let got = display_name(pair[0].as_str().unwrap(), pair[1].as_str().unwrap());
            if json!(got) != *want {
                failures.push(format!("display {pair}: {got} != {want}"));
            }
        }
        assert!(
            failures.is_empty(),
            "{} differences:\n{}",
            failures.len(),
            failures.iter().take(5).cloned().collect::<Vec<_>>().join("\n")
        );
    }
}
