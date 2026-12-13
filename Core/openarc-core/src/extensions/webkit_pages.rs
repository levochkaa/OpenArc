//! The extensions a profile's WebKit pages run, as the Mac app's `BrowserWebKitExtensionHost` loads them: the ones
//! Chromium installed in the profile, kept on or off as Chromium keeps them, and the Firefox add-ons added for WebKit
//! pages. The add-ons' records live in `<profile>/WebKit Extensions/extensions.json`, the Mac app's
//! `BrowserWebExtensionRecord`s as its `JSONEncoder` writes them (ISO 8601 dates, sorted keys), and their files in
//! `Installed/<folder>` beside it. Both interfaces read and write the same files.

use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value, json};

use super::chromium::installed_extension_files;
use super::manifest::manifest;
use crate::bytes::Bytes;

/// The library's folder in a profile.
const LIBRARY_FOLDER: &str = "WebKit Extensions";
const REGISTRY_FILE: &str = "extensions.json";
const SOURCE_CHROMIUM: &str = "chromiumProfile";
const SOURCE_FIREFOX: &str = "firefoxAddons";

/// An extension a profile's WebKit pages load, with what it is granted.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebKitPageExtension {
    /// Chromium's ID, or the add-on's gecko ID: the context's `uniqueIdentifier`.
    pub id: String,
    pub name: String,
    /// The unpacked folder.
    pub directory: String,
    /// The host of its `webkit-extension://` pages, which keeps its storage across launches.
    pub base_host: String,
    /// Allow in Incognito (Chromium's) or Allow in Private Browsing.
    pub allows_private: bool,
    pub granted_permissions: Vec<String>,
    /// `None`: every site it asks for; else only these hosts and their subdomains.
    pub sites: Option<Vec<String>>,
    pub granted_match_patterns: Vec<String>,
}

/// An add-on added for WebKit pages, for View ▸ Add-ons in WebKit Pages.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct WebKitPageAddon {
    pub id: String,
    pub name: String,
    pub version: String,
}

/// The folder of a profile's library: `<profile>/WebKit Extensions`.
pub fn library_root(profile: &Path) -> PathBuf {
    profile.join(LIBRARY_FOLDER)
}

/// The records of the profile's library, as stored; none when the file is missing or unreadable.
fn records(root: &Path) -> Vec<Value> {
    fs::read(root.join(REGISTRY_FILE))
        .ok()
        .and_then(|data| serde_json::from_slice::<Value>(&data).ok())
        .and_then(|value| value.as_array().cloned())
        .unwrap_or_default()
}

fn save_records(root: &Path, records: &[Value]) -> std::io::Result<()> {
    fs::create_dir_all(root)?;
    // `JSONEncoder` with `.prettyPrinted, .sortedKeys`: serde_json's maps keep their keys sorted.
    let data = serde_json::to_vec_pretty(records).map_err(std::io::Error::other)?;
    let partial = root.join(format!(".{REGISTRY_FILE}.partial"));
    fs::write(&partial, data)?;
    fs::rename(partial, root.join(REGISTRY_FILE))
}

fn text<'a>(record: &'a Value, key: &str) -> Option<&'a str> {
    record.get(key).and_then(Value::as_str)
}

fn strings(record: &Value, key: &str) -> Vec<String> {
    record
        .get(key)
        .and_then(Value::as_array)
        .into_iter()
        .flatten()
        .filter_map(Value::as_str)
        .map(str::to_owned)
        .collect()
}

/// `SiteAccess` as Swift's synthesized `Codable` writes it: `{"requested":{}}` or `{"sites":{"_0":[hosts]}}`.
fn sites(record: &Value) -> Option<Vec<String>> {
    let sites = record.get("siteAccess")?.get("sites")?;
    Some(
        sites
            .get("_0")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .map(str::to_owned)
            .collect(),
    )
}

/// The candidates of a Chromium profile folder, as `BrowserChromiumProfileDirectoryResolver` gives them.
fn profile_directories(profile: &Path) -> Vec<String> {
    [profile.to_path_buf(), profile.join("Default")].iter().map(|path| path.to_string_lossy().into_owned()).collect()
}

