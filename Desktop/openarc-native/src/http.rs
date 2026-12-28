//! HTTP requests on Windows (WinHTTP) and Linux (the system's libcurl, loaded when first needed): what the Mac's URL
//! loading does for `request`. Both follow the system's TLS settings and decompress gzip answers. [`download`] saves a
//! large file on every platform (libcurl on the Mac too).

// The Mac sends its requests through its own URL loading; only `download` and what it needs serve it here.
#![cfg_attr(target_os = "macos", allow(dead_code))]

/// How long a request may take, as on the Mac.
const CONNECT_TIMEOUT_SECONDS: i32 = 20;
const TOTAL_TIMEOUT_SECONDS: i32 = 30;

#[cfg(any(windows, target_os = "linux"))]
type Response = (u16, Vec<(String, String)>, Vec<u8>);

#[cfg(any(windows, target_os = "linux"))]
pub fn request(method: &str, url: &str, headers: &[(&str, &str)], body: Option<&[u8]>) -> Option<(u16, Vec<u8>)> {
    exchange(method, url, headers, body, None).map(|(status, _, data)| (status, data))
}

/// One HTTP exchange for the plugin broker. Never follow a redirect inside the transport.
/// Only the browser can approve the next address against the manifest.
#[cfg(any(windows, target_os = "linux"))]
pub fn plugin_request(
    method: &str,
    url: &str,
    headers: &[(String, String)],
    body: Option<&[u8]>,
    limit: usize,
) -> Option<Response> {
    let fields: Vec<_> = headers.iter().map(|(name, value)| (name.as_str(), value.as_str())).collect();
    exchange(method, url, &fields, body, Some(limit))
}

#[cfg(any(windows, target_os = "linux"))]
const HEADER_LIMIT: usize = 64 * 1024;

#[cfg(any(windows, target_os = "linux"))]
fn response_fields(raw: &str) -> Vec<(String, String)> {
    let mut fields = Vec::new();
    for line in raw.lines() {
        if line.starts_with("HTTP/") {
            // Interim responses and proxy handshakes precede the final status line.
            fields.clear();
        } else if let Some((name, value)) = line.split_once(':') {
            fields.push((name.trim().to_ascii_lowercase(), value.trim().to_owned()));
        }
    }
    fields
}

#[cfg(windows)]
fn exchange(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    limit: Option<usize>,
) -> Option<Response> {
    use std::ffi::c_void;

    use windows_sys::Win32::Networking::WinHttp::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }

    /// Closes the handle when it goes.
    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: a handle WinHTTP returned, closed once.
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }

    let address = wide(url);
    let mut parts = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        dwSchemeLength: u32::MAX,
        ..Default::default()
    };
    // SAFETY: a NUL-terminated wide string and a sized structure; the parts point into `address`.
    if unsafe { WinHttpCrackUrl(address.as_ptr(), 0, 0, &mut parts) } == 0 {
        return None;
    }
    let slice = |pointer: *mut u16, length: u32| -> Vec<u16> {
        if pointer.is_null() {
            return vec![0];
        }
        // SAFETY: WinHTTP's part of `address`, `length` characters long.
        let mut part = unsafe { std::slice::from_raw_parts(pointer, length as usize) }.to_vec();
        part.push(0);
        part
    };
    let host = slice(parts.lpszHostName, parts.dwHostNameLength);
    let mut path = slice(parts.lpszUrlPath, parts.dwUrlPathLength);
    path.pop();
    path.extend(slice(parts.lpszExtraInfo, parts.dwExtraInfoLength));
    if path.len() == 1 {
        path = wide("/");
    }
    let secure = parts.nScheme == 2;
    let agent = wide("OpenArc");
    // SAFETY: valid wide strings; every handle closes as it goes out of scope.
    unsafe {
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return None;
        }
        let timeout = CONNECT_TIMEOUT_SECONDS * 1000;
        WinHttpSetTimeouts(session.0, timeout, timeout, TOTAL_TIMEOUT_SECONDS * 1000, TOTAL_TIMEOUT_SECONDS * 1000);
        let decompression = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
        WinHttpSetOption(
            session.0,
            WINHTTP_OPTION_DECOMPRESSION,
            (&decompression as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let connection = Handle(WinHttpConnect(session.0, host.as_ptr(), parts.nPort, 0));
        if connection.0.is_null() {
            return None;
        }
        let verb = wide(method);
        let request = Handle(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            if secure { WINHTTP_FLAG_SECURE } else { 0 },
        ));
        if request.0.is_null() {
            return None;
        }
        if limit.is_some() {
            let disabled = WINHTTP_DISABLE_REDIRECTS | WINHTTP_DISABLE_AUTHENTICATION | WINHTTP_DISABLE_COOKIES;
            if WinHttpSetOption(request.0, WINHTTP_OPTION_DISABLE_FEATURE, (&disabled as *const u32).cast(), 4) == 0 {
                return None;
            }
        }
        let lines: String = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
        let lines = wide(&lines);
        let (data, length) = body.map_or((std::ptr::null(), 0), |body| (body.as_ptr().cast(), body.len() as u32));
        if WinHttpSendRequest(request.0, lines.as_ptr(), u32::MAX, data, length, length, 0) == 0
            || WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0
        {
            return None;
        }
        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            std::ptr::null_mut(),
        ) == 0
        {
            return None;
        }
        let fields = if limit.is_some() {
            let mut raw = vec![0u16; HEADER_LIMIT / 2];
            let mut bytes = HEADER_LIMIT as u32;
            if WinHttpQueryHeaders(
                request.0,
                WINHTTP_QUERY_RAW_HEADERS_CRLF,
                std::ptr::null(),
                raw.as_mut_ptr().cast(),
                &mut bytes,
                std::ptr::null_mut(),
            ) == 0
            {
                return None;
            }
            response_fields(&String::from_utf16_lossy(&raw[..bytes as usize / 2]))
        } else {
            Vec::new()
        };
        let mut answer = Vec::new();
        loop {
            let mut available = 0u32;
            if WinHttpQueryDataAvailable(request.0, &mut available) == 0 {
                return None;
            }
            if available == 0 {
                break;
            }
            let start = answer.len();
            let end = start.checked_add(available as usize)?;
            if limit.is_some_and(|max| end > max) {
                return None;
            }
            answer.resize(end, 0);
            let mut read = 0u32;
            if WinHttpReadData(request.0, answer[start..].as_mut_ptr().cast(), available, &mut read) == 0 {
                return None;
            }
            answer.truncate(start + read as usize);
        }
        Some((status as u16, fields, answer))
    }
}

