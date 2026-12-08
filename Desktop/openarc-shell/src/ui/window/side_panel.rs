//! An extension's side panel (`chrome.sidePanel`), as the AppKit interface's `BrowserExtensionSidePanelNSView` shows
//! it on the window's side across the page from the sidebar's leading edge: 360 pt wide, 8 pt past the page's frame,
//! as tall as it; a 38 pt header with the extension's icon (16 pt, 10 pt in), its name in 12.5 pt semibold and a close
//! button (24 pt, 10 pt in), and the panel's page below, its bottom corners rounded with the page's. It opens when
//! the extension's toolbar action asks for it, or when an action with a panel ran by itself; it slides in from the
//! window's edge while fading in on the sidebar's curve (0.08 s), the page keeping its width until it lands, and
//! leaves the same way with the page widening at once. Its page closing (`window.close()`) closes it.
//!
//! The panel takes the side area the Mac app's chat panel shares: the page's trailing reserve here is the panel's,
//! and a chat panel takes its own beyond it on the window's edge (`BrowserWindowChromeLayout.extensionFrame`).

use std::sync::Arc;

use gpui::{AnyElement, Context, FontWeight, Pixels, RenderImage, SharedString, Window, div, img, prelude::*, px, svg};

use super::BrowserWindow;
use crate::{
    engine::PageId,
    platform::PageSurface,
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button},
        motion::{Animated, Curve},
        symbols::{Weight, symbol},
        theme::{self, Theme},
    },
};

/// `BrowserChromeModel.defaultExtensionSidePanelWidth`.
const WIDTH: f32 = 360.;
/// Between the page's frame and the panel (`sidebarOuterPadding`).
const GAP: f32 = 8.;
const HEADER_HEIGHT: f32 = 38.;
const HEADER_PADDING: f32 = 10.;
const ICON_SIZE: f32 = 16.;
const CLOSE_SIZE: f32 = 24.;

pub(super) struct ExtensionSidePanel {
    extension_id: String,
    title: SharedString,
    icon: Option<Arc<RenderImage>>,
    surface: PageSurface,
    page: PageId,
}

#[derive(Default)]
pub(super) struct SidePanels {
    extension: Option<ExtensionSidePanel>,
    /// The panel shows, or is leaving while this is false.
    open: bool,
    /// How far in it is, 0 to 1.
    shown: Animated,
}

impl BrowserWindow {
    /// The width the page's frame leaves for the side panel: the panel and its gap once it has landed; none while it
    /// slides in, as the AppKit page keeps the larger of its two sizes while the panel moves, or once it leaves.
    pub(super) fn side_panel_reserve(&self) -> Pixels {
        let panels = &self.side_panels;
        if panels.extension.is_some() && panels.open && !panels.shown.is_running() { px(WIDTH + GAP) } else { px(0.) }
    }

    /// Whether an extension's side panel shows or is coming in.
    pub(super) fn side_panel_open(&self) -> bool {
        self.side_panels.extension.is_some() && self.side_panels.open
    }

    /// Opens the extension's side panel, or shows its page again in the one open.
    pub(super) fn open_extension_side_panel(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(extension) = self.extensions.iter().find(|extension| extension.id == id && extension.enabled).cloned()
        else {
            return;
        };
        let Some(url) = extension.side_panel_url.clone() else { return };
        if let Some(panel) = &self.side_panels.extension
            && panel.extension_id == id
            && self.side_panels.open
        {
            self.engine.load(panel.page, &url);
            return;
        }
        self.close_side_panel_page();
        let Ok(surface) = PageSurface::new(window, cx, |_| {}) else { return };
        let height = window.viewport_size().height - self.page_top() - self.content_edge() - px(HEADER_HEIGHT);
        // SAFETY: the surface's handle is live while the surface is, which the panel keeps.
        let Some(page) = (unsafe {
            self.engine.create_page(surface.parent(), (WIDTH as i32, f32::from(height).max(1.) as i32), &url, false)
        }) else {
            return;
        };
        surface.set_page(page, self.engine.clone());
        surface.set_background(gpui::Hsla::from(Theme::for_window(window).content_background), cx);
        self.side_panels.extension = Some(ExtensionSidePanel {
            extension_id: extension.id,
            title: extension.name.into(),
            icon: extension.icon,
            surface,
            page,
        });
        self.side_panels.open = true;
        self.side_panels.shown.set(1., Curve::SIDEBAR);
        cx.notify();
    }

