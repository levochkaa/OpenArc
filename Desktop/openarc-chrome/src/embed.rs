//! Windows and Linux: Chrome owns the process. Started with `--openarc-shell=<this library>`, OpenArc's layer in
//! Chrome loads the shell once the browser has started and hands it the page table of
//! `Chromium/engine/openarc/openarc_embed.h`, mirrored here. Every function runs on Chrome's UI thread.

use std::{
    cell::RefCell,
    ffi::{CStr, CString, c_char, c_int, c_void},
    rc::Rc,
    sync::OnceLock,
};

use crate::{Download, DownloadState, Notification, PageEvent, PageId, embed_version::member_available};

/// `OA_CHROME_EMBED_VERSION` this side speaks; newer engines run it too (`embed_version`).
pub use crate::embed_version::VERSION;

/// OA_CHROME_SHELL_V14. The engine checks for this export before handing the shell
/// any slots past v12. Keep it when appending future versions.
#[unsafe(no_mangle)]
pub extern "C" fn openarc_shell_embed_v14() {}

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
    media_changed: extern "C" fn(*mut c_void, PageId, bool, bool, bool, bool, *const c_char),
    picture_in_picture_changed: extern "C" fn(*mut c_void, PageId, bool),
    capture_changed: extern "C" fn(*mut c_void, PageId, bool, bool),
    render_process_gone: extern "C" fn(*mut c_void, PageId, c_int),
    fullscreen_changed: extern "C" fn(*mut c_void, PageId, bool),
    status_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    hands_over: extern "C" fn(*mut c_void, PageId, *const c_char, bool) -> bool,
    opens_elsewhere: extern "C" fn(*mut c_void, PageId, *const c_char, c_int, bool) -> bool,
    document_scripts: DocumentScripts,
    context_menu: extern "C" fn(*mut c_void, PageId, *const c_char),
    modifier_released: extern "C" fn(*mut c_void, PageId, u32),
    page_dialog: extern "C" fn(*mut c_void, PageId, u64, c_int, *const c_char, *const c_char, *const c_char),
    page_dialog_closed: extern "C" fn(*mut c_void, PageId, u64),
}

type FolderReply = extern "C" fn(*mut c_void, *const c_char);
type FolderResolver = fn(&str) -> std::path::PathBuf;

/// Version 11's events and later ones, which the engine copies up to `size`.
#[repr(C)]
struct MoreEvents {
    size: usize,
    context: *mut c_void,
    page_activate: extern "C" fn(*mut c_void, PageId),
    notification_shown: NotificationShown,
    notification_closed: extern "C" fn(*mut c_void, u64),
    /// Added after version 11; an engine whose table ends before it leaves it out.
    devtools_will_show: extern "C" fn(*mut c_void, PageId, u64),
    picture_in_picture_state: extern "C" fn(*mut c_void, u64, *const RawPipState),
    /// Version 14. Never offer these slots to an experimental v13 engine.
    security_changed: extern "C" fn(*mut c_void, PageId, *const c_char, c_int),
    // An engine without per-source results should show Chromium's own picker.
    display_media_requested: Option<extern "C" fn(*mut c_void, PageId, u64, *const c_char)>,
    tab_share_changed: extern "C" fn(*mut c_void, PageId, PageId),
    download_directory: extern "C" fn(*const c_char, *mut c_void, FolderReply),
    display_media_sources: extern "C" fn(*mut c_void, PageId, u64, *const c_char, *const c_char),
    extension_panel: extern "C" fn(*mut c_void, PageId, *const c_char, bool, bool),
}

/// Version 12's `oa_chrome_pip_state`.
#[repr(C)]
struct RawPipState {
    visible: bool,
    closed: bool,
    playing: bool,
    ended: bool,
    play_pause: bool,
    playback_controls: bool,
    live: bool,
    muted: bool,
    mute_control: bool,
    previous_track: bool,
    next_track: bool,
    skip_ad: bool,
    microphone: bool,
    microphone_muted: bool,
    camera: bool,
    camera_on: bool,
    hang_up: bool,
    title_required: bool,
    prompt_shown: bool,
    has_volume: bool,
    position: f64,
    duration: f64,
    rate: f64,
    volume: f64,
    natural_width: f64,
    natural_height: f64,
    source_title: *const c_char,
    native_window: u64,
}

/// What a Picture in Picture window plays and offers, as the engine reports it (the Mac's `openarc_native::pip::State`
/// with the window's own handle).
#[derive(Clone, Debug, Default, PartialEq)]
pub struct PipState {
    pub visible: bool,
    pub closed: bool,
    pub playing: bool,
    pub ended: bool,
    pub play_pause: bool,
    pub playback_controls: bool,
    pub live: bool,
    pub muted: bool,
    pub mute_control: bool,
    pub previous_track: bool,
    pub next_track: bool,
    pub skip_ad: bool,
    pub microphone: bool,
    pub microphone_muted: bool,
    pub camera: bool,
    pub camera_on: bool,
    pub hang_up: bool,
    /// The site's address stays on screen until the window has been used.
    pub title_required: bool,
    /// The engine's own prompt is in the window and takes the clicks.
    pub prompt_shown: bool,
    pub position: f64,
    pub duration: f64,
    pub rate: f64,
    /// From 0 to 1, or none while unknown.
    pub volume: Option<f64>,
    /// Seconds between the engine taking `position` and the state reaching the shell.
    pub position_age: f64,
    pub natural_size: (f64, f64),
    pub source_title: String,
    /// The video window's HWND (Windows) or X11 window (Linux); 0 once closed.
    pub native_window: u64,
}

type NotificationShown = extern "C" fn(
    *mut c_void,
    u64,
    PageId,
    *const c_char,
    *const c_char,
    *const c_char,
    *const u8,
    usize,
    *const c_char,
    bool,
);

type AddScript = extern "C" fn(*mut c_void, *const c_char);
type DocumentScripts = extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char, bool, AddScript, *mut c_void);
type Evaluated = extern "C" fn(*mut c_void, *const c_char);
type RequestFilterFunction = extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char, i64) -> bool;
type ProfileRequestFilterFunction =
    extern "C" fn(*mut c_void, *const c_char, *const c_char, *const c_char, i64, *const c_char) -> bool;

