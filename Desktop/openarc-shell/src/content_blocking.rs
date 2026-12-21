//! The built-in blocker, as the Mac app runs it (`BrowserContentBlocking.swift`, `BrowserFilterListUpdater.swift`):
//! the settings kept where the Mac app keeps them, a filter engine per list turned on (the last download the Mac app
//! made, else the copy in the app), and the core's blocker that the engine asks for every request and every frame's
//! hiding styles. Each platform keeps its last valid download beside the profile.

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
pub fn enabled_kinds_for(page: u64, url: &str) -> Vec<CoreFilterListKind> {
    with_profile(page, |profile| BLOCKER.kinds_in_profile(url, profile))
}

fn apply(settings: CoreContentBlockingSettings) {
    let enabled = enabled_kinds_of(&settings);
    BLOCKER.set_ads_off_profiles(ad_blocker_off_profiles());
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
pub fn should_block(
    url: &str,
    source_url: Option<&str>,
    document_url: &str,
    resource_type: i64,
    profile: Option<&str>,
) -> bool {
    let Some(kind) = i32::try_from(resource_type).ok().and_then(openarc_core::content_blocking::blocker::resource_type)
    else {
        return false;
    };
    BLOCKER.should_block_in_profile(
        url.to_owned(),
        source_url.map(str::to_owned),
        document_url.to_owned(),
        kind,
        profile,
    )
}

// Document scripts and system web views identify their page, not its browser context.
// Record the folder when the engine creates it, including popups before the first navigation.
thread_local! {
    static PAGE_PROFILES: std::cell::RefCell<std::collections::HashMap<u64, String>> = Default::default();
}

pub fn note_page(page: u64, path: Option<&str>) {
    let name =
        path.map_or(Some(crate::profiles::WINDOW_PROFILE), |path| std::path::Path::new(path).file_name()?.to_str());
    if let Some(name) = name {
        PAGE_PROFILES.with_borrow_mut(|pages| pages.insert(page, name.to_owned()));
    }
}

pub fn inherit_profile(opener: u64, page: u64) {
    PAGE_PROFILES.with_borrow_mut(|pages| {
        if let Some(name) = pages.get(&opener).cloned() {
            pages.insert(page, name);
        }
    });
}

pub fn forget_page(page: u64) {
    PAGE_PROFILES.with_borrow_mut(|pages| pages.remove(&page));
}

pub fn with_profile<T>(page: u64, apply: impl FnOnce(Option<&str>) -> T) -> T {
    PAGE_PROFILES.with_borrow(|pages| apply(pages.get(&page).map(String::as_str)))
}

#[test]
fn popup_inherits_the_folder_and_reused_ids_have_no_exemption() {
    note_page(100, Some("profiles/Work"));
    note_page(101, None);
    inherit_profile(100, 102);
    let folder = |id| with_profile(id, |profile| profile.map(str::to_owned));
    assert_eq!(folder(101).as_deref(), Some("Default"));
    assert_eq!(folder(102).as_deref(), Some("Work"));
    for id in 100..=102 {
        forget_page(id);
        assert_eq!(folder(id), None);
    }
}

/// The profiles that keep an ad-blocking extension instead of the built-in blocker, by folder (the Mac app's
/// `adBlockerOffProfiles`).
pub const AD_BLOCKER_OFF_PROFILES: &str = "browser.settings.adBlockerOffProfiles";

pub fn ad_blocker_off_profiles() -> Vec<String> {
    openarc_native::defaults_strings(AD_BLOCKER_OFF_PROFILES)
}

/// The script that hides the lists' elements in a frame's new document, or `None` when it hides nothing.
pub fn hiding_script(page: u64, frame_url: &str, document_url: &str, main_frame: bool) -> Option<String> {
    with_profile(page, |profile| {
        BLOCKER.hiding_script_in_profile(frame_url.to_owned(), document_url.to_owned(), main_frame, profile)
    })
}

/// Adblock Plus lists open with their syntax header; an error page does not.
fn looks_like_filter_list(text: &str) -> bool {
    text.starts_with("[Adblock Plus") && text.len() > 10_000
}

/// Each source uses its own last valid download or bundled copy. Keep EasyList first, as on the Mac.
fn list_text_for(
    kind: CoreFilterListKind,
    languages: Vec<String>,
    cached: impl Fn(&str) -> Option<String>,
    bundled: impl Fn(&str) -> Option<String>,
) -> Option<String> {
    const EASY_LIST: (&str, &str) = ("ads.txt", "filter-list-easylist.txt");
    const RU_AD_LIST: (&str, &str) = ("ads-ruadlist.txt", "filter-list-ruadlist.txt");
    let sources: &[(&str, &str)] = match kind {
        CoreFilterListKind::Ads if openarc_core::content_blocking::content_blocking_uses_regional_ads(languages) => {
            &[EASY_LIST, RU_AD_LIST]
        }
        CoreFilterListKind::Ads => &[EASY_LIST],
        CoreFilterListKind::Trackers => &[("trackers.txt", "filter-list-easyprivacy.txt")],
        CoreFilterListKind::CookieBanners => &[("cookieBanners.txt", "filter-list-easylist-cookie.txt")],
    };
    sources
        .iter()
        .filter_map(|(download, resource)| {
            cached(download).filter(|text| looks_like_filter_list(text)).or_else(|| bundled(resource))
        })
        .reduce(|mut joined, text| {
            joined.push('\n');
            joined.push_str(&text);
            joined
        })
}

pub(crate) fn cache_directory() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let mut path = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support/OpenArc");
    #[cfg(not(target_os = "macos"))]
    let mut path = crate::data_directory();
    let name = crate::session::runtime_suffix(crate::launch::args())
        .map_or_else(|| "Filter Lists".to_owned(), |suffix| format!("Filter Lists-{suffix}"));
    path.push(name);
    Some(path)
}

