//! Popovers that go when the person turns elsewhere. Ungrabbed Wayland popovers leave keyboard focus and outside
//! presses on the parent. Route them only while that parent's own transient panel is open.
use gpui::{AnyWindowHandle, App, Context, Global, Subscription, Window, WindowId};
use std::{cell::Cell, collections::HashMap, rc::Rc, time::Duration};

struct Panel {
    popup: AnyWindowHandle,
    dismiss: Box<dyn FnOnce(bool, &mut App)>,
    _activation: Subscription,
}

#[derive(Default)]
struct Panels {
    transient: HashMap<WindowId, Panel>,
    overlays: HashMap<WindowId, AnyWindowHandle>,
}

impl Panels {
    fn target(&self, owner: WindowId) -> Option<AnyWindowHandle> {
        self.transient.get(&owner).map(|panel| panel.popup).or_else(|| self.overlays.get(&owner).copied())
    }
}

/// A viewer or capture covers the page until it closes itself. A click
/// in the remaining browser chrome doesn't dismiss it like a popover.
pub(super) fn overlay(window: &Window, popup: impl Into<AnyWindowHandle>, cx: &mut App) {
    if super::wayland_popups() {
        cx.global_mut::<Panels>().overlays.insert(window.window_handle().window_id(), popup.into());
    }
}

impl Global for Panels {}

pub(super) fn install(cx: &mut App) {
    cx.set_global(Panels::default());
    cx.on_window_closed(|cx, closed| {
        let panels = cx.global_mut::<Panels>();
        panels.overlays.retain(|owner, popup| *owner != closed && popup.window_id() != closed);
        let panels = &mut panels.transient;
        panels.retain(|_, panel| panel.popup.window_id() != closed);
        if let Some(panel) = panels.remove(&closed) {
            cx.defer(move |cx| {
                panel.popup.update(cx, |_, popup, _| popup.remove_window()).ok();
            });
        }
    })
    .detach();
    cx.intercept_keystrokes(|event, window, cx| {
        let owner = window.window_handle().window_id();
        let Some(popup) = cx.global::<Panels>().target(owner) else { return };
        #[cfg(target_os = "linux")]
        if super::popup_menu::is_open() {
            return;
        }
        let key = event.keystroke.clone();
        cx.stop_propagation();
        // Finish dispatch in the owner before a field or action can update it.
        cx.defer(move |cx| {
            if cx.global::<Panels>().target(owner) == Some(popup) {
                popup.update(cx, |_, window, cx| window.dispatch_keystroke(key, cx)).ok();
            }
        });
    })
    .detach();
}

#[cfg(target_os = "linux")]
pub(super) fn has_popover(window: &Window, cx: &App) -> bool {
    cx.global::<Panels>().transient.contains_key(&window.window_handle().window_id())
}

pub(super) fn dismiss(owner: WindowId, pressed: bool, cx: &mut App) {
    if let Some(panel) = cx.global_mut::<Panels>().transient.remove(&owner) {
        (panel.dismiss)(pressed, cx);
    }
}

pub(super) fn opened<T: 'static>(
    window: &mut Window,
    popup: impl Into<AnyWindowHandle>,
    cx: &mut Context<T>,
    close: impl FnOnce(&mut T, bool, &mut Context<T>) + 'static,
) {
    if !super::wayland_popups() {
        return;
    }
    let popup = popup.into();
    let owner = window.window_handle().window_id();
    let weak = cx.weak_entity();
    let activation = cx.observe_window_activation(window, move |_, window, cx| {
        if !window.is_window_active() {
            cx.defer(move |cx| {
                if cx.global::<Panels>().target(owner) == Some(popup) {
                    dismiss(owner, false, cx);
                }
            });
        }
    });
    let previous = cx.global_mut::<Panels>().transient.insert(
        owner,
        Panel {
            popup,
            dismiss: Box::new(move |pressed, cx| {
                weak.update(cx, |view, cx| close(view, pressed, cx)).ok();
            }),
            _activation: activation,
        },
    );
    if let Some(previous) = previous {
        cx.defer(move |cx| (previous.dismiss)(false, cx));
    }
}

/// Runs `close` once `popup` has lost the keyboard, as a click elsewhere takes it from a popover. A menu the popover
/// shows takes the keyboard too (Windows, Linux on X11): the popover stays under it and has the keyboard back when the
/// menu ends in a choice or with Escape, unless the choice closed it (`is_open`). One that never had the keyboard (an
/// app in the background cannot take the front) stays until it is used or dismissed.
pub(super) fn close_when_left<V: 'static>(
    popup: &mut Window,
    cx: &mut Context<V>,
    is_open: impl Fn(&mut App) -> bool + 'static,
    close: impl Fn(&mut App) + 'static,
) {
    let was_active = Cell::new(false);
    let watch = Rc::new((is_open, close));
    cx.observe_window_activation(popup, move |_, popup, cx| {
        if popup.is_window_active() {
            was_active.set(true);
            return;
        }
        if !was_active.get() {
            return;
        }
        // The message about it may be stale by the time it is read.
        #[cfg(windows)]
        if openarc_native::is_active_popup(crate::platform::native_window(popup) as usize) {
            return;
        }
        if !menu_shown() {
            // Not while this view is updating: closing the popover may look at it.
            let watch = watch.clone();
            cx.defer(move |cx| (watch.1)(cx));
            return;
        }
        let (watch, handle) = (watch.clone(), popup.window_handle());
        cx.spawn(async move |_, cx| {
            while menu_shown() {
                cx.background_executor().timer(Duration::from_millis(30)).await;
            }
            // The menu's windows go and its choice runs first.
            cx.background_executor().timer(Duration::from_millis(80)).await;
            let left = menu_left();
            cx.update(|cx| {
                let active = handle.update(cx, |_, popup, _| popup.is_window_active());
                if active.unwrap_or(true) || !(watch.0)(cx) {
                    return;
                }
                if left || cx.active_window().is_none() {
                    (watch.1)(cx);
                } else {
                    handle.update(cx, |_, popup, _| popup.activate_window()).ok();
                }
            });
        })
        .detach();
    })
    .detach();
}

#[cfg(not(target_os = "macos"))]
fn menu_shown() -> bool {
    super::popup_menu::shown().is_some()
}

#[cfg(not(target_os = "macos"))]
fn menu_left() -> bool {
    super::popup_menu::just_left()
}

/// The Mac's menus leave the keyboard with the window that shows them.
#[cfg(target_os = "macos")]
fn menu_shown() -> bool {
    false
}

#[cfg(target_os = "macos")]
fn menu_left() -> bool {
    false
}

#[test]
fn keys_go_to_the_owners_popover_then_back_to_its_viewer() {
    let owner = WindowId::from(1_u64);
    let other = WindowId::from(2_u64);
    let handle = |id: u64| gpui::WindowHandle::<super::window::BrowserWindow>::new(WindowId::from(id)).into();
    let mut panels = Panels::default();
    panels.overlays.insert(owner, handle(3));
    panels
        .transient
        .insert(owner, Panel { popup: handle(4), dismiss: Box::new(|_, _| {}), _activation: Subscription::new(|| {}) });
    assert_eq!(panels.target(owner), Some(handle(4)));
    assert_eq!(panels.target(other), None);
    panels.transient.remove(&owner);
    assert_eq!(panels.target(owner), Some(handle(3)));
    panels.overlays.remove(&owner);
    assert_eq!(panels.target(owner), None);
}
