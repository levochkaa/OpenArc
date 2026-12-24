//! Developer Tools docked beside the page on Windows and Linux, as the Mac's `devtools.rs` docks them: the window
//! the Chrome engine opens a page's tools in (titled "DevTools - " and the page's address, `devtools-undocked.patch`)
//! becomes a child of the browser window beside the page. Chrome draws the window's own title bar and edges inside
//! it; they stay outside the frame the tools are given, cut away.
//!
//! Unlike the Mac's, this side does not wait or watch by itself: the shell asks for the tools windows now open
//! ([`tool_windows`]) and whether a docked one is still open ([`is_open`]) on its own timer. The Chrome engine also
//! hands its pages' tools over before it shows them ([`hand_over`]), so they dock without showing on their own first.

use std::ffi::c_void;

/// What a docked tools window tells the shell (the Mac's; here the shell itself notices a window closed).
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Event {
    Closed,
    /// The handle dragged to this point of the browser window, from its content's top left.
    Dragged(f64, f64),
    /// A double click on the handle: the first share again.
    Reset,
    /// A side chosen from the handle's menu: 0 right, 1 bottom, 2 left, 3 a window of their own.
    Side(i32),
}

/// Whether a window's title is a tools window's: "DevTools" alone while it loads, then "DevTools - " and the page
/// (Chrome's, and WebView2's on Windows), or WebKitGTK's "Web Inspector — " and the page on Linux.
fn is_tools_title(title: &str) -> bool {
    title == "DevTools" || title.starts_with("DevTools - ") || title.starts_with("Web Inspector")
}

#[cfg(windows)]
mod platform {
    use std::{cell::RefCell, collections::HashMap, ffi::c_void};

