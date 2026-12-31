//! Windows: the window a page sits in. GPUI hosts it as a child of its window, placed where the page's
//! element is laid out; the engine's page window is its child and always fills it.

use std::{ffi::c_void, ptr::NonNull, sync::Once};

use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{
            BeginPaint, CombineRgn, CreateRectRgn, CreateRoundRectRgn, DeleteObject, EndPaint, PAINTSTRUCT, RGN_DIFF,
            RGN_OR, SetWindowRgn,
        },
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::{ActivateKeyboardLayout, GetFocus, GetKeyState, SetFocus, VK_CONTROL},
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GA_ROOT, GW_CHILD, GWLP_USERDATA, GetAncestor,
                GetClientRect, GetForegroundWindow, GetWindow, GetWindowLongPtrW, GetWindowThreadProcessId,
                HWND_BOTTOM, IDC_ARROW, LoadCursorW, PostMessageW, RegisterClassW, SPI_GETCLIENTAREAANIMATION,
                SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetParent, SetWindowLongPtrW, SetWindowPos,
                SystemParametersInfoW, WM_APP, WM_ERASEBKGND, WM_PAINT, WM_SETFOCUS, WM_SIZE, WNDCLASSW, WS_CHILD,
                WS_CLIPCHILDREN, WS_POPUP,
            },
        },
    },
    w,
};

const CLASS_NAME: *const u16 = w!("OpenArc.PageHolder");

/// A page in another process tells its holder the keyboard's language changed (`lparam`, its layout), for this thread to
/// take it too: Windows counts the next language of Win+Space from the window in front, and with this thread's own left
/// as it was, each press led to the same one (`page_language`, Ladybird/engine/windows/win32_surface.cpp).
const PAGE_LANGUAGE: u32 = WM_APP + 0x24;
/// The holder passes the keyboard on to its page.
const PASS_FOCUS: u32 = WM_APP + 0x25;