#[cfg(target_os = "linux")]
fn exchange(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    limit: Option<usize>,
) -> Option<Response> {
    use std::ffi::{CString, c_char, c_int, c_long, c_void};

    let curl = curl::library()?;
    let [Ok(method), Ok(url)] = [method, url].map(CString::new) else { return None };
    let lines: Vec<CString> =
        headers.iter().filter_map(|(name, value)| CString::new(format!("{name}: {value}")).ok()).collect();
    // An empty value asks for every encoding libcurl decodes.
    let encodings = c"";
    struct Sink {
        bytes: Vec<u8>,
        max: usize,
    }
    let mut answer = Sink { bytes: Vec::new(), max: limit.unwrap_or(usize::MAX) };
    let mut raw = Sink { bytes: Vec::new(), max: HEADER_LIMIT };
    extern "C" fn write(data: *const c_char, size: usize, count: usize, context: *mut c_void) -> usize {
        let Some(length) = size.checked_mul(count) else { return 0 };
        // SAFETY: libcurl supplies readable bytes and the matching, live Sink for this callback.
        unsafe {
            let sink = &mut *context.cast::<Sink>();
            if length == 0 || length > sink.max - sink.bytes.len() {
                return 0;
            }
            sink.bytes.extend_from_slice(std::slice::from_raw_parts(data.cast::<u8>(), length));
        }
        length
    }

    // SAFETY: the functions come from libcurl with their documented signatures; every option's value outlives
    // `perform`, and the handle and header list are freed after it.
    unsafe {
        let handle = (curl.easy_init)();
        if handle.is_null() {
            return None;
        }
        let mut list: *mut c_void = std::ptr::null_mut();
        for line in &lines {
            list = (curl.slist_append)(list, line.as_ptr());
        }
        let set = curl.easy_setopt;
        set(handle, curl::OPT_URL, url.as_ptr());
        set(handle, curl::OPT_CUSTOMREQUEST, method.as_ptr());
        set(handle, curl::OPT_HTTPHEADER, list);
        set(handle, curl::OPT_NOSIGNAL, 1 as c_long);
        set(handle, curl::OPT_CONNECTTIMEOUT, CONNECT_TIMEOUT_SECONDS as c_long);
        set(handle, curl::OPT_TIMEOUT, TOTAL_TIMEOUT_SECONDS as c_long);
        set(handle, curl::OPT_ACCEPT_ENCODING, encodings.as_ptr());
        // libcurl names no client by itself, and some sites refuse a request without one. A header of the request's own
        // takes its place.
        set(handle, curl::OPT_USERAGENT, c"OpenArc".as_ptr());
        if limit.is_none() && method.as_bytes() == b"GET" {
            // As the Mac and WinHTTP do.
            set(handle, curl::OPT_FOLLOWLOCATION, 1 as c_long);
            set(handle, curl::OPT_MAXREDIRS, 10 as c_long);
        }
        set(handle, curl::OPT_WRITEFUNCTION, write as extern "C" fn(*const c_char, usize, usize, *mut c_void) -> usize);
        set(handle, curl::OPT_WRITEDATA, (&mut answer as *mut Sink).cast::<c_void>());
        if limit.is_some() {
            // A fresh easy handle has no cookie store, auth credentials or redirect following.
            set(
                handle,
                curl::OPT_HEADERFUNCTION,
                write as extern "C" fn(*const c_char, usize, usize, *mut c_void) -> usize,
            );
            set(handle, curl::OPT_HEADERDATA, (&mut raw as *mut Sink).cast::<c_void>());
            if method.as_bytes() == b"HEAD" {
                set(handle, curl::OPT_NOBODY, 1 as c_long);
            }
        }
        if let Some(body) = body {
            set(handle, curl::OPT_POSTFIELDSIZE_LARGE, body.len() as i64);
            set(handle, curl::OPT_POSTFIELDS, body.as_ptr());
        }
        let performed = (curl.easy_perform)(handle);
        let mut status: c_long = 0;
        (curl.easy_getinfo)(handle, curl::INFO_RESPONSE_CODE, &mut status as *mut c_long);
        (curl.slist_free_all)(list);
        (curl.easy_cleanup)(handle);
        let status: c_int = status as c_int;
        (performed == 0 && status > 0)
            .then(|| (status as u16, response_fields(&String::from_utf8_lossy(&raw.bytes)), answer.bytes))
    }
}

