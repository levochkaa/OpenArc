//! Moving the window from its bars, as the AppKit window's views do with `performDrag(with:)`. On macOS the browser
//! window keeps its title bar strip's presses for itself (`app_owns_titlebar_drag`), so the toolbar's and the
//! bookmarks bar's items drag as they do further down; the places AppKit lets a press move the window take a layer of
//! this module behind their other children. A press there, where nothing else takes the mouse, moves the window as
//! the pointer moves; on the sidebar's header and the window's margins a double click does what System Settings asks
//! of a title bar (`dragOrActOnBarClick`). The page's top strip moves it too, watched in the window's events since the
//! page takes its own presses. Elsewhere the system's title bar moves the window, and the layers do nothing.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    rc::Rc,
};

use gpui::{
    Bounds, DispatchPhase, HitboxBehavior, IntoElement, MouseButton, MouseDownEvent, Pixels, Styled as _, canvas,
};

/// What a press on a window drag layer does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum BarPress {
    /// It moves the window as the pointer moves.
    Drag,
    /// That, and a double click zooms or minimizes the window as System Settings asks.
    DragOrDoubleClick,
}

/// A layer filling its parent, to go before the parent's other children so they lie over it.
pub(super) fn area(press: BarPress) -> impl IntoElement {
    area_except(press, None)
}

/// The same, leaving out `except` (in the window's coordinates): the page's frame inside the window's margins.
pub(super) fn area_except(press: BarPress, except: Option<Bounds<Pixels>>) -> impl IntoElement {
    canvas(
        |bounds, window, _| cfg!(target_os = "macos").then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal)),
        move |_, hitbox, window, _| {
            let Some(hitbox) = hitbox else { return };
            window.on_mouse_event(move |event: &MouseDownEvent, phase, window, _| {
                if phase != DispatchPhase::Bubble
                    || event.button != MouseButton::Left
                    || !hitbox.is_frontmost_at(event.position, window)
                    || except.is_some_and(|except| except.contains(&event.position))
                {
                    return;
                }
                // The system moves the window from the press, as the pointer moves.
                if press == BarPress::DragOrDoubleClick && event.click_count == 2 {
                    window.titlebar_double_click();
                } else {
                    window.start_window_move();
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// How tall the strip at the page's top is that moves the window.
pub(super) const PAGE_TOP_STRIP: f32 = 36.;

/// A window's strip at the top of its page, as its page-top watch asks for it.
type Strip = Rc<Cell<Option<Bounds<Pixels>>>>;

thread_local! {
    static PAGE_TOP: RefCell<HashMap<gpui::WindowId, Strip>> = RefCell::default();
}

/// "Allow window dragging from the top of websites" (`BrowserPageTopWindowDrag`): with nothing above the page, a
/// press on its top `strip` (in the window) moves the window once the pointer moves 3 pt, and a click there still
/// reaches the page (macOS); `None` turns it off.
pub(super) fn set_page_top(window: &gpui::Window, strip: Option<Bounds<Pixels>>) {
    let id = window.window_handle().window_id();
    let known = PAGE_TOP.with_borrow(|regions| regions.get(&id).cloned());
    if let Some(region) = known {
        region.set(strip);
        return;
    }
    let region = Rc::new(Cell::new(strip));
    PAGE_TOP.with_borrow_mut(|regions| regions.insert(id, region.clone()));
    #[cfg(target_os = "macos")]
    if let Some(view) = crate::platform::native_view(window) {
        // SAFETY: the window's own view, on the main thread.
        unsafe {
            openarc_native::page_tools::watch_page_top_drag(view, move |x, y| {
                region.get().is_some_and(|strip| strip.contains(&gpui::point(gpui::px(x as f32), gpui::px(y as f32))))
            })
        };
    }
}