    use windows_sys::Win32::{
        Foundation::{HWND, LPARAM, RECT},
        Graphics::Gdi::{CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, RGN_OR, SetWindowRgn},
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                EnumChildWindows, EnumWindows, GA_PARENT, GWL_EXSTYLE, GWL_STYLE, GetAncestor, GetClassNameW,
                GetWindowLongPtrW, GetWindowRect, GetWindowThreadProcessId, HWND_TOP, InternalGetWindowText, IsWindow,
                IsWindowVisible, SW_HIDE, SWP_FRAMECHANGED, SWP_NOACTIVATE, SWP_NOOWNERZORDER, SWP_NOZORDER,
                SWP_SHOWWINDOW, SetParent, SetWindowLongPtrW, SetWindowPos, ShowWindow, WS_CAPTION, WS_CHILD,
                WS_CLIPSIBLINGS, WS_EX_APPWINDOW, WS_EX_WINDOWEDGE, WS_MAXIMIZEBOX, WS_MINIMIZEBOX, WS_POPUP,
                WS_SYSMENU, WS_THICKFRAME,
            },
        },
    };

    /// A docked window's styles before it docked, given back when it leaves.
    struct Docked {
        style: isize,
        ex_style: isize,
    }

    thread_local! {
        static DOCKED: RefCell<HashMap<usize, Docked>> = RefCell::default();
    }

    fn title(window: HWND) -> String {
        let mut buffer = [0u16; 512];
        // The title as the system keeps it, without sending WM_GETTEXT: the process's own windows would answer it
        // in their window procedures (GPUI's, while its app is borrowed). SAFETY: the buffer outlives the call and
        // its length is given.
        let length = unsafe { InternalGetWindowText(window, buffer.as_mut_ptr(), buffer.len() as i32) };
        String::from_utf16_lossy(&buffer[..length.max(0) as usize])
    }

    fn class(window: HWND) -> String {
        let mut buffer = [0u16; 128];
        // SAFETY: as above.
        let length = unsafe { GetClassNameW(window, buffer.as_mut_ptr(), buffer.len() as i32) };
        String::from_utf16_lossy(&buffer[..length.max(0) as usize])
    }

    /// What an enumeration of the top-level windows looks for and finds.
    struct Search {
        /// This process and the WebView2 processes it started, whose tools windows are WebView2's own.
        processes: Vec<u32>,
        found: Vec<(usize, String)>,
    }

    unsafe extern "system" fn add_tools(window: HWND, search: LPARAM) -> i32 {
        // SAFETY: `search` is the one `tool_windows` lends for the enumeration.
        let search = unsafe { &mut *(search as *mut Search) };
        let mut process = 0;
        // SAFETY: a window the system enumerates.
        unsafe { GetWindowThreadProcessId(window, &mut process) };
        // SAFETY: as above.
        if search.processes.contains(&process) && unsafe { IsWindowVisible(window) } != 0 {
            let title = title(window);
            if super::is_tools_title(&title) {
                search.found.push((window as usize, title));
            }
        }
        1
    }

    /// This process and the `msedgewebview2.exe` processes descending from it.
    fn own_processes() -> Vec<u32> {
        use windows_sys::Win32::{
            Foundation::{CloseHandle, INVALID_HANDLE_VALUE},
            System::Diagnostics::ToolHelp::{
                CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
            },
        };
        let own = std::process::id();
        let mut all: Vec<(u32, u32, String)> = Vec::new();
        // SAFETY: a snapshot read entry by entry into a structure sized for it, then closed.
        unsafe {
            let snapshot = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
            if snapshot != INVALID_HANDLE_VALUE {
                let mut entry: PROCESSENTRY32W = std::mem::zeroed();
                entry.dwSize = std::mem::size_of::<PROCESSENTRY32W>() as u32;
                let mut more = Process32FirstW(snapshot, &mut entry) != 0;
                while more {
                    let length = entry.szExeFile.iter().position(|&unit| unit == 0).unwrap_or(entry.szExeFile.len());
                    let name = String::from_utf16_lossy(&entry.szExeFile[..length]).to_ascii_lowercase();
                    all.push((entry.th32ProcessID, entry.th32ParentProcessID, name));
                    more = Process32NextW(snapshot, &mut entry) != 0;
                }
                CloseHandle(snapshot);
            }
        }
        let mut descendants = vec![own];
        let mut index = 0;
        while index < descendants.len() {
            let parent = descendants[index];
            for (process, of, _) in &all {
                if *of == parent && *process != parent && !descendants.contains(process) {
                    descendants.push(*process);
                }
            }
            index += 1;
        }
        descendants
            .into_iter()
            .filter(|process| {
                *process == own || all.iter().any(|(id, _, name)| id == process && name == "msedgewebview2.exe")
            })
            .collect()
    }

    pub fn tool_windows() -> Vec<(usize, String)> {
        let mut search = Search { processes: own_processes(), found: Vec::new() };
        // SAFETY: the callback only reads the windows and fills `search`, which outlives the call.
        unsafe { EnumWindows(Some(add_tools), &mut search as *mut Search as LPARAM) };
        search.found
    }

    pub fn is_open(tools: usize) -> bool {
        // SAFETY: only asks whether the handle names a window.
        unsafe { IsWindow(tools as HWND) != 0 }
    }

    unsafe extern "system" fn find_content(window: HWND, found: LPARAM) -> i32 {
        // SAFETY: `found` is the handle `content_insets` lends for the enumeration.
        let found = unsafe { &mut *(found as *mut HWND) };
        if class(window) == "Chrome_RenderWidgetHostHWND" {
            *found = window;
            return 0;
        }
        1
    }

    /// How far the tools' page lies inside their window, in device pixels: Chrome's title bar above it, its edges
    /// around it. The page's own child window tells; without one, the frame Windows gives a captioned window.
    unsafe fn content_insets(tools: HWND) -> (i32, i32, i32, i32) {
        unsafe {
            let mut content: HWND = std::ptr::null_mut();
            EnumChildWindows(tools, Some(find_content), &mut content as *mut HWND as LPARAM);
            let (mut outer, mut inner): (RECT, RECT) = (std::mem::zeroed(), std::mem::zeroed());
            if !content.is_null() && GetWindowRect(tools, &mut outer) != 0 && GetWindowRect(content, &mut inner) != 0 {
                return (
                    (inner.left - outer.left).max(0),
                    (inner.top - outer.top).max(0),
                    (outer.right - inner.right).max(0),
                    (outer.bottom - inner.bottom).max(0),
                );
            }
            let scale = GetDpiForWindow(tools).max(96) as f32 / 96.;
            let edge = (8. * scale).round() as i32;
            (edge, (40. * scale).round() as i32, edge, edge)
        }
    }

    pub unsafe fn place(
        tools: usize,
        parent: *mut c_void,
        frame: (f64, f64, f64, f64),
        scale: f64,
        radius: f64,
        corners: i32,
    ) {
        let (tools, parent) = (tools as HWND, parent as HWND);
        unsafe {
            if IsWindow(tools) == 0 || parent.is_null() {
                return;
            }
            let device = |value: f64| (value * scale).round() as i32;
            let (x, y, width, height) = (device(frame.0), device(frame.1), device(frame.2), device(frame.3));
            // The insets are measured once, while the window still has its own frame and size.
            let insets = INSETS
                .with(|insets| *insets.borrow_mut().entry(tools as usize).or_insert_with(|| content_insets(tools)));
            if GetAncestor(tools, GA_PARENT) != parent {
                let style = GetWindowLongPtrW(tools, GWL_STYLE);
                let ex_style = GetWindowLongPtrW(tools, GWL_EXSTYLE);
                DOCKED.with(|docked| {
                    docked.borrow_mut().entry(tools as usize).or_insert(Docked { style, ex_style });
                });
                let frame_styles =
                    (WS_POPUP | WS_CAPTION | WS_THICKFRAME | WS_SYSMENU | WS_MINIMIZEBOX | WS_MAXIMIZEBOX) as isize;
                SetWindowLongPtrW(tools, GWL_STYLE, (style & !frame_styles) | (WS_CHILD | WS_CLIPSIBLINGS) as isize);
                SetWindowLongPtrW(tools, GWL_EXSTYLE, ex_style & !((WS_EX_APPWINDOW | WS_EX_WINDOWEDGE) as isize));
                SetParent(tools, parent);
                SetWindowPos(tools, HWND_TOP, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_NOOWNERZORDER);
            }
            let (left, top, right, bottom) = insets;
            SetWindowPos(
                tools,
                HWND_TOP,
                x - left,
                y - top,
                width + left + right,
                height + top + bottom,
                SWP_NOACTIVATE | SWP_SHOWWINDOW | SWP_NOOWNERZORDER,
            );
            // Only the page shows: its frame, with the corners it shares with the page's rounded.
            let diameter = device(radius * 2.);
            let region = CreateRoundRectRgn(left, top, left + width + 1, top + height + 1, diameter, diameter);
            let half = device(radius) + 1;
            for (bit, (cx, cy)) in [
                (1, (left, top)),
                (2, (left + width - half, top)),
                (4, (left, top + height - half)),
                (8, (left + width - half, top + height - half)),
            ] {
                if corners & bit == 0 {
                    let square = CreateRectRgn(cx, cy, cx + half, cy + half);
                    CombineRgn(region, region, square, RGN_OR);
                    DeleteObject(square);
                }
            }
            // The window owns the region once set.
            SetWindowRgn(tools, region, 1);
        }
    }

    thread_local! {
        /// Each docked window's page insets, measured as it docked.
        static INSETS: RefCell<HashMap<usize, (i32, i32, i32, i32)>> = RefCell::default();
    }

    pub unsafe fn hide(tools: usize) {
        // SAFETY: the caller vouches for the window.
        unsafe { ShowWindow(tools as HWND, SW_HIDE) };
    }

    pub unsafe fn hand_over(tools: usize) {
        if DOCKED.with(|docked| docked.borrow().contains_key(&tools)) {
            return;
        }
        // An empty region: shown, the window draws nothing and takes no clicks until `place` gives it its own.
        // SAFETY: the caller vouches for the window; it owns the region once set.
        unsafe { SetWindowRgn(tools as HWND, CreateRectRgn(0, 0, 0, 0), 0) };
    }

    pub unsafe fn show_alone(tools: usize) {
        if DOCKED.with(|docked| docked.borrow().contains_key(&tools)) {
            return;
        }
        // SAFETY: the caller vouches for the window.
        unsafe { SetWindowRgn(tools as HWND, std::ptr::null_mut(), 1) };
    }

    pub fn forget(tools: usize) {
        INSETS.with(|insets| insets.borrow_mut().remove(&tools));
        DOCKED.with(|docked| docked.borrow_mut().remove(&tools));
    }

    pub unsafe fn undock(tools: usize) {
        let window = tools as HWND;
        INSETS.with(|insets| insets.borrow_mut().remove(&tools));
        let Some(docked) = DOCKED.with(|docked| docked.borrow_mut().remove(&tools)) else { return };
        unsafe {
            if IsWindow(window) == 0 {
                return;
            }
            // Its place on the screen: where it lies in the browser window now.
            let mut bounds: RECT = std::mem::zeroed();
            GetWindowRect(window, &mut bounds);
            SetWindowRgn(window, std::ptr::null_mut(), 1);
            SetParent(window, std::ptr::null_mut());
            SetWindowLongPtrW(window, GWL_STYLE, docked.style);
            SetWindowLongPtrW(window, GWL_EXSTYLE, docked.ex_style);
            SetWindowPos(
                window,
                HWND_TOP,
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOACTIVATE | SWP_FRAMECHANGED | SWP_SHOWWINDOW | SWP_NOZORDER,
            );
        }
    }
}

