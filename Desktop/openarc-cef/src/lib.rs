//! CEF pages for the GPUI shell, over the C++ layer in `shim/` (docs/gpui-shell.md).
//!
//! Every function must run on CEF's UI thread: the thread that calls [`initialize`] and
//! [`run_message_loop`], which is the main thread. Events arrive on that thread from inside the
//! message loop, through the sink given to [`initialize`].

use std::{
    ffi::{CStr, CString, c_char, c_int, c_void},
    path::Path,
};

/// A page this layer made. Ids start at 1 and are never reused in a process.
pub type PageId = u64;

/// What a page reports.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    Created(PageId),
    AddressChanged(PageId, String),
    TitleChanged(PageId, String),
    FaviconChanged(PageId, String),
    LoadingChanged {
        page: PageId,
        loading: bool,
        can_go_back: bool,
        can_go_forward: bool,
    },
    /// A link or script asked for a new tab or window; the shell decides where it opens.
    OpenRequested {
        opener: PageId,
        url: String,
        foreground: bool,
    },
    Focused(PageId),
    Closed(PageId),
    /// Every page closed after [`quit`]; the message loop returns next.
    AllClosed,
    /// A key kept with [`reserve_key`] was pressed in this page, which never saw it.
    ReservedKey(PageId, u32),
    /// The page entered or left fullscreen through the Fullscreen API.
    FullscreenChanged {
        page: PageId,
        fullscreen: bool,
    },
}

/// Modifiers of a key kept from pages ([`reserve_key`]).
pub mod key_modifiers {
    pub const SHIFT: u32 = 1 << 0;
    pub const CONTROL: u32 = 1 << 1;
    pub const ALT: u32 = 1 << 2;
    pub const COMMAND: u32 = 1 << 3;
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PageCommand {
    Back,
    Forward,
    Reload,
    Stop,
}

/// Where CEF finds itself and keeps the profile.
#[derive(Clone, Debug, Default)]
pub struct Settings {
    /// macOS: Chromium Embedded Framework.framework.
    pub framework_dir: Option<String>,
    /// macOS: the app bundle whose Frameworks folder holds the helpers.
    pub main_bundle: Option<String>,
    /// Windows and Linux: the executable that runs CEF's other processes.
    pub browser_subprocess: Option<String>,
    pub root_cache: String,
    pub cache: String,
    pub locale: Option<String>,
}

/// A cookie of a page's profile ([`cookies`]).
#[derive(Clone, Debug, PartialEq)]
pub struct Cookie {
    pub name: String,
    pub value: String,
    pub domain: String,
    pub path: String,
    pub secure: bool,
    pub http_only: bool,
    /// Seconds since 1970; `None` for a cookie that ends with the session.
    pub expires: Option<f64>,
    /// CEF's `cef_cookie_same_site_t`: 0 unspecified, 1 none, 2 lax, 3 strict.
    pub same_site: i32,
}

type Sink = Box<dyn Fn(PageEvent)>;

mod ffi {
    use super::*;

    /// `oa_cef_cookie`.
    #[repr(C)]
    pub struct Cookie {
        pub name: *const c_char,
        pub value: *const c_char,
        pub domain: *const c_char,
        pub path: *const c_char,
        pub secure: bool,
        pub http_only: bool,
        pub has_expires: bool,
        pub expires: f64,
        pub same_site: c_int,
    }

    #[repr(C)]
    pub struct Callbacks {
        pub context: *mut c_void,
        pub page_created: extern "C" fn(*mut c_void, PageId),
        pub address_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
        pub title_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
        pub favicon_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
        pub loading_changed: extern "C" fn(*mut c_void, PageId, bool, bool, bool),
        pub open_requested: extern "C" fn(*mut c_void, PageId, *const c_char, bool),
        pub page_focused: extern "C" fn(*mut c_void, PageId),
        pub page_closed: extern "C" fn(*mut c_void, PageId),
        pub all_pages_closed: extern "C" fn(*mut c_void),
        pub reserved_key: extern "C" fn(*mut c_void, PageId, u32),
        pub fullscreen_changed: extern "C" fn(*mut c_void, PageId, bool),
    }

    #[repr(C)]
    pub struct Settings {
        pub framework_dir_path: *const c_char,
        pub main_bundle_path: *const c_char,
        pub browser_subprocess_path: *const c_char,
        pub root_cache_path: *const c_char,
        pub cache_path: *const c_char,
        pub locale: *const c_char,
    }

