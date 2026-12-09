//! Developer Tools docked beside the page (macOS, `shim/openarc_native_devtools_mac.m`), as the AppKit interface
//! docks the window the engine opens them in: a borderless child of the browser window beside the page, with a
//! handle on its inner edge.

use std::ffi::c_void;

/// What a docked tools window tells the shell.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Closed,
    /// The handle dragged to this point of the browser window, from its content's top left.
    Dragged(f64, f64),
    /// A double click on the handle: the first share again.
    Reset,
    /// A side chosen from the handle's menu: 0 right, 1 bottom, 2 left, 3 a window of their own.
    Side(i32),
}

mod ffi {
    use std::ffi::c_void;

    pub type Event = extern "C" fn(*mut c_void, i32, f64, f64);

    unsafe extern "C" {
        pub fn oa_devtools_expect(found: extern "C" fn(*mut c_void, *mut c_void), context: *mut c_void);
        pub fn oa_devtools_dock(tools: *mut c_void, event: Event, context: *mut c_void);
        pub fn oa_devtools_place(
            tools: *mut c_void,
            view: *mut c_void,
            x: f64,
            y: f64,
            width: f64,
            height: f64,
            side: i32,
            radius: f64,
            corners: i32,
        );
        pub fn oa_devtools_watch(
            seen: extern "C" fn(*mut c_void, *mut c_void, *const std::ffi::c_char),
            context: *mut c_void,
        );
        pub fn oa_devtools_rescan();
        pub fn oa_devtools_hide(tools: *mut c_void);
        pub fn oa_devtools_undock(tools: *mut c_void);
    }
}

type Found = Box<dyn FnOnce(Option<usize>)>;

extern "C" fn found(context: *mut c_void, window: *mut c_void) {
    // SAFETY: the box `expect` leaked, given back once.
    let callback = unsafe { Box::from_raw(context as *mut Found) };
    callback((!window.is_null()).then_some(window as usize));
}

/// Waits on the main thread for the tools window the engine opens after a request, up to 3 s; `then` gets it.
pub fn expect(then: impl FnOnce(Option<usize>) + 'static) {
    let context = Box::into_raw(Box::new(Box::new(then) as Found));
    // SAFETY: the context comes back once through `found`, on the main thread.
    unsafe { ffi::oa_devtools_expect(found, context.cast()) };
}

type Seen = Box<dyn Fn(usize, String)>;

extern "C" fn seen(context: *mut c_void, window: *mut c_void, title: *const std::ffi::c_char) {
    // SAFETY: the handler `watch` leaked, alive for the process; the title a C string for the call.
    let (handler, title) = unsafe { (&*(context as *const Seen), std::ffi::CStr::from_ptr(title)) };
    handler(window as usize, title.to_string_lossy().into_owned());
}

/// Tools windows the engine opens without a request (its own page menu's Inspect, or tools that came after
/// [`expect`] stopped waiting): `handler` gets each shown, undocked one with its title, again as the title changes,
/// on the main thread. Set once, for the process.
pub fn watch(handler: impl Fn(usize, String) + 'static) {
    let context = Box::into_raw(Box::new(Box::new(handler) as Seen));
    // SAFETY: the handler lives for the process; the shim calls it on the main thread.
    unsafe { ffi::oa_devtools_watch(seen, context.cast()) };
}

/// Hands every tools window of their own to [`watch`]'s handler again.
pub fn rescan() {
    // SAFETY: walks the app's windows on the main thread.
    unsafe { ffi::oa_devtools_rescan() };
}

/// The handlers of every docked tools window, alive for the process: a window may report after it closed.
type Handler = Box<dyn Fn(Event)>;

extern "C" fn event(context: *mut c_void, kind: i32, x: f64, y: f64) {
    // SAFETY: a handler `dock` leaked, alive for the process.
    let handler = unsafe { &*(context as *const Handler) };
    handler(match kind {
        0 => Event::Closed,
        1 => Event::Dragged(x, y),
        2 => Event::Reset,
        _ => Event::Side(x as i32),
    });
}

/// Docks the tools window `tools` (from [`expect`] or [`watch`]); `handler` hears of it, on the main thread.
///
/// # Safety
///
/// `tools` must be a live window [`expect`] or [`watch`] gave.
pub unsafe fn dock(tools: usize, handler: impl Fn(Event) + 'static) {
    let context = Box::into_raw(Box::new(Box::new(handler) as Handler));
    // SAFETY: the caller vouches for the window; the handler lives for the process.
    unsafe { ffi::oa_devtools_dock(tools as *mut c_void, event, context.cast()) };
}

/// Lays the tools out in the window holding `view`, at a frame from its content's top left; `side` 0 right, 1
/// bottom, 2 left; `corners` the ones to round (1 top left, 2 top right, 4 bottom left, 8 bottom right).
///
/// # Safety
///
/// `tools` must be a docked window still open, `view` a live view, on the main thread.
#[allow(clippy::too_many_arguments)]
pub unsafe fn place(
    tools: usize,
    view: *mut c_void,
    frame: (f64, f64, f64, f64),
    side: i32,
    radius: f64,
    corners: i32,
) {
    let (x, y, width, height) = frame;
    // SAFETY: the caller vouches for both.
    unsafe { ffi::oa_devtools_place(tools as *mut c_void, view, x, y, width, height, side, radius, corners) };
}

/// # Safety
///
/// `tools` must be a docked window still open, on the main thread.
pub unsafe fn hide(tools: usize) {
    // SAFETY: the caller vouches for the window.
    unsafe { ffi::oa_devtools_hide(tools as *mut c_void) };
}

/// # Safety
///
/// `tools` must be a docked window still open, on the main thread.
pub unsafe fn undock(tools: usize) {
    // SAFETY: the caller vouches for the window.
    unsafe { ffi::oa_devtools_undock(tools as *mut c_void) };
}