type DownloadUpdated =
    extern "C" fn(*mut c_void, PageId, u32, *const c_char, *const c_char, *const c_char, i64, i64, i64, c_int);

type FrameCallback = extern "C" fn(*mut c_void, *const u8, i32, i32, i32);
type SendInput = extern "C" fn(PageId, i32, f32, f32, f32, f32, i32, i32, i32, i32, *const c_char);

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
    page_renderer_process_id: extern "C" fn(PageId) -> i64,
    page_exit_fullscreen: extern "C" fn(PageId),
    page_control_media: extern "C" fn(PageId, *const c_char),
    page_set_media_volume: extern "C" fn(PageId, f64),
    page_set_picture_in_picture: extern "C" fn(PageId, bool),
    page_evaluate: extern "C" fn(PageId, *const c_char, Evaluated, *mut c_void),
    page_context_command: extern "C" fn(PageId, *const c_char, *const c_char, c_int, c_int),
    page_save: extern "C" fn(PageId, *const c_char, c_int) -> bool,
    page_zoom_level: extern "C" fn(PageId) -> f64,
    page_set_zoom_level: extern "C" fn(PageId, f64),
    page_content_setting: extern "C" fn(PageId, *const c_char, *const c_char) -> c_int,
    page_set_content_setting: extern "C" fn(PageId, *const c_char, *const c_char, c_int),
    page_dialog_answer: extern "C" fn(u64, bool, *const c_char),
    set_request_filter: extern "C" fn(Option<RequestFilterFunction>, *mut c_void),
    page_login_answer: extern "C" fn(u64, *const c_char, *const c_char),
    page_print: extern "C" fn(PageId),
    // Slots after v8 are null in our copy when the engine's table ends before them.
    page_devtools: Option<extern "C" fn(PageId, *const c_char, *const c_char, Evaluated, *mut c_void)>,
    page_create_in_profile:
        Option<extern "C" fn(u64, c_int, c_int, *const c_char, bool, *const c_char, bool) -> PageId>,
    set_more_events: Option<extern "C" fn(*const MoreEvents)>,
    notification_click: Option<extern "C" fn(u64, c_int)>,
    notification_close: Option<extern "C" fn(u64, bool)>,
    pip_command: Option<extern "C" fn(u64, *const c_char, f64)>,
    pip_frames: Option<extern "C" fn(u64, *mut f64, *mut f64) -> bool>,
    pip_set_frame: Option<extern "C" fn(u64, f64, f64, f64, f64)>,
    clear_reserved_keys: Option<extern "C" fn()>,
    display_media_answer: Option<extern "C" fn(u64, *const c_char, PageId)>,
    page_share_tab_instead: Option<extern "C" fn(PageId, PageId) -> bool>,
    extension_set_enabled: Option<extern "C" fn(*const c_char, *const c_char, bool) -> bool>,
    page_download_image:
        Option<extern "C" fn(PageId, *const c_char, extern "C" fn(*mut c_void, *const u8, usize), *mut c_void)>,
    set_profile_request_filter: Option<extern "C" fn(Option<ProfileRequestFilterFunction>, *mut c_void)>,
    page_frame: Option<extern "C" fn(PageId, FrameCallback, *mut c_void)>,
    page_input: Option<SendInput>,
    page_scale: Option<extern "C" fn(PageId, f32)>,
    set_clipboard_sink: Option<extern "C" fn(extern "C" fn(*const c_char))>,
    page_frame_serial: Option<extern "C" fn(PageId) -> u64>,
    page_set_occluded: Option<extern "C" fn(PageId, bool)>,
    page_set_frame: Option<extern "C" fn(PageId, c_int, c_int, c_int, c_int)>,
    download_accept_insecure: Option<extern "C" fn(u32)>,
}

static API: OnceLock<Api> = OnceLock::new();

fn api_size(version: u32) -> usize {
    use std::mem::offset_of;
    if member_available(version, 23) {
        size_of::<Api>()
    } else if member_available(version, 22) {
        offset_of!(Api, download_accept_insecure)
    } else if member_available(version, 21) {
        offset_of!(Api, page_set_frame)
    } else if member_available(version, 20) {
        offset_of!(Api, page_set_occluded)
    } else if member_available(version, 19) {
        offset_of!(Api, page_frame_serial)
    } else if member_available(version, 18) {
        offset_of!(Api, set_clipboard_sink)
    } else if member_available(version, 17) {
        offset_of!(Api, page_scale)
    } else if member_available(version, 16) {
        offset_of!(Api, page_frame)
    } else if member_available(version, 15) {
        offset_of!(Api, set_profile_request_filter)
    } else if member_available(version, 14) {
        offset_of!(Api, extension_set_enabled)
    } else if member_available(version, 12) {
        offset_of!(Api, clear_reserved_keys)
    } else if member_available(version, 11) {
        offset_of!(Api, pip_command)
    } else if member_available(version, 10) {
        offset_of!(Api, set_more_events)
    } else if member_available(version, 9) {
        offset_of!(Api, page_create_in_profile)
    } else {
        offset_of!(Api, page_devtools)
    }
}

fn more_events_size(version: u32) -> usize {
    use std::mem::offset_of;
    if member_available(version, 14) {
        size_of::<MoreEvents>()
    } else if member_available(version, 12) {
        offset_of!(MoreEvents, security_changed)
    } else if member_available(version, 11) {
        offset_of!(MoreEvents, picture_in_picture_state)
    } else {
        0
    }
}

fn api() -> &'static Api {
    API.get().expect("the Chrome engine's table is installed when the shell attaches")
}

