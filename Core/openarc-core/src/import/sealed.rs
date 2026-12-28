//! Opening the passwords and cookies a Chromium browser seals, on each system.
//!
//! - macOS: AES-128-CBC behind `v10`, the key derived from the keychain item's secret ([`super::chromium::decrypt`]).
//! - Linux: AES-128-CBC behind `v10` with the key of the fixed secret `peanuts`, used where no keyring answers, and
//!   behind `v11` with the key of the secret the browser keeps in the Secret Service or KWallet. Both keys come from
//!   PBKDF2 with SHA-1, `saltysalt` and one round.
//! - Windows: AES-256-GCM behind `v10` (a 12-byte nonce, then the text and its 16-byte tag), the key kept in the
//!   profile's `Local State` (`os_crypt.encrypted_key`), sealed with DPAPI for the signed-in user. Values from
//!   before Chrome 80 are DPAPI blobs themselves. Chrome 127 and later seal cookies, and some versions passwords, with
//!   a second key behind `v20` that only the browser's own elevated service opens for its own executable ("app-bound
//!   encryption"): those stay behind, and the import counts them.
//!
//! The platform reads what only it can: the keyring's secret, or DPAPI's answer. The core reads the files and opens
//! the values.

use std::path::Path;

use aes::cipher::{BlockDecryptMut, KeyIvInit, block_padding::NoPadding};
use aes_gcm::{Aes256Gcm, KeyInit, aead::Aead};
use base64::Engine as _;

use super::CoreImportSource;
use super::foundation::{self as f};

/// The secret Chromium on Linux seals `v10` values with when no keyring answers.
const LINUX_FALLBACK_SECRET: &[u8] = b"peanuts";
/// What DPAPI's blobs start with: version 1 and the provider's GUID.
const DPAPI_BLOB_HEADER: [u8; 20] =
    [1, 0, 0, 0, 0xD0, 0x8C, 0x9D, 0xDF, 0x01, 0x15, 0xD1, 0x11, 0x8C, 0x7A, 0x00, 0xC0, 0x4F, 0xC2, 0x97, 0xEB];
const GCM_NONCE_LENGTH: usize = 12;

/// Opens a sealed value with an unprotect function the platform gives: DPAPI on Windows.
pub type Unprotect = std::sync::Arc<dyn Fn(&[u8]) -> Option<Vec<u8>> + Send + Sync>;

/// What opens a Chromium profile's sealed values on one system.
#[derive(Clone)]
pub enum ChromiumKeys {
    /// macOS: the key derived from the keychain item's secret.
    Mac(Vec<u8>),
    /// Linux: the keys that may have sealed `v11` values, most likely first; `v10` takes the fixed secret's.
    Linux { v11: Vec<Vec<u8>> },
    /// Windows: the AES-256-GCM key from `Local State`, and DPAPI for the oldest values.
    Windows { key: Option<Vec<u8>>, unprotect: Unprotect },
}

/// Why a value did not open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unopened {
    /// Sealed with the browser's app-bound key, which only the browser itself opens.
    AppBound,
    /// Any other reason: a wrong key, a damaged value, no key at all.
    Failed,
}

impl ChromiumKeys {
    /// The key itself, for a browser that makes the keys of its own files from it.
    pub fn own(&self) -> Option<&[u8]> {
        match self {
            Self::Mac(key) => Some(key),
            Self::Linux { v11 } => v11.first().map(Vec::as_slice),
            Self::Windows { key, .. } => key.as_deref(),
        }
    }

