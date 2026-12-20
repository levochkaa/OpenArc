//! WebKit pages for the GPUI shell on macOS (docs/gpui-shell.md): a WKWebView in each page's container, set up as the
//! Mac app's `BrowserWebKitPage` sets up its own. No engine loop to attach to: GPUI runs its own, and WebKit's web
//! content runs in its own processes. Every function runs on the main thread.

#![cfg(target_os = "macos")]

use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_int, c_void},
};

pub type PageId = u64;

/// The shell's permission prompts for WebKit's pages carry this bit, so it tells them from other engines'.
pub const PROMPT_TAG: u64 = 1 << 40;
/// WebKit's downloads carry this bit, so it tells them from other engines'.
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
    SecurityChanged {
        page: PageId,
        url: String,
        level: i32,
    },
    AddressChanged(PageId, String),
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
    /// WebKit made a page for a window the opener asked for; the shell attaches it with [`attach_page`].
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
    Closed(PageId),
}

type Sink = Box<dyn Fn(PageEvent)>;
type AddText = extern "C" fn(*mut c_void, *const c_char);
type DownloadUpdated = extern "C" fn(
    *mut c_void,
    PageId,
    u32,
    *const c_char,
    *const c_char,
    *const c_char,
    i64,
    i64,
    i64,
    c_int,
    *const c_char,
);

#[repr(C)]
struct Callbacks {
    context: *mut c_void,
    page_created: extern "C" fn(*mut c_void, PageId),
    address_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    title_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    loading_changed: extern "C" fn(*mut c_void, PageId, bool, bool, bool),
    open_requested: extern "C" fn(*mut c_void, PageId, *const c_char, bool),
    page_closed: extern "C" fn(*mut c_void, PageId),
    favicon_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    page_focused: extern "C" fn(*mut c_void, PageId),
    page_opened: extern "C" fn(*mut c_void, PageId, PageId, *const c_char, bool),
    find_result: extern "C" fn(*mut c_void, PageId, i64, i64),
    media_changed: extern "C" fn(*mut c_void, PageId, bool, bool, bool, bool, *const c_char),
    picture_in_picture_changed: extern "C" fn(*mut c_void, PageId, bool),
    capture_changed: extern "C" fn(*mut c_void, PageId, bool, bool),
    status_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    permission_requested: extern "C" fn(*mut c_void, PageId, u64, *const c_char, *const c_char),
    permission_withdrawn: extern "C" fn(*mut c_void, PageId, u64),
    download_updated: DownloadUpdated,
    document_scripts: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char, bool, AddText, *mut c_void),
    content_rule_lists: extern "C" fn(*mut c_void, PageId, *const c_char, AddText, *mut c_void),
    internal_page: extern "C" fn(*mut c_void, *const c_char, AddText, *mut c_void) -> c_int,
    security_changed: extern "C" fn(*mut c_void, PageId, *const c_char, c_int),
    app_link: extern "C" fn(PageId, *const c_char) -> bool,
}

type Done = extern "C" fn(*mut c_void, *const c_char);
type DoneBytes = extern "C" fn(*mut c_void, *const u8, usize);

