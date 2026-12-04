//! Linux: the X11 window a page sits in (`shim/openarc_native_x11.c`).

unsafe extern "C" {
    fn oa_native_x11_holder_create(parent: u64) -> u64;
    fn oa_native_x11_holder_place(holder: u64, x: i32, y: i32, width: i32, height: i32);
    fn oa_native_x11_holder_destroy(holder: u64);
}

/// An X11 window inside a GPUI window that an engine's page window goes into.
pub struct PageHolder(u64);

impl PageHolder {
    /// A holder inside the X11 window `parent`; `None` without a display.
    pub fn new(parent: u64) -> Option<Self> {
        // SAFETY: an X11 call on a window id; a bad id only makes X report an error.
        let holder = unsafe { oa_native_x11_holder_create(parent) };
        (holder != 0).then_some(Self(holder))
    }

    /// A holder for an existing holder's window id, which must not be dropped (it would destroy the window).
    pub fn from_window(window: u64) -> Self {
        Self(window)
    }

    /// The holder's X11 window id.
    pub fn window(&self) -> u64 {
        self.0
    }

    /// Places the holder in its parent in device pixels; an empty size takes it off the screen.
    pub fn place(&self, bounds: (i32, i32, i32, i32)) {
        // SAFETY: the holder lives while `self` does.
        unsafe { oa_native_x11_holder_place(self.0, bounds.0, bounds.1, bounds.2, bounds.3) }
    }
}

impl Drop for PageHolder {
    fn drop(&mut self) {
        // SAFETY: balances `new`.
        unsafe { oa_native_x11_holder_destroy(self.0) }
    }
}