    /// Opens one value of `password_value` or `encrypted_value`. A value without a known prefix is plain text from an
    /// old profile, or on Windows a DPAPI blob.
    pub fn open(&self, value: &[u8]) -> Result<Vec<u8>, Unopened> {
        match self {
            Self::Mac(key) => super::chromium::decrypt(value, key).ok_or(Unopened::Failed),
            Self::Linux { v11 } => {
                if let Some(cipher) = value.strip_prefix(b"v10") {
                    return open_cbc(cipher, &linux_key(LINUX_FALLBACK_SECRET)).ok_or(Unopened::Failed);
                }
                if let Some(cipher) = value.strip_prefix(b"v11") {
                    return v11.iter().find_map(|key| open_cbc(cipher, key)).ok_or(Unopened::Failed);
                }
                Ok(value.to_vec())
            }
            Self::Windows { key, unprotect } => {
                if value.starts_with(b"v20") {
                    return Err(Unopened::AppBound);
                }
                if let Some(sealed) = value.strip_prefix(b"v10") {
                    return key.as_deref().and_then(|key| open_gcm(sealed, key)).ok_or(Unopened::Failed);
                }
                if value.starts_with(&DPAPI_BLOB_HEADER) {
                    return unprotect(value).ok_or(Unopened::Failed);
                }
                Ok(value.to_vec())
            }
        }
    }
}

/// The most of a profile's `v11` values [`ChromiumKeys::ranked_for`] tries each key on.
const RANKING_SAMPLES: usize = 200;

impl ChromiumKeys {
    /// Linux: the `v11` keys that open any of the profile's own values, the one that opens the most first. A wrong
    /// key leaves valid padding on about one value in 256, so trying every key on every value would let a few through
    /// as garbage; the browser seals them all with one key. Keys stay as they are when none opens any.
    pub fn ranked_for(self, profile_directory: &Path, passwords: bool, sign_ins: bool) -> Self {
        let Self::Linux { v11 } = self else { return self };
        let samples = v11_samples(profile_directory, passwords, sign_ins);
        let mut scored: Vec<(usize, Vec<u8>)> = v11
            .iter()
            .map(|key| (samples.iter().filter(|cipher| open_cbc(cipher, key).is_some()).count(), key.clone()))
            .filter(|(score, _)| *score > 0)
            .collect();
        if scored.is_empty() {
            return Self::Linux { v11 };
        }
        scored.sort_by_key(|(score, _)| std::cmp::Reverse(*score));
        Self::Linux { v11: scored.into_iter().map(|(_, key)| key).collect() }
    }
}

/// Up to [`RANKING_SAMPLES`] `v11` values from the profile's saved passwords and cookies, without their prefix.
fn v11_samples(profile_directory: &Path, passwords: bool, sign_ins: bool) -> Vec<Vec<u8>> {
    let read = |file: &Path, query: &str| {
        f::read_copy(file, |db| {
            let mut statement = db.prepare(query)?;
            statement.query_map([], |row| row.get::<_, Vec<u8>>(0))?.collect::<rusqlite::Result<Vec<_>>>()
        })
        .unwrap_or_default()
    };
    let limit = RANKING_SAMPLES;
    let mut samples = Vec::new();
    if passwords {
        let query = format!(
            "SELECT password_value FROM logins WHERE substr(password_value, 1, 3) = CAST('v11' AS BLOB) LIMIT {limit}"
        );
        for file in super::chromium::LOGIN_FILES {
            samples.extend(read(&profile_directory.join(file), &query));
        }
    }
    if sign_ins {
        let query = format!(
            "SELECT encrypted_value FROM cookies WHERE substr(encrypted_value, 1, 3) = CAST('v11' AS BLOB) LIMIT {limit}"
        );
        samples.extend(read(&cookies_file(profile_directory), &query));
    }
    samples.truncate(limit);
    samples.into_iter().map(|value| value[3..].to_vec()).collect()
}

fn cookies_file(profile_directory: &Path) -> std::path::PathBuf {
    let network = profile_directory.join("Network/Cookies");
    if f::exists(&network) { network } else { profile_directory.join("Cookies") }
}

/// Whether the browser is running and holds the profile's cookies: on Windows it opens them for itself alone, so
/// nobody else can even copy the file until it quits.
pub fn sign_ins_in_use(profile_directory: &Path) -> bool {
    /// `ERROR_SHARING_VIOLATION` and `ERROR_LOCK_VIOLATION`.
    const HELD: [i32; 2] = [32, 33];
    cfg!(windows)
        && std::fs::File::open(cookies_file(profile_directory))
            .is_err_and(|error| error.raw_os_error().is_some_and(|code| HELD.contains(&code)))
}

