//! macOS: Chrome's framework, loaded into the shell's process, driven through the contract in
//! `Sources/Browser/ChromeEngine` (docs/chrome-engine.md). Every function runs on the main thread.

use std::ffi::{CStr, CString, c_char, c_int, c_void};

use crate::{PageEvent, PageId};

type Sink = Box<dyn Fn(PageEvent)>;

#[repr(C)]
struct Callbacks {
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
    page_opened: extern "C" fn(*mut c_void, PageId, PageId, *const c_char, bool),
    find_result: extern "C" fn(*mut c_void, PageId, i64, i64, bool),
    audible_changed: extern "C" fn(*mut c_void, PageId, bool),
    permission_requested: extern "C" fn(*mut c_void, PageId, u64, *const c_char, *const c_char),
    permission_withdrawn: extern "C" fn(*mut c_void, PageId, u64),
    password_submitted: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char, *const c_char),
    password_form_found: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char),
    download_updated: DownloadUpdated,
    media_changed: extern "C" fn(*mut c_void, PageId, bool, bool, bool, bool, *const c_char),
    picture_in_picture_changed: extern "C" fn(*mut c_void, PageId, bool),
    capture_changed: extern "C" fn(*mut c_void, PageId, bool, bool),
    document_scripts: DocumentScripts,
    status_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    render_process_gone: extern "C" fn(*mut c_void, PageId, i32),
    fullscreen_changed: extern "C" fn(*mut c_void, PageId, bool),
    key_offered: extern "C" fn(*mut c_void, PageId, u16, *const c_char, u64, bool),
    security_changed: extern "C" fn(*mut c_void, PageId, *const c_char, i32),
    action_popup: extern "C" fn(*mut c_void, PageId, *const c_char, u64),
    extension_panel: extern "C" fn(*mut c_void, PageId, *const c_char, bool, bool) -> bool,
    close_kept: extern "C" fn(*mut c_void, PageId),
}

type DocumentScripts = extern "C" fn(
    *mut c_void,
    PageId,
    *const c_char,
    *const c_char,
    bool,
    extern "C" fn(*mut c_void, *const c_char),
    *mut c_void,
);

/// What a frame's new document runs as it starts: from the page, its frame's address, the page's address and
/// whether it is the main frame.
type ScriptProvider = Box<dyn Fn(PageId, &str, &str, bool) -> Vec<String>>;

thread_local! {
    static DOCUMENT_SCRIPTS: std::cell::RefCell<Option<ScriptProvider>> = const { std::cell::RefCell::new(None) };
}

/// Sets what every frame's new document runs as it starts, in the page's own world, as the Mac app's tabs run a
/// site's Boost: called on the main thread for each document with the page, its frame's address, the page's address
/// and whether it is the main frame.
pub fn set_document_scripts(provider: impl Fn(PageId, &str, &str, bool) -> Vec<String> + 'static) {
    DOCUMENT_SCRIPTS.with(|slot| *slot.borrow_mut() = Some(Box::new(provider)));
}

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

unsafe extern "C" {
    fn oa_chrome_set_callbacks(callbacks: *const Callbacks);
    fn oa_ladybird_start(
        framework_binary: *const c_char,
        data_path: *const c_char,
        argc: c_int,
        argv: *const *const c_char,
    ) -> bool;
    fn oa_ladybird_page_create(
        parent: *mut c_void,
        url: *const c_char,
        hidden: bool,
        profile_path: *const c_char,
        ephemeral: bool,
    ) -> PageId;
    fn oa_ladybird_quit();
    fn oa_ladybird_set_content_blocker(
        kinds: *const *const c_char,
        texts: *const *const c_char,
        count: usize,
        sites: *const *const c_char,
        site_count: usize,
    );
    fn oa_chrome_page_create_ephemeral(parent: *mut c_void, url: *const c_char, hidden: bool) -> PageId;
    fn oa_chrome_set_small_window_link(handler: extern "C" fn(*mut c_void, *const c_char), context: *mut c_void);
    fn oa_chrome_set_devtools_shown(shown: extern "C" fn(*mut c_void, PageId, *mut c_void), context: *mut c_void);
    fn oa_chrome_set_devtools_dock_side(side: c_int);
    fn oa_chrome_set_fairplay(enabled: bool);
    fn oa_chrome_offers_passkeys() -> bool;
    fn oa_chrome_google_chrome_installed() -> bool;
    fn oa_chrome_update_passkeys();
    fn oa_chrome_record_trace(
        seconds: i32,
        note: *const c_char,
        test_directory: *const c_char,
        done: extern "C" fn(*mut c_void, bool),
        context: *mut c_void,
    );
    fn oa_chrome_set_form_handler(handler: extern "C" fn(PageId, *const c_char, *const c_char, *const c_char));
    fn oa_chrome_fill_form(page: PageId, frame: *const c_char, url: *const c_char, json: *const c_char);
    fn oa_chrome_set_media_failure(handler: extern "C" fn(PageId, *const c_char, *const c_char, *const c_char, bool));
    fn oa_chrome_set_peek_link(handler: extern "C" fn(*mut c_void, PageId, *const c_char), context: *mut c_void);
    fn oa_chrome_set_peeks_link(
        handler: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char) -> bool,
        context: *mut c_void,
    );
    fn oa_chrome_set_sign_in_callback(handler: extern "C" fn(*mut c_void, PageId, *const c_char), context: *mut c_void);
    fn oa_chrome_set_context_menu(
        items: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char) -> *mut c_char,
        free_items: extern "C" fn(*mut c_char),
        command: extern "C" fn(*mut c_void, PageId, *const c_char),
        context: *mut c_void,
    );
    fn oa_chrome_translate_language_name() -> *const c_char;
    fn oa_chrome_page_download_image(
        page: PageId,
        url: *const c_char,
        done: extern "C" fn(*mut c_void, *const u8, usize),
        context: *mut c_void,
    );
    fn oa_chrome_set_ladybird_scheme_pages(
        provider: extern "C" fn(*mut c_void, *const c_char, SchemePageAnswer, *mut c_void),
        context: *mut c_void,
    );
    fn oa_chrome_set_scheme_pages(
        provider: extern "C" fn(*mut c_void, *const c_char, SchemePageAnswer, *mut c_void),
        context: *mut c_void,
    );
    fn oa_chrome_load(framework_binary: *const c_char) -> bool;
    fn oa_chrome_main(
        argc: c_int,
        argv: *const *const c_char,
        callbacks: *const Callbacks,
        ready: extern "C" fn(*mut c_void),
        ready_context: *mut c_void,
    ) -> c_int;
    fn oa_chrome_page_create_in_profile(
        parent: *mut c_void,
        url: *const c_char,
        hidden: bool,
        profile_path: *const c_char,
    ) -> PageId;
    fn oa_chrome_page_attach(page: PageId, parent: *mut c_void) -> bool;
    fn oa_chrome_page_load(page: PageId, url: *const c_char);
    fn oa_chrome_page_command(page: PageId, command: c_int);
    fn oa_chrome_page_set_hidden(page: PageId, hidden: bool);
    fn oa_chrome_page_set_muted(page: PageId, muted: bool);
    fn oa_chrome_page_translate(page: PageId, language: *const c_char) -> c_int;
    fn oa_chrome_page_revert_translation(page: PageId);
    fn oa_chrome_page_translation_state(page: PageId) -> c_int;
    fn oa_chrome_page_control_media(page: PageId, action: *const c_char);
    fn oa_chrome_page_set_media_volume(page: PageId, volume: f64);
    fn oa_chrome_page_set_picture_in_picture(page: PageId, active: bool);
    fn oa_chrome_page_toggle_picture_in_picture(page: PageId);
    fn oa_chrome_set_display_share(
        requested: extern "C" fn(*mut c_void, PageId, u64, *const c_char),
        changed: extern "C" fn(*mut c_void, PageId, PageId),
        context: *mut c_void,
    );
    fn oa_chrome_display_media_answer(request: u64, media_id: *const c_char, tab: PageId);
    fn oa_chrome_page_share_tab_instead(page: PageId, tab: PageId) -> bool;
    fn oa_chrome_page_exit_fullscreen(page: PageId);
    fn oa_chrome_import_cookies(profile_path: *const c_char, cookies: *const c_char) -> usize;
    fn oa_chrome_installed_extensions(profile_path: *const c_char) -> *mut c_char;
    fn oa_chrome_run_extension_action(profile_path: *const c_char, extension_id: *const c_char) -> *mut c_char;
    fn oa_chrome_run_extension_command(
        profile_path: *const c_char,
        extension_id: *const c_char,
        command: *const c_char,
    ) -> bool;
    fn oa_chrome_free_string(value: *mut c_char);
    fn oa_chrome_remove_extension(profile_path: *const c_char, extension_id: *const c_char) -> bool;
    fn oa_chrome_set_extension_enabled(profile_path: *const c_char, extension_id: *const c_char, enabled: bool)
    -> bool;
    fn oa_chrome_page_evaluate(
        page: PageId,
        script: *const c_char,
        done: extern "C" fn(*mut c_void, *const c_char),
        context: *mut c_void,
    );
    fn oa_chrome_page_renderer_process_id(page: PageId) -> i32;
    fn oa_chrome_page_capture_preview(
        page: PageId,
        pixel_width: f64,
        done: extern "C" fn(*mut c_void, *const u8, usize),
        context: *mut c_void,
    );
    fn oa_chrome_page_capture_region(
        page: PageId,
        x: f64,
        y: f64,
        width: f64,
        height: f64,
        done: extern "C" fn(*mut c_void, *const u8, usize),
        context: *mut c_void,
    );
    fn oa_chrome_set_request_filter(filter: RequestFilterFunction, context: *mut c_void);
    fn oa_chrome_page_set_focus(page: PageId, focus: bool);
    fn oa_chrome_page_close(page: PageId);
    fn oa_chrome_page_close_asking(page: PageId) -> bool;
    fn oa_chrome_page_find(page: PageId, text: *const c_char, forward: bool, match_case: bool, find_next: bool);
    fn oa_chrome_page_stop_finding(page: PageId, clear_selection: bool);
    fn oa_chrome_follow_battery(enabled: bool, changed: extern "C" fn(bool)) -> bool;
    fn oa_chrome_enable_battery_saver(enabled: bool);
    fn oa_chrome_quit();
    fn oa_chrome_popup_pending(request: u64) -> bool;
    fn oa_chrome_popup_reply(request: u64, shown: bool);
    fn oa_chrome_permission_answer(prompt: u64, answer: c_int);
    fn oa_chrome_download_cancel(download: u32);
    fn oa_chrome_download_accept_insecure(download: u32);
    fn oa_chrome_page_fill_password(
        page: PageId,
        frame: *const c_char,
        url_prefix: *const c_char,
        username: *const c_char,
        password: *const c_char,
    );
    fn oa_chrome_page_devtools(
        page: PageId,
        method: *const c_char,
        params: *const c_char,
        done: extern "C" fn(*mut c_void, *const c_char),
        context: *mut c_void,
    );
    fn oa_chrome_page_content_setting(page: PageId, url: *const c_char, kind: *const c_char) -> c_int;
    fn oa_chrome_page_set_content_setting(page: PageId, url: *const c_char, kind: *const c_char, value: c_int);
    fn oa_chrome_page_reload_ignoring_cache(page: PageId);
    fn oa_chrome_page_zoom_level(page: PageId) -> f64;
    fn oa_chrome_page_set_zoom_level(page: PageId, level: f64);
    fn oa_chrome_page_print(page: PageId);
    fn oa_chrome_page_cast(page: PageId);
    fn oa_chrome_page_show_devtools(page: PageId, panel: *const c_char);
    fn oa_chrome_page_send_action(page: PageId, selector: *const c_char) -> bool;
    fn oa_chrome_page_save(page: PageId, path: *const c_char, format: c_int) -> bool;
    fn oa_chrome_page_certificate_chain(
        page: PageId,
        add: extern "C" fn(*mut c_void, *const u8, usize),
        list: *mut c_void,
    );
}

