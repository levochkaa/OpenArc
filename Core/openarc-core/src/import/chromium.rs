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

/// The bar, Other and Mobile bookmarks of a Chromium `Bookmarks` file, in that order.
pub fn bookmark_items(file: &Path) -> Vec<CoreBookmarkImportItem> {
    let Some(document) = f::contents(file).as_deref().and_then(f::parse_json) else { return Vec::new() };
    let Some(roots) = f::object(document.get("roots")) else { return Vec::new() };
    ["bookmark_bar", "other", "synced"]
        .iter()
        .filter_map(|name| f::array(f::object(roots.get(*name))?.get("children")))
        .flat_map(|children| children.iter().filter_map(import_item))
        .collect()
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

/// Saved passwords, opened as `keys` open this system's values; those that do not open stay behind.
pub fn logins_with(profile_directory: &Path, keys: &ChromiumKeys) -> Vec<CoreImportedLogin> {
    f::read_copy(&profile_directory.join("Login Data"), |db| {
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

/// Store pages for the profile's extensions. Chromium's own components are left out.
pub fn extension_store_urls(profile_directory: &Path) -> Vec<String> {
    let mut names: Vec<String> = f::names(&profile_directory.join("Extensions"))
        .unwrap_or_default()
        .into_iter()
        .filter(|name| name.chars().count() == 32 && name.chars().all(|character| ('a'..='p').contains(&character)))
        .collect();
    names.sort();
    names.into_iter().map(|name| format!("https://chromewebstore.google.com/detail/{name}")).collect()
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
