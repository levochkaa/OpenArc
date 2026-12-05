//! Windows: the window a page sits in. GPUI hosts it as a child of its window, placed where the page's
//! element is laid out; the engine's page window is its child and always fills it.

use std::{ffi::c_void, ptr::NonNull, sync::Once};

use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{BeginPaint, CreateRoundRectRgn, EndPaint, PAINTSTRUCT, SetWindowRgn},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            HiDpi::GetDpiForWindow,
            Input::KeyboardAndMouse::SetFocus,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GA_ROOT, GW_CHILD, GWLP_USERDATA, GetAncestor,
                GetClientRect, GetWindow, GetWindowLongPtrW, HWND_BOTTOM, IDC_ARROW, LoadCursorW, RegisterClassW,
                SPI_GETCLIENTAREAANIMATION, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetParent,
                SetWindowLongPtrW, SetWindowPos, SystemParametersInfoW, WM_ERASEBKGND, WM_PAINT, WM_SETFOCUS, WM_SIZE,
                WNDCLASSW, WS_CHILD, WS_CLIPCHILDREN, WS_POPUP,
            },
        },
    },
    w,
};

const CLASS_NAME: *const u16 = w!("OpenArc.PageHolder");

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

/// Fits every child window to the holder.
unsafe fn fit_children(holder: HWND) {
    unsafe {
        let mut bounds: RECT = std::mem::zeroed();
        GetClientRect(holder, &mut bounds);
        let mut child = GetWindow(holder, GW_CHILD);
        while !child.is_null() {
            SetWindowPos(
                child,
                std::ptr::null_mut(),
                0,
                0,
                bounds.right - bounds.left,
                bounds.bottom - bounds.top,
                SWP_NOZORDER | SWP_NOACTIVATE,
            );
            child = GetWindow(child, windows_sys::Win32::UI::WindowsAndMessaging::GW_HWNDNEXT);
        }
    }
}

/// Rounds the holder's corners, which clips the page inside: GPUI's own corner overlay is under the page's window.
/// The radius, in logical pixels times 100, is the window's user data.
unsafe fn round_corners(holder: HWND) {
    unsafe {
        let radius_hundredths = GetWindowLongPtrW(holder, GWLP_USERDATA);
        if radius_hundredths <= 0 {
            return;
        }
        let mut bounds: RECT = std::mem::zeroed();
        GetClientRect(holder, &mut bounds);
        let diameter = (radius_hundredths as f32 / 100. * GetDpiForWindow(holder) as f32 / 96. * 2.).round() as i32;
        // The region's right and bottom edges are exclusive; the window owns the region once set.
        let region = CreateRoundRectRgn(0, 0, bounds.right + 1, bounds.bottom + 1, diameter, diameter);
        SetWindowRgn(holder, region, 1);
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
                let child = GetWindow(hwnd, GW_CHILD);
                if !child.is_null() {
                    SetFocus(child);
                }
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

/// A window that holds one page, for GPUI to host as a native view.
pub struct PageContainer(NonNull<c_void>);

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
            SetWindowLongPtrW(self.0.as_ptr(), GWLP_USERDATA, (radius * 100.).round() as isize);
            round_corners(self.0.as_ptr());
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
            // Windows 11 rounds the pop-up's corners itself.
            let corners = DWMWCP_ROUND;
            DwmSetWindowAttribute(
                popup,
                DWMWA_WINDOW_CORNER_PREFERENCE as u32,
                &corners as *const _ as *const c_void,
                std::mem::size_of_val(&corners) as u32,
            );
            let scale = GetDpiForWindow(owner) as f32 / 96.;
            let mut point = POINT { x: (placement.x * scale).round() as i32, y: (placement.y * scale).round() as i32 };
            ClientToScreen(owner, &mut point);
            SetWindowPos(popup, HWND_NOTOPMOST, point.x, point.y, 0, 0, SWP_NOSIZE | SWP_NOACTIVATE);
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
