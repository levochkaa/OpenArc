//! What a panel floating over the page lies on and is framed by: the sidebar floating out of the window's edge, the
//! sidebar on its way to being pinned, and the chat's preview from the other edge. Every such panel takes its layers
//! from [`BrowserWindow::floating_panel`] and adds only its content.
//!
//! GPUI clips what an element holds to the element's rectangle, never to its rounded corners: `.rounded()` with
//! `.overflow_hidden()` rounds the element's own fill and border and nothing inside it. A panel that fills itself
//! with a square child (a color, the Space's theme) therefore shows that child's corners outside its rounded border.
//! So a floating panel paints nothing square. It shows the window's own background, the one the docked sidebar
//! lies on, in layers that are each rounded themselves, and leaves what lies outside its corners as it was.
//!
//! - macOS: pages lie under GPUI's drawing, so the window's blurred material comes as a view of its own between the
//!   page and the panel, its corners rounded by the system.
//! - Windows, Linux: pages are windows over GPUI's drawing with a hole where the panel is
//!   ([`crate::platform::over_pages`]), so under the panel lies what the window painted for the page's frame. Where
//!   the window's background shows through (Mica, a compositor's blur) the panel erases that inside its corners
//!   ([`Window::erase`]); then comes the window's own fill as a rounded color, and the Space's theme laid out over
//!   the window as the window's root lays it. A picture cannot be rounded, so the theme leaves the corners' squares
//!   out and each takes the theme's color there instead, rounded.

use gpui::{AnyElement, Context, Pixels, Window, div, prelude::*};

use super::BrowserWindow;
use crate::ui::theme::Theme;

/// A floating panel's layers around its content.
pub(super) struct FloatingPanel {
    /// The window's background, under the panel's content.
    pub under: AnyElement,
    /// The panel's border, and its mark as a part drawn over the pages: the panel's last child.
    pub over: AnyElement,
}

/// What the window paints behind everything, under the Space's theme: nothing over a background that brings its own
/// tint (the Mac's material, Windows' Mica), a tint over the Linux compositors' plain blur, else its solid color.
pub(super) fn window_fill(theme: &Theme, blurred: bool) -> Option<gpui::Rgba> {
    match (blurred, cfg!(target_os = "linux")) {
        (false, _) => Some(theme.solid_background),
        (true, true) => Some(gpui::Rgba { a: 0.75, ..theme.solid_background }),
        (true, false) => None,
    }
}

