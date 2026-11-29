//! What the install prompt and Settings read from an extension's manifest before the engine loads it, the
//! prompt's permission lines, and the rewrites that let a background run where the engine cannot run it as
//! written. Manifests are JSON as Foundation reads it, with Chrome's `//` and `/* */` comments.

use icu_properties::CodePointMapData;
use icu_properties::props::NumericType;
use serde_json::Value;

use crate::bytes::Bytes;
use crate::extensions::store::numeric_order;
use crate::import::foundation::{Object, array, characters, list, object, parse_json, string};
use crate::sync::text::{canonical, contains, has_prefix, has_suffix, same};

/// Permissions the engine's extension support implements.
const SUPPORTED_PERMISSIONS: [&str; 16] = [
    "activeTab",
    "alarms",
    "clipboardWrite",
    "contextMenus",
    "cookies",
    "declarativeNetRequest",
    "declarativeNetRequestFeedback",
    "declarativeNetRequestWithHostAccess",
    "menus",
    "nativeMessaging",
    "scripting",
    "storage",
    "tabs",
    "unlimitedStorage",
    "webNavigation",
    "webRequest",
];

/// Manifest keys the engine ignores, most of them Firefox's own, sorted by key.
const UNSUPPORTED_KEYS: [(&str, &str); 10] = [
    ("chrome_settings_overrides", "Search engine and home page settings"),
    ("chrome_url_overrides", "Replacement pages"),
    ("devtools_page", "Developer tools panel"),
    ("omnibox", "Address bar keyword"),
    ("protocol_handlers", "Protocol handlers"),
    ("side_panel", "Side panel"),
    ("sidebar_action", "Sidebar"),
    ("theme", "Browser theme"),
    ("theme_experiment", "Browser theme"),
    ("user_scripts", "User scripts"),
];

/// Names for permissions the engine lacks, for the prompt's list of what will not work.
const UNSUPPORTED_PERMISSIONS: &[(&str, &str)] = &[
    ("contextualIdentities", "Containers"),
    ("proxy", "Proxy settings"),
    ("webRequestBlocking", "Blocking network requests"),
    ("webRequestFilterResponse", "Rewriting network responses"),
    ("dns", "DNS lookups"),
    ("find", "Find on page"),
    ("pkcs11", "Security devices"),
    ("privacy", "Privacy settings"),
    ("browserSettings", "Browser settings"),
    ("browsingData", "Clearing browsing data"),
    ("downloads", "Downloads"),
    ("downloads.open", "Opening downloads"),
    ("history", "Browsing history"),
    ("bookmarks", "Bookmarks"),
    ("notifications", "Notifications"),
    ("identity", "Sign-in through the browser"),
    ("idle", "Idle detection"),
    ("sessions", "Recently closed tabs"),
    ("topSites", "Top sites"),
    ("management", "Managing other extensions"),
    ("offscreen", "Offscreen documents"),
    ("webRequestAuthProvider", "Answering sign-in prompts"),
    ("sidePanel", "Side panel"),
    ("tabGroups", "Tab groups"),
    ("tabHide", "Hiding tabs"),
    ("theme", "Browser theme"),
    ("search", "Search engines"),
    ("geolocation", "Location"),
    ("clipboardRead", "Reading the clipboard"),
    ("background", "Running in the background"),
    ("debugger", "Debugger"),
    ("webAuthenticationProxy", "Passkey proxy"),
    ("declarativeContent", "Page-dependent actions"),
    ("contentSettings", "Site settings"),
    ("fontSettings", "Font settings"),
    ("gcm", "Push messages"),
    ("system.cpu", "System information"),
    ("system.display", "System information"),
    ("system.memory", "System information"),
    ("system.storage", "System information"),
    ("ttsEngine", "Speech engine"),
    ("tts", "Speech"),
    ("power", "Power management"),
    ("printerProvider", "Printers"),
    ("loginState", "Sign-in state"),
    ("userScripts", "User scripts"),
    ("menus.overrideContext", "Replacing the page menu"),
    ("captivePortal", "Captive portal detection"),
    ("geckoProfiler", "Profiler"),
];

/// The file the page-hosted background loads before an extension's service worker script.
pub const SERVICE_WORKER_SHIM_NAME: &str = "__openarc_service_worker.js";