/// Keeps the engine's table for the rest of the process. False for a table older than any this side reads; a newer
/// one is taken, and only the members this side knows are read from it (`embed_version`).
///
/// # Safety
///
/// `api` is the table the engine passed to the shell's attach entry, which lives for the process.
pub unsafe fn install(api: *const Api) -> bool {
    if api.is_null() {
        return false;
    }
    // SAFETY: the caller passes the engine's live table, which starts with its version.
    let version = unsafe { *api.cast::<u32>() };
    if !crate::embed_version::accepts(version) {
        return false;
    }
    // Never form a reference to a full Api over a shorter allocation. Copy only
    // the common prefix, even if the engine has one of the two v13 tails.
    let mut copy = std::mem::MaybeUninit::<Api>::zeroed();
    // SAFETY: the engine supplies all mandatory v8 functions and the prefix for
    // this version. All remaining fields are nullable C functions (zero = None).
    let table = unsafe {
        std::ptr::copy_nonoverlapping(api.cast::<u8>(), copy.as_mut_ptr().cast(), api_size(version));
        copy.assume_init()
    };
    API.set(table).is_ok()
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
        profile_path: None,
        page,
        id,
        file_name: text(file_name),
        url: text(url),
        path: text(path),
        received_bytes,
        total_bytes,
        bytes_per_second,
        state: DownloadState::from_raw(state),
        insecure: crate::insecure_download(state),
        harmful: crate::harmful_download(state),
    }));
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
extern "C" fn render_process_gone(context: *mut c_void, page: PageId, status: c_int) {
    sink(context)(PageEvent::RenderProcessGone { page, status });
}
extern "C" fn fullscreen_changed(context: *mut c_void, page: PageId, fullscreen: bool) {
    sink(context)(PageEvent::FullscreenChanged { page, fullscreen });
}
extern "C" fn status_changed(context: *mut c_void, page: PageId, url: *const c_char) {
    sink(context)(PageEvent::StatusChanged(page, text(url)));
}
extern "C" fn context_menu(context: *mut c_void, page: PageId, json: *const c_char) {
    sink(context)(PageEvent::ContextMenu(page, text(json)));
}
extern "C" fn modifier_released(context: *mut c_void, page: PageId, modifiers: u32) {
    sink(context)(PageEvent::ModifierReleased { page, modifiers });
}
extern "C" fn page_dialog(
    context: *mut c_void,
    page: PageId,
    dialog: u64,
    kind: c_int,
    origin: *const c_char,
    message: *const c_char,
    default_prompt: *const c_char,
) {
    sink(context)(PageEvent::DialogRequested {
        page,
        dialog,
        kind: crate::DialogKind::from_raw(kind),
        origin: text(origin),
        message: text(message),
        default_text: text(default_prompt),
    });
}
extern "C" fn page_dialog_closed(context: *mut c_void, page: PageId, dialog: u64) {
    sink(context)(PageEvent::DialogClosed { page, dialog });
}
extern "C" fn security_changed(context: *mut c_void, page: PageId, url: *const c_char, level: c_int) {
    sink(context)(PageEvent::SecurityChanged { page, url: text(url), level: (level >= 0).then_some(level) });
}
extern "C" fn page_activate(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::ActivateRequested(page));
}
#[allow(clippy::too_many_arguments)]
extern "C" fn notification_shown(
    context: *mut c_void,
    id: u64,
    page: PageId,
    origin: *const c_char,
    title: *const c_char,
    body: *const c_char,
    icon_png: *const u8,
    icon_png_size: usize,
    buttons: *const c_char,
    silent: bool,
) {
    let icon_png = if icon_png.is_null() || icon_png_size == 0 {
        Vec::new()
    } else {
        // SAFETY: the engine passes `icon_png_size` bytes that live for the call.
        unsafe { std::slice::from_raw_parts(icon_png, icon_png_size) }.to_vec()
    };
    let buttons = text(buttons).lines().map(str::to_owned).filter(|title| !title.is_empty()).collect();
    sink(context)(PageEvent::NotificationShown(Notification {
        id,
        page,
        origin: text(origin),
        title: text(title),
        body: text(body),
        icon_png,
        buttons,
        silent,
    }));
}
extern "C" fn notification_closed(context: *mut c_void, id: u64) {
    sink(context)(PageEvent::NotificationClosed(id));
}
extern "C" fn devtools_will_show(_context: *mut c_void, page: PageId, window: u64) {
    // Called while Chrome waits, maybe inside one of the shell's own calls: the handler hides the window at once.
    if let Some(shown) = DEVTOOLS_SHOWN.with_borrow(Clone::clone) {
        shown(page, window as usize);
    }
}
extern "C" fn extension_panel(context: *mut c_void, page: PageId, url: *const c_char, open: bool, contextual: bool) {
    sink(context)(PageEvent::ExtensionPanel { page, url: text(url), open, contextual });
}
extern "C" fn display_media_sources(
    context: *mut c_void,
    page: PageId,
    request: u64,
    origin: *const c_char,
    sources: *const c_char,
) {
    sink(context)(PageEvent::DisplayMediaRequested {
        page,
        request,
        origin: text(origin),
        sources_json: text(sources),
    });
}
extern "C" fn tab_share_changed(context: *mut c_void, page: PageId, shared: PageId) {
    sink(context)(PageEvent::TabShareChanged { page, shared });
}
extern "C" fn picture_in_picture_state(_: *mut c_void, window: u64, raw: *const RawPipState) {
    if raw.is_null() {
        return;
    }
    // SAFETY: the engine's state lives for the call.
    let raw = unsafe { &*raw };
    let state = PipState {
        visible: raw.visible,
        closed: raw.closed,
        playing: raw.playing,
        ended: raw.ended,
        play_pause: raw.play_pause,
        playback_controls: raw.playback_controls,
        live: raw.live,
        muted: raw.muted,
        mute_control: raw.mute_control,
        previous_track: raw.previous_track,
        next_track: raw.next_track,
        skip_ad: raw.skip_ad,
        microphone: raw.microphone,
        microphone_muted: raw.microphone_muted,
        camera: raw.camera,
        camera_on: raw.camera_on,
        hang_up: raw.hang_up,
        title_required: raw.title_required,
        prompt_shown: raw.prompt_shown,
        position: raw.position,
        duration: raw.duration,
        rate: raw.rate,
        volume: raw.has_volume.then_some(raw.volume.clamp(0., 1.)),
        position_age: 0.,
        natural_size: (raw.natural_width, raw.natural_height),
        source_title: text(raw.source_title),
        native_window: raw.native_window,
    };
    PIP_OBSERVER.with(|observer| {
        if let Some(observer) = observer.borrow().as_ref() {
            observer(window, state);
        }
    });
}

