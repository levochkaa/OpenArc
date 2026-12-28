//! Chromium profiles: bookmarks, history, saved passwords and cookies. Passwords and cookies are sealed with a
//! key derived from the browser's keychain entry; the platform reads that entry, and the core opens the values.

use std::collections::HashSet;
use std::path::Path;

use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::NoPadding};
use serde_json::Value;

use super::foundation::{self as f};
use super::sealed::ChromiumKeys;
use super::*;

/// Seconds from 1601, Chromium's epoch, to 1970.
const WINDOWS_EPOCH_OFFSET: i64 = 11_644_473_600;

// MARK: - Encryption

/// The key Chromium derives from its keychain password on macOS: PBKDF2 with SHA-1, `saltysalt`, 1003 rounds.
pub fn derived_key(password: &[u8]) -> Vec<u8> {
    let mut key = [0u8; 16];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(password, b"saltysalt", 1003, &mut key);
    key.to_vec()
}

/// Opens a `v10` value: AES-128-CBC with a blank initialization vector. Anything else in the column is plain
/// text from an old profile. The padding is removed as CommonCrypto removes it: the last byte, when it is 1
/// to 16, says how many bytes go, and the others are not checked. A value that is not whole blocks does not
/// open (CommonCrypto reads past it).
pub fn decrypt(value: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let Some(cipher) = value.strip_prefix(b"v10") else { return Some(value.to_vec()) };
    let key: [u8; 16] = key.try_into().ok()?;
    if cipher.len() % 16 != 0 {
        return None;
    }
    let decryptor = cbc::Decryptor::<aes::Aes128>::new(&key.into(), &[0x20u8; 16].into());
    let mut plain = decryptor.decrypt_padded_vec_mut::<NoPadding>(cipher).ok()?;
    if let Some(&count) = plain.last()
        && (1..=16).contains(&count)
    {
        plain.truncate(plain.len() - usize::from(count));
    }
    Some(plain)
}

// MARK: - Bookmarks

/// The bookmark files Chromium writes from version 162 on instead of the plain ones (159 to 161 write both): the
/// same JSON, sealed whole as passwords are.
const SEALED_BOOKMARKS: &str = "EncryptedBookmarks2";
/// Bookmarks kept in the browser's account rather than on the device, plain and sealed.
const ACCOUNT_BOOKMARKS: &str = "AccountBookmarks";
const SEALED_ACCOUNT_BOOKMARKS: &str = "EncryptedAccountBookmarks2";

/// The bar, Other and Mobile bookmarks of a Chromium `Bookmarks` file, in that order.
pub fn bookmark_items(file: &Path) -> Vec<CoreBookmarkImportItem> {
    f::contents(file).as_deref().and_then(document_items).unwrap_or_default()
}

/// Opera's own folders follow the bar: what its bookmark manager calls Other Bookmarks and Unsorted Bookmarks. Its
/// `other` holds what it imported itself.
fn document_items(bytes: &[u8]) -> Option<Vec<CoreBookmarkImportItem>> {
    let document = f::parse_json(bytes)?;
    let roots = f::object(document.get("roots"))?;
    let own = f::object(roots.get("custom_root"));
    let folders = [
        roots.get("bookmark_bar"),
        own.and_then(|own| own.get("userRoot")),
        own.and_then(|own| own.get("unsorted")),
        roots.get("other"),
        roots.get("synced"),
    ];
    Some(
        folders
            .into_iter()
            .filter_map(|folder| f::array(f::object(folder)?.get("children")))
            .flat_map(|children| children.iter().filter_map(import_item))
            .collect(),
    )
}

/// What a profile's bookmark files hold.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ProfileBookmarks {
    /// `None` when the profile has none to read.
    pub items: Option<Vec<CoreBookmarkImportItem>>,
    /// A sealed file is the only copy and did not open: the browser's app-bound key locks it, or the key was refused.
    pub locked: bool,
}

/// A profile's bookmarks: the device's, then those of the account that the device does not have too. Each comes from
/// its plain file, or from the sealed one where the browser no longer writes the plain one.
pub fn profile_bookmarks(profile_directory: &Path, keys: Option<&ChromiumKeys>) -> ProfileBookmarks {
    let mut found = ProfileBookmarks::default();
    for (plain, sealed) in [("Bookmarks", SEALED_BOOKMARKS), (ACCOUNT_BOOKMARKS, SEALED_ACCOUNT_BOOKMARKS)] {
        let items = f::contents(&profile_directory.join(plain)).as_deref().and_then(document_items).or_else(|| {
            let sealed = f::contents(&profile_directory.join(sealed))?;
            let items = keys.and_then(|keys| keys.open(&sealed).ok()).as_deref().and_then(document_items);
            found.locked |= items.is_none();
            items
        });
        let unreadable = || f::exists(&profile_directory.join(plain)).then(Vec::new);
        if let Some(items) = items.or_else(unreadable) {
            let all = found.items.get_or_insert_default();
            let new: Vec<_> = items.into_iter().filter(|item| !all.contains(item)).collect();
            all.extend(new);
        }
    }
    found
}

