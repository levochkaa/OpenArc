//! OpenArc's Chrome engine for the GPUI shell (docs/chrome-engine.md, docs/gpui-shell.md): Chrome's own
//! framework with OpenArc's layer, driven through the contract in `Sources/Browser/ChromeEngine`.
//! macOS only for now; every function runs on the main thread.

#![cfg(target_os = "macos")]

use std::ffi::{CStr, CString, c_char, c_int, c_void};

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
    OpenRequested {
        opener: PageId,
        url: String,
        foreground: bool,
    },
    /// Chrome opened a page with its contents (a link with `target`, `window.open`); it waits for a place.
    Opened {
        opener: PageId,
        page: PageId,
        url: String,
        foreground: bool,
    },
    Focused(PageId),
    Closed(PageId),
    AllClosed,
}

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
}

unsafe extern "C" {
    fn oa_chrome_load(framework_binary: *const c_char) -> bool;
    fn oa_chrome_main(
        argc: c_int,
        argv: *const *const c_char,
        callbacks: *const Callbacks,
        ready: extern "C" fn(*mut c_void),
        ready_context: *mut c_void,
    ) -> c_int;
    fn oa_chrome_page_create(parent: *mut c_void, url: *const c_char, hidden: bool) -> PageId;
    fn oa_chrome_page_attach(page: PageId, parent: *mut c_void) -> bool;
    fn oa_chrome_page_load(page: PageId, url: *const c_char);
    fn oa_chrome_page_command(page: PageId, command: c_int);
    fn oa_chrome_page_set_hidden(page: PageId, hidden: bool);
    fn oa_chrome_page_set_focus(page: PageId, focus: bool);
    fn oa_chrome_page_close(page: PageId);
    fn oa_chrome_quit();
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
extern "C" fn page_focused(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Focused(page));
}
extern "C" fn page_closed(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Closed(page));
}
extern "C" fn all_pages_closed(context: *mut c_void) {
    sink(context)(PageEvent::AllClosed);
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

/// Runs the process on Chrome's framework, start to quit, and returns the exit code. `ready` runs on the
/// main thread once Chrome's browser process is up; `sink` receives every page's events.
pub fn run(args: &[String], sink: impl Fn(PageEvent) + 'static, ready: impl FnOnce() + 'static) -> i32 {
    let sink: Box<Sink> = Box::new(Box::new(sink));
    let callbacks = Callbacks {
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
        page_opened,
    };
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

/// Makes a page for a tab inside `parent`, an NSView it fills.
///
/// # Safety
///
/// `parent` must be a live NSView.
pub unsafe fn create_page(parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
    let url = CString::new(url).unwrap_or_default();
    // SAFETY: the caller vouches for `parent`.
    let page = unsafe { oa_chrome_page_create(parent, url.as_ptr(), hidden) };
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

/// Closes every page and asks Chrome to quit; [`run`] returns once it has.
pub fn quit() {
    // SAFETY: on the main thread.
    unsafe { oa_chrome_quit() }
}
