//! Reading other browsers' data: where each keeps it, its profiles, bookmarks, history, saved passwords,
//! cookies and sidebar. The platform supplies what only it can: the folders to look in, the keychain secret a
//! Chromium browser seals its values with, and whether it draws a symbol of some name.

pub mod arc;
pub mod ardia;
pub mod binary_cookies;
pub mod chromium;
pub mod chromium_session;
pub mod cra;
pub mod dia;
mod entities;
pub mod firefox;
pub mod firefox_logins;
#[cfg(test)]
mod fixture_tests;
pub mod foundation;
pub mod netscape;
pub mod open_tabs;
pub mod orion;
pub mod safari;
pub mod sealed;
pub mod sidebar;
pub mod sources;
pub mod yandex_logins;
pub mod zen;

use std::path::Path;

use crate::web::components::UrlComponents as Components;

/// How a browser keeps its profile on disk, which decides how it is read.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreImportEngine {
    Chromium,
    Firefox,
    Safari,
    Orion,
}

/// A browser OpenArc can import from, in the order the import lists show them.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreImportSource {
    Arc,
    Dia,
    Chrome,
    Brave,
    Edge,
    Opera,
    OperaGx,
    Vivaldi,
    Yandex,
    Helium,
    Comet,
    Atlas,
    Ardia,
    Aside,
    Cra,
    Crest,
    Chromium,
    Firefox,
    Zen,
    Librewolf,
    Floorp,
    Waterfox,
    Safari,
    Orion,
}

/// What an import can bring over.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, uniffi::Enum)]
pub enum CoreImportItem {
    Spaces,
    Bookmarks,
    Passwords,
    History,
    SignIns,
    Extensions,
    SiteSearches,
    /// Site styles and scripts.
    Boosts,
    /// Rules that send links from other apps to a Space or the small window.
    LinkRules,
    /// Keyboard shortcuts the person set for commands.
    Shortcuts,
    /// Archived tabs.
    Archive,
    /// Sites in Developer Mode.
    DeveloperSites,
    /// Captures saved to the Library.
    Captures,
}

/// Where other browsers keep their data: the user's home and the system's folder for applications' data
/// (macOS: `~/Library/Application Support`; Windows: `%LOCALAPPDATA%`; Linux: `$XDG_CONFIG_HOME`, else `~/.config`).
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreImportLocations {
    pub home: String,
    pub application_support: String,
}

/// One profile of another browser.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreImportProfile {
    pub name: String,
    pub directory: String,
    /// The profile's latest activity in seconds since 1970, from its own records or its files' dates.
    pub last_used: Option<f64>,
}

/// A bookmark, or a folder of them, read from another browser.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreBookmarkImportItem {
    pub title: String,
    pub url_string: Option<String>,
    pub children: Vec<CoreBookmarkImportItem>,
}

/// A visited page.
#[derive(Clone, Debug, PartialEq, uniffi::Record)]
pub struct CoreSearchDocument {
    pub title: String,
    pub url_string: String,
    pub visit_count: i64,
    pub typed_count: i64,
    /// Seconds since 1970, or 0 when unknown.
    pub last_visit: f64,
}

#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreImportedCookie {
    pub host: String,
    pub name: String,
    pub value: String,
    pub path: String,
    /// Microseconds since 1601, Chromium's own clock; 0 for a session cookie.
    pub expires: i64,
    pub is_secure: bool,
    pub is_http_only: bool,
    pub same_site: i64,
}

/// A saved sign-in with its password, on its way to the platform's keychain.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreImportedLogin {
    pub origin: String,
    pub username: String,
    pub password: String,
}

/// The scheme, host and any port of an `http` or `https` address: what a saved password belongs to.
pub fn password_origin(url: &str) -> Option<String> {
    let components = Components::parse(url)?;
    let scheme = foundation::lowercased(&components.scheme()?);
    if scheme != "https" && scheme != "http" {
        return None;
    }
    let host = foundation::lowercased(&components.host()?);
    if host.is_empty() {
        return None;
    }
    let port = components.port().map(|port| format!(":{port}")).unwrap_or_default();
    Some(format!("{scheme}://{host}{port}"))
}

/// Reads one profile of a browser. Each call reads the files afresh.
fn profile_path(directory: &str) -> &Path {
    Path::new(directory)
}

// MARK: - Exports

#[uniffi::export(name = "core_password_origin")]
pub fn core_password_origin(url: String) -> Option<String> {
    password_origin(&url)
}

