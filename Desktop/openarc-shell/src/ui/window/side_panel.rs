//! A side panel faces the tabs, between the page and chat. The manifest may provide its
//! default URL, or the extension can set a tab-specific path and open it at runtime.
//! The inner gap resizes the panel. Double-clicking resets its width.

use std::sync::Arc;

use gpui::{AnyElement, Context, FontWeight, Pixels, RenderImage, SharedString, Window, div, prelude::*, px};

use super::{BrowserWindow, site_toolbar};
use crate::{
    engine::PageId,
    platform::PageSurface,
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button_hovered},
        motion::{Animated, Curve},
        theme::{self, Theme},
        tooltip::{self, TooltipContent},
    },
};

/// `BrowserChromeModel.defaultExtensionSidePanelWidth`, and the widths a drag keeps it between.
const WIDTH: f32 = 360.;
const MIN_WIDTH: f32 = 280.;
const MAX_WIDTH: f32 = 560.;
/// Between the page's frame and the panel (`sidebarOuterPadding`).
const GAP: f32 = 8.;
/// The OpenArc toolbar leaves a gap before the card. A page-style header sits inside it.
struct PanelHeader {
    top: Pixels,
    height: Pixels,
    page_top: Pixels,
    detached: bool,
}

impl PanelHeader {
    fn new(content_edge: Pixels, toolbar_top: Option<Pixels>) -> Self {
        if let Some(top) = toolbar_top {
            Self {
                top,
                height: site_toolbar::BAR_HEIGHT,
                page_top: top + site_toolbar::BAR_HEIGHT + site_toolbar::BAR_GAP,
                detached: true,
            }
        } else {
            Self {
                top: content_edge,
                height: site_toolbar::PAGE_BAR_HEIGHT,
                page_top: content_edge + site_toolbar::PAGE_BAR_HEIGHT,
                detached: false,
            }
        }
    }
}

pub(super) struct ExtensionSidePanel {
    extension_id: String,
    url: String,
    profile: String,
    owner: Option<PageId>,
    title: SharedString,
    icon: Option<Arc<RenderImage>>,
    surface: PageSurface,
    page: PageId,
    color: Option<u32>,
    sample: Option<(bool, gpui::Task<()>)>,
}

pub(super) struct SidePanels {
    extension: Option<ExtensionSidePanel>,
    /// The panel shows, or is leaving while this is false.
    open: bool,
    /// How far in it is, 0 to 1.
    shown: Animated,
    /// Its width, which the window keeps while it is open (`extensionSidePanelWidth`).
    width: f32,
    /// A drag of its edge: the width and the pointer's x where it started.
    resize: Option<(f32, Pixels)>,
    /// The edge's line shows: the pointer rested on it.
    edge_highlighted: bool,
    edge_task: Option<gpui::Task<()>>,
}

impl Default for SidePanels {
    fn default() -> Self {
        Self {
            extension: None,
            open: false,
            shown: Animated::default(),
            width: WIDTH,
            resize: None,
            edge_highlighted: false,
            edge_task: None,
        }
    }
}

impl BrowserWindow {
    fn panel_header(&self) -> PanelHeader {
        let beside_toolbar = self.shows_site_toolbar() && !self.page_toolbar() && !self.toolbar_in_strip();
        PanelHeader::new(self.content_top(), beside_toolbar.then(|| self.bars_top()))
    }

    pub(super) fn side_panel_reserve(&self) -> Pixels {
        let panels = &self.side_panels;
        px(panels.width + GAP) * panels.shown.value().clamp(0., 1.)
    }

    /// Whether an extension's side panel shows or is coming in.
    pub(super) fn side_panel_open(&self) -> bool {
        self.side_panels.extension.is_some() && self.side_panels.open
    }

    pub(super) fn request_extension_panel(
        &mut self,
        page: PageId,
        url: &str,
        open: bool,
        contextual: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(id) = super::extensions::extension_owner(url) else { return };
        let owner = contextual.then_some(page);
        if !open {
            if self.side_panels.extension.as_ref().is_some_and(|panel| panel.extension_id == id && panel.owner == owner)
            {
                self.close_extension_side_panel(cx);
            }
        } else if self.shown_page() == Some(page) && !self.windows.incognito {
            self.refresh_extensions(cx);
            self.open_extension_side_panel(id, Some(url), owner, window, cx);
        }
    }

    // A tab-specific URL can carry the tab ID. Never reuse it in a different tab or profile.
    pub(super) fn sync_extension_panel(&mut self, selected: Option<PageId>) {
        if self.side_panels.extension.as_ref().is_some_and(|panel| {
            panel.owner.is_some_and(|owner| Some(owner) != selected)
                || panel.profile != self.session.shown_page_profile()
        }) {
            self.close_side_panel_page();
        }
    }