/// Sends an HTTP request and hands its answer to `chunk` as it arrives, with the answer's status: an answer that
/// streams (server-sent events) is read while it comes. `chunk` stops the transfer by answering false. No limit on the
/// whole transfer but 60 s without a byte. Answers the final status, or why no answer came. Call it off the main
/// thread.
#[cfg(windows)]
pub fn stream_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    chunk: &mut dyn FnMut(u16, &[u8]) -> bool,
) -> Result<u16, String> {
    if crate::NO_NETWORK {
        return Err("no network".into());
    }
    use std::ffi::c_void;

    use windows_sys::Win32::Networking::WinHttp::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: a handle WinHTTP returned, closed once.
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let failed = || format!("WinHTTP error {}", std::io::Error::last_os_error());
    let address = wide(url);
    let mut parts = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        dwSchemeLength: u32::MAX,
        ..Default::default()
    };
    // SAFETY: a NUL-terminated wide string and a sized structure; the parts point into `address`.
    if unsafe { WinHttpCrackUrl(address.as_ptr(), 0, 0, &mut parts) } == 0 {
        return Err(failed());
    }
    let slice = |pointer: *mut u16, length: u32| -> Vec<u16> {
        if pointer.is_null() {
            return vec![0];
        }
        // SAFETY: WinHTTP's part of `address`, `length` characters long.
        let mut part = unsafe { std::slice::from_raw_parts(pointer, length as usize) }.to_vec();
        part.push(0);
        part
    };
    let host = slice(parts.lpszHostName, parts.dwHostNameLength);
    let mut path = slice(parts.lpszUrlPath, parts.dwUrlPathLength);
    path.pop();
    path.extend(slice(parts.lpszExtraInfo, parts.dwExtraInfoLength));
    if path.len() == 1 {
        path = wide("/");
    }
    let secure = parts.nScheme == 2;
    let agent = wide("OpenArc");
    let verb = wide(method);
    // SAFETY: valid wide strings; every handle closes as it goes out of scope.
    unsafe {
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(failed());
        }
        let timeout = CONNECT_TIMEOUT_SECONDS * 1000;
        WinHttpSetTimeouts(session.0, timeout, timeout, 60_000, 60_000);
        let decompression = WINHTTP_DECOMPRESSION_FLAG_GZIP | WINHTTP_DECOMPRESSION_FLAG_DEFLATE;
        WinHttpSetOption(
            session.0,
            WINHTTP_OPTION_DECOMPRESSION,
            (&decompression as *const u32).cast(),
            std::mem::size_of::<u32>() as u32,
        );
        let connection = Handle(WinHttpConnect(session.0, host.as_ptr(), parts.nPort, 0));
        if connection.0.is_null() {
            return Err(failed());
        }
        let request = Handle(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            if secure { WINHTTP_FLAG_SECURE } else { 0 },
        ));
        if request.0.is_null() {
            return Err(failed());
        }
        let lines: String = headers.iter().map(|(name, value)| format!("{name}: {value}\r\n")).collect();
        let lines = wide(&lines);
        let (data, length) = body.map_or((std::ptr::null(), 0), |body| (body.as_ptr().cast(), body.len() as u32));
        if WinHttpSendRequest(request.0, lines.as_ptr(), u32::MAX, data, length, length, 0) == 0
            || WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0
        {
            return Err(failed());
        }
        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(failed());
        }
        let mut buffer = vec![0u8; 1 << 14];
        loop {
            let mut read = 0u32;
            if WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut read) == 0 {
                return Err(failed());
            }
            if read == 0 {
                break;
            }
            if !chunk(status as u16, &buffer[..read as usize]) {
                return Err("cancelled".into());
            }
        }
        Ok(status as u16)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
