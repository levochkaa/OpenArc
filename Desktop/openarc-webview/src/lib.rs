//! The system's web view as a page engine of the GPUI shell on Windows and Linux (docs/engine-switching.md): WebView2
//! (Edge's runtime) on Windows, WebKitGTK on Linux. It is the counterpart of the Mac's WebKit engine
//! (`Desktop/openarc-webkit`) and has the same calls, so the shell's `engine/webkit.rs` drives both. Neither web view
//! is linked: WebView2's loader finds the installed runtime, and WebKitGTK is loaded with `dlopen`, so the shell
//! starts without either and [`available`] says whether this one runs. Every function runs on the main thread, the
//! launch engine's UI thread, whose message loop the web view shares.

#![cfg(any(target_os = "windows", target_os = "linux"))]

use std::cell::RefCell;

mod common;
mod downloads;
mod scripts;
#[cfg(any(windows, openarc_webview_gtk, test))]
mod security;

pub use common::{clear_reserved_keys, reserve_key};
pub(crate) use common::{permissions, *};
pub use downloads::set_download_directory_resolver;

/// The second shortcut pass, only for keys the page and input method did not consume.
/// Use a separate flag in the existing map so replacing shortcuts clears both passes.
pub const KEY_UNHANDLED: u32 = 1 << 4;

#[cfg(openarc_webview_gtk)]
mod gtk;
#[cfg(openarc_webview_gtk)]
use gtk as platform;

#[cfg(windows)]
mod recovery;
#[cfg(target_os = "windows")]
mod webview2;
#[cfg(target_os = "windows")]
use webview2 as platform;

#[cfg(all(target_os = "linux", not(openarc_webview_gtk)))]
mod none;
#[cfg(all(target_os = "linux", not(openarc_webview_gtk)))]
use none as platform;

pub type PageId = u64;

#[cfg(target_os = "linux")]
pub use platform::{page_frame, page_input, set_clipboard_sink, set_device_scale};

/// Wayland input forwarded by the shell. Positions and scroll distances are device pixels.
#[cfg(target_os = "linux")]
pub struct PageInput<'a> {
    pub kind: i32,
    pub x: f32,
    pub y: f32,
    pub dx: f32,
    pub dy: f32,
    pub button: i32,
    pub clicks: i32,
    pub modifiers: i32,
    pub key_code: i32,
    pub text: &'a str,
}

/// The shell's permission prompts for the web view's pages carry this bit, so it tells them from other engines'.
pub const PROMPT_TAG: u64 = 1 << 40;
/// The web view's downloads carry this bit, so it tells them from other engines'.
pub const DOWNLOAD_TAG: u32 = 0x4000_0000;

/// A download as the layer reports it; `state` is 0 in progress, 1 complete, 2 cancelled, 3 interrupted.
#[derive(Clone, Debug, PartialEq)]
pub struct Download {
    pub page: PageId,
    /// The regular profile that started this transfer. Private pages never supply a history path.
    pub profile_path: Option<String>,
    pub id: u32,
    pub file_name: String,
    pub url: String,
    pub path: String,
    pub received_bytes: i64,
    pub total_bytes: i64,
    pub bytes_per_second: i64,
    pub state: i32,
}