fn text(value: *const c_char) -> String {
    if value.is_null() {
        return String::new();
    }
    // SAFETY: the layer passes NUL-terminated UTF-8 that lives for the call.
    unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned()
}

fn sink<'a>(context: *mut c_void) -> &'a Sink {
    // SAFETY: `run` leaked the sink for the rest of the process.
    unsafe { &*(context as *const Sink) }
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
extern "C" fn loading_changed(context: *mut c_void, page: PageId, loading: bool, back: bool, forward: bool) {
    sink(context)(PageEvent::LoadingChanged { page, loading, can_go_back: back, can_go_forward: forward });
}
extern "C" fn open_requested(context: *mut c_void, opener: PageId, url: *const c_char, foreground: bool) {
    sink(context)(PageEvent::OpenRequested { opener, url: text(url), foreground });
}
extern "C" fn extension_panel(
    context: *mut c_void,
    page: PageId,
    url: *const c_char,
    open: bool,
    contextual: bool,
) -> bool {
    sink(context)(PageEvent::ExtensionPanel { page, url: text(url), open, contextual });
    true
}
extern "C" fn action_popup(context: *mut c_void, page: PageId, url: *const c_char, request: u64) {
    sink(context)(PageEvent::ActionPopup { page, url: text(url), request });
}

pub fn popup_pending(request: u64) -> bool {
    // SAFETY: the shim owns the reply until completion or expiry on this thread.
    unsafe { oa_chrome_popup_pending(request) }
}

pub fn popup_reply(request: u64, shown: bool) {
    // SAFETY: the main-thread lookup ignores a request already answered.
    unsafe { oa_chrome_popup_reply(request, shown) }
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
extern "C" fn find_result(context: *mut c_void, page: PageId, matches: i64, active: i64, final_update: bool) {
    sink(context)(PageEvent::FindResult { page, matches, active, final_update });
}
extern "C" fn audible_changed(context: *mut c_void, page: PageId, audible: bool) {
    sink(context)(PageEvent::AudibleChanged { page, audible });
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
extern "C" fn status_changed(context: *mut c_void, page: PageId, url: *const c_char) {
    sink(context)(PageEvent::StatusChanged(page, text(url)));
}
extern "C" fn render_process_gone(context: *mut c_void, page: PageId, status: i32) {
    sink(context)(PageEvent::RenderProcessGone { page, status });
}
extern "C" fn fullscreen_changed(context: *mut c_void, page: PageId, fullscreen: bool) {
    sink(context)(PageEvent::FullscreenChanged { page, fullscreen });
}
extern "C" fn key_offered(
    context: *mut c_void,
    page: PageId,
    key_code: u16,
    characters: *const c_char,
    modifiers: u64,
    unhandled: bool,
) {
    sink(context)(PageEvent::KeyOffered { page, key_code, characters: text(characters), modifiers, unhandled });
}
extern "C" fn security_changed(context: *mut c_void, page: PageId, url: *const c_char, level: i32) {
    sink(context)(PageEvent::SecurityChanged { page, url: text(url), level: (level >= 0).then_some(level) });
}
extern "C" fn close_kept(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::CloseKept(page));
}
extern "C" fn picture_in_picture_changed(context: *mut c_void, page: PageId, active: bool) {
    sink(context)(PageEvent::PictureInPictureChanged { page, active });
}
extern "C" fn display_media_requested(context: *mut c_void, page: PageId, request: u64, origin: *const c_char) {
    sink(context)(PageEvent::DisplayMediaRequested {
        page,
        request,
        origin: text(origin),
        sources_json: String::new(),
    });
}
extern "C" fn tab_share_changed(context: *mut c_void, page: PageId, shared: PageId) {
    sink(context)(PageEvent::TabShareChanged { page, shared });
}
extern "C" fn capture_changed(context: *mut c_void, page: PageId, video: bool, audio: bool) {
    sink(context)(PageEvent::CaptureChanged { page, video, audio });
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
    profile_path: *const c_char,
) {
    sink(context)(PageEvent::DownloadUpdated(crate::Download {
        page,
        profile_path: (!profile_path.is_null()).then(|| text(profile_path)),
        id,
        file_name: text(file_name),
        url: text(url),
        path: text(path),
        received_bytes,
        total_bytes,
        bytes_per_second,
        state: crate::DownloadState::from_raw(state),
        insecure: crate::insecure_download(state),
        harmful: crate::harmful_download(state),
    }));
}
extern "C" fn document_scripts(
    _context: *mut c_void,
    page: PageId,
    frame_url: *const c_char,
    document_url: *const c_char,
    main_frame: bool,
    add: extern "C" fn(*mut c_void, *const c_char),
    list: *mut c_void,
) {
    let scripts = DOCUMENT_SCRIPTS.with(|slot| {
        slot.borrow().as_ref().map(|provider| provider(page, &text(frame_url), &text(document_url), main_frame))
    });
    for script in scripts.unwrap_or_default() {
        let Ok(script) = CString::new(script) else { continue };
        add(list, script.as_ptr());
    }
}
extern "C" fn page_opened(context: *mut c_void, opener: PageId, page: PageId, url: *const c_char, foreground: bool) {
    sink(context)(PageEvent::Opened { opener, page, url: text(url), foreground });
}

/// Loads Chrome's framework (`OpenArc Framework.framework`'s binary) into the process.
pub fn load(framework_binary: &str) -> bool {
    let path = CString::new(framework_binary).unwrap_or_default();
    // SAFETY: the path lives for the call; on the main thread before anything of Chrome's runs.
    unsafe { oa_chrome_load(path.as_ptr()) }
}

extern "C" fn ready_trampoline(context: *mut c_void) {
    // SAFETY: `run` passes a boxed callback, called once.
    let ready = unsafe { Box::from_raw(context as *mut Box<dyn FnOnce()>) };
    ready();
}

/// The layer's callbacks into `sink`, which stays leaked for the rest of the process.
fn callbacks(sink: impl Fn(PageEvent) + 'static) -> Callbacks {
    let sink: Box<Sink> = Box::new(Box::new(sink));
    let context = Box::into_raw(sink) as *mut c_void;
    // SAFETY: the sink lives for the process; the layer calls back on the main thread.
    unsafe { oa_chrome_set_display_share(display_media_requested, tab_share_changed, context) };
    Callbacks {
        context,
        page_created,
        address_changed,
        title_changed,
        favicon_changed,
        loading_changed,
        open_requested,
        page_focused,
        page_closed,
        all_pages_closed,
        page_opened,
        find_result,
        audible_changed,
        permission_requested,
        permission_withdrawn,
        password_submitted,
        password_form_found,
        download_updated,
        media_changed,
        picture_in_picture_changed,
        capture_changed,
        document_scripts,
        status_changed,
        render_process_gone,
        fullscreen_changed,
        key_offered,
        security_changed,
        action_popup,
        extension_panel,
        close_kept,
    }
}

/// Runs the process on Chrome's framework, start to quit, and returns the exit code. `ready` runs on the
/// main thread once Chrome's browser process is up; `sink` receives every page's events.
pub fn run(args: &[String], sink: impl Fn(PageEvent) + 'static, ready: impl FnOnce() + 'static) -> i32 {
    let callbacks = callbacks(sink);
    // Chromium keeps argv for the whole process.
    let strings: &'static [CString] =
        Box::leak(args.iter().map(|arg| CString::new(arg.as_str()).unwrap_or_default()).collect());
    let mut pointers: Vec<*const c_char> = strings.iter().map(|arg| arg.as_ptr()).collect();
    pointers.push(std::ptr::null());
    let pointers: &'static [*const c_char] = Box::leak(pointers.into_boxed_slice());
    let ready: Box<Box<dyn FnOnce()>> = Box::new(Box::new(ready));
    // SAFETY: everything passed lives for the rest of the process.
    unsafe {
        oa_chrome_main(
            (pointers.len() - 1) as c_int,
            pointers.as_ptr(),
            &callbacks,
            ready_trampoline,
            Box::into_raw(ready) as *mut c_void,
        )
    }
}

/// Ladybird's pages (made with [`create_ladybird_page`], or opened by one) carry this bit in their ids and in their
/// permission prompts' (`kLadybirdPageTag` in the layer); their downloads carry [`LADYBIRD_DOWNLOAD_TAG`].
pub const LADYBIRD_PAGE_TAG: PageId = 2 << 40;
pub const LADYBIRD_DOWNLOAD_TAG: u32 = 0x8000_0000;

/// Where Chrome's framework does not run the process (WebKit does): `sink` receives the events of the pages
/// this layer drives, Ladybird's. Call once; on Chrome's framework [`run`] set it already.
pub fn set_events(sink: impl Fn(PageEvent) + 'static) {
    let callbacks = callbacks(sink);
    // SAFETY: the layer copies the table; the sink lives for the process.
    unsafe { oa_chrome_set_callbacks(&callbacks) }
}

/// Starts Ladybird inside this process beside the engine that runs it, on its run loop (docs/engine-switching.md):
/// `framework_binary` is `OpenArc Ladybird.framework`'s, `data_path` the folder of its profile, `args` its own
/// switches after the program's name. True when it runs, already or now. Blocks while the framework loads.
pub fn start_ladybird(framework_binary: &str, data_path: &str, args: &[String]) -> bool {
    let framework = CString::new(framework_binary).unwrap_or_default();
    let data = CString::new(data_path).unwrap_or_default();
    // Ladybird keeps argv for the whole process.
    let strings: &'static [CString] =
        Box::leak(args.iter().map(|arg| CString::new(arg.as_str()).unwrap_or_default()).collect());
    let mut pointers: Vec<*const c_char> = strings.iter().map(|arg| arg.as_ptr()).collect();
    pointers.push(std::ptr::null());
    let pointers: &'static [*const c_char] = Box::leak(pointers.into_boxed_slice());
    // SAFETY: the strings live through the call, argv for the process; on the main thread.
    unsafe { oa_ladybird_start(framework.as_ptr(), data.as_ptr(), (pointers.len() - 1) as c_int, pointers.as_ptr()) }
}

/// The built-in blocker on Ladybird's pages: the text of each list turned on, under its kind ("ads", "trackers",
/// "cookieBanners"), and the sites where nothing blocks, each covering its subdomains. Nothing while Ladybird does not
/// run.
pub fn set_ladybird_content_blocker(lists: &[(&str, &str)], sites: &[String]) {
    let c = |text: &str| CString::new(text.replace('\0', "")).unwrap_or_default();
    let kinds: Vec<CString> = lists.iter().map(|(kind, _)| c(kind)).collect();
    let texts: Vec<CString> = lists.iter().map(|(_, text)| c(text)).collect();
    let sites: Vec<CString> = sites.iter().map(|site| c(site)).collect();
    let pointers = |strings: &[CString]| strings.iter().map(|string| string.as_ptr()).collect::<Vec<_>>();
    let (kinds, texts, sites) = (pointers(&kinds), pointers(&texts), pointers(&sites));
    // SAFETY: the strings live through the call; on the main thread.
    unsafe { oa_ladybird_set_content_blocker(kinds.as_ptr(), texts.as_ptr(), kinds.len(), sites.as_ptr(), sites.len()) }
}

/// A Ladybird page inside `parent`, an NSView it fills, loading `url`; `None` while Ladybird does not run.
///
/// # Safety
///
/// `parent` must be a live NSView.
pub unsafe fn create_ladybird_page(
    parent: *mut c_void,
    url: &str,
    hidden: bool,
    profile_path: Option<&str>,
    ephemeral: bool,
) -> Option<PageId> {
    let url = CString::new(url).unwrap_or_default();
    let profile = profile_path.map(|path| CString::new(path).unwrap_or_default());
    // SAFETY: the caller vouches for `parent`; the strings live through the call.
    let page = unsafe {
        oa_ladybird_page_create(
            parent,
            url.as_ptr(),
            hidden,
            profile.as_ref().map_or(std::ptr::null(), |path| path.as_ptr()),
            ephemeral,
        )
    };
    (page != 0).then_some(page)
}

/// Closes Ladybird's pages and pauses its downloads at quit; the engine that runs the process ends its loop.
pub fn quit_ladybird() {
    // SAFETY: nothing while Ladybird does not run.
    unsafe { oa_ladybird_quit() }
}

/// The host monitors power for this Chrome process. Only report changes after applying the frame limit.
pub fn follow_battery(enabled: bool, changed: extern "C" fn(bool)) -> bool {
    // SAFETY: called after Chrome is ready; the callback lives for the process.
    unsafe { oa_chrome_follow_battery(enabled, changed) }
}

/// A preference change, independent of whether the Mac currently runs on battery.
pub fn enable_battery_saver(enabled: bool) {
    // SAFETY: called on the main thread. A host without the monitor ignores this.
    unsafe { oa_chrome_enable_battery_saver(enabled) }
}

/// Takes the links an Option-Command-click opens, when the person set them to open in a small window: the page does
/// not open them itself then. Set once; it lives for the process.
pub fn set_small_window_link(handler: impl Fn(&str) + 'static) {
    extern "C" fn trampoline(context: *mut c_void, url: *const c_char) {
        // SAFETY: the box `set_small_window_link` leaked for the process.
        let handler = unsafe { &*context.cast::<Box<dyn Fn(&str)>>() };
        handler(&text(url));
    }
    let handler: Box<Box<dyn Fn(&str)>> = Box::new(Box::new(handler));
    // SAFETY: the box lives for the process; the shim calls it on the main thread.
    unsafe { oa_chrome_set_small_window_link(trampoline, Box::into_raw(handler).cast()) }
}

/// Takes a page's Developer Tools as the engine is about to show them: `shown` gets the page and the tools' `NSWindow`,
/// which comes on screen invisible as a child of the page's window until the shell docks it and lays it out. The
/// tools ask for the side in `browser.devtools.dockSide` and show their close button while docked. Set once; it
/// lives for the process.
pub fn set_devtools_shown(shown: impl Fn(PageId, usize) + 'static) {
    extern "C" fn trampoline(context: *mut c_void, page: PageId, window: *mut c_void) {
        // SAFETY: the box `set_devtools_shown` leaked for the process.
        let shown = unsafe { &*context.cast::<Box<dyn Fn(PageId, usize)>>() };
        shown(page, window as usize);
    }
    let shown: Box<Box<dyn Fn(PageId, usize)>> = Box::new(Box::new(shown));
    // SAFETY: the box lives for the process; the shim calls it on the main thread.
    unsafe { oa_chrome_set_devtools_shown(trampoline, Box::into_raw(shown).cast()) }
}

/// The side the shell docks Developer Tools at now (0 right, 1 bottom, 2 left, 3 a window of their own): the open
/// tools show their close button while docked.
pub fn set_devtools_dock_side(side: i32) {
    // SAFETY: plain value; main thread.
    unsafe { oa_chrome_set_devtools_dock_side(side) }
}

/// Enable the app's AVFoundation players for new documents.
pub fn set_fairplay(enabled: bool) {
    // SAFETY: called on the main thread. Does not load the engine.
    unsafe { oa_chrome_set_fairplay(enabled) }
}

/// Whether pages' passkey requests can go through the Google Chrome installed on the Mac, and whether one is.
/// None without an engine that hands them over.
pub fn google_chrome_for_passkeys() -> Option<bool> {
    // SAFETY: called on the main thread with the engine loaded or not.
    unsafe { oa_chrome_offers_passkeys().then(|| oa_chrome_google_chrome_installed()) }
}

/// Applies the setting to documents loaded from now on.
pub fn update_passkeys() {
    // SAFETY: called on the main thread. Does not load the engine.
    unsafe { oa_chrome_update_passkeys() }
}

/// Record locally in Downloads. A test copy writes only to its own directory.
pub fn record_trace(seconds: i32, note: &str, test_directory: Option<&str>, done: impl FnOnce(bool) + 'static) {
    extern "C" fn finished(context: *mut c_void, ok: bool) {
        // SAFETY: ownership passes back exactly once on the main thread.
        let done = unsafe { Box::from_raw(context as *mut Box<dyn FnOnce(bool)>) };
        done(ok);
    }
    let (Ok(note), Ok(directory)) = (CString::new(note), test_directory.map(CString::new).transpose()) else {
        return done(false);
    };
    let context = Box::into_raw(Box::new(Box::new(done) as Box<dyn FnOnce(bool)>));
    // SAFETY: the layer copies both strings and calls finished on every path.
    unsafe {
        oa_chrome_record_trace(
            seconds,
            note.as_ptr(),
            directory.as_ref().map_or(std::ptr::null(), |d| d.as_ptr()),
            finished,
            context.cast(),
        )
    }
}

/// The renderer supplies the frame and its committed address separately from the form data.
pub fn set_form_handler(handler: impl Fn(PageId, String, String, String) + 'static) {
    type Handler = Box<dyn Fn(PageId, String, String, String)>;
    thread_local! { static HANDLER: std::cell::OnceCell<Handler> = const { std::cell::OnceCell::new() }; }
    extern "C" fn report(page: PageId, frame: *const c_char, url: *const c_char, json: *const c_char) {
        HANDLER.with(|slot| {
            if let Some(handler) = slot.get() {
                handler(page, text(frame), text(url), text(json));
            }
        });
    }
    HANDLER.with(|slot| {
        slot.set(Box::new(handler)).ok();
    });
    // SAFETY: the function lives for the process and copies the strings before returning.
    unsafe { oa_chrome_set_form_handler(report) }
}

/// Deliver a confirmed choice to the frame that asked, while still at its address.
pub fn fill_form(page: PageId, frame: &str, url: &str, json: &str) {
    let [Ok(frame), Ok(url), Ok(json)] = [frame, url, json].map(CString::new) else { return };
    // SAFETY: the strings live for the call. The engine checks the frame against this page and URL.
    unsafe { oa_chrome_fill_form(page, frame.as_ptr(), url.as_ptr(), json.as_ptr()) }
}

/// Reports an EME error or a failure of the native player, on the main thread.
pub fn set_media_failure(handler: impl Fn(PageId, String, String, String, bool) + 'static) {
    type Handler = Box<dyn Fn(PageId, String, String, String, bool)>;
    thread_local! { static HANDLER: std::cell::OnceCell<Handler> = const { std::cell::OnceCell::new() }; }
    extern "C" fn report(page: PageId, url: *const c_char, system: *const c_char, reason: *const c_char, native: bool) {
        HANDLER.with(|slot| {
            if let Some(handler) = slot.get() {
                handler(page, text(url), text(system), text(reason), native);
            }
        });
    }
    HANDLER.with(|slot| {
        slot.set(Box::new(handler)).ok();
    });
    // SAFETY: the function lives for the process. All strings are copied before it returns.
    unsafe { oa_chrome_set_media_failure(report) }
}

/// Takes the links a Shift-click opens, which go to Peek over the page's window unless the person turned Peek off: the
/// page does not open them itself then. Set once; it lives for the process.
pub fn set_peek_link(handler: impl Fn(PageId, &str) + 'static) {
    extern "C" fn trampoline(context: *mut c_void, page: PageId, url: *const c_char) {
        // SAFETY: the box `set_peek_link` leaked for the process.
        let handler = unsafe { &*context.cast::<Box<dyn Fn(PageId, &str)>>() };
        handler(page, &text(url));
    }
    let handler: Box<Box<dyn Fn(PageId, &str)>> = Box::new(Box::new(handler));
    // SAFETY: the box lives for the process; the shim calls it on the main thread.
    unsafe { oa_chrome_set_peek_link(trampoline, Box::into_raw(handler).cast()) }
}

/// Decides, as a link is clicked in a page, whether it opens in Peek instead (its page's address and the link's): the
/// link then goes to [`set_peek_link`]'s handler and Chrome cancels the navigation. Set once; it lives for the process.
pub fn set_peeks_link(decide: impl Fn(PageId, &str, &str) -> bool + 'static) {
    extern "C" fn trampoline(context: *mut c_void, page: PageId, from: *const c_char, url: *const c_char) -> bool {
        // SAFETY: the box `set_peeks_link` leaked for the process.
        let decide = unsafe { &*context.cast::<Box<dyn Fn(PageId, &str, &str) -> bool>>() };
        decide(page, &text(from), &text(url))
    }
    let decide: Box<Box<dyn Fn(PageId, &str, &str) -> bool>> = Box::new(Box::new(decide));
    // SAFETY: the box lives for the process; the shim calls it on the main thread.
    unsafe { oa_chrome_set_peeks_link(trampoline, Box::into_raw(decide).cast()) }
}

/// The shell's layout of a page's context menu and its own items' commands.
struct ContextMenu {
    items: Box<dyn Fn(PageId, &str, &str) -> Option<String>>,
    command: Box<dyn Fn(PageId, &str)>,
}

/// Lays out every page's context menu, as the Mac app lays out its tabs' menus: `items` takes the page, what is
/// under the pointer and Chrome's own items (both JSON, `BrowserChromeEngine.h`'s
/// `chromePage:contextMenuItemsForContext:chromeItems:`) and answers the items as JSON, or None for Chrome's own
/// menu; `command` takes the page and one of the shell's own items once it is chosen. Set once; it lives for the
/// process.
pub fn set_context_menu(
    items: impl Fn(PageId, &str, &str) -> Option<String> + 'static,
    command: impl Fn(PageId, &str) + 'static,
) {
    extern "C" fn items_trampoline(
        context: *mut c_void,
        page: PageId,
        menu_context: *const c_char,
        chrome_items: *const c_char,
    ) -> *mut c_char {
        // SAFETY: the box `set_context_menu` leaked for the process.
        let menu = unsafe { &*context.cast::<ContextMenu>() };
        (menu.items)(page, &text(menu_context), &text(chrome_items))
            .and_then(|answer| CString::new(answer).ok())
            .map_or(std::ptr::null_mut(), CString::into_raw)
    }
    extern "C" fn free_items(items: *mut c_char) {
        if !items.is_null() {
            // SAFETY: a string `items_trampoline` handed out with `CString::into_raw`.
            drop(unsafe { CString::from_raw(items) });
        }
    }
    extern "C" fn command_trampoline(context: *mut c_void, page: PageId, command: *const c_char) {
        // SAFETY: the box `set_context_menu` leaked for the process.
        let menu = unsafe { &*context.cast::<ContextMenu>() };
        (menu.command)(page, &text(command));
    }
    let menu = Box::new(ContextMenu { items: Box::new(items), command: Box::new(command) });
    // SAFETY: the box lives for the process; the shim calls it on the main thread.
    unsafe { oa_chrome_set_context_menu(items_trampoline, free_items, command_trampoline, Box::into_raw(menu).cast()) }
}

/// The person's first language in that language ("English", "Deutsch"), for the context menu's Translate item.
pub fn translate_language_name() -> String {
    // SAFETY: the shim answers a string it keeps until the next call, on the main thread.
    text(unsafe { oa_chrome_translate_language_name() })
}

/// Takes the address a web sign-in ends at (`openarc-auth://callback?…`), or a shared page's Add to OpenArc link
/// (`openarc://share/<id>`), and the page that went there: Chrome cancels the navigation. Set once; it lives for the
/// process.
pub fn set_sign_in_callback(handler: impl Fn(PageId, &str) + 'static) {
    extern "C" fn trampoline(context: *mut c_void, page: PageId, url: *const c_char) {
        // SAFETY: the box `set_sign_in_callback` leaked for the process.
        let handler = unsafe { &*context.cast::<Box<dyn Fn(PageId, &str)>>() };
        handler(page, &text(url));
    }
    let handler: Box<Box<dyn Fn(PageId, &str)>> = Box::new(Box::new(handler));
    // SAFETY: the box lives for the process; the shim calls it on the main thread.
    unsafe { oa_chrome_set_sign_in_callback(trampoline, Box::into_raw(handler).cast()) }
}

type SchemePageAnswer = extern "C" fn(*mut c_void, c_int, *const c_char);

/// What a Ladybird page shows at an `openarc://` address the shell serves.
pub enum SchemePage {
    /// The page's status and HTML.
    Html(u16, String),
    /// The shell took the address itself (the passwords page's Open Settings): the navigation stops.
    Taken,
}

/// Sets the pages Ladybird's tabs show at `openarc://` addresses other than a shared page's (which goes to
/// [`set_sign_in_callback`]) and those Ladybird keeps itself (its settings), as the Mac app's `ladybirdPageHTML`
/// gives them. Called on the main thread as a page loads; set once, it lives for the process.
pub fn set_ladybird_scheme_pages(provider: impl Fn(&str) -> SchemePage + 'static) {
    extern "C" fn trampoline(context: *mut c_void, url: *const c_char, answer: SchemePageAnswer, slot: *mut c_void) {
        // SAFETY: the box `set_ladybird_scheme_pages` leaked for the process.
        let provider = unsafe { &*context.cast::<Box<dyn Fn(&str) -> SchemePage>>() };
        if let SchemePage::Html(status, html) = provider(&text(url)) {
            let html = CString::new(html.replace('\0', "")).unwrap_or_default();
            answer(slot, c_int::from(status), html.as_ptr());
        }
    }
    let provider: Box<Box<dyn Fn(&str) -> SchemePage>> = Box::new(Box::new(provider));
    // SAFETY: the box lives for the process; the shim calls it on the main thread.
    unsafe { oa_chrome_set_ladybird_scheme_pages(trampoline, Box::into_raw(provider).cast()) }
}

/// Sets the pages the Chrome engine's tabs show at `openarc://` addresses, by host (an Easel's or a note's empty
/// page), as the Mac app's `BrowserChromeEngineMain.mm` gives them; a shared page's address goes to
/// [`set_sign_in_callback`]. Set before [`run`]; the engine may ask off the main thread.
pub fn set_scheme_pages(provider: impl Fn(&str) -> SchemePage + Send + Sync + 'static) {
    extern "C" fn trampoline(context: *mut c_void, host: *const c_char, answer: SchemePageAnswer, slot: *mut c_void) {
        // SAFETY: the box `set_scheme_pages` leaked for the process.
        let provider = unsafe { &*context.cast::<Box<dyn Fn(&str) -> SchemePage + Send + Sync>>() };
        if let SchemePage::Html(status, html) = provider(&text(host)) {
            let html = CString::new(html.replace('\0', "")).unwrap_or_default();
            answer(slot, c_int::from(status), html.as_ptr());
        }
    }
    let provider: Box<Box<dyn Fn(&str) -> SchemePage + Send + Sync>> = Box::new(Box::new(provider));
    // SAFETY: the box lives for the process; the provider is safe to call from any thread.
    unsafe { oa_chrome_set_scheme_pages(trampoline, Box::into_raw(provider).cast()) }
}

/// Makes a page for a tab inside `parent`, an NSView it fills.
///
/// # Safety
///
/// `parent` must be a live NSView.
pub unsafe fn create_page(parent: *mut c_void, url: &str, hidden: bool, profile_path: Option<&str>) -> Option<PageId> {
    let url = CString::new(url).unwrap_or_default();
    let profile = profile_path.map(|path| CString::new(path).unwrap_or_default());
    // SAFETY: the caller vouches for `parent`; the strings live through the call.
    let page = unsafe {
        oa_chrome_page_create_in_profile(
            parent,
            url.as_ptr(),
            hidden,
            profile.as_ref().map_or(std::ptr::null(), |path| path.as_ptr()),
        )
    };
    (page != 0).then_some(page)
}

/// Makes a page that keeps no data, for an incognito window, inside `parent`, an NSView it fills.
///
/// # Safety
///
/// `parent` must be a live NSView.
pub unsafe fn create_ephemeral_page(parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
    let url = CString::new(url).unwrap_or_default();
    // SAFETY: the caller vouches for `parent`; the string lives through the call.
    let page = unsafe { oa_chrome_page_create_ephemeral(parent, url.as_ptr(), hidden) };
    (page != 0).then_some(page)
}

/// Puts a page Chrome opened into `parent`.
///
/// # Safety
///
/// `parent` must be a live NSView.
pub unsafe fn attach_page(page: PageId, parent: *mut c_void) -> bool {
    // SAFETY: the caller vouches for `parent`.
    unsafe { oa_chrome_page_attach(page, parent) }
}

pub fn load_url(page: PageId, url: &str) {
    let url = CString::new(url).unwrap_or_default();
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_load(page, url.as_ptr()) }
}

/// 0 back, 1 forward, 2 reload, 3 stop.
pub fn command(page: PageId, command: i32) {
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_command(page, command) }
}

