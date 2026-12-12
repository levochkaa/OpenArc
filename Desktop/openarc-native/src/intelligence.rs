//! Apple Intelligence: the on-device model behind Summarize, New Boost from Description, Notify Me's judgement and the
//! Max features. FoundationModels is Swift only and the shell builds without Swift, so on the Mac the app the shell
//! runs in answers (`shim/openarc_native_intelligence_mac.m`, `BrowserGPUIIntelligence.swift`) with the AppKit
//! interface's own prompts. Windows and Linux have no such model: there every feature shows what happens without it.
//! Nothing leaves the computer.

/// Whether the model can answer now.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Availability {
    Available,
    /// Apple Intelligence is off in System Settings.
    NotEnabled,
    /// The model is still downloading or getting ready.
    NotReady,
    /// This Mac cannot run Apple Intelligence.
    NotEligible,
    /// No such model here: Windows, Linux, or a shell outside the Mac app.
    Unsupported,
}

impl Availability {
    pub fn is_available(self) -> bool {
        self == Availability::Available
    }
}

/// How a streamed answer goes on.
#[derive(Clone, Debug, PartialEq)]
pub enum StreamEvent {
    /// All of the text so far.
    Partial(String),
    /// The end: `None`, or why it stopped.
    Finished(Option<String>),
}

/// A streamed answer; dropping it stops the model.
pub struct Stream {
    #[cfg(target_os = "macos")]
    handle: *mut std::ffi::c_void,
}

impl Drop for Stream {
    fn drop(&mut self) {
        #[cfg(target_os = "macos")]
        // SAFETY: the handle `oa_intelligence_stream` returned, given back once, on the main thread it came from.
        unsafe {
            mac::oa_intelligence_cancel(self.handle)
        };
    }
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{CStr, c_char, c_void};

    unsafe extern "C" {
        pub fn oa_intelligence_availability() -> *mut c_char;
        pub fn oa_intelligence_unavailable_message() -> *mut c_char;
        pub fn oa_intelligence_open_settings();
        pub fn oa_intelligence_script(name: *const c_char) -> *mut c_char;
        pub fn oa_intelligence_run(
            task: *const c_char,
            request: *const c_char,
            done: extern "C" fn(*mut c_void, *const c_char, *const c_char),
            context: *mut c_void,
        );
        pub fn oa_intelligence_stream(
            task: *const c_char,
            request: *const c_char,
            partial: extern "C" fn(*mut c_void, *const c_char),
            finished: extern "C" fn(*mut c_void, *const c_char),
            release: extern "C" fn(*mut c_void),
            context: *mut c_void,
        ) -> *mut c_void;
        pub fn oa_intelligence_cancel(handle: *mut c_void);
    }

    /// A string the shim allocated, taken over and freed.
    pub fn take(pointer: *mut c_char) -> Option<String> {
        if pointer.is_null() {
            return None;
        }
        // SAFETY: the shim returned a NUL-terminated string from strdup; it is freed after the copy.
        let text = unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned();
        unsafe { crate::ffi::oa_native_free(pointer.cast()) };
        Some(text)
    }

    /// A string the shim lends for a call, or `None` for NULL.
    pub fn borrowed(pointer: *const c_char) -> Option<String> {
        // SAFETY: the shim passes NULL or a NUL-terminated string that lives through the call.
        (!pointer.is_null()).then(|| unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned())
    }

    pub fn c_string(text: &str) -> std::ffi::CString {
        std::ffi::CString::new(text.replace('\0', "")).unwrap_or_default()
    }
}

/// Whether the model can answer now; asked each time, as Apple Intelligence can be turned on or off meanwhile.
pub fn availability() -> Availability {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no arguments; the answer is ours to free.
        match mac::take(unsafe { mac::oa_intelligence_availability() }).as_deref() {
            Some("available") => Availability::Available,
            Some("notEnabled") => Availability::NotEnabled,
            Some("notReady") => Availability::NotReady,
            Some("notEligible") => Availability::NotEligible,
            _ => Availability::Unsupported,
        }
    }
    #[cfg(not(target_os = "macos"))]
    Availability::Unsupported
}

/// What Settings and the sheets say while the model cannot run, in the Mac app's words; `None` while it can, and
/// where there is no model.
pub fn unavailable_message() -> Option<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; the answer is ours to free.
    let message = mac::take(unsafe { mac::oa_intelligence_unavailable_message() });
    #[cfg(not(target_os = "macos"))]
    let message = None;
    message
}

/// System Settings at Apple Intelligence & Siri.
pub fn open_settings() {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments.
    unsafe {
        mac::oa_intelligence_open_settings()
    };
}

/// A script a task reads the page with, by name ("boostOutline"), as the Mac app runs it.
pub fn script(name: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    let script = {
        let name = mac::c_string(name);
        // SAFETY: the string lives through the call; the answer is ours to free.
        mac::take(unsafe { mac::oa_intelligence_script(name.as_ptr()) })
    };
    #[cfg(not(target_os = "macos"))]
    let script = {
        let _ = name;
        None
    };
    script
}