/// What a page reports.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    Created(PageId),
    /// WebView2 could not start the environment or create this page's controller in the requested profile.
    #[cfg(windows)]
    CreationFailed(PageId),
    /// WebView2 lost its browser process without a pending shell GET it can safely retry.
    #[cfg(windows)]
    BrowserProcessExited(PageId),
    AddressChanged(PageId, String),
    /// The engine's verdict for this exact address, or zero while unconfirmed.
    SecurityChanged {
        page: PageId,
        url: String,
        level: i32,
    },
    TitleChanged(PageId, String),
    FaviconChanged(PageId, String),
    LoadingChanged {
        page: PageId,
        loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    OpenRequested {
        opener: PageId,
        url: String,
        foreground: bool,
    },
    /// The web view made a page for a window the opener asked for; the shell attaches it with [`attach_page`].
    Opened {
        opener: PageId,
        page: PageId,
        url: String,
        foreground: bool,
    },
    Focused(PageId),
    FindResult {
        page: PageId,
        matches: i64,
        active: i64,
    },
    MediaChanged {
        page: PageId,
        audible: bool,
        playing: bool,
        paused: bool,
        video: bool,
        title: String,
    },
    PictureInPictureChanged {
        page: PageId,
        active: bool,
    },
    CaptureChanged {
        page: PageId,
        video: bool,
        audio: bool,
    },
    StatusChanged(PageId, String),
    PermissionRequested {
        page: PageId,
        prompt: u64,
        origin: String,
        kinds: Vec<String>,
    },
    PermissionWithdrawn {
        page: PageId,
        prompt: u64,
    },
    DownloadUpdated(Download),
    /// A JavaScript dialog: `kind` 0 alert, 1 confirm, 2 prompt, 3 before unload; [`answer_dialog`] answers it.
    DialogRequested {
        page: PageId,
        dialog: u64,
        kind: u8,
        message: String,
        default_text: String,
        origin: String,
    },
    /// The web view took the dialog away unanswered (the page navigated or closed).
    DialogClosed {
        page: PageId,
        dialog: u64,
    },
    /// A context menu was asked for: what is under the pointer, as the Chrome engine's table reports it (JSON), for
    /// the shell's own menu; [`context_command`] acts on it.
    ContextMenu(PageId, String),
    /// The page entered or left fullscreen through the Fullscreen API (WebView2; WebKitGTK shows its own).
    FullscreenChanged {
        page: PageId,
        fullscreen: bool,
    },
    /// A key kept with [`reserve_key`] was pressed in this page, which never saw it.
    ReservedKey(PageId, u32),
    Closed(PageId),
}

/// What an internal address (`openarc://`, `chrome://`) shows.
#[derive(Clone, Debug, PartialEq)]
pub enum InternalPage {
    /// The page's status and HTML.
    Html(u16, String),
    /// The shell took the address itself (the passwords page's Open Settings): the page stays where it was.
    Taken,
}

type Sink = Box<dyn Fn(PageEvent)>;
/// What a frame's new document runs as it starts: from the page, its frame's address, the page's address and whether
/// it is the main frame.
type ScriptProvider = Box<dyn Fn(PageId, &str, &str, bool) -> Vec<String>>;
type RequestFilter = Box<dyn Fn(PageId, &str, Option<&str>, &str, i64) -> bool>;
/// The blocker's lists for a page at an address, by the names given to [`set_content_rules`].
type RuleListProvider = Box<dyn Fn(PageId, &str) -> Vec<String>>;
type InternalPageProvider = Box<dyn Fn(&str) -> InternalPage>;

thread_local! {
    static APP_LINK_HANDLER: std::cell::Cell<Option<fn(PageId, &str) -> bool>> = const { std::cell::Cell::new(None) };
}

/// Ask the shell first when a page opens an external scheme. A registered site can take the link.
pub fn set_app_link_handler(handler: fn(PageId, &str) -> bool) {
    APP_LINK_HANDLER.set(Some(handler));
}

#[cfg_attr(all(target_os = "linux", not(openarc_webview_gtk)), allow(dead_code))]
fn take_app_link(page: PageId, url: &str) -> bool {
    APP_LINK_HANDLER.get().is_some_and(|handler| handler(page, url))
}

#[cfg(any(windows, test))]
fn is_share_navigation(url: &str) -> bool {
    const SHARE: &str = "openarc://share/";
    url.get(..SHARE.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(SHARE))
}

/// A user gesture alone does not identify a source frame. It only permits checking the top document.
#[cfg(any(windows, test))]
fn can_check_share_click(user: Option<bool>, redirected: Option<bool>, private: Option<bool>) -> bool {
    user == Some(true) && redirected == Some(false) && private == Some(false)
}

/// One answer from the original document, carrying the actual clicked URL.
#[cfg(any(windows, test))]
type ShareClick = Box<dyn FnOnce(&str)>;

/// Share links are commands, never documents. Cancel even if no proof of a top-level click arrives.
#[cfg(any(windows, test))]
fn cancel_navigation(page: PageId, url: &str, check_click: impl FnOnce(ShareClick)) -> bool {
    if is_share_navigation(url) {
        let requested = url.to_owned();
        check_click(Box::new(move |clicked| {
            if requested == clicked {
                take_app_link(page, clicked);
            }
        }));
        return true;
    }
    if url.split_once(':').is_some_and(|(scheme, _)| scheme.eq_ignore_ascii_case("openarc")) {
        return false;
    }
    take_app_link(page, url)
}

