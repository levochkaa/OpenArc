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
    #[cfg(target_os = "macos")]
    container: openarc_cef::PageContainer,
}

impl PageSurface {
    /// A surface in `window`. `reserve` reserves the window's own shortcuts on the view, so a page
    /// never takes them.
    pub fn new(window: &mut Window, cx: &mut App, reserve: impl FnOnce(&NativeView)) -> Result<Self> {
        #[cfg(target_os = "macos")]
        {
            let container = openarc_cef::PageContainer::new();
            // SAFETY: the container is a new NSView in no hierarchy; GPUI retains it while the view lives.
            let view = unsafe { NativeView::new(container.view(), window, cx)? };
            reserve(&view);
            Ok(Self { view, container })
        }
        #[cfg(not(target_os = "macos"))]
        {
            let _ = (window, cx, reserve);
            anyhow::bail!("pages are not embedded on this platform yet")
        }
    }

    /// The handle the engine embeds the page into.
    pub fn parent(&self) -> *mut c_void {
        #[cfg(target_os = "macos")]
        {
            self.container.view().as_ptr()
        }
        #[cfg(not(target_os = "macos"))]
        {
            std::ptr::null_mut()
        }
    }

    /// The page now in the surface, which takes keyboard focus when GPUI focuses the surface.
    pub fn set_page(&self, page: crate::engine::PageId) {
        #[cfg(target_os = "macos")]
        self.container.set_page(page);
        #[cfg(not(target_os = "macos"))]
        let _ = page;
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
            unsafe { openarc_cef::order_window_back(handle.ns_view.as_ptr()) };
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}
