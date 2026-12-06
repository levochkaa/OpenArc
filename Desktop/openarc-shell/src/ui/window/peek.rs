//! Peek over the window (`ui/peek.rs` draws the card): a Shift-clicked link of the window's page opens in a card over
//! it. The page behind steps back and dims as the AppKit interface's does; GPUI cannot scale the engine's view, so
//! the window shows a picture the engine takes of the page in its place while the card is open, and the page itself
//! again once the card has gone.

use std::sync::Arc;

use gpui::{
    AnyElement, Bounds, Context, Pixels, RenderImage, Subscription, Window, WindowHandle, div, img, point, prelude::*,
    px, size,
};

use super::{BrowserWindow, windows};
use crate::ui::{
    motion::Animated,
    peek::{self, PageProfile, PeekEvent, PeekPanel, Placement},
    theme,
};

/// The window's Peek card and the picture of the page behind it.
pub(super) struct PeekState {
    panel: Option<WindowHandle<PeekPanel>>,
    panel_id: Option<gpui::EntityId>,
    /// The tab whose page the card covers: showing another closes the card.
    tab: Option<String>,
    picture: Option<Arc<RenderImage>>,
    /// 0 the page as it is, 1 stepped back and dimmed.
    back: Animated,
    /// A Shift-click waiting for the picture of the page.
    opening: bool,
    _events: Option<Subscription>,
}

impl Default for PeekState {
    fn default() -> Self {
        Self {
            panel: None,
            panel_id: None,
            tab: None,
            picture: None,
            back: Animated::new(0.),
            opening: false,
            _events: None,
        }
    }
}

