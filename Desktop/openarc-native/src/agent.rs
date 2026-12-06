//! macOS: the agent socket's native pieces: the process on the other end of a connection and the programs it runs
//! under, the app it runs in, the question the person answers before an agent drives the browser, the saved sign-ins'
//! names and a download with a page's cookies.

use std::ffi::{CStr, CString, c_char, c_void};

mod ffi {
    use std::ffi::{c_char, c_void};

    unsafe extern "C" {
        pub fn oa_agent_peer_pid(socket: i32) -> i32;
        pub fn oa_agent_umask(mask: u32) -> u32;
        pub fn oa_agent_no_sigpipe(socket: i32);
        pub fn oa_agent_process_chain(pid: i32) -> *mut c_char;
        pub fn oa_agent_bundle_identifier(path: *const c_char) -> *mut c_char;
        pub fn oa_agent_app_name(path: *const c_char) -> *mut c_char;
        pub fn oa_agent_app_icon_png(path: *const c_char, points: f64, scale: f64, length: *mut usize) -> *mut u8;
        #[allow(clippy::too_many_arguments)]
        pub fn oa_agent_ask(
            title: *const c_char,
            detail: *const c_char,
            app_path: *const c_char,
            allow: *const c_char,
            allow_once: *const c_char,
            deny: *const c_char,
            timeout: f64,
            activate: bool,
            done: extern "C" fn(*mut c_void, i32),
            context: *mut c_void,
        );
        pub fn oa_agent_keychain_accounts(prefix: *const c_char) -> *mut c_char;
        pub fn oa_agent_download(
            url: *const c_char,
            cookie: *const c_char,
            user_agent: *const c_char,
            referer: *const c_char,
            destination: *const c_char,
        ) -> *mut c_char;
        pub fn free(pointer: *mut c_void);
    }
}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

/// Takes a string the shim allocated.
fn take(pointer: *mut c_char) -> Option<String> {
    if pointer.is_null() {
        return None;
    }
    // SAFETY: a NUL-terminated string the shim allocated with `strdup`, freed once here.
    let text = unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned();
    // SAFETY: as above.
    unsafe { ffi::free(pointer.cast()) };
    Some(text)
}

/// The process on the other end of the connected Unix socket `socket`, or 0.
pub fn peer_pid(socket: i32) -> i32 {
    // SAFETY: reads an option of a descriptor; a bad one answers an error.
    unsafe { ffi::oa_agent_peer_pid(socket) }
}

/// Keeps writes to a client that went away from raising SIGPIPE.
pub fn no_sigpipe(socket: i32) {
    // SAFETY: sets an option of a descriptor; a bad one answers an error.
    unsafe { ffi::oa_agent_no_sigpipe(socket) }
}

/// Sets the file mode mask, returning the one before.
pub fn umask(mask: u32) -> u32 {
    // SAFETY: changes the process's mask only.
    unsafe { ffi::oa_agent_umask(mask) }
}

/// The executables from `pid` outward to the first process without a parent.
pub fn process_chain(pid: i32) -> Vec<String> {
    // SAFETY: reads processes' paths; the string comes back allocated.
    take(unsafe { ffi::oa_agent_process_chain(pid) })
        .map(|text| text.lines().filter(|line| !line.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default()
}

/// The bundle identifier of the app at `path`.
pub fn bundle_identifier(path: &str) -> Option<String> {
    let path = c(path);
    // SAFETY: a valid C string.
    take(unsafe { ffi::oa_agent_bundle_identifier(path.as_ptr()) })
}

/// The name the app at `path` shows under, without ".app".
pub fn app_name(path: &str) -> Option<String> {
    let path = c(path);
    // SAFETY: a valid C string.
    take(unsafe { ffi::oa_agent_app_name(path.as_ptr()) })
}

/// The icon of the app at `path`, `points` a side, as PNG.
pub fn app_icon_png(path: &str, points: f64, scale: f64) -> Option<Vec<u8>> {
    let path = c(path);
    let mut length = 0;
    // SAFETY: a valid C string and an out-parameter.
    let bytes = unsafe { ffi::oa_agent_app_icon_png(path.as_ptr(), points, scale, &mut length) };
    if bytes.is_null() {
        return None;
    }
    // SAFETY: `length` bytes the shim allocated with `malloc`, freed once here.
    let data = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
    // SAFETY: as above.
    unsafe { ffi::free(bytes.cast()) };
    Some(data)
}

/// The person's answer to an agent's first request.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Answer {
    Always,
    Once,
    Deny,
    /// Nobody answered in time: refused for now, asked again next time.
    Unanswered,
}

/// The question in an alert over every app, from the main queue outside the caller's work; `done` gets the answer
/// there. Brings the app forward only when `activate`. An empty second button is left out.
#[allow(clippy::too_many_arguments)]
pub fn ask(
    title: &str,
    detail: &str,
    app_path: Option<&str>,
    buttons: [&str; 3],
    timeout_seconds: f64,
    activate: bool,
    done: impl FnOnce(Answer) + 'static,
) {
    extern "C" fn finish(context: *mut c_void, answer: i32) {
        // SAFETY: the box `ask` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Answer)>>()) };
        done(match answer {
            0 => Answer::Always,
            1 => Answer::Once,
            3 => Answer::Unanswered,
            _ => Answer::Deny,
        });
    }
    let done: Box<Box<dyn FnOnce(Answer)>> = Box::new(Box::new(done));
    let (title, detail) = (c(title), c(detail));
    let path = app_path.map(c);
    let [allow, once, deny] = buttons.map(c);
    // SAFETY: valid C strings, copied before the call returns; the callback gets the leaked box back once.
    unsafe {
        ffi::oa_agent_ask(
            title.as_ptr(),
            detail.as_ptr(),
            path.as_ref().map_or(std::ptr::null(), |path| path.as_ptr()),
            allow.as_ptr(),
            once.as_ptr(),
            deny.as_ptr(),
            timeout_seconds,
            activate,
            finish,
            Box::into_raw(done).cast(),
        );
    }
}

/// The login keychain's internet passwords whose server starts with `prefix`: each one's server and account. No
/// password is read.
pub fn keychain_accounts(prefix: &str) -> Vec<(String, String)> {
    let prefix = c(prefix);
    // SAFETY: a valid C string; the string comes back allocated.
    take(unsafe { ffi::oa_agent_keychain_accounts(prefix.as_ptr()) })
        .map(|text| {
            text.lines()
                .filter_map(|line| line.split_once('\t'))
                .map(|(server, account)| (server.to_owned(), account.to_owned()))
                .collect()
        })
        .unwrap_or_default()
}

/// Fetches `url` with these headers (empty ones left out) and none of the system's cookies, and writes the body to
/// `destination`: the answer's JSON (`status`, `bytes`, `file`, `contentType`, or `error`). Waits for the answer, so
/// call it off the main thread.
pub fn download(url: &str, cookie: &str, user_agent: &str, referer: &str, destination: &str) -> String {
    let [url, cookie, user_agent, referer, destination] = [url, cookie, user_agent, referer, destination].map(c);
    // SAFETY: valid C strings; the string comes back allocated.
    take(unsafe {
        ffi::oa_agent_download(
            url.as_ptr(),
            cookie.as_ptr(),
            user_agent.as_ptr(),
            referer.as_ptr(),
            destination.as_ptr(),
        )
    })
    .unwrap_or_else(|| "{}".to_owned())
}
