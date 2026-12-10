//! Linux: the X11 window a page sits in (`shim/openarc_native_x11.c`).

unsafe extern "C" {
    fn oa_native_x11_holder_create(parent: u64) -> u64;
    fn oa_native_x11_holder_place(
        holder: u64,
        x: i32,
        y: i32,
        width: i32,
        height: i32,
        radius: i32,
        corners: i32,
        holes: *const i32,
        count: i32,
    );
    fn oa_native_x11_holder_release(holder: u64);
    fn oa_native_x11_holder_yield_focus(holder: u64);
    fn oa_native_x11_holder_destroy(holder: u64);
    fn oa_native_x11_control_down() -> i32;
    fn oa_native_x11_blur_available() -> i32;
    fn oa_native_x11_set_blur_behind(window: u64, on: i32);
}

/// Whether the compositor can blur what lies behind a window: a compositing manager runs and announces KWin's blur
/// (`_KDE_NET_WM_BLUR_BEHIND_REGION`). GNOME's offers none.
pub fn blur_available() -> bool {
    // SAFETY: X11 queries on the shim's own connection.
    unsafe { oa_native_x11_blur_available() == 1 }
}

/// Asks the compositor to blur what lies behind all of the X11 window `window` ([`blur_available`]), or to stop.
pub fn set_blur_behind(window: u64, on: bool) {
    // SAFETY: an X11 call on a window id; a bad id only makes X report an error, which the shim ignores.
    unsafe { oa_native_x11_set_blur_behind(window, i32::from(on)) };
}

/// Whether a Control key is down now, whichever window has the keyboard; `None` without a display.
pub fn control_down() -> Option<bool> {
    // SAFETY: an X11 query on the shim's own connection.
    match unsafe { oa_native_x11_control_down() } {
        1 => Some(true),
        0 => Some(false),
        _ => None,
    }
}

/// Every corner of a holder ([`PageHolder::place_rounding`]).
pub const ALL_CORNERS: i32 = 1 | 2 | 4 | 8;

/// An X11 window inside a GPUI window that an engine's page window goes into.
pub struct PageHolder(u64, std::cell::Cell<bool>);

impl PageHolder {
    /// A holder inside the X11 window `parent`; `None` without a display.
    pub fn new(parent: u64) -> Option<Self> {
        // SAFETY: an X11 call on a window id; a bad id only makes X report an error.
        let holder = unsafe { oa_native_x11_holder_create(parent) };
        (holder != 0).then_some(Self(holder, std::cell::Cell::new(false)))
    }

    /// A holder for an existing holder's window id, which must not be dropped (it would destroy the window).
    pub fn from_window(window: u64) -> Self {
        Self(window, std::cell::Cell::new(false))
    }

    /// The holder's X11 window id.
    pub fn window(&self) -> u64 {
        self.0
    }

    /// Places the holder in its parent in device pixels, its corners rounded by `radius` device pixels and `holes`
    /// (x, y, width, height in device pixels from its top left) cut out of it, where the window draws over the page;
    /// an empty size takes it off the screen.
    pub fn place(&self, bounds: (i32, i32, i32, i32), radius: i32, holes: &[(i32, i32, i32, i32)]) {
        self.place_rounding(bounds, radius, ALL_CORNERS, holes);
    }

    /// [`Self::place`], rounding only the corners `corners` names (1 top left, 2 top right, 4 bottom left, 8 bottom
    /// right); the others stay square, as a frame's corners beside docked tools are.
    pub fn place_rounding(
        &self,
        bounds: (i32, i32, i32, i32),
        radius: i32,
        corners: i32,
        holes: &[(i32, i32, i32, i32)],
    ) {
        if self.1.get() {
            return;
        }
        let flat: Vec<i32> = holes.iter().flat_map(|hole| [hole.0, hole.1, hole.2, hole.3]).collect();
        // SAFETY: the holder lives while `self` does; `flat` holds four ints per hole and outlives the call.
        unsafe {
            oa_native_x11_holder_place(
                self.0,
                bounds.0,
                bounds.1,
                bounds.2,
                bounds.3,
                radius,
                corners,
                flat.as_ptr(),
                holes.len() as i32,
            )
        }
    }

    /// Gives keyboard focus held by the page inside to the GPUI window, before the page closes and takes it
    /// along.
    pub fn yield_focus(&self) {
        // SAFETY: the holder lives while `self` does.
        unsafe { oa_native_x11_holder_yield_focus(self.0) }
    }

    /// Moves the holder out of the GPUI window and keeps it for the rest of the process, so the page's
    /// window outlives the GPUI window while its engine closes it (as at quit).
    pub fn release(&self) {
        // SAFETY: the holder lives while `self` does.
        unsafe { oa_native_x11_holder_release(self.0) }
        self.1.set(true);
    }
}

impl Drop for PageHolder {
    fn drop(&mut self) {
        if !self.1.get() {
            // SAFETY: balances `new`.
            unsafe { oa_native_x11_holder_destroy(self.0) }
        }
    }
}
