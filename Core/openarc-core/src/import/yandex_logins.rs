//! Passwords of Yandex Browser, which keeps them in a store of its own beside Chromium's: `Ya Passman Data` and, for
//! the account it is signed in to, `Ya Passman Data For Account`. The browser's key opens the store's key, and that one
//! opens the passwords, each bound to its site and name. With a master password another key seals them, which only
//! that password opens.

use std::path::Path;

use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit};
use sha1::{Digest, Sha1};

use super::foundation as f;
use super::sealed::ChromiumKeys;
use super::*;

const FILES: [&str; 2] = ["Ya Passman Data", "Ya Passman Data For Account"];
const NONCE_LENGTH: usize = 12;
const KEY_LENGTH: usize = 32;
/// What the opened store key starts with: a message with its version, 1, and the key's length.
const KEY_HEADER: [u8; 4] = [0x08, 0x01, 0x12, KEY_LENGTH as u8];

/// Saved passwords that the browser's key opens; none for any other browser's profile.
pub(super) fn logins(profile_directory: &Path, keys: &ChromiumKeys) -> Vec<CoreImportedLogin> {
    FILES.iter().flat_map(|file| file_logins(&profile_directory.join(file), keys)).collect()
}

/// Whether a master password locks passwords of the profile.
pub fn has_master_password(profile_directory: &Path) -> bool {
    FILES.iter().any(|file| {
        f::read_copy(&profile_directory.join(file), |db| {
            db.query_row(
                "SELECT EXISTS (SELECT 1 FROM active_keys) AND
                    EXISTS (SELECT 1 FROM logins WHERE blacklisted_by_user = 0 AND encryption_key_id <> '')",
                [],
                |row| row.get::<_, bool>(0),
            )
        })
        .unwrap_or(false)
    })
}

fn file_logins(file: &Path, keys: &ChromiumKeys) -> Vec<CoreImportedLogin> {
    f::read_copy(file, |db| {
        let sealed_key = db.query_row("SELECT value FROM meta WHERE key = 'local_encryptor_data'", [], |row| {
            Ok(f::blob(row, "value"))
        })?;
        let Some(cipher) = sealed_key.and_then(|sealed| store_key(&sealed, keys)) else { return Ok(Vec::new()) };
        let mut statement = db.prepare(
            "SELECT origin_url, username_element, username_value, password_element, signon_realm, password_value
            FROM logins
            WHERE blacklisted_by_user = 0 AND password_value IS NOT NULL",
        )?;
        let mut rows = statement.query([])?;
        let mut logins = Vec::new();
        while let Some(row) = rows.next()? {
            let text = |column: &str| f::text(row, column).unwrap_or_default();
            let (url, username) = (text("origin_url"), text("username_value"));
            let bound = [&url, &text("username_element"), &username, &text("password_element"), &text("signon_realm")];
            let password = f::blob(row, "password_value")
                .and_then(|sealed| open(&sealed, &cipher, &bound.map(String::as_str)))
                .filter(|password| !password.is_empty());
            if let (Some(origin), Some(password)) = (super::password_origin(&url), password) {
                logins.push(CoreImportedLogin { origin, username, password });
            }
        }
        Ok(logins)
    })
    .unwrap_or_default()
}

/// The key of the store, from the value sealed with the browser's inside `local_encryptor_data`.
fn store_key(data: &[u8], keys: &ChromiumKeys) -> Option<Aes256Gcm> {
    let start = data.windows(3).position(|bytes| matches!(bytes, b"v10" | b"v11"))?;
    let opened = keys.open(&data[start..]).ok()?;
    Aes256Gcm::new_from_slice(opened.strip_prefix(&KEY_HEADER)?.get(..KEY_LENGTH)?).ok()
}

/// A password: the nonce, then the text with its tag. The tag also covers the hash of what the password belongs to.
fn open(sealed: &[u8], cipher: &Aes256Gcm, bound: &[&str; 5]) -> Option<String> {
    let (nonce, msg) = sealed.split_at_checked(NONCE_LENGTH)?;
    let aad = Sha1::digest(bound.join("\0"));
    String::from_utf8(cipher.decrypt(nonce.into(), Payload { msg, aad: &aad }).ok()?).ok()
}

#[cfg(test)]
mod tests {
    use super::super::chromium::derived_key;
    use super::super::sealed::fixture::seal_cbc;
    use super::*;

    #[test]
    fn the_stores_own_key_opens_its_passwords() {
        let folder = std::env::temp_dir().join(format!("openarc-import-yandex-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&folder);
        std::fs::create_dir_all(&folder).unwrap();
        let (browser, store) = (derived_key(b"peanuts"), [7u8; KEY_LENGTH]);
        let mut message = KEY_HEADER.to_vec();
        message.extend(store);
        message.extend([9; 32]);
        let mut data = vec![0x08, 0x01, 0x12, 0x77, 0x0a, 0x20];
        data.extend([1; 32]);
        data.extend([0x12, 0x53]);
        data.extend(seal_cbc(b"v10", &message, &browser));

        let db = rusqlite::Connection::open(folder.join(FILES[0])).unwrap();
        db.execute_batch(
            "CREATE TABLE meta (key TEXT, value BLOB);
            CREATE TABLE active_keys (key_id TEXT);
            CREATE TABLE logins (origin_url TEXT, username_element TEXT, username_value TEXT, password_element TEXT,
                signon_realm TEXT, password_value BLOB, blacklisted_by_user INTEGER,
                encryption_key_id TEXT DEFAULT '');",
        )
        .unwrap();
        db.execute("INSERT INTO meta VALUES ('local_encryptor_data', ?1)", [data]).unwrap();
        let cipher = Aes256Gcm::new_from_slice(&store).unwrap();
        // The second row's password was sealed for another name: a value moved between rows does not open.
        for (name, sealed_for) in [("me", "me"), ("other", "me")] {
            let aad = Sha1::digest(format!("https://a.example/login\0user\0{sealed_for}\0pw\0https://a.example/"));
            let nonce = [3u8; NONCE_LENGTH];
            let mut sealed = nonce.to_vec();
            sealed.extend(cipher.encrypt(&nonce.into(), Payload { msg: b"secret", aad: &aad }).unwrap());
            db.execute(
                "INSERT INTO logins (origin_url, username_element, username_value, password_element, signon_realm,
                    password_value, blacklisted_by_user)
                VALUES ('https://a.example/login', 'user', ?1, 'pw', 'https://a.example/', ?2, 0)",
                (name, sealed),
            )
            .unwrap();
        }

        let found = super::super::chromium::logins(&folder, &browser);
        let found: Vec<_> = found.iter().map(|login| (login.username.as_str(), login.password.as_str())).collect();
        assert_eq!(found, [("me", "secret")]);
        assert!(super::super::chromium::logins(&folder, &derived_key(b"wrong")).is_empty());
        assert!(!has_master_password(&folder));
        db.execute_batch("INSERT INTO active_keys VALUES ('1'); UPDATE logins SET encryption_key_id = '1'").unwrap();
        assert!(has_master_password(&folder));
        // Windows does not let the folder go while the file is open.
        drop(db);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