/// What a service worker script expects of its global scope, for when it runs in a background page:
/// `importScripts` of files the manifest already loaded is a no-op, and others fail with a clear error.
/// `notifications` and `idle`, which the engine lacks and password managers subscribe to at startup, answer
/// as if nothing ever happens.
const SERVICE_WORKER_SHIM: &str = r"(() => {
  const event = () => ({ addListener() {}, removeListener() {}, hasListener: () => false });
  const done = (value) => (...args) => {
    const callback = args.find((arg) => typeof arg === 'function');
    if (callback) { setTimeout(() => callback(value), 0); return undefined; }
    return Promise.resolve(value);
  };
  for (const api of [globalThis.chrome, globalThis.browser]) {
    if (!api) continue;
    if (!api.notifications) {
      api.notifications = {
        create: done(''), update: done(false), clear: done(false), getAll: done({}),
        getPermissionLevel: done('denied'),
        onClicked: event(), onClosed: event(), onButtonClicked: event(), onShowSettings: event(),
      };
    }
    if (!api.idle) {
      api.idle = { queryState: done('active'), setDetectionInterval() {}, onStateChanged: event() };
    }
  }
})();
self.importScripts = (...urls) => {
  const loaded = new Set([...document.scripts].map((script) => script.src));
  const base = document.currentScript ? document.currentScript.src : location.href;
  for (const url of urls) {
    if (!loaded.has(new URL(url, base).href)) {
      throw new Error(`importScripts(${url}) is not available in this browser`);
    }
  }
};";

#[uniffi::export(name = "core_extension_service_worker_shim_name")]
pub fn service_worker_shim_name() -> String {
    SERVICE_WORKER_SHIM_NAME.to_owned()
}

#[uniffi::export(name = "core_extension_service_worker_shim")]
pub fn service_worker_shim() -> String {
    SERVICE_WORKER_SHIM.to_owned()
}

/// What the install prompt and Settings read from a manifest.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreExtensionManifest {
    pub name: Option<String>,
    pub version: Option<String>,
    pub manifest_version: i64,
    /// `browser_specific_settings.gecko.id`, or the older `applications.gecko.id`.
    pub gecko_id: Option<String>,
    pub permissions: Vec<String>,
    pub optional_permissions: Vec<String>,
    /// Host permissions and match patterns, from every place they can be.
    pub match_patterns: Vec<String>,
    /// Manifest keys present that the engine ignores.
    pub unsupported_keys: Vec<String>,
    /// Requested permissions, required or optional, that the engine lacks.
    pub unsupported_permissions: Vec<String>,
    /// What the prompt lists as not working, in plain words, without repeats.
    pub unsupported_features: Vec<String>,
}

// MARK: - Foundation values

/// `(value as? NSNumber)?.intValue`.
fn number_int(value: Option<&Value>) -> Option<i64> {
    match value? {
        Value::Bool(flag) => Some(i64::from(*flag)),
        #[allow(clippy::cast_possible_truncation, clippy::cast_possible_wrap)]
        Value::Number(number) => number
            .as_i64()
            .or_else(|| number.as_u64().map(|value| value as i64))
            .or_else(|| number.as_f64().map(|value| value as i64)),
        _ => None,
    }
}

/// `(value as? NSNumber)?.boolValue`.
fn number_bool(value: Option<&Value>) -> Option<bool> {
    match value? {
        Value::Bool(flag) => Some(*flag),
        Value::Number(number) => Some(number.as_f64().is_some_and(|value| value != 0.0)),
        _ => None,
    }
}

/// `value as? [String]`: an array of strings only.
fn strings(value: Option<&Value>) -> Option<Vec<&str>> {
    array(value)?.iter().map(Value::as_str).collect()
}

fn string_items(value: Option<&Value>) -> impl Iterator<Item = &str> {
    list(value).iter().filter_map(Value::as_str)
}

/// The text without its first character.
fn dropping_first(text: &str) -> String {
    characters(text).get(1..).unwrap_or_default().concat()
}

/// Keeps the first of canonically equal strings, as a Swift `Set` of seen strings does.
fn deduplicated<'a>(items: impl IntoIterator<Item = &'a str>) -> Vec<String> {
    let mut seen = std::collections::HashSet::new();
    items.into_iter().filter(|item| seen.insert(canonical(item).into_owned())).map(str::to_owned).collect()
}

// MARK: - Comments

