//! The extensions a Chromium profile has installed, read from its preferences and the extensions' folders as
//! the app lists them: names in the manifest's locale, the icon closest to 128 pixels, and a side panel page.
//!
//! The preferences decode as `JSONDecoder` decodes the app's types: a value of the wrong type in any field the
//! app reads leaves the whole profile unread.

use std::cmp::Ordering;
use std::collections::{HashMap, HashSet};
use std::fs;
use std::path::{Path, PathBuf};

use serde_json::{Map, Value};

use crate::bytes::Bytes;
use crate::extensions::store::numeric_order;
use crate::sync::text::{canonical, has_prefix, has_suffix, order};

/// Chromium's location of component extensions, such as the Web Store app and the PDF viewer.
const COMPONENT_LOCATION: i64 = 5;
const SIDE_PANEL_PAGES: [&str; 4] = ["sidepanel.html", "side_panel.html", "sidebar.html", "panel.html"];

/// An extension's unpacked files and state, for WebKit pages to load.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreChromiumExtensionFiles {
    pub id: String,
    pub name: String,
    pub version: String,
    pub directory: String,
    pub is_enabled: bool,
    /// Chromium's Allow in Incognito.
    pub allows_incognito: bool,
}

/// An installed extension as the toolbar lists it.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreChromiumExtension {
    pub id: String,
    pub name: String,
    pub version: String,
    pub is_enabled: bool,
    pub icon: Option<Bytes>,
    pub side_panel_url: Option<String>,
}

// MARK: - Decoding

type Decoded<T> = Result<T, ()>;

/// `decodeIfPresent` of an optional field: missing or null is `None`, a value of the wrong type fails.
fn optional<'a, T>(
    object: &'a Map<String, Value>,
    key: &str,
    read: impl FnOnce(&'a Value) -> Decoded<T>,
) -> Decoded<Option<T>> {
    match object.get(key) {
        None | Some(Value::Null) => Ok(None),
        Some(value) => read(value).map(Some),
    }
}

fn object(value: &Value) -> Decoded<&Map<String, Value>> {
    value.as_object().ok_or(())
}

fn string(value: &Value) -> Decoded<String> {
    value.as_str().map(str::to_owned).ok_or(())
}

fn boolean(value: &Value) -> Decoded<bool> {
    value.as_bool().ok_or(())
}

fn integer(value: &Value) -> Decoded<i64> {
    crate::sync::json::integer(value).map_err(|_| ())
}

/// Sizes and paths; a single path counts as size 0, and a size that is no number too.
fn icon_set(value: &Value) -> Decoded<Vec<(i64, String)>> {
    if let Some(path) = value.as_str() {
        return Ok(vec![(0, path.to_owned())]);
    }
    let mut sizes: Vec<(i64, String)> = Vec::new();
    for (key, path) in object(value)? {
        let size = key.parse::<i64>().ok().filter(|_| is_swift_int(key)).unwrap_or(0);
        let path = string(path)?;
        match sizes.iter_mut().find(|(other, _)| *other == size) {
            Some(entry) => entry.1 = path,
            None => sizes.push((size, path)),
        }
    }
    Ok(sizes)
}

/// `Int(_:)` takes an optional sign and ASCII digits.
fn is_swift_int(text: &str) -> bool {
    let digits = text.strip_prefix(['+', '-']).unwrap_or(text);
    !digits.is_empty() && digits.bytes().all(|byte| byte.is_ascii_digit())
}

/// The icon closest to 128 pixels without going over, else the smallest.
fn preferred_icon(sizes: &[(i64, String)]) -> Option<String> {
    let mut sorted: Vec<&(i64, String)> = sizes.iter().collect();
    sorted.sort_by(
        |left, right| {
            if left.0 == right.0 { localized_standard_order(&left.1, &right.1) } else { right.0.cmp(&left.0) }
        },
    );
    sorted.iter().find(|(size, _)| *size <= 128).or(sorted.last()).map(|(_, path)| path.clone())
}

struct Manifest {
    name: Option<String>,
    short_name: Option<String>,
    version: Option<String>,
    current_locale: Option<String>,
    default_locale: Option<String>,
    icons: Option<Vec<(i64, String)>>,
    action_icons: [Option<Vec<(i64, String)>>; 3],
    side_panel_path: Option<String>,
    has_side_panel_permission: bool,
}

