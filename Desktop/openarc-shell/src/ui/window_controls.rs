//! macOS: the window's close, minimize and full screen buttons in the sidebar header, as the AppKit interface
//! draws them (`BrowserWindowControlsHostView`): 14 pt discs 9 pt apart, their glyphs shown while the pointer is over
//! the group, plain gray discs while the window is in the background.

use gpui::{
    App, ClickEvent, Div, InteractiveElement as _, MouseButton, Pixels, Rgba, Window, div, img, prelude::*, px,
};

use super::theme;
use crate::ui::settings::ts;

#[derive(Clone, Copy, PartialEq)]
enum Control {
    Close,
    Minimize,
    Fullscreen,
}

impl Control {
    fn asset(self, state: &str) -> String {
        let name = match self {
            Control::Close => "Close",
            Control::Minimize => "Minimize",
            Control::Fullscreen => "Fullscreen",
        };
        format!("window-controls/{name}{state}.svg")
    }
}

/// Which control the pointer pressed, kept while it is down.
#[derive(Default)]
struct ControlsState {
    hovered: bool,
    pressed: Option<u8>,
}

/// Whether the shell draws them: elsewhere the system does, or the window's strip.
pub const DRAWN: bool = cfg!(target_os = "macos");

/// The width the controls take, with the room after them.
pub fn width() -> Pixels {
    theme::WINDOW_CONTROL_SIZE * 3. + theme::WINDOW_CONTROL_SPACING * 2. + theme::WINDOW_CONTROLS_TRAILING_SPACING
}

/// The controls of `window`, or nothing where the system draws its own title bar.
pub fn window_controls(window: &mut Window, cx: &mut App) -> Option<Div> {
    if !DRAWN {
        return None;
    }
    let state = window.use_keyed_state("window-controls", cx, |_, _| ControlsState::default());
    let (hovered, pressed) = {
        let state = state.read(cx);
        (state.hovered, state.pressed)
    };
    let focused = window.is_window_active();
    let controls = [Control::Close, Control::Minimize, Control::Fullscreen];
    let mut row = div()
        .id("window-controls")
        .flex()
        .flex_none()
        .items_center()
        .gap(theme::WINDOW_CONTROL_SPACING)
        .h(theme::WINDOW_CONTROL_SIZE)
        .on_hover({
            let state = state.clone();
            move |hovered, _, cx| {
                state.update(cx, |state, cx| {
                    state.hovered = *hovered;
                    if !*hovered {
                        state.pressed = None;
                    }
                    cx.notify();
                })
            }
        });
    for (index, control) in controls.into_iter().enumerate() {
        let index = index as u8;
        let face = if !focused && !hovered {
            // A window in the background: the same gray disc without its colored rim, edged a little darker.
            div()
                .size(theme::WINDOW_CONTROL_SIZE - px(0.6))
                .m(px(0.3))
                .rounded_full()
                .bg(Rgba { r: 90. / 255., g: 90. / 255., b: 87. / 255., a: 1. })
                .border(px(0.6))
                .border_color(Rgba { r: 0., g: 0., b: 0., a: 0.25 })
                .into_any_element()
        } else {
            let look = if pressed == Some(index) {
                "Pressed"
            } else if hovered {
                "Hovered"
            } else {
                "Normal"
            };
            img(control.asset(look)).size(theme::WINDOW_CONTROL_SIZE).into_any_element()
        };
        row = row.child(
            div()
                .id(("window-control", index as usize))
                // As the Mac app's window buttons read to assistive technology.
                .role(gpui::Role::Button)
                .accessibility_id(format!("browser.window.control.{index}"))
                .aria_label(
                    [
                        ts("browser.web_app.close_window_action"),
                        ts("browser.menu.minimize"),
                        ts("browser.window.full_screen_button"),
                    ]
                    .get(index as usize)
                    .copied()
                    .unwrap_or_default(),
                )
                // Their kinds, which give them the window buttons' subroles.
                .aria_role_description(
                    ["close button", "minimize button", "full screen button"]
                        .get(index as usize)
                        .copied()
                        .unwrap_or_default(),
                )
                .size(theme::WINDOW_CONTROL_SIZE)
                .on_mouse_down(MouseButton::Left, {
                    let state = state.clone();
                    move |_, _, cx| {
                        state.update(cx, |state, cx| {
                            state.pressed = Some(index);
                            cx.notify();
                        })
                    }
                })
                .on_mouse_up_out(MouseButton::Left, {
                    let state = state.clone();
                    move |_, _, cx| {
                        state.update(cx, |state, cx| {
                            state.pressed = None;
                            cx.notify();
                        })
                    }
                })
                .on_click({
                    let state = state.clone();
                    move |event: &ClickEvent, window, cx| {
                        state.update(cx, |state, cx| {
                            state.pressed = None;
                            cx.notify();
                        });
                        cx.stop_propagation();
                        match control {
                            Control::Close => crate::platform::perform_close(window, cx),
                            Control::Minimize => window.minimize_window(),
                            // Option-click zooms, as the system's button does.
                            Control::Fullscreen if event.modifiers().alt => window.zoom_window(),
                            Control::Fullscreen => window.toggle_fullscreen(),
                        }
                    }
                })
                .child(face),
        );
    }
    Some(div().child(row))
}
