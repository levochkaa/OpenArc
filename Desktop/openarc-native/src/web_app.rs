//! An installed site's own app on macOS (`shim/openarc_native_web_app_mac.m`): its information sheet, its icon in
//! the Dock and opening its page in the browser; and installing a site from the browser window: the question, the
//! icon's picture and opening the new app.

use std::ffi::{CString, c_char, c_void};

unsafe extern "C" {
    fn oa_native_info_sheet(view: *mut c_void, title: *const c_char, message: *const c_char, button: *const c_char);
    fn oa_native_set_application_icon(bundle_path: *const c_char, size: f64);
    fn oa_native_open_url_with_application(url: *const c_char, application_path: *const c_char);
    fn oa_native_send_action(selector: *const c_char);
    #[allow(clippy::too_many_arguments)]
    fn oa_native_web_app_install_prompt(
        view: *mut c_void,
        title: *const c_char,
        message: *const c_char,
        install: *const c_char,
        cancel: *const c_char,
        name: *const c_char,
        placeholder: *const c_char,
        done: extern "C" fn(*mut c_void, *const c_char),
        context: *mut c_void,
    );
    fn oa_native_web_app_icon_png(
        bytes: *const u8,
        length: usize,
        done: extern "C" fn(*mut c_void, *const u8, usize),
        context: *mut c_void,
    );
    fn oa_native_web_app_installed(bundle_path: *const c_char, activate: bool);
}

/// An informational sheet on `view`'s window with one button.
///
/// # Safety
///
/// `view` must be a live NSView, on the main thread.
pub unsafe fn info_sheet(view: *mut c_void, title: &str, message: &str, button: &str) {
    let text = |value: &str| CString::new(value).unwrap_or_default();
    let (title, message, button) = (text(title), text(message), text(button));
    // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them.
    unsafe { oa_native_info_sheet(view, title.as_ptr(), message.as_ptr(), button.as_ptr()) };
}

/// The Dock shows the icon of the bundle at `bundle_path`, `size` points square, for this process.
pub fn set_application_icon(bundle_path: &str, size: f64) {
    if let Ok(path) = CString::new(bundle_path) {
        // SAFETY: a valid C string, on the main thread.
        unsafe { oa_native_set_application_icon(path.as_ptr(), size) };
    }
}

/// Opens `url` with the application at `application_path` and brings it forward.
pub fn open_url_with_application(url: &str, application_path: &str) {
    if let (Ok(url), Ok(path)) = (CString::new(url), CString::new(application_path)) {
        // SAFETY: valid C strings; the workspace copies them.
        unsafe { oa_native_open_url_with_application(url.as_ptr(), path.as_ptr()) };
    }
}

/// Sends the action `selector` (as "copy:") to the first responder, as a menu item without a target does.
pub fn send_action(selector: &str) {
    if let Ok(selector) = CString::new(selector) {
        // SAFETY: a valid C string, on the main thread.
        unsafe { oa_native_send_action(selector.as_ptr()) };
    }
}

/// What Install Current Site as App asks.
pub struct InstallPrompt<'a> {
    pub title: &'a str,
    pub message: &'a str,
    pub install: &'a str,
    pub cancel: &'a str,
    /// The name the field starts with, and its placeholder.
    pub name: &'a str,
    pub placeholder: &'a str,
}

/// The install question as a sheet on `view`'s window; `done` gets the typed name, or `None` for Cancel.
///
/// # Safety
///
/// `view` must be a live NSView, on the main thread.
pub unsafe fn install_prompt(
    view: *mut c_void,
    prompt: &InstallPrompt<'_>,
    done: impl FnOnce(Option<String>) + 'static,
) {
    extern "C" fn finish(context: *mut c_void, name: *const c_char) {
        // SAFETY: the box `install_prompt` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<String>)>>()) };
        // SAFETY: the shim passes a NUL-terminated string for the call, or null.
        let name = (!name.is_null()).then(|| unsafe { std::ffi::CStr::from_ptr(name) }.to_string_lossy().into_owned());
        done(name);
    }
    let text = |value: &str| CString::new(value).unwrap_or_default();
    let strings =
        [prompt.title, prompt.message, prompt.install, prompt.cancel, prompt.name, prompt.placeholder].map(text);
    let done: Box<Box<dyn FnOnce(Option<String>)>> = Box::new(Box::new(done));
    // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them; the box comes
    // back once through `finish`.
    unsafe {
        oa_native_web_app_install_prompt(
            view,
            strings[0].as_ptr(),
            strings[1].as_ptr(),
            strings[2].as_ptr(),
            strings[3].as_ptr(),
            strings[4].as_ptr(),
            strings[5].as_ptr(),
            finish,
            Box::into_raw(done).cast(),
        )
    };
}

/// An installed app's icon picture (PNG, 512 points) from an encoded image, `None` when it could not be read.
pub fn icon_png(encoded: &[u8]) -> Option<Vec<u8>> {
    extern "C" fn take(context: *mut c_void, png: *const u8, length: usize) {
        // SAFETY: `icon_png`'s slot, for the call.
        let slot = unsafe { &mut *context.cast::<Option<Vec<u8>>>() };
        if !png.is_null() {
            // SAFETY: the shim passes `length` bytes that live for the call.
            *slot = Some(unsafe { std::slice::from_raw_parts(png, length) }.to_vec());
        }
    }
    let mut slot: Option<Vec<u8>> = None;
    // SAFETY: the bytes live for the call; the shim calls `take` before it returns.
    unsafe {
        oa_native_web_app_icon_png(encoded.as_ptr(), encoded.len(), take, (&mut slot as *mut Option<Vec<u8>>).cast())
    };
    slot
}

/// The app at `bundle_path` was installed: the system learns it and it opens, coming forward when `activate`.
pub fn installed(bundle_path: &str, activate: bool) {
    if let Ok(path) = CString::new(bundle_path) {
        // SAFETY: a valid C string, on the main thread.
        unsafe { oa_native_web_app_installed(path.as_ptr(), activate) };
    }
}
