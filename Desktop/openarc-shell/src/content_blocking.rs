//! The built-in blocker, as the Mac app runs it (`BrowserContentBlocking.swift`, `BrowserFilterListUpdater.swift`):
//! the settings kept where the Mac app keeps them, a filter engine per list turned on (the last download the Mac app
//! made, else the copy in the app), and the core's blocker that the engine asks for every request and every frame's
//! hiding styles. Downloads of newer lists stay with the Mac app, which shares the folder.

use std::{
    collections::HashSet,
    path::PathBuf,
    sync::{Arc, LazyLock, Mutex},
};

use openarc_core::content_blocking::{
    CoreFilterEngine,
    blocker::{CoreContentBlocker, CoreContentBlockingSettings, CoreFilterListKind},
};

/// Where the Mac app keeps the blocker's settings.
pub const SETTINGS_KEY: &str = "browser.settings.contentBlocking";

static BLOCKER: LazyLock<Arc<CoreContentBlocker>> = LazyLock::new(CoreContentBlocker::new);
/// The lists read or being read, so each loads once.
static LOADED: Mutex<Vec<CoreFilterListKind>> = Mutex::new(Vec::new());

/// The blocker's settings as stored, or its defaults.
pub fn stored_settings() -> CoreContentBlockingSettings {
    openarc_native::defaults_data(SETTINGS_KEY)
        .and_then(|data| openarc_core::preferences::content_blocking_settings_read(data.into()))
        .unwrap_or_default()
}

/// Follows the stored settings: the blocker takes them and the lists they turn on load away from the main thread.
/// Call it at launch and after the settings change.
pub fn reload_settings() {
    apply(stored_settings());
}

/// The lists the settings turn on.
pub fn enabled_kinds() -> Vec<CoreFilterListKind> {
    enabled_kinds_of(&BLOCKER.settings())
}

/// The lists `settings` turn on.
pub fn enabled_kinds_of(settings: &CoreContentBlockingSettings) -> Vec<CoreFilterListKind> {
    CoreFilterListKind::ALL
        .into_iter()
        .filter(|kind| match kind {
            CoreFilterListKind::Ads => settings.blocks_ads,
            CoreFilterListKind::Trackers => settings.blocks_trackers,
            CoreFilterListKind::CookieBanners => settings.blocks_cookie_banners,
        })
        .collect()
}

/// The lists that block on a page at `url`: those turned on, less those its site is allowed.
pub fn enabled_kinds_for(url: &str) -> Vec<CoreFilterListKind> {
    BLOCKER.settings().kinds_for(url)
}

fn apply(settings: CoreContentBlockingSettings) {
    let enabled = enabled_kinds_of(&settings);
    BLOCKER.update(settings);
    // WebKit's pages block with the same lists, compiled as its content rules, and Ladybird's with its own blocker.
    #[cfg(target_os = "macos")]
    {
        crate::engine::webkit::content_rules_changed();
        crate::engine::ladybird_content_blocker_changed();
    }
    // The system's web view on Linux blocks with the same content rules (WebKitGTK).
    #[cfg(not(target_os = "macos"))]
    crate::engine::webkit::content_rules_changed();
    // Ladybird's process on Linux and Windows blocks with its own blocker, as the Mac's does.
    #[cfg(any(target_os = "linux", windows))]
    crate::engine::ladybird_content_blocker_changed();
    let mut loaded = LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let new: HashSet<CoreFilterListKind> = enabled.into_iter().filter(|kind| !loaded.contains(kind)).collect();
    if new.is_empty() {
        return;
    }
    loaded.extend(new.iter().copied());
    drop(loaded);
    std::thread::Builder::new()
        .name("filter lists".into())
        .spawn(move || {
            for kind in new {
                match list_text(kind) {
                    Some(text) => BLOCKER.install(kind, Some(CoreFilterEngine::from_text(text))),
                    None => {
                        log::error!("filter list {} missing", kind.raw_value());
                        LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|k| *k != kind);
                    }
                }
            }
        })
        .ok();
}