#[test]
fn only_a_regular_user_navigation_can_check_the_share_click() {
    assert!(can_check_share_click(Some(true), Some(false), Some(false)));
    for no in [Some(false), None] {
        assert!(!can_check_share_click(no, Some(false), Some(false)));
    }
    for denied in [Some(true), None] {
        assert!(!can_check_share_click(Some(true), denied, Some(false)));
        assert!(!can_check_share_click(Some(true), Some(false), denied));
    }
}

#[test]
fn webview2_cancels_share_navigations_even_when_the_shell_must_not_import() {
    thread_local! {
        static CALLS: std::cell::Cell<u32> = const { std::cell::Cell::new(0) };
    }
    let saved = APP_LINK_HANDLER.replace(Some(|page, url| {
        if url.starts_with("https://") {
            return false;
        }
        CALLS.set(CALLS.get() + 1);
        page == 42
    }));
    let share = "openarc://share/AbCdEf1234";
    assert!(cancel_navigation(42, share, |_| {}));
    assert!(cancel_navigation(42, share, |accept| accept("")));
    assert!(cancel_navigation(42, share, |accept| accept("openarc://share/OtherId123")));
    assert_eq!(CALLS.get(), 0);
    let mut pending = None;
    assert!(cancel_navigation(42, share, |accept| pending = Some(accept)));
    assert_eq!(CALLS.get(), 0);
    pending.unwrap()(share);
    assert!(cancel_navigation(41, share, |accept| accept(share)));
    assert_eq!(CALLS.get(), 2);
    assert!(!cancel_navigation(42, "openarc://x@share/AbCdEf1234", |_| panic!("not a share")));
    assert!(!cancel_navigation(42, "openarc://settings", |_| panic!("not a share")));
    assert!(!cancel_navigation(42, "https://example.org/", |_| panic!("not a share")));
    assert_eq!(CALLS.get(), 2);
    assert!(cancel_navigation(42, "mailto:a@example.org", |_| panic!("external scheme")));
    assert!(!cancel_navigation(41, "mailto:a@example.org", |_| panic!("external scheme")));
    assert_eq!(CALLS.get(), 4);
    APP_LINK_HANDLER.set(saved);
}

#[test]
fn only_a_link_taken_by_the_shell_skips_the_system_app() {
    let saved = APP_LINK_HANDLER.replace(None);
    assert!(!take_app_link(7, "mailto:a@example.org"));
    set_app_link_handler(|page, url| page == 7 && url.starts_with("mailto:"));
    assert!(take_app_link(7, "mailto:a@example.org"));
    assert!(!take_app_link(8, "mailto:a@example.org"));
    assert!(!take_app_link(7, "webcal:meeting"));
    APP_LINK_HANDLER.set(saved);
}

/// The words of a page's alerts.
#[derive(Clone, Debug)]
#[allow(dead_code)]
pub(crate) struct DialogStrings {
    pub ok: String,
    pub cancel: String,
    pub title: String,
}

thread_local! {
    static SINK: RefCell<Option<Sink>> = const { RefCell::new(None) };
    static DOCUMENT_SCRIPTS: RefCell<Option<ScriptProvider>> = const { RefCell::new(None) };
    static RULE_LISTS: RefCell<Option<RuleListProvider>> = const { RefCell::new(None) };
    static INTERNAL_PAGES: RefCell<Option<InternalPageProvider>> = const { RefCell::new(None) };
    static DIALOG_STRINGS: RefCell<DialogStrings> = RefCell::new(DialogStrings {
        ok: "OK".into(),
        cancel: "Cancel".into(),
        title: "This page says".into(),
    });
    static DATA_DIRECTORY: RefCell<Option<String>> = const { RefCell::new(None) };
    /// The address each new page started loading as it was made, until the shell's first load: the shell loads a
    /// new tab's address again right after making its page, which would start a download twice.
    static FIRST_LOADS: RefCell<std::collections::HashMap<PageId, String>> = RefCell::default();
}

