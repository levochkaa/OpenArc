//! The platform seams. GPUI already covers what every OS has in common: menus, key bindings, file
//! dialogs, the clipboard, opening addresses and the system's credential store (Keychain, Credential
//! Manager, Secret Service). What is the shell's own lives here, with one implementation per OS:
//!
//! - [`PageSurface`]: the slot a page's native view sits in inside a GPUI window, and the handle its
//!   engine embeds into.
//!
//! Updates are `ui/updates.rs`'s: Sparkle in the Mac app, `openarc_update` on Windows and Linux.

use std::ffi::c_void;

use std::rc::Rc;

use anyhow::Result;
#[cfg(target_os = "linux")]
use gpui::Styled as _;
use gpui::{AnyElement, App, FocusHandle, Focusable, IntoElement as _, NativeView, Window};

use crate::engine::{PageEngine, PageId};

/// Windows and X11 place a page in a window of its own; the Mac's compositor places its view.
#[cfg(any(windows, target_os = "linux", test))]
pub mod page_window;

/// Translate client coordinates at popup creation. X11 may still report the requested bounds
/// after the window manager has added decorations or centered the window.
pub fn popup_origin(window: &Window) -> gpui::Point<gpui::Pixels> {
    #[cfg(target_os = "linux")]
    if !is_wayland()
        && let Some((x, y)) = openarc_native::client_origin(native_window(window) as usize as u64)
    {
        let scale = window.scale_factor();
        return gpui::point(gpui::px(x as f32 / scale), gpui::px(y as f32 / scale));
    }
    window.bounds().origin
}

/// The Windows and X11 holders take one radius and a mask of the corners that use it.
#[cfg(any(windows, target_os = "linux", test))]
fn holder_rounding(radii: gpui::Corners<gpui::Pixels>) -> (gpui::Pixels, i32) {
    let round = |radius: gpui::Pixels, bit| if radius > gpui::px(0.) { bit } else { 0 };
    let corners = round(radii.top_left, 1)
        | round(radii.top_right, 2)
        | round(radii.bottom_left, 4)
        | round(radii.bottom_right, 8);
    (radii.max(), corners)
}

#[test]
fn the_holder_uses_the_pages_radius_and_only_its_rounded_corners() {
    use gpui::{Corners, px};

    assert_eq!(holder_rounding(Corners::default()), (px(0.), 0));
    assert_eq!(holder_rounding(Corners::all(px(6.))), (px(6.), 15));
    let peek = Corners { bottom_left: px(12.), bottom_right: px(12.), ..Default::default() };
    assert_eq!(holder_rounding(peek), (px(12.), 4 | 8));
}

/// A page's place in a GPUI window, and the handle its engine embeds into. On macOS and Windows it is a
/// native view GPUI lays out like an element. On Linux the page is an X11 child window of the GPUI window,
/// and the surface's element moves it where GPUI lays the element out.
#[cfg(any(target_os = "macos", target_os = "windows"))]
pub struct PageSurface {
    view: NativeView,
    container: Rc<openarc_native::PageContainer>,
    /// Where the page was laid out last, in the window (Windows).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    laid_out: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// How the page's holder takes what the window draws over it (Windows).
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    cover: Rc<std::cell::Cell<over_pages::Cover>>,
    #[cfg(windows)]
    page: Rc<std::cell::RefCell<Option<(PageId, Rc<dyn PageEngine>)>>>,
    /// Where the page lies in its own window, where its engine leaves that to the shell.
    #[cfg(windows)]
    page_window: Rc<std::cell::Cell<Option<page_window::PageWindow>>>,
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl PageSurface {
    /// A surface in `window`. `reserve` reserves the window's own shortcuts on the view, so a page
    /// never takes them.
    pub fn new(window: &mut Window, cx: &mut App, reserve: impl FnOnce(&NativeView)) -> Result<Self> {
        let container = Rc::new(openarc_native::PageContainer::new());
        // A page window covers GPUI's corner overlay on Windows, so the holder itself is rounded.
        #[cfg(windows)]
        container.set_corner_radius(f32::from(crate::ui::theme::CONTENT_RADIUS));
        // SAFETY: the container is a new view or window in no hierarchy; GPUI keeps it while the view lives.
        let view = unsafe { NativeView::new(container.view(), window, cx)? };
        reserve(&view);
        Ok(Self {
            view,
            container,
            laid_out: Rc::default(),
            cover: Rc::default(),
            #[cfg(windows)]
            page: Rc::default(),
            #[cfg(windows)]
            page_window: Rc::default(),
        })
    }

    /// The handle the engine embeds the page into.
    pub fn parent(&self) -> *mut c_void {
        self.container.view().as_ptr()
    }

    #[cfg(windows)]
    pub fn window_has_active_popup(&self) -> bool {
        self.container.window_has_active_popup()
    }

    /// Puts an engine's page view in the surface, for engines that make their view first (the Chrome engine);
    /// The engine puts its view into [`Self::parent`] itself.
    ///
    /// # Safety
    ///
    /// `page_view` must be a live view of the platform's kind.
    pub unsafe fn embed(&self, page_view: *mut c_void) {
        // SAFETY: the caller vouches for the view.
        unsafe { self.container.embed(page_view) }
    }

    /// Tells the surface which page it holds.
    pub fn set_page(&self, page: PageId, engine: Rc<dyn PageEngine>) {
        #[cfg(windows)]
        {
            *self.page.borrow_mut() = Some((page, engine));
            self.page_window.set(None);
        }
        #[cfg(not(windows))]
        let _ = (page, engine);
    }

    /// The surface leaves the screen; GPUI hides a native view it does not paint by itself.
    pub fn hide(&self) {}

    /// The page's opacity (macOS), as a panel fading in or out takes it; elsewhere it stays opaque.
    pub fn set_alpha(&self, alpha: f32) {
        #[cfg(target_os = "macos")]
        // SAFETY: the container's own view, alive with the surface, on the main thread.
        unsafe {
            openarc_native::set_view_alpha(self.parent(), f64::from(alpha))
        };
        #[cfg(not(target_os = "macos"))]
        let _ = alpha;
    }

    /// The page's view that has the keyboard takes it again (macOS): the Chrome engine's hidden window, whose
    /// tab-modal dialogs (the HTTP sign-in prompt) show over the page, follows the window of the page that last
    /// gained focus, which a page focused before its view was in this window never told it.
    pub fn refocus(&self) {
        #[cfg(target_os = "macos")]
        // SAFETY: the container's own view, alive with the surface, on the main thread.
        unsafe {
            openarc_native::refocus_within(self.parent())
        };
    }

    /// The engine made the page; a native view already fills its slot.
    pub fn page_created(&self) {
        #[cfg(windows)]
        if let (Some(place), Some((page, engine))) = (self.page_window.get(), self.page.borrow().as_ref())
            && engine.set_frame(*page, place.page())
        {
            self.container.fit();
        }
    }

    /// The window is about to go while its page still closes: nothing to do where the page's view outlives it.
    pub fn release(&self) {}

    /// The page is about to close; a native view hands the keyboard back itself.
    pub fn yield_focus(&self) {}

    /// The element that shows the page. On Windows the page's holder leaves out what the window draws over it
    /// ([`over_pages`]).
    pub fn element(&self) -> AnyElement {
        #[cfg(windows)]
        {
            use gpui::{ParentElement as _, Styled as _};
            let holder = Rc::downgrade(&self.container);
            let page = self.page.clone();
            let page_window = self.page_window.clone();
            let laid_out = self.laid_out.clone();
            let cover = self.cover.clone();
            let holes = gpui::canvas(
                |_, _, _| {},
                move |bounds, _, window, _| {
                    laid_out.set(Some(bounds));
                    let holes = over_pages::holes(window, bounds, cover.get());
                    let Some(holder) = holder.upgrade() else { return };
                    // SAFETY: the holder is alive.
                    unsafe { openarc_native::set_page_holes(holder.view().as_ptr(), holes) };
                    let Some(page) = &*page.borrow() else { return };
                    // As GPUI rounds the view's place.
                    let device = |length: gpui::Pixels| (f32::from(length) * window.scale_factor()).round() as i32;
                    let (left, top) = (device(bounds.left()), device(bounds.top()));
                    let (width, height) = (device(bounds.right()) - left, device(bounds.bottom()) - top);
                    let place =
                        page_window::PageWindow::lay_out(&page_window, page, (left, top, width, height), window);
                    holder.place_page(place, (width, height));
                },
            )
            // Over the view, at the slot's top left: an absolute element without a place lies where the flow puts
            // it, after the view, a page's height lower.
            .absolute()
            .top_0()
            .left_0()
            .size_full();
            return gpui::div().relative().size_full().child(self.view.clone()).child(holes).into_any_element();
        }
        #[cfg(not(windows))]
        self.view.clone().into_any_element()
    }

    /// Where the page was laid out last, in the window's points (Windows, Linux).
    pub fn laid_out(&self) -> Option<gpui::Bounds<gpui::Pixels>> {
        #[cfg(windows)]
        return self.laid_out.get();
        #[cfg(not(windows))]
        None
    }

    /// Where the page's own window stands in the window now, as the system has it (x, y, width, height in device
    /// pixels), for a check; `None` while it is hidden, and on the Mac, where the compositor places the view.
    pub fn placed_frame(&self) -> Option<(i32, i32, i32, i32)> {
        #[cfg(windows)]
        return self.container.frame_in_window();
        #[cfg(not(windows))]
        None
    }

    pub fn set_background(&self, color: gpui::Hsla, cx: &mut App) {
        self.view.set_background(color, cx);
    }

    /// Shows the page `offset` from its element without moving its frame (macOS): a motion then costs the
    /// engine nothing on this thread.
    pub fn set_offset(&self, offset: gpui::Point<gpui::Pixels>, cx: &mut App) {
        self.view.set_offset(offset, cx);
    }

    /// Shows the page `scale` times its element's size, about its top left corner, without resizing its frame
    /// (macOS): the page lays out nothing anew while it grows or shrinks.
    pub fn set_scale(&self, scale: f32, cx: &mut App) {
        self.view.set_scale(scale, cx);
    }

    /// Rounds the page's own corners: on the Mac the view is masked and GPUI's hole for it spares the corners, so
    /// the window's background, blurred or a Space's theme, shows there as around the page's frame; on Windows the
    /// holder rounds the corners `radii` gives a radius and keeps the others square.
    pub fn set_corner_radii(&self, radii: gpui::Corners<gpui::Pixels>, cx: &mut App) {
        #[cfg(windows)]
        {
            let (radius, corners) = holder_rounding(radii);
            self.container.set_corner_radius(f32::from(radius));
            self.container.set_rounded_corners(corners);
        }
        self.view.set_corner_radii(radii, cx);
    }

    /// Cuts a scaled page to its element's clip where it shows, as a scroll view cuts a magnified page, instead of
    /// scaling the clip with it. On Windows the holder leaves out what lies outside the clip.
    pub fn set_clips_where_shown(&self, clips_where_shown: bool, cx: &mut App) {
        self.view.set_clips_where_shown(clips_where_shown, cx);
        self.cover.set(over_pages::Cover { clipped: clips_where_shown, ..self.cover.get() });
    }

    /// The page lies in a panel drawn over the window's pages (the chat's): the panel is not over it (Windows,
    /// Linux).
    pub fn set_in_panel(&self, in_panel: bool) {
        self.cover.set(over_pages::Cover { in_panel, ..self.cover.get() });
    }
}

#[cfg(any(target_os = "macos", target_os = "windows"))]
impl Focusable for PageSurface {
    fn focus_handle(&self, cx: &App) -> FocusHandle {
        self.view.focus_handle(cx)
    }
}

#[cfg(target_os = "linux")]
pub struct PageSurface {
    holder: Option<Rc<openarc_native::PageHolder>>,
    frames: Rc<wayland::Frames>,
    passing_input: std::cell::Cell<bool>,
    focus_handle: FocusHandle,
    page: Rc<std::cell::RefCell<Option<(PageId, Rc<dyn PageEngine>)>>>,
    placed: Rc<std::cell::Cell<Option<(i32, i32, i32, i32)>>>,
    /// What the window drew over the page when it was placed last: cut out of the holder.
    holes: Rc<std::cell::RefCell<Vec<(i32, i32, i32, i32)>>>,
    /// Where the page was laid out last, in the window's points.
    laid_out: Rc<std::cell::Cell<Option<gpui::Bounds<gpui::Pixels>>>>,
    /// How the holder takes what the window draws over the page.
    cover: Rc<std::cell::Cell<over_pages::Cover>>,
    /// The holder's rounded corners ([`openarc_native::PageHolder::place_rounding`]).
    corners: Rc<std::cell::Cell<(gpui::Pixels, i32)>>,
    /// Radius in device pixels and mask last sent to X11, across renders even if the bounds stay put.
    placed_corners: Rc<std::cell::Cell<Option<(i32, i32)>>>,
    /// Where the page lies in its own window, where its engine leaves that to the shell.
    page_window: Rc<std::cell::Cell<Option<page_window::PageWindow>>>,
}

#[cfg(target_os = "linux")]
impl PageSurface {
    pub fn new(window: &mut Window, cx: &mut App, reserve: impl FnOnce(&NativeView)) -> Result<Self> {
        let _ = reserve;
        let holder = if is_wayland() || crate::WINDOWLESS {
            None
        } else {
            let parent = native_window(window);
            anyhow::ensure!(!parent.is_null(), "missing X11 parent for the page");
            Some(Rc::new(
                openarc_native::PageHolder::new(parent as usize as u64)
                    .ok_or_else(|| anyhow::anyhow!("no X11 display for the page holder"))?,
            ))
        };
        let surface = Self::with_holder(holder, cx);
        if surface.holder.is_none() {
            surface.frames.observe_window(window);
        }
        Ok(surface)
    }