pub fn stream_request(
    method: &str,
    url: &str,
    headers: &[(&str, &str)],
    body: Option<&[u8]>,
    chunk: &mut dyn FnMut(u16, &[u8]) -> bool,
) -> Result<u16, String> {
    if crate::NO_NETWORK {
        return Err("no network".into());
    }
    use std::ffi::{CString, c_char, c_long, c_void};

    struct Sink<'a> {
        chunk: &'a mut dyn FnMut(u16, &[u8]) -> bool,
        curl: &'static curl::Curl,
        handle: *mut c_void,
        stopped: bool,
    }

    extern "C" fn write(data: *const c_char, size: usize, count: usize, sink: *mut c_void) -> usize {
        let length = size * count;
        // SAFETY: libcurl hands `length` readable bytes and the `Sink` given as its write data; the status is read
        // from the handle the sink names, which libcurl knows once the headers are in.
        let sink = unsafe { &mut *sink.cast::<Sink>() };
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) };
        let mut status: c_long = 0;
        unsafe { (sink.curl.easy_getinfo)(sink.handle, curl::INFO_RESPONSE_CODE, &mut status as *mut c_long) };
        if (sink.chunk)(status as u16, bytes) {
            length
        } else {
            sink.stopped = true;
            // Fewer bytes than handed ends the transfer.
            0
        }
    }

    let curl = curl::library().ok_or(curl::MISSING)?;
    let [Ok(method), Ok(url)] = [method, url].map(CString::new) else { return Err("invalid request".into()) };
    let lines: Vec<CString> =
        headers.iter().filter_map(|(name, value)| CString::new(format!("{name}: {value}")).ok()).collect();
    // SAFETY: the functions come from libcurl with their documented signatures; every option's value outlives
    // `perform`, and the handle and header list are freed after it.
    unsafe {
        let handle = (curl.easy_init)();
        if handle.is_null() {
            return Err("no curl handle".into());
        }
        let mut sink = Sink { chunk, curl, handle, stopped: false };
        let mut list: *mut c_void = std::ptr::null_mut();
        for line in &lines {
            list = (curl.slist_append)(list, line.as_ptr());
        }
        let set = curl.easy_setopt;
        set(handle, curl::OPT_URL, url.as_ptr());
        set(handle, curl::OPT_CUSTOMREQUEST, method.as_ptr());
        set(handle, curl::OPT_HTTPHEADER, list);
        set(handle, curl::OPT_NOSIGNAL, 1 as c_long);
        set(handle, curl::OPT_CONNECTTIMEOUT, CONNECT_TIMEOUT_SECONDS as c_long);
        set(handle, curl::OPT_LOW_SPEED_LIMIT, 1 as c_long);
        set(handle, curl::OPT_LOW_SPEED_TIME, 60 as c_long);
        set(handle, curl::OPT_ACCEPT_ENCODING, c"".as_ptr());
        set(handle, curl::OPT_USERAGENT, c"OpenArc".as_ptr());
        set(handle, curl::OPT_WRITEFUNCTION, write as extern "C" fn(*const c_char, usize, usize, *mut c_void) -> usize);
        set(handle, curl::OPT_WRITEDATA, (&mut sink as *mut Sink).cast::<c_void>());
        if let Some(body) = body {
            set(handle, curl::OPT_POSTFIELDSIZE_LARGE, body.len() as i64);
            set(handle, curl::OPT_POSTFIELDS, body.as_ptr());
        }
        let performed = (curl.easy_perform)(handle);
        let mut status: c_long = 0;
        (curl.easy_getinfo)(handle, curl::INFO_RESPONSE_CODE, &mut status as *mut c_long);
        (curl.slist_free_all)(list);
        (curl.easy_cleanup)(handle);
        match performed {
            0 => Ok(status as u16),
            // CURLE_WRITE_ERROR: the sink stopped it.
            23 if sink.stopped => Err("cancelled".into()),
            code => Err(format!("libcurl error {code}")),
        }
    }
}