pub fn set_hidden(page: PageId, hidden: bool) {
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_set_hidden(page, hidden) }
}

pub fn set_focus(page: PageId, focus: bool) {
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_set_focus(page, focus) }
}

pub fn close(page: PageId) {
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_close(page) }
}

/// Closes the page as Chrome closes a tab: its `beforeunload` may ask, then its `pagehide` and `unload` run, and
/// [`PageEvent::Closed`] follows, or [`PageEvent::CloseKept`] when the person stays. False, and nothing happened, for a
/// page with none of them.
pub fn close_asking(page: PageId) -> bool {
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_close_asking(page) }
}

/// Closes every page and asks Chrome to quit; [`run`] returns once it has.
/// Finds `text` in the page, forward or back; `find_next` moves to the next match of the same text.
pub fn find(page: PageId, text: &str, forward: bool, find_next: bool) {
    let text = CString::new(text).unwrap_or_default();
    // SAFETY: an id the layer made, or one it ignores.
    unsafe { oa_chrome_page_find(page, text.as_ptr(), forward, false, find_next) }
}

/// Silences the page's sound, or lets it play again.
/// Takes a string the framework made, freeing it.
fn framework_text(value: *mut c_char) -> Option<String> {
    if value.is_null() {
        return None;
    }
    let text = text(value);
    // SAFETY: the framework made it and frees it.
    unsafe { oa_chrome_free_string(value) };
    Some(text)
}