/// The key Chromium on Linux derives from a secret: PBKDF2 with SHA-1, `saltysalt`, one round.
pub fn linux_key(secret: &[u8]) -> Vec<u8> {
    let mut key = [0u8; 16];
    pbkdf2::pbkdf2_hmac::<sha1::Sha1>(secret, b"saltysalt", 1, &mut key);
    key.to_vec()
}

/// The keys for `v11` values from the keyring's secrets, in order, and the empty secret's last: Chromium seals with
/// that one when the keyring gave it an empty secret.
pub fn linux_keys(secrets: &[Vec<u8>]) -> Vec<Vec<u8>> {
    let mut keys: Vec<Vec<u8>> = secrets.iter().map(|secret| linux_key(secret)).collect();
    let empty = linux_key(b"");
    if !keys.contains(&empty) {
        keys.push(empty);
    }
    keys
}

/// AES-128-CBC with a blank initialization vector and PKCS #7 padding, checked whole: on Linux a value may be tried
/// with several keys, and a wrong one rarely leaves valid padding.
fn open_cbc(cipher: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    let key: [u8; 16] = key.try_into().ok()?;
    if cipher.is_empty() || !cipher.len().is_multiple_of(16) {
        return None;
    }
    let decryptor = cbc::Decryptor::<aes::Aes128>::new(&key.into(), &[0x20u8; 16].into());
    let mut plain = decryptor.decrypt_padded_vec_mut::<NoPadding>(cipher).ok()?;
    let count = usize::from(*plain.last()?);
    if !(1..=16).contains(&count) || !plain[plain.len() - count..].iter().all(|&byte| usize::from(byte) == count) {
        return None;
    }
    plain.truncate(plain.len() - count);
    Some(plain)
}

/// AES-256-GCM: the nonce, then the text with its tag.
fn open_gcm(sealed: &[u8], key: &[u8]) -> Option<Vec<u8>> {
    if key.len() != 32 || sealed.len() < GCM_NONCE_LENGTH + 16 {
        return None;
    }
    let (nonce, cipher) = sealed.split_at(GCM_NONCE_LENGTH);
    Aes256Gcm::new_from_slice(key).ok()?.decrypt(nonce.into(), cipher).ok()
}

// MARK: - Windows' key

/// The `Local State` beside a profile: in its parent, the browser's data folder, or in the profile's own folder for a
/// browser that keeps a single profile there (Opera).
fn local_state(profile_directory: &Path) -> Option<serde_json::Value> {
    let candidates = [Some(profile_directory), profile_directory.parent()];
    candidates
        .into_iter()
        .flatten()
        .find_map(|folder| f::contents(&folder.join("Local State")).as_deref().and_then(f::parse_json))
}

fn os_crypt_value(profile_directory: &Path, name: &str) -> Option<Vec<u8>> {
    let state = local_state(profile_directory)?;
    let encoded = f::string(f::object(state.get("os_crypt"))?.get(name))?;
    base64::engine::general_purpose::STANDARD.decode(encoded).ok()
}

/// The DPAPI blob that holds a Windows profile's AES key: `os_crypt.encrypted_key` without its `DPAPI` prefix.
pub fn windows_key_blob(profile_directory: &Path) -> Option<Vec<u8>> {
    os_crypt_value(profile_directory, "encrypted_key")?.strip_prefix(b"DPAPI").map(<[u8]>::to_vec)
}

/// Whether the browser also keeps an app-bound key (`os_crypt.app_bound_encrypted_key`), so some of its values may
/// stay behind.
pub fn has_app_bound_key(profile_directory: &Path) -> bool {
    os_crypt_value(profile_directory, "app_bound_encrypted_key").is_some_and(|key| key.starts_with(b"APPB"))
}