/// Chrome accepts `//` and `/* */` comments in manifests; JSON does not. Text that is not UTF-8 stays as it
/// is. A line comment ends at a line feed or a carriage return and line feed.
#[uniffi::export(name = "core_extension_manifest_stripping_comments")]
pub fn stripping_comments(data: Bytes) -> Bytes {
    match stripped(&data) {
        Some(text) => Bytes(text.into_bytes()),
        None => data,
    }
}

fn stripped(data: &[u8]) -> Option<String> {
    // `String(data:encoding:)` drops a byte order mark.
    let text = std::str::from_utf8(data).ok()?;
    let text = text.strip_prefix('\u{FEFF}').unwrap_or(text);
    if !contains(text, "//") {
        return None;
    }
    let characters = characters(text);
    let mut output = String::with_capacity(text.len());
    let (mut in_string, mut escaped) = (false, false);
    let mut index = 0;
    while index < characters.len() {
        let character = characters[index];
        if in_string {
            output.push_str(character);
            if escaped {
                escaped = false;
            } else if character == "\\" {
                escaped = true;
            } else if character == "\"" {
                in_string = false;
            }
            index += 1;
            continue;
        }
        let next = characters.get(index + 1).copied();
        if character == "/" && next == Some("/") {
            while index < characters.len() && !matches!(characters[index], "\n" | "\r\n") {
                index += 1;
            }
            continue;
        }
        if character == "/" && next == Some("*") {
            index += 2;
            while index < characters.len() {
                if characters[index] == "*" && characters.get(index + 1) == Some(&"/") {
                    index += 2;
                    break;
                }
                index += 1;
            }
            continue;
        }
        if character == "\"" {
            in_string = true;
        }
        output.push_str(character);
        index += 1;
    }
    Some(output)
}

/// The manifest's top-level object, read as `JSONSerialization` reads it after its comments go. `Err` when
/// it is not JSON, `Ok(None)` when it is JSON but not an object.
fn manifest_object(data: &[u8]) -> Result<Option<Object>, ()> {
    let stripped = stripped(data);
    match parse_json(stripped.as_ref().map_or(data, |text| text.as_bytes())).ok_or(())? {
        Value::Object(json) => Ok(Some(json)),
        _ => Ok(None),
    }
}

// MARK: - The manifest

pub(crate) fn is_match_pattern(text: &str) -> bool {
    same(text, "<all_urls>") || contains(text, "://")
}

fn is_supported(permission: &str) -> bool {
    SUPPORTED_PERMISSIONS.iter().any(|supported| same(supported, permission))
}

fn gecko_id(json: &Object) -> Option<String> {
    ["browser_specific_settings", "applications"].iter().find_map(|key| {
        let gecko = object(object(json.get(*key))?.get("gecko"))?;
        string(gecko.get("id")).filter(|id| !id.is_empty()).map(str::to_owned)
    })
}

fn read(json: &Object) -> CoreExtensionManifest {
    let permissions: Vec<&str> = string_items(json.get("permissions")).collect();
    let optional: Vec<&str> = string_items(json.get("optional_permissions")).collect();
    let mut patterns: Vec<&str> = string_items(json.get("host_permissions")).collect();
    patterns.extend(permissions.iter().copied().filter(|permission| is_match_pattern(permission)));
    // `as? [[String: Any]]` takes the scripts only when every one is an object.
    let scripts: Option<Vec<&Object>> =
        array(json.get("content_scripts")).and_then(|scripts| scripts.iter().map(Value::as_object).collect());
    for script in scripts.unwrap_or_default() {
        patterns.extend(string_items(script.get("matches")));
    }
    let permissions: Vec<String> =
        permissions.into_iter().filter(|permission| !is_match_pattern(permission)).map(str::to_owned).collect();
    let optional_permissions: Vec<String> =
        optional.into_iter().filter(|permission| !is_match_pattern(permission)).map(str::to_owned).collect();
    let unsupported_keys: Vec<String> =
        UNSUPPORTED_KEYS.iter().filter(|(key, _)| json.contains_key(*key)).map(|(key, _)| (*key).to_owned()).collect();
    let unsupported_permissions = deduplicated(
        permissions
            .iter()
            .chain(&optional_permissions)
            .map(String::as_str)
            .filter(|permission| !is_supported(permission)),
    );
    let key_names = unsupported_keys
        .iter()
        .filter_map(|key| UNSUPPORTED_KEYS.iter().find(|(name, _)| name == key).map(|(_, text)| *text));
    let permission_names = unsupported_permissions.iter().map(|permission| {
        UNSUPPORTED_PERMISSIONS
            .iter()
            .find(|(name, _)| same(name, permission))
            .map_or(permission.as_str(), |(_, text)| text)
    });
    let unsupported_features = deduplicated(key_names.chain(permission_names));
    CoreExtensionManifest {
        name: string(json.get("name")).map(str::to_owned),
        version: string(json.get("version")).map(str::to_owned),
        manifest_version: number_int(json.get("manifest_version")).unwrap_or(2),
        gecko_id: gecko_id(json),
        permissions,
        optional_permissions,
        match_patterns: deduplicated(patterns),
        unsupported_keys,
        unsupported_permissions,
        unsupported_features,
    }
}