unsafe extern "C" {
    fn oa_webkit_set_peeks_link(
        decide: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char) -> bool,
        context: *mut c_void,
    );
    fn oa_webkit_set_callbacks(callbacks: *const Callbacks);
    fn oa_webkit_set_dialog_strings(ok: *const c_char, cancel: *const c_char, title: *const c_char);
    fn oa_webkit_page_create(
        parent: *mut c_void,
        url: *const c_char,
        hidden: bool,
        profile_key: *const c_char,
    ) -> PageId;
    fn oa_webkit_page_create_ephemeral(
        parent: *mut c_void,
        url: *const c_char,
        hidden: bool,
        extensions_key: *const c_char,
    ) -> PageId;
    fn oa_webkit_set_extensions(profile_key: *const c_char, json: *const c_char);
    fn oa_webkit_remove_extension_data(profile_key: *const c_char, identifier: *const c_char);
    fn oa_webkit_check_extension(directory: *const c_char, done: Done, context: *mut c_void);
    fn oa_webkit_page_attach(page: PageId, parent: *mut c_void) -> bool;
    fn oa_webkit_page_load(page: PageId, url: *const c_char);
    fn oa_webkit_page_command(page: PageId, command: c_int);
    fn oa_webkit_page_set_hidden(page: PageId, hidden: bool);
    fn oa_webkit_page_set_focus(page: PageId, focus: bool);
    fn oa_webkit_page_close(page: PageId);
    fn oa_webkit_page_find(page: PageId, text: *const c_char, forward: bool);
    fn oa_webkit_page_stop_finding(page: PageId);
    fn oa_webkit_page_zoom(page: PageId) -> f64;
    fn oa_webkit_page_set_zoom(page: PageId, zoom: f64);
    fn oa_webkit_page_dark_mode(page: PageId, on: bool) -> bool;
    fn oa_webkit_page_evaluate(page: PageId, script: *const c_char, done: Done, context: *mut c_void);
    fn oa_webkit_page_capture_preview(page: PageId, pixel_width: f64, done: DoneBytes, context: *mut c_void);
    fn oa_webkit_page_capture_region(
        page: PageId,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        done: DoneBytes,
        context: *mut c_void,
    );
    fn oa_webkit_page_set_muted(page: PageId, muted: bool);
    fn oa_webkit_page_set_media_volume(page: PageId, volume: f64);
    fn oa_webkit_page_control_media(page: PageId, action: *const c_char);
    fn oa_webkit_page_set_picture_in_picture(page: PageId, active: bool);
    fn oa_webkit_page_print(page: PageId);
    fn oa_webkit_permission_matches(page: PageId, prompt: u64, profile: *const c_char) -> bool;
    fn oa_webkit_permission_answer(prompt: u64, answer: c_int);
    fn oa_webkit_download_cancel(download: u32);
    fn oa_webkit_page_process_id(page: PageId) -> i32;
    fn oa_webkit_page_certificate_chain(page: PageId, add: DoneBytes, list: *mut c_void);
    fn oa_webkit_page_show_devtools(page: PageId, panel: *const c_char);
    fn oa_webkit_page_send_action(page: PageId, selector: *const c_char) -> bool;
    fn oa_webkit_page_save(page: PageId, path: *const c_char, format: c_int) -> bool;
    fn oa_webkit_page_devtools(
        page: PageId,
        method: *const c_char,
        params: *const c_char,
        done: Done,
        context: *mut c_void,
    );
    fn oa_webkit_set_content_rules(name: *const c_char, identifier: *const c_char, json: *const c_char);
    fn oa_webkit_clear_site_data(
        profile_key: *const c_char,
        done: extern "C" fn(*mut c_void, bool),
        context: *mut c_void,
    );
    fn oa_webkit_store_add_cookies(
        profile_key: *const c_char,
        ephemeral: bool,
        cookies_json: *const c_char,
        done: extern "C" fn(*mut c_void),
        context: *mut c_void,
    );
    fn oa_webkit_run_on_main(function: extern "C" fn(*mut c_void), context: *mut c_void);
    fn oa_webkit_has_content_rules(
        identifier: *const c_char,
        done: extern "C" fn(*mut c_void, bool),
        context: *mut c_void,
    );
}

/// What a frame's new document runs as it starts: from the page, its frame's address, the page's address and whether
/// it is the main frame.
type ScriptProvider = Box<dyn Fn(PageId, &str, &str, bool) -> Vec<String>>;
/// The blocker's lists for a page at an address, by the names given to [`set_content_rules`].
type RuleListProvider = Box<dyn Fn(PageId, &str) -> Vec<String>>;

/// What an internal address (`openarc://`, `chrome://`) shows.
#[derive(Clone, Debug, PartialEq)]
pub enum InternalPage {
    /// The page's status and HTML.
    Html(u16, String),
    /// The shell took the address itself (the passwords page's Open Settings): the page stays where it was.
    Taken,
}