// MARK: - Linux' keyring entries

/// A Linux keyring entry a Chromium browser may keep its secret in: the Secret Service item's label (also KWallet's
/// key) and the KWallet folder.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LinuxKeyringEntry {
    pub label: String,
    pub kwallet_folder: String,
    /// The Secret Service item's `application` attribute.
    pub application: String,
}

impl CoreImportSource {
    /// The keyring entries the browser's Linux build may keep its secret under, most likely first: builds with
    /// Google's branding use Chrome's names, others Chromium's unless they changed them.
    pub fn linux_keyring_entries(self) -> Vec<LinuxKeyringEntry> {
        let entry = |name: &str| LinuxKeyringEntry {
            label: format!("{name} Safe Storage"),
            kwallet_folder: format!("{name} Keys"),
            application: name.to_lowercase(),
        };
        let names: &[&str] = match self {
            Self::Chrome | Self::Vivaldi => &["Chrome", "Chromium"],
            Self::Brave => &["Brave", "Chromium"],
            Self::Edge => &["Microsoft Edge", "Chromium"],
            Self::Opera | Self::OperaGx => &["Opera", "Chromium"],
            Self::Yandex => &["Yandex", "Chromium"],
            Self::Chromium | Self::Helium => &["Chromium"],
            _ if self.keychain_service().is_some() => &["Chromium"],
            _ => &[],
        };
        names.iter().map(|name| entry(name)).collect()
    }
}

/// How many of a profile's saved passwords and cookies are sealed with an app-bound key.
pub fn app_bound_count(profile_directory: &Path, passwords: bool, sign_ins: bool) -> usize {
    let count = |file: &Path, query: &str| {
        f::read_copy(file, |db| db.query_row(query, [], |row| row.get::<_, i64>(0))).unwrap_or(0) as usize
    };
    let mut total = 0;
    if passwords {
        for file in super::chromium::LOGIN_FILES {
            total += count(
                &profile_directory.join(file),
                "SELECT COUNT(*) FROM logins WHERE blacklisted_by_user = 0 AND substr(password_value, 1, 3) = CAST('v20' AS BLOB)",
            );
        }
    }
    if sign_ins {
        total += count(
            &cookies_file(profile_directory),
            "SELECT COUNT(*) FROM cookies WHERE substr(encrypted_value, 1, 3) = CAST('v20' AS BLOB)",
        );
    }
    total
}

/// Made-up Chromium profiles with values sealed as each system seals them, for the core's tests and the shell's
/// checks (`import-sealed` in its control file). Never the person's data.
pub mod fixture {
    use std::path::Path;

    use aes::cipher::{BlockEncryptMut, KeyIvInit, block_padding::Pkcs7};
    use aes_gcm::{Aes256Gcm, KeyInit, aead::Aead};

