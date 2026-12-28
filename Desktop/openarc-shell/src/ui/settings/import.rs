//! Importing from another browser, as Settings' import rows and OpenArc ▸ Import from Another Browser… start it: the
//! welcome's import step on its own (`ui::onboarding`), and the import that step runs, as the Mac app's
//! `BrowserChromeModel.importProfiles` does it: Spaces into the front window, bookmarks into the engine's file,
//! history beside the engine's own, passwords into this copy's keychain service, sign-ins into the profiles' pages,
//! extensions' store pages as tabs and site searches into the settings.

use std::{collections::HashMap, path::Path};

use gpui::{App, AsyncApp, WindowHandle};
use openarc_core::import::{
    CoreBookmarkImportItem, CoreImportEngine, CoreImportItem, CoreImportLocations, CoreImportProfile, CoreImportSource,
    CoreImportedCookie, CoreImportedLogin, CoreSearchDocument, open_tabs,
    sidebar::{CoreImportSymbols, CoreImportedSidebar, CoreSidebarImportError},
    sources::CoreDetectedImport,
};

use super::{
    import_access::{Keys, fixture_home},
    t, tf,
};
use crate::session::{ProfileChoice, SidebarImportCounts};
use crate::ui::window::{BrowserWindow, windows};
use openarc_core::import::sealed::ChromiumKeys;

/// The most pages of history one profile brings (`BrowserProfileImporter.history(limit:)`).
const HISTORY_LIMIT: i64 = 50_000;

/// The browser's icon, taken from the installed browser; `None` when only its data is left.
pub fn browser_icon(source: CoreImportSource, points: f64, scale: f64) -> Option<Vec<u8>> {
    // A check's pictures are the same on every machine.
    if crate::WINDOWLESS {
        return None;
    }
    let programs = if cfg!(target_os = "linux") {
        source.program_folders(&super::advanced::import_locations())
    } else {
        Vec::new()
    };
    let browser = openarc_native::settings::InstalledBrowser {
        bundle_identifiers: source.bundle_identifiers(),
        name: source.browser_name(),
        package: source.windows_package(),
        desktop_entries: source.linux_desktop_entries(),
        program_folders: &programs,
    };
    openarc_native::settings::installed_browser_icon_png(browser, points, scale)
}

/// Opens the import, the browser picked when it was named.
pub fn start(target: WindowHandle<BrowserWindow>, source: Option<CoreImportSource>, cx: &mut App) {
    cx.defer(move |cx| crate::ui::onboarding::open_import_from(target, source, cx));
}

/// Settings' Bookmarks File (HTML): a Netscape bookmarks export from any browser, into a folder of its own in the
/// window profile's bookmarks (`BrowserChromiumBookmarks.importBookmarksHTML`), and how many came, in a sheet over
/// Settings as `bookmarksHTMLImportRow` shows it.
pub fn import_bookmarks_html(target: WindowHandle<BrowserWindow>, window: &mut gpui::Window, cx: &mut App) {
    let title = t("browser.settings.import_bookmarks_html");
    let Some(owner) = windows::import_profile(target, cx) else { return };
    #[cfg(target_os = "macos")]
    let Some(path) = openarc_native::settings::choose_file(&["html", "htm"], &title, &t("browser.settings.import"))
    else {
        return;
    };
    window
        .spawn(cx, async move |cx| {
            #[cfg(target_os = "macos")]
            let path = std::path::PathBuf::from(path);
            #[cfg(not(target_os = "macos"))]
            let path = {
                let options = gpui::PathPromptOptions {
                    files: true,
                    directories: false,
                    multiple: false,
                    prompt: Some(t("browser.settings.import").into()),
                };
                let detail = t("browser.settings.import_bookmarks_html_detail");
                let Some(paths) = crate::ui::dialogs::paths::choose(cx, options, &title, &detail).await else {
                    return;
                };
                let Some(path) = paths.into_iter().next() else { return };
                path
            };
            let untitled = t("browser.bookmarks.untitled_folder");
            let items = cx.background_executor().spawn(async move { read_bookmarks_html(&path, &untitled) }).await;
            let Ok(Some(current)) = cx.update(|_, cx| windows::import_profile(target, cx)) else { return };
            if owner != current {
                return;
            }
            let count = if items.is_empty() {
                0
            } else {
                crate::bookmarks::store(&owner)
                    .map_or(0, |store| store.import_items(items, t("browser.bookmarks.imported_html_folder")))
            };
            let message = match count {
                0 => t("browser.settings.import_bookmarks_html_empty"),
                1 => t("browser.settings.import_bookmarks_html_one"),
                count => tf("browser.settings.import_bookmarks_html_result", &[&count.to_string()]),
            };
            let _ = cx
                .prompt(
                    gpui::PromptLevel::Info,
                    &title,
                    Some(&message),
                    &[gpui::PromptButton::ok(crate::ui::settings::ts("browser.js_dialog.ok"))],
                )
                .await;
        })
        .detach();
}

fn read_bookmarks_html(path: &Path, untitled: &str) -> Vec<CoreBookmarkImportItem> {
    if !path
        .extension()
        .and_then(|ext| ext.to_str())
        .is_some_and(|ext| ext.eq_ignore_ascii_case("html") || ext.eq_ignore_ascii_case("htm"))
    {
        return Vec::new();
    }
    std::fs::read(path).map(|data| openarc_core::import::netscape::bookmark_items(&data, untitled)).unwrap_or_default()
}

/// Settings' exported Easels row: File ▸ Import Easel… in the front browser window, whose current Space takes them.
pub fn import_easels(front: WindowHandle<BrowserWindow>, cx: &mut App) {
    if windows::import_profile(front, cx).is_none() {
        return;
    }
    front
        .update(cx, |view, window, cx| {
            view.import_easel(&crate::ui::window::menu_commands::ImportEasel, window, cx);
        })
        .ok();
}

