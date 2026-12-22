//! Windows and Linux: an installed site's launcher, as a Mac app's bundle is one: a Start menu shortcut in
//! `<app id> Apps` (the uninstaller removes them with the browser) with the app's own AppUserModelID (Windows), or a
//! desktop entry in the user's applications whose window class is the app's own (Linux). Either starts the browser's
//! program with `--web-app-bundle=<folder>`.

use std::path::{Path, PathBuf};

/// What a launcher shows and starts.
pub struct Launcher<'a> {
    /// The app's identifier (`app-<hash>`).
    pub identifier: &'a str,
    pub name: &'a str,
    pub description: Option<&'a str>,
    /// The browser's program the launcher starts.
    pub program: &'a Path,
    /// The installed app's folder.
    pub folder: &'a Path,
    /// The app's icon: a PNG (Linux) and an ICO (Windows), none for the program's own.
    pub icon_png: Option<&'a Path>,
    pub icon_ico: Option<&'a Path>,
}

/// The launch argument that opens the app's window.
pub fn bundle_argument(folder: &Path) -> String {
    format!("--web-app-bundle={}", folder.display())
}

/// The AppUserModelID of the app's windows and its shortcut (Windows), apart from the browser's.
pub fn app_user_model_id(identifier: &str) -> String {
    #[cfg(windows)]
    let base = crate::app_id();
    #[cfg(not(windows))]
    let base = "OpenArc";
    format!("{base}.WebApp.{identifier}")
}

/// The app's windows' X11 class, which its desktop entry's `StartupWMClass` names (Linux).
pub fn window_class(identifier: &str) -> String {
    format!("openarc-webapp-{identifier}")
}

/// Makes or replaces the app's launcher.
pub fn create(launcher: &Launcher) -> Result<PathBuf, String> {
    #[cfg(windows)]
    return windows::create(launcher);
    #[cfg(not(windows))]
    return linux::create(launcher);
}

/// Where the app's launcher is made.
pub fn path(identifier: &str, name: &str) -> Option<PathBuf> {
    #[cfg(windows)]
    {
        let _ = identifier;
        windows::shortcut_path(name)
    }
    #[cfg(not(windows))]
    {
        let _ = name;
        linux::entry_path(identifier)
    }
}

/// Removes the app's launcher, if there is one.
pub fn remove(identifier: &str, name: &str) {
    #[cfg(windows)]
    windows::remove(identifier, name);
    #[cfg(not(windows))]
    {
        let _ = name;
        linux::remove(identifier);
    }
}

#[cfg(not(windows))]
mod linux {
    use super::*;
    use crate::desktop_entry::{argument, command, value};

    fn applications() -> Option<PathBuf> {
        let data = std::env::var_os("XDG_DATA_HOME")
            .filter(|data| !data.is_empty())
            .map(PathBuf::from)
            .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".local/share")))?;
        Some(data.join("applications"))
    }

    pub(super) fn entry_path(identifier: &str) -> Option<PathBuf> {
        Some(applications()?.join(format!("{}.desktop", window_class(identifier))))
    }

    pub(super) fn entry(launcher: &Launcher) -> String {
        let mut entry = String::from("[Desktop Entry]\nType=Application\nVersion=1.0\n");
        entry.push_str(&format!("Name={}\n", value(&launcher.name.replace(['\n', '\r'], " "))));
        if let Some(description) = launcher.description.filter(|text| !text.trim().is_empty()) {
            entry.push_str(&format!("Comment={}\n", value(&description.replace(['\n', '\r'], " "))));
        }
        // A desktop hides the entry once the browser's program is gone (its package removed).
        entry.push_str(&format!("TryExec={}\n", value(&launcher.program.to_string_lossy())));
        entry.push_str(&format!(
            "Exec={} {}\n",
            command(launcher.program),
            argument(&bundle_argument(launcher.folder))
        ));
        match launcher.icon_png {
            Some(icon) => entry.push_str(&format!("Icon={}\n", value(&icon.to_string_lossy()))),
            None => entry.push_str("Icon=openarc\n"),
        }
        entry.push_str(&format!("StartupWMClass={}\n", window_class(launcher.identifier)));
        entry.push_str("Terminal=false\nCategories=Network;WebBrowser;\n");
        entry
    }

    pub(super) fn create(launcher: &Launcher) -> Result<PathBuf, String> {
        let path = entry_path(launcher.identifier).ok_or("no home folder")?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        std::fs::write(&path, entry(launcher)).map_err(|error| error.to_string())?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let _ = std::fs::set_permissions(&path, std::fs::Permissions::from_mode(0o755));
        }
        Ok(path)
    }

    pub(super) fn remove(identifier: &str) {
        if let Some(path) = entry_path(identifier) {
            let _ = std::fs::remove_file(path);
        }
    }
}

#[cfg(windows)]
mod windows {
    use super::*;
    use ::windows::{
        Win32::{
            Foundation::PROPERTYKEY,
            System::{
                Com::{
                    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, IPersistFile,
                    StructuredStorage::{PROPVAR_CHANGE_FLAGS, PROPVARIANT, PropVariantChangeType},
                },
                Variant::VT_LPWSTR,
            },
            UI::Shell::{IShellLinkW, PropertiesSystem::IPropertyStore, ShellLink},
        },
        core::{GUID, HSTRING, Interface},
    };

