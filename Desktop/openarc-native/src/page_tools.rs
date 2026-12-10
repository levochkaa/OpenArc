//! What the shell's page tools need from the system: the locale's way of writing numbers and amounts, Handoff, and
//! notifications (`shim/openarc_native_page_tools_mac.m`). Elsewhere each has a plain stand-in.

use std::sync::OnceLock;

#[cfg(target_os = "macos")]
mod ffi {
    use std::ffi::{c_char, c_void};

    unsafe extern "C" {
        pub fn oa_page_tools_number_separators() -> *mut c_char;
        pub fn oa_page_tools_format_currency(value: f64, code: *const c_char, fraction: i32) -> *mut c_char;
        pub fn oa_page_tools_currency_name(code: *const c_char) -> *mut c_char;
        pub fn oa_page_tools_uses_fahrenheit() -> bool;
        pub fn oa_page_tools_time_zone() -> *mut c_char;
        pub fn oa_page_tools_language() -> *mut c_char;
        pub fn oa_page_tools_short_time(minute_of_day: i32) -> *mut c_char;
        pub fn oa_page_tools_set_activity(view: *mut c_void, url: *const c_char, title: *const c_char);
        pub fn oa_page_tools_handle_links(open: extern "C" fn(*const c_char));
        pub fn oa_page_tools_capture_links();
        pub fn oa_page_tools_capture_launch_links();
        pub fn oa_page_tools_request_notifications();
        pub fn oa_page_tools_watch_sheet(
            view: *mut c_void,
            condition: *const c_char,
            frequency: i32,
            minute: i32,
            existing: bool,
            intelligence: bool,
            done: extern "C" fn(*mut c_void, i32, *const c_char, i32, i32),
            context: *mut c_void,
        );
        pub fn oa_page_tools_boost_description_sheet(
            view: *mut c_void,
            host: *const c_char,
            unavailable: *const c_char,
            create: extern "C" fn(*mut c_void, *const c_char, *mut c_void),
            release: extern "C" fn(*mut c_void),
            context: *mut c_void,
        );
        pub fn oa_page_tools_boost_description_finish(sheet: *mut c_void, error: *const c_char) -> bool;
        pub fn oa_page_tools_watch_capture_drag(
            view: *mut c_void,
            callback: extern "C" fn(*mut c_void, i32, f64, f64) -> bool,
            context: *mut c_void,
        );
        pub fn oa_page_tools_watch_page_top_drag(
            view: *mut c_void,
            callback: extern "C" fn(*mut c_void, f64, f64) -> bool,
            context: *mut c_void,
        );
        pub fn oa_page_tools_begin_file_drag(
            view: *mut c_void,
            path: *const c_char,
            png: *const u8,
            length: usize,
            side: f64,
        ) -> bool;
        pub fn oa_page_tools_begin_link_drag(
            view: *mut c_void,
            url: *const c_char,
            title: *const c_char,
            png: *const u8,
            length: usize,
        ) -> bool;
        pub fn oa_page_tools_notify(
            identifier: *const c_char,
            title: *const c_char,
            body: *const c_char,
            url: *const c_char,
        );
    }
}

/// A string the shim allocated, taken over and freed.
#[cfg(target_os = "macos")]
fn take(pointer: *mut std::ffi::c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    // SAFETY: the shim returned a NUL-terminated string from strdup; it is freed after the copy.
    let text = unsafe { std::ffi::CStr::from_ptr(pointer) }.to_string_lossy().into_owned();
    unsafe { crate::ffi::oa_native_free(pointer.cast()) };
    Some(text)
}

#[cfg(target_os = "macos")]
fn c_string(text: &str) -> std::ffi::CString {
    std::ffi::CString::new(text.replace('\0', "")).unwrap_or_default()
}

/// The locale's thousands separator and decimal mark.
pub fn number_separators() -> (String, String) {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no arguments; the answer is ours to free.
        if let Some(text) = take(unsafe { ffi::oa_page_tools_number_separators() })
            && let Some((grouping, decimal)) = text.split_once('\n')
        {
            return (grouping.to_owned(), decimal.to_owned());
        }
    }
    (",".to_owned(), ".".to_owned())
}

/// An amount of the currency `code` as the locale writes it, at most `fraction` digits after the mark.
pub fn format_currency(value: f64, code: &str, fraction: i32) -> String {
    #[cfg(target_os = "macos")]
    {
        let code = c_string(code);
        // SAFETY: a valid C string; the answer is ours to free.
        if let Some(text) = take(unsafe { ffi::oa_page_tools_format_currency(value, code.as_ptr(), fraction) }) {
            return text;
        }
    }
    format!("{value:.*} {code}", fraction.max(0) as usize)
}