/// Imports a batch into the named regular profile, or the window profile for `None`.
pub fn import_cookies(profile_path: Option<&str>, cookies: &str) -> usize {
    let path = match profile_path {
        None => None,
        Some(path) => {
            if !std::path::Path::new(path).is_absolute() {
                return 0;
            }
            let Ok(path) = CString::new(path) else { return 0 };
            Some(path)
        }
    };
    let Ok(batch) = CString::new(cookies) else { return 0 };
    // SAFETY: both strings live through the synchronous call. Only an explicit None passes a null profile.
    unsafe { oa_chrome_import_cookies(path.as_ref().map_or(std::ptr::null(), |p| p.as_ptr()), batch.as_ptr()) }
}

/// The profile's extensions, as the framework lists them for the Mac app: a JSON array.
pub fn installed_extensions(profile_path: &str) -> Option<String> {
    let path = CString::new(profile_path).ok()?;
    // SAFETY: a valid C string; the answer is the framework's to free.
    framework_text(unsafe { oa_chrome_installed_extensions(path.as_ptr()) })
}

/// Runs an extension's toolbar action: what it did, as JSON.
pub fn run_extension_action(profile_path: &str, extension_id: &str) -> Option<String> {
    let (path, id) = (CString::new(profile_path).ok()?, CString::new(extension_id).ok()?);
    // SAFETY: valid C strings; the answer is the framework's to free.
    framework_text(unsafe { oa_chrome_run_extension_action(path.as_ptr(), id.as_ptr()) })
}