    pub(super) fn open_extension_side_panel(
        &mut self,
        id: &str,
        requested: Option<&str>,
        owner: Option<PageId>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.windows.incognito {
            return;
        }
        let Some(extension) = self.extensions.iter().find(|extension| extension.id == id && extension.enabled).cloned()
        else {
            return;
        };
        let Some(url) = requested.or(extension.side_panel_url.as_deref()) else { return };
        let profile = self.session.shown_page_profile();
        if let Some(panel) = &self.side_panels.extension
            && panel.extension_id == id
            && panel.profile == profile
            && panel.url == url
            && panel.owner == owner
            && self.side_panels.open
        {
            // Repeated open requests must preserve the conversation and its draft.
            return;
        }
        self.close_side_panel_page();
        let Ok(surface) = PageSurface::new(window, cx, |_| {}) else { return };
        let height = window.viewport_size().height - self.content_edge() - self.panel_header().page_top;
        // SAFETY: the surface's handle is live while the surface is, which the panel keeps.
        let Some(page) = (unsafe {
            let width = self.side_panels.width as i32;
            let directory = crate::profiles::path(Some(&profile));
            if profile != crate::profiles::WINDOW_PROFILE && directory.is_none() {
                return;
            }
            self.engine.create_page_in_profile(
                surface.parent(),
                (width, f32::from(height).max(1.) as i32),
                url,
                false,
                directory.as_deref(),
            )
        }) else {
            return;
        };
        surface.set_page(page, self.engine.clone());
        surface.set_background(gpui::Hsla::from(Theme::for_window(window).content_background), cx);
        self.side_panels.extension = Some(ExtensionSidePanel {
            extension_id: extension.id,
            url: url.to_owned(),
            profile,
            owner,
            title: extension.name.into(),
            icon: extension.icon,
            surface,
            page,
            color: None,
            sample: None,
        });
        self.side_panels.open = true;
        self.side_panels.shown.set(1., Curve::SIDEBAR);
        cx.notify();
    }

    /// Keep the page alive until the closing slide finishes.
    pub(super) fn close_extension_side_panel(&mut self, cx: &mut Context<Self>) {
        if self.side_panels.extension.is_none() || !self.side_panels.open {
            return;
        }
        self.side_panels.open = false;
        self.side_panels.shown.set(0., Curve::SIDEBAR);
        cx.notify();
    }

    pub(super) fn close_side_panel_page(&mut self) {
        if let Some(panel) = self.side_panels.extension.take() {
            panel.surface.release();
            self.engine.close(panel.page);
        }
        self.side_panels.open = false;
        self.side_panels.shown.jump(0.);
    }

    /// The panel's page closed by itself: the panel goes at once.
    pub(super) fn side_panel_page_closed(&mut self, page: PageId) -> bool {
        if self.side_panels.extension.as_ref().is_none_or(|panel| panel.page != page) {
            return false;
        }
        self.side_panels.extension = None;
        self.side_panels.open = false;
        self.side_panels.shown.jump(0.);
        true
    }

    pub(super) fn extension_page(&self) -> Option<PageId> {
        self.side_panels.extension.as_ref().map(|panel| panel.page)
    }

    /// Sample at first paint and once after the extension has applied its theme. Dropping
    /// the panel cancels its task, so a late answer cannot recolor the next extension.
    pub(super) fn sample_panel_header(&mut self, dark: bool, cx: &mut Context<Self>) {
        let Some(panel) = self.side_panels.extension.as_mut() else { return };
        let page = panel.page;
        let sample = cx.spawn(async move |this, cx| {
            for delay in [0, 400] {
                if delay > 0 {
                    cx.background_executor().timer(std::time::Duration::from_millis(delay)).await;
                }
                let Ok(receiver) = this.update(cx, |this, _| this.page_top_color(page, false)) else { return };
                let Ok(Some(color)) = receiver.recv().await else { continue };
                this.update(cx, |this, cx| {
                    if let Some(panel) = &mut this.side_panels.extension
                        && panel.page == page
                        && panel.color != Some(color)
                    {
                        panel.color = Some(color);
                        cx.notify();
                    }
                })
                .ok();
            }
        });
        panel.sample = Some((dark, sample));
    }

