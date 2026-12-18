//! Windows: the app icon chosen in Settings ▸ Icon, on this process's windows. The Start menu shortcut and a
//! taskbar pin keep the icon of their own file.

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