/// Reports `event` to the shell's sink.
pub(crate) fn emit(event: PageEvent) {
    match &event {
        PageEvent::Opened { opener, page, .. } => downloads::inherit(*opener, *page),
        PageEvent::Closed(page) => downloads::forget(*page),
        _ => {}
    }
    if let PageEvent::AddressChanged(page, _) | PageEvent::Closed(page) = &event {
        // After a link or redirect the initial URL may be a real navigation again.
        FIRST_LOADS.with(|loads| loads.borrow_mut().remove(page));
    }
    // The sink only sends on a channel; nothing it does reaches back here.
    SINK.with(|sink| {
        if let Some(sink) = sink.borrow().as_ref() {
            sink(event);
        }
    });
}

/// The scripts a frame's next document runs (a site's Boost, the userscripts).
pub(crate) fn document_scripts(page: PageId, frame_url: &str, document_url: &str, main_frame: bool) -> Vec<String> {
    DOCUMENT_SCRIPTS.with(|slot| {
        slot.borrow().as_ref().map(|provider| provider(page, frame_url, document_url, main_frame)).unwrap_or_default()
    })
}

/// The blocker's lists a page at `url` uses.
#[cfg_attr(windows, allow(dead_code))]
pub(crate) fn content_rule_lists(page: PageId, url: &str) -> Vec<String> {
    RULE_LISTS.with(|slot| slot.borrow().as_ref().map(|provider| provider(page, url)).unwrap_or_default())
}

/// What the internal address `url` shows; `None` without a provider.
pub(crate) fn internal_page(url: &str) -> Option<InternalPage> {
    INTERNAL_PAGES.with(|slot| slot.borrow().as_ref().map(|provider| provider(url)))
}

#[allow(dead_code)]
pub(crate) fn dialog_strings() -> DialogStrings {
    DIALOG_STRINGS.with(|strings| strings.borrow().clone())
}

/// The app's data folder, under which the web view keeps its own ([`set_data_directory`]).
pub(crate) fn data_directory() -> Option<std::path::PathBuf> {
    DATA_DIRECTORY.with(|folder| folder.borrow().clone()).map(std::path::PathBuf::from)
}

/// The system's web view by the name Settings shows: "Edge WebView2" on Windows, "WebKitGTK" on Linux.
pub fn display_name() -> &'static str {
    if cfg!(windows) { "Edge WebView2" } else { "WebKitGTK" }
}

/// Whether the system's web view is installed, without loading it: WebView2's runtime, or WebKitGTK 4.1's library.
pub fn installed() -> bool {
    platform::installed()
}

/// Whether the system's web view runs here: WebView2's runtime is installed, or WebKitGTK 4.1 loads and has a
/// display. Cheap after the first call.
pub fn available() -> bool {
    platform::available()
}

/// The app's data folder (`OPENARC_DATA_DIR` or the platform's): the web view keeps its profiles in a folder of its
/// own there, apart from Chromium's.
pub fn set_data_directory(path: &str) {
    DATA_DIRECTORY.with(|folder| *folder.borrow_mut() = Some(path.to_owned()));
}

/// Sets what the web view's pages show at internal addresses (`openarc://`, `chrome://`).
pub fn set_internal_pages(provider: impl Fn(&str) -> InternalPage + 'static) {
    INTERNAL_PAGES.with(|slot| *slot.borrow_mut() = Some(Box::new(provider)));
}

/// `sink` receives every page's events for the rest of the process.
pub fn set_events(sink: impl Fn(PageEvent) + 'static) {
    SINK.with(|slot| *slot.borrow_mut() = Some(Box::new(sink)));
}

/// The words of a page's alerts: the accept and dismiss buttons, and the title of one from a page without a host.
pub fn set_dialog_strings(ok: &str, cancel: &str, title: &str) {
    DIALOG_STRINGS.with(|strings| {
        *strings.borrow_mut() = DialogStrings { ok: ok.to_owned(), cancel: cancel.to_owned(), title: title.to_owned() }
    });
}