#[cfg(target_os = "linux")]
mod platform {
    use std::{cell::RefCell, collections::HashMap, ffi::c_void};

    unsafe extern "C" {
        fn oa_native_x11_tool_windows(windows: *mut u64, capacity: i32) -> i32;
        fn oa_native_x11_window_title(window: u64, title: *mut u8, capacity: i32) -> i32;
        fn oa_native_x11_window_exists(window: u64) -> i32;
        fn oa_native_x11_tools_dock(tools: u64, holder: u64, x: i32, y: i32, width: i32, height: i32);
        fn oa_native_x11_tools_insets(tools: u64, insets: *mut i32);
        fn oa_native_x11_tools_hide(holder: u64);
        fn oa_native_x11_tools_undock(tools: u64, holder: u64);
        fn oa_native_x11_tools_park(tools: u64);
        fn oa_native_x11_tools_unpark(tools: u64);
    }

    /// A docked window's holder (made with the browser window it lies in) and its page insets.
    struct Docked {
        holder: crate::PageHolder,
        parent: u64,
        insets: (i32, i32, i32, i32),
    }

    thread_local! {
        static DOCKED: RefCell<HashMap<u64, Docked>> = RefCell::default();
    }

    pub fn tool_windows() -> Vec<(usize, String)> {
        let mut windows = [0u64; 32];
        // SAFETY: the buffer outlives the call and its length is given.
        let count = unsafe { oa_native_x11_tool_windows(windows.as_mut_ptr(), windows.len() as i32) };
        windows[..count.clamp(0, 32) as usize]
            .iter()
            .filter_map(|&window| {
                let mut title = [0u8; 512];
                // SAFETY: as above.
                let length = unsafe { oa_native_x11_window_title(window, title.as_mut_ptr(), title.len() as i32) };
                let title = String::from_utf8_lossy(&title[..length.clamp(0, 512) as usize]).into_owned();
                super::is_tools_title(&title).then_some((window as usize, title))
            })
            .collect()
    }