/// Runs one of an extension's named commands, as its shortcut does: whether it ran.
pub fn run_extension_command(profile_path: &str, extension_id: &str, command: &str) -> bool {
    let (Ok(path), Ok(id), Ok(command)) =
        (CString::new(profile_path), CString::new(extension_id), CString::new(command))
    else {
        return false;
    };
    // SAFETY: valid C strings.
    unsafe { oa_chrome_run_extension_command(path.as_ptr(), id.as_ptr(), command.as_ptr()) }
}

/// Remove from OpenArc: whether the extension went.
pub fn remove_extension(profile_path: &str, extension_id: &str) -> bool {
    let (Ok(path), Ok(id)) = (CString::new(profile_path), CString::new(extension_id)) else { return false };
    // SAFETY: valid C strings.
    unsafe { oa_chrome_remove_extension(path.as_ptr(), id.as_ptr()) }
}

/// Turns the extension on or off: whether it did.
pub fn set_extension_enabled(profile_path: &str, extension_id: &str, enabled: bool) -> bool {
    let (Ok(path), Ok(id)) = (CString::new(profile_path), CString::new(extension_id)) else { return false };
    // SAFETY: valid C strings.
    unsafe { oa_chrome_set_extension_enabled(path.as_ptr(), id.as_ptr(), enabled) }
}