/// What the profile's WebKit pages load: its enabled add-ons, then Chromium's enabled extensions with the
/// permissions Chromium's prompt granted (the manifest's). Extensions WebKit cannot read fail when they load.
pub fn page_extensions(profile: &Path) -> Vec<WebKitPageExtension> {
    let root = library_root(profile);
    let installed = root.join("Installed");
    let mut extensions: Vec<WebKitPageExtension> = records(&root)
        .iter()
        .filter(|record| text(record, "source") != Some(SOURCE_CHROMIUM))
        .filter(|record| record.get("isEnabled").and_then(Value::as_bool).unwrap_or(true))
        .filter_map(|record| {
            let id = text(record, "id")?;
            let folder = text(record, "directory")?;
            let directory = if folder.starts_with('/') { PathBuf::from(folder) } else { installed.join(folder) };
            Some(WebKitPageExtension {
                id: id.to_owned(),
                name: text(record, "name").unwrap_or(id).to_owned(),
                directory: directory.to_string_lossy().into_owned(),
                base_host: text(record, "baseHost").unwrap_or(id).to_owned(),
                allows_private: record.get("allowsPrivateBrowsing").and_then(Value::as_bool).unwrap_or(false),
                granted_permissions: strings(record, "grantedPermissions"),
                sites: sites(record),
                granted_match_patterns: strings(record, "grantedMatchPatterns"),
            })
        })
        .collect();
    for files in installed_extension_files(profile_directories(profile)) {
        if !files.is_enabled || extensions.iter().any(|extension| extension.id == files.id) {
            continue;
        }
        let permissions = fs::read(Path::new(&files.directory).join("manifest.json"))
            .ok()
            .and_then(|data| manifest(Bytes::from(data)))
            .map(|manifest| manifest.permissions)
            .unwrap_or_default();
        extensions.push(WebKitPageExtension {
            base_host: files.id.clone(),
            id: files.id,
            name: files.name,
            directory: files.directory,
            allows_private: files.allows_incognito,
            granted_permissions: permissions,
            sites: None,
            granted_match_patterns: Vec::new(),
        });
    }
    extensions
}

/// The profile's Firefox add-ons for WebKit pages, in the records' order.
pub fn addons(profile: &Path) -> Vec<WebKitPageAddon> {
    records(&library_root(profile))
        .iter()
        .filter(|record| text(record, "source") == Some(SOURCE_FIREFOX))
        .filter_map(|record| {
            let id = text(record, "id")?;
            Some(WebKitPageAddon {
                id: id.to_owned(),
                name: text(record, "name").unwrap_or(id).to_owned(),
                version: text(record, "version").unwrap_or_default().to_owned(),
            })
        })
        .collect()
}

/// A new identity, as `UUID().uuidString` makes one.
fn new_uuid() -> String {
    let mut bytes = [0u8; 16];
    getrandom::fill(&mut bytes).unwrap_or_default();
    bytes[6] = bytes[6] & 0x0F | 0x40;
    bytes[8] = bytes[8] & 0x3F | 0x80;
    let hex: String = bytes.iter().map(|byte| format!("{byte:02X}")).collect();
    format!("{}-{}-{}-{}-{}", &hex[..8], &hex[8..12], &hex[12..16], &hex[16..20], &hex[20..])
}

/// Seconds since 1970 as `JSONEncoder.DateEncodingStrategy.iso8601` writes them: `2026-12-10T08:30:00Z`.
fn iso8601(seconds: i64) -> String {
    let (days, rest) = (seconds.div_euclid(86_400), seconds.rem_euclid(86_400));
    // Howard Hinnant's civil_from_days.
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let day = doy - (153 * mp + 2) / 5 + 1;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    format!("{year:04}-{month:02}-{day:02}T{:02}:{:02}:{:02}Z", rest / 3600, rest % 3600 / 60, rest % 60)
}

