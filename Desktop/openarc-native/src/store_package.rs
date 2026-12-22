//! Windows: the Microsoft Store's package (docs/releasing.md#microsoft-store). Its processes carry the package's
//! identity, and Windows treats them apart in ways the app has to follow:
//!
//! - the Store installs the updates, so the app has no updater;
//! - new files under `AppData` go to a private folder that Windows shows merged with the real one, and files of an
//!   installed copy there are opened as they are: the Store's copy names its own folder instead for its data, its
//!   chats and the config folder, so it never writes into that copy's profile and Explorer opens what the app reads;
//! - a shortcut in the Start menu is such a private file, which Explorer never sees: installed sites get theirs on
//!   the desktop (`web_app_launcher`);
//! - the program's own path changes with every update and cannot be started from outside: shortcuts, the jump list and
//!   relaunches start the package's execution alias;
//! - the manifest registers the links and files it opens, not the registry (`default_browser_windows`).

use std::path::PathBuf;

/// The Store's address of OpenArc (its product ID in `script/windows/msstore.env`), which its app opens.
pub const STORE_PAGE: &str = "ms-windows-store://pdp/?ProductId=9PJ5NL6V4GZB";

#[cfg(windows)]
mod identity {
    use std::sync::OnceLock;

    use windows_sys::Win32::Storage::Packaging::Appx::{GetCurrentApplicationUserModelId, GetCurrentPackageFamilyName};

    /// Names are shorter than this (PACKAGE_FAMILY_NAME_MAX_LENGTH is 64, APPLICATION_USER_MODEL_ID_MAX_LENGTH 130).
    const LENGTH: usize = 256;

    fn read(name: unsafe extern "system" fn(*mut u32, *mut u16) -> u32) -> Option<String> {
        let mut buffer = [0u16; LENGTH];
        let mut length = LENGTH as u32;
        // SAFETY: a buffer of `length` characters; without a package the call only answers an error.
        if unsafe { name(&mut length, buffer.as_mut_ptr()) } != 0 {
            return None;
        }
        // The length counts the terminator.
        Some(String::from_utf16_lossy(buffer.get(..(length as usize).saturating_sub(1))?))
            .filter(|name| !name.is_empty())
    }

    pub fn family_name() -> Option<&'static str> {
        static NAME: OnceLock<Option<String>> = OnceLock::new();
        NAME.get_or_init(|| read(GetCurrentPackageFamilyName)).as_deref()
    }

    pub fn app_user_model_id() -> Option<&'static str> {
        static NAME: OnceLock<Option<String>> = OnceLock::new();
        NAME.get_or_init(|| read(GetCurrentApplicationUserModelId)).as_deref()
    }
}

#[cfg(windows)]
pub use identity::{app_user_model_id, family_name};

/// The package's family name, in the Store's copy alone.
#[cfg(not(windows))]
pub fn family_name() -> Option<&'static str> {
    None
}

/// Whether this process belongs to the Store's package.
pub fn packaged() -> bool {
    family_name().is_some()
}

fn local_app_data() -> Option<PathBuf> {
    std::env::var_os("LOCALAPPDATA").map(PathBuf::from)
}

/// What stands for `%APPDATA%` and `%LOCALAPPDATA%` in the package: a real folder, the same one for Explorer, an editor
/// and the app.
pub fn app_data() -> Option<PathBuf> {
    Some(local_app_data()?.join("Packages").join(family_name()?).join("LocalCache"))
}

/// [`app_data`] as a person can type it into Explorer.
pub fn app_data_name() -> Option<String> {
    Some(format!("%LOCALAPPDATA%\\Packages\\{}\\LocalCache", family_name()?))
}

/// The package's own data folder, which Windows deletes with the app.
pub fn data_directory() -> Option<PathBuf> {
    Some(app_data()?.join("OpenArc"))
}

/// The package's execution alias, which starts the installed version from anywhere. The one in the package's own
/// folder, not `WindowsApps\openarc.exe` above it, which another package may claim.
pub fn program() -> Option<PathBuf> {
    Some(local_app_data()?.join("Microsoft\\WindowsApps").join(family_name()?).join("openarc.exe"))
}