/// Runs `script` in the page's main frame; `done` gets its value as text, `None` for none or an error.
pub fn evaluate(page: PageId, script: &str, done: impl FnOnce(Option<String>) + 'static) {
    extern "C" fn finish(context: *mut c_void, value: *const c_char) {
        // SAFETY: the box `evaluate` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<String>)>>()) };
        done((!value.is_null()).then(|| text(value)));
    }
    let script = CString::new(script).unwrap_or_default();
    let done: Box<Box<dyn FnOnce(Option<String>)>> = Box::new(Box::new(done));
    // SAFETY: the script lives through the call, which copies it; the box comes back once through `finish`.
    unsafe { oa_chrome_page_evaluate(page, script.as_ptr(), finish, Box::into_raw(done).cast()) }
}

/// Chromium's renderer process for the page; `None` without one.
pub fn renderer_process_id(page: PageId) -> Option<u32> {
    // SAFETY: an id the layer made, or one it answers with nothing.
    let pid = unsafe { oa_chrome_page_renderer_process_id(page) };
    u32::try_from(pid).ok().filter(|pid| *pid > 0)
}

/// The whole page at most `pixel_width` pixels wide as PNG data, scaled while the engine copies it; `None` without
/// a page or a picture.
pub fn capture_preview(page: PageId, pixel_width: f64, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    extern "C" fn finish(context: *mut c_void, bytes: *const u8, length: usize) {
        // SAFETY: the box `capture_preview` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<Vec<u8>>)>>()) };
        // SAFETY: the layer passes `length` bytes that live for the call.
        done((!bytes.is_null() && length > 0).then(|| unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec()));
    }
    let done: Box<Box<dyn FnOnce(Option<Vec<u8>>)>> = Box::new(Box::new(done));
    // SAFETY: an id the layer made, or one it answers with nothing; the box comes back once through `finish`.
    unsafe { oa_chrome_page_capture_preview(page, pixel_width, finish, Box::into_raw(done).cast()) }
}

