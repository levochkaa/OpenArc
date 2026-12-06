//! The engine's profiles: Chromium's folders in the user data folder, as the Rust core reads them (`profiles`),
//! and the folder a Space's pages keep their data in, as the Mac app's `BrowserSpaceProfileDirectories` gives it.

use std::{
    path::PathBuf,
    sync::{Mutex, OnceLock},
};

use openarc_core::profiles::{CoreProfile, CoreProfileStore, display_name};

/// The window's own profile: Favorites and every Space without one of its own use it.
pub const WINDOW_PROFILE: &str = "Default";

static ROOT: OnceLock<PathBuf> = OnceLock::new();
/// The profiles as last read: the app menus ask on every change of the window, too often for the disk.
static PROFILES: Mutex<Option<Vec<CoreProfile>>> = Mutex::new(None);

/// The user data folder, once at launch.
pub fn set_root(root: PathBuf) {
    let _ = ROOT.set(root);
}

/// The user data folder the profiles are in, once set.
pub fn root() -> Option<PathBuf> {
    ROOT.get().cloned()
}

/// The profiles there, in Chromium's order, as last read.
pub fn profiles() -> Vec<CoreProfile> {
    let mut cached = PROFILES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    cached.get_or_insert_with(read).clone()
}

/// Reads the profiles again, as a menu listing them opens.
pub fn refresh() {
    *PROFILES.lock().unwrap_or_else(std::sync::PoisonError::into_inner) = Some(read());
}

fn read() -> Vec<CoreProfile> {
    ROOT.get().map(|root| CoreProfileStore::new(root.to_string_lossy().into_owned()).profiles()).unwrap_or_default()
}

/// Makes a profile named `name`, as New Profile… does for a Space: its folder, or `None` without a user data folder.
pub fn create(name: &str) -> Option<String> {
    let root = ROOT.get()?;
    let profile = CoreProfileStore::new(root.to_string_lossy().into_owned()).create_profile(Some(name.to_owned()));
    refresh();
    Some(profile.directory_name)
}

/// The folder of a profile, the window's own included: where its extensions live.
pub fn directory(directory: &str) -> Option<String> {
    ROOT.get().map(|root| root.join(directory).to_string_lossy().into_owned())
}

/// The name a profile shows.
pub fn name(profile: &CoreProfile) -> String {
    display_name(&profile.directory_name, &profile.name)
}

/// Where the pages of a profile other than the window's keep their data; `None` for the window's own, which the
/// engine opens by itself.
pub fn path(directory: Option<&str>) -> Option<String> {
    let directory = directory.filter(|directory| *directory != WINDOW_PROFILE)?;
    ROOT.get().map(|root| root.join(directory).to_string_lossy().into_owned())
}