    unsafe extern "C" {
        pub fn oa_cef_execute_process(argc: c_int, argv: *mut *mut c_char) -> c_int;
        pub fn oa_cef_load_library() -> bool;
        pub fn oa_cef_initialize(
            argc: c_int,
            argv: *mut *mut c_char,
            settings: *const Settings,
            callbacks: *const Callbacks,
        ) -> bool;
        pub fn oa_cef_run_message_loop();
        pub fn oa_cef_reserve_key(windows_key_code: c_int, modifiers: u32, id: u32);
        pub fn oa_cef_quit();
        pub fn oa_cef_shutdown();
        pub fn oa_cef_page_create(
            parent: *mut c_void,
            width: c_int,
            height: c_int,
            url: *const c_char,
            hidden: bool,
        ) -> PageId;
        pub fn oa_cef_page_load(page: PageId, url: *const c_char);
        pub fn oa_cef_page_command(page: PageId, command: c_int);
        pub fn oa_cef_page_navigation_urls(
            page: PageId,
            add: extern "C" fn(*mut c_void, *const c_char),
            list: *mut c_void,
        );
        pub fn oa_cef_page_cookies(
            page: PageId,
            done: extern "C" fn(*mut c_void, *const Cookie, usize),
            context: *mut c_void,
        ) -> bool;
        pub fn oa_cef_page_set_hidden(page: PageId, hidden: bool);
        pub fn oa_cef_page_set_focus(page: PageId, focus: bool);
        pub fn oa_cef_page_set_bounds(page: PageId, x: c_int, y: c_int, width: c_int, height: c_int);
        pub fn oa_cef_page_close(page: PageId);
        pub fn oa_cef_page_show_devtools(page: PageId, panel: *const c_char);
        pub fn oa_cef_set_peeks_link(
            decide: extern "C" fn(*mut c_void, PageId, *const c_char, *const c_char) -> bool,
            context: *mut c_void,
        );
        pub fn oa_cef_page_exit_fullscreen(page: PageId);
        #[cfg(target_os = "macos")]
        pub fn oa_cef_mac_prepare_application() -> bool;
    }
}

fn text(value: *const c_char) -> String {
    if value.is_null() {
        return String::new();
    }
    // SAFETY: the layer passes NUL-terminated UTF-8 that lives for the call.
    unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned()
}

fn sink<'a>(context: *mut c_void) -> &'a Sink {
    // SAFETY: `initialize` leaked the sink, so it lives for the rest of the process.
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
extern "C" fn fullscreen_changed(context: *mut c_void, page: PageId, fullscreen: bool) {
    sink(context)(PageEvent::FullscreenChanged { page, fullscreen });
}

/// Owns C copies of the process arguments for CEF, which keeps pointers to them.
struct Arguments {
    _strings: Vec<CString>,
    pointers: Vec<*mut c_char>,
}

impl Arguments {
    fn new(args: &[String]) -> Self {
        let strings: Vec<CString> = args.iter().map(|arg| CString::new(arg.as_str()).unwrap_or_default()).collect();
        let mut pointers: Vec<*mut c_char> = strings.iter().map(|arg| arg.as_ptr() as *mut c_char).collect();
        pointers.push(std::ptr::null_mut());
        Self { _strings: strings, pointers }
    }

    fn argc(&self) -> c_int {
        (self.pointers.len() - 1) as c_int
    }

    fn argv(&mut self) -> *mut *mut c_char {
        self.pointers.as_mut_ptr()
    }
}

fn c_string(value: &str) -> CString {
    CString::new(value).unwrap_or_default()
}

/// Windows and Linux: runs this process as one of CEF's other processes when its command line
/// says so, and returns the exit code. `None` in the browser process, and always on macOS.
pub fn execute_process(args: &[String]) -> Option<i32> {
    let mut arguments = Arguments::new(args);
    // SAFETY: the arguments outlive the call; CEF copies what it keeps of them.
    let code = unsafe { ffi::oa_cef_execute_process(arguments.argc(), arguments.argv()) };
    (code >= 0).then_some(code)
}

/// macOS: loads the framework from the app bundle. True elsewhere.
pub fn load_library() -> bool {
    // SAFETY: called once on the main thread before CEF starts.
    unsafe { ffi::oa_cef_load_library() }
}

/// macOS: makes `NSApp` GPUI's application class with CEF's protocol on it. Call after GPUI made
/// its platform and before [`initialize`].
#[cfg(target_os = "macos")]
pub fn prepare_application() -> bool {
    // SAFETY: GPUI registered its classes when it was loaded; this runs on the main thread.
    unsafe { ffi::oa_cef_mac_prepare_application() }
}

/// Starts CEF. `sink` receives every page's events for the rest of the process.
pub fn initialize(args: &[String], settings: &Settings, sink: impl Fn(PageEvent) + 'static) -> bool {
    let sink: Box<Sink> = Box::new(Box::new(sink));
    let context = Box::into_raw(sink) as *mut c_void;
    let callbacks = ffi::Callbacks {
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
        reserved_key,
        fullscreen_changed,
    };
    let optional = |value: &Option<String>| value.as_deref().map(c_string);
    let framework_dir = optional(&settings.framework_dir);
    let main_bundle = optional(&settings.main_bundle);
    let browser_subprocess = optional(&settings.browser_subprocess);
    let locale = optional(&settings.locale);
    let root_cache = c_string(&settings.root_cache);
    let cache = c_string(&settings.cache);
    let pointer = |value: &Option<CString>| value.as_ref().map_or(std::ptr::null(), |value| value.as_ptr());
    let c_settings = ffi::Settings {
        framework_dir_path: pointer(&framework_dir),
        main_bundle_path: pointer(&main_bundle),
        browser_subprocess_path: pointer(&browser_subprocess),
        root_cache_path: root_cache.as_ptr(),
        cache_path: cache.as_ptr(),
        locale: pointer(&locale),
    };
    // CEF keeps the argument pointers for the life of the process.
    let arguments = Box::leak(Box::new(Arguments::new(args)));
    // SAFETY: every pointer lives for the call; the callbacks' context is leaked above.
    unsafe { ffi::oa_cef_initialize(arguments.argc(), arguments.argv(), &c_settings, &callbacks) }
}

pub fn run_message_loop() {
    // SAFETY: on the UI thread after `initialize`.
    unsafe { ffi::oa_cef_run_message_loop() }
}

/// Closes every page; [`PageEvent::AllClosed`] follows and the message loop returns.
pub fn quit() {
    // SAFETY: on the UI thread.
    unsafe { ffi::oa_cef_quit() }
}

pub fn shutdown() {
    // SAFETY: on the UI thread after the message loop returned.
    unsafe { ffi::oa_cef_shutdown() }
}

/// Creates a page inside `parent`, the platform's window or view handle. Returns `None` when CEF
/// refused, or while quitting.
///
/// # Safety
///
/// `parent` must be a live NSView (macOS), HWND (Windows) or X11 window id (Linux).
pub unsafe fn create_page(parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
    let url = c_string(url);
    // SAFETY: the caller vouches for `parent`; `url` lives for the call.
    let page = unsafe { ffi::oa_cef_page_create(parent, size.0, size.1, url.as_ptr(), hidden) };
    (page != 0).then_some(page)
}

pub fn load(page: PageId, url: &str) {
    let url = c_string(url);
    // SAFETY: an unknown page is ignored.
    unsafe { ffi::oa_cef_page_load(page, url.as_ptr()) }
}

pub fn command(page: PageId, command: PageCommand) {
    let command = match command {
        PageCommand::Back => 0,
        PageCommand::Forward => 1,
        PageCommand::Reload => 2,
        PageCommand::Stop => 3,
    };
    // SAFETY: an unknown page is ignored.
    unsafe { ffi::oa_cef_page_command(page, command) }
}

/// The addresses in the page's history, oldest first; empty for an unknown page.
pub fn navigation_urls(page: PageId) -> Vec<String> {
    extern "C" fn add(list: *mut c_void, url: *const c_char) {
        // SAFETY: `list` is the vector below, alive for the synchronous call.
        unsafe { &mut *(list as *mut Vec<String>) }.push(text(url));
    }
    let mut urls = Vec::new();
    // SAFETY: the layer calls `add` only during this call.
    unsafe { ffi::oa_cef_page_navigation_urls(page, add, (&mut urls as *mut Vec<String>).cast()) }
    urls
}

/// Reads every cookie of the profile the page uses; `done` gets them on the UI thread, or `None` at once for an
/// unknown page.
pub fn cookies(page: PageId, done: impl FnOnce(Option<Vec<Cookie>>) + 'static) {
    type Done = Box<dyn FnOnce(Option<Vec<Cookie>>)>;
    extern "C" fn finish(context: *mut c_void, cookies: *const ffi::Cookie, count: usize) {
        // SAFETY: the box `cookies` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Done>()) };
        let cookies = if cookies.is_null() || count == 0 {
            &[][..]
        } else {
            // SAFETY: the layer passes `count` cookies that live for the call.
            unsafe { std::slice::from_raw_parts(cookies, count) }
        };
        done(Some(
            cookies
                .iter()
                .map(|cookie| Cookie {
                    name: text(cookie.name),
                    value: text(cookie.value),
                    domain: text(cookie.domain),
                    path: text(cookie.path),
                    secure: cookie.secure,
                    http_only: cookie.http_only,
                    expires: cookie.has_expires.then_some(cookie.expires),
                    same_site: cookie.same_site,
                })
                .collect(),
        ));
    }
    let context = Box::into_raw(Box::new(Box::new(done) as Done)).cast::<c_void>();
    // SAFETY: on true the layer calls `finish` once with `context`; on false it never does, and the box is ours again.
    if !unsafe { ffi::oa_cef_page_cookies(page, finish, context) } {
        // SAFETY: the layer did not take the box.
        let done = unsafe { Box::from_raw(context.cast::<Done>()) };
        done(None);
    }
}

pub fn set_hidden(page: PageId, hidden: bool) {
    // SAFETY: an unknown page is ignored.
    unsafe { ffi::oa_cef_page_set_hidden(page, hidden) }
}

pub fn set_focus(page: PageId, focus: bool) {
    // SAFETY: an unknown page is ignored.
    unsafe { ffi::oa_cef_page_set_focus(page, focus) }
}

/// Windows and Linux: the page's window inside its parent, in device pixels.
pub fn set_bounds(page: PageId, x: i32, y: i32, width: i32, height: i32) {
    // SAFETY: an unknown page is ignored.
    unsafe { ffi::oa_cef_page_set_bounds(page, x, y, width, height) }
}

pub fn close(page: PageId) {
    // SAFETY: an unknown page is ignored.
    unsafe { ffi::oa_cef_page_close(page) }
}

/// Decides, as a link is clicked in a page's main frame, whether it opens in Peek instead (its page's address and the
/// link's): the navigation is cancelled. Set once; it lives for the process.
pub fn set_peeks_link(decide: impl Fn(PageId, &str, &str) -> bool + 'static) {
    extern "C" fn trampoline(context: *mut c_void, page: PageId, from: *const c_char, url: *const c_char) -> bool {
        // SAFETY: the box `set_peeks_link` leaked for the process.
        let decide = unsafe { &*context.cast::<Box<dyn Fn(PageId, &str, &str) -> bool>>() };
        // SAFETY: the shim passes NUL-terminated strings that live through the call.
        let text = |value: *const c_char| unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned();
        decide(page, &text(from), &text(url))
    }
    let decide: Box<Box<dyn Fn(PageId, &str, &str) -> bool>> = Box::new(Box::new(decide));
    // SAFETY: the box lives for the process; the shim calls it on the UI thread.
    unsafe { ffi::oa_cef_set_peeks_link(trampoline, Box::into_raw(decide).cast()) }
}

/// Developer Tools for the page in a window of their own: `None` toggles them, `console` or `network` opens them on
/// that panel, `inspect` with the element picker on.
pub fn show_devtools(page: PageId, panel: Option<&str>) {
    let panel = panel.and_then(|panel| CString::new(panel).ok());
    // SAFETY: an unknown page is ignored; the string outlives the call.
    unsafe { ffi::oa_cef_page_show_devtools(page, panel.as_ref().map_or(std::ptr::null(), |panel| panel.as_ptr())) }
}

/// Takes the page out of fullscreen when it is in.
pub fn exit_fullscreen(page: PageId) {
    // SAFETY: an unknown page is ignored.
    unsafe { ffi::oa_cef_page_exit_fullscreen(page) }
}

/// Keeps a key from every page: `windows_key_code` (a Windows virtual-key code, which CEF reports on every
/// platform) with exactly `modifiers` ([`key_modifiers`]) reports [`PageEvent::ReservedKey`] with `id` instead.
pub fn reserve_key(windows_key_code: i32, modifiers: u32, id: u32) {
    // SAFETY: adds to a list the UI thread reads.
    unsafe { ffi::oa_cef_reserve_key(windows_key_code, modifiers, id) }
}

/// Linux: calls `ready` on CEF's UI thread whenever `fd` can be read, and at least every
/// `interval_ms`, for the rest of the process.
#[cfg(target_os = "linux")]
pub fn watch_fd(fd: i32, interval_ms: u32, ready: impl FnMut() + 'static) {
    unsafe extern "C" {
        fn oa_cef_linux_watch_fd(fd: c_int, interval_ms: u32, ready: extern "C" fn(*mut c_void), context: *mut c_void);
    }
    extern "C" fn trampoline(context: *mut c_void) {
        // SAFETY: the box below lives for the rest of the process; CEF calls back on its UI thread.
        let ready = unsafe { &mut *(context as *mut Box<dyn FnMut()>) };
        ready();
    }
    let ready: Box<Box<dyn FnMut()>> = Box::new(Box::new(ready));
    // SAFETY: the context is leaked for the life of the process.
    unsafe { oa_cef_linux_watch_fd(fd, interval_ms, trampoline, Box::into_raw(ready) as *mut c_void) }
}

/// The CEF distribution this crate was built against, for tools that stage its files.
pub fn distribution_dir() -> &'static Path {
    Path::new(env!("OPENARC_CEF_DISTRIBUTION"))
}