    /// The panel and its handle sit across from the tabs, inside the chat panel.
    /// `corners`: the frame colors beside the panel at the top and bottom.
    pub(super) fn render_side_panel(
        &mut self,
        page_edge: Pixels,
        bottom: Pixels,
        corners: [gpui::Rgba; 2],
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        if self.side_panels.extension.is_none() {
            return None;
        }
        if self.side_panels.shown.is_running() {
            window.request_animation_frame();
        } else if !self.side_panels.open {
            self.close_side_panel_page();
            return None;
        }
        if self.side_panels.extension.as_ref()?.sample.as_ref().is_none_or(|(dark, _)| *dark != theme.dark) {
            self.sample_panel_header(theme.dark, cx);
        }
        let progress = self.side_panels.shown.value();
        let panel = self.side_panels.extension.as_ref()?;
        let width = self.side_panels.width;
        // The page already follows the slide, including when chat occupies the outer edge.
        let (left, edge_left) = panel_positions(page_edge, width, self.sidebar_on_right);
        let opacity = progress.clamp(0., 1.);
        panel.surface.set_alpha(opacity);
        let PanelHeader { top, height: header_height, page_top, detached } = self.panel_header();
        let height = (bottom - top).max(px(0.));
        let background = panel.color.map_or(theme.content_background, |color| gpui::rgb(color & 0xffffff));
        let header_theme;
        let header = match panel.color.filter(|_| !detached) {
            Some(color) => {
                header_theme = if color & 0x1000000 != 0 { Theme::dark() } else { Theme::light() };
                &header_theme
            }
            None => theme,
        };
        let icon = site_toolbar::extension_icon(panel.icon.clone(), header);
        let style = ButtonStyle::toolbar(header, !detached);
        let close_id = "browser.extension-panel.close";
        let close_title = crate::ui::settings::strings::t("browser.extensions.close_side_panel");
        let tip = self.button_tooltip(close_id, TooltipContent::new(close_title.clone()), cx);
        let close =
            chrome_button_hovered(close_id, "xmark", style, PressEffect::Compress, true, header, window, cx, tip)
                .child(tooltip::anchor(&self.tooltips.anchors, close_id.into()))
                .role(gpui::Role::Button)
                .accessibility_id(close_id)
                .aria_label(close_title)
                .on_click(cx.listener(|this, _, _, cx| this.close_extension_side_panel(cx)));
        let page_height = (bottom - page_top).max(px(0.));
        // The integrated header meets the page flush. A standalone page rounds all four corners.
        let radius = if detached { theme::CONTENT_RADIUS } else { px(0.) };
        panel.surface.set_corner_radii(
            gpui::Corners {
                top_left: radius,
                top_right: radius,
                bottom_left: theme::CONTENT_RADIUS,
                bottom_right: theme::CONTENT_RADIUS,
            },
            cx,
        );
        let edge = (progress >= 1.).then(|| self.render_side_panel_edge(edge_left, top, height, theme, cx));
        let panel = self.side_panels.extension.as_ref()?;
        Some(
            div()
                .id("browser.extension-panel")
                .accessibility_id("browser.extension-panel")
                .absolute()
                .left(left)
                .top(top)
                .w(px(width))
                .h(height)
                .opacity(opacity)
                .when(!detached, |card| card.bg(background).rounded(theme::CONTENT_RADIUS))
                .overflow_hidden()
                .child(
                    div()
                        .h(header_height)
                        .px(px(site_toolbar::padding(!detached)))
                        .flex()
                        .items_center()
                        .gap(px(site_toolbar::spacing(!detached)))
                        .child(
                            div()
                                .w(style.width())
                                .h(style.size)
                                .flex_none()
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w_0()
                                .text_size(site_toolbar::TITLE_SIZE)
                                .line_height(site_toolbar::TITLE_LINE_HEIGHT)
                                .when(!detached, |label| label.font_weight(FontWeight::MEDIUM))
                                .text_color(header.primary_text)
                                .truncate()
                                .child(panel.title.clone()),
                        )
                        .child(close.flex_none()),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(page_top - top)
                        .when(detached, |page| page.bg(background).rounded(theme::CONTENT_RADIUS))
                        .w(px(width))
                        .h(page_height)
                        .child(panel.surface.element())
                        // The Mac surface clips its own corners. Elsewhere paint the frame over the page.
                        .when(!cfg!(target_os = "macos"), |page| {
                            let top = if detached { corners[0] } else { gpui::transparent_black().into() };
                            page.child(super::rounded_corners([top, top, corners[1], corners[1]]))
                        }),
                )
                .into_any_element(),
        )
        .map(|panel| match edge {
            Some(edge) => div().absolute().inset_0().child(panel).child(edge).into_any_element(),
            None => panel,
        })
    }