/// Sets what every frame's new document runs as it starts, in the page's own world (a site's Boost, the
/// userscripts): asked on the main thread as a page navigates, with the page, the frame's address, the page's
/// address and whether it is the main frame.
pub fn set_document_scripts(provider: impl Fn(PageId, &str, &str, bool) -> Vec<String> + 'static) {
    DOCUMENT_SCRIPTS.with(|slot| *slot.borrow_mut() = Some(Box::new(provider)));
}

/// Sets which of the blocker's lists ([`set_content_rules`]) a page uses at an address, asked as its main frame
/// navigates.
pub fn set_content_rule_lists(provider: impl Fn(PageId, &str) -> Vec<String> + 'static) {
    RULE_LISTS.with(|slot| *slot.borrow_mut() = Some(Box::new(provider)));
}

/// Clear the named regular profile's cookies, website storage and caches.
pub fn clear_site_data(profile_key: &str, done: impl FnOnce(bool) + 'static) {
    if profile_key.is_empty() || profile_key.contains('\0') {
        done(false);
        return;
    }
    platform::clear_site_data(profile_key, Box::new(done));
}

#[test]
fn clearing_never_falls_back_to_a_default_or_truncated_profile() {
    for invalid in ["", "Profile 1\0other"] {
        let result = std::rc::Rc::new(std::cell::Cell::new(None));
        let observed = result.clone();
        clear_site_data(invalid, move |ok| observed.set(Some(ok)));
        assert_eq!(result.get(), Some(false));
    }
}

/// Adds Chromium's cookies (`cookies_json`: DevTools' `Network.Cookie`s) to the store of the profile kept at
/// `profile_key` (`None`: the window's own), or to private pages' store, keeping the ones it has; `done` runs once
/// they are in.
pub fn add_cookies(profile_key: Option<&str>, ephemeral: bool, cookies_json: &str, done: impl FnOnce() + 'static) {
    platform::add_cookies(profile_key, ephemeral, cookies_json, Box::new(done));
}

/// Runs `work` on the main thread's next turn, from any thread.
pub fn run_on_main(work: impl FnOnce() + Send + 'static) {
    platform::run_on_main(Box::new(work));
}

/// The blocker's list `name`: on Linux WebKit's content rules, the compiled list WebKitGTK's store keeps as
/// `identifier`, or `json` compiled under that identifier (`None` only looks it up); WebView2 has no content rules
/// and filters requests with the shell's blocker itself ([`set_request_filter`]).
pub fn set_content_rules(name: &str, identifier: &str, json: Option<&str>) {
    platform::set_content_rules(name, identifier, json);
}

/// Whether the store holds the compiled list `identifier`; `done` gets the answer on the main thread.
pub fn has_content_rules(identifier: &str, done: impl FnOnce(bool) + 'static) {
    platform::has_content_rules(identifier, Box::new(done));
}

/// Whether the web view compiles WebKit's content rules ([`set_content_rules`]); WebView2 filters requests instead.
pub fn uses_content_rules() -> bool {
    cfg!(target_os = "linux")
}

/// What decides whether a request is blocked, given its URL, the source frame's origin if known, the page URL and type
/// (numbered as CEF's `cef_resource_type_t`), for web views that filter requests themselves (WebView2).
pub fn set_request_filter(filter: impl Fn(PageId, &str, Option<&str>, &str, i64) -> bool + 'static) {
    platform::set_request_filter(Box::new(filter));
}

/// The extensions the profile kept at `profile_key` runs in its pages (the core's `webkit_pages::page_extensions` as
/// JSON): WebView2 adds Chromium's extensions to its profile; WebKitGTK runs none.
pub fn set_extensions(profile_key: &str, json: &str) {
    #[cfg(windows)]
    webview2::set_extensions(profile_key, json);
    #[cfg(not(windows))]
    let _ = (profile_key, json);
}

pub fn remove_extension_data(_profile_key: &str, _id: &str) {}

/// Whether the folder holds an extension the web view can run: neither runs WebExtensions the shell installs.
pub fn check_extension(_directory: &str, done: impl FnOnce(Option<String>) + 'static) {
    done(Some(format!("{} pages run no extensions", display_name())));
}