fn action_icon(manifest: &Map<String, Value>, key: &str) -> Decoded<Option<Vec<(i64, String)>>> {
    Ok(optional(manifest, key, |value| optional(object(value)?, "default_icon", icon_set))?.flatten())
}

/// Each entry a string or not: an entry of another type reads as no permission.
fn permissions(manifest: &Map<String, Value>, key: &str) -> Decoded<Vec<Option<String>>> {
    Ok(optional(manifest, key, |value| {
        value.as_array().ok_or(()).map(|items| items.iter().map(|item| item.as_str().map(str::to_owned)).collect())
    })?
    .unwrap_or_default())
}

fn manifest(value: &Value) -> Decoded<Manifest> {
    let manifest = object(value)?;
    let mut granted = permissions(manifest, "permissions")?;
    granted.extend(permissions(manifest, "optional_permissions")?);
    Ok(Manifest {
        name: optional(manifest, "name", string)?,
        short_name: optional(manifest, "short_name", string)?,
        version: optional(manifest, "version", string)?,
        current_locale: optional(manifest, "current_locale", string)?,
        default_locale: optional(manifest, "default_locale", string)?,
        icons: optional(manifest, "icons", icon_set)?,
        action_icons: [
            action_icon(manifest, "action")?,
            action_icon(manifest, "browser_action")?,
            action_icon(manifest, "page_action")?,
        ],
        side_panel_path: optional(manifest, "side_panel", |value| optional(object(value)?, "default_path", string))?
            .flatten(),
        has_side_panel_permission: granted.iter().flatten().any(|permission| permission == "sidePanel"),
    })
}

struct Entry {
    id: String,
    manifest: Option<Manifest>,
    path: Option<String>,
    version: Option<String>,
    incognito: Option<bool>,
    is_enabled: bool,
    is_user_visible: bool,
}

/// Disable reasons as Chromium has written them: a list, a map or a bit mask. Anything else counts as none.
fn has_no_disable_reasons(value: Option<&Value>) -> bool {
    match value {
        Some(Value::Array(reasons)) => {
            if reasons.iter().all(Value::is_string) || reasons.iter().all(|reason| integer(reason).is_ok()) {
                reasons.is_empty()
            } else {
                true
            }
        }
        Some(Value::Object(reasons)) if reasons.values().all(Value::is_boolean) => reasons.is_empty(),
        Some(value) => integer(value).map_or(true, |mask| mask == 0),
        None => true,
    }
}

fn entry(id: &str, value: &Value) -> Decoded<Entry> {
    let entry = object(value)?;
    let state = optional(entry, "state", integer)?;
    let location = optional(entry, "location", integer)?;
    let by_default = optional(entry, "was_installed_by_default", boolean)?;
    let by_oem = optional(entry, "was_installed_by_oem", boolean)?;
    let manifest = optional(entry, "manifest", manifest)?;
    let reasons = entry.get("disable_reasons").filter(|value| !value.is_null());
    Ok(Entry {
        id: id.to_owned(),
        is_user_visible: manifest.is_some()
            && by_default != Some(true)
            && by_oem != Some(true)
            && location != Some(COMPONENT_LOCATION),
        is_enabled: state != Some(0) && has_no_disable_reasons(reasons),
        manifest,
        path: optional(entry, "path", string)?,
        version: optional(entry, "version", string)?,
        incognito: optional(entry, "incognito", boolean)?,
    })
}

/// The extension entries of a preferences file, or `None` when it does not decode.
fn entries(data: &[u8]) -> Option<Vec<Entry>> {
    let value: Value = serde_json::from_slice(data).ok()?;
    let preferences = object(&value).ok()?;
    let settings = optional(preferences, "extensions", |value| optional(object(value)?, "settings", object)).ok()??;
    let settings = settings?;
    settings.iter().map(|(id, value)| entry(id, value)).collect::<Decoded<Vec<_>>>().ok()
}

// MARK: - Files

/// `localizedStandardCompare` for the names the app sorts: digits by value and letters without case.
/// Unlike Foundation, no locale's collation applies.
fn localized_standard_order(left: &str, right: &str) -> Ordering {
    numeric_order(&left.to_lowercase(), &right.to_lowercase()).then_with(|| numeric_order(left, right))
}

