//! What the shell's plugins (docs/plugins.md) need from the system on macOS: the consent panel and `net.fetch`'s
//! request, which holds each redirect to the plugin's network permission.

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
            context: *mut c_void,
            allows: unsafe extern "C" fn(*mut c_void, *const c_char) -> bool,
            release: unsafe extern "C" fn(*mut c_void),
            refused: *mut bool,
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

/// Owned by the session delegate. URLSession may finish a redirect callback after the caller times out.
struct NetworkPolicy(Box<dyn Fn(&str) -> bool + Send + Sync>);

unsafe extern "C" fn permits(context: *mut c_void, address: *const c_char) -> bool {
    if address.is_null() {
        return false;
    }
    // SAFETY: the delegate holds the policy through this call and supplies a live, NUL-terminated URL.
    let (policy, address) = unsafe { (&*context.cast::<NetworkPolicy>(), std::ffi::CStr::from_ptr(address)) };
    address.to_str().is_ok_and(|url| (policy.0)(url))
}

unsafe extern "C" fn release_policy(context: *mut c_void) {
    // SAFETY: the session delegate releases the policy once, after the last callback.
    drop(unsafe { Box::from_raw(context.cast::<NetworkPolicy>()) });
}

/// A denied redirect is distinct from a connection failure.
pub enum RequestError {
    Refused,
    NoAnswer,
}

/// Sends a request without cookies or cache and waits for it off the main thread. Check the actual URL
/// selected by the transport before the first request, before following each redirect and on the answer.
pub fn request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    allows: impl Fn(&str) -> bool + Send + Sync + 'static,
) -> Result<Answer, RequestError> {
    let lines: Vec<String> = headers.iter().map(|(name, value)| format!("{name}: {value}")).collect();
    let [Ok(method), Ok(url), Ok(headers)] = [method, url, &lines.join("\n")].map(|text| CString::new(text.as_bytes()))
    else {
        return Err(RequestError::NoAnswer);
    };
    let (body, body_length) = body.map_or((std::ptr::null(), 0), |body| (body.as_ptr(), body.len()));
    let (mut status, mut length) = (0i32, 0usize);
    let (mut final_url, mut response_headers): (*mut c_char, *mut c_char) =
        (std::ptr::null_mut(), std::ptr::null_mut());
    let mut refused = false;
    let policy = Box::into_raw(Box::new(NetworkPolicy(Box::new(allows))));
    // SAFETY: live input and output pointers for the duration of the call. The shim takes ownership of policy
    // on every path, including a malformed URL. Its delegate outlives any calls to permits.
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
            policy.cast(),
            permits,
            release_policy,
            &mut refused,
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
        return Err(if refused { RequestError::Refused } else { RequestError::NoAnswer });
    }
    // SAFETY: `length` bytes the layer allocated with malloc, freed after the copy.
    let body = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
    unsafe { ffi::oa_native_free(bytes.cast()) };
    let headers = response_headers
        .lines()
        .filter_map(|line| line.split_once(": ").map(|(name, value)| (name.to_owned(), value.to_owned())))
        .collect();
    Ok(Answer { status: status as u16, final_url, headers, body })
}