/// The currency's name, as "US Dollar", or its code.
pub fn currency_name(code: &str) -> String {
    #[cfg(target_os = "macos")]
    {
        let raw = c_string(code);
        // SAFETY: a valid C string; the answer is ours to free.
        if let Some(text) = take(unsafe { ffi::oa_page_tools_currency_name(raw.as_ptr()) }) {
            return text;
        }
    }
    code.to_owned()
}

/// Whether temperatures show in Fahrenheit.
pub fn uses_fahrenheit() -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments.
    unsafe {
        ffi::oa_page_tools_uses_fahrenheit()
    }
    #[cfg(not(target_os = "macos"))]
    false
}

/// The system's time zone, as "Europe/Moscow".
pub fn time_zone() -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no arguments; the answer is ours to free.
        take(unsafe { ffi::oa_page_tools_time_zone() })
    }
    #[cfg(not(target_os = "macos"))]
    {
        std::env::var("TZ")
            .ok()
            .or_else(|| std::fs::read_to_string("/etc/timezone").ok().map(|zone| zone.trim().to_owned()))
    }
}

/// The locale's language code, as "en".
pub fn language() -> String {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no arguments; the answer is ours to free.
        if let Some(language) = take(unsafe { ffi::oa_page_tools_language() }) {
            return language;
        }
    }
    std::env::var("LANG").ok().and_then(|lang| lang.get(..2).map(str::to_owned)).unwrap_or_else(|| "en".to_owned())
}

/// A time of day, in minutes from midnight, as the locale writes a short time ("4:10 PM").
pub fn short_time(minute_of_day: i32) -> String {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no pointers; the answer is ours to free.
        if let Some(text) = take(unsafe { ffi::oa_page_tools_short_time(minute_of_day) }) {
            return text;
        }
    }
    format!("{}:{:02}", minute_of_day / 60, minute_of_day % 60)
}

/// macOS: the window holding `view` offers `page` (address and title) to the person's other devices through
/// Handoff, or nothing for `None`.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn set_activity(view: *mut std::ffi::c_void, page: Option<(&str, &str)>) {
    let strings = page.map(|(url, title)| (c_string(url), c_string(title)));
    let (url, title) =
        strings.as_ref().map_or((std::ptr::null(), c"".as_ptr()), |(url, title)| (url.as_ptr(), title.as_ptr()));
    // SAFETY: the caller vouches for the view; the strings outlive the call.
    unsafe { ffi::oa_page_tools_set_activity(view, url, title) }
}

type LinkHandler = Box<dyn Fn(String) + Send + Sync>;

fn link_handler() -> &'static OnceLock<LinkHandler> {
    static HANDLER: OnceLock<LinkHandler> = OnceLock::new();
    &HANDLER
}

#[cfg(target_os = "macos")]
extern "C" fn open_link(url: *const std::ffi::c_char) {
    if url.is_null() {
        return;
    }
    // SAFETY: the shim passes a NUL-terminated string that lives through the call.
    let url = unsafe { std::ffi::CStr::from_ptr(url) }.to_string_lossy().into_owned();
    if let Some(handler) = link_handler().get() {
        handler(url);
    }
}

/// From now on, web links in `GetURL` Apple events wait for [`handle_links`]: called before the engine starts, as the
/// link that starts the app comes before any delegate could take it (macOS).
pub fn capture_launch_links() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; main thread.
    unsafe {
        ffi::oa_page_tools_capture_launch_links();
    }
}

/// From now on, links other apps open with the app and pages other devices hand over wait for [`handle_links`]
/// instead of going to the app's delegate: the link that starts the app comes before the first window (macOS).
pub fn capture_links() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; main thread.
    unsafe {
        ffi::oa_page_tools_capture_links();
    }
}

/// Links other apps open with the app (web pages, files, OpenArc's own links), pages handed over from the person's
/// other devices (Handoff) and the pages of clicked Notify Me notifications go to `handler`, on the main thread. The
/// first handler stays.
pub fn handle_links(handler: impl Fn(String) + Send + Sync + 'static) {
    if link_handler().set(Box::new(handler)).is_err() {
        return;
    }
    #[cfg(target_os = "macos")]
    // SAFETY: a function that lives as long as the process.
    unsafe {
        ffi::oa_page_tools_handle_links(open_link)
    }
}

/// Asks the person for leave to show notifications, once they have something to be told.
pub fn request_notifications() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments.
    unsafe {
        ffi::oa_page_tools_request_notifications()
    }
}