thread_local! {
    /// Whether a window of this thread's that takes text had the keyboard for a turn of the message loop.
    static HAD_KEYBOARD: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

/// Upper frame of a resizable window with the system caption, in logical pixels.
/// GPUI takes client bounds, so the title bar extends above the requested origin.
pub fn caption_inset() -> f32 {
    use windows_sys::Win32::UI::{
        HiDpi::AdjustWindowRectExForDpi,
        WindowsAndMessaging::{WS_EX_APPWINDOW, WS_EX_WINDOWEDGE, WS_OVERLAPPEDWINDOW},
    };
    let mut rect = RECT::default();
    // SAFETY: rect is writable. At 96 DPI the returned offsets are in GPUI's logical units.
    let ok =
        unsafe { AdjustWindowRectExForDpi(&mut rect, WS_OVERLAPPEDWINDOW, 0, WS_EX_APPWINDOW | WS_EX_WINDOWEDGE, 96) };
    if ok != 0 { -rect.top as f32 } else { 31. }
}

fn register_class() {
    static ONCE: Once = Once::new();
    ONCE.call_once(|| {
        // SAFETY: a class with a procedure that lives for the process.
        unsafe {
            let class = WNDCLASSW {
                lpfnWndProc: Some(holder_procedure),
                hInstance: GetModuleHandleW(std::ptr::null()),
                lpszClassName: CLASS_NAME,
                hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
                ..std::mem::zeroed()
            };
            RegisterClassW(&class);
        }
    });
}

/// Fits every child window to the holder, or to the place [`PageContainer::place_page`] gave the page.
unsafe fn fit_children(holder: HWND) {
    unsafe {
        let mut bounds: RECT = std::mem::zeroed();
        GetClientRect(holder, &mut bounds);
        if let Some((x, y, width, height)) = PLACES.with(|places| places.borrow().get(&(holder as usize)).copied()) {
            bounds = RECT { left: x, top: y, right: x + width, bottom: y + height };
        }
        let mut child = GetWindow(holder, GW_CHILD);
        while !child.is_null() {
            SetWindowPos(
                child,
                std::ptr::null_mut(),
                bounds.left,
                bounds.top,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            child = GetWindow(child, windows_sys::Win32::UI::WindowsAndMessaging::GW_HWNDNEXT);
        }
    }
}

thread_local! {
    /// Where a holder's page window lies (x, y, width, height in device pixels from the holder's top left), where the
    /// shell places it.
    static PLACES: std::cell::RefCell<std::collections::HashMap<usize, (i32, i32, i32, i32)>> =
        std::cell::RefCell::default();
    /// Each holder's holes: where the window draws over its page, in device pixels from the holder's top left.
    static HOLES: std::cell::RefCell<std::collections::HashMap<usize, Vec<(i32, i32, i32, i32)>>> =
        std::cell::RefCell::default();
    /// Each holder's square corners (1 top left, 2 top right, 4 bottom left, 8 bottom right), where it has some.
    static SQUARE: std::cell::RefCell<std::collections::HashMap<usize, i32>> = std::cell::RefCell::default();
}

/// Rounds the holder's corners, which clips the page inside: GPUI's own corner overlay is under the page's window.
/// The radius, in logical pixels times 100, is the window's user data. The holder's holes are cut out of it too, so
/// what the window draws over the page shows there.
unsafe fn round_corners(holder: HWND) {
    unsafe {
        let radius_hundredths = GetWindowLongPtrW(holder, GWLP_USERDATA);
        let holes = HOLES.with(|holes| holes.borrow().get(&(holder as usize)).cloned().unwrap_or_default());
        if radius_hundredths <= 0 && holes.is_empty() {
            SetWindowRgn(holder, std::ptr::null_mut(), 1);
            return;
        }
        let mut bounds: RECT = std::mem::zeroed();
        GetClientRect(holder, &mut bounds);
        let diameter =
            (radius_hundredths.max(0) as f32 / 100. * GetDpiForWindow(holder) as f32 / 96. * 2.).round() as i32;
        // The region's right and bottom edges are exclusive; the window owns the region once set.
        let region = CreateRoundRectRgn(0, 0, bounds.right + 1, bounds.bottom + 1, diameter, diameter);
        // Corners kept square fill their quarter of the rounding again.
        let square = SQUARE.with(|square| square.borrow().get(&(holder as usize)).copied().unwrap_or(0));
        let half = diameter / 2 + 1;
        for (bit, (x, y)) in [
            (1, (0, 0)),
            (2, (bounds.right - half, 0)),
            (4, (0, bounds.bottom - half)),
            (8, (bounds.right - half, bounds.bottom - half)),
        ] {
            if square & bit != 0 {
                let corner = CreateRectRgn(x, y, x + half, y + half);
                CombineRgn(region, region, corner, RGN_OR);
                DeleteObject(corner);
            }
        }
        for (x, y, width, height) in holes {
            let hole = CreateRectRgn(x, y, x + width, y + height);
            CombineRgn(region, region, hole, RGN_DIFF);
            DeleteObject(hole);
        }
        SetWindowRgn(holder, region, 1);
    }
}

/// Gives the keyboard to the holder's page.
///
/// At first a page in another process gets it a turn of the message loop later. Windows joins a thread to its text
/// services once a window of the thread's that takes text has the keyboard (the window itself takes none while a page is
/// in use), and Win+Space overlooks the language changes of a thread outside them.
unsafe fn pass_focus(holder: HWND, now: bool) {
    unsafe {
        let page = GetWindow(holder, GW_CHILD);
        if page.is_null() {
            return;
        }
        let own = GetWindowThreadProcessId(holder, std::ptr::null_mut());
        let elsewhere = GetWindowThreadProcessId(page, std::ptr::null_mut()) != own;
        if !now && elsewhere && !HAD_KEYBOARD.get() {
            PostMessageW(holder, PASS_FOCUS, 0, 0);
        } else {
            SetFocus(page);
        }
    }
}

unsafe extern "system" fn holder_procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_SIZE => {
                fit_children(hwnd);
                round_corners(hwnd);
                0
            }
            // GPUI focuses the holder; the page inside takes the keyboard.
            WM_SETFOCUS => {
                pass_focus(hwnd, false);
                0
            }
            PASS_FOCUS => {
                if GetFocus() == hwnd {
                    // The keyboard of a window in the background joins nothing.
                    HAD_KEYBOARD.set(GetForegroundWindow() == GetAncestor(hwnd, GA_ROOT));
                    pass_focus(hwnd, true);
                }
                0
            }
            PAGE_LANGUAGE => {
                // The page had the keyboard before its holder kept it.
                if !HAD_KEYBOARD.get() {
                    SetFocus(hwnd);
                }
                // Takes only a layout the person has loaded.
                ActivateKeyboardLayout(lparam as _, 0);
                0
            }
            WM_ERASEBKGND => 1,
            WM_PAINT => {
                let mut paint: PAINTSTRUCT = std::mem::zeroed();
                BeginPaint(hwnd, &mut paint);
                EndPaint(hwnd, &paint);
                0
            }
            _ => DefWindowProcW(hwnd, message, wparam, lparam),
        }
    }
}

/// Cuts `holes` (x, y, width, height in device pixels from the holder's top left) out of a page holder
/// ([`PageContainer::view`]), and so out of its page, where the window draws over the page.
///
/// # Safety
///
/// `holder` must be a live page holder of this thread.
pub unsafe fn set_page_holes(holder: *mut c_void, holes: Vec<(i32, i32, i32, i32)>) {
    let key = holder as usize;
    let changed = HOLES.with(|all| {
        let mut all = all.borrow_mut();
        if all.get(&key).map_or(holes.is_empty(), |kept| *kept == holes) {
            return false;
        }
        if holes.is_empty() {
            all.remove(&key);
        } else {
            all.insert(key, holes);
        }
        true
    });
    if changed {
        // SAFETY: the caller vouches for the holder.
        unsafe { round_corners(holder) }
    }
}

/// A window that holds one page, for GPUI to host as a native view.
pub struct PageContainer(NonNull<c_void>);

fn popup_owner_matches(browser: HWND, owner: HWND, root_owner: HWND) -> bool {
    owner == browser || root_owner == browser
}