impl BrowserWindow {
    /// A Shift-clicked link of the window's page opens in Peek; another Shift-click replaces the card's page.
    #[cfg_attr(not(target_os = "macos"), allow(dead_code))]
    pub(crate) fn open_peek(&mut self, url: String, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(panel) = self.peek.panel {
            panel.update(cx, |panel, _, cx| panel.load(url, cx)).ok();
            return;
        }
        let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        let page = self.pages.get(&tab).map(|live| live.page);
        self.present_peek(url, tab.clone(), window, cx);
        // The page behind steps back once the engine has its picture, taken at the page's own size; the card does not
        // wait for it.
        let Some(page) = page.filter(|_| self.peek.panel.is_some()) else { return };
        self.peek.opening = true;
        let width = self.split_area.map_or(1200., |area| f32::from(area.size.width)) * window.scale_factor();
        let (sender, receiver) = async_channel::bounded(1);
        self.engine.capture_preview(
            page,
            f64::from(width),
            Box::new(move |png| {
                sender.try_send(png).ok();
            }),
        );
        cx.spawn(async move |this, cx| {
            let png = receiver.recv().await.ok().flatten();
            this.update(cx, |this, cx| {
                this.peek.opening = false;
                if this.peek.panel.is_none() || this.peek.tab.as_deref() != Some(tab.as_str()) {
                    return;
                }
                this.peek.picture = png.as_deref().and_then(bgra_picture);
                // The page behind moves on the spring the card does not use.
                this.peek.back.set(1., peek::CARD_CLOSES);
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn present_peek(&mut self, url: String, tab: String, window: &mut Window, cx: &mut Context<Self>) {
        let Some(area) = self.split_area else { return };
        // The card's window covers the page's column of the window, top to bottom: the sidebar stays usable.
        let viewport = window.viewport_size();
        let origin = window.bounds().origin;
        let panel_bounds = Bounds::new(origin + point(area.origin.x, px(0.)), size(area.size.width, viewport.height));
        // Where the pointer is now, not where the click was: the card grows around it.
        #[cfg(target_os = "macos")]
        let pointer_y = px(openarc_native::pip::mouse_location().1 as f32) - origin.y;
        #[cfg(not(target_os = "macos"))]
        let pointer_y = window.mouse_position().y;
        let placement = Placement { area: Bounds::new(point(px(0.), area.origin.y), area.size), pointer_y };
        let profile = {
            let tab = self.session.tab(&tab);
            let directory =
                tab.filter(|tab| !tab.is_favorite()).and_then(|tab| self.session.space_profile(tab.space_id()));
            PageProfile { incognito: self.windows.incognito, path: crate::profiles::path(directory.as_deref()) }
        };
        let options = gpui::WindowOptions {
            window_bounds: Some(gpui::WindowBounds::Windowed(panel_bounds)),
            titlebar: None,
            kind: gpui::WindowKind::PopUp,
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: gpui::WindowBackgroundAppearance::Transparent,
            ..gpui::WindowOptions::default()
        };
        let engine = self.engine.clone();
        let (sender, receiver) = async_channel::unbounded();
        let parent = crate::platform::native_view(window);
        let opened = cx.open_window(options, move |popup, cx| {
            cx.new(|cx| PeekPanel::new(engine, url, profile, placement, receiver, popup, cx))
        });
        let Ok(handle) = opened else {
            self.peek.picture = None;
            return;
        };
        let Ok(panel) = handle.update(cx, |panel, popup, cx| {
            // A clear borderless window without the system's shadow: the card draws its own.
            #[cfg(target_os = "macos")]
            if let Some(view) = crate::platform::native_view(popup) {
                // SAFETY: the card's own live window, on the main thread.
                unsafe { openarc_native::pip::clear_window(view) };
                // The card takes the keyboard, without bringing the app forward.
                // SAFETY: as above.
                unsafe { openarc_native::pip::make_key_window(view) };
            }
            if let Some(parent) = parent {
                crate::platform::attach_child_window(parent, popup);
            }
            let focus = gpui::Focusable::focus_handle(panel, cx);
            popup.focus(&focus, cx);
            cx.entity()
        }) else {
            return;
        };
        let weak = panel.downgrade();
        windows::add_page_owner(
            panel.entity_id(),
            move |page, cx| weak.upgrade().is_some_and(|panel| panel.read(cx).owns_page(page)),
            sender,
            cx,
        );
        self.peek._events = Some(cx.subscribe_in(&panel, window, |this, _, event: &PeekEvent, window, cx| {
            this.peek_event(event.clone(), window, cx);
        }));
        self.peek.panel = Some(handle);
        self.peek.panel_id = Some(panel.entity_id());
        self.peek.tab = Some(tab);
        cx.notify();
    }

    fn peek_event(&mut self, event: PeekEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            PeekEvent::Closing => self.peek.back.set(0., peek::CARD_OPENS),
            PeekEvent::Closed => self.remove_peek(cx),
            PeekEvent::OpenInTab(url) => {
                self.dismiss_peek(cx);
                self.session.open_tab(&url);
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
            PeekEvent::OpenInSplit(url) => {
                let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
                self.dismiss_peek(cx);
                let opened = self.session.open_tab(&url);
                if let Some(shown) = shown {
                    self.session.open_in_split_at(
                        &opened,
                        &shown,
                        crate::session::SplitInsertion::After,
                        openarc_core::sync::model::CoreTabSplitOrientation::Horizontal,
                    );
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
            }
        }
        cx.notify();
    }

    /// The card leaves at once, its page with it, and the page behind comes back as it is.
    fn dismiss_peek(&mut self, cx: &mut Context<Self>) {
        if let Some(panel) = self.peek.panel {
            panel.update(cx, |panel, _, _| panel.close_page()).ok();
        }
        self.remove_peek(cx);
        self.peek.back.jump(0.);
        self.peek.picture = None;
    }

    fn remove_peek(&mut self, cx: &mut Context<Self>) {
        self.peek._events = None;
        self.peek.tab = None;
        if let Some(id) = self.peek.panel_id.take() {
            windows::remove_page_owner(id, cx);
        }
        if let Some(panel) = self.peek.panel.take() {
            cx.defer(move |cx| {
                panel.update(cx, |_, window, _| window.remove_window()).ok();
            });
        }
        cx.notify();
    }

    /// Each frame: the page behind keeps moving, its picture goes once it is back, and a card whose tab the window
    /// no longer shows goes with it.
    pub(super) fn track_peek(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.peek.back.is_running() {
            window.request_animation_frame();
        } else if self.peek.panel.is_none() && !self.peek.opening && self.peek.back.value() == 0. {
            self.peek.picture = None;
        }
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        if self.peek.panel.is_some() && self.peek.tab != shown {
            self.dismiss_peek(cx);
        }
    }

    /// The page behind the card: its picture, stepped back about its middle and faded over the window, while the
    /// card is open or closing.
    pub(super) fn peek_backdrop(&self, width: Pixels, height: Pixels) -> Option<AnyElement> {
        let picture = self.peek.picture.clone()?;
        let back = self.peek.back.value();
        let scale = 1. - (1. - peek::PAGE_SCALE) * back;
        let opacity = 1. - (1. - peek::PAGE_OPACITY) * back;
        Some(
            div()
                .size_full()
                .relative()
                .child(
                    img(picture)
                        .absolute()
                        .left(width * ((1. - scale) / 2.))
                        .top(height * ((1. - scale) / 2.))
                        .w(width * scale)
                        .h(height * scale)
                        .rounded(theme::CONTENT_RADIUS * scale)
                        .opacity(opacity),
                )
                .into_any_element(),
        )
    }
}

/// A PNG as GPUI's BGRA picture.
fn bgra_picture(png: &[u8]) -> Option<Arc<RenderImage>> {
    let mut image = image::load_from_memory(png).ok()?.into_rgba8();
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![image::Frame::new(image)])))
}
