//! The address of the link under the pointer, in a pill at the page's bottom leading corner, as the AppKit interface's
//! `BrowserLinkStatusView` shows it. The pill waits 0.45 s before it fades in over 0.2 s, so moving the pointer across
//! links shows nothing; once shown it follows from link to link at once, and it fades out over 0.1 s when the pointer
//! leaves the links, keeping the address it showed. While the pointer is near it, it sits at the page's bottom trailing
//! corner instead (the Rust core's `link_status`): the window asks the system where the pointer is, as the page has it.

use std::time::Duration;

use gpui::{AnyElement, Context, Pixels, SharedString, Task, Window, div, prelude::*, px};

use super::BrowserWindow;
use crate::{
    engine::PageId,
    ui::{
        motion::{Animated, Curve},
        theme,
    },
};

struct Pill {
    height: f32,
    inset: f32,
}

const PAGE: Pill = Pill { height: 22., inset: 6. };
const PANEL: Pill = Pill { height: 24., inset: 10.5 };
const FONT_SIZE: f32 = 11.;
/// The label's frame inside the pill, and the label's own 2 pt inset around its text.
const LABEL_INSET_X: f32 = 10.;
const LABEL_INSET_Y: f32 = 3.;
const TEXT_INSET: f32 = 2.;
/// The pill's width past its text's: the label's frame inset and its own insets on both sides.
const EXTRA_WIDTH: f32 = 24.;
const SHOW_DELAY: Duration = Duration::from_millis(450);

#[derive(Default)]
pub(in crate::ui) struct LinkStatus {
    /// The address shown, kept while the pill fades out.
    text: SharedString,
    wanted: bool,
    /// How opaque the pill is; `None` until it first shows, which it does at once.
    opacity: Option<Animated>,
    show: Option<Task<()>>,
    /// While it is wanted, the window looks where the pointer is.
    follow: Option<Task<()>>,
}

/// How often the window looks where the pointer is while the pill shows.
const FOLLOW_INTERVAL: Duration = Duration::from_millis(50);

/// The pointer in the window's points, as the system has it: over the page too, which keeps it from the window.
pub(in crate::ui) fn pointer_in(window: &Window) -> Option<gpui::Point<Pixels>> {
    // `openarc ui hover` moves the window's pointer and leaves the system's where it is.
    if crate::WINDOWLESS || crate::agent::points_in(window) {
        return Some(window.mouse_position());
    }
    // The window's own account of it on the Mac: its bounds count from its screen, the pointer from the first one.
    #[cfg(target_os = "macos")]
    {
        let view = crate::platform::native_view(window)?;
        // SAFETY: the view of a live window, on the main thread.
        let (x, y) = unsafe { openarc_native::commands::pointer_in_window(view) }?;
        Some(gpui::point(px(x as f32), px(y as f32)))
    }
    #[cfg(not(target_os = "macos"))]
    {
        #[cfg(target_os = "linux")]
        if crate::platform::is_wayland() {
            return Some(window.mouse_position());
        }
        let origin = window.bounds().origin;
        let scale = f64::from(window.scale_factor()).max(0.1);
        let (x, y) = openarc_native::overlay::pointer()?;
        Some(gpui::point(px((f64::from(x) / scale) as f32) - origin.x, px((f64::from(y) / scale) as f32) - origin.y))
    }
}

/// The address as the pill shows it: no scheme, no `www.`, no trailing slash.
pub(super) fn display_text(status: &str) -> String {
    let mut text = status;
    for scheme in ["https://", "http://"] {
        if let Some(rest) = text.strip_prefix(scheme) {
            text = rest;
        }
    }
    let text = text.strip_prefix("www.").unwrap_or(text);
    text.strip_suffix('/').unwrap_or(text).to_owned()
}

impl BrowserWindow {
    /// The engine says which link the shown page has under the pointer: an address, or nothing.
    pub(super) fn link_status_changed(&mut self, page: PageId, status: &str, cx: &mut Context<Self>) {
        if self.shown_page != Some(page) {
            return;
        }
        self.link_status.update(status, cx, |owner| &mut owner.link_status);
    }

    /// The address the pill shows or is about to, for the control file's `state`.
    pub(super) fn link_status_text(&self) -> Option<String> {
        self.link_status.wanted.then(|| self.link_status.text.to_string())
    }

    /// The pill over the page area starting at `left`, `width` wide.
    pub(super) fn render_link_status(&self, left: Pixels, width: Pixels, window: &mut Window) -> Option<AnyElement> {
        self.link_status.render(left, width, window.viewport_size().height - self.content_edge(), window, PAGE)
    }
}