type InternalPageProvider = Box<dyn Fn(&str) -> InternalPage>;

thread_local! {
    static APP_LINK_HANDLER: std::cell::Cell<Option<fn(PageId, &str) -> bool>> = const { std::cell::Cell::new(None) };
}

/// Ask the shell first when a page opens an external scheme. A registered site can take the link.
pub fn set_app_link_handler(handler: fn(PageId, &str) -> bool) {
    APP_LINK_HANDLER.set(Some(handler));
}

fn take_app_link(page: PageId, url: &str) -> bool {
    APP_LINK_HANDLER.get().is_some_and(|handler| handler(page, url))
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

thread_local! {
    static DOCUMENT_SCRIPTS: RefCell<Option<ScriptProvider>> = const { RefCell::new(None) };
    static RULE_LISTS: RefCell<Option<RuleListProvider>> = const { RefCell::new(None) };
    static INTERNAL_PAGES: RefCell<Option<InternalPageProvider>> = const { RefCell::new(None) };
}

fn sink(context: *mut c_void) -> &'static Sink {
    // SAFETY: the context is the leaked sink set in `set_events`.
    unsafe { &*(context as *const Sink) }
}

fn text(value: *const c_char) -> String {
    if value.is_null() {
        return String::new();
    }
    // SAFETY: the layer passes NUL-terminated UTF-8 that lives for the call.
    unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned()
}

fn c_string(value: &str) -> CString {
    CString::new(value.replace('\0', "")).unwrap_or_default()
}

extern "C" fn page_created(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Created(page));
}
extern "C" fn security_changed(context: *mut c_void, page: PageId, url: *const c_char, level: c_int) {
    sink(context)(PageEvent::SecurityChanged { page, url: text(url), level });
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
extern "C" fn page_opened(context: *mut c_void, opener: PageId, page: PageId, url: *const c_char, foreground: bool) {
    sink(context)(PageEvent::Opened { opener, page, url: text(url), foreground });
}
extern "C" fn page_focused(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Focused(page));
}
extern "C" fn page_closed(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Closed(page));
}
extern "C" fn find_result(context: *mut c_void, page: PageId, matches: i64, active: i64) {
    sink(context)(PageEvent::FindResult { page, matches, active });
}
extern "C" fn media_changed(
    context: *mut c_void,
    page: PageId,
    audible: bool,
    playing: bool,
    paused: bool,
    video: bool,
    title: *const c_char,
) {
    sink(context)(PageEvent::MediaChanged { page, audible, playing, paused, video, title: text(title) });
}
extern "C" fn picture_in_picture_changed(context: *mut c_void, page: PageId, active: bool) {
    sink(context)(PageEvent::PictureInPictureChanged { page, active });
}
extern "C" fn capture_changed(context: *mut c_void, page: PageId, video: bool, audio: bool) {
    sink(context)(PageEvent::CaptureChanged { page, video, audio });
}
extern "C" fn status_changed(context: *mut c_void, page: PageId, url: *const c_char) {
    sink(context)(PageEvent::StatusChanged(page, text(url)));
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
    profile_path: *const c_char,
) {
    sink(context)(PageEvent::DownloadUpdated(Download {
        page,
        profile_path: (!profile_path.is_null()).then(|| text(profile_path)),
        id,
        file_name: text(file_name),
        url: text(url),
        path: text(path),
        received_bytes,
        total_bytes,
        bytes_per_second,
        state,
    }));
}
extern "C" fn document_scripts(
    _context: *mut c_void,
    page: PageId,
    frame_url: *const c_char,
    document_url: *const c_char,
    main_frame: bool,
    add: AddText,
    list: *mut c_void,
) {
    let scripts = DOCUMENT_SCRIPTS.with(|slot| {
        slot.borrow().as_ref().map(|provider| provider(page, &text(frame_url), &text(document_url), main_frame))
    });
    for script in scripts.unwrap_or_default() {
        add(list, c_string(&script).as_ptr());
    }
}
extern "C" fn content_rule_lists(
    _context: *mut c_void,
    page: PageId,
    url: *const c_char,
    add: AddText,
    list: *mut c_void,
) {
    let names = RULE_LISTS.with(|slot| slot.borrow().as_ref().map(|provider| provider(page, &text(url))));
    for name in names.unwrap_or_default() {
        add(list, c_string(&name).as_ptr());
    }
}