thread_local! {
    /// The line the last [`import_for_check`] ended with.
    static CHECK_RESULT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The control file only reads explicit fixtures. Omitting the path requires OPENARC_IMPORT_HOME.
pub fn import_for_check(id: &str, home: Option<&str>, cx: &mut App) -> Result<(), String> {
    let home = fixture_home(home, std::env::var("OPENARC_IMPORT_HOME").ok()).ok_or("missing fixture home")?;
    import_fixture(id, &home, None, cx)
}

pub(super) fn import_fixture(id: &str, home: &str, sealed: Option<ChromiumKeys>, cx: &mut App) -> Result<(), String> {
    if !Path::new(home).is_absolute() {
        return Err("expected an absolute fixture home".into());
    }
    let source = CoreImportSource::ALL.into_iter().find(|source| source.id() == id).ok_or("no such browser")?;
    let locations = super::advanced::import_locations_in(Some(home));
    let found = openarc_core::import::sources::import_detect(locations.clone(), Vec::new())
        .into_iter()
        .find(|found| found.source == source)
        .ok_or("the browser keeps no profile there")?;
    let items = source
        .supported_items()
        .into_iter()
        .filter(|item| sealed.is_some() || *item != CoreImportItem::Passwords)
        .collect();
    let keys = Keys::Fixture(sealed.or_else(|| fixture_key(source, Path::new(home))));
    let target = windows::onboarding_window(cx).ok_or("missing import window")?;
    let request = Request { found, skipped: Vec::new(), items };
    CHECK_RESULT.with(|result| *result.borrow_mut() = None);
    cx.spawn(async move |cx| {
        let line = run_in(target, request, locations, keys, cx).await.line;
        CHECK_RESULT.with(|result| *result.borrow_mut() = Some(line));
    })
    .detach();
    Ok(())
}

/// What the last [`import_for_check`] brought, once it is done.
pub fn check_result() -> Option<String> {
    CHECK_RESULT.with(|result| result.borrow().clone())
}

/// What the person chose: a browser, the profiles left ticked, and the items to bring.
pub struct Request {
    pub found: CoreDetectedImport,
    /// The profile folders left unticked.
    pub skipped: Vec<String>,
    pub items: Vec<CoreImportItem>,
}

impl Request {
    /// The profiles to read: the ticked ones of a browser with several, else its one.
    fn chosen(&self) -> Vec<CoreImportProfile> {
        if self.found.profiles.len() > 1 {
            self.found.profiles.iter().filter(|profile| !self.skipped.contains(&profile.directory)).cloned().collect()
        } else {
            vec![CoreImportProfile {
                name: self.found.profile_name.clone(),
                directory: self.found.profile_directory.clone(),
                last_used: self.found.last_used,
            }]
        }
    }

    fn wants(&self, item: CoreImportItem) -> bool {
        self.items.contains(&item) && self.found.source.supported_items().contains(&item)
    }
}

/// What was read off the main thread.
#[derive(Default)]
struct Read {
    /// Workspaces and pinned tabs of a browser without a sidebar file, by the directory of their profile.
    tabs: Vec<(String, open_tabs::ProfileTabs)>,
    bookmarks: Vec<(String, Vec<CoreBookmarkImportItem>)>,
    history: Vec<CoreSearchDocument>,
    logins: Vec<CoreImportedLogin>,
    /// By the directory of the profile they came from.
    cookies: Vec<(String, Vec<CoreImportedCookie>)>,
    extensions: Vec<String>,
    /// Passwords and cookies sealed with the browser's app-bound key, which stayed behind (Windows).
    app_bound: usize,
    /// The browser is running and holds its cookies (Windows).
    in_use: bool,
    /// A Chromium browser keeps bookmarks only sealed, and they did not open.
    bookmarks_locked: bool,
    /// A Primary Password kept a Firefox profile's passwords locked, or a master password Yandex Browser's.
    primary_password: bool,
}

/// The import summary and the sites this import offers in the window that received it.
#[derive(Default)]
pub struct ImportResult {
    pub line: String,
    pub target: Option<gpui::WindowHandle<BrowserWindow>>,
    pub sites: openarc_core::top_sites::CoreTopSiteSuggestions,
}

/// Runs the import and reports it in one line, as the welcome shows it.
pub async fn run(target: WindowHandle<BrowserWindow>, request: Request, cx: &mut AsyncApp) -> ImportResult {
    let home = std::env::var("OPENARC_IMPORT_HOME").ok().filter(|home| !home.is_empty());
    let keys = match home.as_deref() {
        Some(path) => {
            let wants_key = request.wants(CoreImportItem::Passwords) || request.wants(CoreImportItem::SignIns);
            Keys::Fixture(wants_key.then(|| fixture_key(request.found.source, Path::new(path))).flatten())
        }
        None => Keys::System,
    };
    run_in(target, request, super::advanced::import_locations_in(home.as_deref()), keys, cx).await
}

/// Debug copies can read a stand-in for a Mac keychain item. Missing files never select the system store.
fn fixture_key(source: CoreImportSource, home: &Path) -> Option<ChromiumKeys> {
    if !cfg!(all(target_os = "macos", debug_assertions)) {
        return None;
    }
    let password = std::fs::read(home.join(".openarc-test-keychain").join(source.keychain_service()?)).ok()?;
    Some(ChromiumKeys::Mac(openarc_core::import::import_chromium_key(password)))
}

/// [`run`], the browser's sidebar files read from `locations`.
async fn run_in(
    target: WindowHandle<BrowserWindow>,
    request: Request,
    locations: CoreImportLocations,
    access: Keys<ChromiumKeys>,
    cx: &mut AsyncApp,
) -> ImportResult {
    let chosen = request.chosen();
    let Some(first) = chosen.first().cloned() else {
        return ImportResult { line: t("browser.onboarding.import_nothing_done"), ..Default::default() };
    };
    // A file read or a prompt can outlast the front window. Never redirect its data to a different one.
    let Some(owner) = cx.update(|cx| windows::import_profile(target, cx)) else {
        return ImportResult { line: t("browser.onboarding.import_nothing_done"), ..Default::default() };
    };
    let front = Some(target);
    let source = request.found.source;
    let folder = |profile: &CoreImportProfile| profile_key(&request.found.profiles, &profile.directory);
    let main = chosen.iter().find(|profile| folder(profile) == "Default").cloned().unwrap_or(first);

    // Every other profile goes to an OpenArc profile of its name, which takes its Spaces and sign-ins.
    let mut targets = HashMap::new();
    let spaces = request.wants(CoreImportItem::Spaces) && source.keeps_sidebar_files();
    // The others keep pinned tabs, and some workspaces, among what each profile had open.
    let open_tabs = request.wants(CoreImportItem::Spaces) && !spaces;
    if spaces {
        for profile in chosen.iter().filter(|profile| profile.directory != main.directory) {
            if let Some(target) = target_profile(&owner, &profile.name, &targets) {
                targets.insert(folder(profile), target);
            }
        }
    }

    let mut parts = Vec::new();
    let skipped = request
        .found
        .profiles
        .iter()
        .map(folder)
        .filter(|name| !chosen.iter().any(|profile| folder(profile) == *name))
        .collect();
    let mut choice = ProfileChoice { skipped, targets, main: Some(folder(&main)) };
    if spaces {
        let folders: Vec<String> = request.found.profiles.iter().chain([&main]).map(folder).collect();
        parts.push(cx.update(|cx| import_sidebar(source, &choice, &folders, &locations, front, cx)));
    }
    let profile_spaces: Vec<(String, String)> = chosen
        .iter()
        .filter_map(|profile| Some((profile.name.clone(), choice.targets.get(&folder(profile))?.clone())))
        .collect();
    if !profile_spaces.is_empty() {
        cx.update(|cx| {
            if let Some(front) = front {
                front.update(cx, |view, _, cx| view.import_profile_spaces(&profile_spaces, cx)).ok();
            }
        });
    }

    let wants = |item| request.wants(item);
    let (bookmarks, history, passwords, sign_ins, extensions) = (
        wants(CoreImportItem::Bookmarks),
        wants(CoreImportItem::History),
        wants(CoreImportItem::Passwords),
        wants(CoreImportItem::SignIns),
        wants(CoreImportItem::Extensions),
    );
    let can_save = matches!(access, Keys::System)
        || (cfg!(not(target_os = "macos")) && crate::session::runtime_suffix(crate::launch::args()).is_some());
    let reading = chosen.clone();
    let mut read = cx
        .background_executor()
        .spawn(async move {
            // One browser seals every profile with the same key; the keychain or the keyring may ask the person first,
            // so bookmarks ask only where the browser keeps no plain copy.
            let sealed_bookmarks = || {
                let mut directories = reading.iter().map(|profile| Path::new(&profile.directory));
                bookmarks && directories.any(openarc_core::import::chromium::bookmarks_need_key)
            };
            let sealed_tabs = || {
                let mut directories = reading.iter().map(|profile| Path::new(&profile.directory));
                open_tabs && directories.any(|directory| open_tabs::need_key(source, directory))
            };
            let keys = if source.engine() == CoreImportEngine::Chromium
                && (passwords || sign_ins || sealed_bookmarks() || sealed_tabs())
            {
                let directories: Vec<String> = reading.iter().map(|profile| profile.directory.clone()).collect();
                access.resolve(async || super::import_secrets::chromium_keys(source, &directories).await).await
            } else {
                None
            };
            read(source, &reading, keys, open_tabs, bookmarks, history, passwords, sign_ins, extensions)
        })
        .await;

    if !read.tabs.is_empty() {
        // Only a profile that had something gets an OpenArc one here.
        for (directory, _) in &read.tabs {
            let profile = chosen.iter().find(|profile| profile.directory == *directory && *directory != main.directory);
            if let Some(profile) = profile
                && let Some(target) = target_profile(&owner, &profile.name, &choice.targets)
            {
                choice.targets.insert(folder(profile), target);
            }
        }
        let tabs = std::mem::take(&mut read.tabs)
            .into_iter()
            .filter_map(|(directory, tabs)| {
                let profile = chosen.iter().find(|profile| profile.directory == directory)?;
                Some((profile.name.clone(), folder(profile), tabs))
            })
            .collect();
        parts.extend(cx.update(|cx| import_open_tabs(source, tabs, &choice, target, cx)));
    }

    if bookmarks && !read.bookmarks.is_empty() {
        // Several profiles each keep their own folder inside the import's.
        let items = if read.bookmarks.len() > 1 {
            read.bookmarks
                .into_iter()
                .map(|(name, children)| CoreBookmarkImportItem { title: name, url_string: None, children })
                .collect()
        } else {
            read.bookmarks.into_iter().next().map(|(_, items)| items).unwrap_or_default()
        };
        // Onto the bar itself while it is empty, as the bookmarks were in the other browser; else in its folder.
        let count = crate::bookmarks::store(&owner).map_or(0, |store| {
            store.import_browser_items(items, tf("browser.bookmarks.imported_from", &[source.browser_name()]))
        });
        if count > 0 {
            parts.push(count_part(count as usize, "browser.onboarding.item_bookmarks"));
        }
    }
    if request.wants(CoreImportItem::SiteSearches) {
        let directories: Vec<_> = chosen.iter().map(|profile| std::path::PathBuf::from(&profile.directory)).collect();
        let count = super::import_site_searches_from(&directories).unwrap_or(0);
        if count > 0 {
            parts.push(count_part(count, "browser.onboarding.item_site_searches"));
        }
    }
    let mut result = ImportResult::default();
    if history && !read.history.is_empty() {
        let count = read.history.len();
        let target = front.and_then(|window| cx.update(|cx| windows::suggestion_target(window, cx)));
        let documents = read.history;
        let destination = owner.clone();
        if let Some((kept, available)) = target {
            result.target = front;
            result.sites = cx
                .background_executor()
                .spawn(async move {
                    crate::ui::favicons::import_history(destination, documents.clone());
                    openarc_core::top_sites::imported_top_sites(documents, kept, available)
                })
                .await;
        } else {
            crate::ui::favicons::import_history(destination, documents);
        }
        parts.push(count_part(count, "browser.onboarding.item_history"));
    }
    if passwords && can_save && !read.logins.is_empty() {
        let saved = keep_logins(&owner, std::mem::take(&mut read.logins), cx).await;
        if saved > 0 {
            parts.push(count_part(saved, "browser.onboarding.item_passwords"));
        } else if cfg!(target_os = "linux") {
            // A desktop without the Secret Service, such as KDE with Frameworks before 5.97: its KWallet has only an
            // interface of its own.
            parts.push(tf("browser.onboarding.import_no_keyring", &[source.browser_name()]));
        }
    }
    if passwords && read.primary_password {
        parts.push(tf("browser.onboarding.import_primary_password", &[source.browser_name()]));
    }
    if sign_ins {
        let mut set = 0;
        if let Some(front) = front {
            for (profile, cookies) in &read.cookies {
                let Some(source) = chosen.iter().find(|item| item.directory == *profile) else { continue };
                let profile = &folder(source);
                let result = cx.update(|cx| {
                    front.update(cx, |view, window, cx| {
                        let target = cookie_target(&choice, profile, !cookies.is_empty(), || {
                            if spaces || !view.supports_profile_cookie_import() {
                                return None;
                            }
                            target_profile(&owner, &source.name, &choice.targets)
                        })?;
                        let task = view.import_cookies(target.directory(), cookies, window, cx);
                        Some((target, task))
                    })
                });
                let Ok(Some((target, task))) = result else { continue };
                let accepted = task.await;
                if accepted > 0
                    && !spaces
                    && let CookieTarget::Profile(directory) = target
                {
                    choice.targets.insert(profile.clone(), directory.clone());
                    cx.update(|cx| {
                        front
                            .update(cx, |view, _, cx| {
                                view.import_profile_spaces(&[(source.name.clone(), directory)], cx);
                            })
                            .ok();
                    });
                }
                set += accepted;
            }
        }
        if set > 0 {
            parts.push(count_part(set, "browser.onboarding.item_signins"));
        }
    }
    if extensions
        && !read.extensions.is_empty()
        && let Some(front) = front
    {
        let opened =
            cx.update(|cx| read.extensions.iter().filter(|url| windows::open_url_as_tab_in(front, url, cx)).count());
        if opened > 0 {
            parts.push(count_part(opened, "browser.onboarding.item_extensions"));
        }
    }
    parts.extend(import_browser_files(&request, locations, &choice, front, cx).await);
    // What the browser locks to itself is said after what came, and alone when nothing did.
    if read.bookmarks_locked {
        parts.push(tf("browser.onboarding.import_bookmarks_locked", &[source.browser_name()]));
    }
    // Values with an app-bound key among the passwords mean the cookies have it too: quitting the browser would not
    // bring them.
    if read.app_bound > 0 {
        parts.push(tf("browser.onboarding.import_app_bound", &[source.browser_name(), &read.app_bound.to_string()]));
    } else if read.in_use {
        parts.push(tf("browser.onboarding.import_browser_open", &[source.browser_name()]));
    }
    result.line =
        if parts.is_empty() { t("browser.onboarding.import_nothing_done") } else { parts.join(PART_SEPARATOR) };
    result
}

/// Keeps imported sign-ins where Settings ▸ Passwords and the password prompt read them: the window profile's
/// keychain service on macOS, as the AppKit interface's import does; the system's credential store elsewhere.
/// Answers how many were kept.
async fn keep_logins(profile: &str, logins: Vec<CoreImportedLogin>, cx: &mut AsyncApp) -> usize {
    #[cfg(target_os = "macos")]
    {
        let _ = cx;
        logins
            .iter()
            .filter(|login| crate::saved_logins::keep(&login.origin, &login.username, &login.password, profile))
            .count()
    }
    #[cfg(not(target_os = "macos"))]
    {
        let task = cx.update(|cx| crate::saved_logins::import(profile, logins, cx));
        task.await
    }
}

/// What a browser keeps in files of its own beside its Chromium data, read off the main thread.
#[derive(Default)]
struct BrowserFiles {
    boosts: Option<openarc_core::import::arc::boosts::CoreImportedBoosts>,
    link_rules: Option<openarc_core::import::arc::links::CoreImportedLinkRules>,
    shortcuts: Option<openarc_core::import::arc::shortcuts::CoreImportedShortcuts>,
    archive: Vec<openarc_core::sync::model::CoreTabArchiveEntry>,
    developer_hosts: Option<openarc_core::preferences::CoreDeveloperModeHosts>,
    /// Each capture with its picture as PNG.
    captures: Vec<(openarc_core::import::arc::captures::CoreImportedCapture, Vec<u8>)>,
}

/// Boosts, link rules, shortcuts, archived tabs, Developer Mode sites and captures from the browser's own files, as
/// the Mac app's `importBrowserFiles` brings them; one result part per kind, with what stayed behind and why.
async fn import_browser_files(
    request: &Request,
    locations: CoreImportLocations,
    profiles: &ProfileChoice,
    front: Option<gpui::WindowHandle<BrowserWindow>>,
    cx: &mut AsyncApp,
) -> Vec<String> {
    use openarc_core::import::arc;
    let wants = |item| request.wants(item);
    if request.found.source != CoreImportSource::Arc {
        return Vec::new();
    }
    let (boosts, link_rules, shortcuts, archive, developer_sites, captures) = (
        wants(CoreImportItem::Boosts),
        wants(CoreImportItem::LinkRules),
        wants(CoreImportItem::Shortcuts),
        wants(CoreImportItem::Archive),
        wants(CoreImportItem::DeveloperSites),
        wants(CoreImportItem::Captures),
    );
    if !(boosts || link_rules || shortcuts || archive || developer_sites || captures) {
        return Vec::new();
    }
    let read = cx
        .background_executor()
        .spawn(async move {
            BrowserFiles {
                boosts: boosts.then(|| arc::import_arc_boosts(locations.clone())),
                link_rules: link_rules.then(|| arc::import_arc_link_rules(locations.clone())).flatten(),
                shortcuts: shortcuts.then(|| arc::import_arc_shortcuts(locations.clone())).flatten(),
                archive: if archive { arc::import_arc_archive(locations.clone()) } else { Vec::new() },
                developer_hosts: developer_sites.then(|| arc::import_arc_developer_hosts(locations.clone())).flatten(),
                captures: if captures {
                    arc::import_arc_captures(locations)
                        .into_iter()
                        .filter_map(|capture| {
                            let png = png_data(Path::new(&capture.image_path))?;
                            Some((capture, png))
                        })
                        .collect()
                } else {
                    Vec::new()
                },
            }
        })
        .await;
    cx.update(|cx| {
        let mut parts = Vec::new();
        if let Some(imported) = read.boosts {
            let (count, scripts) = crate::boosts::shared().borrow_mut().import(imported.boosts);
            if count > 0 {
                let part = count_part(count, "browser.onboarding.item_boosts");
                parts.push(if scripts > 0 {
                    tf("browser.onboarding.import_boosts_scripts_off", &[&part, &scripts.to_string()])
                } else {
                    part
                });
            }
        }
        if let Some(imported) = read.link_rules {
            let (spaces, _) = front.map(|window| windows::window_spaces(window, cx)).unwrap_or_default();
            let (added, unplaced) = super::links::import_rules(&imported.rules, &spaces, profiles);
            if added > 0 {
                parts.push(count_part(added, "browser.onboarding.item_link_rules"));
            }
            let skipped = unplaced + imported.skipped as usize;
            if skipped > 0 {
                parts.push(tf("browser.onboarding.import_link_rules_skipped", &[&skipped.to_string()]));
            }
        }
        if let Some(imported) = read.shortcuts {
            let (set, taken) = super::shortcuts::import(imported.shortcuts, cx);
            if set > 0 {
                parts.push(count_part(set, "browser.onboarding.item_shortcuts"));
            }
            if taken > 0 {
                parts.push(tf("browser.onboarding.import_shortcuts_taken", &[&taken.to_string()]));
            }
            if !imported.unmapped.is_empty() {
                parts.push(tf("browser.onboarding.import_shortcuts_unmapped", &[&imported.unmapped.join(", ")]));
            }
        }
        if !read.archive.is_empty()
            && let Some(store) =
                front.and_then(|window| windows::window_storage(window, cx)).and_then(|storage| storage.core_store())
            && let Ok(added) = store.import_archive_entries(read.archive)
            && added > 0
        {
            parts.push(count_part(added as usize, "browser.onboarding.item_archive"));
        }
        if let Some(hosts) = read.developer_hosts {
            let added = crate::ui::window::site_controls::import_developer_mode_hosts(hosts);
            if added > 0 {
                parts.push(count_part(added, "browser.onboarding.item_developer_sites"));
            }
        }
        if !read.captures.is_empty()
            && let Some(directory) = crate::ui::window::media::captures_directory()
        {
            let added = import_captures(read.captures, &directory);
            if added > 0 {
                parts.push(count_part(added, "browser.onboarding.item_captures"));
            }
        }
        parts
    })
}

/// Captures join the Library's; one taken at the same moment of the same page is there already.
fn import_captures(
    captures: Vec<(openarc_core::import::arc::captures::CoreImportedCapture, Vec<u8>)>,
    directory: &Path,
) -> usize {
    use openarc_core::captures::{CoreCaptureKind, CoreCaptureStore};
    let store = CoreCaptureStore::new(directory.to_string_lossy().into_owned());
    let key = |created: f64, url: Option<&str>| format!("{}|{}", created as i64, url.unwrap_or_default());
    let mut known: std::collections::HashSet<String> =
        store.captures().iter().map(|capture| key(capture.created_at, capture.page_url.as_deref())).collect();
    captures
        .into_iter()
        .filter(|(capture, _)| known.insert(key(capture.created_at, capture.page_url.as_deref())))
        .filter(|(capture, png)| {
            store
                .save(
                    png.clone().into(),
                    CoreCaptureKind::Image,
                    capture.page_url.clone(),
                    capture.title.clone(),
                    capture.created_at,
                )
                .is_some()
        })
        .count()
}

/// A picture file as PNG: as it is when it is one, else decoded and written again.
fn png_data(path: &Path) -> Option<Vec<u8>> {
    let data = std::fs::read(path).ok()?;
    if data.starts_with(&[0x89, b'P', b'N', b'G']) {
        return Some(data);
    }
    let image = image::load_from_memory(&data).ok()?;
    let mut png = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

/// Reads what the import brings from each chosen profile.
#[allow(clippy::too_many_arguments)]
fn read(
    source: CoreImportSource,
    chosen: &[CoreImportProfile],
    keys: Option<openarc_core::import::sealed::ChromiumKeys>,
    tabs: bool,
    bookmarks: bool,
    history: bool,
    passwords: bool,
    sign_ins: bool,
    extensions: bool,
) -> Read {
    use openarc_core::import as core;
    let mut read = Read::default();
    let now = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0.0, |duration| duration.as_secs_f64());
    if source.engine() == CoreImportEngine::Safari {
        // Safari's data comes from the ZIP it exported, which stands in for its profile (`BrowserSafariArchive`).
        for profile in chosen {
            let archive = profile.directory.clone();
            if bookmarks
                && let Some(items) = core::safari::import_safari_archive_bookmarks(
                    archive.clone(),
                    t("browser.bookmarks.untitled_folder"),
                )
            {
                read.bookmarks.push((profile.name.clone(), items));
            }
            if history {
                read.history.extend(core::safari::import_safari_archive_history(archive.clone(), HISTORY_LIMIT));
            }
            if passwords {
                read.logins.extend(core::safari::import_safari_archive_logins(archive));
            }
        }
        return read;
    }
    for profile in chosen {
        let directory = profile.directory.clone();
        let path = Path::new(&directory);
        // Linux tries the keyring's keys in the order that opens most of this profile's own values.
        let keys = keys.clone().map(|keys| keys.ranked_for(path, passwords, sign_ins));
        if tabs {
            let found = open_tabs::profile_tabs(source, path, keys.as_ref());
            if !found.is_empty() {
                read.tabs.push((directory.clone(), found));
            }
        }
        if bookmarks {
            let items = if source.engine() == CoreImportEngine::Chromium {
                let found = core::chromium::profile_bookmarks(path, keys.as_ref());
                read.bookmarks_locked |= found.locked;
                found.items
            } else {
                core::import_profile_bookmarks(source, directory.clone())
            };
            if let Some(items) = items {
                read.bookmarks.push((profile.name.clone(), items));
            }
        }
        if history {
            read.history.extend(core::import_profile_history(source, directory.clone(), HISTORY_LIMIT));
        }
        if passwords {
            match source.engine() {
                CoreImportEngine::Chromium => {
                    if let Some(keys) = &keys {
                        read.logins.extend(core::chromium::logins_with(path, keys));
                    }
                    read.primary_password |= core::yandex_logins::has_master_password(path);
                }
                CoreImportEngine::Firefox => match core::firefox_logins::logins(path) {
                    Ok(logins) => read.logins.extend(logins),
                    Err(core::firefox_logins::FirefoxLoginsError::PrimaryPassword) => read.primary_password = true,
                    Err(core::firefox_logins::FirefoxLoginsError::Missing) => {}
                },
                CoreImportEngine::Safari | CoreImportEngine::Orion => {}
            }
        }
        if (passwords || sign_ins) && source.engine() == CoreImportEngine::Chromium {
            read.app_bound += core::sealed::app_bound_count(path, passwords, sign_ins);
            read.in_use |= sign_ins && core::sealed::sign_ins_in_use(path);
        }
        if sign_ins {
            let cookies = match (source.engine(), &keys) {
                (CoreImportEngine::Chromium, Some(keys)) => core::chromium::cookies_with(path, keys, now),
                (CoreImportEngine::Chromium, None) => Vec::new(),
                _ => core::import_profile_cookies(source, directory.clone(), None, now),
            };
            if !cookies.is_empty() {
                read.cookies.push((profile.directory.clone(), cookies));
            }
        }
        if extensions {
            for url in core::import_extension_store_urls(directory) {
                if !read.extensions.contains(&url) {
                    read.extensions.push(url);
                }
            }
        }
    }
    read
}

/// Spaces from the browser's own files, into the front window; says what came of it, including why nothing did.
fn import_sidebar(
    source: CoreImportSource,
    choice: &ProfileChoice,
    folders: &[String],
    locations: &CoreImportLocations,
    front: Option<gpui::WindowHandle<BrowserWindow>>,
    cx: &mut App,
) -> String {
    let name = source.browser_name();
    let Some(front) = front else {
        return t("browser.sidebar_import.unavailable");
    };
    let mut sidebar = match openarc_core::import::sidebar::load_with(source, locations, &ShellSymbols) {
        Ok(sidebar) => sidebar,
        Err(CoreSidebarImportError::Missing) => return tf("browser.sidebar_import.missing", &[name]),
        Err(_) => return tf("browser.sidebar_import.unreadable", &[name]),
    };
    place_spaces_without_profile(&mut sidebar, folders, choice.main.as_deref());
    let counts: SidebarImportCounts =
        front.update(cx, |view, _, cx| view.import_sidebar(&sidebar, choice, cx)).unwrap_or_default();
    if !counts.is_empty() {
        return sidebar_part(counts);
    }
    // Spaces skipped as already imported, not an empty sidebar.
    if sidebar.spaces.is_empty() {
        tf("browser.sidebar_import.nothing", &[name])
    } else {
        tf("browser.sidebar_import.already_imported", &[name])
    }
}

/// Pinned tabs and workspaces of a browser without a sidebar file: the main profile's pinned tabs into the shown Space,
/// each workspace into one of its own. `None` when nothing came and there was no workspace to speak of.
fn import_open_tabs(
    source: CoreImportSource,
    tabs: Vec<(String, String, open_tabs::ProfileTabs)>,
    choice: &ProfileChoice,
    front: WindowHandle<BrowserWindow>,
    cx: &mut App,
) -> Option<String> {
    let (sidebar, rows) = open_tabs::joined(tabs, choice.main.as_deref().unwrap_or("Default"));
    let (rows, mut counts) = front
        .update(cx, |view, _, cx| {
            // The rows first: a page that is in a workspace too stays in both.
            (view.import_pinned_rows(&rows, cx), view.import_sidebar(&sidebar, choice, cx))
        })
        .unwrap_or_default();
    if counts.is_empty() {
        return match rows.pinned_tabs {
            0 if sidebar.spaces.is_empty() => None,
            0 => Some(tf("browser.sidebar_import.already_imported", &[source.browser_name()])),
            count => Some(count_part(count, "browser.onboarding.top_sites_pinned")),
        };
    }
    counts.pinned_tabs += rows.pinned_tabs;
    counts.folders += rows.folders;
    Some(sidebar_part(counts))
}

/// `Spaces × 2 · Pinned tabs × 9 · Folders × 1 · Favorites × 4`, without what there was none of.
fn sidebar_part(counts: SidebarImportCounts) -> String {
    let counts = [counts.spaces, counts.pinned_tabs, counts.folders, counts.favorites];
    let text =
        tf("browser.sidebar_import.result", &counts.map(|count| count.to_string()).each_ref().map(String::as_str));
    let parts: Vec<&str> =
        text.split(PART_SEPARATOR).zip(counts).filter(|part| part.1 > 0).map(|part| part.0).collect();
    parts.join(PART_SEPARATOR)
}

/// A Space that came by the browser's own sync and was never opened here has no profile folder yet, so the person could
/// neither choose nor skip it: it goes where the main profile does.
fn place_spaces_without_profile(sidebar: &mut CoreImportedSidebar, folders: &[String], main: Option<&str>) {
    for space in &mut sidebar.spaces {
        let folder = space.profile_directory.as_deref().unwrap_or("Default");
        if !folders.iter().any(|found| found == folder) {
            space.profile_directory = main.map(str::to_owned);
        }
    }
}

/// Only the chosen main profile can use the window cookie store. Readable sign-ins
/// may need a new profile when no sidebar supplied one.
#[derive(Debug, PartialEq)]
enum CookieTarget {
    Window,
    Profile(String),
}

impl CookieTarget {
    fn directory(&self) -> Option<&str> {
        match self {
            Self::Window => None,
            Self::Profile(directory) => Some(directory),
        }
    }
}

fn cookie_target(
    choice: &ProfileChoice,
    folder: &str,
    has_cookies: bool,
    resolve: impl FnOnce() -> Option<String>,
) -> Option<CookieTarget> {
    if !has_cookies || choice.skipped.iter().any(|skip| skip == folder) {
        return None;
    }
    if choice.main.as_deref() == Some(folder) {
        return Some(CookieTarget::Window);
    }
    choice.targets.get(folder).cloned().or_else(resolve).map(CookieTarget::Profile)
}

/// The OpenArc profile an imported one goes to: one of that name other than the window's, else a new one
/// (`importTargetProfile`).
fn target_profile(owner: &str, name: &str, used: &HashMap<String, String>) -> Option<String> {
    crate::profiles::refresh();
    crate::profiles::profiles()
        .into_iter()
        .find(|profile| {
            profile.directory_name != owner
                && profile.directory_name != crate::profiles::WINDOW_PROFILE
                && !used.values().any(|id| *id == profile.directory_name)
                && crate::profiles::name(profile) == name
        })
        .map(|profile| profile.directory_name)
        .or_else(|| crate::profiles::create(name))
}

/// What tells a profile from the browser's others: its folder's name, by which the browser's sidebar files call it. A
/// browser here twice, on its own and as a Flatpak or snap, has folders of one name in each: the first keeps it, and
/// the others go by their whole path.
fn profile_key(profiles: &[CoreImportProfile], directory: &str) -> String {
    let name = folder_name(directory);
    match profiles.iter().find(|profile| folder_name(&profile.directory) == name) {
        Some(first) if first.directory != directory => directory.to_owned(),
        _ => name,
    }
}

fn folder_name(directory: &str) -> String {
    Path::new(directory).file_name().map_or_else(|| directory.to_owned(), |name| name.to_string_lossy().into_owned())
}

/// Between the parts of a result, in every language.
const PART_SEPARATOR: &str = " · ";

/// `Bookmarks × 3`, as `BrowserStrings.onboardingImportCount` writes it.
fn count_part(count: usize, item: &str) -> String {
    tf("browser.onboarding.import_count", &[&t(item), &count.to_string()])
}

/// The symbols the shell draws, for icon names another browser gives.
struct ShellSymbols;

impl CoreImportSymbols for ShellSymbols {
    fn symbol_exists(&self, name: String) -> bool {
        crate::ui::symbols::exists(&name)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use openarc_core::import::sidebar::CoreImportedSpace;

    #[test]
    fn html_bookmark_picker_accepts_both_extensions_and_preserves_folders() {
        let folder = std::env::temp_dir().join(crate::session::new_id());
        std::fs::create_dir(&folder).unwrap();
        for ext in ["HTM", "html", "txt"] {
            let path = folder.join(format!("Bookmarks.{ext}"));
            std::fs::write(
                &path,
                r#"<DL><p><DT><H3>Books</H3><DL><p>
                <DT><A HREF="https://example.org/read">Read</A>
                </DL><p></DL><p>"#,
            )
            .unwrap();
            let items = read_bookmarks_html(&path, "Folder");
            if ext == "txt" {
                assert!(items.is_empty());
            } else {
                assert_eq!(items[0].title, "Books");
                assert_eq!(items[0].children[0].url_string.as_deref(), Some("https://example.org/read"));
            }
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn unreadable_sign_ins_do_not_allocate_profiles_or_fall_back_to_the_window() {
        let mut choice =
            ProfileChoice { main: Some("Default".into()), skipped: vec!["Skipped".into()], ..Default::default() };
        let unexpected = || panic!("should not allocate a profile");
        assert_eq!(cookie_target(&choice, "Work", false, unexpected), None);
        assert_eq!(cookie_target(&choice, "Skipped", true, unexpected), None);
        assert_eq!(cookie_target(&choice, "Default", true, unexpected), Some(CookieTarget::Window));
        assert_eq!(cookie_target(&choice, "Work", true, || None), None);
        let work = CookieTarget::Profile("Profile 2".into());
        assert_eq!(cookie_target(&choice, "Work", true, || Some("Profile 2".into())), Some(work));
        choice.targets.insert("Work".into(), "Profile 3".into());
        let target = cookie_target(&choice, "Work", true, unexpected).unwrap();
        assert_eq!(target.directory(), Some("Profile 3"));
    }

    #[test]
    fn a_space_whose_profile_is_not_here_goes_with_the_main_one() {
        let space = |title: &str, profile: Option<&str>| CoreImportedSpace {
            title: Some(title.into()),
            icon: None,
            theme: None,
            profile_directory: profile.map(str::to_owned),
            pinned: Vec::new(),
        };
        let mut sidebar = CoreImportedSidebar {
            spaces: vec![
                space("Home", Some("Crest-1")),
                space("Work", Some("Crest-2")),
                space("Synced", Some("Crest-3")),
            ],
            ..Default::default()
        };
        place_spaces_without_profile(&mut sidebar, &["Crest-1".into(), "Crest-2".into()], Some("Crest-1"));
        let profiles: Vec<_> = sidebar.spaces.iter().map(|space| space.profile_directory.as_deref().unwrap()).collect();
        assert_eq!(profiles, ["Crest-1", "Crest-2", "Crest-1"]);
        let choice =
            ProfileChoice { main: Some("Crest-1".into()), skipped: vec!["Crest-2".into()], ..Default::default() };
        assert_eq!(profiles.iter().map(|folder| choice.includes(folder)).collect::<Vec<_>>(), [true, false, true]);
    }

    #[test]
    fn one_browser_installed_twice_keeps_its_profiles_apart() {
        let profile = |directory: &str| CoreImportProfile {
            name: String::new(),
            directory: directory.to_owned(),
            last_used: None,
        };
        let own = ["/c/google-chrome/Default", "/c/google-chrome/Profile 1"];
        let flatpak = "/f/google-chrome/Default";
        let profiles = [profile(own[0]), profile(own[1]), profile(flatpak)];
        assert_eq!(own.map(|directory| profile_key(&profiles, directory)), ["Default", "Profile 1"]);
        assert_eq!(profile_key(&profiles, flatpak), flatpak);
        assert_eq!(profile_key(&[], own[0]), "Default");
    }

    #[test]
    fn import_report_preserves_category_names_for_single_items() {
        assert_eq!(count_part(1, "browser.onboarding.item_signins"), "Sign-ins (cookies) × 1");
        assert_eq!(count_part(3, "browser.onboarding.item_boosts"), "Boosts × 3");
        let counts = SidebarImportCounts { spaces: 1, pinned_tabs: 2, ..Default::default() };
        assert_eq!(sidebar_part(counts), "Spaces × 1 · Pinned tabs × 2");
    }

    #[test]
    fn a_fixture_key_is_local_to_its_home() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Core/openarc-core/tests/fixtures/arc-profile");
        assert!(fixture_key(CoreImportSource::Chrome, &root).is_none());
        assert!(fixture_key(CoreImportSource::Arc, &root.join("other")).is_none());
        let key = fixture_key(CoreImportSource::Arc, &root);
        if cfg!(all(target_os = "macos", debug_assertions)) {
            let profile = root.join("Library/Application Support/Arc/User Data/Default");
            let cookies = openarc_core::import::chromium::cookies_with(&profile, &key.unwrap(), 1_800_000_000.0);
            assert_eq!(cookies.len(), 1);
            assert_eq!(cookies[0].value, "fixture-session-token");
        } else {
            assert!(key.is_none());
        }
    }

    #[test]
    fn only_chosen_profiles_and_items_contribute_logins_and_cookies() {
        use openarc_core::import::sealed::fixture::{CookieFixture, hashed, seal_cbc, write_chromium_profile};
        let home = std::env::temp_dir().join(format!("openarc-import-{}", crate::session::new_id()));
        let locations = CoreImportLocations {
            application_support: home.join("support").to_string_lossy().into_owned(),
            home: home.to_string_lossy().into_owned(),
        };
        let source = CoreImportSource::Chrome;
        let root = source.data_directory(&locations).unwrap();
        let key = openarc_core::import::import_chromium_key(b"stand-in".to_vec());
        for (folder, user) in [("Default", "personal"), ("Profile 2", "work")] {
            let cookie = CookieFixture {
                host: "example.test",
                name: "session",
                sealed: seal_cbc(b"v10", &hashed("example.test", user), &key),
                secure: true,
                http_only: true,
            };
            let login = ("https://example.test/", user, seal_cbc(b"v10", user.as_bytes(), &key));
            write_chromium_profile(&root.join(folder), &[login], &[cookie]).unwrap();
        }
        let found = openarc_core::import::sources::import_detect(locations, Vec::new())
            .into_iter()
            .find(|found| found.source == source)
            .unwrap();
        assert_eq!(found.profiles.len(), 2);
        let mut request =
            Request { found, skipped: vec![], items: vec![CoreImportItem::Passwords, CoreImportItem::SignIns] };
        let read_selected = |request: &Request| {
            read(
                source,
                &request.chosen(),
                Some(ChromiumKeys::Mac(key.clone())),
                false,
                false,
                false,
                request.wants(CoreImportItem::Passwords),
                request.wants(CoreImportItem::SignIns),
                false,
            )
        };
        let both = read_selected(&request);
        assert_eq!(both.logins.len(), 2);
        assert_eq!(both.cookies.len(), 2);
        for (folder, user) in [("Default", "personal"), ("Profile 2", "work")] {
            let (_, cookies) = both.cookies.iter().find(|(name, _)| folder_name(name) == folder).unwrap();
            assert_eq!(cookies.len(), 1);
            assert_eq!(cookies[0].value, user);
        }
        request.skipped.push(root.join("Default").to_string_lossy().into_owned());
        for credentials in [true, false] {
            for sessions in [true, false] {
                request.items.clear();
                if credentials {
                    request.items.push(CoreImportItem::Passwords);
                }
                if sessions {
                    request.items.push(CoreImportItem::SignIns);
                }
                let selected = read_selected(&request);
                assert_eq!(selected.logins.len(), usize::from(credentials));
                if credentials {
                    assert_eq!(selected.logins[0].username, "work");
                    assert_eq!(selected.logins[0].password, "work");
                }
                assert_eq!(selected.cookies.len(), usize::from(sessions));
                if sessions {
                    assert_eq!(folder_name(&selected.cookies[0].0), "Profile 2");
                    assert_eq!(selected.cookies[0].1[0].value, "work");
                }
            }
        }
        request.skipped.push(root.join("Profile 2").to_string_lossy().into_owned());
        assert!(request.chosen().is_empty());
        std::fs::remove_dir_all(home).unwrap();
    }
}