/// The manifest in `data`, or `None` when it is not a JSON object.
#[uniffi::export(name = "core_extension_manifest")]
pub fn manifest(data: Bytes) -> Option<CoreExtensionManifest> {
    manifest_object(&data).ok().flatten().as_ref().map(read)
}

// MARK: - Backgrounds

/// What becomes of a manifest's background where background pages must load on events and service workers
/// do not run.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreExtensionBackgroundPlan {
    /// The manifest is not JSON.
    Invalid,
    Unchanged,
    /// Write this manifest.
    Rewrite {
        manifest: Bytes,
    },
    /// An earlier install already runs the service worker as scripts: write this version's shim.
    RefreshShim,
    /// Read the service worker at this path in the extension, and the files beside it, for
    /// `core_extension_service_worker_scripts`.
    ServiceWorker {
        path: String,
    },
}

fn written(json: Object) -> Bytes {
    Bytes(serde_json::to_vec_pretty(&Value::Object(json)).unwrap_or_default())
}

/// A Manifest V2 background page stays loaded unless it says `"persistent": false`. Returns the manifest
/// with a background that loads on events, or `None` when it already does.
fn non_persistent(json: &Object) -> Option<Object> {
    let background = object(json.get("background"))?;
    if background.contains_key("service_worker") {
        return None;
    }
    let version = number_int(json.get("manifest_version")).unwrap_or(2);
    if !number_bool(background.get("persistent")).unwrap_or(version < 3) {
        return None;
    }
    let mut background = background.clone();
    background.insert("persistent".to_owned(), Value::Bool(false));
    let mut json = json.clone();
    json.insert("background".to_owned(), Value::Object(background));
    Some(json)
}

/// The manifest with a persistent background page made to load on events, or `None` when it has none.
#[uniffi::export(name = "core_extension_non_persistent_background")]
pub fn non_persistent_background(manifest: Bytes) -> Option<Bytes> {
    non_persistent(&manifest_object(&manifest).ok()??).map(written)
}

/// The step for a manifest's background: see `CoreExtensionBackgroundPlan`.
#[uniffi::export(name = "core_extension_background_plan")]
pub fn background_plan(manifest: Bytes) -> CoreExtensionBackgroundPlan {
    let json = match manifest_object(&manifest) {
        Err(()) => return CoreExtensionBackgroundPlan::Invalid,
        Ok(None) => return CoreExtensionBackgroundPlan::Unchanged,
        Ok(Some(json)) => json,
    };
    if let Some(adapted) = non_persistent(&json) {
        return CoreExtensionBackgroundPlan::Rewrite { manifest: written(adapted) };
    }
    let background = object(json.get("background"));
    let scripts = strings(background.and_then(|background| background.get("scripts")));
    if scripts.and_then(|scripts| scripts.first().copied()).is_some_and(|first| same(first, SERVICE_WORKER_SHIM_NAME)) {
        return CoreExtensionBackgroundPlan::RefreshShim;
    }
    match string(background.and_then(|background| background.get("service_worker"))) {
        Some(worker) => CoreExtensionBackgroundPlan::ServiceWorker { path: worker_path(worker) },
        None => CoreExtensionBackgroundPlan::Unchanged,
    }
}

fn worker_path(worker: &str) -> String {
    if has_prefix(worker, "/") { dropping_first(worker) } else { worker.to_owned() }
}