/// Whether reading a profile's bookmarks takes the browser's key.
pub fn bookmarks_need_key(profile_directory: &Path) -> bool {
    [("Bookmarks", SEALED_BOOKMARKS), (ACCOUNT_BOOKMARKS, SEALED_ACCOUNT_BOOKMARKS)]
        .into_iter()
        .any(|(plain, sealed)| !f::exists(&profile_directory.join(plain)) && f::exists(&profile_directory.join(sealed)))
}

fn import_item(node: &Value) -> Option<CoreBookmarkImportItem> {
    let node = node.as_object()?;
    let kind = f::string(node.get("type"))?;
    let title = f::string(node.get("name")).unwrap_or_default().to_owned();
    if kind == "url" {
        let url = f::string(node.get("url"))?;
        return Some(CoreBookmarkImportItem { title, url_string: Some(url.to_owned()), children: Vec::new() });
    }
    if kind != "folder" {
        return None;
    }
    let children: Vec<_> = f::array(node.get("children"))
        .map(|children| children.iter().filter_map(import_item).collect())
        .unwrap_or_default();
    (!children.is_empty()).then_some(CoreBookmarkImportItem { title, url_string: None, children })
}

// MARK: - History

pub fn history(profile_directory: &Path, limit: i64) -> Vec<CoreSearchDocument> {
    f::read_copy(&profile_directory.join("History"), |db| {
        let mut statement = db.prepare(&format!(
            "SELECT url, title, visit_count, typed_count, last_visit_time
            FROM urls
            WHERE hidden = 0
            ORDER BY last_visit_time DESC
            LIMIT {limit}"
        ))?;
        let mut rows = statement.query([])?;
        let mut documents = Vec::new();
        while let Some(row) = rows.next()? {
            let Some(url_string) = f::text(row, "url") else { continue };
            let last_visit = f::integer(row, "last_visit_time").unwrap_or(0);
            documents.push(CoreSearchDocument {
                title: f::text(row, "title").unwrap_or_default(),
                url_string,
                visit_count: f::integer(row, "visit_count").unwrap_or(0),
                typed_count: f::integer(row, "typed_count").unwrap_or(0),
                last_visit: if last_visit > 0 {
                    last_visit as f64 / 1_000_000.0 - WINDOWS_EPOCH_OFFSET as f64
                } else {
                    0.0
                },
            });
        }
        Ok(documents)
    })
    .unwrap_or_default()
}

// MARK: - Passwords and cookies

pub fn logins(profile_directory: &Path, key: &[u8]) -> Vec<CoreImportedLogin> {
    logins_with(profile_directory, &ChromiumKeys::Mac(key.to_vec()))
}

/// Where a profile keeps saved passwords: the device's, and those of the account the browser is signed in to.
pub(super) const LOGIN_FILES: [&str; 2] = ["Login Data", "Login Data For Account"];

/// Saved passwords, opened as `keys` open this system's values; those that do not open stay behind. The device's
/// password wins over the account's for the same site and name.
pub fn logins_with(profile_directory: &Path, keys: &ChromiumKeys) -> Vec<CoreImportedLogin> {
    let mut known = HashSet::new();
    let mut logins = Vec::new();
    let files = LOGIN_FILES.iter().map(|file| file_logins(&profile_directory.join(file), keys));
    for read in files.chain([super::yandex_logins::logins(profile_directory, keys)]) {
        let new: Vec<_> =
            read.into_iter().filter(|login| !known.contains(&(login.origin.clone(), login.username.clone()))).collect();
        known.extend(new.iter().map(|login| (login.origin.clone(), login.username.clone())));
        logins.extend(new);
    }
    logins
}

fn file_logins(file: &Path, keys: &ChromiumKeys) -> Vec<CoreImportedLogin> {
    f::read_copy(file, |db| {
        let mut statement = db.prepare(
            "SELECT origin_url, username_value, password_value
            FROM logins
            WHERE blacklisted_by_user = 0 AND password_value IS NOT NULL",
        )?;
        let mut rows = statement.query([])?;
        let mut logins = Vec::new();
        while let Some(row) = rows.next()? {
            let (Some(url), Some(username), Some(sealed)) =
                (f::text(row, "origin_url"), f::text(row, "username_value"), f::blob(row, "password_value"))
            else {
                continue;
            };
            let Some(origin) = super::password_origin(&url) else { continue };
            let Some(password) = keys.open(&sealed).ok().and_then(|opened| String::from_utf8(opened).ok()) else {
                continue;
            };
            if password.is_empty() {
                continue;
            }
            logins.push(CoreImportedLogin { origin, username, password });
        }
        Ok(logins)
    })
    .unwrap_or_default()
}