/// An add-on unpacked into the library's `Staging` folder, waiting for the prompt.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct StagedAddon {
    pub staging: PathBuf,
    /// The AMO slug it came from, which updates look it up by.
    pub store_identifier: String,
    /// The add-on's own gecko ID, else AMO's.
    pub id: String,
    pub name: String,
    pub version: String,
    /// What the prompt lists: from the manifest's permissions and match patterns.
    pub permission_lines: Vec<String>,
    pub unsupported_features: Vec<String>,
    /// Permissions granted on Add: those the manifest requires.
    pub permissions: Vec<String>,
}

/// Why an add-on cannot be added.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AddonError {
    AlreadyInstalled(String),
    NoManifest,
    Unreadable(String),
}

impl std::fmt::Display for AddonError {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            // The Mac app's `BrowserWebExtensionLibraryError` words.
            Self::AlreadyInstalled(name) => write!(formatter, "{name} is already installed."),
            Self::NoManifest => write!(formatter, "The package has no manifest."),
            Self::Unreadable(reason) => write!(formatter, "The extension cannot run here: {reason}"),
        }
    }
}

/// Checks a downloaded `.xpi` against AMO's `sha256:<hex>` of it.
pub fn check_addon_archive(archive: &[u8], hash: &str) -> Result<(), String> {
    use sha2::{Digest, Sha256};
    super::package::verify_checksum(Bytes::from(Sha256::digest(archive).to_vec()), hash.to_owned())
        .map_err(|error| error.to_string())
}

/// Unpacks a checked `.xpi` into `Staging/<uuid>` of the profile's library and reads its manifest; entries that
/// would land outside the folder are refused, as ZIPFoundation refuses them. `amo_guid` and `slug` are AMO's.
pub fn stage_addon(profile: &Path, archive: &[u8], amo_guid: &str, slug: &str) -> Result<StagedAddon, AddonError> {
    stage(profile, archive, amo_guid, slug, None)
}

/// Unpacks a newer version of the installed add-on `updating`, as [`stage_addon`] does: only that add-on's own
/// record may already have its ID.
pub fn stage_addon_update(
    profile: &Path,
    archive: &[u8],
    amo_guid: &str,
    slug: &str,
    updating: &str,
) -> Result<StagedAddon, AddonError> {
    stage(profile, archive, amo_guid, slug, Some(updating))
}

fn stage(
    profile: &Path,
    archive: &[u8],
    amo_guid: &str,
    slug: &str,
    updating: Option<&str>,
) -> Result<StagedAddon, AddonError> {
    let root = library_root(profile);
    let existing = records(&root);
    let known = |id: &str| {
        let other = |record: &&Value| updating.is_none_or(|updating| text(record, "id") != Some(updating));
        existing.iter().filter(other).find(|record| {
            text(record, "id") == Some(id)
                || (text(record, "source") == Some(SOURCE_FIREFOX) && text(record, "storeIdentifier") == Some(slug))
        })
    };
    if let Some(record) = known(amo_guid) {
        return Err(AddonError::AlreadyInstalled(text(record, "name").unwrap_or(amo_guid).to_owned()));
    }
    let staging = root.join("Staging").join(new_uuid());
    let unreadable = |error: &dyn std::fmt::Display| AddonError::Unreadable(error.to_string());
    let unpack = || -> Result<(), AddonError> {
        fs::create_dir_all(&staging).map_err(|error| unreadable(&error))?;
        let mut zip = zip::ZipArchive::new(std::io::Cursor::new(archive)).map_err(|error| unreadable(&error))?;
        for index in 0..zip.len() {
            let mut entry = zip.by_index(index).map_err(|error| unreadable(&error))?;
            let Some(relative) = entry.enclosed_name() else {
                return Err(AddonError::Unreadable("an entry points outside the add-on".to_owned()));
            };
            if entry.is_symlink() {
                return Err(AddonError::Unreadable("an entry is a symbolic link".to_owned()));
            }
            let path = staging.join(relative);
            if entry.is_dir() {
                fs::create_dir_all(&path).map_err(|error| unreadable(&error))?;
                continue;
            }
            if let Some(parent) = path.parent() {
                fs::create_dir_all(parent).map_err(|error| unreadable(&error))?;
            }
            let mut data = Vec::new();
            entry.read_to_end(&mut data).map_err(|error| unreadable(&error))?;
            fs::write(&path, data).map_err(|error| unreadable(&error))?;
        }
        Ok(())
    };
    let staged = unpack().and_then(|()| {
        let data = fs::read(staging.join("manifest.json")).map_err(|_| AddonError::NoManifest)?;
        let manifest = manifest(Bytes::from(data)).ok_or_else(|| AddonError::Unreadable("manifest.json".to_owned()))?;
        let id = manifest.gecko_id.clone().unwrap_or_else(|| amo_guid.to_owned());
        if let Some(record) = known(&id) {
            return Err(AddonError::AlreadyInstalled(text(record, "name").unwrap_or(&id).to_owned()));
        }
        Ok(StagedAddon {
            staging: staging.clone(),
            store_identifier: slug.to_owned(),
            name: manifest.name.clone().unwrap_or_else(|| id.clone()),
            version: manifest.version.clone().unwrap_or_default(),
            id,
            permission_lines: super::manifest::permission_lines(
                manifest.permissions.clone(),
                manifest.match_patterns.clone(),
            ),
            unsupported_features: manifest.unsupported_features.clone(),
            permissions: manifest.permissions,
        })
    });
    if staged.is_err() {
        fs::remove_dir_all(&staging).ok();
    }
    staged
}