#[test]
fn a_direct_popup_owner_need_not_be_the_root_owner() {
    let browser = 1usize as HWND;
    let other = 2usize as HWND;
    let popup = 3usize as HWND;
    assert!(popup_owner_matches(browser, browser, popup));
    assert!(popup_owner_matches(browser, popup, browser));
    assert!(!popup_owner_matches(other, browser, popup));
    assert!(!popup_owner_matches(browser, std::ptr::null_mut(), popup));
}

impl PageContainer {
    pub fn new() -> Self {
        register_class();
        // SAFETY: the class is registered; the window starts hidden and unparented, as GPUI takes it.
        let hwnd = unsafe {
            CreateWindowExW(
                0,
                CLASS_NAME,
                std::ptr::null(),
                WS_POPUP | WS_CLIPCHILDREN,
                0,
                0,
                800,
                600,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                GetModuleHandleW(std::ptr::null()),
                std::ptr::null(),
            )
        };
        Self(NonNull::new(hwnd).expect("no page holder window"))
    }

    /// The window's handle (HWND).
    pub fn view(&self) -> NonNull<c_void> {
        self.0
    }

    /// Whether this holder's browser window owns the UI thread's active popup, even when another app is in front.
    pub fn window_has_active_popup(&self) -> bool {
        use windows_sys::Win32::UI::{
            Input::KeyboardAndMouse::GetActiveWindow,
            WindowsAndMessaging::{GA_ROOTOWNER, GW_OWNER},
        };
        // SAFETY: the holder lives with self. The active window belongs to this thread.
        unsafe {
            let root = GetAncestor(self.0.as_ptr(), GA_ROOT);
            let active = GetActiveWindow();
            if root.is_null() || active.is_null() || active == root {
                return false;
            }
            // An owned Find popup can name the browser directly while GA_ROOTOWNER reports a different window.
            popup_owner_matches(root, GetWindow(active, GW_OWNER), GetAncestor(active, GA_ROOTOWNER))
                // Ownership is installed on the next turn of the message loop.
                || PENDING_PLACEMENTS.with(|pending| {
                    pending.borrow().iter().any(|entry| entry.owner == root as usize && entry.popup == active as usize)
                })
        }
    }

    /// Puts an engine's page window into the holder, filling it.
    ///
    /// # Safety
    ///
    /// `page_view` must be a live HWND of this thread.
    pub unsafe fn embed(&self, page_view: *mut c_void) {
        unsafe {
            SetParent(page_view, self.0.as_ptr());
            let _ = WS_CHILD;
            fit_children(self.0.as_ptr());
        }
    }

    /// Rounds the holder's corners, and so the page's, by `radius` logical pixels.
    pub fn set_corner_radius(&self, radius: f32) {
        // SAFETY: the window lives while `self` does.
        unsafe {
            let radius = (radius * 100.).round() as isize;
            if GetWindowLongPtrW(self.0.as_ptr(), GWLP_USERDATA) != radius {
                SetWindowLongPtrW(self.0.as_ptr(), GWLP_USERDATA, radius);
                round_corners(self.0.as_ptr());
            }
        }
    }

    /// Rounds only the corners `corners` names (1 top left, 2 top right, 4 bottom left, 8 bottom right) by the
    /// holder's radius; the others stay square, as the page's corners beside docked tools are.
    pub fn set_rounded_corners(&self, corners: i32) {
        let key = self.0.as_ptr() as usize;
        let square = !corners & 15;
        let changed = SQUARE.with(|all| {
            let mut all = all.borrow_mut();
            if all.get(&key).copied().unwrap_or(0) == square {
                return false;
            }
            if square == 0 {
                all.remove(&key);
            } else {
                all.insert(key, square);
            }
            true
        });
        if changed {
            // SAFETY: the window lives while `self` does.
            unsafe { round_corners(self.0.as_ptr()) }
        }
    }

    /// Where the holder shows in its window's client area now, as the system has it (x, y, width, height in device
    /// pixels); `None` while it is hidden. What clips it (GPUI's host window, the window's edge) is not counted.
    pub fn frame_in_window(&self) -> Option<(i32, i32, i32, i32)> {
        use windows_sys::Win32::{
            Foundation::POINT,
            Graphics::Gdi::ScreenToClient,
            UI::WindowsAndMessaging::{GetWindowRect, IsWindowVisible},
        };
        // SAFETY: the window lives while `self` does; the calls only read.
        unsafe {
            let holder = self.0.as_ptr();
            let mut frame: RECT = std::mem::zeroed();
            if IsWindowVisible(holder) == 0 || GetWindowRect(holder, &mut frame) == 0 {
                return None;
            }
            let mut origin = POINT { x: frame.left, y: frame.top };
            ScreenToClient(GetAncestor(holder, GA_ROOT), &mut origin);
            Some((origin.x, origin.y, frame.right - frame.left, frame.bottom - frame.top))
        }
    }