    fn with_holder(holder: Option<Rc<openarc_native::PageHolder>>, cx: &mut App) -> Self {
        Self {
            holder,
            frames: Rc::default(),
            passing_input: std::cell::Cell::new(false),
            focus_handle: cx.focus_handle(),
            page: Rc::default(),
            placed: Rc::default(),
            holes: Rc::default(),
            laid_out: Rc::default(),
            cover: Rc::default(),
            corners: Rc::new(std::cell::Cell::new((crate::ui::theme::CONTENT_RADIUS, openarc_native::ALL_CORNERS))),
            placed_corners: Rc::default(),
            page_window: Rc::default(),
        }
    }

    /// The destination has its own focus and layout. Only the native holder and page go with the tab.
    pub fn move_x11(&self, window: &Window, cx: &mut App) -> Option<Self> {
        let holder = self.holder.as_ref()?;
        self.placed.set(None);
        if !holder.reparent(native_window(window) as usize as u64) {
            return None;
        }
        self.pass_input(false);
        let next = Self::with_holder(Some(holder.clone()), cx);
        *next.page.borrow_mut() = self.page.take();
        Some(next)
    }

    /// The holder's X11 id: the engine makes the page a child window of it.
    pub fn parent(&self) -> *mut c_void {
        self.holder.as_ref().map_or(std::ptr::null_mut(), |holder| holder.window() as usize as *mut c_void)
    }

    /// # Safety
    ///
    /// Pages on Linux are made by their engine as children of [`Self::parent`]; nothing is embedded.
    pub unsafe fn embed(&self, _page_view: *mut c_void) {}

    pub fn set_page(&self, page: PageId, engine: Rc<dyn PageEngine>) {
        if let Some(holder) = &self.holder {
            holder.track_page(page);
        }
        if self.holder.is_none() && self.page.borrow().as_ref().is_some_and(|(old, _)| *old != page) {
            self.frames.hide();
        }
        *self.page.borrow_mut() = Some((page, engine));
        self.placed.set(None);
        self.page_window.set(None);
        self.inherit_occlusion();
    }

    /// WasShown clears occlusion even when the surface is still on another
    /// workspace. The destination may not get another canvas paint until reveal.
    pub fn inherit_occlusion(&self) {
        if self.holder.is_none() {
            let target = self.page.borrow().clone();
            if let Some((page, engine)) = target {
                self.frames.shown(page, &engine);
            }
        }
    }

    /// Mail and import run in detached tasks. Their hidden child must outlive the
    /// initiating window even when the task loses its last reference to that window.
    pub fn detach_background_page(&self, page: PageId) {
        if let Some(holder) = &self.holder {
            holder.track_page(page);
            holder.release();
        }
    }

    /// Takes the page off the screen until its element is laid out again.
    pub fn hide(&self) {
        if let Some(holder) = &self.holder {
            holder.place((0, 0, 0, 0), 0, &[]);
        } else {
            self.frames.hide();
        }
        self.placed.set(None);
    }

    /// Only the Mac's Chrome engine needs it.
    pub fn refocus(&self) {}

    /// The page stays opaque here.
    pub fn set_alpha(&self, _alpha: f32) {}

    /// The page is about to close: the keyboard it holds goes to the window first.
    pub fn yield_focus(&self) {
        if let Some(holder) = &self.holder {
            holder.yield_focus();
        }
    }

    /// The window is about to go while its page still closes: the holder leaves it, since X destroys a
    /// window's children with it and the engine could not finish closing the page.
    pub fn release(&self) {
        if let Some(holder) = &self.holder {
            holder.release();
        } else {
            self.frames.hide();
        }
    }

    /// The engine made the page's window, which now takes the holder's size.
    pub fn page_created(&self) {
        if let (Some(bounds), Some((page, engine))) = (self.placed.get(), self.page.borrow().as_ref()) {
            if let (Some(holder), Some(place)) = (&self.holder, self.page_window.get())
                && engine.set_frame(*page, place.page())
            {
                let (radius, corners) = self.placed_corners.get().unwrap_or_default();
                holder.place_rounding(bounds, radius, corners, &self.holes.borrow(), Some(place.in_holder()));
                return;
            }
            if self.holder.is_none() {
                self.frames.apply_scale(*page, &**engine);
            }
            engine.set_bounds(*page, (0, 0, bounds.2, bounds.3));
        }
    }