type HandsOver = Rc<dyn Fn(PageId, &str, bool) -> bool>;
type SignInCallback = Rc<dyn Fn(PageId, &str)>;
type OpensElsewhere = Rc<dyn Fn(PageId, &str, i32, bool) -> bool>;
type ScriptsProvider = Rc<dyn Fn(PageId, &str, &str, bool) -> Vec<String>>;

thread_local! {
    // The shell's answers the engine asks for while it waits; every call comes on Chrome's UI thread.
    static HANDS_OVER: RefCell<Option<HandsOver>> = const { RefCell::new(None) };
    static SIGN_IN_CALLBACK: RefCell<Option<SignInCallback>> = const { RefCell::new(None) };
    static OPENS_ELSEWHERE: RefCell<Option<OpensElsewhere>> = const { RefCell::new(None) };
    static DOCUMENT_SCRIPTS: RefCell<Option<ScriptsProvider>> = const { RefCell::new(None) };
    static DEVTOOLS_SHOWN: RefCell<Option<Rc<dyn Fn(PageId, usize)>>> = const { RefCell::new(None) };
    static PIP_OBSERVER: RefCell<Option<Rc<dyn Fn(u64, PipState)>>> = const { RefCell::new(None) };
}

/// A web sign-in's callback (`openarc-auth:`, in any frame) or a shared page's Add to OpenArc link
/// (`openarc://share/<id>`, in the main frame), which go to [`set_sign_in_callback`]'s handler.
fn is_sign_in_or_share(url: &str, main_frame: bool) -> bool {
    url.to_ascii_lowercase().starts_with("openarc-auth:") || (main_frame && is_share(url))
}

fn is_share(url: &str) -> bool {
    const PREFIX: &str = "openarc://share/";
    url.get(..PREFIX.len()).is_some_and(|prefix| prefix.eq_ignore_ascii_case(PREFIX))
}

extern "C" fn hands_over(_context: *mut c_void, page: PageId, url: *const c_char, main_frame: bool) -> bool {
    let url = text(url);
    // Consume a subframe share without passing it to the shell or loading an internal error page.
    if !main_frame && is_share(&url) {
        return true;
    }
    if is_sign_in_or_share(&url, main_frame)
        && let Some(callback) = SIGN_IN_CALLBACK.with_borrow(Clone::clone)
    {
        callback(page, &url);
        return true;
    }
    let decide = HANDS_OVER.with_borrow(Clone::clone);
    decide.is_some_and(|decide| decide(page, &url, main_frame))
}
extern "C" fn opens_elsewhere(
    _context: *mut c_void,
    page: PageId,
    url: *const c_char,
    disposition: c_int,
    user_gesture: bool,
) -> bool {
    let decide = OPENS_ELSEWHERE.with_borrow(Clone::clone);
    decide.is_some_and(|decide| decide(page, &text(url), disposition, user_gesture))
}
extern "C" fn document_scripts(
    _context: *mut c_void,
    page: PageId,
    frame_url: *const c_char,
    document_url: *const c_char,
    main_frame: bool,
    add: AddScript,
    list: *mut c_void,
) {
    let Some(provider) = DOCUMENT_SCRIPTS.with_borrow(Clone::clone) else { return };
    for script in provider(page, &text(frame_url), &text(document_url), main_frame) {
        if let Ok(script) = CString::new(script) {
            add(list, script.as_ptr());
        }
    }
}

/// Where a web sign-in's callback (`openarc-auth:`) and a shared page's Add to OpenArc link go instead of the page,
/// as on the Mac (`openarc_chrome::set_sign_in_callback`). Called while the engine waits: hand the address on.
pub fn set_sign_in_callback(handler: impl Fn(PageId, &str) + 'static) {
    SIGN_IN_CALLBACK.set(Some(Rc::new(handler)));
}

/// Asked before a frame of a page loads an address or follows a redirect: true when the shell takes it (a web
/// sign-in's callback, a shared page's Add button, an app's link) and Chrome cancels the navigation.
pub fn set_hands_over(decide: impl Fn(PageId, &str, bool) -> bool + 'static) {
    HANDS_OVER.set(Some(Rc::new(decide)));
}

/// A clicked link may open in Peek (`disposition`: 1 the current tab, 6 a new window as a Shift-click asks).
/// Return true when the shell took it and Chrome should drop it.
pub fn set_opens_elsewhere(decide: impl Fn(PageId, &str, i32, bool) -> bool + 'static) {
    OPENS_ELSEWHERE.set(Some(Rc::new(decide)));
}

/// The scripts each frame's new document runs as it commits, in the page's own world: `provider` gets the page, the
/// frame's and the page's addresses and whether it is the main frame.
pub fn set_document_scripts(provider: impl Fn(PageId, &str, &str, bool) -> Vec<String> + 'static) {
    DOCUMENT_SCRIPTS.set(Some(Rc::new(provider)));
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
        media_changed,
        picture_in_picture_changed,
        capture_changed,
        render_process_gone,
        fullscreen_changed,
        status_changed,
        hands_over,
        opens_elsewhere,
        document_scripts,
        context_menu,
        modifier_released,
        page_dialog,
        page_dialog_closed,
    };
    let context = events.context;
    // The engine copies the table; the sink stays leaked for the process.
    (api().set_events)(&events);
    if let Some(set_more_events) = api().set_more_events {
        set_more_events(&more_events(api().version, context));
    }
}

fn more_events(version: u32, context: *mut c_void) -> MoreEvents {
    MoreEvents {
        size: more_events_size(version),
        context,
        page_activate,
        notification_shown,
        notification_closed,
        devtools_will_show,
        picture_in_picture_state,
        security_changed,
        display_media_requested: None,
        tab_share_changed,
        download_directory,
        display_media_sources,
        extension_panel,
    }
}