/// Runs `task` on `request` (JSON) and hands `done` the answer (JSON) or why there is none (`None` when the task or
/// the request was wrong, or there is no model), once, on the main thread.
pub fn run(task: &str, request: &str, done: impl FnOnce(Result<String, Option<String>>) + Send + 'static) {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{c_char, c_void};
        type Done = Box<dyn FnOnce(Result<String, Option<String>>) + Send>;
        extern "C" fn finish(context: *mut c_void, answer: *const c_char, error: *const c_char) {
            // SAFETY: the box `run` leaked, handed back once.
            let done = unsafe { Box::from_raw(context.cast::<Done>()) };
            done(mac::borrowed(answer).ok_or_else(|| mac::borrowed(error)));
        }
        let (task, request) = (mac::c_string(task), mac::c_string(request));
        let done: Box<Done> = Box::new(Box::new(done));
        // SAFETY: the strings live through the call, which copies them; the box comes back once through `finish`.
        unsafe { mac::oa_intelligence_run(task.as_ptr(), request.as_ptr(), finish, Box::into_raw(done).cast()) };
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (task, request);
        done(Err(None));
    }
}

/// `run`, waiting for the answer: call it off the main thread, which delivers the answer.
pub fn run_blocking(task: &str, request: &str) -> Result<String, Option<String>> {
    let (sender, receiver) = std::sync::mpsc::channel();
    run(task, request, move |answer| {
        let _ = sender.send(answer);
    });
    receiver.recv().unwrap_or(Err(None))
}

/// Streams the text `task` writes for `request` (JSON) to `event`, on the main thread: `Partial`s, then one
/// `Finished`. `None` where there is no model. Call it on the main thread.
pub fn stream(task: &str, request: &str, event: impl FnMut(StreamEvent) + 'static) -> Option<Stream> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::{c_char, c_void};
        type Handler = Box<dyn FnMut(StreamEvent)>;
        extern "C" fn partial(context: *mut c_void, text: *const c_char) {
            // SAFETY: the box `stream` leaked, alive until `release`.
            let handler = unsafe { &mut *context.cast::<Handler>() };
            handler(StreamEvent::Partial(mac::borrowed(text).unwrap_or_default()));
        }
        extern "C" fn finished(context: *mut c_void, error: *const c_char) {
            // SAFETY: as in `partial`.
            let handler = unsafe { &mut *context.cast::<Handler>() };
            handler(StreamEvent::Finished(mac::borrowed(error)));
        }
        extern "C" fn release(context: *mut c_void) {
            // SAFETY: the box `stream` leaked, handed back once.
            drop(unsafe { Box::from_raw(context.cast::<Handler>()) });
        }
        if availability() == Availability::Unsupported {
            return None;
        }
        let (task, request) = (mac::c_string(task), mac::c_string(request));
        let handler: Box<Handler> = Box::new(Box::new(event));
        // SAFETY: the strings live through the call, which copies them; the box comes back once through `release`.
        let handle = unsafe {
            mac::oa_intelligence_stream(
                task.as_ptr(),
                request.as_ptr(),
                partial,
                finished,
                release,
                Box::into_raw(handler).cast(),
            )
        };
        Some(Stream { handle })
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (task, request, event);
        None
    }
}

/// An event a 5-Second Preview follows, of any view of the app's windows.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InputEvent {
    /// The modifier keys changed: whether Shift is held.
    Modifiers {
        shift: bool,
    },
    /// A key went down; `escape` for Escape.
    Key {
        escape: bool,
    },
    Scroll,
    /// A click at a point of the window's content, from its top left.
    Click {
        x: f64,
        y: f64,
    },
}

/// Calls `handler` with each [`InputEvent`] of the app's windows and their window numbers, on the main thread, before
/// the window has it; `true` from it keeps the event from the window. Once per app; nothing outside the Mac.
pub fn watch_input(handler: impl Fn(InputEvent, i64) -> bool + 'static) {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::c_void;
        type Handler = Box<dyn Fn(InputEvent, i64) -> bool>;
        unsafe extern "C" {
            fn oa_max_watch_events(
                callback: extern "C" fn(*mut c_void, i32, bool, bool, std::ffi::c_long, f64, f64) -> bool,
                context: *mut c_void,
            );
        }
        extern "C" fn call(
            context: *mut c_void,
            kind: i32,
            shift: bool,
            escape: bool,
            window: std::ffi::c_long,
            x: f64,
            y: f64,
        ) -> bool {
            // SAFETY: the box `watch_input` leaked, alive for the app's life.
            let handler = unsafe { &*context.cast::<Handler>() };
            let event = match kind {
                1 => InputEvent::Key { escape },
                2 => InputEvent::Scroll,
                3 => InputEvent::Click { x, y },
                _ => InputEvent::Modifiers { shift },
            };
            handler(event, i64::from(window))
        }
        let handler: Box<Handler> = Box::new(Box::new(handler));
        // SAFETY: the box lives as long as the app; the shim calls back on the main thread.
        unsafe { oa_max_watch_events(call, Box::into_raw(handler).cast()) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = handler;
}

/// Whether Shift is held when the native page reports a hovered link.
pub fn shift_down() -> bool {
    #[cfg(target_os = "macos")]
    {
        unsafe extern "C" {
            fn oa_max_shift_down() -> bool;
        }
        // SAFETY: no arguments; reads the keyboard's state.
        unsafe { oa_max_shift_down() }
    }
    #[cfg(target_os = "windows")]
    {
        use windows_sys::Win32::UI::Input::KeyboardAndMouse::{GetKeyState, VK_SHIFT};
        // SAFETY: reads the keyboard state for the calling thread.
        unsafe { GetKeyState(VK_SHIFT as i32) < 0 }
    }
    #[cfg(target_os = "linux")]
    {
        unsafe extern "C" {
            fn oa_native_x11_shift_down() -> i32;
        }
        // SAFETY: no arguments, called on the UI thread.
        unsafe { oa_native_x11_shift_down() == 1 }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows", target_os = "linux")))]
    false
}