    /// A field drawn directly over this page needs the keys even when the pointer stays on the page.
    /// A click outside the field returns focus to this surface and restores the page's input region.
    pub fn pass_input(&self, pass: bool) {
        if self.passing_input.replace(pass) != pass {
            if let Some(holder) = &self.holder {
                holder.pass_input(pass);
            }
        }
    }

    /// An element that moves the page's holder to where it is laid out, in device pixels, and fits the
    /// page's own window to it, leaving out what the window draws over it ([`over_pages`]). It carries the
    /// surface's focus, so actions dispatched while the page is focused reach the window.
    pub fn element(&self) -> AnyElement {
        use gpui::{InteractiveElement as _, ParentElement as _};
        // An old window may still paint after the same holder has moved to a fresh surface.
        let page = Rc::downgrade(&self.page);
        let placed = self.placed.clone();
        let kept_holes = self.holes.clone();
        let laid_out = self.laid_out.clone();
        let cover = self.cover.clone();
        let corners = self.corners.clone();
        let placed_corners = self.placed_corners.clone();
        let page_window = self.page_window.clone();
        let Some(holder) = &self.holder else {
            return self.wayland_element();
        };
        // A queued paint must not keep a retired holder alive after the last surface is gone.
        let holder = Rc::downgrade(holder);
        // Placed as the window paints, once everything drawn over the page has been laid out.
        let canvas = gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                let (Some(page), Some(holder)) = (page.upgrade(), holder.upgrade()) else { return };
                laid_out.set(Some(bounds));
                let scale = window.scale_factor();
                let device = (
                    (f32::from(bounds.origin.x) * scale).round() as i32,
                    (f32::from(bounds.origin.y) * scale).round() as i32,
                    (f32::from(bounds.size.width) * scale).round() as i32,
                    (f32::from(bounds.size.height) * scale).round() as i32,
                );
                let holes = over_pages::holes(window, bounds, cover.get());
                let (radius, corners) = corners.get();
                let radius = (f32::from(radius) * scale).round() as i32;
                if placed.get() != Some(device)
                    || *kept_holes.borrow() != holes
                    || placed_corners.get() != Some((radius, corners))
                {
                    // A page window covers GPUI's corner overlay, so the holder itself is rounded.
                    let place = page
                        .borrow()
                        .as_ref()
                        .and_then(|page| page_window::PageWindow::lay_out(&page_window, page, device, window));
                    holder.place_rounding(device, radius, corners, &holes, place);
                    placed_corners.set(Some((radius, corners)));
                    if place.is_none()
                        && placed.get() != Some(device)
                        && let Some((page, engine)) = page.borrow().as_ref()
                    {
                        engine.set_bounds(*page, (0, 0, device.2, device.3));
                    }
                    placed.set(Some(device));
                    *kept_holes.borrow_mut() = holes;
                }
            },
        )
        .size_full();
        let mut surface = gpui::div().track_focus(&self.focus_handle).size_full().child(canvas);
        if self.passing_input.get() {
            let focus = self.focus_handle.clone();
            surface = surface.on_mouse_down(gpui::MouseButton::Left, move |_, window, cx| window.focus(&focus, cx));
        }
        surface.into_any_element()
    }

    /// Where the page was laid out last, in the window's points.
    pub fn laid_out(&self) -> Option<gpui::Bounds<gpui::Pixels>> {
        self.laid_out.get()
    }

    /// Where the page's holder stands in the window now, as the X server has it (x, y, width, height in device
    /// pixels), for a check; `None` while it is off the screen.
    pub fn placed_frame(&self) -> Option<(i32, i32, i32, i32)> {
        self.holder.as_ref().map_or_else(|| self.placed.get(), |holder| holder.frame())
    }

    pub fn set_background(&self, _color: gpui::Hsla, _cx: &mut App) {}

    pub fn set_offset(&self, _offset: gpui::Point<gpui::Pixels>, _cx: &mut App) {}

    pub fn set_scale(&self, _scale: f32, _cx: &mut App) {}

    /// The holder leaves out what lies outside the element's clip, as a scrolled conversation cuts its page.
    pub fn set_clips_where_shown(&self, clips_where_shown: bool, _cx: &mut App) {
        self.cover.set(over_pages::Cover { clipped: clips_where_shown, ..self.cover.get() });
    }

    /// The page lies in a panel drawn over the window's pages (the chat's): the panel is not over it.
    pub fn set_in_panel(&self, in_panel: bool) {
        self.cover.set(over_pages::Cover { in_panel, ..self.cover.get() });
    }

    /// Rounds the holder to match the page, leaving corners beside a header or docked tools square.
    pub fn set_corner_radii(&self, radii: gpui::Corners<gpui::Pixels>, _cx: &mut App) {
        self.corners.set(holder_rounding(radii));
    }
}

#[cfg(target_os = "linux")]
impl Focusable for PageSurface {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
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

/// Takes the activation back for `window` when a window of this process nobody sees took it (Windows: Chrome's
/// hidden browser window, as the agent loads a page in a background tab).
pub fn reclaim_activation(window: &Window) {
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::RawWindowHandle;
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            let hwnd = handle.hwnd.get() as usize;
            // From the message loop: activating sends the window its messages at once, inside this update.
            openarc_native::on_message_loop(move || {
                // SAFETY: a window of this thread; a window gone meanwhile only makes the call fail.
                if unsafe { openarc_native::reclaim_activation(hwnd as *mut std::ffi::c_void) } {
                    log::info!("took the window's activation back from a hidden window");
                }
            });
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = window;
}

/// A popup has no native view of its own, so focusing its field in GPUI alone can leave the keyboard with the
/// owner's page on Windows. Ask again even when the field already has GPUI focus, without raising the app.
pub fn focus_popup_field(popup: &mut Window, field: &FocusHandle, cx: &mut App) {
    popup.focus(field, cx);
    #[cfg(windows)]
    {
        let handle = native_window(popup);
        if !handle.is_null() {
            take_keyboard(handle as usize);
        }
    }
}

/// Gives the keyboard to the window `native` ([`native_window`]) from the message loop (Windows), as a click in it
/// would.
pub fn take_keyboard(native: usize) {
    #[cfg(target_os = "windows")]
    openarc_native::on_message_loop(move || {
        // SAFETY: a window of this thread; a window gone meanwhile only makes the call fail.
        unsafe { openarc_native::take_keyboard(native as *mut std::ffi::c_void) };
    });
    #[cfg(not(target_os = "windows"))]
    let _ = native;
}

/// How much of the window's column from `left`, `width` wide, the frontmost app's windows cover, 0 to 1.
#[cfg(target_os = "macos")]
pub fn covered_by_front_app(window: &Window, left: gpui::Pixels, width: gpui::Pixels) -> f64 {
    let Some(view) = ns_view(window) else { return 0. };
    let height = window.viewport_size().height;
    // SAFETY: the window's own view, on the main thread.
    unsafe {
        openarc_native::covered_by_front_app(
            view,
            f32::from(left).into(),
            0.,
            f32::from(width).into(),
            f32::from(height).into(),
        )
    }
}

/// The AppKit view of a GPUI window (macOS).
#[cfg(target_os = "macos")]
fn ns_view(window: &Window) -> Option<*mut c_void> {
    use raw_window_handle::RawWindowHandle;
    let handle = raw_window_handle::HasWindowHandle::window_handle(window).ok()?;
    match handle.as_raw() {
        RawWindowHandle::AppKit(handle) => Some(handle.ns_view.as_ptr()),
        _ => None,
    }
}

/// macOS: the window's content view, for the system's sheets; none elsewhere.
pub fn native_view(window: &Window) -> Option<*mut c_void> {
    #[cfg(target_os = "macos")]
    return ns_view(window);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = window;
        None
    }
}

/// macOS: hides the system's window buttons; the window draws its own in the sidebar.
pub fn hide_system_window_buttons(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the view belongs to a live window, on the main thread.
        unsafe { openarc_native::hide_window_buttons(view) };
    }
    let _ = window;
}

/// Lets the window go into full screen (macOS), which hiding its zoom button took away.
pub fn allow_full_screen(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the view belongs to a live window, on the main thread.
        unsafe { openarc_native::allow_full_screen(view) };
    }
    let _ = window;
}

/// Leaves the window out of the Window menu's list (macOS), as an installed site's window is.
pub fn exclude_from_windows_menu(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the view belongs to a live window, on the main thread.
        unsafe { openarc_native::exclude_from_windows_menu(view) };
    }
    let _ = window;
}

/// Where a context menu shows: the window's view (macOS), or the window itself where the shell draws its menus
/// (Windows, Linux: `ui::popup_menu`), taken before the menu opens.
#[derive(Clone, Copy)]
pub struct MenuAnchor {
    #[cfg(target_os = "macos")]
    view: *mut c_void,
    window: gpui::AnyWindowHandle,
    person_only: bool,
}

impl MenuAnchor {
    pub fn of(window: &Window) -> Option<Self> {
        #[cfg(target_os = "macos")]
        return ns_view(window).or(crate::WINDOWLESS.then_some(std::ptr::null_mut())).map(|view| Self {
            view,
            window: window.window_handle(),
            person_only: false,
        });
        #[cfg(not(target_os = "macos"))]
        Some(Self { window: window.window_handle(), person_only: false })
    }

