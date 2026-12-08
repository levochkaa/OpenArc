//! Windows and Linux: Chrome owns the process. Started with `--openarc-shell=<this library>`, OpenArc's layer in
//! Chrome loads the shell once the browser has started and hands it the page table of
//! `Chromium/engine/openarc/openarc_embed.h`, mirrored here. Every function runs on Chrome's UI thread.

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    sync::OnceLock,
};

use crate::{Download, DownloadState, PageEvent, PageId};

/// `OA_CHROME_EMBED_VERSION` this side speaks.
pub const VERSION: u32 = 6;

pub mod key_modifiers {
    pub const SHIFT: u32 = 1 << 0;
    pub const CONTROL: u32 = 1 << 1;
    pub const ALT: u32 = 1 << 2;
    pub const COMMAND: u32 = 1 << 3;
}

#[repr(C)]
struct Events {
    context: *mut c_void,
    page_created: extern "C" fn(*mut c_void, PageId),
    address_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    title_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    favicon_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    loading_changed: extern "C" fn(*mut c_void, PageId, bool, bool, bool),
    open_requested: extern "C" fn(*mut c_void, PageId, *const c_char, bool),
    page_focused: extern "C" fn(*mut c_void, PageId),
    page_closed: extern "C" fn(*mut c_void, PageId),
    all_pages_closed: extern "C" fn(*mut c_void),
    reserved_key: extern "C" fn(*mut c_void, PageId, u32),
    page_opened: extern "C" fn(*mut c_void, PageId, PageId, *const c_char, bool),
    find_result: extern "C" fn(*mut c_void, PageId, i64, i64, bool),
    audible_changed: extern "C" fn(*mut c_void, PageId, bool),
    permission_requested: extern "C" fn(*mut c_void, PageId, u64, *const c_char, *const c_char),
    permission_withdrawn: extern "C" fn(*mut c_void, PageId, u64),
    password_submitted: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char, *const c_char),
    password_form_found: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char),
    download_updated: DownloadUpdated,
}

type DownloadUpdated =
    extern "C" fn(*mut c_void, PageId, u32, *const c_char, *const c_char, *const c_char, i64, i64, i64, c_int);

/// The engine's table (`oa_chrome_api`).
#[repr(C)]
pub struct Api {
    version: u32,
    set_events: extern "C" fn(*const Events),
    reserve_key: extern "C" fn(c_int, u32, u32),
    page_create: extern "C" fn(u64, c_int, c_int, *const c_char, bool) -> PageId,
    page_load: extern "C" fn(PageId, *const c_char),
    page_command: extern "C" fn(PageId, c_int),
    page_set_hidden: extern "C" fn(PageId, bool),
    page_set_focus: extern "C" fn(PageId, bool),
    page_set_bounds: extern "C" fn(PageId, c_int, c_int, c_int, c_int),
    page_close: extern "C" fn(PageId),
    quit: extern "C" fn(),
    watch_fd: extern "C" fn(c_int, u32, extern "C" fn(*mut c_void), *mut c_void),
    page_attach: extern "C" fn(PageId, u64, c_int, c_int, bool) -> bool,
    page_find: extern "C" fn(PageId, *const c_char, bool, bool),
    page_stop_finding: extern "C" fn(PageId),
    page_set_muted: extern "C" fn(PageId, bool),
    permission_answer: extern "C" fn(u64, c_int),
    page_fill_password: extern "C" fn(PageId, *const c_char, *const c_char, *const c_char, *const c_char),
    download_cancel: extern "C" fn(u32),
    set_download_directory: extern "C" fn(*const c_char),
    extensions_installed: extern "C" fn(*const c_char) -> *mut c_char,
    extension_run_action: extern "C" fn(*const c_char, *const c_char) -> *mut c_char,
    extension_remove: extern "C" fn(*const c_char, *const c_char) -> bool,
    free_string: extern "C" fn(*mut c_char),
}

// SAFETY: the engine's table is immutable and lives for the process; it is only called on the UI thread.
unsafe impl Sync for Api {}

static API: OnceLock<&'static Api> = OnceLock::new();

fn api() -> &'static Api {
    API.get().expect("the Chrome engine's table is installed when the shell attaches")
}

/// Keeps the engine's table for the rest of the process. False for a table of another version.
///
/// # Safety
///
/// `api` is the table the engine passed to the shell's attach entry, which lives for the process.
pub unsafe fn install(api: *const Api) -> bool {
    // SAFETY: the caller passes the engine's live table.
    let Some(api) = (unsafe { api.as_ref() }) else {
        return false;
    };
    api.version == VERSION && API.set(api).is_ok()
}

/// Whether the shell runs in Chrome's process (it attached with the engine's table).
pub fn attached() -> bool {
    API.get().is_some()
}

type Sink = Box<dyn Fn(PageEvent)>;

fn sink(context: *mut c_void) -> &'static Sink {
    // SAFETY: the context is the leaked sink set in `set_events`.
    unsafe { &*(context as *const Sink) }
}

fn text(value: *const c_char) -> String {
    if value.is_null() {
        return String::new();
    }
    // SAFETY: the engine passes NUL-terminated UTF-8 that lives for the call.
    unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned()
}

