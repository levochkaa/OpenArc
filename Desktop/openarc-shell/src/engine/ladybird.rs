//! Ladybird beside the engine the process launched on (docs/engine-switching.md). On macOS it starts inside the
//! process: its pages are `BrowserChromePage`s, which the Chrome engine's layer (`openarc_chrome`) keeps and drives
//! beside Chrome's, and their events come through that layer's sink. On Linux it runs as a process of its own
//! ([`super::ladybird_host`]). Their ids carry [`PAGE_TAG`] on both. What their pages share is here: the app's
//! `openarc://` pages, the scripts a page runs once loaded and the built-in blocker's lists.

#[cfg(target_os = "macos")]
use std::ffi::c_void;
use std::{
    cell::RefCell,
    collections::{HashMap, HashSet},
    path::Path,
};

#[cfg(target_os = "macos")]
pub use openarc_chrome::SchemePage;
use openarc_core::content_blocking::{blocker::CoreFilterListKind, extra::FilterList};
use openarc_core::web::internal_pages::{
    CoreInternalPageEngine, CoreInternalPageKind, internal_page, internal_page_html, is_password_settings_url,
    message_page_html, password_settings_url,
};

use super::PageId;
#[cfg(target_os = "macos")]
use super::{ChromeEngine, MediaAction, PageCommand, PageEngine};
use crate::ui::settings::strings::t;

/// The bit Ladybird's page ids carry, its permission prompts' and its dialogs' (`kLadybirdPageTag` in the Mac's
/// layer, `LADYBIRD_PAGE_TAG` in Linux's host).
pub const PAGE_TAG: PageId = 2 << 40;