/// An image of the page at its own size as PNG data, fetched with the page's profile (Capture Image in the page's
/// menu). `done` gets `None` without a page or a picture.
pub fn download_image(page: PageId, url: &str, done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    extern "C" fn finish(context: *mut c_void, bytes: *const u8, length: usize) {
        // SAFETY: the box `download_image` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<Vec<u8>>)>>()) };
        // SAFETY: the layer passes `length` bytes that live for the call.
        done((!bytes.is_null() && length > 0).then(|| unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec()));
    }
    let done: Box<Box<dyn FnOnce(Option<Vec<u8>>)>> = Box::new(Box::new(done));
    let url = CString::new(url).unwrap_or_default();
    // SAFETY: an id the layer made, or one it answers with nothing; the box comes back once through `finish`.
    unsafe { oa_chrome_page_download_image(page, url.as_ptr(), finish, Box::into_raw(done).cast()) }
}

/// A part of the page as shown, at full size, as PNG data: `fraction` is x, y, width and height as fractions of the
/// page's view, y downward (Capture Area). `done` gets `None` without a page or a picture.
pub fn capture_region(page: PageId, fraction: [f64; 4], done: impl FnOnce(Option<Vec<u8>>) + 'static) {
    extern "C" fn finish(context: *mut c_void, bytes: *const u8, length: usize) {
        // SAFETY: the box `capture_region` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<Vec<u8>>)>>()) };
        // SAFETY: the layer passes `length` bytes that live for the call.
        done((!bytes.is_null() && length > 0).then(|| unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec()));
    }
    let done: Box<Box<dyn FnOnce(Option<Vec<u8>>)>> = Box::new(Box::new(done));
    let [x, y, width, height] = fraction;
    // SAFETY: an id the layer made, or one it answers with nothing; the box comes back once through `finish`.
    unsafe { oa_chrome_page_capture_region(page, x, y, width, height, finish, Box::into_raw(done).cast()) }
}

type RequestFilterFunction =
    extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char, i64, *const c_char) -> bool;

/// Whether a page's request should not load: from its address, the asking frame's address (`None` off the web), the
/// page's address and its resource type as CEF's `cef_resource_type_t` numbers it.
type RequestFilter = dyn Fn(&str, Option<&str>, &str, i64, Option<&str>) -> bool + Send + Sync;

/// Sets the built-in blocker every page's requests go past, as the Mac app's; call it before [`run`]. The engine may
/// ask from any thread. An engine built before the blocker blocks nothing.
pub fn set_request_filter(
    filter: impl Fn(&str, Option<&str>, &str, i64, Option<&str>) -> bool + Send + Sync + 'static,
) {
    extern "C" fn trampoline(
        context: *mut c_void,
        url: *const c_char,
        source_url: *const c_char,
        document_url: *const c_char,
        resource_type: i64,
        profile: *const c_char,
    ) -> bool {
        // SAFETY: the box `set_request_filter` leaked for the process.
        let filter = unsafe { &*context.cast::<Box<RequestFilter>>() };
        let source = (!source_url.is_null()).then(|| text(source_url));
        let profile = (!profile.is_null()).then(|| text(profile));
        filter(&text(url), source.as_deref(), &text(document_url), resource_type, profile.as_deref())
    }
    let filter: Box<Box<RequestFilter>> = Box::new(Box::new(filter));
    // SAFETY: the box lives for the rest of the process.
    unsafe { oa_chrome_set_request_filter(trampoline, Box::into_raw(filter).cast()) }
}

pub fn set_muted(page: PageId, muted: bool) {
    // SAFETY: an id the layer made, or one it ignores.
    unsafe { oa_chrome_page_set_muted(page, muted) }
}

/// Translates the page in place with Chrome's translate agent: 0 when it can't, 1 when it started, 2 when the page is
/// already in `language`.
pub fn translate(page: PageId, language: &str) -> i32 {
    let Ok(language) = CString::new(language) else { return 0 };
    // SAFETY: the string lives through the call; an unknown page answers 0.
    unsafe { oa_chrome_page_translate(page, language.as_ptr()) }
}

pub fn revert_translation(page: PageId) {
    // SAFETY: an id the layer made, or one it ignores.
    unsafe { oa_chrome_page_revert_translation(page) }
}

/// 0: not translated, 1: translating, 2: translated.
pub fn translation_state(page: PageId) -> i32 {
    // SAFETY: an id the layer made, or one it answers 0 for.
    unsafe { oa_chrome_page_translation_state(page) }
}

/// A media control for the page's Media Session: "play", "pause", "previoustrack" or "nexttrack".
pub fn control_media(page: PageId, action: &str) {
    let action = CString::new(action).unwrap_or_default();
    // SAFETY: an id the layer made, or one it ignores; the string lives through the call.
    unsafe { oa_chrome_page_control_media(page, action.as_ptr()) }
}

/// The volume of the page's audio and video elements, from 0 to 1.
pub fn set_media_volume(page: PageId, volume: f64) {
    // SAFETY: an id the layer made, or one it ignores.
    unsafe { oa_chrome_page_set_media_volume(page, volume) }
}

/// Puts the page's playing video in Picture in Picture, or takes it out.
pub fn set_picture_in_picture(page: PageId, active: bool) {
    // SAFETY: an id the layer made, or one it ignores.
    unsafe { oa_chrome_page_set_picture_in_picture(page, active) }
}

/// The user's Picture in Picture command, including for a paused video.
pub fn toggle_picture_in_picture(page: PageId) {
    // SAFETY: an id the layer made, or one it ignores.
    unsafe { oa_chrome_page_toggle_picture_in_picture(page) }
}

/// Whether pages' getDisplayMedia() comes to the shell's picker ([`PageEvent::DisplayMediaRequested`]); on the Mac
/// the layer always asks.
pub fn has_display_share() -> bool {
    true
}

/// Answers [`PageEvent::DisplayMediaRequested`]: `tab` shares that page as a tab; otherwise `media_id` names a
/// screen or a window as Chromium's DesktopMediaID writes it (`screen:<display>:0`), and none refuses.
pub fn display_media_answer(request: u64, media_id: Option<&str>, tab: Option<PageId>) {
    let media_id = media_id.and_then(|id| CString::new(id).ok());
    // SAFETY: the string lives through the call; on the main thread.
    unsafe {
        oa_chrome_display_media_answer(
            request,
            media_id.as_ref().map_or(std::ptr::null(), |id| id.as_ptr()),
            tab.unwrap_or(0),
        )
    }
}

