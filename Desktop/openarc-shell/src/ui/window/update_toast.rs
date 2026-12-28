//! The update toast above the dock, as the AppKit interface's `BrowserNativeUpdateToastView` and its footer show it:
//! a 24 pt pill with "New OpenArc Version Available" (or "Update Failed") that rises from behind the dock as an update
//! is ready, the list making room for it at once, and opens into a card 0.3 s after the pointer comes over it while
//! the app is active: the Automatic Updates checkbox and the gradient Restart and Update (or Download Update) button.
//! Its state comes from the updater (`ui/updates.rs`): the Mac app's, or the shell's own on Windows and Linux.

use std::time::Duration;

use gpui::{AnyElement, Context, FontWeight, Pixels, Role, SharedString, Task, Window, div, img, prelude::*, px, svg};

use super::BrowserWindow;
use crate::ui::settings::ts;
use crate::ui::{
    chrome_button::{ButtonStyle, PressEffect, chrome_button_hovered},
    motion::{Animated, Curve},
    settings::{controls, prefs},
    symbols::{Weight, symbol},
    theme::{self, Theme},
    tooltip::{self, TooltipContent},
    updates::Toast,
};

const COLLAPSED: f32 = 24.;
const EXPANDED: f32 = 88.5;
/// Between the toast and the dock.
const DOCK_GAP: f32 = 7.5;
/// How far below its place the pill starts as it rises.
const APPEAR_DISTANCE: f32 = 32.;
const EXPAND_DELAY: Duration = Duration::from_millis(300);
const APPEAR: Curve = Curve::Spring { response: 0.6, damping: 0.4 };
const EXPAND: Curve = Curve::Spring { response: 0.33, damping: 0.7 };
const COLLAPSE: Curve = Curve::Spring { response: 0.21, damping: 0.9 };

#[derive(Default)]
pub(super) struct UpdateToastState {
    /// What the toast says, kept while it fades out.
    shown: Option<Toast>,
    visible: bool,
    /// The window drew once: a toast there from the start shows without rising, as AppKit's does in a new window.
    drawn: bool,
    appear: Animated,
    fade: Animated,
    expansion: Animated,
    expand: Option<Task<()>>,
}

impl UpdateToastState {
    /// Whether the toast keeps its room above the dock: not while it fades out over it.
    pub(super) fn takes_room(&self) -> bool {
        self.visible
    }
}

/// The button's fill: its blue under a purple glow from its bottom edge, 37 % across, as the AppKit button's radial
/// `CAGradientLayer` draws it, at twice the size.
fn install_fill(width: f32, height: f32) -> std::sync::Arc<gpui::RenderImage> {
    thread_local! {
        static CACHE: std::cell::RefCell<Option<((u32, u32), std::sync::Arc<gpui::RenderImage>)>> = Default::default();
    }
    let (w, h) = ((width * 2.).round().max(1.) as u32, (height * 2.).round().max(1.) as u32);
    if let Some(image) =
        CACHE.with(|cache| cache.borrow().as_ref().filter(|(size, _)| *size == (w, h)).map(|c| c.1.clone()))
    {
        return image;
    }
    let base = [0.11, 0.153, 0.988];
    let glow = [0.5, 0.22, 0.94];
    let pixels = (0..h).flat_map(|y| {
        (0..w).map(move |x| {
            let dx = (x as f32 + 0.5 - 0.37 * w as f32) / (0.3 * w as f32);
            let dy = (h as f32 - (y as f32 + 0.5)) / h as f32;
            let alpha = (1. - (dx * dx + dy * dy).sqrt()).max(0.);
            let mix = |channel: usize| base[channel] * (1. - alpha) + glow[channel] * alpha;
            [mix(0), mix(1), mix(2), 1.]
        })
    });
    let image = crate::ui::space_theme::to_image(w, h, pixels);
    CACHE.with(|cache| *cache.borrow_mut() = Some(((w, h), image.clone())));
    image
}