/// Linux: the descriptor that turns readable when WebKitGTK's GLib main context has work, which the launch engine's
/// loop watches; [`pump`] then runs it. `None` on Windows, where WebView2 shares the thread's message loop.
pub fn loop_descriptor() -> Option<i32> {
    #[cfg(openarc_webview_gtk)]
    return gtk::loop_descriptor();
    #[cfg(not(openarc_webview_gtk))]
    None
}

/// Runs the web view's pending work on the main thread: GLib's main context on Linux.
pub fn pump() {
    #[cfg(openarc_webview_gtk)]
    gtk::pump();
}

/// A page filling `parent` (an HWND on Windows, an XID on X11 or null on Wayland), loading `url`, with
/// the website data of the profile kept at `profile_key`, or the window's own for `None`; [`PageEvent::Created`]
/// follows.
///
/// # Safety
///
/// `parent` is a live page holder of this process, or null on Wayland for an offscreen page.
pub unsafe fn create_page(
    parent: *mut std::ffi::c_void,
    url: &str,
    hidden: bool,
    profile_key: Option<&str>,
) -> Option<PageId> {
    // SAFETY: the caller vouches for `parent`.
    let page = unsafe { platform::create_page(parent, url, hidden, profile_key, false) }?;
    downloads::register(page, profile_key, false);
    FIRST_LOADS.with(|loads| loads.borrow_mut().insert(page, url.to_owned()));
    Some(page)
}

/// A page that keeps no website data, for a private window.
///
/// # Safety
///
/// As for [`create_page`].
pub unsafe fn create_ephemeral_page(
    parent: *mut std::ffi::c_void,
    url: &str,
    hidden: bool,
    extensions_key: Option<&str>,
) -> Option<PageId> {
    // SAFETY: the caller vouches for `parent`. Private pages keep no data; WebView2 makes them in the InPrivate side
    // of the profile whose extensions they run.
    let page = unsafe { platform::create_page(parent, url, hidden, extensions_key, true) }?;
    downloads::register(page, extensions_key, true);
    FIRST_LOADS.with(|loads| loads.borrow_mut().insert(page, url.to_owned()));
    Some(page)
}

/// Puts a page the web view opened itself ([`PageEvent::Opened`]) into `parent`.
///
/// # Safety
///
/// As for [`create_page`].
pub unsafe fn attach_page(page: PageId, parent: *mut std::ffi::c_void) -> bool {
    // SAFETY: the caller vouches for `parent`.
    unsafe { platform::attach_page(page, parent) }
}

pub fn load(page: PageId, url: &str) {
    if FIRST_LOADS.with(|loads| loads.borrow_mut().remove(&page)).is_some_and(|first| first == url) {
        return;
    }
    platform::load(page, url);
}

/// 0 back, 1 forward, 2 reload, 3 stop, 4 reload past the cache.
pub fn command(page: PageId, command: i32) {
    platform::command(page, command);
}

pub fn set_hidden(page: PageId, hidden: bool) {
    platform::set_hidden(page, hidden);
}

pub fn set_focus(page: PageId, focus: bool) {
    platform::set_focus(page, focus);
}

/// Places the page in its holder, in device pixels.
pub fn set_bounds(page: PageId, bounds: (i32, i32, i32, i32)) {
    platform::set_bounds(page, bounds);
}

pub fn close(page: PageId) {
    FIRST_LOADS.with(|loads| loads.borrow_mut().remove(&page));
    platform::close(page);
}

pub fn find(page: PageId, text: &str, forward: bool) {
    platform::find(page, text, forward);
}

pub fn stop_finding(page: PageId) {
    platform::stop_finding(page);
}

/// The page's zoom factor (1 is 100 %).
pub fn zoom(page: PageId) -> f64 {
    platform::zoom(page)
}

pub fn set_zoom(page: PageId, zoom: f64) {
    platform::set_zoom(page, zoom);
}

/// Runs `script` in the page's main frame; `done` gets its value as JSON text, `None` on failure.
pub fn evaluate(page: PageId, script: &str, done: impl FnOnce(Option<String>) + 'static) {
    platform::evaluate(page, script, Box::new(done));
}

/// The whole visible page at most `pixel_width` pixels wide, as PNG.
pub fn capture_preview(page: PageId, pixel_width: f64, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    platform::capture_preview(page, pixel_width, Box::new(done));
}