/// What a Ladybird page shows at an `openarc://` address the shell serves.
#[cfg(not(target_os = "macos"))]
pub enum SchemePage {
    /// The page's status and HTML: Linux's host shows the HTML whatever the status.
    Html(#[allow(dead_code)] u16, String),
    /// The shell took the address itself (the passwords page's Open Settings): the navigation stops.
    Taken,
}

type ScriptProvider = Box<dyn Fn(&str) -> Vec<String>>;

/// Keeps the scripts a document of an address runs, for [`scripts_after_load`].
pub fn set_document_scripts(provider: ScriptProvider) {
    DOCUMENT_SCRIPTS.with(|slot| *slot.borrow_mut() = Some(provider));
}

thread_local! {
    /// The scripts a document of an address runs (a site's Boost), as the windows hand them to every engine.
    static DOCUMENT_SCRIPTS: RefCell<Option<ScriptProvider>> = const { RefCell::new(None) };
    /// Each Ladybird page's address, for the scripts it runs once loaded.
    static ADDRESSES: RefCell<HashMap<PageId, String>> = RefCell::new(HashMap::new());
    /// The Ladybird pages loading now, and those whose load just finished: the layer reports a page's state again
    /// on each change of address or history.
    static LOADING: RefCell<HashSet<PageId>> = RefCell::new(HashSet::new());
    static FINISHED: RefCell<HashSet<PageId>> = RefCell::new(HashSet::new());
    /// Ladybird runs in this process ([`started`]).
    static RUNNING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// What Ladybird's blocker got last: the lists' kinds and the sites where nothing blocks.
    static SENT: RefCell<Option<(Vec<String>, Vec<String>)>> = const { RefCell::new(None) };
}

/// Follows whether a Ladybird page loads: true when the page runs [`scripts_after_load`], once a load it started has
/// finished, as the Mac app's tab does (`webKitPageDidChangeLoading`). The layer reports the finished load before the
/// address the page ended at, then the state again with it, so the scripts wait for that second report.
pub fn note_loading(page: PageId, loading: bool) -> bool {
    let started = LOADING.with(|pages| {
        let mut pages = pages.borrow_mut();
        if loading {
            pages.insert(page);
            false
        } else {
            pages.remove(&page)
        }
    });
    FINISHED.with(|pages| {
        let mut pages = pages.borrow_mut();
        if loading {
            pages.remove(&page);
            false
        } else if started {
            pages.insert(page);
            false
        } else {
            pages.remove(&page)
        }
    })
}

/// What a Ladybird page runs once its document has loaded, as it cannot run a script as the document starts: the
/// site's Boost, then the userscripts' `loaded_source`, as the Mac app's Ladybird tabs run them
/// (`runLoadedUserScriptsInPage`). Each runs at most once per document. A private page runs none.
pub fn scripts_after_load(page: PageId) -> Vec<String> {
    if crate::userscripts::is_private_page(page) {
        return Vec::new();
    }
    let url = ADDRESSES.with(|addresses| addresses.borrow().get(&page).cloned()).unwrap_or_default();
    if url.is_empty() || url == "about:blank" {
        return Vec::new();
    }
    let mut scripts =
        DOCUMENT_SCRIPTS.with(|provider| provider.borrow().as_ref().map(|provider| provider(&url))).unwrap_or_default();
    #[cfg(target_os = "macos")]
    scripts.extend(crate::ui::space_theme::sharing::script(page));
    scripts.push(crate::protocol_handlers::page_script());
    scripts.extend(crate::userscripts::loaded_page_scripts(page));
    // Each is a statement; as an expression it runs as soon as the console takes it, where the layer would first wait
    // for a statement to fail as one.
    scripts.into_iter().map(|script| format!("(() => {{\n{script}\n}})()")).collect()
}

/// Follows a Ladybird page's address, and forgets the page once it closed.
pub fn note_address(page: PageId, url: Option<&str>) {
    ADDRESSES.with(|addresses| match url {
        Some(url) => addresses.borrow_mut().insert(page, url.to_owned()),
        None => addresses.borrow_mut().remove(&page),
    });
    if url.is_none() {
        LOADING.with(|pages| pages.borrow_mut().remove(&page));
        FINISHED.with(|pages| pages.borrow_mut().remove(&page));
    }
}

/// Gives Ladybird's tabs the app's `openarc://` pages, as the Mac app's `BrowserLadybirdEngineMain.mm` does; the
/// passwords page's Open Settings link runs `open_passwords` instead (Settings ▸ Passwords). Set once.
pub fn install_scheme_pages(open_passwords: impl Fn() + 'static) {
    // The app's resources: the bundle's on macOS, the executable's folder elsewhere.
    let resources = std::env::current_exe()
        .ok()
        .and_then(|program| {
            program
                .ancestors()
                .find(|folder| folder.file_name().is_some_and(|name| name == "Contents"))
                .map(|contents| contents.join("Resources"))
                .or_else(|| program.parent().map(Path::to_path_buf))
        })
        .unwrap_or_default();
    let provider = move |url: &str| {
        if crate::protocol_handlers::take_handoff(url) {
            return SchemePage::Taken;
        }
        if is_password_settings_url(url.to_owned()) {
            open_passwords();
            return SchemePage::Taken;
        }
        scheme_page(url, &resources)
    };
    #[cfg(target_os = "macos")]
    openarc_chrome::set_ladybird_scheme_pages(provider);
    #[cfg(not(target_os = "macos"))]
    SCHEME_PAGES.with(|slot| *slot.borrow_mut() = Some(Box::new(provider)));
}

#[cfg(not(target_os = "macos"))]
thread_local! {
    /// The provider [`install_scheme_pages`] set.
    static SCHEME_PAGES: RefCell<Option<Box<dyn Fn(&str) -> SchemePage>>> = const { RefCell::new(None) };
}

/// What a Ladybird page shows at the app's `url` (Linux's host asks before it loads one).
#[cfg(not(target_os = "macos"))]
pub fn app_page(url: &str) -> SchemePage {
    SCHEME_PAGES
        .with(|slot| slot.borrow().as_ref().map(|provider| provider(url)))
        .unwrap_or_else(|| scheme_page(url, Path::new("")))
}

/// The page for an internal address on Ladybird (`BrowserWebKitInternalPages.ladybirdPageHTML`): the Easel's and
/// the note's empty pages, the credits from `resources`, the passwords page that points at Settings, and a short
/// page for the pages Ladybird keeps no counterpart for. Ladybird shows its own settings before it asks.
pub fn scheme_page(url: &str, resources: &Path) -> SchemePage {
    let not_found = || SchemePage::Html(404, internal_page_html(CoreInternalPageKind::NotFound).unwrap_or_default());
    match internal_page(url.to_owned(), CoreInternalPageEngine::Ladybird) {
        CoreInternalPageKind::Credits => ["ChromiumCredits.html", "Credits.html"]
            .iter()
            .find_map(|name| std::fs::read_to_string(resources.join(name)).ok())
            .map_or_else(not_found, |html| SchemePage::Html(200, html)),
        CoreInternalPageKind::Passwords => SchemePage::Html(
            200,
            message_page_html(
                t("browser.settings.passwords"),
                t("browser.internal_page.passwords_in_settings"),
                Some(t("browser.share.open_settings")),
                Some(password_settings_url()),
            ),
        ),
        CoreInternalPageKind::Unavailable => SchemePage::Html(
            200,
            message_page_html(
                t("browser.webkit_engine.internal_page.title"),
                t("browser.webkit_engine.internal_page"),
                None,
                None,
            ),
        ),
        CoreInternalPageKind::UnavailableOnLadybird => SchemePage::Html(
            200,
            message_page_html(
                t("browser.ladybird_engine.internal_page.title"),
                t("browser.ladybird_engine.internal_page"),
                None,
                None,
            ),
        ),
        CoreInternalPageKind::NotFound => not_found(),
        page @ (CoreInternalPageKind::Easel | CoreInternalPageKind::Note) => {
            internal_page_html(page).map_or_else(not_found, |html| SchemePage::Html(200, html))
        }
    }
}

/// Hands the built-in blocker's lists turned on and the sites where nothing blocks to Ladybird's own blocker, which no
/// request filter of the shell sees, as the Mac app's `BrowserLadybirdContentBlocking` does. Call it once Ladybird runs
/// and after the blocker's settings change; nothing goes when nothing changed.
pub fn content_blocker_changed() {
    if !RUNNING.with(std::cell::Cell::get) {
        return;
    }
    let mut settings = crate::content_blocking::stored_settings();
    let mut lists: Vec<_> =
        crate::content_blocking::enabled_kinds_of(&settings).into_iter().map(FilterList::Kind).collect();
    // Ladybird keeps three lists, so an added one goes at the end of its kind's.
    for list in crate::content_blocking::extra_lists() {
        match list.kind() {
            CoreFilterListKind::Ads => settings.blocks_ads = true,
            CoreFilterListKind::Trackers => settings.blocks_trackers = true,
            CoreFilterListKind::CookieBanners => settings.blocks_cookie_banners = true,
        }
        lists.push(FilterList::Extra(list));
    }
    let sites = settings.sites_without_blocking();
    let names: Vec<String> = lists.iter().map(|list| list.name().to_owned()).collect();
    if SENT.with(|sent| sent.borrow().as_ref().is_some_and(|sent| sent.0 == names && sent.1 == sites)) {
        return;
    }
    let mut texts: Vec<(&str, String)> = Vec::new();
    for list in lists {
        let kind = match list {
            FilterList::Kind(kind) => kind,
            FilterList::Extra(list) => list.kind(),
        };
        let Some(text) = crate::content_blocking::list_text(list) else { continue };
        match texts.iter_mut().find(|(name, _)| *name == kind.raw_value()) {
            Some((_, joined)) => {
                joined.push('\n');
                joined.push_str(&text);
            }
            None => texts.push((kind.raw_value(), text)),
        }
    }
    let lists: Vec<(&str, &str)> = texts.iter().map(|(kind, text)| (*kind, text.as_str())).collect();
    #[cfg(target_os = "macos")]
    openarc_chrome::set_ladybird_content_blocker(&lists, &sites);
    #[cfg(not(target_os = "macos"))]
    super::ladybird_host::set_content_blocker(&lists, &sites);
    SENT.with(|sent| *sent.borrow_mut() = Some((names, sites)));
}

pub fn invalidate_lists() {
    SENT.with(|sent| *sent.borrow_mut() = None);
}

/// Ladybird runs in this process now: its blocker gets the lists.
pub fn started() {
    RUNNING.with(|running| running.set(true));
    content_blocker_changed();
}

// load_html loses the original scheme URL on traversal and reports about:srcdoc.
// Keep a distinct, empty document in the back/forward list. Visits never reach it.
const HISTORY_DOCUMENT: &str = "data:text/html,%3Cmeta%20name%3Dopenarc-history%3E";

pub(super) fn document_url(url: &str) -> &str {
    if super::history_url(url) { HISTORY_DOCUMENT } else { url }
}

pub(super) fn display_url(url: String) -> String {
    if url == HISTORY_DOCUMENT {
        "openarc://history/".into()
    } else {
        openarc_core::web::internal_urls::chrome_engine_display_url(url)
    }
}

#[cfg(target_os = "macos")]
pub struct LadybirdEngine;

#[cfg(target_os = "macos")]
impl PageEngine for LadybirdEngine {
    fn name(&self) -> &'static str {
        "ladybird"
    }

