//! Windows: the app icon chosen in Settings ▸ Appearance. The system draws an app's icon in three places and takes each
//! from somewhere else:
//!
//! - a window's title bar, its row in Alt+Tab and its thumbnail's title show the window's own icon (`WM_SETICON`,
//!   its class's icons): [`set_window_icons`];
//! - the taskbar's button of running windows that carry an AppUserModelID shows the icon of the shortcut with that
//!   id in the Start menu, and only without such a shortcut the windows' relaunch icon
//!   (`System.AppUserModel.RelaunchIconResource`); it never shows the window's own icon. The taskbar reads the icon
//!   once, as it makes the button, and follows no later change of the shortcut, of the relaunch icon or of the
//!   icon cache (`SHCNE_ASSOCCHANGED`): the button is made anew by taking the windows off the taskbar and putting
//!   them back (`ITaskbarList`). The shell itself takes a while to read a changed shortcut again: a button made
//!   7 s after the change showed the new icon, one made within 2.5 s the old one for every first change after
//!   the app started and for some of the later ones;
//! - the Start menu's entry and a button pinned to the taskbar show their shortcut's icon.
//!
//! [`set_shell_icon`] covers the last two.

use windows_sys::Win32::{
    Foundation::{HWND, LPARAM},
    System::Threading::GetCurrentProcessId,
    UI::WindowsAndMessaging::{
        CreateIcon, EnumWindows, GCLP_HICON, GCLP_HICONSM, GWL_EXSTYLE, GWL_STYLE, GetSystemMetrics, GetWindowLongPtrW,
        GetWindowThreadProcessId, HICON, ICON_BIG, ICON_SMALL, SM_CXICON, SM_CXSMICON, SendMessageW, SetClassLongPtrW,
        WM_SETICON, WS_CAPTION, WS_EX_TOOLWINDOW,
    },
};

/// The two icons a window carries: the taskbar's and Alt+Tab's, and the title bar's.
struct Icons {
    big: HICON,
    small: HICON,
}

/// An icon `side` pixels square from the picture, its alpha kept.
fn icon(picture: &image::DynamicImage, side: i32) -> HICON {
    let side = side.clamp(16, 256);
    let mut pixels =
        picture.resize_exact(side as u32, side as u32, image::imageops::FilterType::Lanczos3).into_rgba8().into_raw();
    // Windows reads the color bits as BGRA.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    // One bit a pixel, each row padded to 16 bits; all clear, so the alpha alone decides what shows.
    let mask = vec![0u8; (side as usize).div_ceil(16) * 2 * side as usize];
    // SAFETY: both buffers hold `side` rows of `side` pixels and outlive the call, which copies them.
    unsafe { CreateIcon(std::ptr::null_mut(), side, side, 1, 32, mask.as_ptr(), pixels.as_ptr()) }
}

/// Gives a titled top-level window of this process, and its class, the icons `parameter` points at.
unsafe extern "system" fn give_icons(window: HWND, parameter: LPARAM) -> i32 {
    // SAFETY: `parameter` is the `Icons` `set_window_icons` keeps alive across `EnumWindows`; the rest are queries
    // and messages on a live window handle.
    unsafe {
        let icons = &*(parameter as *const Icons);
        let mut process = 0;
        GetWindowThreadProcessId(window, &mut process);
        // Menus, tooltips and the command bar are tool windows or have no caption: nothing shows their icon.
        let titled = GetWindowLongPtrW(window, GWL_STYLE) as u32 & WS_CAPTION == WS_CAPTION
            && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0;
        if process == GetCurrentProcessId() && titled {
            // The class's icon is what a window opened later starts with.
            SetClassLongPtrW(window, GCLP_HICON, icons.big as isize);
            SetClassLongPtrW(window, GCLP_HICONSM, icons.small as isize);
            SendMessageW(window, WM_SETICON, ICON_BIG as usize, icons.big as isize);
            SendMessageW(window, WM_SETICON, ICON_SMALL as usize, icons.small as isize);
        }
    }
    1
}

/// The picture last shown and the icons made from it, as numbers: a handle is no `Send` type.
static SHOWN: std::sync::Mutex<Option<(Vec<u8>, isize, isize)>> = std::sync::Mutex::new(None);