    /// A menu whose items only a person chooses, as one that lets a site use the camera; `openarc ui` refuses them.
    pub fn person_only(self) -> Self {
        Self { person_only: true, ..self }
    }

    /// Shows a context menu at `position` (points from the window's top left) and waits for the choice: the
    /// chosen item's index. macOS shows the system's menu, as the AppKit interface does; Windows and Linux the
    /// shell's own in pop-up windows over the page. Call it outside any GPUI update: the Mac's menu runs its own
    /// event loop, which GPUI's events must be able to reach.
    pub async fn show(
        self,
        cx: &gpui::AsyncApp,
        position: gpui::Point<gpui::Pixels>,
        items: &[openarc_native::MenuItem],
    ) -> Option<usize> {
        self.show_at(cx, position, items, None).await
    }

    /// Lay the checked row over the button, regardless of which part of the button was pressed.
    pub async fn show_picker(
        self,
        cx: &gpui::AsyncApp,
        button: gpui::Bounds<gpui::Pixels>,
        items: &[openarc_native::MenuItem],
    ) -> Option<usize> {
        let selected = items.iter().position(|item| item.checked);
        let position = if selected.is_some() {
            // The leading edge and vertical center of the title inside the button.
            gpui::point(button.left() + gpui::px(12.), button.center().y)
        } else {
            button.bottom_left()
        };
        self.show_at(cx, position, items, selected).await
    }

    async fn show_at(
        self,
        cx: &gpui::AsyncApp,
        position: gpui::Point<gpui::Pixels>,
        items: &[openarc_native::MenuItem],
        selected: Option<usize>,
    ) -> Option<usize> {
        // The system's menu runs its own event loop and is in no accessibility tree of the app's: one an agent opens
        // is the shell's own, which the person sees as well.
        #[cfg(target_os = "macos")]
        if !crate::agent::ui_acting() {
            // SAFETY: the view was live when the anchor was taken, and the window outlives its menu's task.
            let choice = unsafe {
                openarc_native::popup_menu(
                    self.view,
                    f32::from(position.x) as f64,
                    f32::from(position.y) as f64,
                    items,
                    selected,
                )
            };
            // Cancellation also ends tracking, without necessarily sending the owner a mouse event.
            cx.update(|cx| self.window.update(cx, |_, window, _| crate::ui::window::resume_hover(window))).ok();
            return choice;
        }
        crate::ui::popup_menu::show(self.window, cx, position, items, selected, self.person_only).await
    }
}

/// macOS: whether the person pressed a key in the last second or holds a mouse button. False where the system does
/// not tell; the shell then goes by its own drags.
pub fn person_is_typing() -> bool {
    #[cfg(target_os = "macos")]
    return !crate::WINDOWLESS && openarc_native::person_is_typing();
    #[cfg(not(target_os = "macos"))]
    false
}

/// Makes a window never take the pointer and never become key: a tooltip's. macOS shows it, opened hidden, once
/// it takes no pointer; Windows passes the pointer through it from its first message and takes the system's frame
/// off it, as it is clear around its bubble.
pub fn ignore_mouse(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::ignore_mouse(view) };
    }
    #[cfg(target_os = "windows")]
    {
        let popup = native_window(window);
        if !popup.is_null() {
            // SAFETY: the window's own live HWND, on its thread.
            unsafe {
                openarc_native::pass_pointer_through(popup);
                openarc_native::mark_frameless_now(popup);
            }
            let popup = popup as usize;
            // Strip the caption frame first, then reveal without activating so Windows never flashes its box.
            openarc_native::on_message_loop(move || {
                // SAFETY: a window of this thread, which the call checks is still there.
                unsafe {
                    openarc_native::hide_window_frame(popup as *mut c_void);
                    openarc_native::show_popup(popup as *mut c_void, false);
                }
            });
        }
    }
    #[cfg(target_os = "linux")]
    {
        let popup = native_window(window);
        if !popup.is_null() {
            openarc_native::pass_pointer_through(popup as usize as u64);
        }
    }
}

/// Windows: takes the system's frame off a pop-up window that is clear around the card it draws. The system draws its
/// border and shadow around the window's rectangle, which show as a box around the card. A card that fills its window
/// keeps the frame and gives its corners to the system ([`popup_card_corner`]).
pub fn clear_popup_frame(popup: &Window) {
    #[cfg(target_os = "windows")]
    {
        let popup = native_window(popup);
        if !popup.is_null() {
            // Mark frameless and disable DWM chrome synchronously so placement or initial show never sees a frame.
            // SAFETY: the window's own live HWND, on its thread; does not send messages that re-enter GPUI.
            unsafe { openarc_native::mark_frameless_now(popup) };
            let popup = popup as usize;
            // From the message loop: the system may tell the window of the change at once, inside this update.
            openarc_native::on_message_loop(move || {
                // SAFETY: a window of this thread, which the call checks is still there.
                unsafe { openarc_native::hide_window_frame(popup as *mut c_void) };
            });
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = popup;
}

/// Windows: strips a clear pop-up's frame before revealing it, avoiding a first-frame border/shadow box.
pub fn show_clear_popup_after_frame(popup: &Window, activate: bool) {
    #[cfg(target_os = "windows")]
    {
        let popup = native_window(popup);
        if !popup.is_null() {
            // SAFETY: the window's own live HWND, on its thread.
            unsafe { openarc_native::mark_frameless_now(popup) };
            let popup = popup as usize;
            openarc_native::on_message_loop(move || {
                // SAFETY: a window of this thread, which the call checks is still there.
                unsafe {
                    openarc_native::hide_window_frame(popup as *mut c_void);
                    openarc_native::show_popup(popup as *mut c_void, activate);
                }
            });
        }
    }
    #[cfg(not(target_os = "windows"))]
    let _ = (popup, activate);
}

/// macOS: a popover's window, borderless with the system's shadow around the card it draws.
pub fn make_popover_window(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::make_popover_window(view) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// macOS: a titled panel's window a utility panel's, as the Mac app's plugin views are: its small title bar, at the
/// normal level with the browser window, taking keys only for a field and leaving the app in the background.
pub fn make_utility_panel(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::make_utility_panel(view) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// The system popover's material behind a popover window's card: on macOS (the window made with
/// [`make_popover_window`]) with its arrow `arrow` tall at the top and its tip `tip` from the leading edge, or none;
/// on Windows' acrylic ([`popover_acrylic`]) the whole window's, light or dark as `dark` says. Elsewhere the card
/// stays the solid fill the popover draws itself.
pub fn popover_material(window: &Window, tip: Option<f32>, arrow: f32, dark: Option<bool>) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::popover_material(view, tip.map(f64::from), f64::from(arrow), dark) };
    }
    #[cfg(target_os = "windows")]
    {
        let _ = (tip, arrow);
        let popup = native_window(window);
        if popover_acrylic() && !popup.is_null() {
            // SAFETY: the window's own live HWND, on its thread.
            if unsafe { openarc_native::set_acrylic_backdrop(popup, dark) } {
                fit_acrylic_frame(popup);
            }
        }
    }
    #[cfg(target_os = "linux")]
    let _ = (window, tip, arrow, dark);
}

/// Leaves no room for the system's caption frame around an acrylic pop-up's content, which the acrylic would fill as a
/// light band at its sides and bottom.
#[cfg(target_os = "windows")]
fn fit_acrylic_frame(popup: *mut c_void) {
    let popup = popup as usize;
    // From the message loop, as in `clear_popup_frame`.
    openarc_native::on_message_loop(move || {
        // SAFETY: a window of this thread, which the call checks is still there.
        unsafe { openarc_native::drop_caption_frame(popup as *mut c_void) };
    });
}

/// The app's own appearance over the system's (Settings' Appearance, View ▸ Appearance: "system", "light" or "dark"):
/// on macOS `NSApp.appearance`, which AppKit's chrome takes too; elsewhere every GPUI window's appearance, which the
/// shell draws with from the next frame (the system's title bar keeps the system's).
pub fn set_app_appearance(preference: &str, cx: &mut gpui::App) {
    #[cfg(target_os = "macos")]
    let _ = cx;
    #[cfg(target_os = "macos")]
    openarc_native::set_app_appearance(preference);
    #[cfg(not(target_os = "macos"))]
    cx.set_window_appearance(match preference {
        "light" => Some(gpui::WindowAppearance::Light),
        "dark" => Some(gpui::WindowAppearance::Dark),
        _ => None,
    });
}

/// Whether popovers show the system's material behind their cards, so they leave their own fill out.
pub const POPOVER_MATERIAL: bool = cfg!(target_os = "macos");

/// Both acrylic and Mica use DWMWA_SYSTEMBACKDROP_TYPE, available from Windows 11 22H2.
#[cfg(target_os = "windows")]
fn windows_backdrops() -> bool {
    static AVAILABLE: std::sync::OnceLock<bool> = std::sync::OnceLock::new();
    *AVAILABLE.get_or_init(|| openarc_native::commands::windows_build().is_some_and(|build| build >= 22621))
}

/// Whether popovers stand on Windows' acrylic (Windows 11 22H2 and later), as its flyouts do: without an arrow, the
/// system rounding their window, their cards tinting the material ([`popover_material`]).
pub fn popover_acrylic() -> bool {
    #[cfg(target_os = "windows")]
    {
        windows_backdrops()
    }
    #[cfg(not(target_os = "windows"))]
    false
}

/// The background a popover's window opens with: transparent around its card, or for Windows' acrylic the system
/// backdrop that [`popover_material`] makes acrylic.
pub fn popover_background() -> gpui::WindowBackgroundAppearance {
    if popover_acrylic() {
        gpui::WindowBackgroundAppearance::MicaBackdrop
    } else {
        gpui::WindowBackgroundAppearance::Transparent
    }
}

/// Places a window at `bounds` (global, its top left kept as it grows), where the platform can; elsewhere it resizes.
pub fn place_window(window: &mut Window, bounds: gpui::Bounds<gpui::Pixels>) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        let value = |pixels: gpui::Pixels| f64::from(f32::from(pixels));
        // SAFETY: the window's own view, on the main thread.
        unsafe {
            openarc_native::place_window(
                view,
                value(bounds.origin.x),
                value(bounds.origin.y),
                value(bounds.size.width),
                value(bounds.size.height),
            )
        };
        return;
    }
    if crate::WINDOWLESS {
        // GPUI's test window hears of its new size only this way.
        return window.set_bounds(bounds, None);
    }
    window.resize(bounds.size);
}