/// Downloads `url` into `destination`, following redirects, with no limit on the whole transfer but 60 s without a
/// byte; `progress` hears the bytes written so far and stops the download by answering false. Answers the final
/// status (a 2xx one with the file complete), or why no answer came. Call it off the main thread.
pub fn download(
    url: &str,
    destination: &std::path::Path,
    progress: &mut dyn FnMut(u64) -> bool,
) -> Result<u16, String> {
    if crate::NO_NETWORK {
        return Err("no network".into());
    }
    let mut file = std::fs::File::create(destination).map_err(|error| error.to_string())?;
    let status = transfer(url, &mut file, progress);
    if !matches!(status, Ok(200..=299)) {
        drop(file);
        let _ = std::fs::remove_file(destination);
    }
    status
}

#[cfg(windows)]
fn transfer(url: &str, file: &mut std::fs::File, progress: &mut dyn FnMut(u64) -> bool) -> Result<u16, String> {
    use std::{ffi::c_void, io::Write as _};

    use windows_sys::Win32::Networking::WinHttp::*;

    fn wide(text: &str) -> Vec<u16> {
        text.encode_utf16().chain(std::iter::once(0)).collect()
    }
    struct Handle(*mut c_void);
    impl Drop for Handle {
        fn drop(&mut self) {
            if !self.0.is_null() {
                // SAFETY: a handle WinHTTP returned, closed once.
                unsafe { WinHttpCloseHandle(self.0) };
            }
        }
    }
    let failed = || format!("WinHTTP error {}", std::io::Error::last_os_error());
    let address = wide(url);
    let mut parts = URL_COMPONENTS {
        dwStructSize: std::mem::size_of::<URL_COMPONENTS>() as u32,
        dwHostNameLength: u32::MAX,
        dwUrlPathLength: u32::MAX,
        dwExtraInfoLength: u32::MAX,
        dwSchemeLength: u32::MAX,
        ..Default::default()
    };
    // SAFETY: a NUL-terminated wide string and a sized structure; the parts point into `address`.
    if unsafe { WinHttpCrackUrl(address.as_ptr(), 0, 0, &mut parts) } == 0 {
        return Err(failed());
    }
    let slice = |pointer: *mut u16, length: u32| -> Vec<u16> {
        if pointer.is_null() {
            return vec![0];
        }
        // SAFETY: WinHTTP's part of `address`, `length` characters long.
        let mut part = unsafe { std::slice::from_raw_parts(pointer, length as usize) }.to_vec();
        part.push(0);
        part
    };
    let host = slice(parts.lpszHostName, parts.dwHostNameLength);
    let mut path = slice(parts.lpszUrlPath, parts.dwUrlPathLength);
    path.pop();
    path.extend(slice(parts.lpszExtraInfo, parts.dwExtraInfoLength));
    let secure = parts.nScheme == 2;
    let agent = wide("OpenArc");
    let verb = wide("GET");
    // SAFETY: valid wide strings; every handle closes as it goes out of scope. WinHTTP follows redirects itself.
    unsafe {
        let session = Handle(WinHttpOpen(
            agent.as_ptr(),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            std::ptr::null(),
            std::ptr::null(),
            0,
        ));
        if session.0.is_null() {
            return Err(failed());
        }
        let timeout = CONNECT_TIMEOUT_SECONDS * 1000;
        WinHttpSetTimeouts(session.0, timeout, timeout, 60_000, 60_000);
        let connection = Handle(WinHttpConnect(session.0, host.as_ptr(), parts.nPort, 0));
        if connection.0.is_null() {
            return Err(failed());
        }
        let request = Handle(WinHttpOpenRequest(
            connection.0,
            verb.as_ptr(),
            path.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            std::ptr::null(),
            if secure { WINHTTP_FLAG_SECURE } else { 0 },
        ));
        if request.0.is_null() {
            return Err(failed());
        }
        if WinHttpSendRequest(request.0, std::ptr::null(), 0, std::ptr::null(), 0, 0, 0) == 0
            || WinHttpReceiveResponse(request.0, std::ptr::null_mut()) == 0
        {
            return Err(failed());
        }
        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        if WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            std::ptr::null(),
            (&mut status as *mut u32).cast(),
            &mut size,
            std::ptr::null_mut(),
        ) == 0
        {
            return Err(failed());
        }
        if !(200..300).contains(&status) {
            return Ok(status as u16);
        }
        let mut written = 0u64;
        let mut buffer = vec![0u8; 1 << 16];
        loop {
            let mut read = 0u32;
            if WinHttpReadData(request.0, buffer.as_mut_ptr().cast(), buffer.len() as u32, &mut read) == 0 {
                return Err(failed());
            }
            if read == 0 {
                break;
            }
            file.write_all(&buffer[..read as usize]).map_err(|error| error.to_string())?;
            written += u64::from(read);
            if !progress(written) {
                return Err("cancelled".into());
            }
        }
        Ok(status as u16)
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
fn transfer(url: &str, file: &mut std::fs::File, progress: &mut dyn FnMut(u64) -> bool) -> Result<u16, String> {
    use std::ffi::{CString, c_char, c_long, c_void};

    struct Sink<'a> {
        file: &'a mut std::fs::File,
        progress: &'a mut dyn FnMut(u64) -> bool,
        written: u64,
        failed: bool,
    }

    extern "C" fn write(data: *const c_char, size: usize, count: usize, sink: *mut c_void) -> usize {
        use std::io::Write as _;
        let length = size * count;
        // SAFETY: libcurl hands `length` readable bytes and the `Sink` given as its write data.
        let sink = unsafe { &mut *sink.cast::<Sink>() };
        let bytes = unsafe { std::slice::from_raw_parts(data.cast::<u8>(), length) };
        if sink.file.write_all(bytes).is_err() {
            sink.failed = true;
            return 0;
        }
        sink.written += length as u64;
        // Fewer bytes than handed ends the transfer.
        if (sink.progress)(sink.written) { length } else { 0 }
    }

    let curl = curl::library().ok_or(curl::MISSING)?;
    let url = CString::new(url).map_err(|error| error.to_string())?;
    let mut sink = Sink { file, progress, written: 0, failed: false };
    // SAFETY: the functions come from libcurl with their documented signatures; every option's value outlives
    // `perform`, and the handle is freed after it.
    unsafe {
        let handle = (curl.easy_init)();
        if handle.is_null() {
            return Err("no curl handle".into());
        }
        let set = curl.easy_setopt;
        set(handle, curl::OPT_URL, url.as_ptr());
        set(handle, curl::OPT_FOLLOWLOCATION, 1 as c_long);
        set(handle, curl::OPT_FAILONERROR, 0 as c_long);
        set(handle, curl::OPT_NOSIGNAL, 1 as c_long);
        set(handle, curl::OPT_CONNECTTIMEOUT, CONNECT_TIMEOUT_SECONDS as c_long);
        set(handle, curl::OPT_LOW_SPEED_LIMIT, 1 as c_long);
        set(handle, curl::OPT_LOW_SPEED_TIME, 60 as c_long);
        set(handle, curl::OPT_USERAGENT, c"OpenArc".as_ptr());
        set(handle, curl::OPT_WRITEFUNCTION, write as extern "C" fn(*const c_char, usize, usize, *mut c_void) -> usize);
        set(handle, curl::OPT_WRITEDATA, (&mut sink as *mut Sink).cast::<c_void>());
        let performed = (curl.easy_perform)(handle);
        let mut status: c_long = 0;
        (curl.easy_getinfo)(handle, curl::INFO_RESPONSE_CODE, &mut status as *mut c_long);
        (curl.easy_cleanup)(handle);
        match performed {
            0 => Ok(status as u16),
            // CURLE_WRITE_ERROR: the sink stopped it.
            23 if !sink.failed => Err("cancelled".into()),
            code => Err(format!("libcurl error {code}")),
        }
    }
}

