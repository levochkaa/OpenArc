//! The dark menu with large rows that rises from a chrome button, as the AppKit interface's `BrowserFloatingMenu`:
//! At least 210 pt wide on a black body with 12 pt corners and a tail on the button, rows of an icon, a title and the
//! shortcut's keys. It closes on a choice, a click elsewhere or Escape. On the Mac its window rises from 0.95 around
//! its tail over 0.1 s while fading in over 0.05 s, and shrinks back while fading out over 0.07 s
//! (`platform::menu_appear`, `menu_disappear`); elsewhere it fades in over 0.05 s and goes at once.

use gpui::{
    BoxShadow, Context, EventEmitter, FocusHandle, Focusable, FontWeight, KeyBinding, Pixels, Role, SharedString,
    Window, canvas, div, point, prelude::*, px, svg,
};

use crate::ui::{
    motion::{Animated, Curve},
    symbols::{Weight, symbol},
    theme,
};

gpui::actions!(floating_menu, [DismissFloatingMenu]);

const KEY_CONTEXT: &str = "FloatingMenu";

pub fn key_bindings() -> Vec<KeyBinding> {
    vec![KeyBinding::new("escape", DismissFloatingMenu, Some(KEY_CONTEXT))]
}

const MIN_WIDTH: f32 = 210.;
const ICON_SLOT: f32 = 40.;
const TRAILING: f32 = 8.;
pub const MARGIN: f32 = 6.;
const PADDING: f32 = 8.;
pub const TAIL: f32 = 6.;
const ROW: f32 = 40.;
const SEPARATOR: f32 = 17.;
const HIGHLIGHT: gpui::Rgba = gpui::Rgba { r: 0.271, g: 0.271, b: 0.271, a: 0.48 };

#[derive(Clone, Debug)]
pub enum FloatingMenuItem {
    Action { symbol: &'static str, title: &'static str, keys: Option<&'static str>, enabled: bool, id: &'static str },
    Separator,
}

#[derive(Clone, Debug, PartialEq)]
pub enum FloatingMenuEvent {
    Chosen(&'static str),
    Dismissed,
}

pub struct FloatingMenu {
    items: Vec<FloatingMenuItem>,
    /// Where the tail points, from the window's left.
    tail_x: f32,
    hovered: Option<usize>,
    shown: Animated,
    focus: FocusHandle,
}

impl EventEmitter<FloatingMenuEvent> for FloatingMenu {}

impl Focusable for FloatingMenu {
    fn focus_handle(&self, _: &gpui::App) -> FocusHandle {
        self.focus.clone()
    }
}

/// The menu window's size for these items: the body, its margin for the shadow and the tail.
pub fn size(items: &[FloatingMenuItem], window: &Window) -> gpui::Size<Pixels> {
    use super::settings::controls::text_width;
    let mut width = MIN_WIDTH;
    for item in items {
        let FloatingMenuItem::Action { title, keys, .. } = item else { continue };
        let title = text_width(title, 14., FontWeight::MEDIUM, window);
        let shortcut =
            keys.map(|keys| text_width(&super::shortcut_text::from_mac(keys), 13., FontWeight::MEDIUM, window));
        width = width.max(row_width(title.into(), shortcut.map(f32::from)));
    }
    let rows: f32 = items.iter().map(row_height).sum();
    gpui::size(px(width + MARGIN * 2.), px(PADDING + rows + PADDING + MARGIN * 2. + TAIL))
}

/// The point the menu scales around as it opens and closes, from its window's top left: 30 pt in from its trailing
/// edge, at its bottom, where its tail is (`BrowserFloatingMenu`'s anchor point).
pub fn scale_anchor(size: gpui::Size<Pixels>) -> gpui::Point<Pixels> {
    gpui::point(size.width - px(30.), size.height)
}

fn row_width(title: f32, shortcut: Option<f32>) -> f32 {
    let keys = shortcut.map_or(0., |width| 12. + width.ceil());
    PADDING * 2. + ICON_SLOT + title.ceil() + keys + TRAILING
}

fn row_height(item: &FloatingMenuItem) -> f32 {
    match item {
        FloatingMenuItem::Separator => SEPARATOR,
        FloatingMenuItem::Action { .. } => ROW,
    }
}

impl FloatingMenu {
    pub fn new(items: Vec<FloatingMenuItem>, tail_x: f32, cx: &mut Context<Self>) -> Self {
        // On the Mac the window itself fades and scales (`platform::menu_appear`).
        let mut shown = Animated::new(if cfg!(target_os = "macos") { 1. } else { 0. });
        shown.set(1., Curve::Bezier { duration: 0.05, x1: 0.215, y1: 0.61, x2: 0.355, y2: 1. });
        Self { items, tail_x, hovered: None, shown, focus: cx.focus_handle() }
    }