extern "C" fn page_created(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Created(page));
}
extern "C" fn address_changed(context: *mut c_void, page: PageId, url: *const c_char) {
    sink(context)(PageEvent::AddressChanged(page, text(url)));
}
extern "C" fn title_changed(context: *mut c_void, page: PageId, title: *const c_char) {
    sink(context)(PageEvent::TitleChanged(page, text(title)));
}
extern "C" fn favicon_changed(context: *mut c_void, page: PageId, url: *const c_char) {
    sink(context)(PageEvent::FaviconChanged(page, text(url)));
}
extern "C" fn loading_changed(
    context: *mut c_void,
    page: PageId,
    loading: bool,
    can_go_back: bool,
    can_go_forward: bool,
) {
    sink(context)(PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward });
}
extern "C" fn open_requested(context: *mut c_void, opener: PageId, url: *const c_char, foreground: bool) {
    sink(context)(PageEvent::OpenRequested { opener, url: text(url), foreground });
}
extern "C" fn page_focused(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Focused(page));
}
extern "C" fn page_closed(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Closed(page));
}
extern "C" fn all_pages_closed(context: *mut c_void) {
    sink(context)(PageEvent::AllClosed);
}
extern "C" fn reserved_key(context: *mut c_void, page: PageId, id: u32) {
    sink(context)(PageEvent::ReservedKey(page, id));
}

extern "C" fn page_opened(context: *mut c_void, opener: PageId, page: PageId, url: *const c_char, foreground: bool) {
    sink(context)(PageEvent::Opened { opener, page, url: text(url), foreground });
}
extern "C" fn find_result(context: *mut c_void, page: PageId, matches: i64, active: i64, final_update: bool) {
    sink(context)(PageEvent::FindResult { page, matches, active, final_update });
}
extern "C" fn audible_changed(context: *mut c_void, page: PageId, audible: bool) {
    sink(context)(PageEvent::AudibleChanged { page, audible });
}
extern "C" fn permission_requested(
    context: *mut c_void,
    page: PageId,
    prompt: u64,
    origin: *const c_char,
    kinds: *const c_char,
) {
    let kinds = text(kinds).split(',').filter(|kind| !kind.is_empty()).map(str::to_owned).collect();
    sink(context)(PageEvent::PermissionRequested { page, prompt, origin: text(origin), kinds });
}
extern "C" fn permission_withdrawn(context: *mut c_void, page: PageId, prompt: u64) {
    sink(context)(PageEvent::PermissionWithdrawn { page, prompt });
}
extern "C" fn password_submitted(
    context: *mut c_void,
    page: PageId,
    url: *const c_char,
    username: *const c_char,
    password: *const c_char,
) {
    sink(context)(PageEvent::PasswordSubmitted {
        page,
        url: text(url),
        username: text(username),
        password: text(password),
    });
}
extern "C" fn password_form_found(context: *mut c_void, page: PageId, frame: *const c_char, url: *const c_char) {
    sink(context)(PageEvent::PasswordFormFound { page, frame: text(frame), url: text(url) });
}
#[allow(clippy::too_many_arguments)]
extern "C" fn download_updated(
    context: *mut c_void,
    page: PageId,
    id: u32,
    file_name: *const c_char,
    url: *const c_char,
    path: *const c_char,
    received_bytes: i64,
    total_bytes: i64,
    bytes_per_second: i64,
    state: c_int,
) {
    sink(context)(PageEvent::DownloadUpdated(Download {
        page,
        id,
        file_name: text(file_name),
        url: text(url),
        path: text(path),
        received_bytes,
        total_bytes,
        bytes_per_second,
        state: DownloadState::from_raw(state),
    }));
}

/// `sink` receives every page's events for the rest of the process.
pub fn set_events(sink: impl Fn(PageEvent) + 'static) {
    let sink: Box<Sink> = Box::new(Box::new(sink));
    let events = Events {
        context: Box::into_raw(sink) as *mut c_void,
        page_created,
        address_changed,
        title_changed,
        favicon_changed,
        loading_changed,
        open_requested,
        page_focused,
        page_closed,
        all_pages_closed,
        reserved_key,
        page_opened,
        find_result,
        audible_changed,
        permission_requested,
        permission_withdrawn,
        password_submitted,
        password_form_found,
        download_updated,
    };
    // The engine copies the table; the sink stays leaked for the process.
    (api().set_events)(&events);
}

/// Keeps a key from every page: `windows_key_code` with exactly `modifiers` ([`key_modifiers`]) reports
/// [`PageEvent::ReservedKey`] with `id` instead.
pub fn reserve_key(windows_key_code: i32, modifiers: u32, id: u32) {
    (api().reserve_key)(windows_key_code, modifiers, id);
}

/// A page filling `parent` (an X11 window id, or an HWND), loading `url`; [`PageEvent::Created`] follows.
pub fn create_page(parent: u64, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
    let url = CString::new(url).unwrap_or_default();
    let page = (api().page_create)(parent, size.0, size.1, url.as_ptr(), hidden);
    (page != 0).then_some(page)
}