    /// Places the page's window at `place` (x, y, width, height in device pixels from the holder's top left) from the
    /// holder's next size on, which GPUI gives it once the frame that lays the page out `size` large is drawn; `None`
    /// has it fill the holder again.
    pub fn place_page(&self, place: Option<(i32, i32, i32, i32)>, size: (i32, i32)) {
        let holder = self.0.as_ptr();
        let changed = PLACES.with(|places| {
            let mut places = places.borrow_mut();
            let before = match place {
                Some(place) => places.insert(holder as usize, place),
                None => places.remove(&(holder as usize)),
            };
            before != place
        });
        // SAFETY: the window lives while `self` does.
        unsafe {
            let mut bounds: RECT = std::mem::zeroed();
            GetClientRect(holder, &mut bounds);
            if changed && (bounds.right, bounds.bottom) == size {
                fit_children(holder);
            }
        }
    }

    /// Fits what an engine put into the holder to it.
    pub fn fit(&self) {
        // SAFETY: the window lives while `self` does.
        unsafe { fit_children(self.0.as_ptr()) }
    }
}

impl Default for PageContainer {
    fn default() -> Self {
        Self::new()
    }
}

impl Drop for PageContainer {
    fn drop(&mut self) {
        PLACES.with(|places| places.borrow_mut().remove(&(self.0.as_ptr() as usize)));
        HOLES.with(|holes| holes.borrow_mut().remove(&(self.0.as_ptr() as usize)));
        SQUARE.with(|square| square.borrow_mut().remove(&(self.0.as_ptr() as usize)));
        // SAFETY: GPUI gave the window back when its native view went, which happens before this.
        unsafe { DestroyWindow(self.0.as_ptr()) };
    }
}

struct PopupPlacement {
    popup: usize,
    owner: usize,
    x: f32,
    y: f32,
}

thread_local! {
    static PENDING_PLACEMENTS: std::cell::RefCell<Vec<PopupPlacement>> = const { std::cell::RefCell::new(Vec::new()) };
}

unsafe extern "system" fn place_pending_popups(_: HWND, _: u32, timer: usize, _: u32) {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::{
            Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute},
            Gdi::ClientToScreen,
        },
        UI::{
            HiDpi::GetDpiForWindow,
            WindowsAndMessaging::{
                GWLP_HWNDPARENT, HWND_NOTOPMOST, IsWindow, KillTimer, SWP_NOSIZE, SetWindowLongPtrW,
            },
        },
    };
    unsafe {
        KillTimer(std::ptr::null_mut(), timer);
        for placement in PENDING_PLACEMENTS.with(|pending| std::mem::take(&mut *pending.borrow_mut())) {
            let (popup, owner) = (placement.popup as HWND, placement.owner as HWND);
            if IsWindow(popup) == 0 || IsWindow(owner) == 0 {
                continue;
            }
            SetWindowLongPtrW(popup, GWLP_HWNDPARENT, owner as isize);
            // Windows 11 rounds the pop-up's corners itself, with a shadow around them: not for a pop-up that is
            // clear around what it shows.
            if !FRAMELESS.with(|frameless| frameless.borrow().contains(&placement.popup)) {
                let corners = DWMWCP_ROUND;
                DwmSetWindowAttribute(
                    popup,
                    DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                    &corners as *const _ as *const c_void,
                    std::mem::size_of_val(&corners) as u32,
                );
            }
            let scale = GetDpiForWindow(owner) as f32 / 96.;
            let mut point = POINT { x: (placement.x * scale).round() as i32, y: (placement.y * scale).round() as i32 };
            ClientToScreen(owner, &mut point);
            // The point is where the pop-up's content goes: its window rectangle starts that much before, by the
            // invisible resize border DWM keeps at its sides (11 pixels at 150 %), which otherwise shifted every
            // pop-up right of its place.
            let mut frame = RECT { left: 0, top: 0, right: 0, bottom: 0 };
            windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect(popup, &mut frame);
            let mut content = POINT { x: 0, y: 0 };
            ClientToScreen(popup, &mut content);
            let (x, y) = (point.x - (content.x - frame.left), point.y - (content.y - frame.top));
            SetWindowPos(popup, HWND_NOTOPMOST, x, y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
        }
    }
}

/// Makes `popup` owned by `owner`, out of the topmost band, at a point of the owner's client area in
/// device-independent pixels. Done from the message loop right after, as moving a window sends it messages
/// at once, which must not arrive while the caller is in the middle of handling one.
///
/// # Safety
///
/// Both must be HWNDs of this thread.
pub unsafe fn place_owned_popup(popup: *mut c_void, owner: *mut c_void, x: f32, y: f32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetTimer;
    PENDING_PLACEMENTS.with(|pending| {
        pending.borrow_mut().push(PopupPlacement { popup: popup as usize, owner: owner as usize, x, y })
    });
    unsafe { SetTimer(std::ptr::null_mut(), 0, 0, Some(place_pending_popups)) };
}

/// The queued deactivation message may already be stale when GPUI processes it.
pub fn is_active_popup(window: usize) -> bool {
    use windows_sys::Win32::UI::Input::KeyboardAndMouse::GetActiveWindow;
    // SAFETY: only compare this thread's active window with the given handle.
    window != 0 && unsafe { GetActiveWindow() as usize == window }
}

