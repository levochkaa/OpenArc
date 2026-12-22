//! Platform helpers for the agent service on Windows and Linux. The shell prompts for consent and uses the
//! same saved sign-ins as Settings.

/// The process on the other end of the connected Unix socket `socket`, or 0.
pub fn peer_pid(socket: i32) -> i32 {
    #[cfg(target_os = "linux")]
    {
        #[repr(C)]
        struct Credentials {
            pid: i32,
            uid: u32,
            gid: u32,
        }
        unsafe extern "C" {
            fn getsockopt(socket: i32, level: i32, name: i32, value: *mut std::ffi::c_void, length: *mut u32) -> i32;
        }
        const SOL_SOCKET: i32 = 1;
        const SO_PEERCRED: i32 = 17;
        let mut credentials = Credentials { pid: 0, uid: 0, gid: 0 };
        let mut length = std::mem::size_of::<Credentials>() as u32;
        // SAFETY: reads an option of a descriptor into a structure of its size; a bad one answers an error.
        let read = unsafe {
            getsockopt(socket, SOL_SOCKET, SO_PEERCRED, (&mut credentials as *mut Credentials).cast(), &mut length)
        };
        if read == 0 { credentials.pid } else { 0 }
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = socket;
        0
    }
}

/// Windows: the process on the other end of the connected AF_UNIX socket `socket` (`SIO_AF_UNIX_GETPEERPID`), or 0.
#[cfg(windows)]
pub fn socket_peer_pid(socket: u64) -> i32 {
    use windows_sys::Win32::Networking::WinSock::{SOCKET, WSAIoctl};
    /// `_WSAIOR(IOC_VENDOR, 256)`.
    const SIO_AF_UNIX_GETPEERPID: u32 = 0x5800_0100;
    let mut pid: u32 = 0;
    let mut returned: u32 = 0;
    // SAFETY: an ioctl that writes the peer's process id into a value of its size; a bad socket answers an error.
    let result = unsafe {
        WSAIoctl(
            socket as SOCKET,
            SIO_AF_UNIX_GETPEERPID,
            std::ptr::null(),
            0,
            (&mut pid as *mut u32).cast(),
            std::mem::size_of::<u32>() as u32,
            &mut returned,
            std::ptr::null_mut(),
            None,
        )
    };
    if result == 0 { pid as i32 } else { 0 }
}

/// Rust programs ignore SIGPIPE already; nothing to do.
pub fn no_sigpipe(_socket: i32) {}

/// Sets the file mode mask, returning the one before (Unix).
pub fn umask(mask: u32) -> u32 {
    #[cfg(unix)]
    {
        unsafe extern "C" {
            #[link_name = "umask"]
            fn system_umask(mask: u32) -> u32;
        }
        // SAFETY: changes the process's mask only.
        unsafe { system_umask(mask) }
    }
    #[cfg(not(unix))]
    {
        let _ = mask;
        0
    }
}

/// The executables from `pid` outward to the first process without a parent (Linux, from `/proc`; Windows, from a
/// snapshot of the processes and each one's image path).
#[cfg(windows)]
pub fn process_chain(pid: i32) -> Vec<String> {
    use windows_sys::Win32::{
        Foundation::{CloseHandle, FILETIME, INVALID_HANDLE_VALUE},
        System::{
            Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
            },
            Threading::{GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW},
        },
    };
    // SAFETY: a snapshot of the processes, closed below.
    let snapshot = unsafe { CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0) };
    if snapshot == INVALID_HANDLE_VALUE {
        return Vec::new();
    }
    let mut parents = std::collections::HashMap::new();
    let mut names = std::collections::HashMap::new();
    // SAFETY: a zeroed entry with its size set, as the walk asks.
    let mut entry: PROCESSENTRY32W = unsafe { std::mem::zeroed() };
    entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
    // SAFETY: the snapshot is open and the entry sized.
    let mut more = unsafe { Process32FirstW(snapshot, &mut entry) } != 0;
    while more {
        parents.insert(entry.th32ProcessID, entry.th32ParentProcessID);
        let length = entry.szExeFile.iter().position(|unit| *unit == 0).unwrap_or(entry.szExeFile.len());
        names.insert(entry.th32ProcessID, String::from_utf16_lossy(&entry.szExeFile[..length]));
        // SAFETY: as above.
        more = unsafe { Process32NextW(snapshot, &mut entry) } != 0;
    }
    // SAFETY: the snapshot's own handle.
    unsafe { CloseHandle(snapshot) };
    // The image's path and when the process started.
    let image = |pid: u32| -> Option<(String, u64)> {
        // SAFETY: a query-only handle, closed below; a process that is gone or protected answers null.
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if process.is_null() {
            return None;
        }
        let mut buffer = vec![0u16; 1024];
        let mut length = buffer.len() as u32;
        // SAFETY: the buffer holds `length` units; the call writes the path's length back.
        let read = unsafe { QueryFullProcessImageNameW(process, 0, buffer.as_mut_ptr(), &mut length) };
        // SAFETY: zeroed times, which the call fills in.
        let mut times: [FILETIME; 4] = unsafe { std::mem::zeroed() };
        let [created, exited, kernel, user] = &mut times;
        // SAFETY: the handle opened above and four times of our own.
        let timed = unsafe { GetProcessTimes(process, created, exited, kernel, user) };
        // SAFETY: the handle opened above.
        unsafe { CloseHandle(process) };
        let started = (u64::from(times[0].dwHighDateTime) << 32) | u64::from(times[0].dwLowDateTime);
        (read != 0 && timed != 0).then(|| (String::from_utf16_lossy(&buffer[..length as usize]), started))
    };
    let mut chain = Vec::new();
    let mut seen = std::collections::HashSet::new();
    let mut current = pid as u32;
    // Windows gives an ended parent's id to a younger process, which is nobody's parent here: the walk ends there, at a
    // loop, a gap or 32 steps.
    let mut child_started = u64::MAX;
    while current > 4 && chain.len() < 32 && seen.insert(current) {
        match image(current) {
            Some((_, started)) if started > child_started => break,
            Some((path, started)) => {
                chain.push(path);
                child_started = started;
            }
            None => match names.get(&current) {
                Some(name) => chain.push(name.clone()),
                None => break,
            },
        }
        match parents.get(&current) {
            Some(&parent) if parent != current => current = parent,
            _ => break,
        }
    }
    chain
}