/// Fits a pop-up window to its content.
pub fn fit_popup(window: &mut Window, size: gpui::Size<gpui::Pixels>) {
    if crate::WINDOWLESS {
        let origin = window.bounds().origin;
        return window.set_bounds(gpui::Bounds::new(origin, size), None);
    }
    window.resize(size);
}

/// Keeps `child` over the window of `parent` ([`native_view`] of a live window), moving with it, where the platform
/// has child windows (macOS).
pub fn attach_child_window(parent: *mut c_void, child: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(child) = ns_view(child)
        && !parent.is_null()
    {
        // SAFETY: the caller's view of a live window and the child's own view, on the main thread.
        unsafe { openarc_native::attach_child_window(parent, child) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (parent, child);
}

/// Takes a child window off the screen without destroying its page.
pub fn put_away_child_window(child: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(child) = ns_view(child) {
        // SAFETY: the child's own view of a live window, on the main thread.
        unsafe { openarc_native::put_away_child_window(child) };
    }
    #[cfg(any(windows, target_os = "linux"))]
    openarc_native::overlay::set_visible(native_window(child) as usize as u64, false);
}

/// Shows a child window put away by [`put_away_child_window`] over its parent again.
pub fn bring_back_child_window(parent: &Window, child: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(child) = ns_view(child)
        && let Some(parent) = ns_view(parent)
    {
        // SAFETY: the caller's view of a live window and the child's own view, on the main thread.
        unsafe { openarc_native::bring_back_child_window(parent, child) };
    }
    #[cfg(any(windows, target_os = "linux"))]
    {
        let _ = parent;
        openarc_native::overlay::set_visible(native_window(child) as usize as u64, true);
    }
}

/// Closes a window as its close button does: it may refuse, as a window asking first does. The close waits until no
/// update holds the app, not only the window's own: AppKit asks the window's close handler at once, and GPUI skips
/// a handler it can't reach the app for and closes the window anyway (a web app's window would go without quitting
/// the app, a browser window without saving its session).
pub fn perform_close(window: &mut Window, cx: &mut App) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        let view = view as usize;
        cx.spawn(async move |_| {
            // SAFETY: the view belongs to a window GPUI still holds (it closes only through this), on the main thread.
            unsafe { openarc_native::perform_close(view as *mut c_void) };
        })
        .detach();
        return;
    }
    let handle = window.window_handle();
    cx.defer(move |cx| {
        handle.update(cx, |_, window, _| window.remove_window()).ok();
    });
}

/// What a window draws over its pages (Windows, Linux), where a page is a child window that covers GPUI's drawing:
/// each page's holder leaves those parts out, so the panels, palettes and pills drawn over a page in the window show
/// there, as they do over the Mac's pages, and take the pointer there.
pub mod over_pages {
    use std::{cell::RefCell, collections::HashMap};

    use gpui::{Bounds, IntoElement, Pixels, Styled as _, Window, WindowId, point};

    thread_local! {
        /// Each window's parts over its pages.
        static DRAWN: RefCell<HashMap<WindowId, Vec<Part>>> = RefCell::default();
    }

    /// A part of the window drawn over its pages.
    #[derive(Clone, Copy, PartialEq)]
    pub struct Part {
        pub bounds: Bounds<Pixels>,
        /// The radius of its corners.
        pub radius: Pixels,
        /// The width of its border when only that is over the page, zero for all of the part.
        pub border: Pixels,
    }

    /// Starts a frame of the window: what was over its pages in the last one no longer counts. The first child of
    /// the window's root, so it is laid out before anything over the pages.
    pub fn frame_start() -> impl IntoElement {
        gpui::canvas(
            |_, window, _| {
                let id = window.window_handle().window_id();
                DRAWN.with(|drawn| drawn.borrow_mut().remove(&id));
            },
            |_, _, _, _| {},
        )
        .absolute()
        .size_0()
    }

    /// Marks its parent as drawn over the pages: put it into an element over a page, as its last child. `radius`
    /// rounds the hole as the parent's own corners (a pill, a card, a floating panel), so the page shows around them:
    /// a square hole under a rounded parent shows the page's frame in its corners, as a square fill would.
    ///
    /// The parent paints its rounded fill itself (`.rounded(radius).bg(…)`) and nothing square over it: GPUI clips
    /// children to rectangles only. A panel that shows the window's background instead of a fill takes its layers
    /// from `BrowserWindow::floating_panel`, which also places this mark.
    pub fn marker_rounded(radius: Pixels) -> impl IntoElement {
        marker(radius, Pixels::ZERO)
    }

    /// Marks only the border of its parent, `width` wide inside its edge, as drawn over the pages: the page shows and
    /// takes the pointer inside it. Put it beside the element with the border, in the same parent: GPUI lays children
    /// out inside the border.
    pub fn marker_border(radius: Pixels, width: Pixels) -> impl IntoElement {
        marker(radius, width)
    }

    fn marker(radius: Pixels, border: Pixels) -> impl IntoElement {
        gpui::canvas(
            move |bounds, window, _| {
                // On the Mac too, where no page needs a hole: a check reads the parts ([`parts`]).
                if bounds.size.width > Pixels::ZERO && bounds.size.height > Pixels::ZERO {
                    let id = window.window_handle().window_id();
                    DRAWN.with(|drawn| {
                        let mut drawn = drawn.borrow_mut();
                        let parts = drawn.entry(id).or_default();
                        let part = Part { bounds, radius, border };
                        if !parts.contains(&part) {
                            parts.push(part);
                        }
                    });
                }
            },
            |_, _, _, _| {},
        )
        .absolute()
        .top_0()
        .left_0()
        .size_full()
    }

    /// The window's parts over its pages in its last frame, for a check.
    pub fn parts(window: &Window) -> Vec<Part> {
        let id = window.window_handle().window_id();
        DRAWN.with(|drawn| drawn.borrow().get(&id).cloned().unwrap_or_default())
    }

