//! Windows: the installer registers OpenArc with Default Apps under its app id (`script/windows/installer.nsi`:
//! `Software\Clients\StartMenuInternet\<id>`, the `<id>HTML` class for http, https and pages); the person makes it the
//! default in Settings ▸ Apps ▸ Default apps, which the app opens at its page. A build compiled with
//! `OPENARC_APP_ID` (a test install) registers and looks under that id.

use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};

/// The app id: the installer's registrations, the data folder's name and the AppUserModelID the taskbar, the Start
/// menu's shortcut and notifications group the app under.
pub fn app_id() -> &'static str {
    option_env!("OPENARC_APP_ID").unwrap_or("OpenArc")
}

fn wide(text: &str) -> Vec<u16> {
    text.encode_utf16().chain(std::iter::once(0)).collect()
}

/// A string value under HKEY_CURRENT_USER.
fn user_string(key: &str, value: Option<&str>) -> Option<String> {
    let (key, value) = (wide(key), value.map(wide));
    let value_pointer = value.as_ref().map_or(std::ptr::null(), |value| value.as_ptr());
    let mut buffer = vec![0u16; 512];
    let mut size = (buffer.len() * 2) as u32;
    // SAFETY: NUL-terminated names and a buffer of `size` bytes.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            key.as_ptr(),
            value_pointer,
            RRF_RT_REG_SZ,
            std::ptr::null_mut(),
            buffer.as_mut_ptr().cast(),
            &mut size,
        )
    };
    if status != 0 {
        return None;
    }
    buffer.truncate((size as usize / 2).saturating_sub(1));
    Some(String::from_utf16_lossy(&buffer))
}

fn registered() -> bool {
    user_string(&format!("Software\\Clients\\StartMenuInternet\\{}", app_id()), None).is_some()
}

/// Whether the person's choice for https is OpenArc's class. A build the installer did not register can't become the
/// default, so it never asks.
pub fn is_default() -> bool {
    if !registered() {
        return true;
    }
    let choice = user_string(
        "Software\\Microsoft\\Windows\\Shell\\Associations\\UrlAssociations\\https\\UserChoice",
        Some("ProgId"),
    );
    choice.is_some_and(|choice| choice.eq_ignore_ascii_case(&format!("{}HTML", app_id())))
}

/// Settings ▸ Links' opt-in: on, OpenArc's Default apps registration offers it for `mailto:` (its HTML class
/// opens links) and Default apps opens at its page, where the person picks it for email; off, the offer goes.
pub fn set_email_app(on: bool) {
    use windows_sys::Win32::System::Registry::{
        HKEY, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    };
    if !registered() {
        return;
    }
    let key = wide(&format!("Software\\Clients\\StartMenuInternet\\{}\\Capabilities\\URLAssociations", app_id()));
    let name = wide("mailto");
    let mut handle: HKEY = std::ptr::null_mut();
    // SAFETY: NUL-terminated names; the key opened is closed below.
    if unsafe { RegOpenKeyExW(HKEY_CURRENT_USER, key.as_ptr(), 0, KEY_SET_VALUE, &mut handle) } != 0 {
        return;
    }
    if on {
        let value = wide(&format!("{}HTML", app_id()));
        // SAFETY: a NUL-terminated UTF-16 value of the given byte length.
        unsafe { RegSetValueExW(handle, name.as_ptr(), 0, REG_SZ, value.as_ptr().cast(), (value.len() * 2) as u32) };
    } else {
        // SAFETY: an open key and a NUL-terminated name.
        unsafe { RegDeleteValueW(handle, name.as_ptr()) };
    }
    // SAFETY: the key opened above.
    unsafe { RegCloseKey(handle) };
    if on {
        make_default();
    }
}

/// Opens Default apps at OpenArc's page, where the person makes it the browser.
pub fn make_default() {
    let target = format!("ms-settings:defaultapps?registeredAppUser={}", app_id());
    let (operation, target) = (wide("open"), wide(&target));
    // SAFETY: NUL-terminated strings; no window owns the request.
    unsafe {
        windows_sys::Win32::UI::Shell::ShellExecuteW(
            std::ptr::null_mut(),
            operation.as_ptr(),
            target.as_ptr(),
            std::ptr::null(),
            std::ptr::null(),
            windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL,
        );
    }
}
