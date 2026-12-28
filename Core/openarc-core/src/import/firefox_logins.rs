//! Saved passwords of a Firefox-family profile, opened as NSS opens them when no Primary Password is set.
//!
//! `logins.json` keeps each sign-in's username and password sealed: base64 of a DER `SEQUENCE { key ID, SEQUENCE {
//! cipher, IV }, text }`, the cipher AES-256-CBC in newer profiles and triple DES in older ones. The key lives in
//! `key4.db`: `nssPrivate.a11` holds it sealed with a password-based cipher (PBES2: PBKDF2 over HMAC-SHA-256 and
//! AES-256-CBC; or before Firefox 72, NSS' own SHA-1 and triple DES scheme), and `metaData`'s `password` row the
//! global salt and a sealed `password-check` that tells whether the Primary Password is the empty one. A profile with
//! a Primary Password stays locked: the import does not ask for it.
//!
//! Firefox 162 moves them to `logins.db`: `loginsL` holds this computer's and `loginsM` what Sync brought, `secFields`
//! the username and password together as JSON in a compact JWE sealed with AES-256-GCM under `key4.db`'s key named
//! `as-logins-key`. The old `logins.json` stays behind as it was on that day, so `prefs.js` tells which one counts.

use std::path::Path;

use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::NoPadding};
use aes_gcm::aead::{Aead, Payload};
use aes_gcm::{Aes256Gcm, KeyInit, Nonce};
use base64::Engine as _;
use hmac::{Hmac, Mac};
use sha1::{Digest, Sha1};

use super::CoreImportedLogin;
use super::foundation::{self as f};

const OID_PBES2: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x05, 0x0D];
const OID_PBKDF2: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x05, 0x0C];
const OID_HMAC_SHA256: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x02, 0x09];
const OID_AES256_CBC: &[u8] = &[0x60, 0x86, 0x48, 0x01, 0x65, 0x03, 0x04, 0x01, 0x2A];
const OID_PBE_SHA1_3DES: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x01, 0x0C, 0x05, 0x01, 0x03];
const OID_DES_EDE3_CBC: &[u8] = &[0x2A, 0x86, 0x48, 0x86, 0xF7, 0x0D, 0x03, 0x07];

const TAG_INTEGER: u8 = 0x02;
const TAG_OCTET_STRING: u8 = 0x04;
const TAG_OID: u8 = 0x06;
const TAG_SEQUENCE: u8 = 0x30;

/// Why a profile's passwords did not come.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FirefoxLoginsError {
    /// The profile keeps no saved passwords, or its files cannot be read.
    Missing,
    /// A Primary Password locks them.
    PrimaryPassword,
}

/// The profile's saved passwords for `http` and `https` sites.
pub fn logins(profile_directory: &Path) -> Result<Vec<CoreImportedLogin>, FirefoxLoginsError> {
    let (document, database) = (profile_directory.join("logins.json"), profile_directory.join("logins.db"));
    if database.exists() && (uses_database(profile_directory) || !document.exists()) {
        database_logins(&database, &profile_directory.join("key4.db"))
    } else {
        document_logins(&document, &profile_directory.join("key4.db"))
    }
}

/// Whether Firefox has moved the profile's passwords to `logins.db`; both files stay on the disk either way.
fn uses_database(profile_directory: &Path) -> bool {
    f::contents(&profile_directory.join("prefs.js")).is_some_and(|bytes| {
        String::from_utf8_lossy(&bytes)
            .lines()
            .any(|line| line.trim() == r#"user_pref("signon.storage.rust.active", true);"#)
    })
}

/// A login as the import takes it: a website's, with a password.
fn website_login(origin: &str, username: String, password: String) -> Option<CoreImportedLogin> {
    let origin = super::password_origin(origin)?;
    (!password.is_empty()).then_some(CoreImportedLogin { origin, username, password })
}

fn document_logins(document: &Path, key_database: &Path) -> Result<Vec<CoreImportedLogin>, FirefoxLoginsError> {
    let document = f::contents(document)
        .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok())
        .ok_or(FirefoxLoginsError::Missing)?;
    let entries = document.get("logins").and_then(|logins| logins.as_array()).ok_or(FirefoxLoginsError::Missing)?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let keys = open_keys(key_database, b"")?;
    let open = |entry: &serde_json::Value, name: &str| -> Option<String> {
        let encoded = entry.get(name)?.as_str()?;
        let der = base64::engine::general_purpose::STANDARD.decode(encoded).ok()?;
        keys.iter()
            .filter(|key| key.name != DATABASE_KEY_NAME)
            .find_map(|key| String::from_utf8(open_login_value(&der, &key.value)?).ok())
    };
    Ok(entries
        .iter()
        .filter_map(|entry| {
            website_login(
                entry.get("hostname")?.as_str()?,
                open(entry, "encryptedUsername")?,
                open(entry, "encryptedPassword")?,
            )
        })
        .collect())
}