impl BrowserWindow {
    /// The layers of a panel floating over the page at `bounds` in the window, its corners rounded by `radius`:
    /// [`FloatingPanel::under`] before the panel's content, [`FloatingPanel::over`] after it. The panel itself clips
    /// to its bounds (`overflow_hidden`) and paints no background. `border` is the color of its 1 pt border, none
    /// for a panel without one; `chat` tells the chat's panel from the sidebar, which may show at once.
    pub(super) fn floating_panel(
        &mut self,
        theme: &Theme,
        chat: bool,
        bounds: gpui::Bounds<Pixels>,
        radius: Pixels,
        border: Option<gpui::Rgba>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> FloatingPanel {
        let over = div()
            .absolute()
            .inset_0()
            .children(border.map(|color| div().absolute().inset_0().rounded(radius).border_1().border_color(color)))
            .child(crate::platform::over_pages::marker_rounded(radius))
            .into_any_element();
        FloatingPanel { under: self.floating_background(theme, chat, bounds, radius, window, cx), over }
    }

    /// The window's background under a floating panel on the Mac: its blurred material as a view over the page, as
    /// AppKit's floating sidebar takes the window's material (`BrowserChromeBackgroundNSView`), or its solid color,
    /// then the Space's theme.
    #[cfg(target_os = "macos")]
    fn floating_background(
        &mut self,
        theme: &Theme,
        chat: bool,
        _bounds: gpui::Bounds<Pixels>,
        _radius: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let mut shown = None;
        if self.blurred_background(window, theme.dark) {
            // Both edges can be visible while one panel slides away.
            let slot = if chat { &mut self.chat_material } else { &mut self.floating_material };
            if slot.is_none() {
                let material = openarc_native::MaterialView::new();
                // SAFETY: a new view in no hierarchy, which GPUI keeps while the handle lives.
                if let Ok(view) = unsafe { gpui::NativeView::new(material.view(), window, cx) } {
                    view.set_corner_radii(gpui::Corners::all(super::FLOATING_SIDEBAR_RADIUS), cx);
                    *slot = Some((material, view));
                }
            }
            if let Some((material, view)) = slot {
                material.set_dark(theme.dark);
                shown = Some(view.clone());
            }
        }
        let fill = div().absolute().inset_0();
        let fill = match shown {
            Some(view) => fill.child(view),
            None => fill.bg(theme.solid_background),
        };
        div().absolute().inset_0().child(fill).child(self.render_theme_background(theme, window)).into_any_element()
    }

    /// The window's background under a floating panel on Windows and Linux: what the window's root paints, painted
    /// again inside the panel's corners over what the page's frame left there.
    #[cfg(not(target_os = "macos"))]
    fn floating_background(
        &mut self,
        theme: &Theme,
        _chat: bool,
        bounds: gpui::Bounds<Pixels>,
        radius: Pixels,
        window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> AnyElement {
        let blurred = self.blurred_background(window, theme.dark);
        // The window's background shows through only where nothing is painted: what lies under the panel goes first.
        // An opaque window has nothing behind it, and its color covers what lies there.
        let clear = gpui::canvas(
            |_, _, _| {},
            move |bounds, _, window, _| {
                if blurred {
                    window.erase(bounds, gpui::Corners::all(radius));
                }
            },
        )
        .absolute()
        .inset_0();
        let fill = window_fill(theme, blurred).map(|color| div().absolute().inset_0().rounded(radius).bg(color));
        div()
            .absolute()
            .inset_0()
            .child(clear)
            .children(fill)
            .children(self.floating_theme(theme, bounds, radius, window))
            .into_any_element()
    }

    /// The Space's theme under a floating panel, as much of it as lies at the panel's place in the window: its
    /// picture in three bands that leave the corners' squares out, and in each of those the theme's color at that
    /// corner, rounded. None for a Space without a theme.
    #[cfg(not(target_os = "macos"))]
    fn floating_theme(
        &self,
        theme: &Theme,
        bounds: gpui::Bounds<Pixels>,
        radius: Pixels,
        window: &mut Window,
    ) -> Option<gpui::Div> {
        let zero = gpui::px(0.);
        let size = window.viewport_size();
        if self.theme_tints_at(theme, size, bounds.origin).is_empty() {
            return None;
        }
        let radius = radius.min(bounds.size.width / 2.).min(bounds.size.height / 2.).max(zero);
        // The theme as the window's root lays it out, seen through a part of the panel.
        let mut band = |left: Pixels, top: Pixels, width: Pixels, height: Pixels| {
            div().absolute().left(left).top(top).w(width).h(height).overflow_hidden().child(
                div()
                    .absolute()
                    .left(-(bounds.origin.x + left))
                    .top(-(bounds.origin.y + top))
                    .w(size.width)
                    .h(size.height)
                    .child(self.render_theme_background(theme, window)),
            )
        };
        let (width, height) = (bounds.size.width, bounds.size.height);
        let bands = [
            band(radius, zero, width - radius * 2., radius),
            band(zero, radius, width, height - radius * 2.),
            band(radius, height - radius, width - radius * 2., radius),
        ];
        // Top left, top right, bottom right, bottom left: each square's place, and how far its piece stands out of
        // it. GPUI rounds a quad by half its side at most, so the piece is twice the square, its one corner on the
        // panel's, and the square cuts the rest of it away.
        let corners = [
            (zero, zero, zero, zero),
            (width - radius, zero, -radius, zero),
            (width - radius, height - radius, -radius, -radius),
            (zero, height - radius, zero, -radius),
        ];
        let corners = corners.into_iter().map(|(left, top, piece_left, piece_top)| {
            let middle = bounds.origin + gpui::point(left + radius / 2., top + radius / 2.);
            let tints = self.theme_tints_at(theme, size, middle);
            div().absolute().left(left).top(top).size(radius).overflow_hidden().children(tints.into_iter().map(
                move |tint| div().absolute().left(piece_left).top(piece_top).size(radius * 2.).rounded(radius).bg(tint),
            ))
        });
        Some(div().absolute().inset_0().children(bands).children(corners))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_window_fills_itself_only_where_its_background_brings_no_tint() {
        let theme = Theme::dark();
        assert_eq!(window_fill(&theme, false), Some(theme.solid_background));
        let blurred = window_fill(&theme, true);
        if cfg!(target_os = "linux") {
            assert_eq!(blurred, Some(gpui::Rgba { a: 0.75, ..theme.solid_background }));
        } else {
            assert_eq!(blurred, None);
        }
    }
}
