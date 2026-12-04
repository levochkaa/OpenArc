//! Windows: the window a page sits in. GPUI hosts it as a child of its window, placed where the page's
//! element is laid out; the engine's page window is its child and always fills it.

use std::{ffi::c_void, ptr::NonNull, sync::Once};

use windows_sys::{
    Win32::{
        Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM},
        Graphics::Gdi::{BeginPaint, EndPaint, PAINTSTRUCT},
        System::LibraryLoader::GetModuleHandleW,
        UI::{
            Input::KeyboardAndMouse::SetFocus,
            WindowsAndMessaging::{
                CreateWindowExW, DefWindowProcW, DestroyWindow, GA_ROOT, GW_CHILD, GetAncestor, GetClientRect,
                GetWindow, HWND_BOTTOM, IDC_ARROW, LoadCursorW, RegisterClassW, SWP_NOACTIVATE, SWP_NOMOVE,
                SWP_NOSIZE, SWP_NOZORDER, SetParent, SetWindowPos, WM_ERASEBKGND, WM_PAINT, WM_SETFOCUS, WM_SIZE,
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

unsafe extern "system" fn holder_procedure(hwnd: HWND, message: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match message {
            WM_SIZE => {
                fit_children(hwnd);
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