thread_local! {static UPDATING:std::cell::Cell<bool>=const{std::cell::Cell::new(false)};}
pub fn updating() -> bool {
    UPDATING.get()
}

pub fn schedule_updates(cx: &mut gpui::App) {
    if crate::session::runtime_suffix(crate::launch::args()).is_some() {
        return;
    }
    cx.spawn(async move |cx| {
        let mut seconds = 60;
        loop {
            cx.background_executor().timer(std::time::Duration::from_secs(seconds)).await;
            cx.update(|cx| update_lists(false, cx));
            seconds = 3600;
        }
    })
    .detach();
}

pub fn update_lists(force: bool, cx: &mut gpui::App) {
    let kinds = enabled_kinds();
    if kinds.is_empty() || UPDATING.replace(true) {
        return;
    }
    crate::ui::settings::refresh(cx);
    let (send, recv) = async_channel::bounded(1);
    #[cfg(target_os = "macos")]
    {
        let names = kinds.iter().map(|kind| kind.raw_value()).collect::<Vec<_>>().join(",");
        openarc_native::settings::update_lists(&names, force, move |changed| {
            send.try_send(changed).ok();
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let enabled = kinds.clone();
        let languages = openarc_native::page_tools::preferred_languages();
        let directory = cache_directory();
        cx.background_executor()
            .spawn(async move {
                let changed =
                    directory.is_some_and(|dir| updates::refresh(&dir, &enabled, languages, force, updates::download));
                send.send(changed).await.ok();
            })
            .detach();
    }
    cx.spawn(async move |cx| {
        let changed = recv.recv().await == Ok(true);
        cx.update(|cx| {
            UPDATING.set(false);
            if changed {
                LOADED.lock().unwrap_or_else(std::sync::PoisonError::into_inner).retain(|kind| !kinds.contains(kind));
                crate::engine::invalidate_ladybird_lists();
                reload_settings();
            }
            crate::ui::settings::refresh(cx);
        });
    })
    .detach();
}

#[cfg(any(not(target_os = "macos"), test))]
mod updates {
    use super::{CoreFilterListKind as Kind, looks_like_filter_list};
    use openarc_core::chat::files::{uuid, write_atomically};
    use std::path::Path;

    // Files and metadata have the same names and date epoch as BrowserFilterListUpdater.
    const SOURCES: [(Kind, &str, &str); 4] = [
        (Kind::Ads, "ads", "https://easylist.to/easylist/easylist.txt"),
        (Kind::Ads, "ads-ruadlist", "https://easylist-downloads.adblockplus.org/advblock.txt"),
        (Kind::Trackers, "trackers", "https://easylist.to/easylist/easyprivacy.txt"),
        (Kind::CookieBanners, "cookieBanners", "https://secure.fanboy.co.nz/fanboy-cookiemonster.txt"),
    ];

    #[cfg(not(target_os = "macos"))]
    pub(super) fn download(url: &str, file: &Path) -> bool {
        matches!(openarc_native::download(url, file, &mut |written| written <= 32 << 20), Ok(200))
    }

    pub(super) fn refresh(
        directory: &Path,
        enabled: &[Kind],
        languages: Vec<String>,
        force: bool,
        fetch: impl Fn(&str, &Path) -> bool,
    ) -> bool {
        let regional = openarc_core::content_blocking::content_blocking_uses_regional_ads(languages);
        let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap_or_default().as_secs_f64()
            - 978_307_200.;
        if std::fs::create_dir_all(directory).is_err() {
            return false;
        }
        let mut changed = false;
        for (kind, name, url) in SOURCES {
            if !enabled.contains(&kind) || (name == "ads-ruadlist" && !regional) {
                continue;
            }
            let file = directory.join(format!("{name}.txt"));
            let meta = directory.join(format!("{name}.json"));
            if !force
                && file.is_file()
                && let Ok(data) = std::fs::read(&meta)
                && let Ok(value) = serde_json::from_slice::<serde_json::Value>(&data)
                && let Some(date) = value["checkedAt"].as_f64()
                && (0.0..4. * 86400.).contains(&(now - date))
            {
                continue;
            }
            let tmp = directory.join(format!(".{}.tmp", uuid()));
            if fetch(url, &tmp)
                && std::fs::read_to_string(&tmp).is_ok_and(|text| looks_like_filter_list(&text))
                && std::fs::rename(&tmp, &file).is_ok()
            {
                let record = serde_json::json!({"checkedAt": now, "downloadedAt": now});
                let _ = write_atomically(&meta, record.to_string().as_bytes());
                changed = true;
            } else {
                let _ = std::fs::remove_file(&tmp);
                log::warn!("could not refresh filter list {name}");
            }
        }
        changed
    }

    #[test]
    fn updates_keep_the_last_valid_list_and_respect_the_interval_and_locale() {
        let dir = std::env::temp_dir().join(uuid());
        let valid = format!("[Adblock Plus 2.0]\n{}", "! test\n".repeat(2000));
        let enabled = [Kind::Ads];
        let fetch = |_: &str, file: &Path| std::fs::write(file, &valid).is_ok();
        assert!(refresh(&dir, &enabled, vec!["en".into()], false, fetch));
        assert!(!dir.join("ads-ruadlist.txt").exists());
        assert!(!refresh(&dir, &enabled, vec![], false, |_, _| panic!()));
        assert!(refresh(&dir, &enabled, vec!["ru".into()], false, fetch));
        assert!(dir.join("ads-ruadlist.txt").exists());
        assert!(!dir.join("trackers.txt").exists());
        assert!(!refresh(&dir, &enabled, vec![], true, |_, file| std::fs::write(file, "error").is_ok()));
        assert_eq!(std::fs::read_to_string(dir.join("ads.txt")).unwrap(), valid);
        std::fs::remove_dir_all(dir).unwrap();
    }
}

pub fn list_text(kind: CoreFilterListKind) -> Option<String> {
    let cache = cache_directory();
    let directories = resource_directories();
    let languages =
        if kind == CoreFilterListKind::Ads { openarc_native::page_tools::preferred_languages() } else { Vec::new() };
    list_text_for(
        kind,
        languages,
        |name| std::fs::read_to_string(cache.as_ref()?.join(name)).ok(),
        |name| directories.iter().find_map(|directory| std::fs::read_to_string(directory.join(name)).ok()),
    )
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
    fn each_source_uses_its_own_cache_or_bundle() {
        let cached = format!("[Adblock Plus 2.0]\n{}", "! padding\n".repeat(1100));
        let text = |kind, valid| {
            list_text_for(
                kind,
                vec!["ru".into(), "be".into()],
                |file| Some(if file == valid { cached.clone() } else { "<html>Error</html>".into() }),
                |file| Some(file.to_owned()),
            )
        };
        assert_eq!(text(CoreFilterListKind::Ads, "ads.txt"), Some(format!("{cached}\nfilter-list-ruadlist.txt")));
        assert_eq!(
            text(CoreFilterListKind::Ads, "ads-ruadlist.txt"),
            Some(format!("filter-list-easylist.txt\n{cached}"))
        );
        assert_eq!(text(CoreFilterListKind::Trackers, "").as_deref(), Some("filter-list-easyprivacy.txt"));
        assert_eq!(text(CoreFilterListKind::CookieBanners, "").as_deref(), Some("filter-list-easylist-cookie.txt"));
        assert!(list_text_for(CoreFilterListKind::Ads, vec!["ru".into()], |_| None, |_| None).is_none());
    }

    #[test]
    fn regional_ads_stop_video_prerolls_missing_from_easylist() {
        let source = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../Sources/Browser/Resources");
        let blocker = CoreContentBlocker::new();
        blocker.update(CoreContentBlockingSettings::default());
        let kind = openarc_core::content_blocking::blocker::resource_type(13).unwrap();
        for (language, regional) in [("de-DE", false), ("ru-US", true)] {
            let text = list_text_for(
                CoreFilterListKind::Ads,
                vec!["en-US".into(), language.into()],
                |_| None,
                |name| std::fs::read_to_string(source.join(name)).ok(),
            )
            .unwrap();
            blocker.install(CoreFilterListKind::Ads, Some(CoreFilterEngine::from_text(text)));
            let blocks = |url: &str| {
                blocker.should_block(
                    url.into(),
                    Some("https://player.example/?season=7&episode=8".into()),
                    "https://serials.example/episodes/7-8/".into(),
                    kind,
                )
            };
            assert_eq!(blocks("https://pc.alloviewroll.com/lists.php"), regional);
            assert_eq!(blocks("https://yandex.ru/ads/adfox/264110/getCode?p1=cmltf&p2=fwxi"), regional);
            assert_eq!(blocks("https://yandex.ru/adfox/264110/event?adfox-version=1&efc=1"), regional);
            assert!(!blocks("https://yandex.ru/search/?text=house"));
        }
    }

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