    pub fn is_open(tools: usize) -> bool {
        // SAFETY: an X11 query on a window id.
        unsafe { oa_native_x11_window_exists(tools as u64) != 0 }
    }

    pub unsafe fn place(
        tools: usize,
        parent: *mut c_void,
        frame: (f64, f64, f64, f64),
        scale: f64,
        radius: f64,
        corners: i32,
    ) {
        let (tools, parent) = (tools as u64, parent as u64);
        if parent == 0 {
            return;
        }
        DOCKED.with(|docked| {
            let mut docked = docked.borrow_mut();
            // Tools moving to another browser window leave their holder first: it would take them along as it goes.
            if docked.get(&tools).is_some_and(|entry| entry.parent != parent)
                && let Some(entry) = docked.remove(&tools)
            {
                // SAFETY: the tools go back to the root window before their holder goes.
                unsafe { oa_native_x11_tools_undock(tools, entry.holder.window()) };
            }
            if !docked.contains_key(&tools) {
                let Some(holder) = crate::PageHolder::new(parent) else { return };
                let mut insets = [0i32; 4];
                // SAFETY: a window id the server knows; the buffer holds four ints.
                unsafe { oa_native_x11_tools_insets(tools, insets.as_mut_ptr()) };
                docked.insert(tools, Docked { holder, parent, insets: (insets[0], insets[1], insets[2], insets[3]) });
            }
            let Some(entry) = docked.get(&tools) else { return };
            let device = |value: f64| (value * scale).round() as i32;
            let (x, y, width, height) = (device(frame.0), device(frame.1), device(frame.2), device(frame.3));
            // Only the corners the tools share with the page's frame are rounded.
            entry.holder.place_rounding((x, y, width, height), device(radius), corners, &[], None);
            let (left, top, right, bottom) = entry.insets;
            // SAFETY: both windows are the server's; the tools go inside the holder with their frame cut away.
            unsafe {
                oa_native_x11_tools_dock(
                    tools,
                    entry.holder.window(),
                    -left,
                    -top,
                    width + left + right,
                    height + top + bottom,
                )
            };
        });
    }

