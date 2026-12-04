//! The platform views the GPUI shell puts pages in, for every engine (docs/gpui-shell.md).

#[cfg(target_os = "linux")]
mod x11;
#[cfg(target_os = "linux")]
pub use x11::PageHolder;
#[cfg(windows)]
mod windows;
#[cfg(windows)]
pub use windows::{PageContainer, order_window_back, place_owned_popup};

#[cfg(target_os = "macos")]
mod ffi {
    use std::ffi::c_void;

    unsafe extern "C" {
        pub fn oa_native_page_container_create() -> *mut c_void;
        pub fn oa_native_page_container_embed(container: *mut c_void, page_view: *mut c_void);
        pub fn oa_native_page_container_fit(container: *mut c_void);
        pub fn oa_native_release_view(view: *mut c_void);
        pub fn oa_native_order_window_back(view: *mut c_void);
    }
}

/// macOS: a view that holds one page, for GPUI to place as a native view. When GPUI focuses it, it gives
/// keyboard focus to the page's own view inside.
#[cfg(target_os = "macos")]
pub struct PageContainer(std::ptr::NonNull<std::ffi::c_void>);

#[cfg(target_os = "macos")]
impl PageContainer {
    pub fn new() -> Self {
        // SAFETY: returns a new retained NSView.
        let view = unsafe { ffi::oa_native_page_container_create() };
        Self(std::ptr::NonNull::new(view).expect("no page container"))
    }

    /// The NSView, retained by this container.
    pub fn view(&self) -> std::ptr::NonNull<std::ffi::c_void> {
        self.0
    }

    /// Puts an engine's page view in the container, filling it.
    ///
    /// # Safety
    ///
    /// `page_view` must be a live NSView.
    pub unsafe fn embed(&self, page_view: *mut std::ffi::c_void) {
        // SAFETY: both views are live, on the main thread.
        unsafe { ffi::oa_native_page_container_embed(self.0.as_ptr(), page_view) }
    }

    /// Fits what an engine put into the container (CEF adds its view itself) to it.
    pub fn fit(&self) {
        // SAFETY: the view is alive while `self` is.
        unsafe { ffi::oa_native_page_container_fit(self.0.as_ptr()) }
    }
}

#[cfg(target_os = "macos")]
impl Default for PageContainer {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(target_os = "macos")]
impl Drop for PageContainer {
    fn drop(&mut self) {
        // SAFETY: balances the retain from `new`.
        unsafe { ffi::oa_native_release_view(self.0.as_ptr()) }
    }
}

/// macOS: puts the window that holds `view` behind every other window without activating the app; it keeps
/// drawing as if shown.
///
/// # Safety
///
/// `view` must be a live NSView in a window.
#[cfg(target_os = "macos")]
pub unsafe fn order_window_back(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_order_window_back(view) }
}