/// Showing a Chromium child can synchronously move the keyboard out of its owner's
/// popup. Undo only that transition, while still on the UI thread and before any
/// subsequent click or key. Never bring an unrelated window or application forward.
pub fn show_page_preserving_popup(show: impl FnOnce()) {
    use windows_sys::Win32::UI::{
        Input::KeyboardAndMouse::{GetActiveWindow, GetFocus},
        WindowsAndMessaging::{GW_OWNER, IsChild, IsWindowVisible},
    };
    // SAFETY: the thread's active window and focus are read on its message loop.
    // Showing a page can close a popup, so check its ownership and visibility again.
    unsafe {
        let popup = GetActiveWindow();
        let owner = if popup.is_null() { std::ptr::null_mut() } else { GetWindow(popup, GW_OWNER) };
        let keep = !owner.is_null() && GetFocus() == popup;
        show();
        if keep
            && GetActiveWindow() == owner
            && IsChild(owner, GetFocus()) != 0
            && GetWindow(popup, GW_OWNER) == owner
            && IsWindowVisible(popup) != 0
        {
            SetFocus(popup);
        }
    }
}

/// Gives the keyboard to `window`, a window of this thread, as a click in it would: a shell dialog shown while the
/// app is not in front.
///
/// # Safety
///
/// `window` must be a live HWND of this thread.
pub unsafe fn take_keyboard(window: *mut c_void) {
    unsafe { SetFocus(window) };
}

/// Takes the activation back for the top-level window holding `view` when one of this process's windows nobody sees
/// took it, as Chrome's hidden browser window does while a page loads in the background: whether it did. Another
/// app's window, or one of ours on screen, keeps it.
///
/// # Safety
///
/// `view` must be a live HWND.
pub unsafe fn reclaim_activation(view: *mut c_void) -> bool {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GetForegroundWindow, GetWindowThreadProcessId, IsWindowVisible, SetForegroundWindow,
    };
    unsafe {
        let root = GetAncestor(view, GA_ROOT);
        let front = GetForegroundWindow();
        if front.is_null() || front == root {
            return false;
        }
        let mut process = 0u32;
        GetWindowThreadProcessId(front, &mut process);
        if process != std::process::id() || IsWindowVisible(front) != 0 {
            return false;
        }
        SetForegroundWindow(root) != 0
    }
}

/// Puts the top-level window that holds `view` behind every other window without activating it.
///
/// # Safety
///
/// `view` must be a live HWND.
pub unsafe fn order_window_back(view: *mut c_void) {
    unsafe {
        let root = GetAncestor(view, GA_ROOT);
        SetWindowPos(root, HWND_BOTTOM, 0, 0, 0, 0, SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE);
    }
}

/// Whether Windows' "Animation effects" setting is off.
pub(crate) fn client_area_animation_off() -> bool {
    let mut on: i32 = 1;
    // SAFETY: SPI_GETCLIENTAREAANIMATION writes a BOOL.
    let ok = unsafe { SystemParametersInfoW(SPI_GETCLIENTAREAANIMATION, 0, (&raw mut on).cast(), 0) };
    ok != 0 && on == 0
}

/// Whether a Control key is down, as the keys this thread has taken left it: a page's windows are this thread's, so
/// its key presses and releases count too.
pub fn control_down() -> Option<bool> {
    // SAFETY: no pointers; reads the thread's keyboard state.
    let state = unsafe { GetKeyState(VK_CONTROL as i32) };
    Some(state < 0)
}

/// Gives a pop-up window the system's acrylic backdrop for transient windows (`DWMSBT_TRANSIENTWINDOW`, Windows 11
/// 22H2 and later), as Windows' own menus and flyouts show it, light or dark as `dark` says (else as the window was):
/// false where the system has none.
///
/// # Safety
///
/// `popup` must be a live HWND.
pub unsafe fn set_acrylic_backdrop(popup: *mut c_void, dark: Option<bool>) -> bool {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND, DwmSetWindowAttribute};
    /// `DWMWA_USE_IMMERSIVE_DARK_MODE`: the backdrop's dark tint.
    const IMMERSIVE_DARK_MODE: u32 = 20;
    /// `DWMWA_SYSTEMBACKDROP_TYPE`.
    const SYSTEM_BACKDROP_TYPE: u32 = 38;
    /// `DWMSBT_TRANSIENTWINDOW`.
    const TRANSIENT_WINDOW: u32 = 3;
    let set = |attribute: u32, value: u32| {
        // SAFETY: the caller vouches for the window; the value outlives the call.
        unsafe {
            DwmSetWindowAttribute(
                popup,
                attribute,
                &value as *const u32 as *const c_void,
                std::mem::size_of::<u32>() as u32,
            )
        }
    };
    if let Some(dark) = dark {
        set(IMMERSIVE_DARK_MODE, u32::from(dark));
    }
    // The system rounds a window with a caption's frame unasked, not one without it ([`drop_caption_frame`]), and
    // gives it its shadow with the rounding.
    set(DWMWA_WINDOW_CORNER_PREFERENCE as u32, DWMWCP_ROUND as u32);
    set(SYSTEM_BACKDROP_TYPE, TRANSIENT_WINDOW) == 0
}