extern "C" fn app_link(page: PageId, url: *const c_char) -> bool {
    crate::take_app_link(page, &text(url))
}

extern "C" fn internal_page(_context: *mut c_void, url: *const c_char, add: AddText, list: *mut c_void) -> c_int {
    let page = INTERNAL_PAGES.with(|slot| slot.borrow().as_ref().map(|provider| provider(&text(url))));
    match page {
        Some(InternalPage::Html(status, html)) => {
            add(list, c_string(&html).as_ptr());
            c_int::from(status)
        }
        Some(InternalPage::Taken) => 0,
        None => 404,
    }
}

/// Sets what WebKit's pages show at internal addresses (`openarc://`, `chrome://`).
pub fn set_internal_pages(provider: impl Fn(&str) -> InternalPage + 'static) {
    INTERNAL_PAGES.with(|slot| *slot.borrow_mut() = Some(Box::new(provider)));
}

/// Decides, as a link is clicked in a page, whether it opens in Peek instead (its page's address and the link's): the
/// page keeps its own. Set once; it lives for the process.
pub fn set_peeks_link(decide: impl Fn(PageId, &str, &str) -> bool + 'static) {
    extern "C" fn trampoline(context: *mut c_void, page: PageId, from: *const c_char, url: *const c_char) -> bool {
        // SAFETY: the box `set_peeks_link` leaked for the process.
        let decide = unsafe { &*context.cast::<Box<dyn Fn(PageId, &str, &str) -> bool>>() };
        decide(page, &text(from), &text(url))
    }
    let decide: Box<Box<dyn Fn(PageId, &str, &str) -> bool>> = Box::new(Box::new(decide));
    // SAFETY: the box lives for the process; the layer calls it on the main thread.
    unsafe { oa_webkit_set_peeks_link(trampoline, Box::into_raw(decide).cast()) }
}

/// `sink` receives every page's events for the rest of the process.
pub fn set_events(sink: impl Fn(PageEvent) + 'static) {
    let sink: Box<Sink> = Box::new(Box::new(sink));
    let callbacks = Callbacks {
        context: Box::into_raw(sink) as *mut c_void,
        page_created,
        address_changed,
        title_changed,
        loading_changed,
        open_requested,
        page_closed,
        favicon_changed,
        page_focused,
        page_opened,
        find_result,
        media_changed,
        picture_in_picture_changed,
        capture_changed,
        status_changed,
        permission_requested,
        permission_withdrawn,
        download_updated,
        document_scripts,
        content_rule_lists,
        internal_page,
        security_changed,
        app_link,
    };
    // SAFETY: the layer copies the table; the sink stays leaked for the process.
    unsafe { oa_webkit_set_callbacks(&callbacks) }
}

/// The words of a page's alerts: the accept and dismiss buttons, and the title of one from a page without a host.
pub fn set_dialog_strings(ok: &str, cancel: &str, title: &str) {
    let [ok, cancel, title] = [ok, cancel, title].map(c_string);
    // SAFETY: NUL-terminated strings that live for the call, which copies them.
    unsafe { oa_webkit_set_dialog_strings(ok.as_ptr(), cancel.as_ptr(), title.as_ptr()) }
}

/// Sets what every frame's new document runs as it starts, in the page's own world (a site's Boost, the
/// userscripts): called on the main thread as each frame navigates, with the page, the frame's address, the page's
/// address and whether it is the main frame.
pub fn set_document_scripts(provider: impl Fn(PageId, &str, &str, bool) -> Vec<String> + 'static) {
    DOCUMENT_SCRIPTS.with(|slot| *slot.borrow_mut() = Some(Box::new(provider)));
}