/// `NSString` path rules: runs of slashes are one, and a trailing slash goes unless it is the root.
fn standardized_slashes(path: &str) -> String {
    let mut output = String::with_capacity(path.len());
    for character in path.chars() {
        if !(character == '/' && output.ends_with('/')) {
            output.push(character);
        }
    }
    if output.len() > 1 && output.ends_with('/') {
        output.pop();
    }
    output
}

/// `(path as NSString).deletingLastPathComponent`.
pub(crate) fn deleting_last_path_component(path: &str) -> String {
    let path = standardized_slashes(path);
    match path.rfind('/') {
        _ if path == "/" => path,
        None => String::new(),
        Some(0) => "/".to_owned(),
        Some(index) => path[..index].to_owned(),
    }
}

/// `(path as NSString).lastPathComponent`.
pub(crate) fn last_path_component(path: &str) -> String {
    let path = standardized_slashes(path);
    match path.rfind('/') {
        Some(index) if path != "/" => path[index + 1..].to_owned(),
        _ => path,
    }
}

/// `(path as NSString).appendingPathComponent(component)`.
fn appending_path_component(path: &str, component: &str) -> String {
    if path.is_empty() { standardized_slashes(component) } else { standardized_slashes(&format!("{path}/{component}")) }
}

/// A path inside the extension with `.` and `..` resolved.
pub(crate) fn normalized_path(path: &str) -> String {
    let mut parts: Vec<String> = Vec::new();
    for part in split_characters(path, "/", usize::MAX, true) {
        match part.as_str() {
            "." => {}
            ".." => {
                parts.pop();
            }
            _ => parts.push(part),
        }
    }
    parts.join("/")
}

/// `split(separator:maxSplits:omittingEmptySubsequences:)` on a string's characters.
pub(crate) fn split_characters(text: &str, separator: &str, max_splits: usize, omitting_empty: bool) -> Vec<String> {
    let characters = characters(text);
    let mut result = Vec::new();
    let mut start = 0;
    let push = |result: &mut Vec<String>, start: usize, end: usize| {
        if start == end && omitting_empty {
            return false;
        }
        result.push(characters[start..end].concat());
        true
    };
    if max_splits == 0 || characters.is_empty() {
        push(&mut result, 0, characters.len());
        return result;
    }
    let mut index = 0;
    while index < characters.len() {
        if characters[index] == separator {
            let appended = push(&mut result, start, index);
            index += 1;
            start = index;
            if appended && result.len() == max_splits {
                break;
            }
            continue;
        }
        index += 1;
    }
    if start != characters.len() || !omitting_empty {
        result.push(characters[start..].concat());
    }
    result
}

/// `sorted(by:)` as Swift sorts fewer than 64 elements, by insertion, which an order that is not transitive
/// also gives the same answer to; longer lists sort stably.
pub(crate) fn swift_sorted<T>(mut items: Vec<T>, less: impl Fn(&T, &T) -> bool) -> Vec<T> {
    if items.len() >= 64 {
        items.sort_by(|left, right| {
            if less(left, right) {
                std::cmp::Ordering::Less
            } else if less(right, left) {
                std::cmp::Ordering::Greater
            } else {
                std::cmp::Ordering::Equal
            }
        });
        return items;
    }
    for sorted_end in 1..items.len() {
        let mut index = sorted_end;
        while index > 0 && less(&items[index], &items[index - 1]) {
            items.swap(index, index - 1);
            index -= 1;
        }
    }
    items
}

/// A webpack chunk: a number, then optional dotted parts, then `.js`.
#[uniffi::export(name = "core_extension_is_chunk_file")]
pub fn is_chunk_file(name: String) -> bool {
    if !has_suffix(&name, ".js") {
        return false;
    }
    let numeric = CodePointMapData::<NumericType>::new();
    split_characters(&name, ".", usize::MAX, true).first().is_some_and(|first| {
        characters(first)
            .iter()
            .all(|character| character.chars().next().is_some_and(|scalar| numeric.get(scalar) != NumericType::None))
    })
}

/// ICU's `\s`: the Unicode white space.
fn is_regex_space(character: char) -> bool {
    character.is_whitespace()
}

const IMPORT_CALL: &str = "importScripts(";