/// Cancel in the prompt: the staged files go.
pub fn discard_addon(staged: &StagedAddon) {
    fs::remove_dir_all(&staged.staging).ok();
}

/// Add in the prompt: the files move to `Installed/<uuid>` and the record joins the library, granted the
/// permissions the add-on requires, as the Mac app's `commit` saves it.
pub fn commit_addon(profile: &Path, staged: &StagedAddon, now: i64) -> std::io::Result<()> {
    let root = library_root(profile);
    let installed = root.join("Installed");
    fs::create_dir_all(&installed)?;
    let folder = new_uuid();
    fs::rename(&staged.staging, installed.join(&folder))?;
    let mut permissions = staged.permissions.clone();
    permissions.sort();
    permissions.dedup();
    let date = iso8601(now);
    let record = json!({
        "allowsPrivateBrowsing": false,
        "baseHost": new_uuid().to_lowercase(),
        "directory": folder,
        "grantedMatchPatterns": [],
        "grantedPermissions": permissions,
        "id": staged.id,
        "installedAt": date,
        "isEnabled": true,
        "lastUpdateCheck": date,
        "name": staged.name,
        "siteAccess": { "requested": {} },
        "source": SOURCE_FIREFOX,
        "storeIdentifier": staged.store_identifier,
        "unsupportedFeatures": staged.unsupported_features,
        "version": staged.version,
    });
    let mut all = records(&root);
    all.retain(|existing| text(existing, "id") != Some(staged.id.as_str()));
    all.push(record);
    save_records(&root, &all)
}

/// An add-on whose update check is due: its ID, its AMO slug and the version installed.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct AddonUpdateCheck {
    pub id: String,
    pub slug: String,
    pub version: String,
}

/// The profile's add-ons whose daily update check is due at `now` (seconds since 1970), as the Mac app's
/// `checkForUpdates` picks them: never checked, checked `interval` seconds ago or more, or in the future.
pub fn addons_due_for_update(profile: &Path, now: f64, interval: f64) -> Vec<AddonUpdateCheck> {
    records(&library_root(profile))
        .iter()
        .filter(|record| text(record, "source") == Some(SOURCE_FIREFOX))
        .filter(|record| {
            let last = text(record, "lastUpdateCheck").and_then(crate::sync::dates::parse);
            super::store::update_is_due(last, now, interval)
        })
        .filter_map(|record| {
            Some(AddonUpdateCheck {
                id: text(record, "id")?.to_owned(),
                slug: text(record, "storeIdentifier")?.to_owned(),
                version: text(record, "version").unwrap_or_default().to_owned(),
            })
        })
        .collect()
}