    pub unsafe fn hide(tools: usize) {
        DOCKED.with(|docked| {
            if let Some(entry) = docked.borrow().get(&(tools as u64)) {
                // SAFETY: the holder is ours.
                unsafe { oa_native_x11_tools_hide(entry.holder.window()) };
            }
        });
    }

    pub fn forget(tools: usize) {
        // A closed window's holder is empty: it goes.
        DOCKED.with(|docked| docked.borrow_mut().remove(&(tools as u64)));
    }

    pub unsafe fn hand_over(tools: usize) {
        if DOCKED.with(|docked| docked.borrow().contains_key(&(tools as u64))) {
            return;
        }
        // SAFETY: a window id the server knows, not yet mapped.
        unsafe { oa_native_x11_tools_park(tools as u64) };
    }

    pub unsafe fn show_alone(tools: usize) {
        if DOCKED.with(|docked| docked.borrow().contains_key(&(tools as u64))) {
            return;
        }
        // SAFETY: a window id the server knows.
        unsafe { oa_native_x11_tools_unpark(tools as u64) };
    }

    pub unsafe fn undock(tools: usize) {
        if let Some(entry) = DOCKED.with(|docked| docked.borrow_mut().remove(&(tools as u64))) {
            // SAFETY: the tools go back to the root window before their holder goes.
            unsafe { oa_native_x11_tools_undock(tools as u64, entry.holder.window()) };
        }
    }
}

/// The tools windows of this process shown on their own, not docked, with their titles.
pub fn tool_windows() -> Vec<(usize, String)> {
    platform::tool_windows()
}

/// Whether the docked tools window `tools` is still open.
pub fn is_open(tools: usize) -> bool {
    platform::is_open(tools)
}

/// Lays the tools out in the browser window `parent` (its HWND on Windows, its X11 window on Linux), at `frame`
/// from its content's top left in logical pixels, `scale` device pixels each, docking them first; `side` 0 right,
/// 1 bottom, 2 left; `corners` the ones to round (1 top left, 2 top right, 4 bottom left, 8 bottom right).
///
/// # Safety
///
/// `tools` must be a tools window [`tool_windows`] gave, `parent` a live window, on the main thread.
#[allow(clippy::too_many_arguments)]
pub unsafe fn place(
    tools: usize,
    parent: *mut c_void,
    frame: (f64, f64, f64, f64),
    scale: f64,
    side: i32,
    radius: f64,
    corners: i32,
) {
    let _ = side;
    // SAFETY: the caller vouches for both.
    unsafe { platform::place(tools, parent, frame, scale, radius, corners) };
}

/// Lets go of a docked window that closed.
pub fn forget(tools: usize) {
    platform::forget(tools);
}

/// Puts a docked window away while its tab does not show.
///
/// # Safety
///
/// `tools` must be a docked window, on the main thread.
pub unsafe fn hide(tools: usize) {
    // SAFETY: the caller vouches for the window.
    unsafe { platform::hide(tools) };
}

/// The Chrome engine is about to show the tools window `tools` (`openarc_chrome::embed::set_devtools_shown`): it stays
/// out of sight until [`place`] docks it, or [`show_alone`] lets it show as a window of its own. Windows: shown with an
/// empty region. Linux: kept unmapped inside a window of the shell's that never shows, out of the window manager's
/// hands. Tools already docked are left as they are.
///
/// # Safety
///
/// `tools` must be the engine's tools window, on the main thread.
pub unsafe fn hand_over(tools: usize) {
    // SAFETY: the caller vouches for the window.
    unsafe { platform::hand_over(tools) };
}

/// Lets tools handed over and not docked show as a window of their own.
///
/// # Safety
///
/// `tools` must be the engine's tools window, on the main thread.
pub unsafe fn show_alone(tools: usize) {
    // SAFETY: the caller vouches for the window.
    unsafe { platform::show_alone(tools) };
}

/// Gives a docked window back its own frame, on the screen where it lay.
///
/// # Safety
///
/// `tools` must be a docked window, on the main thread.
pub unsafe fn undock(tools: usize) {
    // SAFETY: the caller vouches for the window.
    unsafe { platform::undock(tools) };
}