/// Sets which of the blocker's lists ([`set_content_rules`]) a page uses at an address, asked as its main frame
/// navigates.
pub fn set_content_rule_lists(provider: impl Fn(PageId, &str) -> Vec<String> + 'static) {
    RULE_LISTS.with(|slot| *slot.borrow_mut() = Some(Box::new(provider)));
}

/// Clear only cookies, website storage and caches in a named persistent profile.
pub fn clear_site_data(profile_key: &str, done: impl FnOnce(bool) + 'static) {
    extern "C" fn finish(context: *mut c_void, ok: bool) {
        // SAFETY: the owned callback below returns once on the main thread.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(bool)>>()) };
        done(ok);
    }
    if profile_key.is_empty() || profile_key.contains('\0') {
        done(false);
        return;
    }
    let key = c_string(profile_key);
    let done: Box<Box<dyn FnOnce(bool)>> = Box::new(Box::new(done));
    // SAFETY: WebKit copies the key before returning and owns the callback until completion.
    unsafe { oa_webkit_clear_site_data(key.as_ptr(), finish, Box::into_raw(done).cast()) }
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

/// Adds Chromium's cookies (`cookies_json`: DevTools' `Network.Cookie`s) to the WebKit store of the profile kept at
/// `profile_key` (`None`: the app's default store), or to private pages' store, keeping the ones it has; `done` runs
/// once they are in.
pub fn add_cookies(profile_key: Option<&str>, ephemeral: bool, cookies_json: &str, done: impl FnOnce() + 'static) {
    extern "C" fn finish(context: *mut c_void) {
        // SAFETY: the box `add_cookies` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce()>>()) };
        done();
    }
    let (key, json) = (c_string(profile_key.unwrap_or_default()), c_string(cookies_json));
    let done: Box<Box<dyn FnOnce()>> = Box::new(Box::new(done));
    // SAFETY: the strings live through the call, which copies them; the box comes back once through `finish`.
    unsafe { oa_webkit_store_add_cookies(key.as_ptr(), ephemeral, json.as_ptr(), finish, Box::into_raw(done).cast()) }
}

/// Runs `work` on the main thread's next turn, from any thread.
pub fn run_on_main(work: impl FnOnce() + Send + 'static) {
    extern "C" fn run(context: *mut c_void) {
        // SAFETY: the box `run_on_main` leaked, handed back once.
        let work = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce() + Send>>()) };
        work();
    }
    let work: Box<Box<dyn FnOnce() + Send>> = Box::new(Box::new(work));
    // SAFETY: the box comes back once through `run`, on the main queue.
    unsafe { oa_webkit_run_on_main(run, Box::into_raw(work).cast()) }
}

/// The blocker's list `name` as WebKit's content rules: the compiled list WebKit's store keeps as `identifier`, or
/// `json` compiled under that identifier; `None` only looks it up. Older compilations of `name`
/// (`openarc-shell.<name>.…`) go.
pub fn set_content_rules(name: &str, identifier: &str, json: Option<&str>) {
    let (name, identifier) = (c_string(name), c_string(identifier));
    let json = json.map(c_string);
    // SAFETY: NUL-terminated strings that live for the call, which copies them.
    unsafe {
        oa_webkit_set_content_rules(
            name.as_ptr(),
            identifier.as_ptr(),
            json.as_ref().map_or(std::ptr::null(), |json| json.as_ptr()),
        )
    }
}

/// Whether WebKit's store holds the compiled list `identifier`; `done` gets the answer on the main thread.
pub fn has_content_rules(identifier: &str, done: impl FnOnce(bool) + 'static) {
    extern "C" fn finish(context: *mut c_void, found: bool) {
        // SAFETY: the box `has_content_rules` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(bool)>>()) };
        done(found);
    }
    let identifier = c_string(identifier);
    let done: Box<Box<dyn FnOnce(bool)>> = Box::new(Box::new(done));
    // SAFETY: the string lives through the call, which copies it; the box comes back once through `finish`.
    unsafe { oa_webkit_has_content_rules(identifier.as_ptr(), finish, Box::into_raw(done).cast()) }
}