    /// The panel's close button: it slides out and its page closes once it has gone.
    pub(super) fn close_extension_side_panel(&mut self, cx: &mut Context<Self>) {
        if self.side_panels.extension.is_none() || !self.side_panels.open {
            return;
        }
        self.side_panels.open = false;
        self.side_panels.shown.set(0., Curve::SIDEBAR);
        cx.notify();
    }

    fn close_side_panel_page(&mut self) {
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

    /// The panel beside the page's frame, which ends at `page_right` in the window, from `top` to `bottom`;
    /// `corners`: what lies behind its bottom right and bottom left corners.
    pub(super) fn render_side_panel(
        &mut self,
        page_right: Pixels,
        top: Pixels,
        bottom: Pixels,
        corners: [gpui::Rgba; 2],
        rounded: bool,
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
            // Gone: its page closes with it.
            self.close_side_panel_page();
            return None;
        }
        let progress = self.side_panels.shown.value();
        let panel = self.side_panels.extension.as_ref()?;
        let window_width = window.viewport_size().width;
        // Its place at rest, the page's frame having made room (`page_right` is the frame's end as it lies now), and
        // the window's edge it slides from.
        let rest = page_right + self.side_panel_reserve() - px(WIDTH);
        let left = rest + (window_width - rest) * (1. - progress);
        let opacity = progress.clamp(0., 1.);
        panel.surface.set_alpha(opacity);
        let height = (bottom - top).max(px(0.));
        let icon = match &panel.icon {
            Some(image) => img(image.clone()).size(px(ICON_SIZE)).into_any_element(),
            None => {
                let symbol = symbol("puzzlepiece.extension", ICON_SIZE, Weight::Medium);
                svg()
                    .path(symbol.path)
                    .w(symbol.size.width)
                    .h(symbol.size.height)
                    .text_color(theme.primary_text)
                    .into_any_element()
            }
        };
        let close_style =
            ButtonStyle { pressed_background: None, pressed_foreground: None, ..ButtonStyle::sidebar_close(theme) };
        let close = chrome_button(
            "browser.extension-panel.close",
            "xmark",
            close_style,
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
        )
        .accessibility_id("browser.extension-panel.close")
        .aria_label("Close Side Panel")
        .on_click(cx.listener(|this, _, _, cx| this.close_extension_side_panel(cx)));
        let page_height = (height - px(HEADER_HEIGHT)).max(px(0.));
        Some(
            div()
                .id("browser.extension-panel")
                .accessibility_id("browser.extension-panel")
                .absolute()
                .left(left)
                .top(top)
                .w(px(WIDTH))
                .h(height)
                .opacity(opacity)
                .when(rounded, |panel| panel.rounded(theme::CONTENT_RADIUS))
                .overflow_hidden()
                .child(
                    div()
                        .absolute()
                        .left(px(HEADER_PADDING))
                        .top(px((HEADER_HEIGHT - ICON_SIZE) / 2.))
                        .size(px(ICON_SIZE))
                        .flex()
                        .items_center()
                        .justify_center()
                        .child(icon),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(HEADER_PADDING + ICON_SIZE + 8.))
                        .top(px((HEADER_HEIGHT - 16.) / 2.))
                        .w(px((WIDTH - HEADER_PADDING * 2. - CLOSE_SIZE - ICON_SIZE - 16.).max(0.)))
                        .h(px(16.))
                        .text_size(px(12.5))
                        .line_height(px(16.))
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_color(theme.primary_text)
                        .truncate()
                        .child(panel.title.clone()),
                )
                .child(
                    div()
                        .absolute()
                        .left(px(WIDTH - HEADER_PADDING - CLOSE_SIZE))
                        .top(px((HEADER_HEIGHT - CLOSE_SIZE) / 2.))
                        .child(close),
                )
                .child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(HEADER_HEIGHT))
                        .w(px(WIDTH))
                        .h(page_height)
                        .bg(theme.content_background)
                        .child(panel.surface.element())
                        .when(rounded, |page| {
                            page.child(div().absolute().inset_0().child(super::rounded_corners([
                                gpui::Rgba { a: 0., ..corners[0] },
                                gpui::Rgba { a: 0., ..corners[0] },
                                corners[0],
                                corners[1],
                            ])))
                        }),
                )
                .into_any_element(),
        )
    }
}
