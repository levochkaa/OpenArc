//! Windows: the taskbar button's jump list, its Tasks section: each task a shortcut to a program with its switches, as
//! the Mac's Dock menu lists the same commands.

use std::path::Path;

use ::windows::{
    Win32::{
        Foundation::PROPERTYKEY,
        System::Com::{
            CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
            StructuredStorage::{PROPVAR_CHANGE_FLAGS, PROPVARIANT, PropVariantChangeType},
        },
        System::Variant::VT_LPWSTR,
        UI::Shell::{
            Common::{IObjectArray, IObjectCollection},
            DestinationList, EnumerableObjectCollection, ICustomDestinationList, IShellLinkW,
            PropertiesSystem::IPropertyStore,
            ShellLink,
        },
    },
    core::{GUID, HSTRING, Interface},
};

/// `PKEY_Title`: a task's name in the list.
const PKEY_TITLE: PROPERTYKEY = PROPERTYKEY { fmtid: GUID::from_u128(0xf29f85e0_4ff9_1068_ab91_08002b27b3d9), pid: 2 };

/// Replaces the Tasks of the jump list of the app `app_id` (the windows' and shortcuts' AppUserModelID): each `(title,
/// switches)` starts `program` with them, under the icon of the program at `icon`.
pub fn set_tasks(app_id: &str, program: &Path, icon: &Path, tasks: &[(&str, &str)]) -> Result<(), String> {
    let error = |error: ::windows::core::Error| error.to_string();
    // SAFETY: COM calls on this thread with strings that outlive them; the objects release themselves.
    unsafe {
        // The shell's thread already joined an apartment; this only makes sure.
        struct Apartment;
        impl Drop for Apartment {
            fn drop(&mut self) {
                // SAFETY: paired with a successful CoInitializeEx on this thread.
                unsafe { CoUninitialize() }
            }
        }
        let _apartment = CoInitializeEx(None, COINIT_APARTMENTTHREADED).is_ok().then(|| Apartment);
        let list: ICustomDestinationList =
            CoCreateInstance(&DestinationList, None, CLSCTX_INPROC_SERVER).map_err(error)?;
        list.SetAppID(&HSTRING::from(app_id)).map_err(error)?;
        let mut slots = 0u32;
        let _removed: IObjectArray = list.BeginList(&mut slots).map_err(error)?;
        let collection: IObjectCollection =
            CoCreateInstance(&EnumerableObjectCollection, None, CLSCTX_INPROC_SERVER).map_err(error)?;
        for (title, switches) in tasks {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(error)?;
            link.SetPath(&HSTRING::from(program.as_os_str())).map_err(error)?;
            link.SetArguments(&HSTRING::from(*switches)).map_err(error)?;
            link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0).map_err(error)?;
            link.SetDescription(&HSTRING::from(*title)).map_err(error)?;
            let store: IPropertyStore = link.cast().map_err(error)?;
            let mut value = PROPVARIANT::default();
            PropVariantChangeType(&mut value, &PROPVARIANT::from(*title), PROPVAR_CHANGE_FLAGS(0), VT_LPWSTR)
                .map_err(error)?;
            store.SetValue(&PKEY_TITLE, &value).map_err(error)?;
            store.Commit().map_err(error)?;
            collection.AddObject(&link).map_err(error)?;
        }
        let tasks: IObjectArray = collection.cast().map_err(error)?;
        list.AddUserTasks(&tasks).map_err(error)?;
        list.CommitList().map_err(error)?;
    }
    Ok(())
}