/// A page filling the `NSView` `parent`, loading `url`, with the website data of the profile kept at `profile_key`
/// (the store the Mac app's WebKit pages of that profile use), or the app's default store for `None`;
/// [`PageEvent::Created`] follows.
///
/// # Safety
///
/// `parent` is a live `NSView` in a window of this process.
pub unsafe fn create_page(parent: *mut c_void, url: &str, hidden: bool, profile_key: Option<&str>) -> Option<PageId> {
    let (url, key) = (c_string(url), c_string(profile_key.unwrap_or_default()));
    // SAFETY: the caller vouches for `parent`.
    let page = unsafe { oa_webkit_page_create(parent, url.as_ptr(), hidden, key.as_ptr()) };
    (page != 0).then_some(page)
}

/// A page that keeps no website data, for a private window; it runs those extensions of the profile kept at
/// `extensions_key` allowed in private browsing.
///
/// # Safety
///
/// As for [`create_page`].
pub unsafe fn create_ephemeral_page(
    parent: *mut c_void,
    url: &str,
    hidden: bool,
    extensions_key: Option<&str>,
) -> Option<PageId> {
    let (url, key) = (c_string(url), c_string(extensions_key.unwrap_or_default()));
    // SAFETY: the caller vouches for `parent`.
    let page = unsafe { oa_webkit_page_create_ephemeral(parent, url.as_ptr(), hidden, key.as_ptr()) };
    (page != 0).then_some(page)
}

/// The extensions the pages of the profile kept at `profile_key` run (`json`: the core's
/// `webkit_pages::page_extensions_json`), as the Mac app's `BrowserWebKitExtensionHost` runs them: new ones load,
/// gone or moved ones unload, the rest take their grants anew. Pages made later for the profile join its extension
/// windows. Needs macOS 15.4; earlier systems run none.
pub fn set_extensions(profile_key: &str, json: &str) {
    let (key, json) = (c_string(profile_key), c_string(json));
    // SAFETY: NUL-terminated strings that live for the call, which copies them.
    unsafe { oa_webkit_set_extensions(key.as_ptr(), json.as_ptr()) }
}

/// Clears what extension `id` kept in the profile's WebKit storage, after it was removed.
pub fn remove_extension_data(profile_key: &str, id: &str) {
    let (key, id) = (c_string(profile_key), c_string(id));
    // SAFETY: NUL-terminated strings that live for the call, which copies them.
    unsafe { oa_webkit_remove_extension_data(key.as_ptr(), id.as_ptr()) }
}

/// Reads the unpacked extension in `directory` as WebKit does; `done` gets `None` when it can run, else why not, on
/// the main thread.
pub fn check_extension(directory: &str, done: impl FnOnce(Option<String>) + 'static) {
    extern "C" fn finish(context: *mut c_void, error: *const c_char) {
        // SAFETY: the box `check_extension` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<String>)>>()) };
        done((!error.is_null()).then(|| text(error)));
    }
    let directory = c_string(directory);
    let done: Box<Box<dyn FnOnce(Option<String>)>> = Box::new(Box::new(done));
    // SAFETY: the string lives through the call, which copies it; the box comes back once through `finish`.
    unsafe { oa_webkit_check_extension(directory.as_ptr(), finish, Box::into_raw(done).cast()) }
}

/// Puts a page WebKit opened ([`PageEvent::Opened`]) into `parent`.
///
/// # Safety
///
/// As for [`create_page`].
pub unsafe fn attach_page(page: PageId, parent: *mut c_void) -> bool {
    // SAFETY: the caller vouches for `parent`.
    unsafe { oa_webkit_page_attach(page, parent) }
}

pub fn load(page: PageId, url: &str) {
    let url = c_string(url);
    // SAFETY: an id the layer made, or one it ignores.
    unsafe { oa_webkit_page_load(page, url.as_ptr()) }
}

