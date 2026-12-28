//! The strip along the window's top where the shell draws the window's own controls: on Windows, and on Linux where
//! the system draws no title bar (`ui/caption.rs`). At its left the app's button, whose menu holds the commands the Mac
//! has in its menu bar, and the sidebar toggle; then the sidebar's navigation buttons, which lie in the same line; the
//! page's title, or the OpenArc toolbar in its place; at its right Minimize, Maximize and Close, down to the page.
//! A toolbar in the page's color stays joined to the page, under the strip.

use std::{cell::RefCell, sync::Arc};

use gpui::{
    AnyElement, Context, InteractiveElement as _, MouseButton, Pixels, Role, SharedString, Window, WindowControlArea,
    div, point, prelude::*, px,
};

use super::{
    BrowserWindow, CloseWindow,
    window_drag::{self, BarPress},
};
use crate::ui::{
    app_menu,
    caption::{self, CaptionButton, Ink},
    chrome_button::{ButtonIcon, ButtonStyle, PressEffect, chrome_button_with_icon},
    settings::strings::t,
    symbols::Weight,
    theme::{self, Theme},
    tooltip::{self, TooltipContent},
};

const BUTTON: Pixels = theme::SIDEBAR_CHROME_BUTTON_SIZE;
/// The app's button from the window's left edge, and the toggle after it.
const MENU_X: Pixels = px(6.);
const TOGGLE_X: Pixels = px(40.);
/// Where the sidebar's navigation buttons may start.
pub(super) const TOGGLE_END: Pixels = px(74.);
/// Between the strip's buttons and the title or the toolbar.
const GAP: Pixels = px(8.);
const ICON_SIDE: f32 = 18.;
const TITLE_SIZE: Pixels = px(13.);
/// A title narrower than this says nothing.
const TITLE_MINIMUM: Pixels = px(40.);
/// How far a sidebar on the right starts above the strip's bottom: its header's buttons stand level with the page.
const RIGHT_SIDEBAR_RISE: Pixels = px(4.);
const MENU_ID: &str = "browser.window.menu";

thread_local! {
    /// The app's icon at the size the strip shows it, by its name and side in pixels.
    static ICON: RefCell<Option<(String, u32, Arc<gpui::Image>)>> = const { RefCell::new(None) };
}

fn app_icon(scale: f32) -> Option<Arc<gpui::Image>> {
    let name = crate::ui::settings::chosen_app_icon();
    let side = (ICON_SIDE * scale).round() as u32;
    if let Some(known) = ICON.with_borrow(|icon| {
        icon.as_ref().filter(|(known, size, _)| known == name && *size == side).map(|(_, _, image)| image.clone())
    }) {
        return Some(known);
    }
    // Scaled once and well: the graphics card would take single pixels of the large picture.
    let picture = image::load_from_memory(&crate::ui::assets::application_icon_png(256., 1.)?).ok()?;
    let picture = picture.resize_exact(side, side, image::imageops::FilterType::Lanczos3);
    let mut png = Vec::new();
    picture.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    let image = Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::PNG, png));
    ICON.set(Some((name.to_owned(), side, image.clone())));
    Some(image)
}

impl BrowserWindow {
    /// Takes note, for this frame, of whether the window draws its own title strip. In full screen the window has no
    /// title bar on any system.
    pub(super) fn track_strip(&mut self, page_fullscreen: bool, window: &Window, cx: &mut Context<Self>) {
        let strip = caption::drawn(window) && !page_fullscreen && !window.is_fullscreen();
        if self.windows.strip && !strip {
            // A button gone from under the pointer never tells that the pointer left it.
            tooltip::dismiss(self, cx);
        }
        self.windows.strip = strip;
    }

    pub(super) fn has_strip(&self) -> bool {
        self.windows.strip
    }

    /// What the strip, or the tabs along the top, take of the window's top.
    pub(super) fn strip_height(&self) -> Pixels {
        if self.windows.strip {
            caption::HEIGHT
        } else if self.tabs_on_top() {
            super::top_tabs::HEIGHT
        } else {
            px(0.)
        }
    }

    /// The top of what fills the window beside the sidebar: the page without bars, the chat, a side panel.
    pub(super) fn content_top(&self) -> Pixels {
        if self.strip_height() > px(0.) { self.strip_height() } else { self.content_edge() }
    }

    /// The OpenArc toolbar is the strip itself, in place of the title.
    pub(super) fn toolbar_in_strip(&self) -> bool {
        self.windows.strip && !self.tabs_on_top() && self.shows_site_toolbar() && !self.page_toolbar()
    }

    /// The docked sidebar's top: on the left its header lies in the strip, on the right under the window's buttons. A
    /// toolbar has the header's buttons, so then nothing of it is left to show there either.
    pub(super) fn sidebar_top(&self) -> Pixels {
        let below = self.windows.strip && self.sidebar_on_right && !self.shows_site_toolbar();
        if below { caption::HEIGHT - RIGHT_SIDEBAR_RISE } else { px(0.) }
    }