    // Ladybird has one persistent store per process. Use the trait's refusal for a named profile.
    unsafe fn create_page(&self, parent: *mut c_void, _size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
        // A transfer can outlive the tab. Pass its explicit owner even for the primary store.
        let profile = crate::profiles::directory(crate::profiles::WINDOW_PROFILE);
        // SAFETY: the caller vouches for `parent`.
        unsafe { openarc_chrome::create_ladybird_page(parent, document_url(url), hidden, profile.as_deref(), false) }
    }

    unsafe fn create_private_page(&self, parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
        // SAFETY: the caller vouches for `parent`.
        let page = unsafe { openarc_chrome::create_ladybird_page(parent, document_url(url), hidden, None, true) };
        if let Some(page) = page {
            crate::userscripts::note_private_page(page);
        }
        page
    }

    fn has_private_pages(&self) -> bool {
        true
    }

    /// Kept for [`scripts_after_load`]: Ladybird has no hook as a document starts.
    fn set_document_scripts(&self, provider: Box<dyn Fn(&str) -> Vec<String>>) {
        set_document_scripts(provider);
    }

    /// Ladybird takes the address as it is: its layer answers `openarc://` itself.
    fn load(&self, page: PageId, url: &str) {
        openarc_chrome::load_url(page, document_url(url));
    }