/// Takes the Developer Tools windows of the shell's pages before Chrome shows them (an HWND on Windows, an X11
/// window on Linux), as the Mac's `set_devtools_shown` does; an engine built before the hand-over never calls it.
/// `shown` runs while Chrome waits, possibly inside one of the shell's own calls: it must hide the window at once and
/// leave the rest for later. Set once.
pub fn set_devtools_shown(shown: impl Fn(PageId, usize) + 'static) {
    DEVTOOLS_SHOWN.set(Some(Rc::new(shown)));
}

/// The side the shell docks Developer Tools at now (0 right, 1 bottom, 2 left, 3 a window of their own): the open
/// tools show their close button while docked (`page_context_command`'s `devtools_dock_side`, which an older engine
/// ignores).
pub fn set_devtools_dock_side(side: i32) {
    let [command, argument] =
        ["devtools_dock_side".to_owned(), side.to_string()].map(|value| CString::new(value).unwrap_or_default());
    (api().page_context_command)(0, command.as_ptr(), argument.as_ptr(), 0, 0);
}

/// Whether the engine hands sites' notifications and page activations to the shell (a version 11 table); an older
/// one shows its own popups.
pub fn has_notifications() -> bool {
    API.get().is_some_and(|api| {
        api.set_more_events.is_some() && api.notification_click.is_some() && api.notification_close.is_some()
    })
}

/// The person clicked a notification [`PageEvent::NotificationShown`] reported: `button` is an action button's
/// index, `None` the notification itself.
pub fn notification_click(id: u64, button: Option<usize>) {
    if let Some(call) = API.get().and_then(|api| api.notification_click) {
        call(id, button.map_or(-1, |button| button as c_int));
    }
}

/// The notification went from the screen; `by_user` when the person dismissed it.
pub fn notification_close(id: u64, by_user: bool) {
    if let Some(call) = API.get().and_then(|api| api.notification_close) {
        call(id, by_user);
    }
}

/// Whether the shell draws Picture in Picture's controls over the engine's video windows (a version 12 table); an
/// older engine keeps its own.
pub fn has_picture_in_picture_controls() -> bool {
    API.get().is_some_and(|api| api.pip_command.is_some() && api.pip_frames.is_some() && api.pip_set_frame.is_some())
}

/// Hands every video window's state to `callback` on the UI thread, from now on: the window's number and its state,
/// the last one `closed`. Nothing comes from an engine without [`has_picture_in_picture_controls`].
pub fn observe_picture_in_picture(callback: impl Fn(u64, PipState) + 'static) {
    PIP_OBSERVER.with(|observer| *observer.borrow_mut() = Some(Rc::new(callback)));
}

/// Sends a command (`attach`, `playPause`, `seekTo`…, `openarc_embed.h` lists them) to the video window.
pub fn pip_command(window: u64, command: &str, value: Option<f64>) {
    let Some(call) = API.get().and_then(|api| api.pip_command) else { return };
    let Ok(command) = CString::new(command) else { return };
    call(window, command.as_ptr(), value.unwrap_or(0.));
}

/// The video window's frame and its screen's work area, each x, y, width and height in DIPs; none once it is gone.
pub fn pip_frames(window: u64) -> Option<([f64; 4], [f64; 4])> {
    let frames = API.get()?.pip_frames?;
    let (mut frame, mut work_area) = ([0f64; 4], [0f64; 4]);
    frames(window, frame.as_mut_ptr(), work_area.as_mut_ptr()).then_some((frame, work_area))
}

/// Moves and sizes the video window, in DIPs.
pub fn pip_set_frame(window: u64, frame: [f64; 4]) {
    if let Some(call) = API.get().and_then(|api| api.pip_set_frame) {
        call(window, frame[0], frame[1], frame[2], frame[3]);
    }
}

/// With [`reserve_key`]'s modifiers: the key is reported only when the page leaves it alone
/// (`OA_CHROME_KEY_UNHANDLED`).
pub const KEY_UNHANDLED: u32 = 1 << 30;

/// Whether the engine hands pages' getDisplayMedia() to the shell's picker and lets it share another tab instead (a
/// version 14 table); an older one shows Chrome's own picker.
pub fn has_display_share() -> bool {
    API.get().is_some_and(|api| api.display_media_answer.is_some() && api.page_share_tab_instead.is_some())
}

/// Answers [`PageEvent::DisplayMediaRequested`]: `tab` shares that page as a tab; otherwise `media_id` names a
/// screen or a window as Chromium's DesktopMediaID writes it (`screen:-1:0` is every screen), and none refuses.
pub fn display_media_answer(request: u64, media_id: Option<&str>, tab: Option<PageId>) {
    let Some(call) = API.get().and_then(|api| api.display_media_answer) else { return };
    let media_id = media_id.and_then(|id| CString::new(id).ok());
    call(request, media_id.as_ref().map_or(std::ptr::null(), |id| id.as_ptr()), tab.unwrap_or(0));
}

/// Shares `tab` in place of the tab `page` shares now; false when it shares none, or `tab` is that tab or `page`.
pub fn share_tab_instead(page: PageId, tab: PageId) -> bool {
    API.get().and_then(|api| api.page_share_tab_instead).is_some_and(|share| share(page, tab))
}

/// Keeps a key from every page: `windows_key_code` with exactly `modifiers` ([`key_modifiers`]) reports
/// [`PageEvent::ReservedKey`] with `id` instead; with [`KEY_UNHANDLED`], only once the page left it alone.
pub fn reserve_key(windows_key_code: i32, modifiers: u32, id: u32) {
    // Older engines append every key and always report the first id. The shell keeps that id stable.
    if api().clear_reserved_keys.is_none() {
        thread_local! {
            static INSTALLED: std::cell::RefCell<std::collections::HashSet<(i32, u32)>> = Default::default();
        }
        if !INSTALLED.with_borrow_mut(|keys| keys.insert((windows_key_code, modifiers))) {
            return;
        }
    }
    (api().reserve_key)(windows_key_code, modifiers, id);
}