/// Shows the picture (PNG) as the icon of every window this process has open, and of those it opens later. The
/// icons live as long as the process, since the windows and their class go on using them; the same picture again
/// takes the icons it made before.
pub(crate) fn set_window_icons(png: &[u8]) {
    let mut shown = SHOWN.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    let known = shown.as_ref().filter(|(picture, ..)| picture.as_slice() == png).map(|(_, big, small)| (*big, *small));
    let (big, small) = match known {
        Some(handles) => handles,
        None => {
            let Ok(picture) = image::load_from_memory(png) else { return };
            // SAFETY: system metrics take no pointers.
            let (big, small) = unsafe { (GetSystemMetrics(SM_CXICON), GetSystemMetrics(SM_CXSMICON)) };
            let (big, small) = (icon(&picture, big), icon(&picture, small));
            if big.is_null() || small.is_null() {
                return;
            }
            *shown = Some((png.to_vec(), big as isize, small as isize));
            (big as isize, small as isize)
        }
    };
    drop(shown);
    let icons = Icons { big: big as HICON, small: small as HICON };
    // SAFETY: `icons` outlives the enumeration, which calls `give_icons` on this thread before it returns.
    unsafe { EnumWindows(Some(give_icons), &icons as *const Icons as LPARAM) };
}

mod shell {
    use std::path::{Path, PathBuf};