    /// The floating sidebar's top.
    pub(super) fn floating_top(&self) -> Pixels {
        if self.strip_height() > px(0.) { self.strip_height() } else { super::HOVER_SIDEBAR_INSET }
    }

    /// The sidebar's header lies in the strip, its buttons centered there.
    pub(super) fn header_in_strip(&self) -> bool {
        self.windows.strip
            && !self.tabs_on_top()
            && (!self.sidebar_on_right || self.shows_site_toolbar())
            && (self.sidebar_visible || self.sidebar_hidden.value() < 1.)
    }

    /// The strip holds the sidebar toggle: always for a sidebar on the left, and for one on the right while it is
    /// away or a toolbar shows; docked there without one, its own header has it.
    pub(super) fn toggle_in_strip(&self) -> bool {
        self.windows.strip && (!self.sidebar_on_right || !self.sidebar_docked() || self.shows_site_toolbar())
    }

    fn caption_buttons(window: &Window) -> impl Iterator<Item = CaptionButton> + use<> {
        // A Linux compositor says which of them it takes.
        let supported = window.window_controls();
        CaptionButton::ALL.into_iter().filter(move |button| match button {
            CaptionButton::Minimize => supported.minimize,
            CaptionButton::Maximize => supported.maximize,
            CaptionButton::Close => true,
        })
    }

    /// The strip's free part between its buttons, at least from `left`: its left edge and width.
    pub(super) fn strip_span(&self, left: Pixels, window: &Window) -> (Pixels, Pixels) {
        let on_right = self.sidebar_on_right;
        let toggle = self.toggle_in_strip();
        let leading = if toggle && !on_right { TOGGLE_X } else { MENU_X } + BUTTON + GAP;
        let trailing = caption::BUTTON_WIDTH * Self::caption_buttons(window).count() as f32
            + if toggle && on_right { BUTTON + GAP } else { px(0.) }
            + GAP;
        let leading = self.strip_navigation_end().map_or(leading, |end| leading.max(end + GAP));
        let left = left.max(leading);
        (left, (window.viewport_size().width - trailing - left).max(px(0.)))
    }

    /// The strip under the sidebar and the page's bars: what moves the window, and the title.
    pub(super) fn render_strip(
        &self,
        content_left: Pixels,
        sidebar_theme: &Theme,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if !self.windows.strip {
            return None;
        }
        let title: SharedString =
            self.session.shown_tab().map_or_else(|| self.title_without_tab(), |tab| tab.display_title()).into();
        let (left, width) = self.strip_span(content_left + px(4.), window);
        // The toolbar fades in over the title's place.
        let opacity = if self.tabs_on_top() {
            0.
        } else if self.page_toolbar() {
            1.
        } else {
            1. - self.toolbar_opacity()
        };
        let color = if window.is_window_active() {
            sidebar_theme.sidebar_row_text
        } else {
            sidebar_theme.sidebar_chrome_foreground
        };
        Some(
            div()
                .id("browser.window.strip")
                .absolute()
                .top(px(0.))
                .left(px(0.))
                .w_full()
                .h(caption::HEIGHT)
                .window_control_area(WindowControlArea::Drag)
                .child(window_drag::area(BarPress::DragOrDoubleClick))
                .when(cfg!(target_os = "linux"), |strip| {
                    strip.on_mouse_down(
                        MouseButton::Right,
                        cx.listener(|_, event: &gpui::MouseDownEvent, window, _| {
                            window.show_window_menu(event.position)
                        }),
                    )
                })
                .when(opacity > 0. && width >= TITLE_MINIMUM, |strip| {
                    strip.child(
                        div()
                            .absolute()
                            .left(left)
                            .w(width)
                            .h_full()
                            .flex()
                            .items_center()
                            .opacity(opacity)
                            .text_size(TITLE_SIZE)
                            .text_color(color)
                            .child(div().w_full().truncate().child(title)),
                    )
                })
                .into_any_element(),
        )
    }