/// `URL.standardizedFileURL.path`: `.` and `..` resolved without following links.
fn standardized(path: &str) -> String {
    let absolute = path.starts_with('/');
    let mut parts: Vec<&str> = Vec::new();
    for part in path.split('/') {
        match part {
            "" | "." => {}
            ".." => {
                if parts.last().is_some_and(|last| *last != "..") {
                    parts.pop();
                } else if !absolute {
                    parts.push("..");
                }
            }
            part => parts.push(part),
        }
    }
    let joined = parts.join("/");
    if absolute { format!("/{joined}") } else { joined }
}

fn unique_existing_directories(paths: &[String]) -> Vec<PathBuf> {
    let mut seen = HashSet::new();
    let mut directories = Vec::new();
    for path in paths {
        let path = standardized(path);
        if seen.contains(&path) || !Path::new(&path).is_dir() {
            continue;
        }
        seen.insert(path.clone());
        directories.push(PathBuf::from(path));
    }
    directories
}

fn preferences(profile: &Path) -> Option<Vec<u8>> {
    ["Secure Preferences", "Preferences"]
        .iter()
        .map(|name| profile.join(name))
        .find_map(|path| if path.exists() { fs::read(path).ok() } else { None })
}

fn extension_directory(entry: &Entry, profile: &Path) -> PathBuf {
    if let Some(path) = entry.path.as_deref().filter(|path| !path.is_empty()) {
        if path.starts_with('/') {
            return PathBuf::from(path);
        }
        for base in [profile.join("Extensions"), profile.to_path_buf()] {
            let candidate = base.join(path);
            if candidate.exists() {
                return candidate;
            }
        }
    }
    let root = profile.join("Extensions").join(&entry.id);
    let Ok(listing) = fs::read_dir(&root) else { return root };
    let mut latest: Option<(String, PathBuf)> = None;
    for item in listing.flatten() {
        if !item.path().is_dir() {
            continue;
        }
        let name = item.file_name().to_string_lossy().into_owned();
        if latest.as_ref().is_none_or(|(best, _)| localized_standard_order(&name, best) == Ordering::Greater) {
            latest = Some((name, item.path()));
        }
    }
    latest.map_or(root, |(_, path)| path)
}

/// `"__MSG_key__"` in the extension's locale, else its default locale, else their languages; the value itself
/// when no messages file has the key.
fn localized(value: &str, manifest: &Manifest, directory: &Path) -> String {
    if !has_prefix(value, "__MSG_") || !has_suffix(value, "__") {
        return value.to_owned();
    }
    use unicode_segmentation::UnicodeSegmentation;
    let characters: Vec<&str> = value.graphemes(true).collect();
    if characters.len() < 8 {
        // Swift traps when the prefix and suffix overlap; nothing to look up.
        return value.to_owned();
    }
    let key = canonical(&characters[6..characters.len() - 2].concat()).into_owned();
    let language =
        |locale: &Option<String>| locale.as_deref().map(|locale| locale.split('_').next().unwrap_or("").to_owned());
    let candidates = [
        manifest.current_locale.clone(),
        manifest.default_locale.clone(),
        language(&manifest.current_locale),
        language(&manifest.default_locale),
    ];
    for locale in candidates.into_iter().flatten() {
        let path = directory.join("_locales").join(&locale).join("messages.json");
        let Some(messages) = fs::read(path).ok().and_then(|data| messages(&data)) else { continue };
        if let Some(message) = messages.get(&key).filter(|message| !message.is_empty()) {
            return message.clone();
        }
    }
    value.to_owned()
}

/// A messages file, as `[String: Message]` decodes it: every entry needs a string `message`.
fn messages(data: &[u8]) -> Option<HashMap<String, String>> {
    let value: Value = serde_json::from_slice(data).ok()?;
    object(&value)
        .ok()?
        .iter()
        .map(|(key, value)| Some((canonical(key).into_owned(), string(object(value).ok()?.get("message")?).ok()?)))
        .collect()
}

fn name(manifest: &Manifest, directory: &Path) -> Option<String> {
    let raw = manifest.name.as_deref().or(manifest.short_name.as_deref()).filter(|name| !name.is_empty())?;
    Some(localized(raw, manifest, directory))
}