#[cfg(any(target_os = "linux", target_os = "macos"))]
mod curl {
    use std::ffi::{c_char, c_int, c_long, c_void};
    use std::sync::OnceLock;

    pub const OPT_NOBODY: c_int = 44;
    pub const OPT_HEADERDATA: c_int = 10029;
    pub const OPT_HEADERFUNCTION: c_int = 20079;
    pub const OPT_WRITEDATA: c_int = 10001;
    pub const OPT_URL: c_int = 10002;
    pub const OPT_TIMEOUT: c_int = 13;
    pub const OPT_POSTFIELDS: c_int = 10015;
    pub const OPT_HTTPHEADER: c_int = 10023;
    pub const OPT_CUSTOMREQUEST: c_int = 10036;
    pub const OPT_CONNECTTIMEOUT: c_int = 78;
    pub const OPT_NOSIGNAL: c_int = 99;
    pub const OPT_ACCEPT_ENCODING: c_int = 10102;
    pub const OPT_WRITEFUNCTION: c_int = 20011;
    pub const OPT_POSTFIELDSIZE_LARGE: c_int = 30120;
    pub const OPT_FOLLOWLOCATION: c_int = 52;
    pub const OPT_MAXREDIRS: c_int = 68;
    pub const OPT_FAILONERROR: c_int = 45;
    pub const OPT_LOW_SPEED_LIMIT: c_int = 19;
    pub const OPT_LOW_SPEED_TIME: c_int = 20;
    pub const OPT_USERAGENT: c_int = 10018;
    pub const INFO_RESPONSE_CODE: c_int = 0x200002;
    #[cfg(target_os = "linux")]
    pub const MISSING: &str = "Install libcurl (libcurl4 on Debian or Ubuntu), then retry.";
    #[cfg(target_os = "macos")]
    pub const MISSING: &str = "The system libcurl library could not be loaded.";
    const GLOBAL_DEFAULT: c_long = 3;
    const RTLD_NOW: c_int = 2;