/// Whether the system still has Mica (`DWMSBT_MAINWINDOW`) set behind `window`. Another program can change it from
/// outside, as those that restyle every window's backdrop do, and Windows sends no message about it.
///
/// # Safety
///
/// `window` must be a live HWND.
pub unsafe fn has_mica_backdrop(window: *mut c_void) -> bool {
    use windows_sys::Win32::Graphics::Dwm::DwmGetWindowAttribute;
    /// `DWMWA_SYSTEMBACKDROP_TYPE`.
    const SYSTEM_BACKDROP_TYPE: u32 = 38;
    /// `DWMSBT_MAINWINDOW`.
    const MAIN_WINDOW: u32 = 2;
    let mut backdrop = 0u32;
    // SAFETY: the caller vouches for the window; the attribute writes one u32.
    let read = unsafe {
        DwmGetWindowAttribute(
            window,
            SYSTEM_BACKDROP_TYPE,
            (&raw mut backdrop).cast(),
            std::mem::size_of::<u32>() as u32,
        )
    };
    read == 0 && backdrop == MAIN_WINDOW
}

/// The window property that keeps a pop-up's own procedure while [`pass_pointer_through`] stands before it.
const PASSED_PROCEDURE: *const u16 = w!("OpenArc.PassedProcedure");

unsafe extern "system" fn pointer_passing_procedure(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallWindowProcW, GetPropW, HTTRANSPARENT, MA_NOACTIVATE, RemovePropW, WM_MOUSEACTIVATE, WM_NCDESTROY,
        WM_NCHITTEST, WNDPROC,
    };
    unsafe {
        match message {
            // The pointer is over whatever window of the thread lies under this one, as over a tooltip control.
            WM_NCHITTEST => HTTRANSPARENT as LRESULT,
            WM_MOUSEACTIVATE => MA_NOACTIVATE as LRESULT,
            _ => {
                let kept = if message == WM_NCDESTROY {
                    RemovePropW(hwnd, PASSED_PROCEDURE)
                } else {
                    GetPropW(hwnd, PASSED_PROCEDURE)
                };
                if kept.is_null() {
                    return DefWindowProcW(hwnd, message, wparam, lparam);
                }
                // SAFETY: the property holds the procedure the window had, which is never null.
                let procedure = std::mem::transmute::<*mut c_void, WNDPROC>(kept);
                CallWindowProcW(procedure, hwnd, message, wparam, lparam)
            }
        }
    }
}

/// Makes a pop-up window that only shows something (a tooltip) pass the pointer to the window under it and never
/// take the activation: what the pointer rests on below keeps its hover. Call it before the window gets a message
/// from the pointer, as it opens.
///
/// # Safety
///
/// `popup` must be a live HWND of this thread.
pub unsafe fn pass_pointer_through(popup: *mut c_void) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{GWLP_WNDPROC, GetPropW, SetPropW};
    unsafe {
        if !GetPropW(popup, PASSED_PROCEDURE).is_null() {
            return;
        }
        let own = GetWindowLongPtrW(popup, GWLP_WNDPROC);
        if own != 0 && SetPropW(popup, PASSED_PROCEDURE, own as *mut c_void) != 0 {
            let passing: unsafe extern "system" fn(HWND, u32, WPARAM, LPARAM) -> LRESULT = pointer_passing_procedure;
            SetWindowLongPtrW(popup, GWLP_WNDPROC, passing as usize as isize);
        }
    }
}

thread_local! {
    /// The pop-ups [`hide_window_frame`] took the frame off, which a later placement leaves without one.
    static FRAMELESS: std::cell::RefCell<std::collections::HashSet<usize>> = std::cell::RefCell::default();
}

/// Takes the system's frame off a pop-up window that is clear around what it shows (a tooltip's bubble or the
/// command bar's panel, with its shadow in a margin): no shadow, border or rounding of the window's own rectangle,
/// and nothing drawn in the frame's width around its content.
///
/// # Safety
///
/// `popup` must be an HWND of this thread, or gone.
pub unsafe fn hide_window_frame(popup: *mut c_void) {
    use windows_sys::Win32::{
        Graphics::Dwm::{
            DWMNCRP_DISABLED, DWMWA_NCRENDERING_POLICY, DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND,
            DwmSetWindowAttribute,
        },
        UI::WindowsAndMessaging::IsWindow,
    };
    unsafe {
        FRAMELESS.with(|frameless| {
            let mut frameless = frameless.borrow_mut();
            frameless.retain(|window| IsWindow(*window as HWND) != 0);
            if IsWindow(popup) != 0 {
                frameless.insert(popup as usize);
            }
        });
        if IsWindow(popup) == 0 {
            return;
        }
        for (attribute, value) in
            [(DWMWA_NCRENDERING_POLICY, DWMNCRP_DISABLED), (DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_DONOTROUND)]
        {
            DwmSetWindowAttribute(
                popup,
                attribute as u32,
                &value as *const i32 as *const c_void,
                std::mem::size_of::<i32>() as u32,
            );
        }
        clear_accent(popup);
        // The caption's frame has a shadow around the window's rectangle whatever the policy above.
        drop_caption_frame(popup);
    }
}