    /// How far a corner's arc of `radius` device pixels stands in from the side at the middle of `row`, counted from the
    /// corner's end.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn arc_inset(radius: i32, row: i32) -> f32 {
        let r = radius as f32;
        let above = r - (row as f32 + 0.5);
        r - (r * r - above * above).sqrt()
    }

    /// A hole with corners rounded by `radius` device pixels, as rows of pixels: `rect` (left, top, right, bottom) is
    /// the whole part and `clip` (x, y, width, height) what of it lies over the page. Each row of a corner starts
    /// where the corner's arc does, rounded inward, so the hole never reaches past the part.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn rounded_hole(rect: (i32, i32, i32, i32), radius: i32, clip: (i32, i32, i32, i32)) -> Vec<(i32, i32, i32, i32)> {
        let (left, top, right, bottom) = rect;
        let radius = radius.min((right - left) / 2).min((bottom - top) / 2).max(0);
        let (clip_right, clip_bottom) = (clip.0 + clip.2, clip.1 + clip.3);
        let mut rows = Vec::new();
        let mut push = |x0: i32, y0: i32, x1: i32, y1: i32| {
            let (x0, y0, x1, y1) = (x0.max(clip.0), y0.max(clip.1), x1.min(clip_right), y1.min(clip_bottom));
            if x1 > x0 && y1 > y0 {
                rows.push((x0, y0, x1 - x0, y1 - y0));
            }
        };
        for row in 0..radius {
            let inset = arc_inset(radius, row).ceil() as i32;
            push(left + inset, top + row, right - inset, top + row + 1);
            push(left + inset, bottom - row - 1, right - inset, bottom - row);
        }
        push(left, top + radius, right, bottom - radius);
        rows
    }

    /// The hole for a border `width` device pixels wide inside `rect`'s edge, as rows of pixels like [`rounded_hole`]'s:
    /// what lies in `rect` outside the border's inner edge. The page's own rounding cuts the outer corners. A pixel the
    /// inner arc crosses belongs to whichever covers more of it: the border blends its share with the pane's color
    /// behind the page, which would show as a light dot between a dark border and a dark page.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    fn border_hole(
        rect: (i32, i32, i32, i32),
        radius: i32,
        width: i32,
        clip: (i32, i32, i32, i32),
    ) -> Vec<(i32, i32, i32, i32)> {
        let (left, top, right, bottom) = rect;
        let inner = (left + width, top + width, right - width, bottom - width);
        if inner.2 <= inner.0 || inner.3 <= inner.1 {
            return rounded_hole(rect, 0, clip);
        }
        let mut rows = rounded_hole((left, top, right, inner.1), 0, clip);
        rows.extend(rounded_hole((left, inner.3, right, bottom), 0, clip));
        let inner_radius = (radius - width).min((inner.2 - inner.0) / 2).min((inner.3 - inner.1) / 2).max(0);
        for row in 0..inner_radius {
            let inset = arc_inset(inner_radius, row).round() as i32;
            for y in [inner.1 + row, inner.3 - 1 - row] {
                rows.extend(rounded_hole((left, y, inner.0 + inset, y + 1), 0, clip));
                rows.extend(rounded_hole((inner.2 - inset, y, right, y + 1), 0, clip));
            }
        }
        let (straight_top, straight_bottom) = (inner.1 + inner_radius, inner.3 - inner_radius);
        rows.extend(rounded_hole((left, straight_top, inner.0, straight_bottom), 0, clip));
        rows.extend(rounded_hole((inner.2, straight_top, right, straight_bottom), 0, clip));
        rows
    }

    /// How a page's holder takes what is drawn around it.
    #[derive(Clone, Copy, Default, PartialEq, Eq)]
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub struct Cover {
        /// What lies outside the element's clip (a scrolled list's) is left out too.
        pub clipped: bool,
        /// The page lies in a part drawn over the pages: a part that holds the whole page is its panel, not over it.
        pub in_panel: bool,
    }

    /// The parts of a page laid out at `page` that the window draws over, in device pixels from the page's top
    /// left.
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub(crate) fn holes(window: &Window, page: Bounds<Pixels>, cover: Cover) -> Vec<(i32, i32, i32, i32)> {
        let id = window.window_handle().window_id();
        let scale = window.scale_factor();
        let hole = |part: Bounds<Pixels>| {
            let over = part.intersect(&page);
            (over.size.width > Pixels::ZERO && over.size.height > Pixels::ZERO).then(|| {
                let left = (f32::from(over.origin.x - page.origin.x) * scale).floor() as i32;
                let top = (f32::from(over.origin.y - page.origin.y) * scale).floor() as i32;
                let right = (f32::from(over.right() - page.origin.x) * scale).ceil() as i32;
                let bottom = (f32::from(over.bottom() - page.origin.y) * scale).ceil() as i32;
                (left, top, right - left, bottom - top)
            })
        };
        // What of the page shows: all of it, or what its clip leaves.
        let shown = if cover.clipped { page.intersect(&window.content_mask().bounds) } else { page };
        let mut holes: Vec<_> = DRAWN.with(|drawn| {
            let drawn = drawn.borrow();
            let Some(parts) = drawn.get(&id) else { return Vec::new() };
            let mut holes = Vec::new();
            for &Part { bounds: part, radius, border } in
                parts.iter().filter(|part| !(cover.in_panel && part.bounds.intersect(&shown) == shown))
            {
                let Some(over) = hole(part) else { continue };
                let radius = (f32::from(radius) * scale).round() as i32;
                let border = (f32::from(border) * scale).ceil() as i32;
                if radius > 0 || border > 0 {
                    let edge = |at: Pixels, from: Pixels| f32::from(at - from) * scale;
                    let whole = (
                        edge(part.left(), page.left()).floor() as i32,
                        edge(part.top(), page.top()).floor() as i32,
                        edge(part.right(), page.left()).ceil() as i32,
                        edge(part.bottom(), page.top()).ceil() as i32,
                    );
                    if border > 0 {
                        holes.extend(border_hole(whole, radius, border, over));
                    } else {
                        holes.extend(rounded_hole(whole, radius, over));
                    }
                } else {
                    holes.push(over);
                }
            }
            holes
        });
        if cover.clipped {
            if shown.size.width <= Pixels::ZERO || shown.size.height <= Pixels::ZERO {
                holes.extend(hole(page));
            } else {
                let corners = |left, top, right, bottom| Bounds::from_corners(point(left, top), point(right, bottom));
                holes.extend(
                    [
                        corners(page.left(), page.top(), page.right(), shown.top()),
                        corners(page.left(), shown.bottom(), page.right(), page.bottom()),
                        corners(page.left(), shown.top(), shown.left(), shown.bottom()),
                        corners(shown.right(), shown.top(), page.right(), shown.bottom()),
                    ]
                    .into_iter()
                    .filter_map(hole),
                );
            }
        }
        holes
    }

    #[test]
    fn a_rounded_hole_stays_inside_its_corners() {
        let whole = (10, 20, 110, 56);
        let rows = rounded_hole(whole, 18, (10, 20, 100, 36));
        // A capsule 36 pixels high: a row a pixel, each inside the part and no wider than the row below or above it.
        assert_eq!(rows.len(), 36);
        assert_eq!(rows.iter().map(|row| row.3).sum::<i32>(), 36);
        assert!(rows.iter().all(|&(x, y, width, _)| x >= 10 && x + width <= 110 && (20..56).contains(&y)));
        let top: Vec<_> = rows.iter().filter(|row| row.1 < 38).collect();
        assert!(top.windows(2).all(|pair| pair[0].1 != pair[1].1 - 1 || pair[0].2 <= pair[1].2));
        // The outermost row starts where the arc does, the middle rows at the part's sides.
        assert_eq!(rows.iter().find(|row| row.1 == 20).map(|row| (row.0, row.2)), Some((24, 72)));
        assert_eq!(rows.iter().find(|row| row.1 == 37).map(|row| (row.0, row.2)), Some((11, 98)));
        // Square corners leave the part as it is; what lies outside the page is left out.
        assert_eq!(rounded_hole(whole, 0, (10, 20, 100, 36)), vec![(10, 20, 100, 36)]);
        assert_eq!(rounded_hole((-5, 0, 20, 10), 2, (0, 0, 20, 10)).iter().map(|row| row.0).min(), Some(0));
    }

    #[test]
    fn a_border_leaves_the_page_inside_it() {
        // A focused pane 100 by 80 pixels whose page starts 20 pixels under its top, as its bar leaves it.
        let page = (0, 0, 100, 60);
        let rows = border_hole((0, -20, 100, 60), 10, 2, page);
        let cut = |x: i32, y: i32| {
            rows.iter().any(|row| (row.0..row.0 + row.2).contains(&x) && (row.1..row.1 + row.3).contains(&y))
        };
        // Both sides and the bottom, 2 pixels wide, and no line across the page's top.
        for y in 0..48 {
            assert!(cut(0, y) && cut(1, y) && !cut(2, y) && !cut(97, y) && cut(98, y) && cut(99, y), "row {y}");
        }
        assert!((0..100).all(|x| cut(x, 58) && cut(x, 59)));
        assert!(!cut(50, 0) && !cut(50, 57));
        // The inner corner is an arc of 8 pixels: its outermost pixels are the border's, its middle the page's.
        assert!(cut(2, 57) && cut(97, 57) && !cut(5, 54) && !cut(94, 54));
        assert!(rows.iter().all(|&(x, y, w, h)| x >= 0 && y >= 0 && w > 0 && h > 0 && x + w <= 100 && y + h <= 60));
        // Nothing is left inside a border wider than its part.
        assert_eq!(border_hole((0, 0, 3, 40), 0, 2, page), vec![(0, 0, 3, 40)]);
    }
}

#[cfg(target_os = "linux")]
pub(crate) mod wayland;

#[cfg(target_os = "linux")]
pub(crate) fn is_wayland() -> bool {
    // Launch picks the backend before opening the display. A library can later set
    // WAYLAND_DISPLAY when it finds wayland-0 (e.g. WSLg), but GPUI and its popup
    // state stay on the original backend for the lifetime of the process.
    static WAYLAND: std::sync::LazyLock<bool> =
        std::sync::LazyLock::new(|| std::env::var_os("WAYLAND_DISPLAY").is_some_and(|display| !display.is_empty()));
    *WAYLAND
}

/// The variables another copy of the browser must not inherit: a `WAYLAND_DISPLAY` that came to this X11 process
/// after its launch ([`is_wayland`]) would start the copy on Wayland, on another display than this one's.
#[cfg(not(target_os = "macos"))]
pub(crate) fn stray_display_variables() -> &'static [&'static str] {
    #[cfg(target_os = "linux")]
    if !is_wayland() {
        return &["WAYLAND_DISPLAY"];
    }
    &[]
}

/// A command that starts another copy of the browser, on this process's display.
#[cfg(not(target_os = "macos"))]
pub(crate) fn own_command(program: impl AsRef<std::ffi::OsStr>) -> std::process::Command {
    let mut command = std::process::Command::new(program);
    for name in stray_display_variables() {
        command.env_remove(name);
    }
    command
}