    unsafe extern "C" {
        fn dlopen(filename: *const c_char, flags: c_int) -> *mut c_void;
        fn dlsym(handle: *mut c_void, symbol: *const c_char) -> *mut c_void;
    }

    pub struct Curl {
        pub easy_init: unsafe extern "C" fn() -> *mut c_void,
        pub easy_setopt: unsafe extern "C" fn(*mut c_void, c_int, ...) -> c_int,
        pub easy_perform: unsafe extern "C" fn(*mut c_void) -> c_int,
        pub easy_getinfo: unsafe extern "C" fn(*mut c_void, c_int, ...) -> c_int,
        pub easy_cleanup: unsafe extern "C" fn(*mut c_void),
        pub slist_append: unsafe extern "C" fn(*mut c_void, *const c_char) -> *mut c_void,
        pub slist_free_all: unsafe extern "C" fn(*mut c_void),
    }

    /// Cache a loaded library, but retry a missing package on the next request.
    /// A user can install libcurl while OpenArc is running.
    pub fn library() -> Option<&'static Curl> {
        static CURL: OnceLock<Option<Curl>> = OnceLock::new();
        static LOADING: std::sync::Mutex<()> = std::sync::Mutex::new(());
        if let Some(cached) = CURL.get() {
            return cached.as_ref();
        }
        let _guard = LOADING.lock().ok()?;
        if let Some(cached) = CURL.get() {
            return cached.as_ref();
        }
        let handle = [c"libcurl.so.4", c"libcurl-gnutls.so.4", c"/usr/lib/libcurl.4.dylib"]
            .iter()
            // SAFETY: each name is NUL-terminated. The library stays loaded for the process lifetime.
            .map(|name| unsafe { dlopen(name.as_ptr(), RTLD_NOW) })
            .find(|handle| !handle.is_null())?;
        CURL.get_or_init(|| {
            // SAFETY: dlsym with NUL-terminated names; each symbol is cast to its documented signature.
            unsafe {
                let symbol = |name: &std::ffi::CStr| {
                    let pointer = dlsym(handle, name.as_ptr());
                    (!pointer.is_null()).then_some(pointer)
                };
                let global_init: unsafe extern "C" fn(c_long) -> c_int =
                    std::mem::transmute(symbol(c"curl_global_init")?);
                global_init(GLOBAL_DEFAULT);
                Some(Curl {
                    easy_init: std::mem::transmute(symbol(c"curl_easy_init")?),
                    easy_setopt: std::mem::transmute(symbol(c"curl_easy_setopt")?),
                    easy_perform: std::mem::transmute(symbol(c"curl_easy_perform")?),
                    easy_getinfo: std::mem::transmute(symbol(c"curl_easy_getinfo")?),
                    easy_cleanup: std::mem::transmute(symbol(c"curl_easy_cleanup")?),
                    slist_append: std::mem::transmute(symbol(c"curl_slist_append")?),
                    slist_free_all: std::mem::transmute(symbol(c"curl_slist_free_all")?),
                })
            }
        })
        .as_ref()
    }
}