/// 0 back, 1 forward, 2 reload, 3 stop, 4 reload past the cache.
pub fn command(page: PageId, command: i32) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_command(page, command) }
}

pub fn set_hidden(page: PageId, hidden: bool) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_set_hidden(page, hidden) }
}

pub fn set_focus(page: PageId, focus: bool) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_set_focus(page, focus) }
}

pub fn close(page: PageId) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_close(page) }
}

/// Finds `text`, forward or back, ignoring case; [`PageEvent::FindResult`] reports the matches.
pub fn find(page: PageId, text: &str, forward: bool) {
    let text = c_string(text);
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_find(page, text.as_ptr(), forward) }
}

pub fn stop_finding(page: PageId) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_stop_finding(page) }
}

/// The page's zoom factor: 1 is 100 %.
pub fn zoom(page: PageId) -> f64 {
    // SAFETY: as for `load`; an unknown page answers 1.
    unsafe { oa_webkit_page_zoom(page) }
}

pub fn set_zoom(page: PageId, zoom: f64) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_set_zoom(page, zoom) }
}

/// Change the current document and its frames in the same world used at document start.
pub fn set_dark_mode(page: PageId, on: bool) -> bool {
    // SAFETY: as for zoom, the main thread looks up the live view by page number.
    unsafe { oa_webkit_page_dark_mode(page, on) }
}

fn leak_text_callback(done: impl FnOnce(Option<String>) + 'static) -> (Done, *mut c_void) {
    extern "C" fn finish(context: *mut c_void, value: *const c_char) {
        // SAFETY: the box `leak_text_callback` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<String>)>>()) };
        done((!value.is_null()).then(|| text(value)));
    }
    let done: Box<Box<dyn FnOnce(Option<String>)>> = Box::new(Box::new(done));
    (finish, Box::into_raw(done).cast())
}

fn leak_bytes_callback(done: impl FnOnce(Option<Vec<u8>>) + 'static) -> (DoneBytes, *mut c_void) {
    extern "C" fn finish(context: *mut c_void, bytes: *const u8, length: usize) {
        // SAFETY: the box `leak_bytes_callback` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<Vec<u8>>)>>()) };
        // SAFETY: the layer passes `length` bytes that live for the call.
        done((!bytes.is_null() && length > 0).then(|| unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec()));
    }
    let done: Box<Box<dyn FnOnce(Option<Vec<u8>>)>> = Box::new(Box::new(done));
    (finish, Box::into_raw(done).cast())
}

/// Runs `script` in the page; `done` gets its value as text, `None` for none or an error.
pub fn evaluate(page: PageId, script: &str, done: impl FnOnce(Option<String>) + 'static) {
    let script = c_string(script);
    let (finish, context) = leak_text_callback(done);
    // SAFETY: the script lives through the call, which copies it; the box comes back once through `finish`.
    unsafe { oa_webkit_page_evaluate(page, script.as_ptr(), finish, context) }
}

/// The whole page at most `pixel_width` pixels wide as PNG data.
pub fn capture_preview(page: PageId, pixel_width: f64, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    let (finish, context) = leak_bytes_callback(done);
    // SAFETY: the box comes back once through `finish`.
    unsafe { oa_webkit_page_capture_preview(page, pixel_width, finish, context) }
}

/// A part of the page as shown, as PNG data: `fraction` is x, y, width and height as fractions of its view, y
/// downward.
pub fn capture_region(page: PageId, fraction: [f64; 4], done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    let (finish, context) = leak_bytes_callback(done);
    let [x, y, width, height] = fraction;
    // SAFETY: the box comes back once through `finish`.
    unsafe { oa_webkit_page_capture_region(page, x, y, width, height, finish, context) }
}

pub fn set_muted(page: PageId, muted: bool) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_set_muted(page, muted) }
}

pub fn set_media_volume(page: PageId, volume: f64) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_set_media_volume(page, volume) }
}

