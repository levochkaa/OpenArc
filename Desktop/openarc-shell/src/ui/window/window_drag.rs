//! Moving the window from its bars, as the AppKit window's views do with `performDrag(with:)`. On macOS the browser
//! window keeps its title bar strip's presses for itself (`app_owns_titlebar_drag`), so the toolbar's and the
//! bookmarks bar's items drag as they do further down; the places AppKit lets a press move the window take a layer of
//! this module behind their other children. A press there, where nothing else takes the mouse, moves the window as
//! the pointer moves; on the sidebar's header and the window's margins a double click does what System Settings asks
//! of a title bar (`dragOrActOnBarClick`). The page's top strip moves it too, watched in the window's events since the
//! page takes its own presses. On Linux the layers work where the window draws its own title strip
//! (`title_strip.rs`). Windows moves the window from its `WindowControlArea::Drag` areas itself, and elsewhere the
//! system's title bar does; the layers do nothing there.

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
pub(crate) enum BarPress {
    /// It moves the window as the pointer moves.
    Drag,
    /// That, and a double click zooms or minimizes the window as System Settings asks.
    DragOrDoubleClick,
    /// It moves the window, and leaves a double click's second press to the elements around it (a Space's list
    /// opens a new tab).
    DragNotDoubleClick,
}

/// A layer filling its parent, to go before the parent's other children so they lie over it.
pub(crate) fn area(press: BarPress) -> impl IntoElement {
    area_except(press, None)
}

/// The same, leaving out `except` (in the window's coordinates): the page's frame inside the window's margins.
pub(super) fn area_except(press: BarPress, except: Option<Bounds<Pixels>>) -> impl IntoElement {
    canvas(
        |bounds, window, _| {
            let moves = cfg!(target_os = "macos") || cfg!(target_os = "linux") && crate::ui::caption::drawn(window);
            moves.then(|| window.insert_hitbox(bounds, HitboxBehavior::Normal))
        },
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
                match press {
                    BarPress::DragOrDoubleClick if event.click_count == 2 => bar_double_click(window),
                    BarPress::DragNotDoubleClick if event.click_count == 2 => {}
                    _ if crate::WINDOWLESS => {}
                    _ => window.start_window_move(),
                }
            });
        },
    )
    .absolute()
    .inset_0()
}

/// What a double click on a window's bar does.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum BarDoubleClick {
    Zoom,
    Minimize,
    Nothing,
}

/// System Settings › Desktop & Dock's choice for a title bar's double click (`AppleActionOnDoubleClick`), as the
/// AppKit window reads it (`performBarDoubleClickAction`): minimize, nothing, or else zoom, Fill included.
fn bar_double_click_action(setting: Option<&str>) -> BarDoubleClick {
    match setting {
        Some("Minimize") => BarDoubleClick::Minimize,
        Some("None") => BarDoubleClick::Nothing,
        _ => BarDoubleClick::Zoom,
    }
}

/// A double click on the window's bar does what System Settings asks of a title bar, read as the app's defaults
/// read it, so the app's own domain comes before the global one.
fn bar_double_click(window: &mut gpui::Window) {
    match bar_double_click_action(openarc_native::defaults_string(None, "AppleActionOnDoubleClick").as_deref()) {
        BarDoubleClick::Zoom => window.zoom_window(),
        BarDoubleClick::Minimize => window.minimize_window(),
        BarDoubleClick::Nothing => {}
    }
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bar_double_click_zooms_unless_settings_ask_otherwise() {
        assert_eq!(bar_double_click_action(Some("Minimize")), BarDoubleClick::Minimize);
        assert_eq!(bar_double_click_action(Some("None")), BarDoubleClick::Nothing);
        assert_eq!(bar_double_click_action(Some("Maximize")), BarDoubleClick::Zoom);
        // Fill zooms too, as the AppKit window does.
        assert_eq!(bar_double_click_action(Some("Fill")), BarDoubleClick::Zoom);
        assert_eq!(bar_double_click_action(None), BarDoubleClick::Zoom);
    }
}
