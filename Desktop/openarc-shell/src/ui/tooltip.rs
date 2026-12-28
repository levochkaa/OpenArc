//! Tooltips, as the AppKit interface's `BrowserNativeTooltipPresenter` and `BrowserTooltipCoordinator` show them: a
//! bubble with a title, a caption and the shortcut's keys, below and right of what the pointer rests on, in a panel
//! of its own that takes no pointer. A button's shows after 0.43 s, a row's after 1.48 s; after a row's, the next
//! rows show none until the pointer has been away from rows for 0.3 s. It fades out as the pointer leaves (0.3 s).

use std::{cell::RefCell, collections::HashMap, rc::Rc, time::Duration};

use gpui::{
    AppContext as _, Bounds, Context, Font, FontWeight, IntoElement, Pixels, Point, Render, Role, SharedString, Task,
    TextRun, Window, WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowOptions, canvas, div, point,
    prelude::*, px, size,
};

use super::{
    motion::{Animated, Curve},
    theme::{self, Theme},
};

const BUTTON_DELAY: Duration = Duration::from_millis(430);
const ROW_DELAY: Duration = Duration::from_millis(1480);
const COOLDOWN: Duration = Duration::from_millis(300);

const TITLE_SIZE: f32 = 12.;
const CAPTION_SIZE: f32 = 11.;
const KEY_SIZE: f32 = 11.;
const CORNER: f32 = 14.;
const TOP_LEADING_CORNER: f32 = 3.;
const MARGIN: f32 = 32.5;
const BORDER: f32 = 1.;
const HORIZONTAL_PADDING: f32 = 10.;
const VERTICAL_PADDING: f32 = 6.5;
const CAPTION_VERTICAL_PADDING: f32 = 7.;
const CONTENT_SPACING: f32 = 6.;
const KEY_SPACING: f32 = 3.;
const KEY_HEIGHT: f32 = 19.;
const KEY_PADDING: f32 = 4.;
const KEY_FACE_HEIGHT: f32 = 15.5;
const KEY_FACE_INSET: f32 = 1.;
const ANCHOR_Y: f32 = 0.8125;
const VERTICAL_GAP: f32 = 3.5;
const VIEWPORT_PADDING: f32 = 8.;
const MAXIMUM_WIDTH: f32 = 360.;
/// The anchor's share of its width where a button's tooltip starts; a row's starts at its middle.
pub const BUTTON_ANCHOR_X: f32 = 0.8;
pub const ROW_ANCHOR_X: f32 = 0.49;

#[derive(Clone, Debug, PartialEq)]
pub struct TooltipContent {
    pub title: SharedString,
    pub caption: Option<SharedString>,
    /// The shortcut's keys, as AppKit's key caps show them (⌃, ⌥, ⇧, ⌘, then the key); Windows and Linux show their
    /// names (`shortcut_text::caps_from_mac`).
    pub keys: Vec<SharedString>,
    pub placement: Placement,
}

/// Where the bubble goes, as AppKit's `BrowserTooltipPlacement`.
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub enum Placement {
    /// Below and right of the anchor's middle, its top leading corner sharp.
    #[default]
    BelowLeading,
    /// A capsule centered above the anchor (the footer's dock).
    AboveCapsule,
    /// A capsule after the anchor's trailing edge (the Library button).
    TrailingCapsule,
}

impl TooltipContent {
    pub fn new(title: impl Into<SharedString>) -> Self {
        Self { title: title.into(), caption: None, keys: Vec::new(), placement: Placement::BelowLeading }
    }

    pub fn keys(mut self, keys: &[&str]) -> Self {
        self.keys = keys.iter().map(|key| SharedString::from(key.to_string())).collect();
        self
    }

