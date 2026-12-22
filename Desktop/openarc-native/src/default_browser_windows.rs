//! Windows: the installer registers OpenArc with Default Apps under its app id (`script/windows/installer.nsi`:
//! `Software\Clients\StartMenuInternet\<id>`, the `<id>HTML` class for http, https and pages); the person makes it the
//! default in Settings ▸ Apps ▸ Default apps, which the app opens at its page. A build compiled with
//! `OPENARC_APP_ID` (a test install) registers and looks under that id. The Microsoft Store's package has no installer:
//! its manifest registers the links and files, under classes Windows names itself, and its page in Default apps goes by
//! its AppUserModelID.

use windows_sys::Win32::System::Registry::{HKEY_CURRENT_USER, RRF_RT_REG_SZ, RegGetValueW};

use crate::store_package;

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

/// Whether the installer, or the Store's package, registered this copy with Default apps: only then can Windows name
/// it the browser.
pub fn registered() -> bool {
    store_package::packaged()
        || user_string(&format!("Software\\Clients\\StartMenuInternet\\{}", app_id()), None).is_some()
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
    choice.is_some_and(|choice| match store_package::app_user_model_id() {
        // The class of a package's link names the app that registered it.
        Some(id) => user_string(&format!("Software\\Classes\\{choice}\\Application"), Some("AppUserModelID"))
            .is_some_and(|owner| owner.eq_ignore_ascii_case(id)),
        None => choice.eq_ignore_ascii_case(&format!("{}HTML", app_id())),
    })
}

/// Settings ▸ Links' opt-in: on, OpenArc's Default apps registration offers it for `mailto:` (its HTML class
/// opens links) and Default apps opens at its page, where the person picks it for email; off, the offer goes. The
/// Store's package always offers it, in its manifest.
pub fn set_email_app(on: bool) {
    use windows_sys::Win32::System::Registry::{
        HKEY, KEY_SET_VALUE, REG_SZ, RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegSetValueExW,
    };
    if store_package::packaged() {
        if on {
            make_default();
        }
        return;
    }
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

/// Opens Default apps at OpenArc's page, where the person makes it the browser. On a thread of its own: the request
/// waits for Settings to start and meanwhile delivers the calling thread's window messages (paints, activation),
/// which the interface cannot take while it still handles the click that asked.
pub fn make_default() {
    use windows_sys::Win32::{
        System::Com::{COINIT_APARTMENTTHREADED, COINIT_DISABLE_OLE1DDE, CoInitializeEx, CoUninitialize},
        UI::{
            Shell::{SEE_MASK_FLAG_NO_UI, SEE_MASK_NOASYNC, SHELLEXECUTEINFOW, ShellExecuteExW},
            WindowsAndMessaging::SW_SHOWNORMAL,
        },
    };
    let target = match store_package::app_user_model_id() {
        Some(id) => format!("ms-settings:defaultapps?registeredAUMID={id}"),
        None => format!("ms-settings:defaultapps?registeredAppUser={}", app_id()),
    };
    let request = move || {
        let (operation, target) = (wide("open"), wide(&target));
        // SAFETY: an apartment of this thread's own, left again; NUL-terminated strings that outlive the call; a
        // zeroed request is a valid one with no window, no parameters and no folder.
        unsafe {
            let apartment =
                CoInitializeEx(std::ptr::null(), (COINIT_APARTMENTTHREADED | COINIT_DISABLE_OLE1DDE) as u32);
            let mut info: SHELLEXECUTEINFOW = std::mem::zeroed();
            info.cbSize = std::mem::size_of::<SHELLEXECUTEINFOW>() as u32;
            // The thread ends after the call, so the request finishes inside it.
            info.fMask = SEE_MASK_NOASYNC | SEE_MASK_FLAG_NO_UI;
            info.lpVerb = operation.as_ptr();
            info.lpFile = target.as_ptr();
            info.nShow = SW_SHOWNORMAL;
            ShellExecuteExW(&mut info);
            if apartment >= 0 {
                CoUninitialize();
            }
        }
    };
    // A thread that cannot start leaves Default apps closed; the app goes on.
    let _ = std::thread::Builder::new().name("openarc-default-apps".into()).spawn(request);
}
