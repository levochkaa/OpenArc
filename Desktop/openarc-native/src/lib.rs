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
        pub fn oa_native_reduce_motion() -> bool;
        pub fn oa_native_symbol_png(
            name: *const std::ffi::c_char,
            point_size: f64,
            weight: f64,
            scale: f64,
            width: *mut f64,
            height: *mut f64,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_native_free(bytes: *mut c_void);
        pub fn oa_native_hide_window_buttons(view: *mut c_void);
        pub fn oa_native_fetch(url: *const std::ffi::c_char, length: *mut usize) -> *mut u8;
        pub fn oa_native_perform_close(view: *mut c_void);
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

/// Whether the system asks for less motion: the chrome then changes at once instead of animating.
pub fn reduce_motion() -> bool {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: reads a system setting.
        unsafe { ffi::oa_native_reduce_motion() }
    }
    #[cfg(windows)]
    {
        windows::client_area_animation_off()
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        // GNOME's org.gnome.desktop.interface enable-animations would need GSettings; none read yet.
        false
    }
}

/// macOS: an SF Symbol as a black PNG at `scale` pixels a point, and its size in points.
#[cfg(target_os = "macos")]
pub struct SymbolImage {
    pub png: Vec<u8>,
    pub width: f64,
    pub height: f64,
}

/// macOS: draws the system symbol `name` at `point_size` and `weight` (an `NSFontWeight`), or None when the
/// system has no such symbol.
#[cfg(target_os = "macos")]
pub fn symbol_image(name: &str, point_size: f64, weight: f64, scale: f64) -> Option<SymbolImage> {
    let name = std::ffi::CString::new(name).ok()?;
    let (mut width, mut height, mut length) = (0., 0., 0usize);
    // SAFETY: the out pointers are live; the bytes are freed below after the copy.
    let bytes = unsafe {
        ffi::oa_native_symbol_png(name.as_ptr(), point_size, weight, scale, &mut width, &mut height, &mut length)
    };
    if bytes.is_null() {
        return None;
    }
    // SAFETY: the layer returned `length` bytes it allocated.
    let png = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
    // SAFETY: allocated by the layer with malloc.
    unsafe { ffi::oa_native_free(bytes.cast()) };
    Some(SymbolImage { png, width, height })
}

/// macOS: hides the system's window buttons of the window holding `view`.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn hide_window_buttons(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_hide_window_buttons(view) }
}

/// macOS: closes the window holding `view` as its close button does.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn perform_close(view: *mut std::ffi::c_void) {
    // SAFETY: the caller vouches for the view.
    unsafe { ffi::oa_native_perform_close(view) }
}

/// Fetches an address and waits for it (macOS, through the system's URL loading): the body of a successful answer.
/// Call it off the main thread. None elsewhere for now.
pub fn fetch(url: &str) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let url = std::ffi::CString::new(url).ok()?;
        let mut length = 0usize;
        // SAFETY: the out pointer is live; the bytes are freed after the copy.
        let bytes = unsafe { ffi::oa_native_fetch(url.as_ptr(), &mut length) };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: the layer returned `length` bytes it allocated with malloc.
        let body = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        unsafe { ffi::oa_native_free(bytes.cast()) };
        Some(body)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = url;
        None
    }
}