/// Shares `tab` in place of the tab `page` shares now; false when it shares none, or `tab` is that tab or `page`.
pub fn share_tab_instead(page: PageId, tab: PageId) -> bool {
    // SAFETY: ids the layer made, or ones it ignores; on the main thread.
    unsafe { oa_chrome_page_share_tab_instead(page, tab) }
}

/// Takes the page out of fullscreen ([`PageEvent::FullscreenChanged`]) when it is in.
pub fn exit_fullscreen(page: PageId) {
    // SAFETY: an id the layer made, or one it ignores.
    unsafe { oa_chrome_page_exit_fullscreen(page) }
}

/// Answers [`PageEvent::PermissionRequested`]: allow, block, or `None` to close the prompt unanswered.
pub fn answer_permission(prompt: u64, allowed: Option<bool>) {
    // SAFETY: a prompt id the layer reported, or one it ignores.
    unsafe { oa_chrome_permission_answer(prompt, allowed.map_or(-1, c_int::from)) }
}

/// Cancels a download [`PageEvent::DownloadUpdated`] reported.
pub fn cancel_download(id: u32) {
    // SAFETY: an id the layer reported, or one it ignores.
    unsafe { oa_chrome_download_cancel(id) }
}

/// Lets a download reported with [`crate::Download::insecure`] or [`crate::Download::harmful`] finish.
pub fn accept_insecure_download(id: u32) {
    // SAFETY: an id the layer reported, or one it ignores.
    unsafe { oa_chrome_download_accept_insecure(id) }
}

/// Fills a saved sign-in into the frame [`PageEvent::PasswordFormFound`] named, only while its address still starts
/// with `url_prefix`.
pub fn fill_password(page: PageId, frame: &str, url_prefix: &str, username: &str, password: &str) {
    let [frame, url_prefix, username, password] =
        [frame, url_prefix, username, password].map(|value| CString::new(value).unwrap_or_default());
    // SAFETY: NUL-terminated strings that live for the call; an id the layer made, or one it ignores.
    unsafe {
        oa_chrome_page_fill_password(page, frame.as_ptr(), url_prefix.as_ptr(), username.as_ptr(), password.as_ptr())
    }
}

pub fn stop_finding(page: PageId) {
    // SAFETY: as for `find`.
    unsafe { oa_chrome_page_stop_finding(page, false) }
}

pub fn quit() {
    // SAFETY: on the main thread.
    unsafe { oa_chrome_quit() }
}

/// Runs a DevTools protocol method on the page with `params` (JSON); `done` gets the result's JSON, `None` on
/// failure.
pub fn devtools(page: PageId, method: &str, params: &str, done: impl FnOnce(Option<String>) + 'static) {
    extern "C" fn finish(context: *mut c_void, value: *const c_char) {
        // SAFETY: the box `devtools` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<String>)>>()) };
        done((!value.is_null()).then(|| text(value)));
    }
    let (method, params) = (CString::new(method).unwrap_or_default(), CString::new(params).unwrap_or_default());
    let done: Box<Box<dyn FnOnce(Option<String>)>> = Box::new(Box::new(done));
    // SAFETY: the strings live through the call, which copies them; the box comes back once through `finish`.
    unsafe { oa_chrome_page_devtools(page, method.as_ptr(), params.as_ptr(), finish, Box::into_raw(done).cast()) }
}

/// The page profile's content setting `kind` for the site of `url` (empty: the profile's default), numbered as
/// Chromium's `ContentSetting`; `None` when the engine can't say.
pub fn content_setting(page: PageId, url: &str, kind: &str) -> Option<i32> {
    let (url, kind) = (CString::new(url).ok()?, CString::new(kind).ok()?);
    // SAFETY: valid C strings; an unknown page answers -1.
    let value = unsafe { oa_chrome_page_content_setting(page, url.as_ptr(), kind.as_ptr()) };
    (value >= 0).then_some(value)
}

/// Sets the page profile's content setting `kind` for the site of `url`; 0 is the profile's default.
pub fn set_content_setting(page: PageId, url: &str, kind: &str, value: i32) {
    let (Ok(url), Ok(kind)) = (CString::new(url), CString::new(kind)) else { return };
    // SAFETY: valid C strings; an unknown page is ignored.
    unsafe { oa_chrome_page_set_content_setting(page, url.as_ptr(), kind.as_ptr(), value) }
}

/// Reloads the page past its cache.
pub fn reload_ignoring_cache(page: PageId) {
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_reload_ignoring_cache(page) }
}

/// The page's zoom level: 0 is 100 %, each step of 1 a factor of 1.2; the engine keeps it per site.
pub fn zoom_level(page: PageId) -> f64 {
    // SAFETY: an unknown page answers 0.
    unsafe { oa_chrome_page_zoom_level(page) }
}

pub fn set_zoom_level(page: PageId, level: f64) {
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_set_zoom_level(page, level) }
}

/// Prints the page through the engine's print preview.
pub fn print(page: PageId) {
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_print(page) }
}

/// Shows the engine's Cast dialog over the page, which lists and searches for devices to play it on.
pub fn cast(page: PageId) {
    // SAFETY: an unknown page is ignored.
    unsafe { oa_chrome_page_cast(page) }
}

/// Shows the page's Developer Tools on `panel` ("console", "network", "inspect"); `None` opens or closes them.
pub fn show_devtools(page: PageId, panel: Option<&str>) {
    let panel = panel.and_then(|panel| CString::new(panel).ok());
    // SAFETY: the string lives through the call; an unknown page is ignored.
    unsafe { oa_chrome_page_show_devtools(page, panel.as_ref().map_or(std::ptr::null(), |panel| panel.as_ptr())) }
}

/// Sends a text action such as `copyToFindPboard:` to Chrome's view of the page; whether a view took it.
pub fn send_action(page: PageId, selector: &str) -> bool {
    let Ok(selector) = CString::new(selector) else { return false };
    // SAFETY: the string lives through the call; an unknown page answers false.
    unsafe { oa_chrome_page_send_action(page, selector.as_ptr()) }
}

/// Saves the page to `path` through Chrome's own Save Page: `format` 0 is the complete page, 1 a single file, 2 HTML
/// only; whether it started.
pub fn save_page(page: PageId, path: &str, format: i32) -> bool {
    let Ok(path) = CString::new(path) else { return false };
    // SAFETY: the string lives through the call; an unknown page answers false.
    unsafe { oa_chrome_page_save(page, path.as_ptr(), format) }
}

/// The page's certificate chain, leaf first, as DER.
pub fn certificate_chain(page: PageId) -> Vec<Vec<u8>> {
    extern "C" fn add(list: *mut c_void, bytes: *const u8, length: usize) {
        // SAFETY: the vector `certificate_chain` passed, for the call's length; the layer's bytes live for the call.
        let list = unsafe { &mut *list.cast::<Vec<Vec<u8>>>() };
        if !bytes.is_null() {
            list.push(unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec());
        }
    }
    let mut list: Vec<Vec<u8>> = Vec::new();
    // SAFETY: `list` outlives the call, which hands it back to `add` synchronously.
    unsafe { oa_chrome_page_certificate_chain(page, add, (&mut list as *mut Vec<Vec<u8>>).cast()) };
    list
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_and_security_slots_match_the_mac_shim() {
        use std::mem::offset_of;

        let word = size_of::<*mut c_void>();
        assert_eq!(offset_of!(Callbacks, key_offered), 25 * word);
        assert_eq!(offset_of!(Callbacks, security_changed), 26 * word);
        assert_eq!(offset_of!(Callbacks, action_popup), 27 * word);
        assert_eq!(offset_of!(Callbacks, extension_panel), 28 * word);
    }
}