/// A part of the page as shown, as PNG: `fraction` is x, y, width and height as fractions of the page's view.
pub fn capture_region(page: PageId, fraction: [f64; 4], done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    platform::capture_region(page, fraction, Box::new(done));
}

pub fn set_muted(page: PageId, muted: bool) {
    platform::set_muted(page, muted);
}

pub fn set_media_volume(page: PageId, volume: f64) {
    evaluate(page, &scripts::media_control("volume", Some(volume.clamp(0., 1.))), |_| {});
}

pub fn control_media(page: PageId, action: &str) {
    evaluate(page, &scripts::media_control(action, None), |_| {});
}

/// Answers a [`PageEvent::DialogRequested`]: OK (`accepted`) or Cancel, with a prompt's text.
pub fn answer_dialog(dialog: u64, accepted: bool, text: Option<&str>) {
    platform::answer_dialog(dialog, accepted, text);
}

/// Acts on the page's last [`PageEvent::ContextMenu`]: `command` is the shell's (copy, paste, copy_image,
/// save_image, save_link, inspect, …), `argument` its address where it has one.
pub fn context_command(page: PageId, command: &str, argument: &str) {
    platform::context_command(page, command, argument);
}

/// Takes the page out of the Fullscreen API's fullscreen.
pub fn exit_fullscreen(page: PageId) {
    evaluate(page, "document.fullscreenElement && document.exitFullscreen().catch(() => {})", |_| {});
}

/// Puts the page's playing video into Picture in Picture or takes it out.
pub fn set_picture_in_picture(page: PageId, active: bool) {
    #[cfg(openarc_webview_gtk)]
    gtk::set_picture_in_picture(page, active);
    #[cfg(windows)]
    webview2::set_picture_in_picture(page, active);
    #[cfg(all(not(windows), not(openarc_webview_gtk)))]
    evaluate(page, scripts::picture_in_picture(active), |_| {});
}

pub fn print(page: PageId) {
    platform::print(page);
}

/// Whether the page actually uses the regular profile supplied by the shell.
pub fn permission_matches(page: PageId, prompt: u64, profile: &str) -> bool {
    permissions::pending_media(page, prompt) && downloads::regular_store_matches(page, profile)
}

/// Answers a permission prompt: allow, block, or `None` for one closed unanswered.
pub fn answer_permission(prompt: u64, allowed: Option<bool>) {
    permissions::answered(prompt, allowed);
    platform::answer_permission(prompt, allowed);
}

pub fn cancel_download(id: u32) {
    platform::cancel_download(id);
}

/// The process that renders the page.
pub fn process_id(page: PageId) -> Option<u32> {
    platform::process_id(page)
}

/// The page's certificate chain, leaf first, as DER.
pub fn certificate_chain(page: PageId) -> Vec<Vec<u8>> {
    platform::certificate_chain(page)
}

/// Shows the web view's own developer tools (WebView2's DevTools, WebKit's Web Inspector).
pub fn show_devtools(page: PageId, panel: Option<&str>) {
    platform::show_devtools(page, panel);
}

/// A text action AppKit's menus send (`copy:`, `paste:`, `selectAll:`, `undo:`, …), run as the web view's own
/// editing command; whether it took it.
pub fn send_action(page: PageId, selector: &str) -> bool {
    platform::send_action(page, selector)
}

/// Saves the page to `path`: 0 complete, 1 a single file, 2 its HTML only.
pub fn save_page(page: PageId, path: &str, format: i32) -> bool {
    platform::save_page(page, path, format)
}

/// The DevTools protocol methods the shell and the agent CLI need, answered as Chromium answers them; `None` for
/// others.
pub fn devtools(page: PageId, method: &str, params: &str, done: impl FnOnce(Option<String>) + 'static) {
    platform::devtools(page, method, params, Box::new(done));
}

#[test]
fn an_address_change_expires_the_duplicate_initial_load() {
    FIRST_LOADS.with(|loads| loads.borrow_mut().insert(17, "https://a.example/".into()));
    emit(PageEvent::AddressChanged(17, "https://b.example/".into()));
    FIRST_LOADS.with(|loads| assert!(!loads.borrow().contains_key(&17)));
}