/// Keeps a window off the screen while the system still counts it as shown, or puts it on: a pop-up that has just opened
/// shows no frame that [`hide_window_frame`] is about to take off. It sends the window no message.
///
/// # Safety
///
/// `popup` must be an HWND of this thread, or gone.
pub unsafe fn cloak_window(popup: *mut c_void, cloaked: bool) {
    use windows_sys::Win32::Graphics::Dwm::{DWMWA_CLOAK, DwmSetWindowAttribute};
    let value = i32::from(cloaked);
    unsafe {
        DwmSetWindowAttribute(
            popup,
            DWMWA_CLOAK as u32,
            &value as *const i32 as *const c_void,
            std::mem::size_of::<i32>() as u32,
        );
    }
}

/// Makes a pop-up window's rectangle its content's, where that is. A window made with no style is an overlapped one,
/// which the system gives a caption's frame: room at its left, right and bottom that is no part of its content, and
/// that a system backdrop (acrylic) fills as a light band. Its rounding and backdrop stay.
///
/// # Safety
///
/// `popup` must be an HWND of this thread, or gone.
pub unsafe fn drop_caption_frame(popup: *mut c_void) {
    use windows_sys::Win32::{
        Foundation::POINT,
        Graphics::Gdi::ClientToScreen,
        UI::WindowsAndMessaging::{
            GWL_STYLE, IsWindow, SPI_SETNONCLIENTMETRICS, SWP_FRAMECHANGED, SWP_NOZORDER, SendMessageW,
            WM_SETTINGCHANGE, WS_CAPTION, WS_POPUP, WS_THICKFRAME,
        },
    };
    unsafe {
        if IsWindow(popup) == 0 {
            return;
        }
        let style = GetWindowLongPtrW(popup, GWL_STYLE);
        let frame = (WS_CAPTION | WS_THICKFRAME) as isize;
        if style & frame == 0 {
            return;
        }
        let mut content = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetClientRect(popup, &mut content);
        let mut origin = POINT { x: 0, y: 0 };
        ClientToScreen(popup, &mut origin);
        SetWindowLongPtrW(popup, GWL_STYLE, (style & !frame) | WS_POPUP as isize);
        SetWindowPos(
            popup,
            std::ptr::null_mut(),
            origin.x,
            origin.y,
            content.right,
            content.bottom,
            SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
        );
        // GPUI sizes a window by the frame it measured when the window opened, and measures again when told the
        // system's settings for frames changed.
        SendMessageW(popup, WM_SETTINGCHANGE, SPI_SETNONCLIENTMETRICS as usize, 0);
    }
}

/// Takes off the accent GPUI gives a transparent window (the system's "transparent gradient"). The window's surface
/// carries its own transparency; the accent added a shadow around the window's rectangle, far from what the window
/// shows inside its clear margin.
unsafe fn clear_accent(window: HWND) {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleA, GetProcAddress};
    #[repr(C)]
    struct AccentPolicy {
        state: u32,
        flags: u32,
        gradient_color: u32,
        animation: u32,
    }
    #[repr(C)]
    struct CompositionAttribute {
        attribute: u32,
        data: *mut c_void,
        size: usize,
    }
    type SetWindowCompositionAttribute = unsafe extern "system" fn(HWND, *mut CompositionAttribute) -> i32;
    unsafe {
        let user32 = GetModuleHandleA(c"user32.dll".as_ptr().cast());
        if user32.is_null() {
            return;
        }
        let Some(function) = GetProcAddress(user32, c"SetWindowCompositionAttribute".as_ptr().cast()) else { return };
        // SAFETY: user32's undocumented export, with the signature every caller of it uses.
        let set: SetWindowCompositionAttribute = std::mem::transmute(function);
        let mut accent = AccentPolicy { state: 0, flags: 0, gradient_color: 0, animation: 0 };
        // WCA_ACCENT_POLICY
        let mut data = CompositionAttribute {
            attribute: 0x13,
            data: (&mut accent as *mut AccentPolicy).cast(),
            size: std::mem::size_of::<AccentPolicy>(),
        };
        set(window, &mut data);
    }
}

thread_local! {
    static LATER: std::cell::RefCell<Vec<Box<dyn FnOnce()>>> = std::cell::RefCell::default();
}

unsafe extern "system" fn run_later(_: HWND, _: u32, timer: usize, _: u32) {
    use windows_sys::Win32::UI::WindowsAndMessaging::KillTimer;
    // SAFETY: a thread timer this module set.
    unsafe { KillTimer(std::ptr::null_mut(), timer) };
    for work in LATER.with(|later| std::mem::take(&mut *later.borrow_mut())) {
        work();
    }
}