    fn command(&self, page: PageId, command: PageCommand) {
        ChromeEngine.command(page, command);
    }

    fn set_hidden(&self, page: PageId, hidden: bool) {
        ChromeEngine.set_hidden(page, hidden);
    }

    fn set_focus(&self, page: PageId, focus: bool) {
        ChromeEngine.set_focus(page, focus);
    }

    fn set_bounds(&self, _page: PageId, _bounds: (i32, i32, i32, i32)) {}

    fn close(&self, page: PageId) {
        ChromeEngine.close(page);
    }

    unsafe fn attach_page(&self, page: PageId, parent: *mut c_void) -> bool {
        // SAFETY: the caller vouches for `parent`.
        unsafe { ChromeEngine.attach_page(page, parent) }
    }

    fn find(&self, page: PageId, text: &str, forward: bool, find_next: bool) {
        ChromeEngine.find(page, text, forward, find_next);
    }

    fn stop_finding(&self, page: PageId) {
        ChromeEngine.stop_finding(page);
    }

    fn evaluate(&self, page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
        ChromeEngine.evaluate(page, script, done);
    }

    fn renderer_process_id(&self, page: PageId) -> Option<u32> {
        ChromeEngine.renderer_process_id(page)
    }

    fn capture_preview(&self, page: PageId, pixel_width: f64, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        ChromeEngine.capture_preview(page, pixel_width, done);
    }

    fn capture_region(&self, page: PageId, fraction: [f64; 4], done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        ChromeEngine.capture_region(page, fraction, done);
    }

    fn set_muted(&self, page: PageId, muted: bool) {
        ChromeEngine.set_muted(page, muted);
    }

    fn control_media(&self, page: PageId, action: MediaAction) {
        ChromeEngine.control_media(page, action);
    }

    fn set_media_volume(&self, page: PageId, volume: f64) {
        ChromeEngine.set_media_volume(page, volume);
    }

    fn set_picture_in_picture(&self, page: PageId, active: bool) {
        ChromeEngine.set_picture_in_picture(page, active);
    }

    fn exit_fullscreen(&self, page: PageId) {
        ChromeEngine.exit_fullscreen(page);
    }

    fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
        ChromeEngine.answer_permission(prompt, allowed);
    }

    fn cancel_download(&self, id: u32) {
        ChromeEngine.cancel_download(id);
    }

    fn fill_password(&self, page: PageId, frame: &str, url_prefix: &str, username: &str, password: &str) {
        ChromeEngine.fill_password(page, frame, url_prefix, username, password);
    }

    /// Ladybird's layer answers the methods the agent CLI uses (`Runtime.evaluate`, `Page.captureScreenshot`).
    fn devtools(&self, page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
        ChromeEngine.devtools(page, method, params, done);
    }

    fn reload_ignoring_cache(&self, page: PageId) {
        ChromeEngine.reload_ignoring_cache(page);
    }

    fn zoom_level(&self, page: PageId) -> f64 {
        ChromeEngine.zoom_level(page)
    }

    fn set_zoom_level(&self, page: PageId, level: f64) {
        ChromeEngine.set_zoom_level(page, level);
    }

    fn print(&self, page: PageId) {
        ChromeEngine.print(page);
    }

    fn certificate_chain(&self, page: PageId) -> Vec<Vec<u8>> {
        ChromeEngine.certificate_chain(page)
    }

    /// Ladybird's own remote DevTools, where its layer offers them.
    fn show_devtools(&self, page: PageId, panel: Option<&str>) {
        ChromeEngine.show_devtools(page, panel);
    }

    fn send_action(&self, page: PageId, selector: &str) -> bool {
        ChromeEngine.send_action(page, selector)
    }

    fn save_page(&self, page: PageId, path: &str, format: i32) -> bool {
        ChromeEngine.save_page(page, path, format)
    }

    fn quit(&self) {
        openarc_chrome::quit_ladybird();
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn html(page: SchemePage) -> (u16, String) {
        match page {
            SchemePage::Html(status, html) => (status, html),
            SchemePage::Taken => panic!("taken"),
        }
    }

    #[test]
    fn history_has_a_distinct_address_on_traversal() {
        for url in ["openarc://history/", "chrome://history"] {
            assert_eq!(display_url(document_url(url).to_owned()), "openarc://history/");
        }
        for url in ["about:srcdoc", "data:text/html,hello", "https://history/"] {
            assert_eq!(display_url(document_url(url).to_owned()), url);
        }
    }

    #[test]
    fn runs_scripts_once_a_started_load_finishes() {
        let page = PAGE_TAG | 7;
        // A new page reports itself loaded at about:blank before it starts.
        assert!(!note_loading(page, false));
        assert!(!note_loading(page, true));
        assert!(!note_loading(page, true));
        // The finished load, then the state again with the address the page ended at.
        assert!(!note_loading(page, false));
        assert!(note_loading(page, false));
        // Later reports of the loaded page run nothing more.
        assert!(!note_loading(page, false));
        DOCUMENT_SCRIPTS.with(|slot| *slot.borrow_mut() = Some(Box::new(|url: &str| vec![format!("boost({url:?});")])));
        note_address(page, Some("about:blank"));
        assert!(scripts_after_load(page).is_empty());
        note_address(page, Some("https://example.com/"));
        let scripts = scripts_after_load(page);
        assert!(scripts.iter().any(|script| script.contains("registerProtocolHandler")));
        assert_eq!(scripts[0], "(() => {\nboost(\"https://example.com/\");\n})()");
        crate::userscripts::note_private_page(page);
        assert!(scripts_after_load(page).is_empty());
        note_address(page, None);
    }

    #[test]
    fn serves_the_mac_apps_pages() {
        let resources = std::env::temp_dir().join(format!("openarc-ladybird-pages-{}", std::process::id()));
        std::fs::create_dir_all(&resources).unwrap();
        std::fs::write(resources.join("Credits.html"), "<h1>Credits</h1>").unwrap();
        assert_eq!(html(scheme_page("openarc://credits/", &resources)), (200, "<h1>Credits</h1>".to_owned()));
        let (status, easel) = html(scheme_page("openarc://easel/E1", &resources));
        assert_eq!(status, 200);
        assert!(easel.contains("<title>Easel</title>"));
        let (_, extensions) = html(scheme_page("openarc://extensions/", &resources));
        assert!(extensions.contains("Not Available in Ladybird"), "{extensions}");
        let (_, passwords) = html(scheme_page("openarc://password-manager/", &resources));
        assert!(passwords.contains(&password_settings_url()), "{passwords}");
        assert_eq!(html(scheme_page("openarc://nothing/", &resources)).0, 404);
        std::fs::remove_dir_all(&resources).ok();
    }
}
