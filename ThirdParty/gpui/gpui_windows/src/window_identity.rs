//! The taskbar's identity of each window: the app's AppUserModelID, and, for a host whose executable is not the app's
//! program, the command, name and icon a window pinned to the taskbar starts with.

use windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        System::{
            Com::StructuredStorage::{PROPVAR_CHANGE_FLAGS, PROPVARIANT, PropVariantChangeType},
            Variant::VT_LPWSTR,
        },
        UI::Shell::PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
    },
    core::GUID,
};

use crate::HWND;

// The AppUserModel property set, from propkey.h.
const fn app_user_model_key(pid: u32) -> PROPERTYKEY {
    PROPERTYKEY {
        fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3),
        pid,
    }
}
const PKEY_APP_USER_MODEL_RELAUNCH_COMMAND: PROPERTYKEY = app_user_model_key(2);
const PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE: PROPERTYKEY = app_user_model_key(3);
const PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE: PROPERTYKEY = app_user_model_key(4);
const PKEY_APP_USER_MODEL_ID: PROPERTYKEY = app_user_model_key(5);

/// Gives `hwnd` the app's AppUserModelID, so the taskbar groups it with the app's shortcuts. A host that names its
/// app's program in `GPUI_RELAUNCH_COMMAND` (OpenArc's shell in Chrome's process) also gets that command, the app's
/// name and the icon of `GPUI_ICON_MODULE` (else the executable) on the window, which a pin starts.
pub(crate) fn set_window_app_identity(hwnd: HWND, identifier: &str, name: &str) {
    // SAFETY: a window this thread created and still owns.
    let store: IPropertyStore = match unsafe { SHGetPropertyStoreForWindow(hwnd) } {
        Ok(store) => store,
        Err(error) => {
            log::warn!("no property store for the window's AppUserModelID: {error}");
            return;
        }
    };
    let mut values = Vec::new();
    if let Some(command) = std::env::var_os("GPUI_RELAUNCH_COMMAND") {
        let icon = std::env::var_os("GPUI_ICON_MODULE")
            .map(std::path::PathBuf::from)
            .or_else(|| std::env::current_exe().ok());
        if let Some(icon) = icon {
            values.push((
                PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE,
                format!("{},0", icon.display()),
            ));
        }
        values.push((
            PKEY_APP_USER_MODEL_RELAUNCH_COMMAND,
            command.to_string_lossy().into_owned(),
        ));
        values.push((
            PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE,
            name.to_string(),
        ));
    }
    values.push((PKEY_APP_USER_MODEL_ID, identifier.to_string()));
    for (key, value) in values {
        // The shell reads these as VT_LPWSTR strings.
        let mut string = PROPVARIANT::default();
        // SAFETY: two PROPVARIANTs that outlive the call; `string` frees its copy when dropped.
        if let Err(error) = unsafe {
            PropVariantChangeType(
                &mut string,
                &PROPVARIANT::from(value.as_str()),
                PROPVAR_CHANGE_FLAGS(0),
                VT_LPWSTR,
            )
        } {
            log::warn!(
                "cannot make the window's AppUserModel property {}: {error}",
                key.pid
            );
            continue;
        }
        // SAFETY: a key and a value that outlive the call.
        if let Err(error) = unsafe { store.SetValue(&key, &string) } {
            log::warn!(
                "cannot set the window's AppUserModel property {}: {error}",
                key.pid
            );
        }
    }
    // SAFETY: the store of a live window.
    if let Err(error) = unsafe { store.Commit() } {
        log::warn!("cannot save the window's AppUserModelID: {error}");
    }
}

/// Takes the properties [`set_window_app_identity`] gave the window off it before it is destroyed, as the shell
/// requires.
pub(crate) fn clear_window_app_identity(hwnd: HWND) {
    // SAFETY: a window being destroyed on its thread.
    let Ok(store) = (unsafe { SHGetPropertyStoreForWindow::<IPropertyStore>(hwnd) }) else {
        return;
    };
    let empty = PROPVARIANT::default();
    for key in [
        PKEY_APP_USER_MODEL_ID,
        PKEY_APP_USER_MODEL_RELAUNCH_COMMAND,
        PKEY_APP_USER_MODEL_RELAUNCH_ICON_RESOURCE,
        PKEY_APP_USER_MODEL_RELAUNCH_DISPLAY_NAME_RESOURCE,
    ] {
        // SAFETY: a key and an empty value that outlive the call.
        unsafe { store.SetValue(&key, &empty) }.ok();
    }
    // SAFETY: the store of a live window.
    unsafe { store.Commit() }.ok();
}