/// Releases both the shell's shortcuts and those the page handles first, where supported.
pub fn clear_reserved_keys() {
    if let Some(clear) = api().clear_reserved_keys {
        clear();
    }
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

/// Places the page inside its own window, in device pixels, for a shell that sizes that window itself. False for an
/// engine older than version 22, whose pages fill their window ([`set_bounds`]).
pub fn set_frame(page: PageId, (x, y, width, height): (i32, i32, i32, i32)) -> bool {
    api().page_set_frame.is_some_and(|set_frame| {
        set_frame(page, x, y, width, height);
        true
    })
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

/// Lets a download reported with [`Download::insecure`] or [`Download::harmful`] finish.
pub fn accept_insecure_download(id: u32) {
    if let Some(accept) = api().download_accept_insecure {
        accept(id);
    }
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

/// Runs one of an extension's named commands on the page in use, as its shortcut does (`page_context_command`'s
/// `extension_command`, which an engine built before it ignores): whether it was asked.
pub fn run_extension_command(profile_path: &str, extension_id: &str, command: &str) -> bool {
    if [profile_path, extension_id, command].iter().any(|part| part.contains('\n')) {
        return false;
    }
    let Ok(argument) = CString::new(format!("{profile_path}\n{extension_id}\n{command}")) else { return false };
    (api().page_context_command)(0, c"extension_command".as_ptr(), argument.as_ptr(), 0, 0);
    true
}

/// Change only the requested profile's extension. Older engines have no such call.
pub fn set_extension_enabled(profile_path: &str, extension_id: &str, enabled: bool) -> bool {
    let Some(set) = api().extension_set_enabled else { return false };
    let [Ok(profile), Ok(id)] = [profile_path, extension_id].map(CString::new) else { return false };
    set(profile.as_ptr(), id.as_ptr(), enabled)
}

/// A native image request in the page's own context. Older engines use the shell's canvas path.
pub fn can_download_image() -> bool {
    api().page_download_image.is_some()
}

pub fn download_image(page: PageId, url: &str, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
    extern "C" fn finished(context: *mut c_void, bytes: *const u8, length: usize) {
        // SAFETY: the engine returns this callback box exactly once and owns the PNG until we return.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<Vec<u8>>)>>()) };
        let png =
            (!bytes.is_null() && length > 0).then(|| unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec());
        done(png);
    }
    let (Some(get), Ok(url)) = (api().page_download_image, CString::new(url)) else { return done(None) };
    get(page, url.as_ptr(), finished, Box::into_raw(Box::new(done)).cast());
}

/// Remove from OpenArc: whether the extension went.
pub fn remove_extension(profile_path: &str, extension_id: &str) -> bool {
    let [profile, id] = [profile_path, extension_id].map(|value| CString::new(value).unwrap_or_default());
    (api().extension_remove)(profile.as_ptr(), id.as_ptr())
}

thread_local! {
    static FOLDER_RESOLVER: std::cell::Cell<Option<FolderResolver>> = const { std::cell::Cell::new(None) };
}

/// Install before opening any pages. Private managers request their original profile's folder.
pub fn set_download_directory_resolver(resolve: FolderResolver) {
    FOLDER_RESOLVER.set(Some(resolve));
}

extern "C" fn download_directory(profile: *const c_char, result: *mut c_void, reply: FolderReply) {
    let profile = text(profile);
    let path = FOLDER_RESOLVER
        .get()
        .filter(|_| !profile.is_empty())
        .map(|resolve| resolve(&profile))
        .and_then(|path| CString::new(path.to_str()?).ok())
        .unwrap_or_default();
    reply(result, path.as_ptr());
}

/// Refresh every profile. Older engines use this directory for all downloads and saved pages.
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

/// The process that renders the page; `None` without one.
pub fn renderer_process_id(page: PageId) -> Option<u32> {
    u32::try_from((api().page_renderer_process_id)(page)).ok().filter(|pid| *pid != 0)
}

/// Takes the page out of fullscreen ([`PageEvent::FullscreenChanged`] follows) when it is in.
pub fn exit_fullscreen(page: PageId) {
    (api().page_exit_fullscreen)(page);
}

/// A media control for the page's Media Session: "play", "pause", "previoustrack" or "nexttrack".
pub fn control_media(page: PageId, action: &str) {
    let action = CString::new(action).unwrap_or_default();
    (api().page_control_media)(page, action.as_ptr());
}

/// The volume of the page's audio and video, from 0 to 1.
pub fn set_media_volume(page: PageId, volume: f64) {
    (api().page_set_media_volume)(page, volume);
}

/// Puts the page's playing video into Picture in Picture, or takes it out.
pub fn set_picture_in_picture(page: PageId, active: bool) {
    (api().page_set_picture_in_picture)(page, active);
}

/// Version 8 predates the page's DevTools interface.
pub fn has_page_devtools() -> bool {
    api().page_devtools.is_some()
}

/// Runs `script` in the page's main frame; `done` gets its value as text, `None` for none.
pub fn evaluate(page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
    extern "C" fn finished(context: *mut c_void, result: *const c_char) {
        // SAFETY: the box `evaluate` leaked, handed back once.
        let done = unsafe { Box::from_raw(context as *mut Box<dyn FnOnce(Option<String>)>) };
        let result = (!result.is_null()).then(|| text(result));
        done(result);
    }
    let script = CString::new(script).unwrap_or_default();
    let done: Box<Box<dyn FnOnce(Option<String>)>> = Box::new(done);
    (api().page_evaluate)(page, script.as_ptr(), finished, Box::into_raw(done) as *mut c_void);
}

/// Acts on the page's last [`PageEvent::ContextMenu`]: `command` as `openarc_embed.h` lists them, `argument` an
/// address or a word, `point` the menu's point.
pub fn context_command(page: PageId, command: &str, argument: &str, point: (i32, i32)) {
    let [command, argument] = [command, argument].map(|value| CString::new(value).unwrap_or_default());
    (api().page_context_command)(page, command.as_ptr(), argument.as_ptr(), point.0, point.1);
}

/// Saves the page to `path`: 0 the complete page with its files, 1 one MHTML file, 2 the HTML alone.
pub fn save_page(page: PageId, path: &str, format: i32) -> bool {
    let path = CString::new(path).unwrap_or_default();
    (api().page_save)(page, path.as_ptr(), format)
}

pub fn zoom_level(page: PageId) -> f64 {
    (api().page_zoom_level)(page)
}

pub fn set_zoom_level(page: PageId, level: f64) {
    (api().page_set_zoom_level)(page, level);
}

/// The page profile's content setting `kind` for the site of `url` (the default for an empty one), as Chromium's
/// `ContentSetting`; `None` for a kind the engine doesn't know.
pub fn content_setting(page: PageId, url: &str, kind: &str) -> Option<i32> {
    let [url, kind] = [url, kind].map(|value| CString::new(value).unwrap_or_default());
    let value = (api().page_content_setting)(page, url.as_ptr(), kind.as_ptr());
    (value >= 0).then_some(value)
}

pub fn set_content_setting(page: PageId, url: &str, kind: &str, value: i32) {
    let [url, kind] = [url, kind].map(|value| CString::new(value).unwrap_or_default());
    (api().page_set_content_setting)(page, url.as_ptr(), kind.as_ptr(), value);
}

/// Answers [`PageEvent::DialogRequested`]: OK or Cancel, with a prompt's text.
pub fn answer_dialog(dialog: u64, accepted: bool, text: &str) {
    let text = CString::new(text).unwrap_or_default();
    (api().page_dialog_answer)(dialog, accepted, text.as_ptr());
}

/// Answers a [`crate::DialogKind::SignIn`] prompt with a username and password, or `None` to cancel it.
pub fn answer_sign_in(dialog: u64, credentials: Option<(&str, &str)>) {
    match credentials {
        Some((username, password)) => {
            let [username, password] = [username, password].map(|value| CString::new(value).unwrap_or_default());
            (api().page_login_answer)(dialog, username.as_ptr(), password.as_ptr());
        }
        None => (api().page_login_answer)(dialog, std::ptr::null(), std::ptr::null()),
    }
}

/// Prints the page through the system's print dialog.
pub fn print(page: PageId) {
    (api().page_print)(page);
}

/// Whether the engine makes pages in a profile of their own and off-the-record pages (a version 10 table).
pub fn has_profiles() -> bool {
    API.get().is_some_and(|api| api.page_create_in_profile.is_some())
}

/// Makes a page as [`create_page`] does, in the profile whose folder is `profile_path` (`None`: the pages' own), or
/// an off-the-record one of it that keeps nothing; `None` from an engine without profiles ([`has_profiles`]).
pub fn create_page_in_profile(
    parent: u64,
    size: (i32, i32),
    url: &str,
    hidden: bool,
    profile_path: Option<&str>,
    off_the_record: bool,
) -> Option<PageId> {
    let call = API.get()?.page_create_in_profile?;
    let url = CString::new(url).unwrap_or_default();
    let path = CString::new(profile_path.unwrap_or("")).unwrap_or_default();
    let page = call(parent, size.0.max(1), size.1.max(1), url.as_ptr(), hidden, path.as_ptr(), off_the_record);
    (page != 0).then_some(page)
}

/// Sends the DevTools protocol `method` with `params` (a JSON object) to the page's own session; `done` gets the
/// reply's "result" object as JSON, `None` when the method failed or the page went.
pub fn devtools(page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
    extern "C" fn finished(context: *mut c_void, result: *const c_char) {
        // SAFETY: the box `devtools` leaked, handed back once.
        let done = unsafe { Box::from_raw(context as *mut Box<dyn FnOnce(Option<String>)>) };
        done((!result.is_null()).then(|| text(result)));
    }
    // An engine with a version 8 table has no DevTools call.
    let Some(call) = api().page_devtools else {
        done(None);
        return;
    };
    let [method, params] = [method, params].map(|value| CString::new(value).unwrap_or_default());
    let done: Box<Box<dyn FnOnce(Option<String>)>> = Box::new(done);
    call(page, method.as_ptr(), params.as_ptr(), finished, Box::into_raw(done) as *mut c_void);
}

/// Shows the engine's Cast dialog over the page, which lists and searches for devices to play it on. An engine
/// without it ignores the command.
pub fn cast(page: PageId) {
    context_command(page, "cast", "", (0, 0));
}

/// The built-in blocker every page's requests go past: `filter(url, source_url, document_url, resource_type)`,
/// true to block. Called on Chrome's UI thread.
pub fn set_request_filter(
    filter: impl Fn(&str, Option<&str>, &str, i64, Option<&str>) -> bool + Send + Sync + 'static,
) {
    type Filter = dyn Fn(&str, Option<&str>, &str, i64, Option<&str>) -> bool + Send + Sync;
    extern "C" fn trampoline(
        context: *mut c_void,
        url: *const c_char,
        source_url: *const c_char,
        document_url: *const c_char,
        resource_type: i64,
        profile: *const c_char,
    ) -> bool {
        // SAFETY: the box `set_request_filter` leaked for the process.
        let filter = unsafe { &*(context as *const Box<Filter>) };
        let source = (!source_url.is_null()).then(|| text(source_url));
        let profile = (!profile.is_null()).then(|| text(profile));
        filter(&text(url), source.as_deref(), &text(document_url), resource_type, profile.as_deref())
    }
    let filter: Box<Box<Filter>> = Box::new(Box::new(filter));
    let context = Box::into_raw(filter).cast();
    if let Some(install) = api().set_profile_request_filter {
        install(Some(trampoline), context);
    } else {
        // Older engines cannot attribute a request. Never grant a site-wide exception.
        extern "C" fn legacy(
            ctx: *mut c_void,
            url: *const c_char,
            source: *const c_char,
            doc: *const c_char,
            kind: i64,
        ) -> bool {
            trampoline(ctx, url, source, doc, kind, std::ptr::null())
        }
        (api().set_request_filter)(Some(legacy), context);
    }
}

/// Closes every page ([`PageEvent::AllClosed`] follows) and ends the process.
pub fn quit() {
    (api().quit)();
    // The shell runs in Chrome's process, whose command line has Chrome's switches.
    crate::devtools::release_client(crate::process_args());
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_common_prefix_is_exchanged_with_both_experimental_v13_tables() {
        use std::mem::offset_of;
        // Counts include the aligned version or size word and the event context.
        let word = size_of::<usize>();
        for (version, calls, events) in [
            (8, 40, 0),
            (9, 41, 0),
            (10, 42, 0),
            (11, 45, 6),
            (12, 48, 7),
            (13, 48, 7),
            (14, 51, 13),
            (15, 53, 13),
            (16, 54, 13),
            (17, 56, 13),
            (18, 57, 13),
            (19, 58, 13),
            (20, 59, 13),
            (21, 60, 13),
            (22, 61, 13),
            (23, 62, 13),
            (91, 62, 13),
        ] {
            assert_eq!(api_size(version), calls * word);
            assert_eq!(more_events(version, std::ptr::null_mut()).size, events * word);
        }
        assert_eq!(size_of::<Events>(), 32 * word);
        assert_eq!(offset_of!(Api, clear_reserved_keys), 48 * word);
        assert_eq!(offset_of!(Api, display_media_answer), 49 * word);
        assert_eq!(offset_of!(Api, page_share_tab_instead), 50 * word);
        assert_eq!(offset_of!(Api, extension_set_enabled), 51 * word);
        assert_eq!(offset_of!(Api, page_download_image), 52 * word);
        assert_eq!(offset_of!(Api, set_profile_request_filter), 53 * word);
        assert_eq!(offset_of!(Api, page_frame), 54 * word);
        assert_eq!(offset_of!(Api, page_input), 55 * word);
        assert_eq!(offset_of!(Api, page_scale), 56 * word);
        assert_eq!(offset_of!(Api, set_clipboard_sink), 57 * word);
        assert_eq!(offset_of!(Api, page_frame_serial), 58 * word);
        assert_eq!(offset_of!(Api, page_set_occluded), 59 * word);
        assert_eq!(offset_of!(Api, page_set_frame), 60 * word);
        assert_eq!(offset_of!(Api, download_accept_insecure), 61 * word);
        assert_eq!(offset_of!(MoreEvents, security_changed), 7 * word);
        assert_eq!(offset_of!(MoreEvents, display_media_requested), 8 * word);
        assert_eq!(offset_of!(MoreEvents, tab_share_changed), 9 * word);
        assert_eq!(offset_of!(MoreEvents, download_directory), 10 * word);
        assert_eq!(offset_of!(MoreEvents, display_media_sources), 11 * word);
        assert_eq!(offset_of!(MoreEvents, extension_panel), 12 * word);
    }

    #[test]
    fn each_download_manager_asks_for_its_own_folder() {
        extern "C" fn copy(result: *mut c_void, path: *const c_char) {
            // SAFETY: each call below passes a live String for the duration of the synchronous reply.
            unsafe { *result.cast::<String>() = text(path) };
        }

        let resolve = more_events(14, std::ptr::null_mut()).download_directory;
        let saved = FOLDER_RESOLVER.take();
        set_download_directory_resolver(|profile| match profile {
            "Default" => "/home/test/Harbor".into(),
            "Profile 1" => "/home/test/Сад".into(),
            _ => "/invalid\0folder".into(),
        });
        for (profile, expected) in [
            (c"Profile 1", "/home/test/Сад"),
            (c"Default", "/home/test/Harbor"),
            (c"Profile 1", "/home/test/Сад"),
            (c"", ""),
            (c"bad", ""),
        ] {
            let mut result = String::from("no reply");
            resolve(profile.as_ptr(), std::ptr::from_mut(&mut result).cast(), copy);
            assert_eq!(result, expected);
        }
        FOLDER_RESOLVER.set(saved);
    }

    #[test]
    fn security_and_capture_events_reach_their_own_page() {
        let seen = Rc::new(RefCell::new(Vec::new()));
        let received = Rc::clone(&seen);
        let sink: Box<Sink> = Box::new(Box::new(move |event| received.borrow_mut().push(event)));
        let context = Box::into_raw(sink).cast();
        let events = more_events(14, context);
        (events.security_changed)(events.context, 3, c"https://test/".as_ptr(), 5);
        assert!(events.display_media_requested.is_none());
        let sources = c"[{\"id\":\"screen:2:0\"}]";
        (events.display_media_sources)(events.context, 4, 21, c"https://meet.test/".as_ptr(), sources.as_ptr());
        (events.tab_share_changed)(events.context, 4, 8);
        (events.tab_share_changed)(events.context, 4, 0);
        // SAFETY: no engine retained the table and the callbacks above have returned.
        drop(unsafe { Box::from_raw(context.cast::<Sink>()) });
        assert_eq!(
            *seen.borrow(),
            [
                PageEvent::SecurityChanged { page: 3, url: "https://test/".into(), level: Some(5) },
                PageEvent::DisplayMediaRequested {
                    page: 4,
                    request: 21,
                    origin: "https://meet.test/".into(),
                    sources_json: sources.to_str().unwrap().into()
                },
                PageEvent::TabShareChanged { page: 4, shared: 8 },
                PageEvent::TabShareChanged { page: 4, shared: 0 },
            ]
        );
    }

    #[test]
    fn a_subframe_share_is_cancelled_without_opening_or_loading_it() {
        let called = Rc::new(std::cell::Cell::new(false));
        let observed = Rc::clone(&called);
        let saved = SIGN_IN_CALLBACK.replace(Some(Rc::new(move |_, _| observed.set(true))));
        let link = c"OpenArc://Share/0123456789";
        assert!(hands_over(std::ptr::null_mut(), 17, link.as_ptr(), false));
        assert!(!called.get());
        assert!(hands_over(std::ptr::null_mut(), 17, link.as_ptr(), true));
        assert!(called.get());
        SIGN_IN_CALLBACK.set(saved);
    }

    #[test]
    fn sign_in_callbacks_and_share_links_are_handed_over() {
        assert!(is_sign_in_or_share("openarc-auth://callback?code=1", false));
        assert!(is_sign_in_or_share("OpenArc-Auth:callback", true));
        assert!(is_sign_in_or_share("openarc://share/abc", true));
        assert!(!is_sign_in_or_share("openarc://share/abc", false));
        assert!(!is_sign_in_or_share("openarc://settings", true));
        assert!(!is_sign_in_or_share("https://openarcbrowser.app/share/abc", true));
    }
}

#[cfg(target_os = "linux")]
mod wayland;
#[cfg(target_os = "linux")]
pub use wayland::*;
