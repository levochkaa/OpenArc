//! Importing from another browser, as Settings' import rows and OpenArc ▸ Import from Another Browser… start it: the
//! welcome's import step on its own (`ui::onboarding`), and the import that step runs, as the Mac app's
//! `BrowserChromeModel.importProfiles` does it: Spaces into the front window, bookmarks into the engine's file,
//! history beside the engine's own, passwords into this copy's keychain service, sign-ins into the profiles' pages,
//! extensions' store pages as tabs and site searches into the settings.

use std::{collections::HashMap, path::Path};

use gpui::{App, AsyncApp};
use openarc_core::{
    bookmarks::CoreBookmarkStore,
    import::{
        CoreBookmarkImportItem, CoreImportEngine, CoreImportItem, CoreImportLocations, CoreImportProfile,
        CoreImportSource, CoreImportedCookie, CoreImportedLogin, CoreSearchDocument,
        sidebar::{CoreImportSymbols, CoreSidebarImportError},
        sources::CoreDetectedImport,
    },
};

use super::{t, tf};
use crate::session::{ProfileChoice, SidebarImportCounts};

/// The most pages of history one profile brings (`BrowserProfileImporter.history(limit:)`).
const HISTORY_LIMIT: i64 = 50_000;

/// Opens the import, the browser picked when it was named.
pub fn start(source: Option<CoreImportSource>, cx: &mut App) {
    cx.defer(move |cx| crate::ui::onboarding::open_import_from(source, cx));
}

/// Settings' Bookmarks File (HTML): a Netscape bookmarks export from any browser, into a folder of its own in the
/// window profile's bookmarks (`BrowserChromiumBookmarks.importBookmarksHTML`), and how many came, in a sheet over
/// Settings as `bookmarksHTMLImportRow` shows it.
pub fn import_bookmarks_html(window: &mut gpui::Window, cx: &mut App) {
    let title = t("browser.settings.import_bookmarks_html");
    let Some(path) = openarc_native::settings::choose_file(&["html", "htm"], &title, &t("browser.settings.import"))
    else {
        return;
    };
    let items = std::fs::read(&path)
        .map(|data| openarc_core::import::netscape::bookmark_items(&data, &t("browser.bookmarks.untitled_folder")))
        .unwrap_or_default();
    let count = if items.is_empty() {
        0
    } else {
        crate::profiles::directory(crate::profiles::WINDOW_PROFILE).map_or(0, |directory| {
            CoreBookmarkStore::new(vec![directory], t("browser.bookmarks.untitled_folder"))
                .import_items(items, t("browser.bookmarks.imported_html_folder"))
        })
    };
    let message = match count {
        0 => t("browser.settings.import_bookmarks_html_empty"),
        1 => t("browser.settings.import_bookmarks_html_one"),
        count => tf("browser.settings.import_bookmarks_html_result", &[&count.to_string()]),
    };
    // NSAlert's own button when none is added.
    let answer = window.prompt(gpui::PromptLevel::Info, &title, Some(&message), &[gpui::PromptButton::ok("OK")], cx);
    cx.spawn(async move |_| {
        let _ = answer.await;
    })
    .detach();
}