fn icon(manifest: &Manifest, directory: &Path) -> Option<Bytes> {
    let sizes = manifest.icons.as_ref().or(manifest.action_icons.iter().flatten().next())?;
    fs::read(directory.join(preferred_icon(sizes)?)).ok().map(Bytes)
}

fn side_panel_url(manifest: &Manifest, id: &str, directory: &Path) -> Option<String> {
    if let Some(path) = &manifest.side_panel_path {
        return resource_url(id, path);
    }
    if !manifest.has_side_panel_permission {
        return None;
    }
    SIDE_PANEL_PAGES.iter().find(|page| directory.join(page).exists()).and_then(|page| resource_url(id, page))
}

/// `chrome-extension://<id>/<path>`, with the path's surrounding slashes dropped; `None` without either.
#[uniffi::export(name = "core_chromium_extension_resource_url")]
pub fn extension_resource_url(extension_id: String, path: String) -> Option<String> {
    resource_url(&extension_id, &path)
}

fn resource_url(id: &str, path: &str) -> Option<String> {
    let path = path.trim_matches('/');
    if id.is_empty() || path.is_empty() {
        return None;
    }
    let mut components = crate::web::components::UrlComponents::new();
    components.set_scheme("chrome-extension");
    components.set_host(Some(id));
    components.set_path(&format!("/{path}"));
    components.string()
}

/// The user's extensions in the first of the profiles that has any, with their folders under
/// `Extensions/<id>/<version>`, ordered by identity. Ones without a manifest on disk are left out.
#[uniffi::export(name = "core_chromium_installed_extension_files")]
pub fn installed_extension_files(profile_directories: Vec<String>) -> Vec<CoreChromiumExtensionFiles> {
    for profile in unique_existing_directories(&profile_directories) {
        let Some(entries) = preferences(&profile).and_then(|data| entries(&data)) else { continue };
        let mut files: Vec<CoreChromiumExtensionFiles> = entries
            .iter()
            .filter(|entry| entry.is_user_visible)
            .filter_map(|entry| {
                let manifest = entry.manifest.as_ref()?;
                let directory = extension_directory(entry, &profile);
                if !directory.join("manifest.json").exists() {
                    return None;
                }
                Some(CoreChromiumExtensionFiles {
                    id: entry.id.clone(),
                    name: name(manifest, &directory).unwrap_or_else(|| entry.id.clone()),
                    version: manifest.version.clone().or_else(|| entry.version.clone()).unwrap_or_default(),
                    directory: directory.to_string_lossy().into_owned(),
                    is_enabled: entry.is_enabled,
                    allows_incognito: entry.incognito == Some(true),
                })
            })
            .collect();
        if !files.is_empty() {
            files.sort_by(|left, right| order(&left.id, &right.id));
            return files;
        }
    }
    Vec::new()
}

/// The user's named extensions in the first of the profiles that has any, ordered by identity; the platform
/// orders them by name in the user's locale.
#[uniffi::export(name = "core_chromium_installed_extensions")]
pub fn installed_extensions(profile_directories: Vec<String>) -> Vec<CoreChromiumExtension> {
    for profile in unique_existing_directories(&profile_directories) {
        let Some(mut entries) = preferences(&profile).and_then(|data| entries(&data)) else { continue };
        entries.sort_by(|left, right| order(&left.id, &right.id));
        let extensions: Vec<CoreChromiumExtension> = entries
            .iter()
            .filter(|entry| entry.is_user_visible)
            .filter_map(|entry| {
                let manifest = entry.manifest.as_ref()?;
                let directory = extension_directory(entry, &profile);
                Some(CoreChromiumExtension {
                    id: entry.id.clone(),
                    name: name(manifest, &directory)?,
                    version: manifest.version.clone().or_else(|| entry.version.clone()).unwrap_or_default(),
                    is_enabled: entry.is_enabled,
                    icon: icon(manifest, &directory),
                    side_panel_url: side_panel_url(manifest, &entry.id, &directory),
                })
            })
            .collect();
        if !extensions.is_empty() {
            return extensions;
        }
    }
    Vec::new()
}

#[cfg(test)]
mod fixture_tests;