    pub fn placed(mut self, placement: Placement) -> Self {
        self.placement = placement;
        self
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum TooltipTarget {
    Button,
    Row,
}

/// Where each element that has a tooltip lay in the window on the last frame, by its id.
pub type Anchors = Rc<RefCell<HashMap<SharedString, Bounds<Pixels>>>>;

/// Records the bounds of the element it fills under `id`, for its tooltip's place.
pub fn anchor(anchors: &Anchors, id: SharedString) -> impl IntoElement {
    let anchors = anchors.clone();
    canvas(move |bounds, _, _| anchors.borrow_mut().insert(id, bounds), |_, _, _, _| {}).absolute().size_full()
}

/// The window's tooltips: which one the pointer rests on, which one shows.
#[derive(Default)]
pub struct Tooltips {
    pub anchors: Anchors,
    hovered: Option<SharedString>,
    /// `hovered` is a button's.
    button_hovered: bool,
    shown: Option<(SharedString, WindowHandle<TooltipView>)>,
    has_shown_row: bool,
    activation: Option<Task<()>>,
    cooldown: Option<Task<()>>,
    /// The window is a popover's, which shows tooltips though its window keeps the keys (macOS).
    in_popover: bool,
}

impl Tooltips {
    /// The tooltips of a popover's window.
    pub fn in_popover() -> Self {
        Self { in_popover: true, ..Self::default() }
    }

    /// The id of the element with a tooltip the pointer rests on.
    pub fn hovered(&self) -> Option<String> {
        self.hovered.as_ref().map(ToString::to_string)
    }
}

/// A view that owns [`Tooltips`]; the timers come back to it.
pub trait HasTooltips: 'static + Sized {
    fn tooltips(&mut self) -> &mut Tooltips;
}

/// The pointer came onto or left an element with a tooltip.
pub fn hover<V: HasTooltips>(
    view: &mut V,
    id: SharedString,
    target: TooltipTarget,
    content: TooltipContent,
    hovered: bool,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    // A button stays hovered while the pointer is on it, as an AppKit tracking area keeps it, though something that
    // passes over it takes the pointer's hit for a moment (the downloads tray's rows coming in over the Library
    // button): its tooltip goes on waiting instead of starting over, and the row passing takes none of its own.
    let active = crate::agent::shows_hover(window) || view.tooltips().in_popover;
    if active
        && let Some(button) = view.tooltips().hovered.clone()
        && view.tooltips().button_hovered
        && view.tooltips().anchors.borrow().get(&button).is_some_and(|bounds| bounds.contains(&window.mouse_position()))
    {
        let waiting = view.tooltips().activation.is_some();
        // A pointer that jumps onto a button inside another one, as the address row's, tells the inner one first.
        let around = {
            let anchors = view.tooltips().anchors.borrow();
            matches!((anchors.get(&id), anchors.get(&button)), (Some(outer), Some(inner))
                if outer.contains(&inner.origin) && outer.contains(&inner.bottom_right()))
        };
        if (button == id && (!hovered || waiting))
            || (button != id && hovered && (target == TooltipTarget::Row || around))
        {
            return;
        }
    }
    // Only the key window shows tooltips, as only it tracks the pointer in AppKit, and its popover.
    if !hovered || !active {
        end(view, &id, cx);
        return;
    }
    let tooltips = view.tooltips();
    tooltips.hovered = Some(id.clone());
    tooltips.button_hovered = target == TooltipTarget::Button;
    if target == TooltipTarget::Button {
        tooltips.cooldown = None;
    }
    if tooltips.shown.as_ref().is_some_and(|(shown, _)| *shown == id) {
        return;
    }
    tooltips.activation = None;
    if target == TooltipTarget::Row && tooltips.has_shown_row {
        tooltips.cooldown = None;
        return;
    }
    let delay = if target == TooltipTarget::Row { ROW_DELAY } else { BUTTON_DELAY };
    tooltips.activation = Some(cx.spawn_in(window, async move |this, cx| {
        cx.background_executor().timer(delay).await;
        this.update_in(cx, |view, window, cx| {
            if view.tooltips().hovered.as_ref() != Some(&id) {
                return;
            }
            #[cfg(any(windows, target_os = "linux"))]
            if left_target(view.tooltips(), &id, window, cx) {
                end(view, &id, cx);
                return;
            }
            show(view, id.clone(), target, content, window, cx);
        })
        .ok();
        // A native page can take the pointer without the window hearing of another move: during the sidebar's
        // animation, or when the pointer jumps from the button onto the page. Only watch while this particular
        // bubble is on screen.
        #[cfg(any(windows, target_os = "linux"))]
        loop {
            cx.background_executor().timer(Duration::from_millis(80)).await;
            let visible = this.update_in(cx, |view, window, cx| {
                if !view.tooltips().shown.as_ref().is_some_and(|(shown, _)| *shown == id) {
                    return false;
                }
                if left_target(view.tooltips(), &id, window, cx) {
                    end(view, &id, cx);
                    return false;
                }
                true
            });
            if !visible.unwrap_or(false) {
                break;
            }
        }
    }));
}

#[cfg(any(windows, target_os = "linux"))]
fn left_target(tooltips: &Tooltips, id: &SharedString, window: &Window, _cx: &gpui::App) -> bool {
    // On Wayland the initial mouse position can still belong to the parent.
    // Check the surface at timer expiry and while the bubble is visible.
    #[cfg(target_os = "linux")]
    if super::wayland_popups() && (!window.is_window_hovered() || super::transient::has_popover(window, _cx)) {
        return true;
    }
    pointer_left(tooltips, id, super::window::link_status::pointer_in(window))
}

#[cfg(any(windows, target_os = "linux", test))]
fn pointer_left(tooltips: &Tooltips, id: &SharedString, pointer: Option<Point<Pixels>>) -> bool {
    pointer.is_some_and(|position| !tooltips.anchors.borrow().get(id).is_some_and(|anchor| anchor.contains(&position)))
}

fn end<V: HasTooltips>(view: &mut V, id: &SharedString, cx: &mut Context<V>) {
    let tooltips = view.tooltips();
    if tooltips.hovered.as_ref() != Some(id) {
        return;
    }
    tooltips.hovered = None;
    tooltips.activation = None;
    if let Some((_, handle)) = tooltips.shown.take() {
        fade_out(handle, cx);
    }
    // Rows show tooltips again once the pointer has been away from them a moment.
    tooltips.cooldown = Some(cx.spawn(async move |this, cx| {
        cx.background_executor().timer(COOLDOWN).await;
        this.update(cx, |view, _| view.tooltips().has_shown_row = false).ok();
    }));
}

/// Hides the tooltip at once, as a press does.
pub fn dismiss<V: HasTooltips>(view: &mut V, cx: &mut Context<V>) {
    let tooltips = view.tooltips();
    tooltips.activation = None;
    if let Some((_, handle)) = tooltips.shown.take() {
        fade_out(handle, cx);
    }
}

thread_local! {
    /// The tooltips on the screen, each with the window it belongs to.
    static SHOWN: RefCell<Vec<(gpui::WindowId, WindowHandle<TooltipView>)>> = const { RefCell::new(Vec::new()) };
}

/// A window closed: its tooltip goes with it. A tooltip is a window of its own, which stayed on the screen after the
/// window it belonged to and kept the app from quitting after its last window.
pub fn window_closed(closed: gpui::WindowId, cx: &mut gpui::App) {
    let orphans = SHOWN.with(|shown| {
        let mut shown = shown.borrow_mut();
        shown.retain(|(_, tooltip)| tooltip.window_id() != closed);
        let (orphans, kept): (Vec<_>, Vec<_>) = shown.drain(..).partition(|(owner, _)| *owner == closed);
        *shown = kept;
        orphans
    });
    for (_, tooltip) in orphans {
        tooltip.update(cx, |_, window, _| window.remove_window()).ok();
    }
}

/// How many tooltips are on the screen, for a check.
pub fn on_screen() -> usize {
    SHOWN.with(|shown| shown.borrow().len())
}

/// Whether the window is a tooltip's: one alone keeps no app running.
pub fn is_tooltip(window: gpui::AnyWindowHandle) -> bool {
    window.downcast::<TooltipView>().is_some()
}

fn fade_out<V: 'static>(handle: WindowHandle<TooltipView>, cx: &mut Context<V>) {
    handle
        .update(cx, |tooltip, _, cx| {
            tooltip.opacity.set(0., Curve::TOOLTIP_FADE);
            cx.notify();
        })
        .ok();
    cx.spawn(async move |_, cx| {
        cx.background_executor().timer(Duration::from_millis(320)).await;
        handle.update(cx, |_, window, _| window.remove_window()).ok();
    })
    .detach();
}

