//! Windows and Linux: the agent socket's native pieces where the platform has them (the socket's peer and the
//! programs it runs under on Linux), and nothing where it does not yet (the person's question, which refuses, and
//! the keychain). The chat's own socket needs none of the question (docs/chat.md).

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

/// The executables from `pid` outward to the first process without a parent (Linux, from `/proc`).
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

/// No question shows here yet: the request is refused for now.
#[allow(clippy::too_many_arguments)]
pub fn ask(
    _title: &str,
    _detail: &str,
    _app_path: Option<&str>,
    _buttons: [&str; 3],
    _timeout_seconds: f64,
    _activate: bool,
    done: impl FnOnce(Answer) + 'static,
) {
    done(Answer::Unanswered);
}

/// No keychain here yet.
pub fn keychain_accounts(_prefix: &str) -> Vec<(String, String)> {
    Vec::new()
}

/// Fetches `url` with these headers (empty ones left out) and writes the body to `destination`: the answer's JSON
/// (`status`, `bytes`, `file`, `contentType`, or `error`). Waits for the answer, so call it off the main thread.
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
                ("file", quoted(destination)),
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