/// Bookmarks of a profile; `None` when there are none to read. Safari's come from `core_import_safari_archive_bookmarks`.
/// A Chromium profile that keeps them only sealed needs its key: [`chromium::profile_bookmarks`].
#[uniffi::export(name = "core_import_profile_bookmarks")]
pub fn import_profile_bookmarks(source: CoreImportSource, directory: String) -> Option<Vec<CoreBookmarkImportItem>> {
    let directory = profile_path(&directory);
    match source.engine() {
        CoreImportEngine::Chromium => chromium::profile_bookmarks(directory, None).items,
        CoreImportEngine::Firefox => firefox::bookmark_items(directory),
        CoreImportEngine::Safari => None,
        CoreImportEngine::Orion => orion::bookmark_items(directory),
    }
}

/// The bar, Other and Mobile bookmarks of a Chromium `Bookmarks` file.
#[uniffi::export(name = "core_import_chromium_bookmarks")]
pub fn import_chromium_bookmarks(file: String) -> Vec<CoreBookmarkImportItem> {
    chromium::bookmark_items(Path::new(&file))
}

/// Visited pages of a profile, newest first.
#[uniffi::export(name = "core_import_profile_history")]
pub fn import_profile_history(source: CoreImportSource, directory: String, limit: i64) -> Vec<CoreSearchDocument> {
    let directory = profile_path(&directory);
    match source.engine() {
        CoreImportEngine::Chromium => chromium::history(directory, limit),
        CoreImportEngine::Firefox => firefox::history(directory, limit),
        CoreImportEngine::Safari => Vec::new(),
        CoreImportEngine::Orion => orion::history(directory, limit),
    }
}

/// The key a Chromium browser derives from its keychain secret.
#[uniffi::export(name = "core_import_chromium_key")]
pub fn import_chromium_key(keychain_password: Vec<u8>) -> Vec<u8> {
    chromium::derived_key(&keychain_password)
}

/// A sealed Chromium value opened with the derived key; `None` when it does not open.
#[uniffi::export(name = "core_import_chromium_decrypt")]
pub fn import_chromium_decrypt(value: Vec<u8>, key: Vec<u8>) -> Option<Vec<u8>> {
    chromium::decrypt(&value, &key)
}

/// Saved passwords of a Chromium profile, opened with the derived key.
#[uniffi::export(name = "core_import_chromium_logins")]
pub fn import_chromium_logins(directory: String, key: Vec<u8>) -> Vec<CoreImportedLogin> {
    chromium::logins(profile_path(&directory), &key)
}

/// Cookies that keep sites signed in. Chromium's open with `key`; Firefox's need none. `now` is in seconds
/// since 1970.
#[uniffi::export(name = "core_import_profile_cookies")]
pub fn import_profile_cookies(
    source: CoreImportSource,
    directory: String,
    key: Option<Vec<u8>>,
    now: f64,
) -> Vec<CoreImportedCookie> {
    let directory = profile_path(&directory);
    match source.engine() {
        CoreImportEngine::Chromium => key.map(|key| chromium::cookies(directory, &key, now)).unwrap_or_default(),
        CoreImportEngine::Firefox => firefox::cookies(directory, now),
        CoreImportEngine::Orion => orion::cookies(directory, now),
        CoreImportEngine::Safari => Vec::new(),
    }
}

/// Chrome Web Store pages of a Chromium or Orion profile's extensions.
#[uniffi::export(name = "core_import_extension_store_urls")]
pub fn import_extension_store_urls(directory: String) -> Vec<String> {
    let directory = profile_path(&directory);
    orion::extension_store_urls(directory).unwrap_or_else(|| chromium::extension_store_urls(directory))
}

/// The searches with a keyword in a Chromium or Firefox profile; `None` when it keeps none in a file of its own.
pub fn profile_keywords(directory: &Path) -> Option<Vec<chromium::CoreChromiumKeyword>> {
    let file = directory.join("Web Data");
    if foundation::exists(&file) { chromium::keywords(&file) } else { firefox::keywords(directory) }
}

/// Firefox profiles in a data folder.
#[uniffi::export(name = "core_import_firefox_profiles")]
pub fn import_firefox_profiles(root: String) -> Vec<CoreImportProfile> {
    firefox::profiles(Path::new(&root))
}

/// Orion profiles in a data folder.
#[uniffi::export(name = "core_import_orion_profiles")]
pub fn import_orion_profiles(root: String) -> Vec<CoreImportProfile> {
    orion::profiles(Path::new(&root))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn password_origins_keep_scheme_host_and_port() {
        assert_eq!(password_origin("HTTPS://Example.COM:8443/path?q").as_deref(), Some("https://example.com:8443"));
        assert_eq!(password_origin("ftp://example.com"), None);
        assert_eq!(password_origin("https:///path"), None);
    }
}
