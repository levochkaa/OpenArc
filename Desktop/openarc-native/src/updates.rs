//! Updates: Sparkle and the AppKit interface's update policy (the feed, channel and edition, automatic updates only
//! on Wi-Fi) live in the Mac app the shell runs in (`shim/openarc_native_updates_mac.m`, `BrowserGPUIUpdates.swift`),
//! which reports the toast the shell draws over its dock. Windows, Linux and a shell outside the Mac app have none.

/// The toast's title and its button's.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Toast {
    pub title: String,
    pub action: String,
}

#[cfg(target_os = "macos")]
mod mac {
    use std::ffi::{c_char, c_void};

    unsafe extern "C" {
        pub fn oa_updates_start(
            changed: extern "C" fn(*mut c_void, *const c_char, *const c_char),
            context: *mut c_void,
        ) -> bool;
        pub fn oa_updates_perform_toast_action();
        pub fn oa_updates_check();
        pub fn oa_updates_installing() -> bool;
        pub fn oa_updates_bundle_replaced() -> bool;
        pub fn oa_updates_set_automatic(enabled: bool);
        pub fn oa_updates_set_media_active(active: bool);
        pub fn oa_updates_set_downloading(downloading: bool);
    }
}

#[cfg(target_os = "macos")]
type Changed = Box<dyn Fn(Option<Toast>)>;

#[cfg(target_os = "macos")]
extern "C" fn changed(context: *mut std::ffi::c_void, title: *const std::ffi::c_char, action: *const std::ffi::c_char) {
    let text = |pointer: *const std::ffi::c_char| {
        // SAFETY: NUL-terminated UTF-8 the bridge passes for the call, or NULL.
        (!pointer.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(pointer) }.to_string_lossy().into_owned())
    };
    let toast = text(title).zip(text(action)).map(|(title, action)| Toast { title, action });
    // SAFETY: the box `start` leaked, alive for the process.
    let changed = unsafe { &*(context as *const Changed) };
    changed(toast);
}

/// Starts the updater on the main thread; `changed` hears of the toast now and each time it changes, on the main
/// thread. False where there is no updater.
pub fn start(changed_toast: impl Fn(Option<Toast>) + 'static) -> bool {
    #[cfg(target_os = "macos")]
    {
        let context = Box::into_raw(Box::new(Box::new(changed_toast) as Changed));
        // SAFETY: the context lives for the process; the bridge calls back on the main thread.
        let started = unsafe { mac::oa_updates_start(changed, context.cast()) };
        if !started {
            // SAFETY: the box just leaked, which nothing else holds.
            drop(unsafe { Box::from_raw(context) });
        }
        started
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = changed_toast;
        false
    }
}

/// The toast's button: restart into the downloaded update, or open its download.
pub fn perform_toast_action() {
    #[cfg(target_os = "macos")]
    // SAFETY: on the main thread, as every call here.
    unsafe {
        mac::oa_updates_perform_toast_action()
    };
}

/// OpenArc ▸ Check for Updates…, in Sparkle's own window.
pub fn check() {
    #[cfg(target_os = "macos")]
    // SAFETY: on the main thread.
    unsafe {
        mac::oa_updates_check()
    };
}

/// Sparkle is quitting the app to put an update in place; nothing should ask to stay.
pub fn installing() -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: on the main thread.
    return unsafe { mac::oa_updates_installing() };
    #[cfg(not(target_os = "macos"))]
    false
}

/// The Mac app was replaced on disk while it runs: no new page process starts until a relaunch, which the update
/// toast offers, so a crash page says so in place of its error code.
pub fn bundle_replaced() -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: on the main thread.
    return unsafe { mac::oa_updates_bundle_replaced() };
    #[cfg(not(target_os = "macos"))]
    false
}

/// The toast's Automatic Updates checkbox and Settings' switch: the updater checks and downloads on its own on Wi-Fi.
pub fn set_automatic(enabled: bool) {
    #[cfg(target_os = "macos")]
    // SAFETY: on the main thread.
    unsafe {
        mac::oa_updates_set_automatic(enabled)
    };
    #[cfg(not(target_os = "macos"))]
    let _ = enabled;
}

/// Whether a tab plays media, has a video in Picture in Picture or records: Sparkle's downloaded update waits for it to
/// stop before it installs while the computer is idle (`BrowserUpdateController`).
pub fn set_media_active(active: bool) {
    #[cfg(target_os = "macos")]
    // SAFETY: on the main thread.
    unsafe {
        mac::oa_updates_set_media_active(active)
    };
    #[cfg(not(target_os = "macos"))]
    let _ = active;
}

/// Whether a download is under way: the update waits for it too, since the relaunch would cut it off.
pub fn set_downloading(downloading: bool) {
    #[cfg(target_os = "macos")]
    // SAFETY: on the main thread.
    unsafe {
        mac::oa_updates_set_downloading(downloading)
    };
    #[cfg(not(target_os = "macos"))]
    let _ = downloading;
}