/// Notes that the add-ons `ids` were checked at `now`, as the Mac app sets `lastUpdateCheck` after a check.
pub fn mark_addons_checked(profile: &Path, ids: &[String], now: i64) -> std::io::Result<()> {
    let root = library_root(profile);
    let mut all = records(&root);
    let date = iso8601(now);
    for record in &mut all {
        if text(record, "id").is_some_and(|id| ids.iter().any(|checked| checked == id))
            && let Some(object) = record.as_object_mut()
        {
            object.insert("lastUpdateCheck".to_owned(), Value::String(date.clone()));
        }
    }
    save_records(&root, &all)
}

/// A staged update takes its add-on's place: the files go to a new `Installed/<uuid>` folder (so a loaded page
/// reloads it), and the record keeps its grants and settings with the new name, version and unsupported features,
/// as the Mac app's `commit` keeps an existing record. Returns the folder the old files were in, to remove once
/// pages have let go of them.
pub fn commit_addon_update(profile: &Path, staged: &StagedAddon, now: i64) -> std::io::Result<Option<PathBuf>> {
    let root = library_root(profile);
    let mut all = records(&root);
    let Some(record) = all.iter_mut().find(|record| text(record, "id") == Some(staged.id.as_str())) else {
        return Err(std::io::Error::new(std::io::ErrorKind::NotFound, "The add-on is no longer installed."));
    };
    let installed = root.join("Installed");
    fs::create_dir_all(&installed)?;
    let folder = new_uuid();
    fs::rename(&staged.staging, installed.join(&folder))?;
    let old = text(record, "directory")
        .map(|folder| if folder.starts_with('/') { PathBuf::from(folder) } else { installed.join(folder) });
    if let Some(object) = record.as_object_mut() {
        object.insert("directory".to_owned(), Value::String(folder));
        object.insert("name".to_owned(), Value::String(staged.name.clone()));
        object.insert("version".to_owned(), Value::String(staged.version.clone()));
        object.insert("unsupportedFeatures".to_owned(), json!(staged.unsupported_features));
        object.insert("lastUpdateCheck".to_owned(), Value::String(iso8601(now)));
    }
    save_records(&root, &all)?;
    Ok(old)
}

/// Removes an add-on: its record and its files. Its WebKit storage is the platform's to clear. Returns whether it
/// was there.
pub fn remove_addon(profile: &Path, id: &str) -> bool {
    let root = library_root(profile);
    let mut all = records(&root);
    let Some(index) = all.iter().position(|record| text(record, "id") == Some(id)) else { return false };
    let record = all.remove(index);
    if save_records(&root, &all).is_err() {
        return false;
    }
    if text(&record, "source") != Some(SOURCE_CHROMIUM)
        && let Some(folder) = text(&record, "directory")
    {
        let directory =
            if folder.starts_with('/') { PathBuf::from(folder) } else { root.join("Installed").join(folder) };
        fs::remove_dir_all(directory).ok();
    }
    true
}