/// Settings' exported Easels row: File ▸ Import Easel… in the front browser window, whose current Space takes them.
pub fn import_easels(cx: &mut App) {
    let Some(front) = crate::ui::window::windows::agent_windows(cx).first().copied() else { return };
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
    let source = CoreImportSource::ALL.into_iter().find(|source| source.id() == id).ok_or("no such browser")?;
    let home = home
        .map(str::to_owned)
        .or_else(|| std::env::var("OPENARC_IMPORT_HOME").ok())
        .filter(|home| Path::new(home).is_absolute())
        .ok_or("missing absolute fixture home")?;
    let locations = super::advanced::import_locations_in(Some(&home));
    let found = openarc_core::import::sources::import_detect(locations.clone(), Vec::new())
        .into_iter()
        .find(|found| found.source == source)
        .ok_or("the browser keeps no profile there")?;
    let items = source.supported_items().into_iter().filter(|item| *item != CoreImportItem::Passwords).collect();
    let request = Request { found, skipped: Vec::new(), items };
    CHECK_RESULT.with(|result| *result.borrow_mut() = None);
    let fixtures = Some(std::path::PathBuf::from(home));
    cx.spawn(async move |cx| {
        let line = run_in(request, locations, fixtures, cx).await;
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
    bookmarks: Vec<(String, Vec<CoreBookmarkImportItem>)>,
    history: Vec<CoreSearchDocument>,
    logins: Vec<CoreImportedLogin>,
    /// By the profile folder they came from.
    cookies: Vec<(String, Vec<CoreImportedCookie>)>,
    extensions: Vec<String>,
}

/// Runs the import and reports it in one line, as the welcome shows it.
pub async fn run(request: Request, cx: &mut AsyncApp) -> String {
    let fixtures = std::env::var_os("OPENARC_IMPORT_HOME").filter(|home| !home.is_empty()).map(Into::into);
    run_in(request, super::import_locations(), fixtures, cx).await
}

/// [`run`], the browser's files read from `locations`; `fixtures`, a home of fixtures, stands in for the keychain.
async fn run_in(
    request: Request,
    locations: CoreImportLocations,
    fixtures: Option<std::path::PathBuf>,
    cx: &mut AsyncApp,
) -> String {
    let chosen = request.chosen();
    let Some(first) = chosen.first().cloned() else { return t("browser.onboarding.import_nothing_done") };
    let source = request.found.source;
    let folder = |profile: &CoreImportProfile| folder_name(&profile.directory);
    let main = chosen.iter().find(|profile| folder(profile) == "Default").cloned().unwrap_or(first);

    // Every other profile goes to an OpenArc profile of its name, which takes its Spaces and sign-ins.
    let mut targets = HashMap::new();
    if request.wants(CoreImportItem::Spaces) || request.wants(CoreImportItem::SignIns) {
        for profile in chosen.iter().filter(|profile| profile.directory != main.directory) {
            if let Some(target) = target_profile(&profile.name, &targets) {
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
    let choice = ProfileChoice { skipped, targets: targets.clone(), main: Some(folder(&main)) };
    if request.wants(CoreImportItem::Spaces) {
        parts.push(cx.update(|cx| import_sidebar(source, &choice, &locations, cx)));
    }
    let profile_spaces: Vec<(String, String)> = chosen
        .iter()
        .filter_map(|profile| Some((profile.name.clone(), targets.get(&folder(profile))?.clone())))
        .collect();
    if !profile_spaces.is_empty() {
        cx.update(|cx| {
            if let Some(front) = crate::ui::window::windows::agent_windows(cx).first() {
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
    let can_save = fixtures.is_none();
    let reading = chosen.clone();
    let read = cx
        .background_executor()
        .spawn(async move {
            // One browser seals every profile with the same key; the keychain asks the person first.
            let key = if (passwords || sign_ins) && source.engine() == CoreImportEngine::Chromium {
                source.keychain_service().and_then(|service| chromium_key(service, fixtures.as_deref()))
            } else {
                None
            };
            read(source, &reading, key, bookmarks, history, passwords, sign_ins, extensions)
        })
        .await;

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
        let count = crate::profiles::directory(crate::profiles::WINDOW_PROFILE).map_or(0, |directory| {
            CoreBookmarkStore::new(vec![directory], t("browser.bookmarks.untitled_folder"))
                .import_items(items, tf("browser.bookmarks.imported_from", &[source.browser_name()]))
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
    if history && !read.history.is_empty() {
        let count = read.history.len();
        crate::ui::favicons::import_history(read.history);
        parts.push(count_part(count, "browser.onboarding.item_history"));
    }
    if passwords && can_save {
        let service = super::profiles::keychain_service("passwords");
        let saved = read
            .logins
            .iter()
            .filter(|login| {
                let host = login.origin.split_once("://").map_or(login.origin.as_str(), |(_, rest)| rest);
                openarc_native::settings::set_keychain_data(
                    &service,
                    &format!("{}\n{}", login.origin, login.username),
                    &format!("OpenArc: {host}"),
                    Some(login.password.as_bytes()),
                )
            })
            .count();
        if saved > 0 {
            parts.push(count_part(saved, "browser.onboarding.item_passwords"));
        }
    }
    if sign_ins {
        let front = cx.update(|cx| crate::ui::window::windows::agent_windows(cx).first().copied());
        let mut set = 0;
        if let Some(front) = front {
            for (profile, cookies) in &read.cookies {
                if !choice.includes(profile) {
                    continue;
                }
                let target = targets.get(profile).map(String::as_str);
                let task = cx
                    .update(|cx| front.update(cx, |view, window, cx| view.import_cookies(target, cookies, window, cx)));
                if let Ok(task) = task {
                    set += task.await;
                }
            }
        }
        if set > 0 {
            parts.push(count_part(set, "browser.onboarding.item_signins"));
        }
    }
    if extensions && !read.extensions.is_empty() {
        cx.update(|cx| {
            for url in &read.extensions {
                crate::ui::window::windows::open_url_as_tab(url, cx);
            }
        });
        parts.push(count_part(read.extensions.len(), "browser.onboarding.item_extensions"));
    }
    parts.extend(import_browser_files(&request, locations, &choice, cx).await);
    if parts.is_empty() { t("browser.onboarding.import_nothing_done") } else { parts.join(" · ") }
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
            let (spaces, _) = crate::ui::window::windows::front_spaces(cx);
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
            && let Some(store) = crate::ui::window::windows::front_storage(cx).and_then(|storage| storage.core_store())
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
    key: Option<Vec<u8>>,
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
        if bookmarks && let Some(items) = core::import_profile_bookmarks(source, directory.clone()) {
            read.bookmarks.push((profile.name.clone(), items));
        }
        if history {
            read.history.extend(core::import_profile_history(source, directory.clone(), HISTORY_LIMIT));
        }
        if passwords && let Some(key) = &key {
            read.logins.extend(core::import_chromium_logins(directory.clone(), key.clone()));
        }
        if sign_ins {
            let cookies = core::import_profile_cookies(source, directory.clone(), key.clone(), now);
            if !cookies.is_empty() {
                read.cookies.push((folder_name(&profile.directory), cookies));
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
    locations: &CoreImportLocations,
    cx: &mut App,
) -> String {
    let name = source.browser_name();
    let Some(front) = crate::ui::window::windows::agent_windows(cx).first().copied() else {
        return t("browser.sidebar_import.unavailable");
    };
    let sidebar = match openarc_core::import::sidebar::load_with(source, locations, &ShellSymbols) {
        Ok(sidebar) => sidebar,
        Err(CoreSidebarImportError::Missing) => return tf("browser.sidebar_import.missing", &[name]),
        Err(_) => return tf("browser.sidebar_import.unreadable", &[name]),
    };
    let counts: SidebarImportCounts =
        front.update(cx, |view, _, cx| view.import_sidebar(&sidebar, choice, cx)).unwrap_or_default();
    if !counts.is_empty() {
        return tf(
            "browser.sidebar_import.result",
            &[
                &counts.spaces.to_string(),
                &counts.pinned_tabs.to_string(),
                &counts.folders.to_string(),
                &counts.favorites.to_string(),
            ],
        );
    }
    // Spaces skipped as already imported, not an empty sidebar.
    if sidebar.spaces.is_empty() {
        tf("browser.sidebar_import.nothing", &[name])
    } else {
        tf("browser.sidebar_import.already_imported", &[name])
    }
}

/// The OpenArc profile an imported one goes to: one of that name other than the window's, else a new one
/// (`importTargetProfile`).
fn target_profile(name: &str, used: &HashMap<String, String>) -> Option<String> {
    crate::profiles::refresh();
    crate::profiles::profiles()
        .into_iter()
        .find(|profile| {
            profile.directory_name != crate::profiles::WINDOW_PROFILE
                && !used.values().any(|id| *id == profile.directory_name)
                && crate::profiles::name(profile) == name
        })
        .map(|profile| profile.directory_name)
        .or_else(|| crate::profiles::create(name))
}

/// The key a Chromium browser seals passwords and cookies with, from its keychain item; macOS asks the person
/// first. A home of fixtures never reaches the person's keychain: debug builds read a stand-in for the item from it,
/// `.openarc-test-keychain/<service>`, as the Mac app's `encryptionKey` does.
fn chromium_key(service: &str, fixtures: Option<&Path>) -> Option<Vec<u8>> {
    let password = match fixtures {
        Some(home) if cfg!(debug_assertions) => {
            std::fs::read(home.join(".openarc-test-keychain").join(service)).ok()?
        }
        Some(_) => return None,
        None => openarc_native::settings::keychain_data(service, "")?,
    };
    Some(openarc_core::import::import_chromium_key(password))
}

fn folder_name(directory: &str) -> String {
    Path::new(directory).file_name().map_or_else(|| directory.to_owned(), |name| name.to_string_lossy().into_owned())
}

/// `3 bookmarks`, as `BrowserStrings.onboardingImportCount` writes it.
fn count_part(count: usize, item: &str) -> String {
    format!("{count} {}", t(item).to_lowercase())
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

    #[test]
    fn a_fixture_key_is_local_to_its_home() {
        let root = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../Core/openarc-core/tests/fixtures/arc-profile");
        assert!(chromium_key("Missing", Some(&root)).is_none());
        assert!(chromium_key("Arc Safe Storage", Some(&root.join("other"))).is_none());
        let key = chromium_key("Arc Safe Storage", Some(&root));
        if cfg!(debug_assertions) {
            let profile = root.join("Library/Application Support/Arc/User Data/Default");
            let cookies = openarc_core::import::chromium::cookies(&profile, &key.unwrap(), 1_800_000_000.0);
            assert_eq!(cookies.len(), 1);
            assert_eq!(cookies[0].value, "fixture-session-token");
        } else {
            assert!(key.is_none());
        }
    }
}