fn database_logins(database: &Path, key_database: &Path) -> Result<Vec<CoreImportedLogin>, FirefoxLoginsError> {
    let entries = f::read_copy(database, |db| {
        // A synced login changed or deleted here is overridden: its row in `loginsL` is the one that counts.
        let mut statement = db.prepare(
            "SELECT origin, secFields, timeCreated FROM loginsL WHERE is_deleted = 0 AND secFields IS NOT NULL
            UNION ALL SELECT origin, secFields, timeCreated FROM loginsM WHERE is_overridden = 0 AND secFields IS NOT NULL
            ORDER BY timeCreated",
        )?;
        statement
            .query_map([], |row| Ok((row.get(0)?, row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(String, String)>>>()
    })
    .ok_or(FirefoxLoginsError::Missing)?;
    if entries.is_empty() {
        return Ok(Vec::new());
    }
    let keys = open_keys(key_database, b"")?;
    let key = keys.iter().find(|key| key.name == DATABASE_KEY_NAME).ok_or(FirefoxLoginsError::Missing)?;
    Ok(entries
        .into_iter()
        .filter_map(|(origin, sealed)| {
            let fields = serde_json::from_slice::<serde_json::Value>(&open_jwe(&sealed, &key.value)?).ok()?;
            let field = |name: &str| fields.get(name)?.as_str().map(str::to_owned);
            website_login(&origin, field("u").unwrap_or_default(), field("p")?)
        })
        .collect())
}

/// The name `key4.db` gives the key of `logins.db`.
const DATABASE_KEY_NAME: &[u8] = b"as-logins-key";

struct Key {
    name: Vec<u8>,
    value: Vec<u8>,
}

/// The keys `key4.db` keeps, opened with `primary_password`. A profile from before Firefox 144 has two for
/// `logins.json`, triple DES and AES, with the same ID.
fn open_keys(key_database: &Path, primary_password: &[u8]) -> Result<Vec<Key>, FirefoxLoginsError> {
    let (salt, check, sealed) = f::read_copy(key_database, |db| {
        let (salt, check): (Vec<u8>, Vec<u8>) =
            db.query_row("SELECT item1, item2 FROM metaData WHERE id = 'password'", [], |row| {
                Ok((row.get(0)?, row.get(1)?))
            })?;
        let mut statement = db.prepare("SELECT a3, a11 FROM nssPrivate WHERE a11 IS NOT NULL")?;
        let sealed = statement
            .query_map([], |row| Ok((row.get::<_, Option<Vec<u8>>>(0)?.unwrap_or_default(), row.get(1)?)))?
            .collect::<rusqlite::Result<Vec<(Vec<u8>, Vec<u8>)>>>()?;
        Ok((salt, check, sealed))
    })
    .ok_or(FirefoxLoginsError::Missing)?;
    let opened_check = open_pbe(&check, &salt, primary_password).ok_or(FirefoxLoginsError::PrimaryPassword)?;
    if !opened_check.starts_with(b"password-check") {
        return Err(FirefoxLoginsError::PrimaryPassword);
    }
    let keys: Vec<Key> = sealed
        .into_iter()
        .filter_map(|(name, sealed)| Some(Key { name, value: open_pbe(&sealed, &salt, primary_password)? }))
        .collect();
    if keys.is_empty() { Err(FirefoxLoginsError::Missing) } else { Ok(keys) }
}

// MARK: - DER

/// One DER element: its tag and contents, and what follows it.
fn element(input: &[u8]) -> Option<(u8, &[u8], &[u8])> {
    let (&tag, rest) = input.split_first()?;
    let (&first, rest) = rest.split_first()?;
    let (length, rest) = if first < 0x80 {
        (usize::from(first), rest)
    } else {
        let count = usize::from(first & 0x7F);
        if count == 0 || count > 4 || rest.len() < count {
            return None;
        }
        let length = rest[..count].iter().fold(0usize, |length, &byte| (length << 8) | usize::from(byte));
        (length, &rest[count..])
    };
    (rest.len() >= length).then(|| (tag, &rest[..length], &rest[length..]))
}

/// The contents of every element in a sequence's contents, checking their tags.
fn fields<'a>(mut contents: &'a [u8], tags: &[u8]) -> Option<Vec<&'a [u8]>> {
    let mut found = Vec::new();
    for &expected in tags {
        let (tag, value, rest) = element(contents)?;
        if tag != expected {
            return None;
        }
        found.push(value);
        contents = rest;
    }
    Some(found)
}

fn sequence(input: &[u8]) -> Option<&[u8]> {
    let (tag, contents, _) = element(input)?;
    (tag == TAG_SEQUENCE).then_some(contents)
}

fn integer(bytes: &[u8]) -> Option<u32> {
    (bytes.len() <= 5).then(|| bytes.iter().fold(0u32, |value, &byte| (value << 8) | u32::from(byte)))
}

// MARK: - Ciphers

/// A value sealed with a password-based cipher: `SEQUENCE { SEQUENCE { algorithm, parameters }, text }`.
fn open_pbe(der: &[u8], global_salt: &[u8], primary_password: &[u8]) -> Option<Vec<u8>> {
    let outer = fields(sequence(der)?, &[TAG_SEQUENCE, TAG_OCTET_STRING])?;
    let (algorithm, cipher) = (outer[0], outer[1]);
    let (tag, oid, parameters) = element(algorithm)?;
    if tag != TAG_OID {
        return None;
    }
    let password = Sha1::new().chain_update(global_salt).chain_update(primary_password).finalize();
    if oid == OID_PBES2 {
        let parameters = fields(sequence(parameters)?, &[TAG_SEQUENCE, TAG_SEQUENCE])?;
        let derivation = fields(parameters[0], &[TAG_OID, TAG_SEQUENCE])?;
        if derivation[0] != OID_PBKDF2 {
            return None;
        }
        let (tag, salt, rest) = element(derivation[1])?;
        let (tag2, rounds, mut rest) = element(rest)?;
        if tag != TAG_OCTET_STRING || tag2 != TAG_INTEGER {
            return None;
        }
        let rounds = integer(rounds)?;
        let mut length = 32;
        let mut sha256 = false;
        while let Some((tag, value, next)) = element(rest) {
            match tag {
                TAG_INTEGER => length = integer(value)? as usize,
                TAG_SEQUENCE => sha256 = fields(value, &[TAG_OID])?.first() == Some(&OID_HMAC_SHA256),
                _ => return None,
            }
            rest = next;
        }
        if length != 32 {
            return None;
        }
        let mut key = [0u8; 32];
        if sha256 {
            pbkdf2::pbkdf2_hmac::<sha2_pbkdf2::Sha256>(&password, salt, rounds, &mut key);
        } else {
            pbkdf2::pbkdf2_hmac::<Sha1>(&password, salt, rounds, &mut key);
        }
        let scheme = fields(parameters[1], &[TAG_OID, TAG_OCTET_STRING])?;
        if scheme[0] != OID_AES256_CBC {
            return None;
        }
        return open_aes256_cbc(cipher, &key, &nss_iv(scheme[1])?);
    }
    if oid == OID_PBE_SHA1_3DES {
        let parameters = fields(sequence(parameters)?, &[TAG_OCTET_STRING, TAG_INTEGER])?;
        let entry_salt = parameters[0];
        if entry_salt.len() > 20 {
            return None;
        }
        let hmac = |key: &[u8], parts: &[&[u8]]| {
            let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(key).expect("HMAC takes any key");
            for part in parts {
                mac.update(part);
            }
            mac.finalize().into_bytes().to_vec()
        };
        let mut padded_salt = entry_salt.to_vec();
        padded_salt.resize(20, 0);
        let combined = Sha1::new().chain_update(password).chain_update(entry_salt).finalize();
        let first = hmac(&combined, &[&padded_salt, entry_salt]);
        let middle = hmac(&combined, &[&padded_salt]);
        let second = hmac(&combined, &[&middle, entry_salt]);
        let derived = [first, second].concat();
        return open_3des_cbc(cipher, &derived[..24], &derived[derived.len() - 8..]);
    }
    None
}

/// NSS writes PBES2's IV as an octet string inside the octet string: 14 bytes after `04 0E`.
fn nss_iv(bytes: &[u8]) -> Option<[u8; 16]> {
    match bytes.len() {
        16 => bytes.try_into().ok(),
        14 => [&[TAG_OCTET_STRING, 14][..], bytes].concat().try_into().ok(),
        _ => None,
    }
}

/// A compact JWE sealed with the key itself: `header..IV.text.tag`, the header as written being authenticated too.
fn open_jwe(token: &str, key: &[u8]) -> Option<Vec<u8>> {
    let base64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
    let [header, "", iv, text, tag] = token.split('.').collect::<Vec<_>>()[..] else {
        return None;
    };
    let scheme = serde_json::from_slice::<serde_json::Value>(&base64.decode(header).ok()?).ok()?;
    if scheme.get("alg")? != "dir" || scheme.get("enc")? != "A256GCM" {
        return None;
    }
    let iv: [u8; 12] = base64.decode(iv).ok()?.try_into().ok()?;
    let sealed = [base64.decode(text).ok()?, base64.decode(tag).ok()?].concat();
    let cipher = <Aes256Gcm as KeyInit>::new_from_slice(key).ok()?;
    cipher.decrypt(Nonce::from_slice(&iv), Payload { msg: &sealed, aad: header.as_bytes() }).ok()
}

/// A login's username or password: `SEQUENCE { key ID, SEQUENCE { cipher, IV }, text }`. Only a key of the cipher's own
/// length opens it, as a wrong one can leave valid padding by chance.
fn open_login_value(der: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let parts = fields(sequence(der)?, &[TAG_OCTET_STRING, TAG_SEQUENCE, TAG_OCTET_STRING])?;
    let scheme = fields(parts[1], &[TAG_OID, TAG_OCTET_STRING])?;
    match scheme[0] {
        oid if oid == OID_AES256_CBC => open_aes256_cbc(parts[2], key, scheme[1].try_into().ok()?),
        oid if oid == OID_DES_EDE3_CBC => open_3des_cbc(parts[2], key, scheme[1]),
        _ => None,
    }
}

fn open_aes256_cbc(cipher: &[u8], key: &[u8], iv: &[u8; 16]) -> Option<Vec<u8>> {
    let decryptor = cbc::Decryptor::<aes::Aes256>::new_from_slices(key, iv).ok()?;
    unpad(decryptor.decrypt_padded_vec_mut::<NoPadding>(cipher).ok()?, 16)
}

fn open_3des_cbc(cipher: &[u8], key: &[u8], iv: &[u8]) -> Option<Vec<u8>> {
    let decryptor = cbc::Decryptor::<des::TdesEde3>::new_from_slices(key, iv).ok()?;
    unpad(decryptor.decrypt_padded_vec_mut::<NoPadding>(cipher).ok()?, 8)
}

/// PKCS #7 padding, checked whole: a wrong key rarely leaves it valid.
fn unpad(mut plain: Vec<u8>, block: usize) -> Option<Vec<u8>> {
    let count = usize::from(*plain.last()?);
    if !(1..=block).contains(&count) || !plain[plain.len() - count..].iter().all(|&byte| usize::from(byte) == count) {
        return None;
    }
    plain.truncate(plain.len() - count);
    Some(plain)
}

// MARK: - Export

/// Saved passwords of a Firefox-family profile; none when a Primary Password locks them.
#[uniffi::export(name = "core_import_firefox_logins")]
pub fn import_firefox_logins(directory: String) -> Vec<CoreImportedLogin> {
    logins(Path::new(&directory)).unwrap_or_default()
}

/// Whether a Primary Password locks a Firefox-family profile's saved passwords.
#[uniffi::export(name = "core_import_firefox_logins_locked")]
pub fn import_firefox_logins_locked(directory: String) -> bool {
    logins(Path::new(&directory)) == Err(FirefoxLoginsError::PrimaryPassword)
}

#[cfg(test)]
pub(crate) mod tests {
    use super::*;
    use aes::cipher::{BlockEncryptMut, block_padding::Pkcs7};

    fn der(tag: u8, contents: &[u8]) -> Vec<u8> {
        let mut out = vec![tag];
        match contents.len() {
            length @ 0..0x80 => out.push(length as u8),
            length @ 0x80..0x100 => out.extend([0x81, length as u8]),
            length => out.extend([0x82, (length >> 8) as u8, length as u8]),
        }
        out.extend(contents);
        out
    }

    fn seq(parts: &[Vec<u8>]) -> Vec<u8> {
        der(TAG_SEQUENCE, &parts.concat())
    }

    fn seal_aes256(plain: &[u8], key: &[u8], iv: &[u8; 16]) -> Vec<u8> {
        cbc::Encryptor::<aes::Aes256>::new_from_slices(key, iv).unwrap().encrypt_padded_vec_mut::<Pkcs7>(plain)
    }

    fn seal_3des(plain: &[u8], key: &[u8], iv: &[u8]) -> Vec<u8> {
        cbc::Encryptor::<des::TdesEde3>::new_from_slices(key, iv).unwrap().encrypt_padded_vec_mut::<Pkcs7>(plain)
    }

    /// `plain` sealed with PBES2 as NSS seals it in `key4.db`.
    fn seal_pbes2(plain: &[u8], global_salt: &[u8], primary_password: &[u8]) -> Vec<u8> {
        let (salt, rounds, iv14) = ([3u8; 32], 1000u32, [5u8; 14]);
        let password = Sha1::new().chain_update(global_salt).chain_update(primary_password).finalize();
        let mut key = [0u8; 32];
        pbkdf2::pbkdf2_hmac::<sha2_pbkdf2::Sha256>(&password, &salt, rounds, &mut key);
        let iv = nss_iv(&iv14).unwrap();
        let derivation = seq(&[
            der(TAG_OID, OID_PBKDF2),
            seq(&[
                der(TAG_OCTET_STRING, &salt),
                der(TAG_INTEGER, &rounds.to_be_bytes()[2..]),
                der(TAG_INTEGER, &[32]),
                seq(&[der(TAG_OID, OID_HMAC_SHA256), der(0x05, &[])]),
            ]),
        ]);
        let scheme = seq(&[der(TAG_OID, OID_AES256_CBC), der(TAG_OCTET_STRING, &iv14)]);
        seq(&[
            seq(&[der(TAG_OID, OID_PBES2), seq(&[derivation, scheme])]),
            der(TAG_OCTET_STRING, &seal_aes256(plain, &key, &iv)),
        ])
    }

    /// `plain` sealed with NSS' SHA-1 and triple DES scheme of older profiles.
    fn seal_pbe_3des(plain: &[u8], global_salt: &[u8]) -> Vec<u8> {
        let entry_salt = [8u8; 20];
        let password = Sha1::new().chain_update(global_salt).finalize();
        let combined = Sha1::new().chain_update(password).chain_update(entry_salt).finalize();
        let hmac = |parts: &[&[u8]]| {
            let mut mac = <Hmac<Sha1> as Mac>::new_from_slice(&combined).unwrap();
            parts.iter().for_each(|part| mac.update(part));
            mac.finalize().into_bytes().to_vec()
        };
        let first = hmac(&[&entry_salt, &entry_salt]);
        let middle = hmac(&[&entry_salt]);
        let derived = [first, hmac(&[&middle, &entry_salt])].concat();
        seq(&[
            seq(&[der(TAG_OID, OID_PBE_SHA1_3DES), seq(&[der(TAG_OCTET_STRING, &entry_salt), der(TAG_INTEGER, &[1])])]),
            der(TAG_OCTET_STRING, &seal_3des(plain, &derived[..24], &derived[32..])),
        ])
    }

    fn login_value(plain: &str, key: &[u8], aes: bool) -> String {
        let scheme = if aes {
            let iv = [6u8; 16];
            (seq(&[der(TAG_OID, OID_AES256_CBC), der(TAG_OCTET_STRING, &iv)]), seal_aes256(plain.as_bytes(), key, &iv))
        } else {
            let iv = [4u8; 8];
            (
                seq(&[der(TAG_OID, OID_DES_EDE3_CBC), der(TAG_OCTET_STRING, &iv)]),
                seal_3des(plain.as_bytes(), &key[..24], &iv),
            )
        };
        let value = seq(&[der(TAG_OCTET_STRING, &[0xF8, 0, 0, 1]), scheme.0, der(TAG_OCTET_STRING, &scheme.1)]);
        base64::engine::general_purpose::STANDARD.encode(value)
    }

    /// A made-up Firefox profile with `key4.db` and `logins.json`, sealed as NSS seals them.
    pub fn write_profile(directory: &Path, primary_password: &[u8], modern: bool) {
        std::fs::create_dir_all(directory).unwrap();
        let global_salt = [1u8; 20];
        let key = [0x42u8; 32];
        let (check, sealed_key) = if modern {
            (
                seal_pbes2(b"password-check\x02\x02", &global_salt, primary_password),
                seal_pbes2(&key, &global_salt, primary_password),
            )
        } else {
            (seal_pbe_3des(b"password-check\x02\x02", &global_salt), seal_pbe_3des(&key[..24], &global_salt))
        };
        let db = rusqlite::Connection::open(directory.join("key4.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE metaData (id PRIMARY KEY UNIQUE ON CONFLICT REPLACE, item1, item2);
            CREATE TABLE nssPrivate (id PRIMARY KEY UNIQUE ON CONFLICT ABORT, a3, a11, a102);",
        )
        .unwrap();
        db.execute("INSERT INTO metaData VALUES ('password', ?1, ?2)", rusqlite::params![&global_salt[..], check])
            .unwrap();
        db.execute(
            "INSERT INTO nssPrivate VALUES (1, x'A5005A', ?1, ?2)",
            rusqlite::params![sealed_key, &[0xF8u8, 0, 0, 1][..]],
        )
        .unwrap();
        drop(db);
        let logins = serde_json::json!({ "nextId": 4, "logins": [
            { "id": 1, "hostname": "https://Accounts.Example.com", "formSubmitURL": "https://accounts.example.com",
              "encryptedUsername": login_value("ada@example.com", &key, modern),
              "encryptedPassword": login_value("correct horse", &key, modern) },
            { "id": 2, "hostname": "http://localhost:8080",
              "encryptedUsername": login_value("", &key, modern),
              "encryptedPassword": login_value("пароль", &key, modern) },
            // Not a website, and an empty password: both stay behind.
            { "id": 3, "hostname": "chrome://FirefoxAccounts",
              "encryptedUsername": login_value("sync", &key, modern),
              "encryptedPassword": login_value("token", &key, modern) },
            { "id": 4, "hostname": "https://empty.example",
              "encryptedUsername": login_value("nobody", &key, modern),
              "encryptedPassword": login_value("", &key, modern) },
        ]});
        std::fs::write(directory.join("logins.json"), logins.to_string()).unwrap();
    }

    /// Adds a key to the profile's `key4.db`, before the ones it has.
    fn add_key(directory: &Path, name: &[u8], key: &[u8]) {
        rusqlite::Connection::open(directory.join("key4.db"))
            .unwrap()
            .execute(
                "INSERT INTO nssPrivate VALUES ((SELECT MIN(id) - 1 FROM nssPrivate), ?1, ?2, NULL)",
                rusqlite::params![name, seal_pbes2(key, &[1u8; 20], b"")],
            )
            .unwrap();
    }

    fn jwe(username: &str, password: &str, key: &[u8]) -> String {
        let base64 = base64::engine::general_purpose::URL_SAFE_NO_PAD;
        let header = base64.encode(r#"{"alg":"dir","enc":"A256GCM"}"#);
        let plain = serde_json::json!({ "u": username, "p": password }).to_string();
        let sealed = <Aes256Gcm as KeyInit>::new_from_slice(key)
            .unwrap()
            .encrypt(Nonce::from_slice(&[7u8; 12]), Payload { msg: plain.as_bytes(), aad: header.as_bytes() })
            .unwrap();
        let (text, tag) = sealed.split_at(sealed.len() - 16);
        format!("{header}..{}.{}.{}", base64.encode([7u8; 12]), base64.encode(text), base64.encode(tag))
    }

    /// `logins.db` as Firefox 162 keeps it, and its key in the profile's `key4.db`.
    fn write_database(directory: &Path) {
        let key = [0x24u8; 32];
        add_key(directory, DATABASE_KEY_NAME, &key);
        let db = rusqlite::Connection::open(directory.join("logins.db")).unwrap();
        db.execute_batch(
            "CREATE TABLE loginsL (origin TEXT, secFields TEXT, timeCreated INTEGER, is_deleted TINYINT);
            CREATE TABLE loginsM (origin TEXT, secFields TEXT, timeCreated INTEGER, is_overridden TINYINT);",
        )
        .unwrap();
        for (table, origin, username, password, time, gone) in [
            ("loginsL", "http://localhost:8080", "", "пароль", 2, 0),
            ("loginsM", "https://Accounts.Example.com", "ada@example.com", "correct horse", 1, 0),
            ("loginsL", "https://deleted.example", "ada", "gone", 3, 1),
            ("loginsM", "https://deleted.example", "ada", "gone", 3, 1),
            ("loginsL", "chrome://FirefoxAccounts", "sync", "token", 4, 0),
            ("loginsL", "https://empty.example", "nobody", "", 5, 0),
        ] {
            db.execute(
                &format!("INSERT INTO {table} VALUES (?1, ?2, ?3, ?4)"),
                rusqlite::params![origin, jwe(username, password, &key), time, gone],
            )
            .unwrap();
        }
    }

    fn folder() -> std::path::PathBuf {
        std::env::temp_dir().join(format!("OpenArcFirefoxLogins-{}", crate::sync::uuid::random()))
    }

    fn expected() -> Vec<CoreImportedLogin> {
        vec![
            CoreImportedLogin {
                origin: "https://accounts.example.com".to_owned(),
                username: "ada@example.com".to_owned(),
                password: "correct horse".to_owned(),
            },
            CoreImportedLogin {
                origin: "http://localhost:8080".to_owned(),
                username: String::new(),
                password: "пароль".to_owned(),
            },
        ]
    }

    #[test]
    fn modern_profiles_open_with_pbes2_and_aes() {
        let directory = folder();
        write_profile(&directory, b"", true);
        assert_eq!(logins(&directory), Ok(expected()));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn older_profiles_open_with_triple_des() {
        let directory = folder();
        write_profile(&directory, b"", false);
        assert_eq!(logins(&directory), Ok(expected()));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    /// Firefox 144 sealed the passwords again with AES and left the triple DES key beside the new one.
    #[test]
    fn an_older_profile_brought_up_to_date_opens_with_its_newer_key() {
        let directory = folder();
        write_profile(&directory, b"", true);
        add_key(&directory, &[0xA5, 0, 0x5A], &[0x11; 24]);
        assert_eq!(logins(&directory), Ok(expected()));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn firefox_162_keeps_them_in_a_database() {
        let directory = folder();
        write_profile(&directory, b"", true);
        write_database(&directory);
        let document = serde_json::json!({ "logins": [{ "hostname": "https://old.example",
            "encryptedUsername": login_value("ada", &[0x42; 32], true),
            "encryptedPassword": login_value("before", &[0x42; 32], true) }]});
        std::fs::write(directory.join("logins.json"), document.to_string()).unwrap();
        let origins = |directory: &Path| -> Vec<String> {
            logins(directory).unwrap().into_iter().map(|login| login.origin).collect()
        };
        assert_eq!(origins(&directory), ["https://old.example"], "the database waits until Firefox moves to it");
        let active = "user_pref(\"signon.storage.rust.active\", true);\n";
        std::fs::write(directory.join("prefs.js"), active).unwrap();
        assert_eq!(logins(&directory), Ok(expected()));
        // A new profile has no older file and may be read before `prefs.js` is written.
        std::fs::remove_file(directory.join("logins.json")).unwrap();
        std::fs::remove_file(directory.join("prefs.js")).unwrap();
        assert_eq!(logins(&directory), Ok(expected()));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_primary_password_keeps_them_locked() {
        let directory = folder();
        write_profile(&directory, b"secret", true);
        assert_eq!(logins(&directory), Err(FirefoxLoginsError::PrimaryPassword));
        assert_eq!(open_keys(&directory.join("key4.db"), b"secret").map(|keys| keys[0].value.len()), Ok(32));
        assert!(import_firefox_logins(directory.to_string_lossy().into_owned()).is_empty());
        assert!(import_firefox_logins_locked(directory.to_string_lossy().into_owned()));
        std::fs::remove_dir_all(&directory).unwrap();
    }

    #[test]
    fn a_profile_without_saved_passwords_has_none() {
        let directory = folder();
        std::fs::create_dir_all(&directory).unwrap();
        assert_eq!(logins(&directory), Err(FirefoxLoginsError::Missing));
        std::fs::write(directory.join("logins.json"), r#"{"logins":[]}"#).unwrap();
        assert_eq!(logins(&directory), Ok(Vec::new()));
        std::fs::remove_dir_all(&directory).unwrap();
    }
}
