//! Windows and Linux: whether the system has an app for a link's scheme (`slack:`, `zoommtg:`, `mailto:`), and
//! opening the link in it.

/// Whether a program is registered for `scheme` (lowercase, without the colon).
#[cfg(windows)]
pub fn has_app(scheme: &str) -> bool {
    use windows_sys::Win32::UI::Shell::{ASSOCF_IS_PROTOCOL, ASSOCSTR_EXECUTABLE, AssocQueryStringW};
    let scheme: Vec<u16> = scheme.encode_utf16().chain(Some(0)).collect();
    let mut length = 0u32;
    // SAFETY: a NUL-terminated scheme; with no buffer the call only answers the length of the program's path.
    let result = unsafe {
        AssocQueryStringW(
            ASSOCF_IS_PROTOCOL,
            ASSOCSTR_EXECUTABLE,
            scheme.as_ptr(),
            std::ptr::null(),
            std::ptr::null_mut(),
            &mut length,
        )
    };
    result >= 0 && length > 0
}

/// Whether a desktop entry handles `scheme` (lowercase, without the colon).
#[cfg(target_os = "linux")]
pub fn has_app(scheme: &str) -> bool {
    std::process::Command::new("xdg-mime")
        .args(["query", "default", &format!("x-scheme-handler/{scheme}")])
        .output()
        .is_ok_and(|output| output.status.success() && !output.stdout.trim_ascii().is_empty())
}

/// Opens `url` in the app the system has for it, without waiting; false when the request could not start. On a
/// thread of its own: the request delivers the calling thread's window messages while the app starts, which the
/// interface cannot take in the middle of handling one.
#[cfg(windows)]
pub fn open(url: &str) -> bool {
    use windows_sys::Win32::UI::{Shell::ShellExecuteW, WindowsAndMessaging::SW_SHOWNORMAL};
    let verb: Vec<u16> = "open".encode_utf16().chain(Some(0)).collect();
    let url: Vec<u16> = url.encode_utf16().chain(Some(0)).collect();
    let request = move || {
        // SAFETY: NUL-terminated strings that live for the call.
        unsafe {
            ShellExecuteW(
                std::ptr::null_mut(),
                verb.as_ptr(),
                url.as_ptr(),
                std::ptr::null(),
                std::ptr::null(),
                SW_SHOWNORMAL,
            )
        };
    };
    std::thread::Builder::new().name("openarc-app-link".into()).spawn(request).is_ok()
}

/// Opens `url` in the app the system has for it, without waiting; false when `xdg-open` could not start.
#[cfg(target_os = "linux")]
pub fn open(url: &str) -> bool {
    let mut command = std::process::Command::new("xdg-open");
    crate::page_tools::restore_system_language(&mut command);
    command
        .arg(url)
        .stdin(std::process::Stdio::null())
        .stdout(std::process::Stdio::null())
        .stderr(std::process::Stdio::null())
        .spawn()
        .is_ok()
}