/// The extensions as the WebKit layer takes them: a JSON array of objects with `id`, `name`, `directory`,
/// `baseHost`, `allowsPrivate`, `grantedPermissions`, `sites` (null for every requested site) and
/// `grantedMatchPatterns`.
pub fn page_extensions_json(extensions: &[WebKitPageExtension]) -> String {
    Value::Array(
        extensions
            .iter()
            .map(|extension| {
                let mut object = Map::new();
                object.insert("id".into(), extension.id.clone().into());
                object.insert("name".into(), extension.name.clone().into());
                object.insert("directory".into(), extension.directory.clone().into());
                object.insert("baseHost".into(), extension.base_host.clone().into());
                object.insert("allowsPrivate".into(), extension.allows_private.into());
                object.insert("grantedPermissions".into(), extension.granted_permissions.clone().into());
                object.insert("sites".into(), extension.sites.clone().map_or(Value::Null, Value::from));
                object.insert("grantedMatchPatterns".into(), extension.granted_match_patterns.clone().into());
                Value::Object(object)
            })
            .collect(),
    )
    .to_string()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn temporary(name: &str) -> PathBuf {
        let path = std::env::temp_dir().join(format!("openarc-webkit-pages-{name}-{}", new_uuid()));
        fs::create_dir_all(&path).unwrap();
        path
    }

    fn xpi(manifest: &str) -> Vec<u8> {
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        let options = zip::write::SimpleFileOptions::default();
        writer.start_file("manifest.json", options).unwrap();
        std::io::Write::write_all(&mut writer, manifest.as_bytes()).unwrap();
        writer.start_file("background.js", options).unwrap();
        writer.finish().unwrap().into_inner()
    }

    #[test]
    fn archives_match_amos_checksum() {
        let hash = "sha256:2c26b46b68ffc68ff99b453c1d30413413422d706483bfa0f98a5e886266e7ae";
        assert_eq!(check_addon_archive(b"foo", hash), Ok(()));
        assert!(check_addon_archive(b"bar", hash).is_err());
        assert!(check_addon_archive(b"foo", "md5:acbd18db4cc2f85cedef654fccc4a4d8").is_err());
    }

    #[test]
    fn dates_read_as_the_mac_app_writes_them() {
        assert_eq!(iso8601(0), "1970-01-01T00:00:00Z");
        assert_eq!(iso8601(1_796_895_000), "2026-12-10T09:30:00Z");
        assert_eq!(iso8601(951_782_400), "2000-02-29T00:00:00Z");
    }

    #[test]
    fn records_of_the_mac_app_load_with_their_grants() {
        let profile = temporary("records");
        let root = library_root(&profile);
        fs::create_dir_all(&root).unwrap();
        fs::write(
            root.join(REGISTRY_FILE),
            r#"[{"id":"addon@example","source":"firefoxAddons","storeIdentifier":"addon","name":"Addon",
                "version":"1.0","directory":"ABC","baseHost":"abc","isEnabled":true,"allowsPrivateBrowsing":true,
                "siteAccess":{"sites":{"_0":["example.com"]}},"grantedPermissions":["storage"],
                "grantedMatchPatterns":["*://a.test/*"],"unsupportedFeatures":[],"installedAt":"2026-12-10T10:00:00Z"},
               {"id":"off@example","source":"firefoxAddons","storeIdentifier":"off","name":"Off","version":"1",
                "directory":"DEF","baseHost":"def","isEnabled":false,"allowsPrivateBrowsing":false,
                "siteAccess":{"requested":{}},"grantedPermissions":[],"grantedMatchPatterns":[],
                "unsupportedFeatures":[],"installedAt":"2026-12-10T10:00:00Z"},
               {"id":"abcdefghijklmnopabcdefghijklmnop","source":"chromiumProfile","storeIdentifier":"x","name":"Gone",
                "version":"1","directory":"/nowhere","baseHost":"x","isEnabled":true,"allowsPrivateBrowsing":false,
                "siteAccess":{"requested":{}},"grantedPermissions":[],"grantedMatchPatterns":[],
                "unsupportedFeatures":[],"installedAt":"2026-12-10T10:00:00Z"}]"#,
        )
        .unwrap();
        let extensions = page_extensions(&profile);
        assert_eq!(extensions.len(), 1);
        let addon = &extensions[0];
        assert_eq!(addon.id, "addon@example");
        assert_eq!(addon.directory, root.join("Installed").join("ABC").to_string_lossy());
        assert_eq!(addon.base_host, "abc");
        assert!(addon.allows_private);
        assert_eq!(addon.sites.as_deref(), Some(&["example.com".to_owned()][..]));
        assert_eq!(addon.granted_match_patterns, ["*://a.test/*"]);
        assert_eq!(addons(&profile).len(), 2);
        let json: Value = serde_json::from_str(&page_extensions_json(&extensions)).unwrap();
        assert_eq!(json[0]["directory"], addon.directory);
        assert_eq!(json[0]["sites"][0], "example.com");
        fs::remove_dir_all(profile).ok();
    }

    #[test]
    fn an_addon_stages_commits_and_goes_as_the_mac_app_keeps_it() {
        let profile = temporary("install");
        let archive =
            xpi(r#"{"manifest_version":2,"name":"Dark","version":"4.9","permissions":["storage","<all_urls>"],
                "browser_specific_settings":{"gecko":{"id":"dark@example"}}}"#);
        let staged = stage_addon(&profile, &archive, "{amo-guid}", "dark").unwrap();
        assert_eq!(staged.id, "dark@example");
        assert_eq!(staged.name, "Dark");
        assert!(staged.staging.join("manifest.json").exists());
        assert!(!staged.permission_lines.is_empty());
        commit_addon(&profile, &staged, 1_796_895_000).unwrap();
        assert!(!staged.staging.exists());
        let record = &records(&library_root(&profile))[0];
        assert_eq!(record["source"], "firefoxAddons");
        assert_eq!(record["siteAccess"], json!({ "requested": {} }));
        assert_eq!(record["installedAt"], "2026-12-10T09:30:00Z");
        let loaded = page_extensions(&profile);
        assert_eq!(loaded.len(), 1);
        assert!(Path::new(&loaded[0].directory).join("background.js").exists());
        assert_eq!(
            stage_addon(&profile, &archive, "{amo-guid}", "dark"),
            Err(AddonError::AlreadyInstalled("Dark".to_owned()))
        );
        assert!(remove_addon(&profile, "dark@example"));
        assert!(!Path::new(&loaded[0].directory).exists());
        assert!(page_extensions(&profile).is_empty());
        fs::remove_dir_all(profile).ok();
    }

    #[test]
    fn an_update_takes_a_new_folder_and_keeps_the_grants() {
        let profile = temporary("update");
        let manifest = |version: &str| {
            format!(
                r#"{{"manifest_version":2,"name":"Dark","version":"{version}","permissions":["storage"],
                    "browser_specific_settings":{{"gecko":{{"id":"dark@example"}}}}}}"#
            )
        };
        let staged = stage_addon(&profile, &xpi(&manifest("4.9")), "{amo-guid}", "dark").unwrap();
        commit_addon(&profile, &staged, 1_796_895_000).unwrap();
        let day = 86_400.;
        assert!(addons_due_for_update(&profile, 1_796_895_000. + 3600., day).is_empty());
        let due = addons_due_for_update(&profile, 1_796_895_000. + day, day);
        assert_eq!(due, [AddonUpdateCheck { id: "dark@example".into(), slug: "dark".into(), version: "4.9".into() }]);
        mark_addons_checked(&profile, &["dark@example".to_owned()], 1_796_895_000 + 86_400).unwrap();
        assert!(addons_due_for_update(&profile, 1_796_895_000. + day + 60., day).is_empty());
        let before = page_extensions(&profile)[0].clone();
        let newer = stage_addon_update(&profile, &xpi(&manifest("5.0")), "{amo-guid}", "dark", "dark@example").unwrap();
        let old = commit_addon_update(&profile, &newer, 1_796_895_000 + 2 * 86_400).unwrap();
        assert_eq!(old.as_deref(), Some(Path::new(&before.directory)));
        let after = page_extensions(&profile)[0].clone();
        assert_ne!(after.directory, before.directory);
        assert_eq!((after.base_host, after.granted_permissions), (before.base_host, before.granted_permissions));
        assert_eq!(addons(&profile)[0].version, "5.0");
        assert_eq!(records(&library_root(&profile))[0]["lastUpdateCheck"], "2026-12-12T09:30:00Z");
        fs::remove_dir_all(profile).ok();
    }

    #[test]
    fn an_archive_without_a_manifest_leaves_nothing() {
        let profile = temporary("empty");
        let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        writer.start_file("readme.txt", zip::write::SimpleFileOptions::default()).unwrap();
        let archive = writer.finish().unwrap().into_inner();
        assert_eq!(stage_addon(&profile, &archive, "x", "x"), Err(AddonError::NoManifest));
        assert_eq!(fs::read_dir(library_root(&profile).join("Staging")).unwrap().count(), 0);
        fs::remove_dir_all(profile).ok();
    }
}