    /// The strip's buttons, over everything that lies along it.
    pub(super) fn render_strip_buttons(
        &self,
        sidebar_theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Vec<AnyElement> {
        if !self.windows.strip {
            return Vec::new();
        }
        let y = (caption::HEIGHT - BUTTON) / 2.;
        let mut parts =
            vec![self.menu_button(sidebar_theme, window, cx).absolute().left(MENU_X).top(y).into_any_element()];
        let buttons: Vec<CaptionButton> = Self::caption_buttons(window).collect();
        let captions = caption::BUTTON_WIDTH * buttons.len() as f32;
        if self.toggle_in_strip() {
            let style =
                ButtonStyle { symbol_weight: Weight::Semibold, ..ButtonStyle::sidebar_navigation(sidebar_theme) };
            let toggle = self.sidebar_toggle(style, sidebar_theme, window, cx).absolute().top(y);
            parts.push(
                if self.sidebar_on_right { toggle.right(captions + GAP) } else { toggle.left(TOGGLE_X) }
                    .into_any_element(),
            );
        }
        let ink = Ink::of(sidebar_theme);
        let maximized = window.is_maximized();
        let buttons: Vec<AnyElement> = buttons
            .into_iter()
            .map(|kind| {
                let button = caption::button(
                    kind,
                    caption::HEIGHT,
                    ink,
                    |window, cx| window.dispatch_action(Box::new(CloseWindow), cx),
                    window,
                );
                // Windows shows its own: a tooltip, and its snap layouts over Maximize.
                if cfg!(target_os = "windows") {
                    return button.into_any_element();
                }
                let tip = self.button_tooltip(kind.id(), TooltipContent::new(kind.title(maximized)), cx);
                button.on_hover(tip).child(tooltip::anchor(&self.tooltips.anchors, kind.id().into())).into_any_element()
            })
            .collect();
        parts.push(div().absolute().top(px(0.)).right(px(0.)).flex().children(buttons).into_any_element());
        #[cfg(target_os = "linux")]
        parts.extend(resize_edges(window));
        parts
    }

    /// The app's icon as a chrome button; a press opens the menu under it.
    fn menu_button(&self, theme: &Theme, window: &mut Window, cx: &mut Context<Self>) -> gpui::Stateful<gpui::Div> {
        let title = t(MENU_ID);
        let mut style = ButtonStyle::sidebar_navigation(theme);
        if self.windows.menu_open {
            style.resting_background = Some(theme.sidebar_chrome_hover);
        }
        let icon = match app_icon(window.scale_factor()) {
            Some(icon) => gpui::img(icon).size(px(ICON_SIDE)).into_any_element(),
            None => div().into_any_element(),
        };
        let tip = self.button_tooltip(MENU_ID, TooltipContent::new(title.clone()), cx);
        chrome_button_with_icon(
            MENU_ID,
            ButtonIcon::Custom(icon),
            style,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
            tip,
        )
        .child(tooltip::anchor(&self.tooltips.anchors, MENU_ID.into()))
        .role(Role::Button)
        .accessibility_id(MENU_ID)
        .aria_label(title)
        // The page or the field with the keyboard keeps it: the menu's commands go to it.
        .on_mouse_down(MouseButton::Left, |_, window, _| window.prevent_default())
        .on_click(cx.listener(|this, _, window, cx| this.show_window_menu(window, cx)))
    }

    pub(super) fn show_window_menu(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        tooltip::dismiss(self, cx);
        let (items, actions) = app_menu::window_menu_items(&self.menu_state(window, cx), window, cx);
        self.windows.menu_open = true;
        cx.notify();
        cx.spawn_in(window, async move |this, cx| {
            let position = point(MENU_X, (caption::HEIGHT + BUTTON) / 2. + px(2.));
            let choice = anchor.show(cx, position, &items).await;
            this.update_in(cx, |this, window, cx| {
                this.windows.menu_open = false;
                cx.notify();
                if let Some(action) = choice.and_then(|index| actions.into_iter().nth(index)).flatten() {
                    window.dispatch_action(action, cx);
                }
            })
            .ok();
        })
        .detach();
    }
}

/// Without the system's frame the window's own edges resize it.
#[cfg(target_os = "linux")]
fn resize_edges(window: &Window) -> Vec<AnyElement> {
    use gpui::{CursorStyle, ResizeEdge};
    const EDGE: Pixels = px(4.);
    const CORNER: Pixels = px(10.);
    if window.is_maximized() {
        return Vec::new();
    }
    let edge = |id: &'static str, edge: ResizeEdge, cursor: CursorStyle| {
        div().id(id).absolute().occlude().cursor(cursor).on_mouse_down(MouseButton::Left, move |_, window, cx| {
            window.prevent_default();
            cx.stop_propagation();
            window.start_window_resize(edge);
        })
    };
    let (vertical, horizontal) = (CursorStyle::ResizeUpDown, CursorStyle::ResizeLeftRight);
    let (falling, rising) = (CursorStyle::ResizeUpLeftDownRight, CursorStyle::ResizeUpRightDownLeft);
    vec![
        edge("window-edge-top", ResizeEdge::Top, vertical).top_0().left(CORNER).right(CORNER).h(EDGE),
        edge("window-edge-bottom", ResizeEdge::Bottom, vertical).bottom_0().left(CORNER).right(CORNER).h(EDGE),
        edge("window-edge-left", ResizeEdge::Left, horizontal).left_0().top(CORNER).bottom(CORNER).w(EDGE),
        edge("window-edge-right", ResizeEdge::Right, horizontal).right_0().top(CORNER).bottom(CORNER).w(EDGE),
        edge("window-corner-top-left", ResizeEdge::TopLeft, falling).top_0().left_0().size(EDGE),
        edge("window-corner-top-right", ResizeEdge::TopRight, rising).top_0().right_0().size(EDGE),
        edge("window-corner-bottom-left", ResizeEdge::BottomLeft, rising).bottom_0().left_0().size(CORNER),
        edge("window-corner-bottom-right", ResizeEdge::BottomRight, falling).bottom_0().right_0().size(CORNER),
    ]
    .into_iter()
    .map(IntoElement::into_any_element)
    .collect()
}