/// Runs `work` from the message loop, outside whatever handles the message now. A call that activates or focuses a
/// window sends that window's messages at once, which GPUI must not get while one of its updates is running (it
/// logs "RefCell already borrowed" and drops them).
pub fn on_message_loop(work: impl FnOnce() + 'static) {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetTimer;
    LATER.with(|later| later.borrow_mut().push(Box::new(work)));
    // SAFETY: a thread timer with a procedure that lives for the process.
    unsafe { SetTimer(std::ptr::null_mut(), 0, 0, Some(run_later)) };
}

/// Keeps the window `overlay` over `target`, at its place and size (Picture in Picture's controls), owned by it so
/// it stays above it, and shown without taking the activation: the target's screen frame in pixels while it shows,
/// `Some(None)` while it exists unshown, `None` once it is gone. Call it from no handler of `overlay`'s messages:
/// moving a window sends it messages at once.
///
/// # Safety
///
/// Both must be HWNDs of this thread, or gone.
pub unsafe fn follow_window(overlay: *mut c_void, target: *mut c_void) -> Option<Option<[i32; 4]>> {
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        GWL_EXSTYLE, GWLP_HWNDPARENT, GetWindowRect, HWND_TOPMOST, IsWindow, IsWindowVisible, SW_HIDE, SWP_SHOWWINDOW,
        ShowWindow, WS_EX_NOACTIVATE,
    };
    unsafe {
        if IsWindow(target) == 0 || IsWindow(overlay) == 0 {
            return None;
        }
        if IsWindowVisible(target) == 0 {
            ShowWindow(overlay, SW_HIDE);
            return Some(None);
        }
        // The target's content (its client area, without the invisible resize border DWM keeps at its sides), and
        // the overlay's window rectangle around a content of that place and size.
        let mut client = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetClientRect(target, &mut client);
        let mut origin = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        windows_sys::Win32::Graphics::Gdi::ClientToScreen(target, &mut origin);
        let content =
            RECT { left: origin.x, top: origin.y, right: origin.x + client.right, bottom: origin.y + client.bottom };
        let mut outer = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        let mut inner = RECT { left: 0, top: 0, right: 0, bottom: 0 };
        GetWindowRect(overlay, &mut outer);
        GetClientRect(overlay, &mut inner);
        let mut inner_origin = windows_sys::Win32::Foundation::POINT { x: 0, y: 0 };
        windows_sys::Win32::Graphics::Gdi::ClientToScreen(overlay, &mut inner_origin);
        let (left_inset, top_inset) = (inner_origin.x - outer.left, inner_origin.y - outer.top);
        let (right_inset, bottom_inset) =
            (outer.right - (inner_origin.x + inner.right), outer.bottom - (inner_origin.y + inner.bottom));
        let frame = RECT {
            left: content.left - left_inset,
            top: content.top - top_inset,
            right: content.right + right_inset,
            bottom: content.bottom + bottom_inset,
        };
        if GetWindowLongPtrW(overlay, GWLP_HWNDPARENT) != target as isize {
            SetWindowLongPtrW(overlay, GWLP_HWNDPARENT, target as isize);
            let style = GetWindowLongPtrW(overlay, GWL_EXSTYLE);
            SetWindowLongPtrW(overlay, GWL_EXSTYLE, style | WS_EX_NOACTIVATE as isize);
        }
        let same =
            (outer.left, outer.top, outer.right, outer.bottom) == (frame.left, frame.top, frame.right, frame.bottom);
        if !same || IsWindowVisible(overlay) == 0 {
            SetWindowPos(
                overlay,
                HWND_TOPMOST,
                frame.left,
                frame.top,
                frame.right - frame.left,
                frame.bottom - frame.top,
                SWP_NOACTIVATE | SWP_SHOWWINDOW,
            );
        }
        Some(Some([content.left, content.top, content.right - content.left, content.bottom - content.top]))
    }
}

/// Shows or hides `window` without activating it.
///
/// # Safety
///
/// `window` must be an HWND of this thread, or gone.
pub unsafe fn set_window_visible(window: *mut c_void, visible: bool) {
    use windows_sys::Win32::UI::WindowsAndMessaging::{IsWindow, SW_HIDE, SW_SHOWNOACTIVATE, ShowWindow};
    unsafe {
        if IsWindow(window) != 0 {
            ShowWindow(window, if visible { SW_SHOWNOACTIVATE } else { SW_HIDE });
        }
    }
}

/// The pointer's place on the screen, in pixels.
pub fn pointer() -> Option<(i32, i32)> {
    use windows_sys::Win32::{Foundation::POINT, UI::WindowsAndMessaging::GetCursorPos};
    let mut point = POINT { x: 0, y: 0 };
    // SAFETY: a point the call writes.
    (unsafe { GetCursorPos(&mut point) } != 0).then_some((point.x, point.y))
}

/// Hides the pointer until it moves over another window, as over a video whose controls faded.
pub fn hide_cursor() {
    use windows_sys::Win32::UI::WindowsAndMessaging::SetCursor;
    // SAFETY: no cursor; affects this thread's windows under the pointer.
    unsafe { SetCursor(std::ptr::null_mut()) };
}