/// Cookies that keep sites signed in and have not expired; `now` is in seconds since 1970.
pub fn cookies(profile_directory: &Path, key: &[u8], now: f64) -> Vec<CoreImportedCookie> {
    cookies_with(profile_directory, &ChromiumKeys::Mac(key.to_vec()), now)
}

/// [`cookies`], opened as `keys` open this system's values.
pub fn cookies_with(profile_directory: &Path, keys: &ChromiumKeys, now: f64) -> Vec<CoreImportedCookie> {
    let now_chromium = ((now + WINDOWS_EPOCH_OFFSET as f64) * 1_000_000.0) as i64;
    let network = profile_directory.join("Network/Cookies");
    let file = if f::exists(&network) { network } else { profile_directory.join("Cookies") };
    f::read_copy(&file, |db| {
        // From version 24 a value starts with a hash of its host.
        let version: i64 = db
            .query_row("SELECT value FROM meta WHERE key = 'version'", [], |row| Ok(f::text(row, "value")))
            .ok()
            .flatten()
            .and_then(|value| value.parse().ok())
            .unwrap_or(0);
        // A partitioned cookie belongs to a site embedded in another; set as an ordinary one, it shadows the
        // site's own cookie of the same name.
        let columns: HashSet<String> = f::columns(db, "cookies")?.into_iter().collect();
        let partition =
            if columns.contains("top_frame_site_key") { "top_frame_site_key" } else { "'' AS top_frame_site_key" };
        let mut statement = db.prepare(&format!(
            "SELECT host_key, name, value, encrypted_value, path, expires_utc, is_secure, is_httponly, samesite,
            {partition}
            FROM cookies"
        ))?;
        let mut rows = statement.query([])?;
        let mut cookies = Vec::new();
        while let Some(row) = rows.next()? {
            if !f::text(row, "top_frame_site_key").unwrap_or_default().is_empty() {
                continue;
            }
            let expires = f::integer(row, "expires_utc").unwrap_or(0);
            // A session cookie has no expiry, and those end with the other browser's session.
            if expires <= now_chromium {
                continue;
            }
            let plain = f::text(row, "value").unwrap_or_default();
            let value = if plain.is_empty() {
                let Some(mut opened) = f::blob(row, "encrypted_value").and_then(|sealed| keys.open(&sealed).ok())
                else {
                    continue;
                };
                if version >= 24 && opened.len() >= 32 {
                    opened.drain(..32);
                }
                let Ok(value) = String::from_utf8(opened) else { continue };
                value
            } else {
                plain
            };
            let (Some(host), Some(name), Some(path)) =
                (f::text(row, "host_key"), f::text(row, "name"), f::text(row, "path"))
            else {
                continue;
            };
            cookies.push(CoreImportedCookie {
                host,
                name,
                value,
                path,
                expires,
                is_secure: f::flag(row, "is_secure").unwrap_or(false),
                is_http_only: f::flag(row, "is_httponly").unwrap_or(false),
                same_site: f::integer(row, "samesite").unwrap_or(0),
            });
        }
        Ok(cookies)
    })
    .unwrap_or_default()
}

/// Store pages for the extensions the person added to the profile from the Chrome Web Store. The browser's own ones
/// (Opera's, Edge's and Comet's come with the browser, Google Docs Offline with several) and those of other stores
/// have no page there that would help.
pub fn extension_store_urls(profile_directory: &Path) -> Vec<String> {
    let folder = profile_directory.join("Extensions");
    let mut names: Vec<String> = f::names(&folder)
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name.chars().count() == 32 && name.chars().all(|character| ('a'..='p').contains(&character)))
        .collect();
    if names.is_empty() {
        return Vec::new();
    }
    names.sort();
    let settings: Vec<Value> = ["Secure Preferences", "Preferences"]
        .iter()
        .filter_map(|name| f::contents(&profile_directory.join(name)).as_deref().and_then(f::parse_json))
        .collect();
    names
        .into_iter()
        .filter(|name| !came_with_browser(name, &settings) && is_from_web_store(&folder.join(name)))
        .map(|name| format!("https://chromewebstore.google.com/detail/{name}"))
        .collect()
}