    const PKEY_APP_USER_MODEL_ID: PROPERTYKEY =
        PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid: 5 };

    /// The person's desktop, wherever OneDrive or they moved it.
    fn desktop() -> Option<PathBuf> {
        use ::windows::Win32::{
            System::Com::CoTaskMemFree,
            UI::Shell::{FOLDERID_Desktop, KF_FLAG_DEFAULT, SHGetKnownFolderPath},
        };
        // SAFETY: the path Windows answers is read, then freed.
        unsafe {
            let path = SHGetKnownFolderPath(&FOLDERID_Desktop, KF_FLAG_DEFAULT, None).ok()?;
            let folder = path.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(path.0.cast()));
            folder
        }
    }

    fn folder() -> Option<PathBuf> {
        // Explorer sees no Start menu shortcut a package made.
        if crate::store_package::packaged() {
            return desktop();
        }
        let roaming = std::env::var_os("APPDATA").map(PathBuf::from)?;
        // `<app id> Apps`, which the uninstaller removes with the browser.
        Some(roaming.join("Microsoft\\Windows\\Start Menu\\Programs").join(format!("{} Apps", crate::app_id())))
    }

    /// The shortcut's file name: the app's name without the characters Windows refuses in one.
    pub(super) fn shortcut_path(name: &str) -> Option<PathBuf> {
        let clean: String =
            name.chars().map(|c| if "<>:\"/\\|?*".contains(c) || c.is_control() { '-' } else { c }).collect();
        let clean = clean.trim().trim_end_matches('.');
        Some(folder()?.join(format!("{}.lnk", if clean.is_empty() { "OpenArc Web App" } else { clean })))
    }

    pub(super) fn create(launcher: &Launcher) -> Result<PathBuf, String> {
        let path = shortcut_path(launcher.name).ok_or("no APPDATA folder")?;
        if let Some(folder) = path.parent() {
            std::fs::create_dir_all(folder).map_err(|error| error.to_string())?;
        }
        let arguments = format!("\"{}\"", bundle_argument(launcher.folder).replace('"', ""));
        let icon = launcher.icon_ico.unwrap_or(launcher.program);
        let identity = app_user_model_id(launcher.identifier);
        // SAFETY: COM calls on this thread with strings that outlive them; the objects release themselves.
        unsafe {
            // The shell's thread already joined an apartment; this only makes sure.
            let _ = CoInitializeEx(None, COINIT_APARTMENTTHREADED);
            let link: IShellLinkW =
                CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER).map_err(|error| error.to_string())?;
            link.SetPath(&HSTRING::from(launcher.program.as_os_str())).map_err(|error| error.to_string())?;
            link.SetArguments(&HSTRING::from(arguments)).map_err(|error| error.to_string())?;
            link.SetIconLocation(&HSTRING::from(icon.as_os_str()), 0).map_err(|error| error.to_string())?;
            if let Some(description) = launcher.description {
                let _ = link.SetDescription(&HSTRING::from(description));
            }
            let store: IPropertyStore = link.cast().map_err(|error| error.to_string())?;
            let mut value = PROPVARIANT::default();
            PropVariantChangeType(
                &mut value,
                &PROPVARIANT::from(identity.as_str()),
                PROPVAR_CHANGE_FLAGS(0),
                VT_LPWSTR,
            )
            .map_err(|error| error.to_string())?;
            store.SetValue(&PKEY_APP_USER_MODEL_ID, &value).map_err(|error| error.to_string())?;
            store.Commit().map_err(|error| error.to_string())?;
            let file: IPersistFile = link.cast().map_err(|error| error.to_string())?;
            file.Save(&HSTRING::from(path.as_os_str()), true.into()).map_err(|error| error.to_string())?;
        }
        Ok(path)
    }

    pub(super) fn remove(_identifier: &str, name: &str) {
        if let Some(path) = shortcut_path(name) {
            let _ = std::fs::remove_file(&path);
            // The folder goes with its last shortcut.
            if let Some(folder) = path.parent().filter(|_| !crate::store_package::packaged()) {
                let _ = std::fs::remove_dir(folder);
            }
        }
    }
}

#[cfg(all(test, not(windows)))]
mod tests {
    use super::*;

    #[test]
    fn a_desktop_entry_starts_the_app_by_its_folder() {
        let launcher = Launcher {
            identifier: "app-0123456789abcdef",
            name: "Sound Cloud",
            description: Some("Music\nand more"),
            program: Path::new("/opt/OpenArc/openarc"),
            folder: Path::new("/home/me/.local/share/openarc/Web Apps/Sound $Cloud.webapp"),
            icon_png: Some(Path::new("/home/me/.local/share/openarc/Web Apps/Sound $Cloud.webapp/Contents/icon.png")),
            icon_ico: None,
        };
        let entry = linux::entry(&launcher);
        assert!(entry.starts_with("[Desktop Entry]\nType=Application\n"));
        assert!(entry.contains("Name=Sound Cloud\n"));
        assert!(entry.contains("Comment=Music and more\n"));
        assert!(entry.contains(
            "Exec=\"/opt/OpenArc/openarc\" \"--web-app-bundle=/home/me/.local/share/openarc/Web Apps/Sound \\\\$Cloud.webapp\"\n"
        ));
        assert!(entry.contains("StartupWMClass=openarc-webapp-app-0123456789abcdef\n"));
        assert!(entry.contains("TryExec=/opt/OpenArc/openarc\n"));
        assert_eq!(app_user_model_id("app-1"), "OpenArc.WebApp.app-1");
    }
}