/// The executables from `pid` outward to the first process without a parent (Linux, from `/proc`).
#[cfg(not(windows))]
pub fn process_chain(pid: i32) -> Vec<String> {
    let mut chain = Vec::new();
    let mut current = pid;
    while current > 1 && chain.len() < 32 {
        let Ok(executable) = std::fs::read_link(format!("/proc/{current}/exe")) else { break };
        chain.push(executable.to_string_lossy().into_owned());
        let parent = std::fs::read_to_string(format!("/proc/{current}/stat")).ok().and_then(|stat| {
            // "pid (name) state ppid …": the name may hold spaces and parentheses.
            stat.rsplit_once(')')?.1.split_whitespace().nth(1)?.parse::<i32>().ok()
        });
        match parent {
            Some(parent) if parent != current => current = parent,
            _ => break,
        }
    }
    chain
}

pub fn bundle_identifier(_path: &str) -> Option<String> {
    None
}

pub fn app_name(_path: &str) -> Option<String> {
    None
}

pub fn app_icon_png(_path: &str, _points: f64, _scale: f64) -> Option<Vec<u8>> {
    None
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

/// The name a download of `url` gets: the address's last path segment, without what a file name cannot hold;
/// `download` for an address without one.
fn file_name(url: &str) -> String {
    let address = url.split(['?', '#']).next().unwrap_or(url);
    let rest = address.split_once("://").map_or(address, |(_, rest)| rest);
    let path = rest.split_once('/').map_or("", |(_, path)| path);
    let name: String = path
        .rsplit('/')
        .next()
        .unwrap_or_default()
        .chars()
        .filter(|character| character.is_alphanumeric() || "._-".contains(*character))
        .collect();
    if name.trim_matches('.').is_empty() { "download".to_owned() } else { name }
}

/// Fetches `url` with these headers (empty ones left out) and writes the body to `destination`: the answer's JSON
/// (`status`, `bytes`, `file`, the name to keep it under, or `error`). Waits for the answer, so call it off the main
/// thread.
pub fn download(url: &str, cookie: &str, user_agent: &str, referer: &str, destination: &str) -> String {
    let headers: Vec<(&str, &str)> = [("Cookie", cookie), ("User-Agent", user_agent), ("Referer", referer)]
        .into_iter()
        .filter(|(_, value)| !value.is_empty())
        .collect();
    match crate::request("GET", url, &headers, None) {
        Some((status, body)) => match std::fs::write(destination, &body) {
            Ok(()) => serde_like(&[
                ("status", status.to_string()),
                ("bytes", body.len().to_string()),
                // The file's name, as the Mac answers: the caller makes the path it is kept at from it.
                ("file", quoted(&file_name(url))),
            ]),
            Err(error) => serde_like(&[("error", quoted(&error.to_string()))]),
        },
        None => serde_like(&[("error", quoted("The download failed."))]),
    }
}

fn quoted(text: &str) -> String {
    let mut out = String::from("\"");
    for char in text.chars() {
        match char {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            char if (char as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", char as u32)),
            char => out.push(char),
        }
    }
    out.push('"');
    out
}

/// A JSON object of already written values.
fn serde_like(fields: &[(&str, String)]) -> String {
    let body: Vec<String> = fields.iter().map(|(key, value)| format!("\"{key}\":{value}")).collect();
    format!("{{{}}}", body.join(","))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_download_is_named_after_its_address() {
        assert_eq!(file_name("https://example.com/files/report.pdf?version=2#page=3"), "report.pdf");
        assert_eq!(file_name("https://example.com/a/b/r%C3%A9sum%C3%A9 (1).txt"), "rC3A9sumC3A91.txt");
        for unnamed in ["https://example.com", "https://example.com/", "https://example.com/files/", "https://a/.."] {
            assert_eq!(file_name(unnamed), "download", "{unnamed}");
        }
    }
}