/// Flip the anchor and the sharp corner together before clamping the panel.
/// All coordinates are in screen space, including on a display left of the primary one.
fn below_x(anchor: Bounds<Pixels>, fraction: f32, width: Pixels, screen: Bounds<Pixels>) -> (Pixels, bool) {
    let padding = px(VIEWPORT_PADDING);
    let leading = anchor.left() + anchor.size.width * fraction;
    let trailing = anchor.left() + anchor.size.width * (1. - fraction) - width;
    if leading + width > screen.right() - padding && trailing >= screen.left() + padding {
        (trailing, true)
    } else {
        (leading, false)
    }
}

fn show<V: HasTooltips>(
    view: &mut V,
    id: SharedString,
    target: TooltipTarget,
    content: TooltipContent,
    window: &mut Window,
    cx: &mut Context<V>,
) {
    let Some(anchor) = view.tooltips().anchors.borrow().get(&id).copied() else { return };
    let theme = Theme::for_window(window);
    let bubble = measure(&content, window);
    // Below and right of the anchor's middle, kept on the screen.
    let x_fraction = if target == TooltipTarget::Row { ROW_ANCHOR_X } else { BUTTON_ANCHOR_X };
    let origin = crate::platform::popup_origin(window);
    let gap = px(VERTICAL_GAP);
    let mut top_left = origin
        + match content.placement {
            Placement::BelowLeading => {
                point(anchor.left() + anchor.size.width * x_fraction, anchor.top() + anchor.size.height * ANCHOR_Y)
            }
            Placement::AboveCapsule => point(anchor.center().x - bubble.width / 2., anchor.top() - gap - bubble.height),
            Placement::TrailingCapsule => point(anchor.right() + gap, anchor.center().y - bubble.height / 2.),
        };
    let mut mirrored = false;
    if let Some(display) = window.display(cx).filter(|_| !super::wayland_popups()) {
        let screen = display.visible_bounds();
        let padding = px(VIEWPORT_PADDING);
        if content.placement == Placement::BelowLeading {
            (top_left.x, mirrored) =
                below_x(Bounds::new(origin + anchor.origin, anchor.size), x_fraction, bubble.width, screen);
        }
        top_left.x = top_left
            .x
            .clamp(screen.left() + padding, (screen.right() - bubble.width - padding).max(screen.left() + padding));
        top_left.y = top_left
            .y
            .clamp(screen.top() + padding, (screen.bottom() - bubble.height - padding).max(screen.top() + padding));
    }
    let margin = px(MARGIN);
    let options = WindowOptions {
        // On the browser window's display: GPUI places a window on the main one otherwise.
        display_id: window.display(cx).map(|display| display.id()),
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(
            top_left - point(margin, margin),
            size(bubble.width + margin * 2., bubble.height + margin * 2.),
        ))),
        titlebar: None,
        kind: super::popup_kind(window, anchor.center(), top_left - origin - point(margin, margin), None),
        focus: false,
        // A window that appears under the pointer, even for a moment, takes the hover from the one below: the Mac's
        // opens hidden and shows once it takes no pointer (`ignore_mouse`), and Windows opens hidden until its frame
        // is stripped (`hide_window_frame` + `show_popup`) so no translucent system box flashes.
        show: !cfg!(any(target_os = "macos", target_os = "windows")),
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: WindowBackgroundAppearance::Transparent,
        ..WindowOptions::default()
    };
    // Over its window, at its level: covered where the window is.
    let parent = crate::platform::native_view(window).unwrap_or(std::ptr::null_mut());
    let opened = cx.open_window_sync(options, move |popup, cx| {
        #[cfg(target_os = "linux")]
        if crate::platform::is_wayland() {
            popup.set_input_region(Some(&[]));
        } else {
            let mut corners = [bubble.height / 2.; 4];
            if content.placement == Placement::BelowLeading {
                corners = [px(CORNER); 4];
                corners[usize::from(mirrored)] = px(TOP_LEADING_CORNER);
            }
            crate::platform::x11_shape::clip_popup(popup, Bounds::new(point(margin, margin), bubble), corners);
        }
        crate::platform::ignore_mouse(popup);
        crate::platform::attach_child_window(parent, popup);
        cx.new(|_| TooltipView { content, theme, bubble, mirrored, opacity: Animated::new(1.) })
    });
    if let Ok(handle) = opened {
        let owner = window.window_handle().window_id();
        SHOWN.with(|shown| shown.borrow_mut().push((owner, handle)));
        let tooltips = view.tooltips();
        if let Some((_, old)) = tooltips.shown.replace((id, handle)) {
            old.update(cx, |_, window, _| window.remove_window()).ok();
        }
        tooltips.has_shown_row |= target == TooltipTarget::Row;
    }
}