impl BrowserWindow {
    /// The rail's toast: a button that does what the toast's own does.
    fn render_rail_update(
        &mut self,
        toast: &Toast,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        const ID: &str = "browser.update.install";
        let accent: gpui::Rgba = theme::accent_color().into();
        let style = ButtonStyle {
            foreground: gpui::white().into(),
            resting_background: Some(accent),
            pressed_foreground: Some(gpui::white().into()),
            ..ButtonStyle::sidebar_dock_action(theme)
        };
        let label = SharedString::from(format!("{}. {}", toast.title, toast.action));
        let tip =
            self.button_tooltip(ID, TooltipContent::new(toast.title.clone()).placed(self.rail_tip_placement()), cx);
        let button =
            chrome_button_hovered(ID, "arrow.down.to.line", style, PressEffect::Compress, true, theme, window, cx, tip)
                .child(tooltip::anchor(&self.tooltips.anchors, ID.into()))
                .role(Role::Button)
                .accessibility_id(ID)
                .aria_label(label)
                .on_click(|_, _, cx| crate::ui::updates::perform_toast_action(cx));
        div().flex().justify_center().w(theme::SIDEBAR_RAIL_ROW_WIDTH).pb(px(DOCK_GAP)).child(button).into_any_element()
    }

    /// The toast and the gap under it, `width` wide, above the dock; none without an update.
    pub(super) fn render_update_toast(
        &mut self,
        width: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let current = crate::ui::updates::toast(cx);
        let drawn = std::mem::replace(&mut self.update_toast.drawn, true);
        let state = &mut self.update_toast;
        match (current, state.visible) {
            (Some(toast), false) => {
                state.visible = true;
                state.shown = Some(toast);
                state.fade.jump(1.);
                state.expansion.jump(0.);
                state.appear.jump(if drawn { 0. } else { 1. });
                state.appear.set(1., APPEAR);
            }
            (Some(toast), true) => state.shown = Some(toast),
            (None, true) => {
                // The room goes at once and the pill fades where it was.
                state.visible = false;
                state.expand = None;
                state.expansion.jump(0.);
                state.fade.set(0., Curve::CAPTION);
            }
            (None, false) => {}
        }
        if !state.visible && !state.fade.is_running() {
            state.shown = None;
        }
        let toast = state.shown.clone()?;
        if state.appear.is_running() || state.fade.is_running() || state.expansion.is_running() {
            window.request_animation_frame();
        }
        if self.sidebar_rail() {
            return self.update_toast.visible.then(|| self.render_rail_update(&toast, theme, window, cx));
        }
        let state = &mut self.update_toast;
        let appear = state.appear.value();
        let expansion = state.expansion.value();
        let progress = expansion.clamp(0., 1.);
        let opacity = appear.clamp(0., 1.) * state.fade.value().clamp(0., 1.);
        let visible = state.visible;
        let height = COLLAPSED + (EXPANDED - COLLAPSED) * expansion;
        let foreground = if theme.dark { 1. } else { 0. };
        let gray = |level: f32, alpha: f32| gpui::Rgba { r: level, g: level, b: level, a: alpha };
        let inner = f32::from(width) - 16.;
        let automatic = prefs::flag(prefs::key::AUTOMATIC_UPDATES, true);
        let active = window.is_window_active();
        let checkbox = {
            let check = symbol("checkmark", 9., Weight::Bold);
            let accent: gpui::Rgba = theme::accent_color().into();
            div()
                .id("browser.update.automatic")
                .role(Role::CheckBox)
                .accessibility_id("browser.update.automatic")
                .aria_label(crate::ui::settings::strings::t("browser.settings.general.automatic_updates"))
                .aria_toggled(if automatic { gpui::Toggled::True } else { gpui::Toggled::False })
                .flex()
                .items_center()
                .gap(px(4.))
                .min_w_0()
                .child(
                    div()
                        .flex_none()
                        .size(px(12.))
                        .rounded(px(3.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .map(|check_box| match (automatic, active) {
                            (true, true) => check_box.bg(accent),
                            (true, false) => check_box.bg(gray(foreground * 0.5 + 0.25, 1.)),
                            _ => {
                                check_box.border_1().border_color(gray(foreground, 0.3)).bg(gray(1. - foreground, 0.2))
                            }
                        })
                        .when(automatic, |check_box| {
                            check_box.child(svg().path(check.path).w(check.size.width).h(check.size.height).text_color(
                                if active { gpui::white().into() } else { gray(1. - foreground * 0.15, 1.) },
                            ))
                        }),
                )
                .child(
                    controls::text(
                        ts("browser.settings.general.automatic_updates"),
                        12.,
                        FontWeight::NORMAL,
                        gray(foreground, 0.85),
                    )
                    .min_w_0()
                    .truncate(),
                )
                .on_click(move |_, _, cx| {
                    prefs::set_flag(prefs::key::AUTOMATIC_UPDATES, !automatic);
                    crate::ui::updates::set_automatic(!automatic, cx);
                    crate::ui::window::windows::redraw_all(cx);
                })
        };
        let install = div()
            .id("browser.update.install")
            .role(Role::Button)
            .accessibility_id("browser.update.install")
            .aria_label(SharedString::from(toast.action.clone()))
            .absolute()
            .left(px(8.))
            .top(px(56.5))
            .w(px(inner.max(0.)))
            .h(px(24.))
            .rounded(px(6.))
            .overflow_hidden()
            .child(img(install_fill(inner.max(1.), 24.)).absolute().left_0().top_0().size_full().rounded(px(6.)))
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top_0()
                    .size_full()
                    .rounded(px(6.))
                    .border_1()
                    .border_color(gray(1., 0.2))
                    .flex()
                    .justify_center()
                    // The title's 16 pt frame 4 pt down, drawn a point higher as the toast's own; the padding
                    // starts inside the 1 pt line.
                    .pt(px(2.))
                    .px(px(6.))
                    .child(
                        controls::text(toast.action.clone(), 12., FontWeight::MEDIUM, gpui::white())
                            .min_w_0()
                            .truncate(),
                    ),
            )
            .on_click(|_, _, cx| crate::ui::updates::perform_toast_action(cx));
        let card = div()
            .id("browser.update.toast")
            .role(Role::Group)
            .accessibility_id("browser.update.toast")
            .aria_label(SharedString::from(toast.title.clone()))
            .relative()
            .top(px(APPEAR_DISTANCE * (1. - appear)))
            .w(width)
            .h(px(height))
            .rounded(px(12.))
            .overflow_hidden()
            .opacity(opacity)
            .bg(gray(foreground + (1. - 2. * foreground) * progress, 0.1 + 0.9 * progress))
            .border_1()
            .border_color(gray(foreground, 0.24 - 0.15 * progress))
            .child(
                div()
                    .absolute()
                    .left(px(8.))
                    // The label's 16 pt frame at 4 pt: AppKit draws its line a point above GPUI's.
                    .top(px(3.))
                    .w(px(inner.max(0.)))
                    .h(px(16.))
                    .flex()
                    .justify_center()
                    .child(
                        controls::text(toast.title.clone(), 12., FontWeight::NORMAL, gray(foreground, 1.))
                            .min_w_0()
                            .truncate(),
                    ),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(COLLAPSED))
                    .w_full()
                    .h(px(1.))
                    .bg(gray(foreground, 0.11))
                    .opacity(progress),
            )
            .child(
                div()
                    .absolute()
                    .left_0()
                    .top(px(32.5))
                    .w_full()
                    .h(px(16.))
                    .px(px(8.))
                    .flex()
                    .justify_center()
                    .opacity(progress)
                    .child(checkbox),
            )
            .child(install.opacity(progress))
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| this.update_toast_hovered(*hovered, window, cx)));
        Some(if visible {
            div().flex_none().pb(px(DOCK_GAP)).child(card).into_any_element()
        } else {
            // Fading out where it was, over the dock that already took its room back.
            div().relative().h(px(0.)).child(div().absolute().left_0().top_0().child(card)).into_any_element()
        })
    }

    /// The pointer came over the pill: it opens after a moment while the app is active; leaving closes it.
    fn update_toast_hovered(&mut self, hovered: bool, window: &mut Window, cx: &mut Context<Self>) {
        let state = &mut self.update_toast;
        state.expand = None;
        if hovered && crate::agent::shows_hover(window) {
            state.expand = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(EXPAND_DELAY).await;
                this.update(cx, |this, cx| {
                    this.update_toast.expand = None;
                    this.update_toast.expansion.set(1., EXPAND);
                    cx.notify();
                })
                .ok();
            }));
        } else {
            state.expansion.set(0., COLLAPSE);
        }
        cx.notify();
    }
}