    /// A cookie of a made-up profile.
    pub struct CookieFixture<'a> {
        pub host: &'a str,
        pub name: &'a str,
        pub sealed: Vec<u8>,
        pub secure: bool,
        pub http_only: bool,
    }

    /// A value sealed as Chromium on macOS and Linux seals it: AES-128-CBC behind `prefix`.
    pub fn seal_cbc(prefix: &[u8], plain: &[u8], key: &[u8]) -> Vec<u8> {
        let encryptor = cbc::Encryptor::<aes::Aes128>::new(key.into(), &[0x20u8; 16].into());
        let mut sealed = prefix.to_vec();
        sealed.extend(encryptor.encrypt_padded_vec_mut::<Pkcs7>(plain));
        sealed
    }

    /// A value sealed as Chromium on Windows seals it: AES-256-GCM behind `prefix`, with the nonce given.
    pub fn seal_gcm(prefix: &[u8], plain: &[u8], key: &[u8], nonce: [u8; 12]) -> Vec<u8> {
        let cipher =
            Aes256Gcm::new_from_slice(key).expect("a 32-byte key").encrypt(&nonce.into(), plain).expect("sealed");
        let mut sealed = prefix.to_vec();
        sealed.extend(nonce);
        sealed.extend(cipher);
        sealed
    }

    /// Adds Windows' keys to the browser's `Local State` (made when missing): `os_crypt.encrypted_key` with the DPAPI
    /// blob given, and a made-up app-bound key.
    pub fn write_windows_local_state(file: &Path, dpapi_blob: &[u8]) -> std::io::Result<()> {
        use base64::Engine as _;
        let mut state: serde_json::Value = std::fs::read(file)
            .ok()
            .and_then(|bytes| serde_json::from_slice(&bytes).ok())
            .filter(serde_json::Value::is_object)
            .unwrap_or_else(|| serde_json::json!({}));
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        state["os_crypt"] = serde_json::json!({
            "encrypted_key": encode(&[&b"DPAPI"[..], dpapi_blob].concat()),
            "app_bound_encrypted_key": encode(b"APPB-made-up"),
        });
        if let Some(folder) = file.parent() {
            std::fs::create_dir_all(folder)?;
        }
        std::fs::write(file, state.to_string())
    }

    /// A cookie's value as version 24 seals it: the SHA-256 of its host first.
    pub fn hashed(host: &str, value: &str) -> Vec<u8> {
        use sha2::Digest as _;
        [sha2::Sha256::digest(host.as_bytes()).to_vec(), value.as_bytes().to_vec()].concat()
    }

    /// Writes `Login Data` and `Network/Cookies` (version 24) into `profile` with the sealed values given: the
    /// sign-ins as address, username and sealed password; the cookies expiring in 2100.
    pub fn write_chromium_profile(
        profile: &Path,
        logins: &[(&str, &str, Vec<u8>)],
        cookies: &[CookieFixture],
    ) -> rusqlite::Result<()> {
        // A browser profile needs Preferences for discovery even when it has no history or bookmarks.
        let parent = profile.parent().ok_or_else(|| rusqlite::Error::InvalidPath(profile.into()))?;
        std::fs::create_dir_all(parent)
            .and_then(|()| std::fs::create_dir(profile))
            .and_then(|()| std::fs::create_dir(profile.join("Network")))
            .map_err(|_| rusqlite::Error::InvalidPath(profile.into()))?;
        std::fs::write(profile.join("Preferences"), "{}").map_err(|_| rusqlite::Error::InvalidPath(profile.into()))?;
        let db = rusqlite::Connection::open(profile.join("Login Data"))?;
        db.execute_batch(
            "CREATE TABLE logins (origin_url TEXT, username_value TEXT, password_value BLOB,
            blacklisted_by_user INTEGER DEFAULT 0)",
        )?;
        for (url, username, sealed) in logins {
            db.execute(
                "INSERT INTO logins (origin_url, username_value, password_value) VALUES (?1, ?2, ?3)",
                rusqlite::params![url, username, sealed],
            )?;
        }
        drop(db);
        let db = rusqlite::Connection::open(profile.join("Network/Cookies"))?;
        db.execute_batch(
            "CREATE TABLE meta (key TEXT, value TEXT);
            INSERT INTO meta VALUES ('version', '24');
            CREATE TABLE cookies (host_key TEXT, name TEXT, value TEXT, encrypted_value BLOB, path TEXT,
            expires_utc INTEGER, is_secure INTEGER, is_httponly INTEGER, samesite INTEGER, top_frame_site_key TEXT)",
        )?;
        // 2100-01-01 in Chromium's clock.
        let expires = (4_102_444_800i64 + 11_644_473_600) * 1_000_000;
        for cookie in cookies {
            db.execute(
                "INSERT INTO cookies VALUES (?1, ?2, '', ?3, '/', ?4, ?5, ?6, 1, '')",
                rusqlite::params![cookie.host, cookie.name, cookie.sealed, expires, cookie.secure, cookie.http_only],
            )?;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::fixture::{CookieFixture, hashed, seal_cbc, seal_gcm, write_chromium_profile};
    use super::*;

    fn cookie(host: &str, sealed: Vec<u8>) -> CookieFixture<'_> {
        CookieFixture { host, name: "sid", sealed, secure: true, http_only: true }
    }

    fn no_dpapi() -> Unprotect {
        std::sync::Arc::new(|_| None)
    }

    #[test]
    fn linux_opens_v10_with_the_fixed_secret_and_v11_with_the_keyrings() {
        let keyring = linux_key(b"keyring-secret");
        let keys = ChromiumKeys::Linux { v11: linux_keys(&[b"other".to_vec(), b"keyring-secret".to_vec()]) };
        assert_eq!(keys.open(&seal_cbc(b"v10", b"hunter2", &linux_key(b"peanuts"))), Ok(b"hunter2".to_vec()));
        assert_eq!(keys.open(&seal_cbc(b"v11", b"swordfish", &keyring)), Ok(b"swordfish".to_vec()));
        // The empty secret's key is always tried last.
        assert_eq!(keys.open(&seal_cbc(b"v11", b"empty", &linux_key(b""))), Ok(b"empty".to_vec()));
        let alone = ChromiumKeys::Linux { v11: vec![keyring.clone()] };
        assert_eq!(alone.open(&seal_cbc(b"v11", b"lost", &linux_key(b"unknown"))), Err(Unopened::Failed));
        assert_eq!(keys.open(b"plain"), Ok(b"plain".to_vec()));
        assert_eq!(keys.open(b"v11abc"), Err(Unopened::Failed));
    }

    #[test]
    fn linux_ranks_the_key_that_opens_the_profiles_values_first() {
        let profile = std::env::temp_dir().join(format!("OpenArcSealedRank-{}", crate::sync::uuid::random()));
        std::fs::create_dir_all(&profile).unwrap();
        let right = linux_key(b"right");
        let db = rusqlite::Connection::open(profile.join("Login Data")).unwrap();
        db.execute_batch("CREATE TABLE logins (password_value BLOB, blacklisted_by_user INTEGER DEFAULT 0)").unwrap();
        for index in 0..40 {
            db.execute(
                "INSERT INTO logins (password_value) VALUES (?1)",
                [seal_cbc(b"v11", format!("p{index}").as_bytes(), &right)],
            )
            .unwrap();
        }
        drop(db);
        let keys = ChromiumKeys::Linux { v11: linux_keys(&[b"wrong".to_vec(), b"right".to_vec()]) }
            .ranked_for(&profile, true, true);
        let ChromiumKeys::Linux { v11 } = &keys else { unreachable!() };
        assert_eq!(v11.first(), Some(&right));
        assert!(!v11.contains(&linux_key(b"")));
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn windows_opens_gcm_and_dpapi_values_and_leaves_app_bound_ones() {
        let key = [7u8; 32];
        let unprotect: Unprotect =
            std::sync::Arc::new(|blob: &[u8]| blob.strip_prefix(&DPAPI_BLOB_HEADER).map(<[u8]>::to_vec));
        let keys = ChromiumKeys::Windows { key: Some(key.to_vec()), unprotect };
        assert_eq!(keys.open(&seal_gcm(b"v10", b"hunter2", &key, [1; 12])), Ok(b"hunter2".to_vec()));
        let mut tampered = seal_gcm(b"v10", b"hunter2", &key, [1; 12]);
        *tampered.last_mut().unwrap() ^= 1;
        assert_eq!(keys.open(&tampered), Err(Unopened::Failed));
        assert_eq!(keys.open(&seal_gcm(b"v20", b"bound", &[9; 32], [2; 12])), Err(Unopened::AppBound));
        let mut old = DPAPI_BLOB_HEADER.to_vec();
        old.extend(b"from 2019");
        assert_eq!(keys.open(&old), Ok(b"from 2019".to_vec()));
        let keyless = ChromiumKeys::Windows { key: None, unprotect: no_dpapi() };
        assert_eq!(keyless.open(&seal_gcm(b"v10", b"hunter2", &key, [1; 12])), Err(Unopened::Failed));
    }

    #[test]
    fn a_windows_profile_brings_its_gcm_values_and_counts_the_app_bound_ones() {
        let home = std::env::temp_dir().join(format!("OpenArcSealedWindows-{}", crate::sync::uuid::random()));
        let profile = home.join("User Data/Default");
        let key = [0x31u8; 32];
        // DPAPI stands in as a header before the key.
        let mut blob = DPAPI_BLOB_HEADER.to_vec();
        blob.extend(key);
        super::fixture::write_windows_local_state(&home.join("User Data/Local State"), &blob).unwrap();
        write_chromium_profile(
            &profile,
            &[
                ("https://example.com/login", "ada", seal_gcm(b"v10", b"hunter2", &key, [1; 12])),
                ("https://bound.example/", "bob", seal_gcm(b"v20", b"bound", &[2; 32], [2; 12])),
            ],
            &[
                cookie(".example.com", seal_gcm(b"v10", &hashed(".example.com", "s3ss10n"), &key, [3; 12])),
                cookie(".bound.example", seal_gcm(b"v20", &hashed(".bound.example", "x"), &[2; 32], [4; 12])),
            ],
        )
        .unwrap();
        let unprotect: Unprotect =
            std::sync::Arc::new(|blob: &[u8]| blob.strip_prefix(&DPAPI_BLOB_HEADER).map(<[u8]>::to_vec));
        let opened_key = windows_key_blob(&profile).and_then(|blob| unprotect(&blob));
        let keys = ChromiumKeys::Windows { key: opened_key, unprotect };
        let logins = super::super::chromium::logins_with(&profile, &keys);
        assert_eq!(logins.len(), 1);
        assert_eq!((logins[0].origin.as_str(), logins[0].password.as_str()), ("https://example.com", "hunter2"));
        let cookies = super::super::chromium::cookies_with(&profile, &keys, 1_800_000_000.0);
        assert_eq!(cookies.len(), 1);
        assert_eq!((cookies[0].host.as_str(), cookies[0].value.as_str()), (".example.com", "s3ss10n"));
        assert!(has_app_bound_key(&profile));
        assert_eq!(app_bound_count(&profile, true, true), 2);
        assert_eq!(app_bound_count(&profile, true, false), 1);
        assert_eq!(app_bound_count(&profile, false, true), 1);
        assert_eq!(app_bound_count(&profile, false, false), 0);
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn a_sealed_profile_is_discoverable_without_history_or_bookmarks() {
        use crate::import::{CoreImportLocations, sources::ImportPlatform};
        for platform in [ImportPlatform::Windows, ImportPlatform::Linux] {
            ImportPlatform::reading_as(platform, || {
                let home = std::env::temp_dir().join(format!("OpenArcCheck-{}", crate::sync::uuid::random()));
                let locations = CoreImportLocations {
                    home: home.to_string_lossy().into_owned(),
                    application_support: home.join("config").to_string_lossy().into_owned(),
                };
                let source = CoreImportSource::Chrome;
                let profile = source.data_directory(&locations).unwrap().join("Default");
                write_chromium_profile(&profile, &[], &[]).unwrap();
                assert!(write_chromium_profile(&profile, &[], &[]).is_err());
                let found = source.import_profiles(&locations);
                assert_eq!(found.len(), 1);
                assert_eq!(Path::new(&found[0].directory), profile);
                std::fs::remove_dir_all(home).unwrap();
            });
        }
    }

    #[test]
    fn a_linux_profile_brings_its_v10_and_v11_values() {
        let profile = std::env::temp_dir().join(format!("OpenArcSealedLinux-{}", crate::sync::uuid::random()));
        let keyring = linux_key(b"keyring-secret");
        write_chromium_profile(
            &profile,
            &[
                ("https://old.example/", "ada", seal_cbc(b"v10", b"from peanuts", &linux_key(b"peanuts"))),
                ("https://new.example/", "bob", seal_cbc(b"v11", b"from the keyring", &keyring)),
            ],
            &[cookie(".new.example", seal_cbc(b"v11", &hashed(".new.example", "cookie"), &keyring))],
        )
        .unwrap();
        assert_eq!(v11_samples(&profile, false, false).len(), 0);
        assert_eq!(v11_samples(&profile, true, false).len(), 1);
        assert_eq!(v11_samples(&profile, false, true).len(), 1);
        assert_eq!(v11_samples(&profile, true, true).len(), 2);
        let keys =
            ChromiumKeys::Linux { v11: linux_keys(&[b"keyring-secret".to_vec()]) }.ranked_for(&profile, true, true);
        let passwords: Vec<String> =
            super::super::chromium::logins_with(&profile, &keys).into_iter().map(|login| login.password).collect();
        assert_eq!(passwords, ["from peanuts", "from the keyring"]);
        let cookies = super::super::chromium::cookies_with(&profile, &keys, 1_800_000_000.0);
        assert_eq!(cookies.iter().map(|cookie| cookie.value.as_str()).collect::<Vec<_>>(), ["cookie"]);
        assert_eq!(app_bound_count(&profile, true, true), 0);
        std::fs::remove_dir_all(&profile).unwrap();
    }

    #[test]
    fn local_state_gives_the_dpapi_blob_and_the_app_bound_key() {
        let home = std::env::temp_dir().join(format!("OpenArcSealedTest-{}", crate::sync::uuid::random()));
        let profile = home.join("User Data/Default");
        std::fs::create_dir_all(&profile).unwrap();
        let encode = |bytes: &[u8]| base64::engine::general_purpose::STANDARD.encode(bytes);
        let state = serde_json::json!({ "os_crypt": {
            "encrypted_key": encode(b"DPAPIblob"),
            "app_bound_encrypted_key": encode(b"APPBbound"),
        }});
        std::fs::write(home.join("User Data/Local State"), state.to_string()).unwrap();
        assert_eq!(windows_key_blob(&profile).as_deref(), Some(&b"blob"[..]));
        assert!(has_app_bound_key(&profile));
        // Opera keeps `Local State` in the profile's own folder.
        std::fs::write(profile.join("Local State"), r#"{"os_crypt":{"encrypted_key":"bm9wZQ=="}}"#).unwrap();
        assert_eq!(windows_key_blob(&profile), None);
        assert!(!has_app_bound_key(&profile));
        std::fs::remove_dir_all(&home).unwrap();
    }

    #[test]
    fn keyring_entries_follow_each_builds_names() {
        let labels = |source: CoreImportSource| -> Vec<String> {
            source.linux_keyring_entries().into_iter().map(|entry| entry.label).collect()
        };
        assert_eq!(labels(CoreImportSource::Chrome), ["Chrome Safe Storage", "Chromium Safe Storage"]);
        assert_eq!(labels(CoreImportSource::Chromium), ["Chromium Safe Storage"]);
        assert_eq!(CoreImportSource::Brave.linux_keyring_entries()[0].kwallet_folder, "Brave Keys");
        assert_eq!(CoreImportSource::Brave.linux_keyring_entries()[0].application, "brave");
        assert!(CoreImportSource::Firefox.linux_keyring_entries().is_empty());
    }

    #[cfg(windows)]
    #[test]
    fn cookies_a_running_browser_holds_are_noticed() {
        use std::os::windows::fs::OpenOptionsExt;
        let folder = std::env::temp_dir().join(format!("openarc-held-cookies-{}", std::process::id()));
        std::fs::create_dir_all(folder.join("Network")).unwrap();
        let file = folder.join("Network/Cookies");
        std::fs::write(&file, b"").unwrap();
        assert!(!sign_ins_in_use(&folder));
        let held = std::fs::OpenOptions::new().read(true).share_mode(0).open(&file).unwrap();
        assert!(sign_ins_in_use(&folder));
        drop(held);
        std::fs::remove_dir_all(folder).unwrap();
    }
}