#[cfg(all(test, target_os = "linux"))]
#[test]
fn another_copy_starts_on_the_display_of_this_one() {
    let command = own_command("openarc");
    let removed: Vec<_> = command.get_envs().filter(|(_, value)| value.is_none()).map(|(name, _)| name).collect();
    assert_eq!(removed.iter().any(|name| *name == "WAYLAND_DISPLAY"), !is_wayland());
}

/// X11 and Win32 child windows cover the shell. Composited pages can have
/// overlays drawn in the same GPUI window.
pub(crate) fn pages_cover_the_window() -> bool {
    #[cfg(target_os = "linux")]
    return !is_wayland();
    #[cfg(not(target_os = "linux"))]
    return cfg!(windows);
}

#[cfg(target_os = "linux")]
thread_local! {
    // The display is shared by the shell's popups. Refresh on opening, not on every frame.
    static X11_POPUP_COMPOSITED: std::cell::Cell<bool> = const { std::cell::Cell::new(true) };
}

/// The corner of a card that fills a pop-up window of its own. Windows rounds the window itself.
/// Without an X11 compositor, uncovered pixels at the corners would be black. Fill the window in both cases.
pub fn popup_card_corner(radius: gpui::Pixels) -> gpui::Pixels {
    #[cfg(target_os = "linux")]
    let round = X11_POPUP_COMPOSITED.get();
    #[cfg(not(target_os = "linux"))]
    let round = !cfg!(target_os = "windows");
    if round { radius } else { gpui::px(0.) }
}

#[cfg(target_os = "linux")]
#[test]
fn popup_cards_fill_the_corners_only_without_compositing() {
    let saved = X11_POPUP_COMPOSITED.replace(false);
    assert_eq!(popup_card_corner(gpui::px(26.)), gpui::px(0.));
    X11_POPUP_COMPOSITED.set(true);
    assert_eq!(popup_card_corner(gpui::px(26.)), gpui::px(26.));
    X11_POPUP_COMPOSITED.set(saved);
}

/// The platform's handle of a GPUI window: its HWND on Windows, its X11 window id on Linux, null on macOS.
pub fn native_window(window: &Window) -> *mut c_void {
    #[cfg(target_os = "linux")]
    {
        use raw_window_handle::RawWindowHandle;
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window) {
            match handle.as_raw() {
                RawWindowHandle::Xcb(handle) => return handle.window.get() as usize as *mut c_void,
                RawWindowHandle::Xlib(handle) => return handle.window as usize as *mut c_void,
                _ => {}
            }
        }
    }
    #[cfg(target_os = "windows")]
    {
        use raw_window_handle::RawWindowHandle;
        if let Ok(handle) = raw_window_handle::HasWindowHandle::window_handle(window)
            && let RawWindowHandle::Win32(handle) = handle.as_raw()
        {
            return handle.hwnd.get() as *mut c_void;
        }
    }
    let _ = window;
    std::ptr::null_mut()
}

/// Whether another window has the keyboard now, though this one may not have heard yet: X11 tells it later.
pub fn keyboard_is_elsewhere(window: &Window) -> bool {
    #[cfg(target_os = "linux")]
    {
        let window = native_window(window);
        !window.is_null() && openarc_native::keyboard_is_elsewhere(window as u64)
    }
    #[cfg(not(target_os = "linux"))]
    {
        let _ = window;
        false
    }
}

/// The GPUI menu on macOS uses the view. The other desktops use their native top-level window.
pub fn can_stay_on_top(window: &Window) -> bool {
    #[cfg(target_os = "macos")]
    return native_view(window).is_some();
    #[cfg(not(target_os = "macos"))]
    return !native_window(window).is_null() && openarc_native::commands::supports_stay_on_top();
}

pub fn toggle_stay_on_top(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(view) = native_view(window) {
        // SAFETY: the window owns this view on the main thread.
        unsafe {
            let floating = openarc_native::commands::window_floating(view);
            openarc_native::commands::set_window_floating(view, !floating);
        }
    }
    #[cfg(not(target_os = "macos"))]
    if can_stay_on_top(window) {
        // SAFETY: the HWND or X11 window belongs to this live GPUI window.
        unsafe { openarc_native::commands::toggle_stay_on_top(native_window(window)) };
    }
}

/// Makes `popup` a pop-up window `owner` owns, at a point of the owner's content: it stays over the owner and
/// goes with it, instead of over every app.
pub fn own_popup(popup: &Window, owner: *mut c_void, x: gpui::Pixels, y: gpui::Pixels) {
    #[cfg(target_os = "windows")]
    {
        let popup = native_window(popup);
        if !popup.is_null() && !owner.is_null() {
            // SAFETY: both are live windows of this thread.
            unsafe { openarc_native::place_owned_popup(popup, owner, f32::from(x), f32::from(y)) };
        }
    }
    #[cfg(target_os = "linux")]
    X11_POPUP_COMPOSITED.set(native_window(popup).is_null() || openarc_native::x11_compositing());
    let _ = (popup, owner, x, y);
}

/// Copy File, or Copy Image for a picture, of a download: the pasteboard takes the file (and a picture's image) on
/// macOS; elsewhere a picture goes on the clipboard as a PNG image, and Windows takes any other file as Explorer's
/// Copy puts it. Whether it went.
pub fn copy_file(path: &std::path::Path, picture: bool, cx: &mut App) -> bool {
    if !cfg!(target_os = "macos") && picture {
        let png = image::open(path).ok().and_then(|picture| {
            let mut png = std::io::Cursor::new(Vec::new());
            picture.write_to(&mut png, image::ImageFormat::Png).ok().map(|()| png.into_inner())
        });
        if let Some(png) = png {
            cx.write_to_clipboard(gpui::ClipboardItem {
                entries: vec![gpui::ClipboardEntry::Image(gpui::Image::from_bytes(gpui::ImageFormat::PNG, png))],
            });
            return true;
        }
    }
    openarc_native::copy_file(&path.to_string_lossy())
}

/// Whether [`copy_file`] can put this kind of file on the clipboard here.
pub fn can_copy_file(picture: bool) -> bool {
    picture || openarc_native::COPIES_FILES
}

/// The system's share picker for `url` below `bounds` (points from the window's top left), where the platform has one.
pub fn share(window: &Window, bounds: gpui::Bounds<gpui::Pixels>, url: &str) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        let value = |pixels: gpui::Pixels| f64::from(f32::from(pixels));
        let rect =
            (value(bounds.origin.x), value(bounds.origin.y), value(bounds.size.width), value(bounds.size.height));
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::share(view, rect, url) };
    }
    // Windows: the system's share window, which places itself.
    #[cfg(windows)]
    {
        let _ = bounds;
        if let Err(error) = openarc_native::share_windows::share(native_window(window), url, "") {
            log::error!("cannot show the share window: {error}");
        }
    }
    #[cfg(target_os = "linux")]
    let _ = (window, bounds, url);
}

/// Share selected text as text, even when it starts with a URL or a local file name.
pub fn share_text(window: &Window, bounds: (f64, f64, f64, f64), text: &str) {
    #[cfg(target_os = "macos")]
    if let Some(view) = native_view(window) {
        // SAFETY: this window owns its view on the main thread.
        unsafe { openarc_native::commands::share_text(view, bounds, text) };
    }
    #[cfg(windows)]
    if let Err(error) = openarc_native::share_windows::share_text(native_window(window), text) {
        log::error!("cannot show the share window: {error}");
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, bounds, text);
}

/// Whether the system has a share picker the shell can show ([`share`]): the Mac's and Windows'.
pub const SHARES: bool = cfg!(any(target_os = "macos", windows));

/// The system's certificate panel over the window for a chain of DER certificates, leaf first, where the platform
/// has one.
pub fn show_certificates(window: &Window, chain: &[Vec<u8>]) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window)
        && !chain.is_empty()
    {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::show_certificates(view, chain) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, chain);
}

/// macOS: shows a popover's window as a popover appears, the whole window growing from its arrow's tip at `tip`
/// (points from the window's top left) as it fades in, with the system popover's own window animation. Elsewhere it
/// shows at once.
pub fn popover_appear(window: &Window, tip: gpui::Point<gpui::Pixels>) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::popover_appear(view, f32::from(tip.x) as f64, f32::from(tip.y) as f64) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, tip);
}

/// macOS: takes a popover's window away as a popover closes: one shown with [`popover_appear`] shrinks toward its
/// arrow's tip with the system popover's window animation, over [`POPOVER_DISAPPEAR_DURATION`]; another fades over
/// `duration`. The caller removes the window after. Elsewhere nothing moves.
pub fn popover_disappear(window: &Window, tip: gpui::Point<gpui::Pixels>, duration: std::time::Duration) {
    LEAVING.with_borrow_mut(|leaving| leaving.push(window.window_handle().window_id()));
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        let (x, y) = (f32::from(tip.x) as f64, f32::from(tip.y) as f64);
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::popover_disappear(view, x, y, duration.as_secs_f64()) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, tip, duration);
}

