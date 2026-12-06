//! An installed site's own app on macOS (`shim/openarc_native_web_app_mac.m`): its information sheet, its icon in
//! the Dock and opening its page in the browser.

use std::ffi::{CString, c_char, c_void};

unsafe extern "C" {
    fn oa_native_info_sheet(view: *mut c_void, title: *const c_char, message: *const c_char, button: *const c_char);
    fn oa_native_set_application_icon(bundle_path: *const c_char, size: f64);
    fn oa_native_open_url_with_application(url: *const c_char, application_path: *const c_char);
    fn oa_native_send_action(selector: *const c_char);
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