/// What the profile's preferences say of an extension: installed by default or by the computer's maker, or one of
/// the browser's components (`ManifestLocation` 5 and 10).
fn came_with_browser(name: &str, settings: &[Value]) -> bool {
    settings.iter().any(|preferences| {
        let Some(entry) = f::object(preferences.get("extensions"))
            .and_then(|extensions| f::object(extensions.get("settings")))
            .and_then(|settings| f::object(settings.get(name)))
        else {
            return false;
        };
        let is_set = |key: &str| entry.get(key).and_then(Value::as_bool) == Some(true);
        is_set("was_installed_by_default")
            || is_set("was_installed_by_oem")
            || matches!(entry.get("location").and_then(Value::as_i64), Some(5 | 10))
    })
}

/// Whether the Chrome Web Store updates the extension; one whose manifest names no store counts.
fn is_from_web_store(folder: &Path) -> bool {
    let mut versions = f::names(folder).unwrap_or_default();
    versions.sort();
    let manifest = versions.iter().rev().find_map(|version| {
        let bytes = f::contents(&folder.join(version).join("manifest.json"))?;
        f::parse_json(bytes.strip_prefix(b"\xEF\xBB\xBF").unwrap_or(&bytes))
    });
    manifest
        .as_ref()
        .and_then(|manifest| f::string(manifest.get("update_url")))
        .is_none_or(|url| url.contains("clients2.google.com/service/update2/crx"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use aes::cipher::{BlockEncryptMut, block_padding::Pkcs7};

    #[test]
    fn sealed_values_open_with_the_derived_key() {
        let key = derived_key(b"peanuts");
        let encryptor = cbc::Encryptor::<aes::Aes128>::new(key.as_slice().into(), &[0x20u8; 16].into());
        let mut sealed = b"v10".to_vec();
        sealed.extend(encryptor.encrypt_padded_vec_mut::<Pkcs7>(b"hunter2"));
        assert_eq!(decrypt(&sealed, &key).as_deref(), Some(&b"hunter2"[..]));
        assert_eq!(decrypt(b"plain", &key).as_deref(), Some(&b"plain"[..]));
        assert_eq!(decrypt(b"v10abc", &key), None);
        assert_eq!(decrypt(b"v10", &key), Some(Vec::new()));
    }

    fn profile(name: &str) -> std::path::PathBuf {
        let folder = std::env::temp_dir().join(format!("openarc-import-chromium-{name}-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        folder
    }

    fn page(title: &str) -> Value {
        serde_json::json!({"type": "url", "name": title, "url": format!("https://example.com/{title}")})
    }

    fn titles(found: &ProfileBookmarks) -> Vec<&str> {
        found.items.iter().flatten().map(|item| item.title.as_str()).collect()
    }

    #[test]
    fn bookmarks_kept_only_sealed_open_with_the_key() {
        use super::super::sealed::fixture::{seal_cbc, seal_gcm};
        let folder = profile("sealed-bookmarks");
        let key = derived_key(b"peanuts");
        let document = serde_json::json!({"roots": {"bookmark_bar": {"children": [page("bar")]}}}).to_string();
        std::fs::write(folder.join(SEALED_BOOKMARKS), seal_cbc(b"v10", document.as_bytes(), &key)).unwrap();
        assert!(bookmarks_need_key(&folder));
        let opened = profile_bookmarks(&folder, Some(&ChromiumKeys::Mac(key)));
        assert_eq!((titles(&opened), opened.locked), (vec!["bar"], false));
        assert_eq!(profile_bookmarks(&folder, None), ProfileBookmarks { items: None, locked: true });

        // Windows: the browser's app-bound key opens for the browser alone.
        std::fs::write(folder.join(SEALED_BOOKMARKS), seal_gcm(b"v20", document.as_bytes(), &[7; 32], [1; 12]))
            .unwrap();
        let windows = ChromiumKeys::Windows { key: Some(vec![7; 32]), unprotect: std::sync::Arc::new(|_| None) };
        assert!(profile_bookmarks(&folder, Some(&windows)).locked);

        // While the plain file is there, it is enough.
        std::fs::write(folder.join("Bookmarks"), &document).unwrap();
        assert!(!bookmarks_need_key(&folder));
        let plain = profile_bookmarks(&folder, None);
        assert_eq!((titles(&plain), plain.locked), (vec!["bar"], false));
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn account_bookmarks_and_operas_folders_come_too() {
        let folder = profile("account-bookmarks");
        let device = serde_json::json!({"roots": {
            "bookmark_bar": {"children": [page("bar")]},
            "other": {"children": [page("imported")]},
            "custom_root": {
                "userRoot": {"children": [page("other")]},
                "unsorted": {"children": [page("unsorted")]},
                "trash": {"children": [page("deleted")]},
            },
        }});
        let account = serde_json::json!({"roots": {"bookmark_bar": {"children": [page("bar"), page("account")]}}});
        std::fs::write(folder.join("Bookmarks"), device.to_string()).unwrap();
        std::fs::write(folder.join(ACCOUNT_BOOKMARKS), account.to_string()).unwrap();
        assert_eq!(titles(&profile_bookmarks(&folder, None)), ["bar", "other", "unsorted", "imported", "account"]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn only_added_web_store_extensions_open_their_pages() {
        let folder = profile("extensions");
        let web_store = "https://clients2.google.com/service/update2/crx";
        let id = |letter: &str| letter.repeat(32);
        for (letter, update_url) in [
            ("a", web_store),
            ("b", "https://edge.microsoft.com/extensionwebstorebase/v1/crx"),
            ("c", web_store),
            ("d", web_store),
        ] {
            let version = folder.join("Extensions").join(id(letter)).join("1.0_0");
            std::fs::create_dir_all(&version).unwrap();
            std::fs::write(version.join("manifest.json"), serde_json::json!({"update_url": update_url}).to_string())
                .unwrap();
        }
        let preferences = serde_json::json!({"extensions": {"settings": {
            id("a"): {"location": 1, "was_installed_by_default": false},
            id("c"): {"location": 6, "was_installed_by_default": true},
            id("d"): {"location": 10},
        }}});
        std::fs::write(folder.join("Secure Preferences"), preferences.to_string()).unwrap();
        assert_eq!(extension_store_urls(&folder), [format!("https://chromewebstore.google.com/detail/{}", id("a"))]);
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn account_passwords_follow_the_devices() {
        let folder = profile("account-passwords");
        for (file, logins) in [
            ("Login Data", vec![("https://a.example/", "me", "device")]),
            (
                "Login Data For Account",
                vec![("https://a.example/", "me", "account"), ("https://b.example/", "me", "b")],
            ),
        ] {
            let db = rusqlite::Connection::open(folder.join(file)).unwrap();
            db.execute_batch(
                "CREATE TABLE logins (origin_url TEXT, username_value TEXT, password_value BLOB, blacklisted_by_user INTEGER)",
            )
            .unwrap();
            for (url, name, password) in logins {
                db.execute("INSERT INTO logins VALUES (?1, ?2, ?3, 0)", (url, name, password.as_bytes())).unwrap();
            }
        }
        let found = logins(&folder, &derived_key(b"peanuts"));
        let found: Vec<_> = found.iter().map(|login| (login.origin.as_str(), login.password.as_str())).collect();
        assert_eq!(found, [("https://a.example", "device"), ("https://b.example", "b")]);
        std::fs::remove_dir_all(folder).unwrap();
    }
}

// MARK: - Site searches

/// A search a Chromium profile keeps in `Web Data`.
#[derive(Clone, Debug, PartialEq, Eq, uniffi::Record)]
pub struct CoreChromiumKeyword {
    pub name: Option<String>,
    pub keyword: Option<String>,
    pub url: Option<String>,
}

/// The active searches the user or the browser added, in the order they were made, without the default
/// search engines and Chrome's `@tabs`, `@history` and `@bookmarks` shortcuts. `None` when the file cannot be
/// read.
pub fn keywords(web_data: &Path) -> Option<Vec<CoreChromiumKeyword>> {
    f::read_copy(web_data, |db| {
        let columns: HashSet<String> = f::columns(db, "keywords")?.into_iter().collect();
        let mut conditions = vec!["prepopulate_id = 0"];
        if columns.contains("is_active") {
            conditions.push("is_active = 1");
        }
        if columns.contains("starter_pack_id") {
            conditions.push("starter_pack_id = 0");
        }
        let mut statement = db.prepare(&format!(
            "SELECT short_name, keyword, url FROM keywords WHERE {} ORDER BY id",
            conditions.join(" AND ")
        ))?;
        let mut rows = statement.query([])?;
        let mut keywords = Vec::new();
        while let Some(row) = rows.next()? {
            keywords.push(CoreChromiumKeyword {
                name: f::text(row, "short_name"),
                keyword: f::text(row, "keyword"),
                url: f::text(row, "url"),
            });
        }
        Ok(keywords)
    })
}

#[uniffi::export(name = "core_import_chromium_keywords")]
pub fn import_chromium_keywords(web_data: String) -> Option<Vec<CoreChromiumKeyword>> {
    keywords(Path::new(&web_data))
}
