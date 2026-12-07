//! What the shell's plugins (docs/plugins.md) need from the system on macOS: the consent panel and `net.fetch`'s
//! request, which reports the address the answer came from so a redirect off the plugin's hosts can be refused.

use std::ffi::{CString, c_char, c_void};

mod ffi {
    use std::ffi::{c_char, c_void};

    unsafe extern "C" {
        pub fn oa_native_plugin_consent(
            view: *mut c_void,
            title: *const c_char,
            body: *const c_char,
            allow: *const c_char,
            leave: *const c_char,
            done: extern "C" fn(*mut c_void, bool),
            context: *mut c_void,
        );
        pub fn oa_native_request_detailed(
            method: *const c_char,
            url: *const c_char,
            headers: *const c_char,
            body: *const u8,
            body_length: usize,
            status: *mut i32,
            final_url: *mut *mut c_char,
            response_headers: *mut *mut c_char,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_native_free(pointer: *mut c_void);
    }
}

/// Asks the person to turn a plugin on, in a panel over `view`'s window (centered on the screen without one):
/// `title` asks, `lines` say what the plugin may do, and `done` gets whether they chose `allow`.
///
/// # Safety
///
/// `view` must be a live NSView in a window or null, on the main thread.
pub unsafe fn consent(
    view: *mut c_void,
    title: &str,
    lines: &[String],
    allow: &str,
    leave: &str,
    done: impl FnOnce(bool) + 'static,
) {
    extern "C" fn finish(context: *mut c_void, approved: bool) {
        // SAFETY: the box `consent` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(bool)>>()) };
        done(approved);
    }
    let text = |value: &str| CString::new(value).unwrap_or_default();
    let body = lines.iter().map(|line| format!("• {line}")).collect::<Vec<_>>().join("\n");
    let (title, body, allow, leave) = (text(title), text(&body), text(allow), text(leave));
    let done: Box<Box<dyn FnOnce(bool)>> = Box::new(Box::new(done));
    // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them; the box comes
    // back once through `finish`.
    unsafe {
        ffi::oa_native_plugin_consent(
            view,
            title.as_ptr(),
            body.as_ptr(),
            allow.as_ptr(),
            leave.as_ptr(),
            finish,
            Box::into_raw(done).cast(),
        )
    }
}

/// An HTTP answer with where it came from.
pub struct Answer {
    pub status: u16,
    /// The address after redirects.
    pub final_url: String,
    /// Lowercase names.
    pub headers: Vec<(String, String)>,
    pub body: Vec<u8>,
}

/// Sends a request without cookies or cache and waits for it (off the main thread); `None` when no answer came.
pub fn request(method: &str, url: &str, headers: &[(String, String)], body: Option<&[u8]>) -> Option<Answer> {
    let lines: Vec<String> = headers.iter().map(|(name, value)| format!("{name}: {value}")).collect();
    let [Ok(method), Ok(url), Ok(headers)] = [method, url, &lines.join("\n")].map(|text| CString::new(text.as_bytes()))
    else {
        return None;
    };
    let (body, body_length) = body.map_or((std::ptr::null(), 0), |body| (body.as_ptr(), body.len()));
    let (mut status, mut length) = (0i32, 0usize);
    let (mut final_url, mut response_headers): (*mut c_char, *mut c_char) =
        (std::ptr::null_mut(), std::ptr::null_mut());
    // SAFETY: valid C strings, `body_length` readable bytes or NULL, and live out pointers; what comes back is freed
    // after the copies.
    let bytes = unsafe {
        ffi::oa_native_request_detailed(
            method.as_ptr(),
            url.as_ptr(),
            headers.as_ptr(),
            body,
            body_length,
            &mut status,
            &mut final_url,
            &mut response_headers,
            &mut length,
        )
    };
    let take = |pointer: *mut c_char| {
        if pointer.is_null() {
            return String::new();
        }
        // SAFETY: a NUL-terminated string the layer allocated, freed once here.
        let text = unsafe { std::ffi::CStr::from_ptr(pointer) }.to_string_lossy().into_owned();
        unsafe { ffi::oa_native_free(pointer.cast()) };
        text
    };
    let (final_url, response_headers) = (take(final_url), take(response_headers));
    if bytes.is_null() {
        return None;
    }
    // SAFETY: `length` bytes the layer allocated with malloc, freed after the copy.
    let body = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
    unsafe { ffi::oa_native_free(bytes.cast()) };
    let headers = response_headers
        .lines()
        .filter_map(|line| line.split_once(": ").map(|(name, value)| (name.to_owned(), value.to_owned())))
        .collect();
    Some(Answer { status: status as u16, final_url, headers, body })
}
