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

type Sink = Box<dyn Fn(PageEvent)>;

mod ffi {
    use super::*;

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
        pub fn oa_cef_page_set_hidden(page: PageId, hidden: bool);
        pub fn oa_cef_page_set_focus(page: PageId, focus: bool);
        pub fn oa_cef_page_set_bounds(page: PageId, x: c_int, y: c_int, width: c_int, height: c_int);
        pub fn oa_cef_page_close(page: PageId);
        #[cfg(target_os = "macos")]
        pub fn oa_cef_mac_prepare_application() -> bool;
        #[cfg(target_os = "macos")]
        pub fn oa_cef_mac_page_container_create() -> *mut c_void;
        #[cfg(target_os = "macos")]
        pub fn oa_cef_mac_page_container_set_page(container: *mut c_void, page: PageId);
        #[cfg(target_os = "macos")]
        pub fn oa_cef_mac_release_view(view: *mut c_void);
        #[cfg(target_os = "macos")]
        pub fn oa_cef_mac_order_window_back(view: *mut c_void);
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

/// macOS: puts the window that holds `view` behind every other window without activating the app.
///
/// # Safety
///
/// `view` must be a live NSView.
#[cfg(target_os = "macos")]
pub unsafe fn order_window_back(view: *mut c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_cef_mac_order_window_back(view) }
}

/// macOS: a view that holds one page, for GPUI to place as a native view.
#[cfg(target_os = "macos")]
pub struct PageContainer(std::ptr::NonNull<c_void>);

#[cfg(target_os = "macos")]
impl PageContainer {
    pub fn new() -> Self {
        // SAFETY: returns a new retained NSView.
        let view = unsafe { ffi::oa_cef_mac_page_container_create() };
        Self(std::ptr::NonNull::new(view).expect("no page container"))
    }

    /// The NSView, retained by this container.
    pub fn view(&self) -> std::ptr::NonNull<c_void> {
        self.0
    }

    /// The page the view hands keyboard focus to.
    pub fn set_page(&self, page: PageId) {
        // SAFETY: the view is alive while `self` is.
        unsafe { ffi::oa_cef_mac_page_container_set_page(self.0.as_ptr(), page) }
    }
}

#[cfg(target_os = "macos")]
impl Default for PageContainer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "macos")]
impl Drop for PageContainer {
    fn drop(&mut self) {
        // SAFETY: balances the retain from `new`.
        unsafe { ffi::oa_cef_mac_release_view(self.0.as_ptr()) }
    }
}

/// The CEF distribution this crate was built against, for tools that stage its files.
pub fn distribution_dir() -> &'static Path {
    Path::new(env!("OPENARC_CEF_DISTRIBUTION"))
}