/// Shows a notification, when the person allowed them; a click opens `url` through [`handle_links`].
pub fn notify(identifier: &str, title: &str, body: &str, url: &str) {
    #[cfg(target_os = "macos")]
    {
        let [identifier, title, body, url] = [identifier, title, body, url].map(c_string);
        // SAFETY: valid C strings that outlive the call.
        unsafe { ffi::oa_page_tools_notify(identifier.as_ptr(), title.as_ptr(), body.as_ptr(), url.as_ptr()) }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (identifier, title, body, url);
}

/// What Notify Me's sheet was left with.
#[derive(Clone, Debug, PartialEq)]
pub enum WatchSheetAnswer {
    Cancel,
    /// Done: what to look for, the frequency's place in the menu (hourly, every 6 hours, daily) and the minute of
    /// the day a daily check runs at.
    Save {
        condition: String,
        frequency: usize,
        minute: i32,
    },
    /// Stop Notifying.
    Stop,
}

/// macOS: Notify Me's sheet over the window holding `view`, filled with a watch's `condition`, `frequency` and
/// `minute`; `existing` adds Stop Notifying, and without `intelligence` it says that any change is told. `done` gets
/// the answer, or nothing when the window shows another sheet.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn watch_sheet(
    view: *mut std::ffi::c_void,
    condition: &str,
    frequency: usize,
    minute: i32,
    existing: bool,
    intelligence: bool,
    done: impl FnOnce(WatchSheetAnswer) + 'static,
) {
    use std::ffi::{CStr, c_char, c_void};
    extern "C" fn finish(context: *mut c_void, choice: i32, condition: *const c_char, frequency: i32, minute: i32) {
        // SAFETY: the box `watch_sheet` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(WatchSheetAnswer)>>()) };
        // SAFETY: the shim passes a NUL-terminated string that lives through the call.
        let condition = unsafe { CStr::from_ptr(condition) }.to_string_lossy().into_owned();
        match choice {
            0 => done(WatchSheetAnswer::Cancel),
            1 => done(WatchSheetAnswer::Save { condition, frequency: frequency.max(0) as usize, minute }),
            2 => done(WatchSheetAnswer::Stop),
            _ => {}
        }
    }
    let condition = c_string(condition);
    let done: Box<Box<dyn FnOnce(WatchSheetAnswer)>> = Box::new(Box::new(done));
    // SAFETY: the caller vouches for `view`; the string lives through the call, which copies it; the box comes back
    // once through `finish`.
    unsafe {
        ffi::oa_page_tools_watch_sheet(
            view,
            condition.as_ptr(),
            frequency as i32,
            minute,
            existing,
            intelligence,
            finish,
            Box::into_raw(done).cast(),
        )
    }
}

/// A Create of New Boost from Description's sheet, which the sheet waits on.
#[cfg(target_os = "macos")]
pub struct BoostSheetRequest(*mut std::ffi::c_void);

#[cfg(target_os = "macos")]
impl BoostSheetRequest {
    /// Answers it on the main thread: `None` closes the sheet, an error shows there. False when the person closed the
    /// sheet meanwhile, so the Boost is no longer wanted.
    pub fn finish(self, error: Option<&str>) -> bool {
        let error = error.map(c_string);
        let sheet = self.0;
        std::mem::forget(self);
        // SAFETY: the sheet the shim handed over with the request, given back once.
        unsafe { ffi::oa_page_tools_boost_description_finish(sheet, error.as_ref().map_or(std::ptr::null(), |e| e.as_ptr())) }
    }
}

#[cfg(target_os = "macos")]
impl Drop for BoostSheetRequest {
    fn drop(&mut self) {
        // SAFETY: as in `finish`; a request dropped unanswered leaves the sheet as the person left it.
        unsafe { ffi::oa_page_tools_boost_description_finish(self.0, c"".as_ptr()) };
    }
}

/// macOS: New Boost from Description's sheet for `host` over the window holding `view`. `unavailable` says why
/// Apple Intelligence cannot write the Boost, which leaves Create off; otherwise Create hands `create` the request,
/// and the sheet shows it working until the request is answered.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn boost_description_sheet(
    view: *mut std::ffi::c_void,
    host: &str,
    unavailable: Option<&str>,
    create: impl FnMut(String, BoostSheetRequest) + 'static,
) {
    use std::ffi::{CStr, c_char, c_void};
    type Create = Box<dyn FnMut(String, BoostSheetRequest)>;
    extern "C" fn created(context: *mut c_void, request: *const c_char, sheet: *mut c_void) {
        // SAFETY: the box `boost_description_sheet` leaked, alive until `release`.
        let create = unsafe { &mut *context.cast::<Create>() };
        // SAFETY: the shim passes a NUL-terminated string that lives through the call.
        let request = unsafe { CStr::from_ptr(request) }.to_string_lossy().into_owned();
        create(request, BoostSheetRequest(sheet));
    }
    extern "C" fn release(context: *mut c_void) {
        // SAFETY: the box `boost_description_sheet` leaked, handed back once.
        drop(unsafe { Box::from_raw(context.cast::<Create>()) });
    }
    let host = c_string(host);
    let unavailable = unavailable.map(c_string);
    let create: Box<Create> = Box::new(Box::new(create));
    // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them; the box comes
    // back once through `release`.
    unsafe {
        ffi::oa_page_tools_boost_description_sheet(
            view,
            host.as_ptr(),
            unavailable.as_ref().map_or(std::ptr::null(), |text| text.as_ptr()),
            created,
            release,
            Box::into_raw(create).cast(),
        )
    }
}