/// Whether a page's request should not load; `resource_type` numbers resources as CEF's `cef_resource_type_t`.
pub fn should_block(url: &str, source_url: Option<&str>, document_url: &str, resource_type: i64) -> bool {
    let Some(kind) = i32::try_from(resource_type).ok().and_then(openarc_core::content_blocking::blocker::resource_type)
    else {
        return false;
    };
    BLOCKER.should_block(url.to_owned(), source_url.map(str::to_owned), document_url.to_owned(), kind)
}

/// The sites only profiles that keep another ad blocker show: the blocker leaves their pages alone.
pub fn set_exempt_hosts(hosts: Vec<String>) {
    BLOCKER.set_exempt_hosts(hosts);
}

/// The profiles that keep an ad-blocking extension instead of the built-in blocker, by folder (the Mac app's
/// `adBlockerOffProfiles`).
pub const AD_BLOCKER_OFF_PROFILES: &str = "browser.settings.adBlockerOffProfiles";

pub fn ad_blocker_off_profiles() -> Vec<String> {
    openarc_native::defaults_strings(AD_BLOCKER_OFF_PROFILES)
}

/// The script that hides the lists' elements in a frame's new document, or `None` when it hides nothing.
pub fn hiding_script(frame_url: &str, document_url: &str, main_frame: bool) -> Option<String> {
    BLOCKER.hiding_script(frame_url.to_owned(), document_url.to_owned(), main_frame)
}

/// The list's file name in the Mac app's folder of downloads, and its copy in the app.
fn file_names(kind: CoreFilterListKind) -> (&'static str, &'static str) {
    match kind {
        CoreFilterListKind::Ads => ("ads.txt", "filter-list-easylist.txt"),
        CoreFilterListKind::Trackers => ("trackers.txt", "filter-list-easyprivacy.txt"),
        CoreFilterListKind::CookieBanners => ("cookieBanners.txt", "filter-list-easylist-cookie.txt"),
    }
}

/// Adblock Plus lists open with their syntax header; an error page does not.
fn looks_like_filter_list(text: &str) -> bool {
    text.starts_with("[Adblock Plus") && text.len() > 10_000
}

/// The list text an engine starts from: the Mac app's last download, else the app's own copy.
pub fn list_text(kind: CoreFilterListKind) -> Option<String> {
    let (downloaded, bundled) = file_names(kind);
    let download = std::env::var_os("HOME")
        .map(|home| PathBuf::from(home).join("Library/Application Support/OpenArc/Filter Lists").join(downloaded));
    if let Some(text) = download.and_then(|path| std::fs::read_to_string(path).ok())
        && looks_like_filter_list(&text)
    {
        return Some(text);
    }
    resource_directories().into_iter().find_map(|directory| std::fs::read_to_string(directory.join(bundled)).ok())
}

/// The app's resources: the bundle's on macOS, beside the program elsewhere, and the source tree's for a build run
/// in place.
fn resource_directories() -> Vec<PathBuf> {
    let mut directories = Vec::new();
    if let Ok(program) = std::env::current_exe() {
        if let Some(contents) =
            program.ancestors().find(|folder| folder.file_name().is_some_and(|name| name == "Contents"))
        {
            directories.push(contents.join("Resources"));
        }
        if let Some(folder) = program.parent() {
            directories.push(folder.to_path_buf());
        }
    }
    directories.push(std::path::Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Sources/Browser/Resources"));
    directories
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_list_reads_from_the_source_tree_and_blocks_its_rules() {
        let text = list_text(CoreFilterListKind::Ads).expect("the app's copy of EasyList");
        assert!(looks_like_filter_list(&text));
        assert!(!looks_like_filter_list("<html>Not found</html>"));
        let blocker = CoreContentBlocker::new();
        blocker.update(CoreContentBlockingSettings::default());
        blocker.install(
            CoreFilterListKind::Ads,
            Some(CoreFilterEngine::from_text("[Adblock Plus 2.0]\n||ads.example^\n".into())),
        );
        // An image (CEF's 4) from the ad host on a web page is blocked; the page's own is not.
        let kind = openarc_core::content_blocking::blocker::resource_type(4).unwrap();
        let page = "https://news.example/".to_owned();
        assert!(blocker.should_block("https://ads.example/b.png".into(), Some(page.clone()), page.clone(), kind));
        assert!(!blocker.should_block("https://news.example/a.png".into(), Some(page.clone()), page, kind));
    }
}