    use ::windows::{
        Win32::{
            Foundation::PROPERTYKEY,
            System::{
                Com::{
                    CLSCTX_INPROC_SERVER, COINIT_APARTMENTTHREADED, CoCreateInstance, CoInitializeEx, CoUninitialize,
                    IPersistFile, STGM_READWRITE,
                    StructuredStorage::{PROPVAR_CHANGE_FLAGS, PROPVARIANT, PropVariantChangeType},
                },
                Variant::VT_LPWSTR,
            },
            UI::Shell::{
                IShellLinkW, ITaskbarList,
                PropertiesSystem::{IPropertyStore, SHGetPropertyStoreForWindow},
                SHCNE_UPDATEITEM, SHCNF_PATHW, SHChangeNotify, ShellLink, TaskbarList,
            },
        },
        core::{BSTR, GUID, HSTRING, Interface},
    };
    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM},
        System::Threading::GetCurrentProcessId,
        UI::WindowsAndMessaging::{
            EnumWindows, GW_OWNER, GWL_EXSTYLE, GetForegroundWindow, GetWindow, GetWindowLongPtrW,
            GetWindowThreadProcessId, IsWindowVisible, WS_EX_TOOLWINDOW,
        },
    };

    // The AppUserModel property set, from propkey.h.
    const fn app_user_model_key(pid: u32) -> PROPERTYKEY {
        PROPERTYKEY { fmtid: GUID::from_u128(0x9f4c2855_9f79_4b39_a8d0_e1d42de1d5f3), pid }
    }
    const RELAUNCH_COMMAND: PROPERTYKEY = app_user_model_key(2);
    const RELAUNCH_ICON: PROPERTYKEY = app_user_model_key(3);
    const APP_ID: PROPERTYKEY = app_user_model_key(5);

    /// A string property of a store; `None` for one it lacks.
    fn text(store: &IPropertyStore, key: &PROPERTYKEY) -> Option<String> {
        // SAFETY: a key that outlives the call.
        let value = unsafe { store.GetValue(key) }.ok()?;
        Some(BSTR::try_from(&value).ok()?.to_string()).filter(|text| !text.is_empty())
    }

    fn set_text(store: &IPropertyStore, key: &PROPERTYKEY, text: &str) -> ::windows::core::Result<()> {
        // The shell reads these as VT_LPWSTR strings.
        let mut value = PROPVARIANT::default();
        // SAFETY: two PROPVARIANTs and a key that outlive the calls.
        unsafe {
            PropVariantChangeType(&mut value, &PROPVARIANT::from(text), PROPVAR_CHANGE_FLAGS(0), VT_LPWSTR)?;
            store.SetValue(key, &value)
        }
    }

    /// What [`give_relaunch_icon`] gives the windows, and whether any of them took a new one.
    struct Relaunch {
        resource: String,
        changed: bool,
    }

    /// Gives a window of this process that carries a relaunch command the relaunch icon `parameter` points at.
    unsafe extern "system" fn give_relaunch_icon(window: HWND, parameter: LPARAM) -> i32 {
        // SAFETY: `parameter` is the `Relaunch` `set_relaunch_icon` keeps alive across `EnumWindows`; the rest are
        // queries on a live window handle.
        unsafe {
            let relaunch = &mut *(parameter as *mut Relaunch);
            let mut process = 0;
            GetWindowThreadProcessId(window, &mut process);
            if process == GetCurrentProcessId()
                && let Ok(store) =
                    SHGetPropertyStoreForWindow::<IPropertyStore>(::windows::Win32::Foundation::HWND(window))
                && text(&store, &RELAUNCH_COMMAND).is_some()
                && text(&store, &RELAUNCH_ICON).as_deref() != Some(relaunch.resource.as_str())
            {
                match set_text(&store, &RELAUNCH_ICON, &relaunch.resource) {
                    Ok(()) => relaunch.changed = true,
                    Err(error) => eprintln!("cannot set a window's relaunch icon: {error}"),
                }
            }
        }
        1
    }

    /// Makes `icon` (an `.ico`, or a program for its own icon) the relaunch icon of this process's windows: of
    /// those open, and of those opened later, which GPUI gives the icon of `GPUI_ICON_MODULE`. Whether an open
    /// window took a new one.
    fn set_relaunch_icon(icon: &Path) -> bool {
        // SAFETY: Windows' environment is safe to change while other threads run.
        unsafe { std::env::set_var("GPUI_ICON_MODULE", icon) };
        let mut relaunch = Relaunch { resource: format!("{},0", icon.display()), changed: false };
        // SAFETY: `relaunch` outlives the enumeration, which calls `give_relaunch_icon` on this thread before it
        // returns.
        unsafe { EnumWindows(Some(give_relaunch_icon), &mut relaunch as *mut Relaunch as LPARAM) };
        relaunch.changed
    }

    /// Notes a window of this process the taskbar gives a button: shown, unowned and no tool window.
    unsafe extern "system" fn note_taskbar_window(window: HWND, parameter: LPARAM) -> i32 {
        // SAFETY: `parameter` is the list `remake_taskbar_button` keeps alive across `EnumWindows`; the rest are
        // queries on a live window handle.
        unsafe {
            let windows = &mut *(parameter as *mut Vec<isize>);
            let mut process = 0;
            GetWindowThreadProcessId(window, &mut process);
            if process == GetCurrentProcessId()
                && IsWindowVisible(window) != 0
                && GetWindow(window, GW_OWNER).is_null()
                && GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOOLWINDOW == 0
            {
                windows.push(window as isize);
            }
        }
        1
    }

    /// Has the taskbar make the app's button anew, with the icon the app has now: this process's windows leave the
    /// taskbar and come back. The taskbar reads a button's icon only as it makes the button. Nothing else about the
    /// windows changes; the one in front shows as the active one again.
    fn remake_taskbar_button() -> ::windows::core::Result<()> {
        let mut windows: Vec<isize> = Vec::new();
        // SAFETY: `windows` outlives the enumeration, which calls `note_taskbar_window` on this thread before it
        // returns; the COM calls take window handles, which the taskbar checks itself.
        unsafe {
            EnumWindows(Some(note_taskbar_window), &mut windows as *mut Vec<isize> as LPARAM);
            if windows.is_empty() {
                return Ok(());
            }
            let handle = |window: &isize| ::windows::Win32::Foundation::HWND(*window as *mut std::ffi::c_void);
            let list: ITaskbarList = CoCreateInstance(&TaskbarList, None, CLSCTX_INPROC_SERVER)?;
            list.HrInit()?;
            for window in &windows {
                let _ = list.DeleteTab(handle(window));
            }
            // The taskbar takes the button away once it has heard of the last window; then it makes a new one.
            std::thread::sleep(std::time::Duration::from_millis(400));
            for window in &windows {
                let _ = list.AddTab(handle(window));
            }
            let front = GetForegroundWindow() as isize;
            if windows.contains(&front) {
                let _ = list.ActivateTab(handle(&front));
            }
        }
        Ok(())
    }

    /// The folders whose shortcuts stand for the app outside its windows, and how deep to look in each: the Start
    /// menu's programs, where the installer writes its shortcut and the person may have moved it into a folder, and
    /// what is pinned to the taskbar.
    fn shortcut_folders() -> Vec<(PathBuf, usize)> {
        let Some(roaming) = std::env::var_os("APPDATA").map(PathBuf::from) else { return Vec::new() };
        vec![
            (roaming.join("Microsoft\\Windows\\Start Menu\\Programs"), 2),
            (roaming.join("Microsoft\\Internet Explorer\\Quick Launch\\User Pinned\\TaskBar"), 0),
        ]
    }

    fn shortcuts(folder: &Path, depth: usize, found: &mut Vec<PathBuf>) {
        let Ok(entries) = std::fs::read_dir(folder) else { return };
        for entry in entries.flatten() {
            let path = entry.path();
            if path.is_dir() {
                if depth > 0 {
                    shortcuts(&path, depth - 1, found);
                }
            } else if path.extension().is_some_and(|extension| extension.eq_ignore_ascii_case("lnk")) {
                found.push(path);
            }
        }
    }

    /// Whether two paths name one file, as far as their text tells: Windows' names ignore case.
    fn same_path(one: &Path, other: &Path) -> bool {
        one.as_os_str().eq_ignore_ascii_case(other.as_os_str())
    }

    /// Gives the shortcut at `path` the icon, when it is the app's: one that carries the app's AppUserModelID, as
    /// the installer's does and a pin of the app's window. `icon` is an `.ico` in `icons`, the folder the app keeps
    /// its icons in, or `None` for the program's own, which only a shortcut showing one of those icons goes back
    /// to: an icon the person gave the shortcut by hand stays. Whether the shortcut changed.
    fn set_shortcut_icon(
        path: &Path,
        app_id: &str,
        program: &Path,
        icon: Option<&Path>,
        icons: &Path,
    ) -> ::windows::core::Result<bool> {
        // SAFETY: COM calls on this thread with strings and a buffer that outlive them; the objects release
        // themselves.
        unsafe {
            let link: IShellLinkW = CoCreateInstance(&ShellLink, None, CLSCTX_INPROC_SERVER)?;
            let file: IPersistFile = link.cast()?;
            file.Load(&HSTRING::from(path.as_os_str()), STGM_READWRITE)?;
            let store: IPropertyStore = link.cast()?;
            if text(&store, &APP_ID).as_deref() != Some(app_id) {
                return Ok(false);
            }
            let mut buffer = [0u16; 1024];
            let mut index = 0;
            link.GetIconLocation(&mut buffer, &mut index)?;
            let length = buffer.iter().position(|unit| *unit == 0).unwrap_or(buffer.len());
            let current = PathBuf::from(String::from_utf16_lossy(&buffer[..length]));
            let wanted = match icon {
                Some(icon) => icon,
                // Only from an icon of the app's own choosing back to the program's.
                None if current.parent().is_some_and(|folder| same_path(folder, icons)) => program,
                None => return Ok(false),
            };
            if same_path(&current, wanted) && index == 0 {
                return Ok(false);
            }
            link.SetIconLocation(&HSTRING::from(wanted.as_os_str()), 0)?;
            file.Save(&HSTRING::from(path.as_os_str()), true)?;
            // The Start menu and the taskbar's pins read the shortcut again.
            let wide: Vec<u16> = path.as_os_str().to_string_lossy().encode_utf16().chain(std::iter::once(0)).collect();
            SHChangeNotify(SHCNE_UPDATEITEM, SHCNF_PATHW, Some(wide.as_ptr().cast()), None);
            Ok(true)
        }
    }

    /// How long after a shortcut changed the taskbar's button is made anew once more, for a shell that had not read
    /// the shortcut again when the first new button was made.
    const SHORTCUT_READ_AGAIN: std::time::Duration = std::time::Duration::from_secs(8);

    /// Counts the icon changes, so only the last of several in a row makes the button anew once more.
    static CHANGES: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);

    /// Shows the icon where the system draws the app besides its windows' own icons: the taskbar's button, the
    /// Start menu's entry and a button pinned to the taskbar. `icon` is an `.ico` in `icons`, the folder the app
    /// keeps its icons in, or `None` for the icon of `program` itself.
    ///
    /// The windows take it as their relaunch icon. With `shortcuts`, so do the app's shortcuts in the Start menu
    /// and among the taskbar's pins ([`set_shortcut_icon`] has which those are), on a thread of its own, as reading
    /// every shortcut of the Start menu takes a moment; and when anything changed, the taskbar makes the app's
    /// button anew: at once, and after a changed shortcut once more a while later ([`SHORTCUT_READ_AGAIN`]).
    pub(crate) fn set_shell_icon(
        app_id: &'static str,
        program: PathBuf,
        icon: Option<PathBuf>,
        icons: PathBuf,
        shortcuts_too: bool,
    ) {
        let mut changed = set_relaunch_icon(icon.as_deref().unwrap_or(&program));
        std::thread::spawn(move || {
            // SAFETY: this thread's own apartment, left again before the thread ends.
            let joined = unsafe { CoInitializeEx(None, COINIT_APARTMENTTHREADED) }.is_ok();
            let mut found = Vec::new();
            if shortcuts_too {
                for (folder, depth) in shortcut_folders() {
                    shortcuts(&folder, depth, &mut found);
                }
            }
            let mut shortcut_changed = false;
            for path in found {
                match set_shortcut_icon(&path, app_id, &program, icon.as_deref(), &icons) {
                    Ok(changed) => shortcut_changed |= changed,
                    Err(error) => eprintln!("cannot read or change the icon of {}: {error}", path.display()),
                }
            }
            changed |= shortcut_changed;
            let remake = || {
                if let Err(error) = remake_taskbar_button() {
                    eprintln!("cannot have the taskbar make the app's button anew: {error}");
                }
            };
            if changed {
                let change = CHANGES.fetch_add(1, std::sync::atomic::Ordering::SeqCst) + 1;
                remake();
                if shortcut_changed {
                    std::thread::sleep(SHORTCUT_READ_AGAIN);
                    if CHANGES.load(std::sync::atomic::Ordering::SeqCst) == change {
                        remake();
                    }
                }
            }
            if joined {
                // SAFETY: paired with the CoInitializeEx above.
                unsafe { CoUninitialize() };
            }
        });
    }
}

pub(crate) use shell::set_shell_icon;