/// The Media Session's action name: play, pause, previoustrack, nexttrack, togglemicrophone, togglecamera.
pub fn control_media(page: PageId, action: &str) {
    let action = c_string(action);
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_control_media(page, action.as_ptr()) }
}

pub fn set_picture_in_picture(page: PageId, active: bool) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_set_picture_in_picture(page, active) }
}

/// The print panel for the page, as a sheet on its window.
pub fn print(page: PageId) {
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_print(page) }
}

/// Whether this request is still pending in this page's regular data store.
pub fn permission_matches(page: PageId, prompt: u64, profile: &str) -> bool {
    let Ok(profile) = CString::new(profile) else { return false };
    // SAFETY: the profile string lives through this synchronous main-thread lookup.
    unsafe { oa_webkit_permission_matches(page, prompt, profile.as_ptr()) }
}

/// Answers [`PageEvent::PermissionRequested`]: allow, block, or `None` to close the prompt unanswered.
pub fn answer_permission(prompt: u64, allowed: Option<bool>) {
    // SAFETY: a prompt the layer reported, or one it ignores.
    unsafe { oa_webkit_permission_answer(prompt, allowed.map_or(-1, c_int::from)) }
}

pub fn cancel_download(id: u32) {
    // SAFETY: a download the layer reported, or one it ignores.
    unsafe { oa_webkit_download_cancel(id) }
}

/// The page's WebContent process; `None` without one.
pub fn process_id(page: PageId) -> Option<u32> {
    // SAFETY: as for `load`.
    u32::try_from(unsafe { oa_webkit_page_process_id(page) }).ok().filter(|pid| *pid > 0)
}

/// The page's certificate chain, leaf first, as DER.
pub fn certificate_chain(page: PageId) -> Vec<Vec<u8>> {
    extern "C" fn add(list: *mut c_void, bytes: *const u8, length: usize) {
        // SAFETY: the vector `certificate_chain` passed; the layer's bytes live for the call.
        let list = unsafe { &mut *list.cast::<Vec<Vec<u8>>>() };
        if !bytes.is_null() {
            list.push(unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec());
        }
    }
    let mut list: Vec<Vec<u8>> = Vec::new();
    // SAFETY: `list` outlives the call, which hands it back to `add` synchronously.
    unsafe { oa_webkit_page_certificate_chain(page, add, (&mut list as *mut Vec<Vec<u8>>).cast()) };
    list
}

/// Web Inspector for the page on `panel` ("console"); `None` opens or closes it.
pub fn show_devtools(page: PageId, panel: Option<&str>) {
    let panel = panel.map(c_string);
    // SAFETY: the string lives through the call; as for `load`.
    unsafe { oa_webkit_page_show_devtools(page, panel.as_ref().map_or(std::ptr::null(), |panel| panel.as_ptr())) }
}

/// Sends a text action such as `copyToFindPboard:` to the page's view; whether it took it.
pub fn send_action(page: PageId, selector: &str) -> bool {
    let selector = c_string(selector);
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_send_action(page, selector.as_ptr()) }
}

/// Saves the page to `path`: 0 and 1 as a web archive, 2 its HTML only; whether it started.
pub fn save_page(page: PageId, path: &str, format: i32) -> bool {
    let path = c_string(path);
    // SAFETY: as for `load`.
    unsafe { oa_webkit_page_save(page, path.as_ptr(), format) }
}

/// Runs a DevTools protocol method WebKit's pages answer (`Runtime.evaluate`, `Page.captureScreenshot`, the agent's
/// input, history and cookies); `done` gets the result's JSON, `None` for a method it lacks.
pub fn devtools(page: PageId, method: &str, params: &str, done: impl FnOnce(Option<String>) + 'static) {
    let (method, params) = (c_string(method), c_string(params));
    let (finish, context) = leak_text_callback(done);
    // SAFETY: the strings live through the call, which copies them; the box comes back once through `finish`.
    unsafe { oa_webkit_page_devtools(page, method.as_ptr(), params.as_ptr(), finish, context) }
}