    /// The panel's resize handle in the gap before it, from `left`, `top` and `height` tall, as AppKit's
    /// `extensionResize` (`BrowserNativeResizeHandle`, its direction reversed): a drag widens the panel toward the page
    /// between 280 and 560 pt, a double click gives it its default width, and its line shows once the pointer rested
    /// there 0.5 s or while it drags.
    fn render_side_panel_edge(
        &self,
        left: Pixels,
        top: Pixels,
        height: Pixels,
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let resizing = self.side_panels.resize.is_some();
        let highlighted = self.side_panels.edge_highlighted;
        let handle = div()
            .id("browser.extensions.resize")
            .role(gpui::Role::Splitter)
            .accessibility_id("browser.extensions.resize")
            .absolute()
            .left(left)
            .top(top)
            .w(px(GAP))
            .h(height)
            .cursor_col_resize()
            .when(highlighted || resizing, |edge| {
                edge.child(
                    div()
                        .absolute()
                        .left(px(GAP / 2. - 1.))
                        .top(theme::SIDEBAR_OUTER_PADDING)
                        .bottom(theme::SIDEBAR_OUTER_PADDING)
                        .w(px(2.))
                        .bg(if highlighted && !resizing { theme.resize_handle_hover } else { theme.resize_handle }),
                )
            })
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                if *hovered && crate::agent::shows_hover(window) {
                    this.side_panels.edge_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                        this.update(cx, |this, cx| {
                            if this.side_panels.resize.is_none() {
                                this.side_panels.edge_highlighted = true;
                                cx.notify();
                            }
                        })
                        .ok();
                    }));
                } else {
                    this.side_panels.edge_task = None;
                    this.side_panels.edge_highlighted = false;
                    cx.notify();
                }
            }))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        this.side_panels.width = WIDTH;
                    } else {
                        this.side_panels.resize = Some((this.side_panels.width, event.position.x));
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let browser = cx.entity().downgrade();
        // A held edge follows the pointer anywhere in the window.
        let tracking = resizing.then(|| {
            div()
                .absolute()
                .inset_0()
                .cursor_col_resize()
                .on_mouse_move(move |event: &gpui::MouseMoveEvent, _, cx| {
                    browser
                        .update(cx, |this, cx| {
                            let Some((start_width, start_x)) = this.side_panels.resize else { return };
                            let delta = event.position.x - start_x;
                            this.side_panels.width =
                                dragged_width(start_width, if this.sidebar_on_right { -delta } else { delta });
                            cx.notify();
                        })
                        .ok();
                })
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.side_panels.resize = None;
                        cx.notify();
                    }),
                )
        });
        div().absolute().inset_0().child(handle).children(tracking).into_any_element()
    }
}

fn panel_positions(page_edge: Pixels, width: f32, sidebar_on_right: bool) -> (Pixels, Pixels) {
    if sidebar_on_right { (page_edge - px(GAP + width), page_edge - px(GAP)) } else { (page_edge + px(GAP), page_edge) }
}

/// The panel's width once its edge, grabbed at `start`, moved `moved` (toward the page, which widens it).
fn dragged_width(start: f32, moved: Pixels) -> f32 {
    (start - f32::from(moved)).clamp(MIN_WIDTH, MAX_WIDTH)
}

#[cfg(test)]
mod tests {
    use super::{PanelHeader, dragged_width, panel_positions};
    use gpui::px;

    #[test]
    fn only_a_detached_header_leaves_a_gap_above_the_extension() {
        let above = PanelHeader::new(px(10.), Some(px(10.)));
        assert_eq!(above.page_top, px(44.));
        assert_eq!(above.page_top - above.top - above.height, px(6.));
        let inside = PanelHeader::new(px(10.), None);
        assert_eq!(inside.page_top, px(42.));
        assert_eq!(inside.page_top, inside.top + inside.height);
        let flush = PanelHeader::new(px(0.), Some(px(8.)));
        assert_eq!(flush.page_top, px(42.));
    }

    #[test]
    fn panel_is_between_the_page_and_outer_chat_on_either_side() {
        assert_eq!(panel_positions(px(700.), 360., false), (px(708.), px(700.)));
        assert_eq!(panel_positions(px(768.), 360., true), (px(400.), px(760.)));
    }

    #[test]
    fn a_drag_keeps_the_panel_between_its_widths() {
        assert_eq!(dragged_width(360., px(-100.)), 460.);
        assert_eq!(dragged_width(360., px(-400.)), 560.);
        assert_eq!(dragged_width(360., px(200.)), 280.);
    }
}