/// A step of a Shift-Command drag over the window's page, at a point in the window from its top left.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum CaptureDrag {
    /// A press with exactly Shift-Command: the handler answers whether to take it from the page.
    Press,
    /// The pointer moved 4 pt: the drag begins at the press.
    Begin,
    Move,
    End,
}

/// macOS: watches the window holding `view` for Shift-Command drags (`BrowserRootView.installCaptureDragMonitor`): a
/// press with exactly those keys goes to `handler` before the page, which answers whether to take it; the drag's
/// steps follow. A press that never moved goes to the page after all. The handler lives as long as the app.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn watch_capture_drag(
    view: *mut std::ffi::c_void,
    handler: impl Fn(CaptureDrag, f64, f64) -> bool + 'static,
) {
    type Handler = Box<dyn Fn(CaptureDrag, f64, f64) -> bool>;
    extern "C" fn call(context: *mut std::ffi::c_void, kind: i32, x: f64, y: f64) -> bool {
        // SAFETY: the handler leaked below, called on the main thread only.
        let handler = unsafe { &*context.cast::<Handler>() };
        let kind = match kind {
            0 => CaptureDrag::Press,
            1 => CaptureDrag::Begin,
            2 => CaptureDrag::Move,
            _ => CaptureDrag::End,
        };
        handler(kind, x, y)
    }
    let handler: Box<Handler> = Box::new(Box::new(handler));
    // SAFETY: the caller vouches for `view`; the handler is never freed, as the event monitor keeps it.
    unsafe { ffi::oa_page_tools_watch_capture_drag(view, call, Box::into_raw(handler).cast()) }
}

/// macOS: lets the top of the pages in the window holding `view` move the window (`BrowserPageTopWindowDrag`): a
/// press without keys on a page where `region` answers true (a point in the window from its top left) moves the window
/// once the pointer has moved 3 pt; a press that never moved goes to the page after all. The region lives as long as
/// the app.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn watch_page_top_drag(view: *mut std::ffi::c_void, region: impl Fn(f64, f64) -> bool + 'static) {
    type Region = Box<dyn Fn(f64, f64) -> bool>;
    extern "C" fn call(context: *mut std::ffi::c_void, x: f64, y: f64) -> bool {
        // SAFETY: the region leaked below, called on the main thread only.
        let region = unsafe { &*context.cast::<Region>() };
        region(x, y)
    }
    let region: Box<Region> = Box::new(Box::new(region));
    // SAFETY: the caller vouches for `view`; the region is never freed, as the event monitor keeps it.
    unsafe { ffi::oa_page_tools_watch_page_top_drag(view, call, Box::into_raw(region).cast()) }
}

/// macOS: starts dragging the downloaded file at `path` out of the window holding `view`, with the pointer's drag
/// being handled; wherever it lands gets a copy. `picture` (PNG) shows while it is dragged, `side` points a side, or
/// the file's icon without one. False when it cannot.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread, while a mouse event is handled.
#[cfg(target_os = "macos")]
pub unsafe fn begin_file_drag(view: *mut std::ffi::c_void, path: &str, picture: Option<&[u8]>, side: f64) -> bool {
    let path = c_string(path);
    let (png, length) = picture.map_or((std::ptr::null(), 0), |picture| (picture.as_ptr(), picture.len()));
    // SAFETY: the caller vouches for `view`; the string and bytes live through the call, which copies them.
    unsafe { ffi::oa_page_tools_begin_file_drag(view, path.as_ptr(), png, length, side) }
}

/// macOS: starts dragging the page's link (`url`, `title`, its icon as PNG) out of the window holding `view`, with
/// the pointer's drag being handled; false when it cannot.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread, while a mouse event is handled.
#[cfg(target_os = "macos")]
pub unsafe fn begin_link_drag(view: *mut std::ffi::c_void, url: &str, title: &str, icon: Option<&[u8]>) -> bool {
    let (url, title) = (c_string(url), c_string(title));
    let (png, length) = icon.map_or((std::ptr::null(), 0), |icon| (icon.as_ptr(), icon.len()));
    // SAFETY: the caller vouches for `view`; the strings and bytes live through the call, which copies them.
    unsafe { ffi::oa_page_tools_begin_link_drag(view, url.as_ptr(), title.as_ptr(), png, length) }
}