/// Where `importScripts\(\s*((?:["'][^"']+["']\s*,?\s*)+)\)` matches at `start`: the end of the match and
/// the arguments' range.
fn import_call_at(characters: &[char], start: usize) -> Option<(usize, std::ops::Range<usize>)> {
    let is_quote = |character: char| character == '"' || character == '\'';
    let mut index = start + IMPORT_CALL.len();
    while characters.get(index).is_some_and(|character| is_regex_space(*character)) {
        index += 1;
    }
    let arguments_start = index;
    let mut count = 0;
    loop {
        if !characters.get(index).is_some_and(|character| is_quote(*character)) {
            break;
        }
        let mut end = index + 1;
        while characters.get(end).is_some_and(|character| !is_quote(*character)) {
            end += 1;
        }
        if end == index + 1 || end >= characters.len() {
            break;
        }
        index = end + 1;
        while characters.get(index).is_some_and(|character| is_regex_space(*character)) {
            index += 1;
        }
        if characters.get(index) == Some(&',') {
            index += 1;
        }
        while characters.get(index).is_some_and(|character| is_regex_space(*character)) {
            index += 1;
        }
        count += 1;
    }
    (count > 0 && characters.get(index) == Some(&')')).then_some((index + 1, arguments_start..index))
}

/// The string arguments of `importScripts(...)` calls whose every argument is a string literal.
#[uniffi::export(name = "core_extension_literal_import_scripts")]
pub fn literal_import_scripts(source: String) -> Vec<String> {
    if !source.contains(IMPORT_CALL) {
        return Vec::new();
    }
    let characters: Vec<char> = source.chars().collect();
    let call: Vec<char> = IMPORT_CALL.chars().collect();
    let trimmed = |character: char| matches!(character, ' ' | '\n' | '\t' | '"' | '\'');
    let mut paths = Vec::new();
    let mut start = 0;
    while start + call.len() <= characters.len() {
        if characters[start..start + call.len()] != call[..] {
            start += 1;
            continue;
        }
        let Some((end, arguments)) = import_call_at(&characters, start) else {
            start += 1;
            continue;
        };
        let text: String = characters[arguments].iter().collect();
        for part in split_characters(&text, ",", usize::MAX, true) {
            let part = part.trim_matches(trimmed);
            if !part.is_empty() {
                paths.push(part.to_owned());
            }
        }
        start = end;
    }
    paths
}

fn service_worker_scripts(json: &Object, worker_source: Option<&str>, sibling_files: &[String]) -> Option<Object> {
    let mut background = object(json.get("background"))?.clone();
    let worker = string(background.get("service_worker")).filter(|worker| !worker.is_empty())?;
    let worker_path = worker_path(worker);
    let directory = deleting_last_path_component(&worker_path);
    let mut imports: Vec<String> = Vec::new();
    let mut add = |path: String| {
        if !imports.iter().any(|import| same(import, &path)) {
            imports.push(path);
        }
    };
    if let Some(source) = worker_source {
        let calls = literal_import_scripts(source.to_owned());
        for call in &calls {
            add(if has_prefix(call, "/") {
                dropping_first(call)
            } else {
                normalized_path(&appending_path_component(&directory, call))
            });
        }
        if calls.is_empty() && contains(source, IMPORT_CALL) {
            let worker_name = last_path_component(&worker_path);
            let chunks: Vec<&String> = sibling_files
                .iter()
                .filter(|name| !same(name, &worker_name) && is_chunk_file((*name).clone()))
                .collect();
            let chunks = swift_sorted(chunks, |left, right| numeric_order(left, right) == std::cmp::Ordering::Less);
            for chunk in chunks {
                add(if directory.is_empty() { chunk.clone() } else { appending_path_component(&directory, chunk) });
            }
        }
    }
    background.remove("service_worker");
    let scripts = std::iter::once(SERVICE_WORKER_SHIM_NAME.to_owned()).chain(imports).chain([worker_path]);
    background.insert("scripts".to_owned(), Value::Array(scripts.map(Value::String).collect()));
    let mut json = json.clone();
    json.insert("background".to_owned(), Value::Object(background));
    Some(json)
}

/// A service worker background as background page scripts: the shim, the files its literal
/// `importScripts("a.js", …)` calls load, then the worker. A worker that builds its `importScripts` paths, as
/// webpack's chunk loader does, gets the numbered chunks beside it (`719.background.js`) loaded first, so its
/// loader finds them registered. `None` when the manifest has no service worker.
#[uniffi::export(name = "core_extension_service_worker_scripts")]
pub fn service_worker_scripts_manifest(
    manifest: Bytes,
    worker_source: Option<String>,
    sibling_files: Vec<String>,
) -> Option<Bytes> {
    let json = manifest_object(&manifest).ok()??;
    service_worker_scripts(&json, worker_source.as_deref(), &sibling_files).map(written)
}

