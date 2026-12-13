//! The control file's `import-sealed <home>` (Windows and Linux): a made-up Chrome profile in a home of fixtures, its
//! passwords and cookies sealed as this system's Chrome seals them with a test key, then imported as `import chrome
//! <home>` imports it. Windows seals the key with DPAPI for the signed-in user into the fixture's `Local State` and
//! adds a value behind the app-bound `v20`, which stays behind; Linux keeps one value behind `v10` and the others
//! behind `v11`. Its stand-in key stays in memory. Only a copy with a runtime suffix takes this command.

use std::path::Path;

use gpui::App;
use openarc_core::import::{
    CoreImportSource,
    sealed::ChromiumKeys,
    sealed::fixture::{CookieFixture, hashed, write_chromium_profile},
};

/// The made-up sign-ins: their site, usernames and passwords.
pub const SITE: &str = "http://openarc-import.localhost";
const LOGINS: [(&str, &str); 2] = [("imported-person", "imported-secret-1"), ("imported-other", "imported-secret-2")];
/// The made-up cookie, readable by the check's own site's pages.
const COOKIE_HOST: &str = "openarc-parity.localhost";
const COOKIE: (&str, &str) = ("imported_session", "s3ss10n");

/// Writes the profile into `home` and starts the import; `import-result` then tells what came.
pub fn import_sealed_for_check(home: &str, cx: &mut App) -> Result<(), String> {
    if crate::session::runtime_suffix(crate::launch::args()).is_none() {
        return Err("only a copy with a runtime suffix takes made-up sealed profiles".to_owned());
    }
    let parent = Path::new(home);
    if !parent.is_absolute() {
        return Err("expected an absolute fixture home".into());
    }
    let home = super::import_access::fresh_home(parent).map_err(|error| error.to_string())?;
    let home = home.to_str().ok_or("invalid fixture home")?;
    let locations = super::advanced::import_locations_in(Some(home));
    let profile = CoreImportSource::Chrome.data_directory(&locations).ok_or("no Chrome folder here")?.join("Default");
    let keys = write(&profile)?;
    super::import::import_fixture("chrome", home, Some(keys), cx)
}

#[cfg(windows)]
fn write(profile: &Path) -> Result<ChromiumKeys, String> {
    use openarc_core::import::sealed::fixture::{seal_gcm, write_windows_local_state};
    let key = [0x5Au8; 32];
    let blob = openarc_native::settings::dpapi_protect(&key).ok_or("DPAPI did not seal the test key")?;
    let state_file = profile.parent().ok_or("no data folder")?.join("Local State");
    write_windows_local_state(&state_file, &blob).map_err(|error| error.to_string())?;
    let logins: Vec<_> = LOGINS
        .iter()
        .enumerate()
        .map(|(index, (username, password))| {
            (format!("{SITE}/login"), *username, seal_gcm(b"v10", password.as_bytes(), &key, [index as u8; 12]))
        })
        .collect();
    let cookies = [
        cookie(COOKIE_HOST, COOKIE.0, seal_gcm(b"v10", &hashed(COOKIE_HOST, COOKIE.1), &key, [7; 12])),
        // Sealed with the browser's app-bound key, which only the browser opens.
        cookie(COOKIE_HOST, "bound_session", seal_gcm(b"v20", &hashed(COOKIE_HOST, "x"), &[9; 32], [8; 12])),
    ];
    write_profile(profile, &logins, &cookies)?;
    let restored = openarc_core::import::sealed::windows_key_blob(profile)
        .filter(|stored| *stored == blob)
        .and_then(|stored| openarc_native::settings::dpapi_unprotect(&stored))
        .ok_or("DPAPI did not open the test key")?;
    Ok(ChromiumKeys::Windows { key: Some(restored), unprotect: std::sync::Arc::new(|_| None) })
}

#[cfg(target_os = "linux")]
fn write(profile: &Path) -> Result<ChromiumKeys, String> {
    use openarc_core::import::sealed::{fixture::seal_cbc, linux_key};
    const SECRET: &str = "openarc-check-secret";
    let keyring = linux_key(SECRET.as_bytes());
    let fallback = linux_key(b"peanuts");
    let logins = [
        (format!("{SITE}/login"), LOGINS[0].0, seal_cbc(b"v10", LOGINS[0].1.as_bytes(), &fallback)),
        (format!("{SITE}/login"), LOGINS[1].0, seal_cbc(b"v11", LOGINS[1].1.as_bytes(), &keyring)),
    ];
    let cookies = [cookie(COOKIE_HOST, COOKIE.0, seal_cbc(b"v11", &hashed(COOKIE_HOST, COOKIE.1), &keyring))];
    write_profile(profile, &logins, &cookies)?;
    Ok(ChromiumKeys::Linux { v11: vec![keyring] })
}

fn cookie<'a>(host: &'a str, name: &'a str, sealed: Vec<u8>) -> CookieFixture<'a> {
    CookieFixture { host, name, sealed, secure: false, http_only: false }
}

fn write_profile(profile: &Path, logins: &[(String, &str, Vec<u8>)], cookies: &[CookieFixture]) -> Result<(), String> {
    let logins: Vec<(&str, &str, Vec<u8>)> =
        logins.iter().map(|(url, username, sealed)| (url.as_str(), *username, sealed.clone())).collect();
    write_chromium_profile(profile, &logins, cookies).map_err(|error| error.to_string())
}