    fn dismiss(&mut self, _: &DismissFloatingMenu, _: &mut Window, cx: &mut Context<Self>) {
        cx.emit(FloatingMenuEvent::Dismissed);
    }
}

impl Render for FloatingMenu {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        if self.shown.is_running() {
            window.request_animation_frame();
        }
        let body_height = PADDING + self.items.iter().map(row_height).sum::<f32>() + PADDING;
        let width = (f32::from(window.viewport_size().width) - MARGIN * 2.).max(MIN_WIDTH);
        let tip = self.tail_x.clamp(MARGIN + 22., MARGIN + width - 22.);
        let mut rows = div().absolute().left(px(MARGIN + PADDING)).top(px(MARGIN + PADDING)).flex().flex_col();
        for (index, item) in self.items.iter().enumerate() {
            rows = rows.child(match item {
                FloatingMenuItem::Separator => div()
                    .flex_none()
                    .w(px(width - PADDING * 2.))
                    .h(px(SEPARATOR))
                    .child(
                        div()
                            .absolute()
                            .left(px(4.))
                            .top(px(8.))
                            .w(px(width - PADDING * 2. - 8.))
                            .h(px(1.))
                            .bg(HIGHLIGHT),
                    )
                    .relative()
                    .into_any_element(),
                FloatingMenuItem::Action { symbol: name, title, keys, enabled, id } => {
                    let alpha = if *enabled { 1. } else { 0.4 };
                    let icon = symbol(name, 15., Weight::Regular);
                    let chosen = *id;
                    let enabled = *enabled;
                    div()
                        .id(SharedString::from(*id))
                        .role(Role::MenuItem)
                        .accessibility_id(*id)
                        .aria_label(*title)
                        .flex_none()
                        .relative()
                        .w(px(width - PADDING * 2.))
                        .h(px(ROW))
                        .rounded(px(8.))
                        .when(enabled && self.hovered == Some(index), |row| row.bg(HIGHLIGHT))
                        // AppKit draws the symbol and the title centered on the row's middle at its own sizes,
                        // which leaves both half a point below where a centered box puts them.
                        .child(
                            div()
                                .absolute()
                                .left(px(0.))
                                .top(px(0.5))
                                .w(px(ICON_SLOT))
                                .h(px(ROW))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(
                                    svg()
                                        .path(icon.path)
                                        .w(icon.size.width)
                                        .h(icon.size.height)
                                        .text_color(gpui::hsla(0., 0., 1., alpha)),
                                ),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px(ICON_SLOT))
                                .top(px(0.5))
                                .h(px(ROW))
                                .flex()
                                .items_center()
                                .text_size(px(14.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(gpui::hsla(0., 0., 1., alpha))
                                .child(*title),
                        )
                        // Set flush right by the keys' own width, as AppKit draws them at the row's end less it: a
                        // box holding them would end on a whole point short of it.
                        .children(keys.map(|keys| {
                            div()
                                .absolute()
                                .left(px(0.))
                                .right(px(TRAILING))
                                .top(px(0.5))
                                .h(px(ROW))
                                .line_height(px(ROW))
                                .text_right()
                                .text_size(px(13.))
                                .font_weight(FontWeight::MEDIUM)
                                .text_color(gpui::hsla(0., 0., 1., 0.4 * alpha))
                                .child(crate::ui::shortcut_text::from_mac(keys))
                        }))
                        .on_hover(cx.listener(move |this, hovered: &bool, _, cx| {
                            if *hovered {
                                this.hovered = Some(index);
                            } else if this.hovered == Some(index) {
                                this.hovered = None;
                            }
                            cx.notify();
                        }))
                        .when(enabled, |row| {
                            row.on_click(cx.listener(move |_, _, _, cx| cx.emit(FloatingMenuEvent::Chosen(chosen))))
                        })
                        .into_any_element()
                }
            });
        }
        div()
            .id("browser.floating-menu")
            .role(Role::Menu)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus)
            .on_action(cx.listener(Self::dismiss))
            .relative()
            .size_full()
            .opacity(self.shown.value())
            .font_family(theme::ui_font_family())
            .child(
                div()
                    .absolute()
                    .left(px(MARGIN))
                    .top(px(MARGIN))
                    .w(px(width))
                    .h(px(body_height))
                    .rounded(px(12.))
                    .bg(gpui::black())
                    .shadow(vec![BoxShadow {
                        color: gpui::hsla(0., 0., 0., 0.2),
                        offset: point(px(0.), px(1.)),
                        blur_radius: px(3.),
                        spread_radius: px(0.),
                        inset: false,
                    }]),
            )
            .child(
                // The tail under the body, pointing at the button.
                canvas(
                    |_, _, _| {},
                    move |bounds: gpui::Bounds<Pixels>, _, window, _| {
                        let base = bounds.origin.y + px(MARGIN + body_height);
                        let mut path = gpui::PathBuilder::fill();
                        path.move_to(point(bounds.origin.x + px(tip - 8.), base - px(0.5)));
                        path.line_to(point(bounds.origin.x + px(tip), base + px(TAIL)));
                        path.line_to(point(bounds.origin.x + px(tip + 8.), base - px(0.5)));
                        path.close();
                        if let Ok(path) = path.build() {
                            window.paint_path(path, gpui::black());
                        }
                    },
                )
                .absolute()
                .size_full(),
            )
            .child(rows)
    }
}

#[test]
fn long_platform_shortcuts_leave_space_after_the_menu_title() {
    let width = row_width(70.4, Some(83.2));
    assert!(width > MIN_WIDTH);
    let title_end = PADDING + ICON_SLOT + 71.;
    let shortcut_start = width - PADDING - TRAILING - 84.;
    assert_eq!(shortcut_start - title_end, 12.);
    assert!(row_width(70.4, None) < MIN_WIDTH);
}