pub fn load(page: PageId, url: &str) {
    let url = CString::new(url).unwrap_or_default();
    (api().page_load)(page, url.as_ptr());
}

/// 0 back, 1 forward, 2 reload, 3 stop.
pub fn command(page: PageId, command: i32) {
    (api().page_command)(page, command);
}

pub fn set_hidden(page: PageId, hidden: bool) {
    (api().page_set_hidden)(page, hidden);
}

pub fn set_focus(page: PageId, focus: bool) {
    (api().page_set_focus)(page, focus);
}

/// Places the page's window inside its parent, in device pixels.
pub fn set_bounds(page: PageId, bounds: (i32, i32, i32, i32)) {
    (api().page_set_bounds)(page, bounds.0, bounds.1, bounds.2, bounds.3);
}

pub fn close(page: PageId) {
    (api().page_close)(page);
}

/// Places a page [`PageEvent::Opened`] reported in `parent`, as [`create_page`] does. False for an unknown page.
pub fn attach_page(page: PageId, parent: u64, size: (i32, i32), hidden: bool) -> bool {
    (api().page_attach)(page, parent, size.0, size.1, hidden)
}

/// Finds `text` forward or back; `find_next` moves on from the current match of the same text.
pub fn find(page: PageId, text: &str, forward: bool, find_next: bool) {
    let text = CString::new(text).unwrap_or_default();
    (api().page_find)(page, text.as_ptr(), forward, find_next);
}

pub fn stop_finding(page: PageId) {
    (api().page_stop_finding)(page);
}

pub fn set_muted(page: PageId, muted: bool) {
    (api().page_set_muted)(page, muted);
}

/// Answers [`PageEvent::PermissionRequested`]: allow, block, or `None` to close the prompt unanswered.
pub fn answer_permission(prompt: u64, allowed: Option<bool>) {
    (api().permission_answer)(prompt, allowed.map_or(-1, c_int::from));
}

/// Cancels a download [`PageEvent::DownloadUpdated`] reported.
pub fn cancel_download(id: u32) {
    (api().download_cancel)(id);
}

/// A string the engine allocated, freed with its own call.
fn take_string(value: *mut c_char) -> Option<String> {
    if value.is_null() {
        return None;
    }
    // SAFETY: a NUL-terminated string the engine made, live until free_string.
    let text = unsafe { std::ffi::CStr::from_ptr(value) }.to_string_lossy().into_owned();
    (api().free_string)(value);
    Some(text)
}

/// The profile's extensions as JSON, as the Mac engine's `OpenArcCopyInstalledExtensionsJSON` gives them.
pub fn installed_extensions(profile_path: &str) -> Option<String> {
    let profile = CString::new(profile_path).unwrap_or_default();
    take_string((api().extensions_installed)(profile.as_ptr()))
}

/// Runs an extension's toolbar action on the page in use: what it did, as JSON.
pub fn run_extension_action(profile_path: &str, extension_id: &str) -> Option<String> {
    let [profile, id] = [profile_path, extension_id].map(|value| CString::new(value).unwrap_or_default());
    take_string((api().extension_run_action)(profile.as_ptr(), id.as_ptr()))
}

/// Remove from OpenArc: whether the extension went.
pub fn remove_extension(profile_path: &str, extension_id: &str) -> bool {
    let [profile, id] = [profile_path, extension_id].map(|value| CString::new(value).unwrap_or_default());
    (api().extension_remove)(profile.as_ptr(), id.as_ptr())
}

/// Downloads and Save Page go to this folder in every profile.
pub fn set_download_directory(path: &str) {
    let path = CString::new(path).unwrap_or_default();
    (api().set_download_directory)(path.as_ptr());
}

/// Fills a saved sign-in into the frame [`PageEvent::PasswordFormFound`] named, only while its address still starts
/// with `url_prefix`.
pub fn fill_password(page: PageId, frame: &str, url_prefix: &str, username: &str, password: &str) {
    let [frame, url_prefix, username, password] =
        [frame, url_prefix, username, password].map(|value| CString::new(value).unwrap_or_default());
    (api().page_fill_password)(page, frame.as_ptr(), url_prefix.as_ptr(), username.as_ptr(), password.as_ptr());
}

/// Closes every page ([`PageEvent::AllClosed`] follows) and ends the process.
pub fn quit() {
    (api().quit)();
    // The shell runs in Chrome's process, whose command line has Chrome's switches.
    crate::devtools::release_client(std::env::args().collect());
}

/// Linux: calls `ready` on the UI thread whenever `fd` can be read, and at least every `interval_ms`, for the rest
/// of the process.
pub fn watch_fd(fd: i32, interval_ms: u32, ready: impl FnMut() + 'static) {
    extern "C" fn trampoline(context: *mut c_void) {
        // SAFETY: the box below lives for the rest of the process; the engine calls back on the UI thread.
        let ready = unsafe { &mut *(context as *mut Box<dyn FnMut()>) };
        ready();
    }
    let ready: Box<Box<dyn FnMut()>> = Box::new(Box::new(ready));
    (api().watch_fd)(fd, interval_ms, trampoline, Box::into_raw(ready) as *mut c_void);
}