#[cfg(all(test, any(target_os = "linux", windows)))]
mod tests {
    use std::io::{Read, Write};

    /// A server on this machine that answers one request with `answer` and hands back what it was sent.
    fn serve_once(answer: &'static [u8]) -> (String, std::thread::JoinHandle<Vec<u8>>) {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/v1/sync/pull?x=1", listener.local_addr().unwrap());
        let served = std::thread::spawn(move || {
            let (mut stream, _) = listener.accept().unwrap();
            let mut request = Vec::new();
            let mut buffer = [0u8; 4096];
            loop {
                let read = stream.read(&mut buffer).unwrap();
                request.extend_from_slice(&buffer[..read]);
                let text = String::from_utf8_lossy(&request);
                if let Some(end) = text.find("\r\n\r\n") {
                    let length = text
                        .lines()
                        .find_map(|line| line.to_ascii_lowercase().strip_prefix("content-length:").map(str::to_owned))
                        .map_or(0, |length| length.trim().parse::<usize>().unwrap());
                    if request.len() >= end + 4 + length {
                        break;
                    }
                }
            }
            stream.write_all(answer).unwrap();
            request
        });
        (url, served)
    }

    #[test]
    fn a_post_carries_its_headers_and_body_and_reads_the_answer() {
        let (url, served) = serve_once(b"HTTP/1.1 409 Conflict\r\nContent-Length: 4\r\nConnection: close\r\n\r\nbusy");
        let answer = super::request(
            "POST",
            &url,
            &[("Content-Type", "application/json"), ("Authorization", "Bearer token")],
            Some(br#"{"cursor":0}"#),
        );
        assert_eq!(answer, Some((409, b"busy".to_vec())));
        let request = String::from_utf8(served.join().unwrap()).unwrap();
        assert!(request.starts_with("POST /v1/sync/pull?x=1 HTTP/1.1\r\n"), "{request}");
        assert!(request.contains("Authorization: Bearer token\r\n"), "{request}");
        assert!(request.ends_with(r#"{"cursor":0}"#), "{request}");
    }

    #[test]
    fn a_get_names_the_app_and_follows_a_redirect() {
        let (target, served) = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\nicon");
        let moved =
            format!("HTTP/1.1 301 Moved\r\nLocation: {target}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        let (url, first) = serve_once(moved.leak().as_bytes());
        assert_eq!(super::request("GET", &url, &[], None), Some((200, b"icon".to_vec())));
        first.join().unwrap();
        let request = String::from_utf8(served.join().unwrap()).unwrap();
        assert!(request.contains("User-Agent: OpenArc\r\n"), "{request}");

        let (url, served) = serve_once(b"HTTP/1.1 200 OK\r\nContent-Length: 0\r\nConnection: close\r\n\r\n");
        super::request("GET", &url, &[("User-Agent", "Page")], None);
        let request = String::from_utf8(served.join().unwrap()).unwrap();
        assert!(request.contains("User-Agent: Page\r\n") && !request.contains("OpenArc"), "{request}");
    }

    #[test]
    fn a_streamed_answer_comes_in_pieces_with_its_status() {
        let (url, served) = serve_once(
            b"HTTP/1.1 200 OK\r\nContent-Type: text/event-stream\r\nConnection: close\r\n\r\ndata: one\n\ndata: two\n\n",
        );
        let mut received = Vec::new();
        let mut statuses = Vec::new();
        let status = super::stream_request(
            "POST",
            &url,
            &[("Content-Type", "application/json")],
            Some(b"{}"),
            &mut |status, bytes| {
                statuses.push(status);
                received.extend_from_slice(bytes);
                true
            },
        );
        assert_eq!(status, Ok(200));
        assert_eq!(received, b"data: one\n\ndata: two\n\n");
        assert!(statuses.iter().all(|status| *status == 200));
        let request = String::from_utf8(served.join().unwrap()).unwrap();
        assert!(request.starts_with("POST /v1/sync/pull?x=1 HTTP/1.1\r\n"), "{request}");
    }

    #[test]
    fn no_answer_reads_as_none() {
        let listener = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
        let url = format!("http://{}/", listener.local_addr().unwrap());
        drop(listener);
        assert_eq!(super::request("GET", &url, &[], None), None);
    }
}
