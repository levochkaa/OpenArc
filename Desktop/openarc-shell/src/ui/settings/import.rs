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

thread_local! {
    /// The line the last [`import_for_check`] ended with.
    static CHECK_RESULT: std::cell::RefCell<Option<String>> = const { std::cell::RefCell::new(None) };
}

/// The control file's `import <browser> [home]`: imports everything the browser found in `home` (a home of
/// fixtures; the person's when left out) hands over but passwords, with every profile, as the welcome's import
/// does once the person confirms; [`check_result`] then tells what came.
pub fn import_for_check(id: &str, home: Option<&str>, cx: &mut App) -> Result<(), String> {
    let source = CoreImportSource::ALL.into_iter().find(|source| source.id() == id).ok_or("no such browser")?;
    let locations = super::advanced::import_locations_in(home);
    let found = openarc_core::import::sources::import_detect(locations.clone(), Vec::new())
        .into_iter()
        .find(|found| found.source == source)
        .ok_or("the browser keeps no profile there")?;
    let items = source.supported_items().into_iter().filter(|item| *item != CoreImportItem::Passwords).collect();
    let request = Request { found, skipped: Vec::new(), items };
    CHECK_RESULT.with(|result| *result.borrow_mut() = None);
    cx.spawn(async move |cx| {
        let line = run_in(request, locations, cx).await;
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
    run_in(request, super::import_locations(), cx).await
}

/// [`run`], the browser's sidebar files read from `locations`.
async fn run_in(request: Request, locations: CoreImportLocations, cx: &mut AsyncApp) -> String {
    let chosen = request.chosen();
    let Some(first) = chosen.first().cloned() else { return t("browser.onboarding.import_nothing_done") };
    let source = request.found.source;
    let folder = |profile: &CoreImportProfile| folder_name(&profile.directory);
    let main = chosen.iter().find(|profile| folder(profile) == "Default").cloned().unwrap_or(first);

    // Every other profile goes to an OpenArc profile of its name, which takes its Spaces and sign-ins.
    let mut targets = HashMap::new();
    if request.wants(CoreImportItem::Spaces) || request.wants(CoreImportItem::SignIns) {
        for profile in chosen.iter().filter(|profile| profile.directory != main.directory) {
            if let Some(target) = target_profile(&profile.name) {
                targets.insert(folder(profile), target);
            }
        }
    }

    let mut parts = Vec::new();
    if request.wants(CoreImportItem::Spaces) {
        let skipped = request
            .found
            .profiles
            .iter()
            .map(folder)
            .filter(|name| !chosen.iter().any(|profile| folder(profile) == *name))
            .collect();
        let choice = ProfileChoice { skipped, targets: targets.clone() };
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
    let reading = chosen.clone();
    let read = cx
        .background_executor()
        .spawn(async move {
            // One browser seals every profile with the same key; the keychain asks the person first.
            let key = if (passwords || sign_ins) && source.engine() == CoreImportEngine::Chromium {
                source.keychain_service().and_then(chromium_key)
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
    if passwords {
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
        let set: usize = cx.update(|cx| {
            let Some(front) = crate::ui::window::windows::agent_windows(cx).first().copied() else { return 0 };
            read.cookies
                .iter()
                .map(|(profile, cookies)| {
                    let target = targets.get(profile).cloned();
                    front.read(cx).map_or(0, |view| view.import_cookies(target.as_deref(), cookies))
                })
                .sum()
        });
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
    if parts.is_empty() { t("browser.onboarding.import_nothing_done") } else { parts.join(" · ") }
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
fn target_profile(name: &str) -> Option<String> {
    crate::profiles::refresh();
    crate::profiles::profiles()
        .into_iter()
        .find(|profile| {
            profile.directory_name != crate::profiles::WINDOW_PROFILE && crate::profiles::name(profile) == name
        })
        .map(|profile| profile.directory_name)
        .or_else(|| crate::profiles::create(name))
}

/// The key a Chromium browser seals passwords and cookies with, from its keychain item; macOS asks the person
/// first.
fn chromium_key(service: &str) -> Option<Vec<u8>> {
    let password = openarc_native::settings::keychain_data(service, "")?;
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
