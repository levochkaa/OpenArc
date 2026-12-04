//! The platform seams. GPUI already covers what every OS has in common: menus, key bindings, file
//! dialogs, the clipboard, opening addresses and the system's credential store (Keychain, Credential
//! Manager, Secret Service). What is the shell's own lives here, with one implementation per OS:
//!
//! - [`PageSurface`]: the slot a page's native view sits in inside a GPUI window, and the handle its
//!   engine embeds into.
//! - [`Updater`]: checks for and installs new versions.

use std::ffi::c_void;

use anyhow::Result;
use gpui::{App, FocusHandle, Focusable, NativeView, Window};

/// A page's place in a GPUI window: a native view GPUI lays out like an element, which an engine fills
/// with its page. GPUI draws its own content over it, so popovers show above the page.
pub struct PageSurface {
    view: NativeView,
    #[cfg(any(target_os = "macos", target_os = "windows"))]
    container: openarc_native::PageContainer,
}

impl PageSurface {
    /// A surface in `window`. `reserve` reserves the window's own shortcuts on the view, so a page
    /// never takes them.
    pub fn new(window: &mut Window, cx: &mut App, reserve: impl FnOnce(&NativeView)) -> Result<Self> {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            let container = openarc_native::PageContainer::new();
            // SAFETY: the container is a new NSView in no hierarchy; GPUI retains it while the view lives.
            let view = unsafe { NativeView::new(container.view(), window, cx)? };
            reserve(&view);
            Ok(Self { view, container })
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            let _ = (window, cx, reserve);
            anyhow::bail!("pages are not embedded on this platform yet")
        }
    }

    /// The handle the engine embeds the page into.
    pub fn parent(&self) -> *mut c_void {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        {
            self.container.view().as_ptr()
        }
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        {
            std::ptr::null_mut()
        }
    }

    /// Puts an engine's page view in the surface, for engines that make their view first (the Chrome engine);
    /// CEF puts its view into [`Self::parent`] itself.
    ///
    /// # Safety
    ///
    /// `page_view` must be a live view of the platform's kind.
    pub unsafe fn embed(&self, page_view: *mut c_void) {
        #[cfg(any(target_os = "macos", target_os = "windows"))]
        // SAFETY: the caller vouches for the view.
        unsafe {
            self.container.embed(page_view)
        };
        #[cfg(not(any(target_os = "macos", target_os = "windows")))]
        let _ = page_view;
    }

    /// The element that shows the page.
    pub fn element(&self) -> NativeView {
        self.view.clone()
    }

    pub fn set_background(&self, color: gpui::Hsla, cx: &mut App) {
        self.view.set_background(color, cx);
    }
}

impl Focusable for PageSurface {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.focus_handle(cx)
    }
}

/// Finds and installs new versions of the shell.
pub trait Updater {
    fn check(&self) -> Result<Option<String>>;
}

/// The shell has no update channel of its own yet: the Mac app's copy updates through Sparkle, and
/// the Windows and Linux builds are installed by hand.
pub struct NoUpdates;

impl Updater for NoUpdates {
    fn check(&self) -> Result<Option<String>> {
        Ok(None)
    }
}

/// Puts a window behind every other app's windows without activating the app.
pub fn send_to_back(window: &Window) {
    #[cfg(target_os = "macos")]
    {
        use raw_window_handle::RawWindowHandle;
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window)
            && let RawWindowHandle::AppKit(handle) = handle.as_raw()
        {
            // SAFETY: the handle's view belongs to a live window, on the main thread.
            unsafe { openarc_native::order_window_back(handle.ns_view.as_ptr()) };
        }
    }
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::RawWindowHandle;
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            // SAFETY: the handle belongs to a live window, on its thread.
            unsafe { openarc_native::order_window_back(handle.hwnd.get() as *mut std::ffi::c_void) };
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "windows")))]
    let _ = window;
}