impl LinkStatus {
    /// A delayed show belongs to the view that received the hover. Dropping its status cancels both tasks.
    pub(in crate::ui) fn update<T: 'static>(
        &mut self,
        status: &str,
        cx: &mut Context<T>,
        status_of: fn(&mut T) -> &mut Self,
    ) {
        if !status.is_empty() {
            self.text = display_text(status).into();
            cx.notify();
        }
        let wanted = !status.is_empty();
        if wanted == self.wanted {
            return;
        }
        self.wanted = wanted;
        self.show = None;
        // While wanted, the pill is drawn anew as the pointer moves, to keep away from it.
        self.follow = wanted.then(|| {
            cx.spawn(async move |this, cx| {
                loop {
                    cx.background_executor().timer(FOLLOW_INTERVAL).await;
                    if this.update(cx, |_, cx| cx.notify()).is_err() {
                        break;
                    }
                }
            })
        });
        if wanted {
            self.show = Some(cx.spawn(async move |this, cx| {
                cx.background_executor().timer(SHOW_DELAY).await;
                this.update(cx, |this, cx| {
                    let state = status_of(this);
                    state.show = None;
                    match &mut state.opacity {
                        Some(opacity) => opacity.set(1., Curve::LINK_STATUS),
                        None => state.opacity = Some(Animated::new(1.)),
                    }
                    cx.notify();
                })
                .ok();
            }));
        } else if let Some(opacity) = &mut self.opacity {
            opacity.set(0., Curve::HOVER);
        }
    }

    pub(in crate::ui) fn render_panel(
        &self,
        left: Pixels,
        width: Pixels,
        bottom: Pixels,
        window: &mut Window,
    ) -> Option<AnyElement> {
        self.render(left, width, bottom, window, PANEL)
    }

    fn render(
        &self,
        left: Pixels,
        width: Pixels,
        bottom: Pixels,
        window: &mut Window,
        Pill { height, inset }: Pill,
    ) -> Option<AnyElement> {
        let opacity = self.opacity.as_ref()?;
        let value = opacity.value();
        if opacity.is_running() {
            window.request_animation_frame();
        } else if value == 0. {
            return None;
        }
        let text = self.text.clone();
        let font = gpui::font(theme::ui_font_family());
        let run = gpui::TextRun {
            len: text.len(),
            font: font.clone(),
            color: gpui::white(),
            background_color: None,
            underline: None,
            strikethrough: None,
        };
        let text_width = f32::from(window.text_system().shape_line(text.clone(), px(FONT_SIZE), &[run], None).width);
        // The label's width is its text's, rounded up; its 2 pt insets lie within the pill's 24 pt.
        let label_width = text_width.ceil();
        let pill_width = (label_width + EXTRA_WIDTH).min(f32::from(width * 0.6).max(1.));
        let white = |alpha: f32| gpui::Rgba { r: 1., g: 1., b: 1., a: alpha };
        let trailing = pointer_in(window).is_some_and(|pointer| {
            openarc_core::link_status::on_trailing_side(
                openarc_core::link_status::CoreLinkStatusPlace {
                    page_left: f64::from(f32::from(left)),
                    page_right: f64::from(f32::from(left + width)),
                    page_bottom: f64::from(f32::from(bottom)),
                    width: f64::from(pill_width),
                    height: f64::from(height),
                    inset: f64::from(inset),
                },
                f64::from(f32::from(pointer.x)),
                f64::from(f32::from(pointer.y)),
            )
        });
        let x = if trailing { left + width - px(inset + pill_width) } else { left + px(inset) };
        Some(
            div()
                .absolute()
                .left(x)
                .top(bottom - px(height + inset))
                .w(px(pill_width))
                .h(px(height))
                .opacity(value)
                // The fill lies inside the line's middle, as AppKit strokes the filled path.
                .child(div().absolute().inset(px(0.5)).rounded(px(height / 2. - 0.5)).bg(gpui::Rgba {
                    r: 0.,
                    g: 0.,
                    b: 0.,
                    a: 0.85,
                }))
                .child(div().absolute().inset_0().rounded(px(height / 2.)).border_1().border_color(white(0.15)))
                .child(
                    div()
                        .absolute()
                        .left(px(LABEL_INSET_X + TEXT_INSET))
                        .right(px(LABEL_INSET_X + TEXT_INSET))
                        .top(px(LABEL_INSET_Y + (height - PAGE.height) / 2.))
                        .h(px((FONT_SIZE * 1.193).ceil()))
                        .font_family(theme::ui_font_family())
                        .text_size(px(FONT_SIZE))
                        .line_height(px((FONT_SIZE * 1.193).ceil()))
                        .text_color(gpui::white())
                        .whitespace_nowrap()
                        .overflow_hidden()
                        .text_ellipsis_middle()
                        .child(text),
                )
                .child(crate::platform::over_pages::marker_rounded(px(height / 2.)))
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::display_text;

    #[test]
    fn the_address_drops_its_scheme_www_and_trailing_slash() {
        assert_eq!(display_text("https://www.example.com/"), "example.com");
        assert_eq!(display_text("http://example.com/a/b?c=1"), "example.com/a/b?c=1");
        assert_eq!(display_text("mailto:someone@example.com"), "mailto:someone@example.com");
        assert_eq!(display_text("https://example.com/path/"), "example.com/path");
    }
}
