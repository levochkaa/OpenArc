//! WebKit pages for the GPUI shell on macOS (docs/gpui-shell.md): a WKWebView in each page's container. No engine
//! loop to attach to: GPUI runs its own, and WebKit's web content runs in its own processes. Every function runs on
//! the main thread.

#![cfg(target_os = "macos")]

use std::ffi::{CStr, CString, c_char, c_int, c_void};

pub type PageId = u64;

/// What a page reports.
#[derive(Clone, Debug, PartialEq)]
pub enum PageEvent {
    Created(PageId),
    AddressChanged(PageId, String),
    TitleChanged(PageId, String),
    LoadingChanged { page: PageId, loading: bool, can_go_back: bool, can_go_forward: bool },
    OpenRequested { opener: PageId, url: String, foreground: bool },
    Closed(PageId),
}

type Sink = Box<dyn Fn(PageEvent)>;

#[repr(C)]
struct Callbacks {
    context: *mut c_void,
    page_created: extern "C" fn(*mut c_void, PageId),
    address_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    title_changed: extern "C" fn(*mut c_void, PageId, *const c_char),
    loading_changed: extern "C" fn(*mut c_void, PageId, bool, bool, bool),
    open_requested: extern "C" fn(*mut c_void, PageId, *const c_char, bool),
    page_closed: extern "C" fn(*mut c_void, PageId),
}

unsafe extern "C" {
    fn oa_webkit_set_callbacks(callbacks: *const Callbacks);
    fn oa_webkit_page_create(parent: *mut c_void, url: *const c_char, hidden: bool) -> PageId;
    fn oa_webkit_page_load(page: PageId, url: *const c_char);
    fn oa_webkit_page_command(page: PageId, command: c_int);
    fn oa_webkit_page_set_hidden(page: PageId, hidden: bool);
    fn oa_webkit_page_set_focus(page: PageId, focus: bool);
    fn oa_webkit_page_close(page: PageId);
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

extern "C" fn page_created(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Created(page));
}
extern "C" fn address_changed(context: *mut c_void, page: PageId, url: *const c_char) {
    sink(context)(PageEvent::AddressChanged(page, text(url)));
}
extern "C" fn title_changed(context: *mut c_void, page: PageId, title: *const c_char) {
    sink(context)(PageEvent::TitleChanged(page, text(title)));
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
extern "C" fn page_closed(context: *mut c_void, page: PageId) {
    sink(context)(PageEvent::Closed(page));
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
    };
    // SAFETY: the layer copies the table; the sink stays leaked for the process.
    unsafe { oa_webkit_set_callbacks(&callbacks) }
}

/// A page filling the `NSView` `parent`, loading `url`; [`PageEvent::Created`] follows.
///
/// # Safety
///
/// `parent` is a live `NSView` in a window of this process.
pub unsafe fn create_page(parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
    let url = CString::new(url).unwrap_or_default();
    // SAFETY: the caller vouches for `parent`.
    let page = unsafe { oa_webkit_page_create(parent, url.as_ptr(), hidden) };
    (page != 0).then_some(page)
}

pub fn load(page: PageId, url: &str) {
    let url = CString::new(url).unwrap_or_default();
    // SAFETY: an id the layer made, or one it ignores.
    unsafe { oa_webkit_page_load(page, url.as_ptr()) }
}

/// 0 back, 1 forward, 2 reload, 3 stop.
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