thread_local! {
    /// The windows [`popover_disappear`] took away; ids are never used again.
    static LEAVING: std::cell::RefCell<Vec<gpui::WindowId>> = const { std::cell::RefCell::new(Vec::new()) };
}

/// Whether the window is a popover that closed and only fades yet.
pub fn is_leaving(window: gpui::WindowId) -> bool {
    LEAVING.with_borrow(|leaving| leaving.contains(&window))
}

/// macOS: tells popovers of a click sent inside the app ([`dismiss_on_outside_click`]), which the system's monitors do
/// not see.
pub fn note_click(window: &Window) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::note_click(view) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = window;
}

/// How long the system popover's window animation takes a popover away ([`popover_disappear`]).
pub const POPOVER_DISAPPEAR_DURATION: std::time::Duration = std::time::Duration::from_millis(520);

/// The window's background blurring what lies behind it, as the AppKit interface's `BrowserChromeBackgroundNSView`
/// in its blurred mode (Settings' blurred background), or its solid color: on macOS a transparent window over
/// AppKit's material (the HUD window's in the dark, the sidebar's in the light, with their tint); on Windows 11 the
/// system's Mica backdrop, tinted light or dark with the window; on Linux a transparent window the compositor blurs
/// behind (KWin's `_KDE_NET_WM_BLUR_BEHIND_REGION`, or on GNOME the Blur my Shell extension's application blur) where
/// it offers that, and the solid color elsewhere: GNOME's Mutter alone blurs nothing behind a window
/// ([`window_blur`]).
pub fn set_window_blur(window: &mut Window, blurred: bool, dark: bool) {
    #[cfg(target_os = "macos")]
    {
        window.set_background_appearance(if blurred {
            gpui::WindowBackgroundAppearance::Transparent
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        });
        if let Some(view) = ns_view(window) {
            // SAFETY: the window's own view, on the main thread.
            unsafe { openarc_native::window_backdrop(view, blurred, dark) };
        }
    }
    #[cfg(target_os = "windows")]
    {
        let _ = dark;
        window.set_background_appearance(if blurred {
            gpui::WindowBackgroundAppearance::MicaBackdrop
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        });
    }
    #[cfg(target_os = "linux")]
    {
        let _ = dark;
        let how = linux_blur().filter(|_| blurred);
        window.set_background_appearance(if how.is_some() {
            gpui::WindowBackgroundAppearance::Transparent
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        });
        let x_window = native_window(window) as u64;
        if x_window != 0 {
            openarc_native::set_blur_behind(x_window, how);
        }
    }
}

/// The browser windows' X11 class (`WM_CLASS`, from their app id), which Blur my Shell's list names.
#[cfg(target_os = "linux")]
const WINDOW_CLASS: &str = "openarc";

/// How the Linux desktop blurs behind the browser's windows ([`openarc_native::blur_behind`]), asked once.
#[cfg(target_os = "linux")]
fn linux_blur() -> Option<openarc_native::BlurBehind> {
    static BLUR: std::sync::OnceLock<Option<openarc_native::BlurBehind>> = std::sync::OnceLock::new();
    *BLUR.get_or_init(|| {
        let how = openarc_native::blur_behind(WINDOW_CLASS);
        log::info!("blur behind the window: {how:?}");
        how
    })
}

/// Whether the window can blur what lies behind it ([`set_window_blur`]): on Linux only under a compositor that
/// offers it (KWin, or GNOME Shell with Blur my Shell's application blur), asked once. Where it can't, the window
/// draws its solid color whatever the setting says.
pub fn window_blur(window: &Window, dark: bool) -> bool {
    #[cfg(not(target_os = "windows"))]
    let _ = (window, dark);
    #[cfg(target_os = "linux")]
    {
        linux_blur().is_some()
    }
    #[cfg(target_os = "windows")]
    {
        use_mica(windows_backdrops(), window.system_appearance(), dark)
    }
    #[cfg(target_os = "macos")]
    true
}

/// Whether the blurred background [`set_window_blur`] asked for is gone from the window: on Windows Mica that never
/// took or that another program replaced. Nothing is behind the window's drawing then but the other windows.
pub fn window_blur_lost(window: &Window) -> bool {
    #[cfg(target_os = "windows")]
    {
        let window = native_window(window);
        // SAFETY: the window's own live HWND, on its thread.
        !window.is_null() && !unsafe { openarc_native::has_mica_backdrop(window) }
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        false
    }
}

// GPUI tints the Mica backdrop with the system appearance. An app override can put dark text on
// dark Mica or light text on light Mica. Use the theme's own opaque color in either case.
#[cfg(any(target_os = "windows", test))]
fn use_mica(available: bool, system: gpui::WindowAppearance, dark: bool) -> bool {
    use gpui::WindowAppearance::{Dark, VibrantDark};
    available && matches!(system, Dark | VibrantDark) == dark
}

#[test]
fn mica_requires_a_backdrop_matching_the_chrome() {
    use gpui::WindowAppearance::{Dark, Light, VibrantDark, VibrantLight};
    for (system, dark) in [(Light, false), (VibrantLight, false), (Dark, true), (VibrantDark, true)] {
        assert!(!use_mica(false, system, dark));
        assert!(!use_mica(true, system, !dark));
        assert!(use_mica(true, system, dark));
    }
}

/// Windows: gives a pop-up window (made with a transparent background) the system's acrylic backdrop, as Windows'
/// own menus have; false where the system has none, so the pop-up fills itself instead.
pub fn acrylic_popup(window: &Window) -> bool {
    #[cfg(target_os = "windows")]
    {
        let popup = native_window(window);
        // SAFETY: the window's own live HWND, on its thread.
        let acrylic = !popup.is_null() && unsafe { openarc_native::set_acrylic_backdrop(popup, None) };
        if acrylic {
            fit_acrylic_frame(popup);
        }
        return acrylic;
    }
    #[cfg(not(target_os = "windows"))]
    {
        let _ = window;
        false
    }
}

/// macOS: opens a floating menu's window with `BrowserFloatingMenu`'s motion around its `tail` (points from the
/// window's top left). Elsewhere the menu fades itself in.
pub fn menu_appear(window: &Window, tail: gpui::Point<gpui::Pixels>) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::menu_appear(view, f32::from(tail.x) as f64, f32::from(tail.y) as f64) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, tail);
}

/// macOS: closes a floating menu's window with `BrowserFloatingMenu`'s motion around its `tail`, over
/// [`MENU_CLOSE_DURATION`]; the caller removes the window after. Elsewhere nothing moves.
pub fn menu_disappear(window: &Window, tail: gpui::Point<gpui::Pixels>) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::menu_disappear(view, f32::from(tail.x) as f64, f32::from(tail.y) as f64) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, tail);
}

/// How long a floating menu takes to close (`BrowserFloatingMenu`'s 0.07 s).
pub const MENU_CLOSE_DURATION: std::time::Duration = std::time::Duration::from_millis(70);

/// macOS: runs `dismiss` once on what closes a transient popover: a click in another of the app's windows, Escape, or
/// the app going to the background. Elsewhere the caller watches its window's activation instead.
pub fn dismiss_on_outside_click(window: &Window, dismiss: impl FnOnce() + 'static) {
    #[cfg(target_os = "macos")]
    if let Some(view) = ns_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe { openarc_native::dismiss_on_outside_click(view, dismiss) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (window, dismiss);
}

/// The macOS version the shell's features check: the system's, or an older one `OPENARC_SYSTEM_VERSION` names (as
/// the Mac app's `BrowserSystemVersion` reads it), so the paths for older systems can be checked on a newer Mac. None
/// off macOS.
#[cfg(target_os = "macos")]
pub fn system_version() -> Option<openarc_core::system_requirements::CoreSystemVersion> {
    use openarc_core::system_requirements::CoreSystemVersion;
    let (major, minor, patch) = openarc_native::settings::system_version()?;
    let actual = CoreSystemVersion::new(major, minor, patch);
    let pretended = std::env::var("OPENARC_SYSTEM_VERSION").ok().and_then(|text| CoreSystemVersion::parse(&text));
    Some(pretended.filter(|pretended| *pretended < actual).unwrap_or(actual))
}

/// The WebKit framework can load web extensions starting with macOS 15.4.
pub fn supports_webkit_addons() -> bool {
    #[cfg(target_os = "macos")]
    {
        system_version().is_some_and(|v| v >= openarc_core::system_requirements::CoreSystemVersion::new(15, 4, 0))
    }
    #[cfg(not(target_os = "macos"))]
    {
        false
    }
}

/// Whether the Mach-O binary at `path` (an engine's framework) runs on this Mac's system.
#[cfg(target_os = "macos")]
pub fn can_load(path: &std::path::Path) -> bool {
    system_version().is_none_or(|system| {
        openarc_core::system_requirements::macho_runs_on(path.to_string_lossy().into_owned(), system)
    })
}

/// Whether this Mac meets the macOS a release edition needs.
#[cfg(target_os = "macos")]
pub fn edition_runs_here(edition: &str) -> bool {
    system_version().is_none_or(|system| {
        openarc_core::system_requirements::edition_minimum_system_version(edition.to_owned()) <= system
    })
}

#[cfg(target_os = "linux")]
pub mod x11_shape;