/// The bubble's size, with its border.
fn measure(content: &TooltipContent, window: &mut Window) -> gpui::Size<Pixels> {
    let width_of = |text: &SharedString, font_size: f32, weight: FontWeight, window: &mut Window| -> f32 {
        let font = Font { weight, ..gpui::font(theme::ui_font_family()) };
        let run = TextRun {
            len: text.len(),
            font,
            color: gpui::black(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        f32::from(window.text_system().shape_line(text.clone(), px(font_size), &[run], None).width)
    };
    let title = width_of(&content.title, TITLE_SIZE, FontWeight::MEDIUM, window);
    let caption =
        content.caption.as_ref().map_or(0., |caption| width_of(caption, CAPTION_SIZE, FontWeight::NORMAL, window));
    let keys: Vec<f32> = crate::ui::shortcut_text::caps_from_mac(&content.keys)
        .iter()
        .map(|key| (width_of(key, KEY_SIZE, FontWeight::MEDIUM, window).ceil() + KEY_PADDING * 2.).max(KEY_HEIGHT))
        .collect();
    let keys_width = keys.iter().sum::<f32>() + KEY_SPACING * keys.len().saturating_sub(1) as f32;
    let accessory = if keys.is_empty() { 0. } else { keys_width + CONTENT_SPACING };
    // A label's frame is 2 pt wider than its text on each side, as AppKit measures it.
    let text_width = ((title.max(caption) * 2.).ceil() / 2. + 4.)
        .min((MAXIMUM_WIDTH - BORDER - HORIZONTAL_PADDING * 2. - accessory + 4.).max(1.));
    let title_height = line_height(TITLE_SIZE);
    let caption_height = if content.caption.is_some() { line_height(CAPTION_SIZE) } else { 0. };
    let padding = if content.caption.is_some() { CAPTION_VERTICAL_PADDING } else { VERTICAL_PADDING };
    let bubble_height = (title_height + caption_height + padding * 2.).max(if keys.is_empty() {
        0.
    } else {
        KEY_HEIGHT + VERTICAL_PADDING * 2. - 4.
    });
    size(
        px((text_width - 4. + accessory + HORIZONTAL_PADDING * 2. + BORDER).min(MAXIMUM_WIDTH)),
        px(bubble_height + BORDER),
    )
}

/// The system font's line at `size`: its ascent, descent and leading, rounded up.
fn line_height(size: f32) -> f32 {
    (size * 1.193).ceil()
}

pub struct TooltipView {
    content: TooltipContent,
    theme: Theme,
    bubble: gpui::Size<Pixels>,
    mirrored: bool,
    opacity: Animated,
}

impl Render for TooltipView {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        if self.opacity.is_running() {
            window.request_animation_frame();
        }
        let theme = self.theme;
        let keys = crate::ui::shortcut_text::caps_from_mac(&self.content.keys).into_iter().map(|key| {
            // AppKit's key cap: the base, darkening to 10 % black at its foot, and the face over it a point in from
            // its top and sides, the key's text centered on the face. The padding sizes the cap around its text only.
            div()
                .flex_none()
                .relative()
                .min_w(px(KEY_HEIGHT))
                .h(px(KEY_HEIGHT))
                .px(px(KEY_PADDING))
                .rounded(px(4.))
                .bg(theme.tooltip_key_base)
                .child(div().absolute().inset_0().rounded(px(4.)).bg(gpui::linear_gradient(
                    180.,
                    gpui::linear_color_stop(gpui::hsla(0., 0., 0., 0.), 0.),
                    gpui::linear_color_stop(gpui::hsla(0., 0., 0., 0.1), 1.),
                )))
                .child(
                    div()
                        .absolute()
                        .left(px(KEY_FACE_INSET))
                        .right(px(KEY_FACE_INSET))
                        .top(px(KEY_FACE_INSET))
                        .h(px(KEY_FACE_HEIGHT))
                        .rounded(px(3.))
                        .bg(theme.tooltip_key_background),
                )
                .child(
                    div()
                        .relative()
                        .mt(px(KEY_FACE_INSET))
                        .h(px(KEY_FACE_HEIGHT))
                        .flex()
                        .items_center()
                        .justify_center()
                        .text_size(px(KEY_SIZE))
                        .font_weight(FontWeight::MEDIUM)
                        .text_color(theme.tooltip_key_text)
                        .child(key),
                )
        });
        let said = self.content.caption.clone().unwrap_or_else(|| self.content.keys.concat().into());
        div().size_full().opacity(self.opacity.value()).child(
            div()
                .id("browser.tooltip")
                .role(Role::Tooltip)
                .aria_label(self.content.title.clone())
                .when(!said.is_empty(), |bubble| bubble.aria_value(said))
                .absolute()
                .left(px(MARGIN))
                .top(px(MARGIN))
                .w(self.bubble.width)
                .h(self.bubble.height)
                .map(|bubble| match self.content.placement {
                    Placement::BelowLeading if self.mirrored => {
                        bubble.rounded(px(CORNER)).rounded_tr(px(TOP_LEADING_CORNER))
                    }
                    Placement::BelowLeading => bubble.rounded(px(CORNER)).rounded_tl(px(TOP_LEADING_CORNER)),
                    // A capsule: its corners are half its height.
                    _ => bubble.rounded(self.bubble.height / 2.),
                })
                .bg(theme.tooltip_background)
                .border(px(BORDER))
                .border_color(theme.tooltip_border)
                .shadow(vec![
                    gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.15),
                        offset: point(px(0.), px(2.5)),
                        blur_radius: px(10.),
                        spread_radius: px(0.),
                        inset: false,
                    },
                    gpui::BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.18),
                        offset: Point::default(),
                        blur_radius: px(2.5),
                        spread_radius: px(0.),
                        inset: false,
                    },
                ])
                .flex()
                .items_center()
                .gap(px(CONTENT_SPACING))
                // AppKit's border straddles the bubble's edge; GPUI's takes room inside it.
                .px(px(HORIZONTAL_PADDING - BORDER / 2.))
                .font_family(theme::ui_font_family())
                .child(
                    div()
                        .flex_1()
                        .min_w_0()
                        .flex()
                        .flex_col()
                        .child(
                            div()
                                .whitespace_nowrap()
                                .text_size(px(TITLE_SIZE))
                                .line_height(px(line_height(TITLE_SIZE)))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(theme.tooltip_text)
                                .child(self.content.title.clone()),
                        )
                        .children(self.content.caption.clone().map(|caption| {
                            div()
                                .text_size(px(CAPTION_SIZE))
                                .line_height(px(line_height(CAPTION_SIZE)))
                                .text_color(theme.tooltip_caption)
                                .child(caption)
                        })),
                )
                .child(div().flex().gap(px(KEY_SPACING)).children(keys)),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sidebar_tip_tracks_the_live_button_when_the_page_takes_the_pointer() {
        let tips = Tooltips::default();
        let id = SharedString::from("sidebar");
        let button = Bounds::new(point(px(8.), px(0.)), size(px(28.), px(28.)));
        tips.anchors.borrow_mut().insert(id.clone(), button);
        assert!(!pointer_left(&tips, &id, Some(button.center())));
        assert!(!pointer_left(&tips, &id, None));
        assert!(pointer_left(&tips, &id, Some(point(px(500.), px(420.)))));
        tips.anchors.borrow_mut().remove(&id);
        assert!(pointer_left(&tips, &id, Some(button.center())));
    }

    #[test]
    fn sharp_corner_tracks_buttons_and_rows_on_each_display() {
        for offset in [0., -1920., 1920.] {
            let rect = |x, w| Bounds::new(point(px(offset + x), px(0.)), size(px(w), px(28.)));
            let screen = rect(0., 1920.);
            for fraction in [BUTTON_ANCHOR_X, ROW_ANCHOR_X] {
                assert_eq!(
                    below_x(rect(8., 28.), fraction, px(142.), screen),
                    (px(offset + 8.) + px(28.) * fraction, false)
                );
                assert_eq!(
                    below_x(rect(1810., 28.), fraction, px(142.), screen),
                    (px(offset + 1810.) + px(28.) * (1. - fraction) - px(142.), true)
                );
            }
        }
    }

    #[test]
    fn keeps_leading_corner_when_exactly_fitting_or_neither_side_fits() {
        let rect = |x, w| Bounds::new(point(px(x), px(0.)), size(px(w), px(30.)));
        assert_eq!(below_x(rect(50., 20.), 0.5, px(32.), rect(0., 100.)), (px(60.), false));
        assert_eq!(below_x(rect(50., 20.), 0.5, px(90.), rect(0., 100.)), (px(60.), false));
    }
}