// MARK: - Permission text

const ORDERED_PERMISSIONS: [&str; 16] = [
    "declarativeNetRequest",
    "declarativeNetRequestWithHostAccess",
    "declarativeNetRequestFeedback",
    "webRequest",
    "tabs",
    "webNavigation",
    "cookies",
    "scripting",
    "activeTab",
    "clipboardWrite",
    "contextMenus",
    "menus",
    "alarms",
    "storage",
    "unlimitedStorage",
    "nativeMessaging",
];

fn permission_line(permission: &str) -> Option<&'static str> {
    Some(match permission {
        "activeTab" => "Read and change the page you are on when you use the extension",
        "alarms" => "Run tasks on a schedule",
        "clipboardWrite" => "Copy text to the clipboard",
        "contextMenus" | "menus" => "Add items to menus",
        "cookies" => "Read and change cookies of the sites it can access",
        "declarativeNetRequest" | "declarativeNetRequestWithHostAccess" => "Block or change content on pages",
        "declarativeNetRequestFeedback" => "See which of its rules matched",
        "nativeMessaging" => "Talk to other apps",
        "scripting" => "Run scripts on the sites it can access",
        "storage" | "unlimitedStorage" => "Store its data on this device",
        "tabs" => "See the addresses and titles of your tabs",
        "webNavigation" => "See the pages you open",
        "webRequest" => "See the network requests of the sites it can access",
        _ => return None,
    })
}

/// The install prompt's lines for permissions and sites, as plain sentences.
#[uniffi::export(name = "core_extension_permission_lines")]
pub fn permission_lines(permissions: Vec<String>, match_patterns: Vec<String>) -> Vec<String> {
    let mut lines: Vec<String> = sites_line(match_patterns).into_iter().collect();
    let requested = |permission: &str| permissions.iter().any(|other| same(other, permission));
    let mut seen = Vec::new();
    for permission in ORDERED_PERMISSIONS.iter().filter(|permission| requested(permission)) {
        if let Some(line) = permission_line(permission).filter(|line| !seen.contains(line)) {
            seen.push(line);
            lines.push(line.to_owned());
        }
    }
    lines
}

/// The host of `scheme://host/path`, with `*.` left for the prompt to show as a whole domain.
pub(crate) fn pattern_host(pattern: &str) -> Option<String> {
    let pattern = characters(pattern);
    let separator = [":", "/", "/"];
    let start = pattern
        .windows(separator.len())
        .position(|window| window.iter().zip(&separator).all(|(left, right)| same(left, right)))?;
    let rest = &pattern[start + separator.len()..];
    let host: String = rest.iter().take_while(|character| **character != "/").copied().collect();
    if host.is_empty() {
        return None;
    }
    Some(if has_prefix(&host, "*.") { characters(&host)[2..].concat() } else { host })
}

pub(crate) fn matches_all_sites(pattern: &str) -> bool {
    same(pattern, "<all_urls>") || pattern_host(pattern).is_some_and(|host| same(&host, "*"))
}

/// The prompt's line for the sites an extension may read: all of them, or the first few by name.
#[uniffi::export(name = "core_extension_sites_line")]
pub fn sites_line(patterns: Vec<String>) -> Option<String> {
    if patterns.is_empty() {
        return None;
    }
    if patterns.iter().any(|pattern| matches_all_sites(pattern)) {
        return Some("Read and change your data on all websites".to_owned());
    }
    let hosts: Vec<String> = patterns.iter().filter_map(|pattern| pattern_host(pattern)).collect();
    let hosts = deduplicated(hosts.iter().map(String::as_str));
    Some(match hosts.as_slice() {
        [] => return None,
        [one] => format!("Read and change your data on {one}"),
        [one, two] => format!("Read and change your data on {one} and {two}"),
        [one, two, three] => format!("Read and change your data on {one}, {two} and {three}"),
        [one, two, rest @ ..] => {
            format!("Read and change your data on {one}, {two} and {} other sites", rest.len())
        }
    })
}

#[cfg(test)]
pub(crate) mod testing {
    pub(crate) use super::{is_match_pattern, matches_all_sites, normalized_path, pattern_host};
}
