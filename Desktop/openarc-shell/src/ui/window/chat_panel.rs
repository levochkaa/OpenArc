//! The window's chat panel (docs/chat.md), placed as the AppKit interface places it (`BrowserRootView
//! .refreshChatPanel`, `BrowserWindowChromeLayout.chatFrame`): on the window's edge across from the sidebar, with
//! the page and its bars resizing with the panel. A preview from the edge floats over the page until pressed.
//! It stays whichever tab shows; incognito windows have none. On the
//! Mac the panel itself is the AppKit interface's `BrowserChatPanelView`, from the Mac app the shell runs in
//! (`openarc_native::chat`); where the shell runs its own chats, GPUI draws it (`chat_view.rs`).

use gpui::{AnyElement, Context, Entity, Pixels, Window, div, prelude::*, px};
#[cfg(target_os = "macos")]
use gpui::{Focusable as _, NativeView};

use super::{
    BrowserWindow, ResizeHandle,
    chat_view::{ChatView, ChatViewEvent, HtmlPages},
};
use crate::ui::{
    motion::{Animated, Curve},
    theme::Theme,
};

const DEFAULT_WIDTH: f32 = 400.;
const MIN_WIDTH: f32 = 320.;
const MAX_WIDTH: f32 = 720.;
/// Between the panel and the page's frame (`sidebarOuterPadding`), and the handle's width on its inner edge.
const GAP: f32 = 8.;
/// How often the window looks where the pointer is while the preview shows: over the page the pointer is the
/// page's own window's on Windows and Linux, and the window hears nothing of it.
const FOLLOW_INTERVAL: std::time::Duration = std::time::Duration::from_millis(60);

/// Whether a pointer `distance` in from the panel's edge of the window, at `y` in a window `height` tall, has left
/// a preview `reach` wide (the panel, its inset and the strip beside it where its edge is taken to resize it): past
/// that strip, or as far outside the window.
fn preview_left(distance: Pixels, y: Pixels, reach: Pixels, height: Pixels) -> bool {
    let zone = super::HOVER_SIDEBAR_SAFE_ZONE;
    distance > reach || distance < -zone || y < -zone || y > height + zone
}

#[cfg(target_os = "macos")]
struct Hosted {
    panel: openarc_native::chat::Panel,
    container: openarc_native::PageContainer,
    view: NativeView,
    chrome: Option<HostedChrome>,
}

#[cfg(target_os = "macos")]
#[derive(PartialEq)]
struct HostedChrome {
    theme: Option<openarc_core::space_theme::CoreSpaceTheme>,
    blurred: bool,
    floating: bool,
    covering_page: bool,
    vertical_padding: f32,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
enum Presentation {
    #[default]
    Hidden,
    Preview,
    LeavingPreview,
    Pinned,
}

impl Presentation {
    fn visible(self) -> bool {
        matches!(self, Self::Preview | Self::Pinned)
    }

    fn floating(self) -> bool {
        matches!(self, Self::Preview | Self::LeavingPreview)
    }
}

pub(super) struct ChatPanel {
    #[cfg(target_os = "macos")]
    hosted: Option<Hosted>,
    /// The panel GPUI draws, where the shell runs its own chats.
    view: Option<Entity<ChatView>>,
    chat: Option<String>,
    presentation: Presentation,
    reveal: Option<gpui::Task<()>>,
    /// While the preview shows, the window looks where the pointer is and lets the preview go once it has left.
    follow: Option<gpui::Task<()>>,
    wait_for_edge_exit: bool,
    reserve: Animated,
    /// A preview needs its own background until the page has moved out from underneath.
    pinning_preview: bool,
    /// A check's preview (the control file's `chat-preview`) stays while the window is not the active one.
    held_for_check: bool,
    /// How far in the panel is, 0 to 1.
    progress: Animated,
    width: f32,
    /// The width when a drag of the inner edge started, and where.
    resize: Option<(f32, Pixels)>,
    handle: ResizeHandle,
    #[cfg(target_os = "macos")]
    events: Option<async_channel::Sender<openarc_native::chat::PanelEvent>>,
    #[cfg(target_os = "macos")]
    _listen: Option<gpui::Task<()>>,
}

impl Default for ChatPanel {
    fn default() -> Self {
        Self {
            #[cfg(target_os = "macos")]
            hosted: None,
            view: None,
            chat: None,
            presentation: Presentation::Hidden,
            reveal: None,
            follow: None,
            wait_for_edge_exit: false,
            reserve: Animated::new(0.),
            pinning_preview: false,
            held_for_check: false,
            progress: Animated::new(0.),
            width: DEFAULT_WIDTH,
            resize: None,
            handle: ResizeHandle::default(),
            #[cfg(target_os = "macos")]
            events: None,
            #[cfg(target_os = "macos")]
            _listen: None,
        }
    }
}

impl ChatPanel {
    fn present(&mut self, preview: bool) {
        self.reveal = None;
        self.follow = None;
        self.wait_for_edge_exit = false;
        self.held_for_check = false;
        self.pinning_preview = !preview && self.presentation == Presentation::Preview;
        self.presentation = if preview { Presentation::Preview } else { Presentation::Pinned };
        self.progress.set(1., if preview { Curve::FLOATING_SIDEBAR } else { Curve::SIDEBAR });
        self.reserve.set(if preview { 0. } else { 1. }, Curve::SIDEBAR);
    }

    fn overlay(&self) -> f32 {
        // The page starts reserving space earlier in the frame. A separate clock
        // can leave the preview gradient visible after the last resize frame.
        if self.presentation.floating() {
            1.
        } else if self.pinning_preview {
            1. - self.reserve.value().clamp(0., 1.)
        } else {
            0.
        }
    }

    fn resize_to(&mut self, pointer: Pixels, on_right: bool) {
        let Some((start_width, start_x)) = self.resize else { return };
        let moved = pointer - start_x;
        let proposed = px(start_width) + if on_right { -moved } else { moved };
        self.width = f32::from(self.handle.snap_width(proposed, px(DEFAULT_WIDTH))).clamp(MIN_WIDTH, MAX_WIDTH);
    }

    fn dismiss(&mut self) {
        self.resize = None;
        self.follow = None;
        self.held_for_check = false;
        self.handle = ResizeHandle::default();
        self.pinning_preview = false;
        let floating = self.presentation.floating();
        self.presentation = if floating { Presentation::LeavingPreview } else { Presentation::Hidden };
        self.progress.set(0., if floating { Curve::FLOATING_SIDEBAR } else { Curve::SIDEBAR });
        self.reserve.set(0., Curve::SIDEBAR);
    }
}

impl BrowserWindow {
    /// Whether this window has the chat: not an incognito one, and only where the app has it.
    pub(super) fn supports_chats(&self, cx: &mut Context<Self>) -> bool {
        !self.windows.incognito && crate::ui::chat::available(cx)
    }

    pub(super) fn chat_shown(&self) -> bool {
        self.chat_panel.presentation.visible()
    }

    pub(super) fn chat_pinned(&self) -> bool {
        self.chat_panel.presentation == Presentation::Pinned
    }

    /// How the panel shows (`hidden`, `preview` from the window's edge, `pinned` beside the page) and how wide it is,
    /// for a check.
    pub(super) fn chat_presentation(&self) -> (&'static str, f32) {
        let name = match self.chat_panel.presentation {
            Presentation::Hidden | Presentation::LeavingPreview => "hidden",
            Presentation::Preview => "preview",
            Presentation::Pinned => "pinned",
        };
        (name, self.chat_panel.width)
    }

    /// Where the panel's own Show or Hide Chat button is, where GPUI draws the panel and it shows.
    pub(super) fn chat_toggle_bounds(&self, cx: &gpui::App) -> Option<gpui::Bounds<Pixels>> {
        let view = self.chat_panel.view.as_ref().filter(|_| self.chat_shown())?;
        view.read(cx).toggle_bounds()
    }

    /// The engine made or closed a page: a page the chat showed is the panel's to place or let go.
    pub(super) fn chat_page_event(&mut self, page: crate::engine::PageId, closed: bool, cx: &mut Context<Self>) {
        if let Some(view) = &self.chat_panel.view {
            view.update(cx, |view, _| view.page_event(page, closed));
        }
    }

    /// The chat the panel shows.
    pub(super) fn chat_panel_chat(&self) -> Option<&str> {
        self.chat_panel.chat.as_deref()
    }

    /// How many pages the chat shows inline, where GPUI draws the panel.
    pub(super) fn chat_page_count(&self, cx: &gpui::App) -> usize {
        self.chat_panel.view.as_ref().map_or(0, |view| view.read(cx).page_count())
    }

    /// What the panel's message field holds, where GPUI draws the panel.
    pub(super) fn chat_field_text(&self, cx: &gpui::App) -> Option<String> {
        self.chat_panel.view.as_ref().map(|view| view.read(cx).field_text(cx))
    }

    /// Keep the toolbar in place while the chat floats over the page.
    pub(super) fn shows_chat_button(&self, cx: &gpui::App) -> bool {
        !self.chat_pinned()
            && crate::ui::settings::prefs::flag("browser.settings.chatButtonShown", false)
            && !self.windows.incognito
            && crate::ui::chat::is_available(cx)
    }

    pub(super) fn chat_reserve(&self) -> Pixels {
        let panel = &self.chat_panel;
        // The page already leaves its content inset on the chat side.
        (px(panel.width + GAP) - self.content_edge()) * panel.reserve.value().clamp(0., 1.)
    }

    /// Shows the chat's preview as the pointer resting on the window's edge does, for a check, or sends it away as
    /// the pointer leaving it does; false where the window has no chat to show.
    pub(super) fn preview_chat_for_check(&mut self, shown: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !shown {
            if self.chat_panel.presentation == Presentation::Preview {
                self.dismiss_chat(cx);
            }
            return true;
        }
        self.present_chat(false, None, true, window, cx);
        let shown = self.chat_panel.presentation == Presentation::Preview;
        self.chat_panel.held_for_check = shown;
        shown
    }

    fn dismiss_chat(&mut self, cx: &mut Context<Self>) {
        self.chat_panel.dismiss();
        crate::ui::app_menu::refresh(cx);
        cx.notify();
    }

    fn chat_edge(&self, on_right: bool, window_width: Pixels, cx: &mut Context<Self>) -> AnyElement {
        let width = crate::ui::theme::CONTENT_EDGE_INSET;
        div()
            .id("browser.chat-panel.reveal")
            .absolute()
            .left(if on_right { window_width - width } else { px(0.) })
            .top(px(0.))
            .bottom(px(0.))
            .w(width)
            .child(crate::ui::tooltip::anchor(&self.tooltips.anchors, "browser.chat-panel.reveal".into()))
            .on_hover(cx.listener(|this, entered: &bool, window, cx| {
                this.chat_panel.reveal = None;
                if !*entered {
                    this.chat_panel.wait_for_edge_exit = false;
                    return;
                }
                if this.chat_panel.wait_for_edge_exit || !window.is_window_active() {
                    return;
                }
                this.chat_panel.reveal = Some(cx.spawn_in(window, async move |this, cx| {
                    cx.background_executor().timer(super::HOVER_SIDEBAR_DELAY).await;
                    this.update_in(cx, |this, window, cx| {
                        if window.is_window_active() && !this.is_page_fullscreen() && this.shows_chat_button(cx) {
                            this.present_chat(false, None, true, window, cx);
                        }
                    })
                    .ok();
                }));
            }))
            .into_any_element()
    }

    /// The panel's view, made on first use, whose buttons come back to this window.
    fn chat_hosted(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if !crate::ui::chat::is_native(cx) {
            if self.chat_panel.view.is_none() {
                let view = cx.new(|cx| ChatView::new(window, cx));
                let pages = HtmlPages { engine: self.engine.clone(), reserve: super::reserve_shortcuts };
                view.update(cx, |view, _| view.set_html_pages(pages));
                cx.subscribe_in(&view, window, |this, _, event: &ChatViewEvent, window, cx| {
                    this.chat_view_event(event.clone(), window, cx)
                })
                .detach();
                self.chat_panel.view = Some(view);
            }
            return true;
        }
        self.native_chat_hosted(window, cx)
    }

    #[cfg(not(target_os = "macos"))]
    fn native_chat_hosted(&mut self, _: &mut Window, _: &mut Context<Self>) -> bool {
        false
    }

    /// The Mac app's panel view, made on first use.
    #[cfg(target_os = "macos")]
    fn native_chat_hosted(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        if self.chat_panel.hosted.is_some() {
            return true;
        }
        let events = match &self.chat_panel.events {
            Some(sender) => sender.clone(),
            None => {
                let (sender, receiver) = async_channel::unbounded();
                self.chat_panel._listen = Some(cx.spawn_in(window, async move |this, cx| {
                    while let Ok(event) = receiver.recv().await {
                        // In its own window, as `BrowserWindow::new`'s events.
                        if cx
                            .update(|window, cx| this.update(cx, |this, cx| this.chat_panel_event(event, window, cx)))
                            .flatten()
                            .is_err()
                        {
                            break;
                        }
                    }
                }));
                self.chat_panel.events = Some(sender.clone());
                sender
            }
        };
        let Some(panel) = openarc_native::chat::Panel::new(move |event| {
            events.try_send(event).ok();
        }) else {
            return false;
        };
        let container = openarc_native::PageContainer::new();
        // SAFETY: the panel's own view, which the container keeps, on the main thread.
        unsafe { container.embed(panel.view().as_ptr()) };
        // SAFETY: the container is a new view in no hierarchy; GPUI keeps it while the handle lives.
        let Ok(view) = (unsafe { NativeView::new(container.view(), window, cx) }) else { return false };
        self.chat_panel.hosted = Some(Hosted { panel, container, view, chrome: None });
        true
    }

    #[cfg(target_os = "macos")]
    fn chat_panel_event(
        &mut self,
        event: openarc_native::chat::PanelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::chat::PanelEvent;
        let event = match event {
            PanelEvent::Close => ChatViewEvent::Toggle,
            PanelEvent::NewChat => ChatViewEvent::NewChat,
            PanelEvent::Select(id) => ChatViewEvent::Select(id),
            PanelEvent::Delete(id) => ChatViewEvent::Delete(id),
            PanelEvent::OpenLink(url) => ChatViewEvent::OpenLink(url),
        };
        self.chat_view_event(event, window, cx);
    }

    fn chat_view_event(&mut self, event: ChatViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ChatViewEvent::Toggle => self.toggle_chat(window, cx),
            ChatViewEvent::NewChat => self.show_chat(true, None, window, cx),
            ChatViewEvent::Select(id) => {
                self.chat_panel.chat = Some(id);
                self.show_chat(false, None, window, cx);
            }
            ChatViewEvent::Delete(id) => {
                crate::ui::chat::delete(&id, cx);
                if self.chat_panel.chat.as_deref() == Some(id.as_str()) {
                    self.chat_panel.chat = Some(crate::ui::chat::new_chat(cx));
                    self.show_chat(false, None, window, cx);
                }
            }
            ChatViewEvent::OpenLink(url) => self.open_in_new_tab(&url, window, cx),
        }
    }

    /// View ▸ Show Chat (⌘B): shows the panel with the chat it had, or hides it, the page taking the keyboard.
    pub(super) fn toggle_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        log::debug!("toggling the chat panel: shown {}, incognito {}", self.chat_shown(), self.windows.incognito);
        if !self.supports_chats(cx) {
            return;
        }
        if self.chat_pinned() {
            let x = window.mouse_position().x;
            let distance =
                if crate::ui::settings::prefs::sidebar_on_right() { x } else { window.viewport_size().width - x };
            self.chat_panel.wait_for_edge_exit = distance <= crate::ui::theme::CONTENT_EDGE_INSET;
            self.dismiss_chat(cx);
            self.focus_page(window, cx);
        } else {
            self.show_chat(false, None, window, cx);
        }
    }

    /// Shows the panel and gives its message field the keyboard; a new chat replaces its chat unless nobody wrote in
    /// that one yet, and starts with `prompt` when given (`BrowserChromeModel.showChatPanel`).
    pub(super) fn show_chat(
        &mut self,
        new_chat: bool,
        prompt: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.present_chat(new_chat, prompt, false, window, cx);
    }

    fn present_chat(
        &mut self,
        new_chat: bool,
        prompt: Option<&str>,
        preview: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if !self.supports_chats(cx) || !self.chat_hosted(window, cx) {
            log::debug!("the chat panel cannot show in this window");
            return;
        }
        let unwritten = self.chat_panel.chat.as_deref().is_some_and(|chat| !crate::ui::chat::is_written(chat, cx));
        if self.chat_panel.chat.is_none() || new_chat && !unwritten {
            self.chat_panel.chat = Some(crate::ui::chat::new_chat(cx));
        }
        let Some(chat) = self.chat_panel.chat.clone() else { return };
        #[cfg(target_os = "macos")]
        if let Some(hosted) = &self.chat_panel.hosted {
            hosted.panel.show(&chat);
        }
        if let Some(view) = &self.chat_panel.view {
            view.update(cx, |view, cx| view.show(&chat, cx));
        }
        if let Some(prompt) = prompt.filter(|prompt| !prompt.trim().is_empty()) {
            crate::ui::chat::send(prompt, &chat, cx);
        }
        self.chat_panel.present(preview);
        crate::ui::app_menu::refresh(cx);
        if preview {
            self.follow_chat_preview(window, cx);
            cx.notify();
            return;
        }
        self.dismiss_command_bar(window, cx);
        // The message field takes the keyboard once the panel is in the window.
        #[cfg(target_os = "macos")]
        if let Some(hosted) = &self.chat_panel.hosted {
            window.focus(&hosted.view.focus_handle(cx), cx);
        }
        // The panel's view hands the keyboard to its first control as it takes it; the message field takes it after.
        // Without one (signed out, no agent) the page keeps it, as `BrowserChatPanelView.focus` leaves it there.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
            this.update_in(cx, |this, window, cx| {
                if !this.chat_pinned() {
                    return;
                }
                #[cfg(target_os = "macos")]
                let focused = this.chat_panel.hosted.as_ref().is_some_and(|hosted| hosted.panel.focus());
                #[cfg(not(target_os = "macos"))]
                let focused = false;
                let focused = focused
                    || this
                        .chat_panel
                        .view
                        .clone()
                        .is_some_and(|view| view.update(cx, |view, cx| view.focus(window, cx)));
                // A page's own window may hold the system's keyboard (Linux): it goes back to the window, whose
                // focus is the field's now.
                #[cfg(not(target_os = "macos"))]
                if focused {
                    for live in this.pages.values() {
                        live.surface.yield_focus();
                    }
                }
                if !focused {
                    this.focus_page(window, cx);
                }
            })
            .ok();
        })
        .detach();
        cx.notify();
    }

    /// Lets the preview go once the pointer has left it, wherever the pointer is: a move over the window reaches the
    /// preview's own watcher, but over a page on Windows and Linux, or outside the window, nothing does.
    fn follow_chat_preview(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.chat_panel.follow = Some(cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(FOLLOW_INTERVAL).await;
                let shown = this.update_in(cx, |this, window, cx| {
                    let panel = &this.chat_panel;
                    if panel.presentation != Presentation::Preview {
                        return false;
                    }
                    // A check's preview stays without the pointer, and a drag of its edge holds it.
                    if panel.held_for_check || panel.resize.is_some() {
                        return true;
                    }
                    let Some(pointer) = super::link_status::pointer_in(window) else { return true };
                    let size = window.viewport_size();
                    let on_right = !crate::ui::settings::prefs::sidebar_on_right();
                    let distance = if on_right { size.width - pointer.x } else { pointer.x };
                    let reach = px(panel.width) + super::HOVER_SIDEBAR_INSET + super::HOVER_SIDEBAR_SAFE_ZONE;
                    if preview_left(distance, pointer.y, reach, size.height) {
                        this.dismiss_chat(cx);
                        return false;
                    }
                    true
                });
                if !shown.unwrap_or(false) {
                    break;
                }
            }
        }));
    }

    fn end_chat_resize(&mut self, _: &gpui::MouseUpEvent, _: &mut Window, cx: &mut Context<Self>) {
        self.chat_panel.resize = None;
        cx.notify();
    }

    /// The panel and its inner edge's handle in a window `window_width` by `window_height`, `inset` from its edges,
    /// `away` past its place toward its own edge of the window.
    pub(super) fn render_chat_panel(
        &mut self,
        theme: &Theme,
        chrome: &Theme,
        space: Option<openarc_core::space_theme::CoreSpaceTheme>,
        away: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let window_width = window.viewport_size().width;
        let window_height = window.viewport_size().height;
        let on_right = !crate::ui::settings::prefs::sidebar_on_right();
        if self.chat_panel.presentation == Presentation::Preview
            && !self.chat_panel.held_for_check
            && (!self.shows_chat_button(cx) || !window.is_window_active())
        {
            self.dismiss_chat(cx);
        }
        let progress = self.chat_panel.progress.value();
        if self.chat_panel.progress.is_running() || self.chat_panel.reserve.is_running() {
            window.request_animation_frame();
        } else if !self.chat_shown() {
            return self.shows_chat_button(cx).then(|| self.chat_edge(on_right, window_width, cx));
        }
        let width = px(self.chat_panel.width);
        let floating = self.chat_panel.presentation.floating();
        let overlay = self.chat_panel.overlay();
        let inset = super::HOVER_SIDEBAR_INSET * overlay;
        let vertical_padding = self.content_edge();
        let watcher = (self.chat_panel.presentation == Presentation::Preview).then(|| {
            let view = cx.entity().downgrade();
            gpui::canvas(
                |_, _, _| {},
                move |_, _, window, _| {
                    let view = view.clone();
                    window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                        let distance = if on_right { window_width - event.position.x } else { event.position.x };
                        if phase == gpui::DispatchPhase::Capture
                            && distance > width + inset + super::HOVER_SIDEBAR_SAFE_ZONE
                        {
                            view.update(cx, |this, cx| {
                                // A drag of the preview's edge may run ahead of the frame that widens it.
                                if this.chat_panel.presentation == Presentation::Preview
                                    && this.chat_panel.resize.is_none()
                                {
                                    this.dismiss_chat(cx);
                                }
                            })
                            .ok();
                        }
                    });
                },
            )
            .absolute()
            .inset_0()
        });
        // Its place, and the window's edge it waits beyond while hidden.
        let shown_left = if on_right { window_width - inset - width } else { inset };
        let hidden_left = if on_right { window_width } else { -width };
        let left = hidden_left + (shown_left - hidden_left) * progress + if on_right { away } else { -away };
        let opacity = progress.clamp(0., 1.);
        let radius = if floating { super::FLOATING_SIDEBAR_RADIUS } else { crate::ui::theme::CONTENT_RADIUS };
        #[cfg(target_os = "macos")]
        let blurred = self.blurred_background(window, theme.dark);
        #[cfg(target_os = "macos")]
        let native = self.chat_panel.hosted.as_mut().map(|hosted| {
            let style = HostedChrome {
                theme: space,
                blurred,
                floating,
                covering_page: overlay > 0.,
                vertical_padding: vertical_padding.into(),
            };
            if hosted.chrome.as_ref() != Some(&style) {
                let stored = style.theme.clone().and_then(openarc_core::space_theme::stored).unwrap_or_default();
                hosted.panel.set_chrome(&stored, blurred, style.floating, style.covering_page, style.vertical_padding);
                hosted.chrome = Some(style);
            }
            // Move the native layer and its cutout in the same compositor transaction.
            // Updating the frame alone exposes a strip of window behind the moving toolbar.
            hosted.view.set_offset(gpui::point(left - shown_left, px(0.)), cx);
            hosted.view.set_corner_radii(gpui::Corners::all(radius), cx);
            // SAFETY: the container's own view, alive with the panel, on the main thread.
            // The native panel has a cutout in the GPU surface. Fading the pinned view
            // would expose that hole while the page is moving.
            let alpha = if floating { opacity } else { 1. };
            unsafe { openarc_native::set_view_alpha(hosted.container.view().as_ptr(), f64::from(alpha)) };
            hosted.view.clone().into_any_element()
        });
        #[cfg(not(target_os = "macos"))]
        let native: Option<AnyElement> = {
            let _ = space;
            None
        };
        let hosted = native.is_some();
        let content = match &self.chat_panel.view {
            Some(view) if native.is_none() => {
                view.update(cx, |view, _| view.set_chrome(*chrome, floating));
                div().size_full().py(vertical_padding).opacity(opacity).child(view.clone()).into_any_element()
            }
            _ => native?,
        };
        // The window's background under the panel until the page has moved out from under it, and the floating
        // panel's border.
        let frame_left = if hosted { shown_left } else { left };
        // The border fades in with the panel.
        let border = floating
            .then_some(gpui::Rgba { a: chrome.sidebar_overlay_border.a * opacity, ..chrome.sidebar_overlay_border });
        let height = (window_height - inset * 2.).max(px(0.));
        let frame = gpui::Bounds::new(gpui::point(frame_left, inset), gpui::size(width, height));
        let layers =
            (!hosted && overlay > 0.).then(|| self.floating_panel(theme, true, frame, radius, border, window, cx));
        let (backdrop, over) = match layers {
            Some(layers) => (Some(div().absolute().inset_0().opacity(opacity).child(layers.under)), layers.over),
            // Pages draw over the window elsewhere: while the panel slides over the page, the page gives way.
            None => (None, crate::platform::over_pages::marker_rounded(radius).into_any_element()),
        };
        // Docked, the handle is the gap between the panel and the page. Floating, it is the panel's own inner edge:
        // beside it lies the page, whose window takes the pointer on Windows and Linux.
        let handle_left = match (floating, on_right) {
            (false, true) => left - px(GAP),
            (false, false) => left + width,
            (true, true) => left,
            (true, false) => left + width - px(GAP),
        };
        let resizing = self.chat_panel.resize.is_some();
        let handle = self
            .chat_panel
            .handle
            .render("browser.chat-panel.resize", px(GAP / 2.), theme, resizing, |this| &mut this.chat_panel.handle, cx)
            .accessibility_id("browser.chat-panel.resize")
            .absolute()
            .left(handle_left)
            .top(inset)
            .w(px(GAP))
            .h(height)
            // Over the floating panel its press is the handle's alone: the panel under it would pin itself.
            .occlude()
            .child(crate::ui::tooltip::anchor(&self.tooltips.anchors, "browser.chat-panel.resize".into()))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    let panel = &mut this.chat_panel;
                    if event.click_count == 2 {
                        panel.width = DEFAULT_WIDTH;
                    } else {
                        panel.handle = ResizeHandle::default();
                        panel.resize = Some((panel.width, event.position.x));
                    }
                    cx.stop_propagation();
                    cx.notify();
                }),
            );
        let tracking = resizing.then(|| {
            // Keep the drag over the page even when the pointer leaves the snapped edge.
            div()
                .id("chat-resize")
                .absolute()
                .inset_0()
                .occlude()
                .cursor_col_resize()
                .on_mouse_move(cx.listener(move |this, event: &gpui::MouseMoveEvent, _, cx| {
                    this.chat_panel.resize_to(event.position.x, on_right);
                    cx.notify();
                }))
                .on_mouse_up(gpui::MouseButton::Left, cx.listener(Self::end_chat_resize))
                .on_mouse_up_out(gpui::MouseButton::Left, cx.listener(Self::end_chat_resize))
        });
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("browser.chat-panel.frame")
                        .absolute()
                        .left(frame_left)
                        .top(inset)
                        .w(width)
                        .h(height)
                        .overflow_hidden()
                        // What lies under the floating panel (the toolbar's own chat button) neither shows its
                        // tooltip nor takes the press meant for the panel's.
                        .occlude()
                        .children(backdrop)
                        .capture_any_mouse_down(cx.listener(move |this, event: &gpui::MouseDownEvent, window, cx| {
                            // The toggle emits its own action on mouse-up.
                            if this.chat_panel.presentation == Presentation::Preview
                                && event.button == gpui::MouseButton::Left
                                && !super::chat_view::toggle_hit(
                                    event.position.x - left,
                                    event.position.y - inset,
                                    width,
                                    vertical_padding,
                                )
                            {
                                this.dismiss_command_bar(window, cx);
                                this.chat_panel.present(false);
                                crate::ui::app_menu::refresh(cx);
                                cx.notify();
                            }
                        }))
                        .child(content)
                        .child(over),
                )
                // The preview's edge resizes it too, as the floating sidebar's does.
                .children(self.chat_shown().then_some(handle))
                .children(watcher)
                .children(tracking)
                .into_any_element(),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn either_edge_snaps_at_the_default_and_can_drag_past_it() {
        for on_right in [true, false] {
            let mut panel = ChatPanel { resize: Some((450., px(500.))), ..ChatPanel::default() };
            for (proposed, expected) in [
                (800., 720.),
                (415., 415.),
                (414., 400.),
                (400., 400.),
                (386., 400.),
                (385., 385.),
                (330., 330.),
                (200., 320.),
                (390., 400.),
                (425., 425.),
            ] {
                let delta = proposed - 450.;
                panel.resize_to(px(500. + if on_right { -delta } else { delta }), on_right);
                assert_eq!(panel.width, expected);
                assert_eq!(panel.handle.snapped, expected == DEFAULT_WIDTH);
            }
        }
    }

    #[test]
    fn dismissing_chat_ends_a_drag_and_clears_the_line() {
        let mut panel = ChatPanel::default();
        panel.present(false);
        panel.resize = Some((420., px(500.)));
        panel.resize_to(px(510.), true);
        panel.handle.highlighted = true;
        panel.dismiss();
        panel.present(false);
        panel.resize_to(px(400.), true);
        assert_eq!(panel.width, DEFAULT_WIDTH);
        assert!(!panel.handle.snapped);
        assert!(!panel.handle.highlighted);
        assert!(panel.resize.is_none());
    }

    #[test]
    fn a_preview_pins_without_sliding_out_and_leaves_without_a_border() {
        let mut panel = ChatPanel::default();
        panel.present(true);
        assert!(panel.presentation.floating());
        assert_eq!(panel.reserve.target(), 0.);
        assert_eq!(panel.overlay(), 1.);
        panel.present(false);
        assert_eq!(panel.presentation, Presentation::Pinned);
        assert_eq!(panel.progress.target(), 1.);
        assert_eq!(panel.reserve.target(), 1.);
        panel.dismiss();
        assert!(!panel.presentation.floating());
        assert!(!panel.presentation.visible());
        assert_eq!(panel.progress.target(), 0.);
        assert_eq!(panel.reserve.target(), 0.);
    }

    #[test]
    fn the_preview_background_tracks_the_page_until_it_is_docked() {
        let mut panel = ChatPanel::default();
        panel.present(true);
        panel.present(false);
        panel.reserve.jump(0.75);
        assert_eq!(panel.overlay(), 0.25);
        panel.reserve.jump(1.);
        assert_eq!(panel.overlay(), 0.);
        panel.dismiss();
        panel.reserve.jump(0.5);
        assert_eq!(panel.overlay(), 0.);
        panel.present(false);
        assert_eq!(panel.overlay(), 0.);
    }

    #[test]
    fn a_preview_goes_once_the_pointer_is_past_its_strip_or_as_far_outside_the_window() {
        let (reach, height) = (px(421.), px(800.));
        assert!(!preview_left(px(0.), px(400.), reach, height));
        assert!(!preview_left(px(421.), px(400.), reach, height), "The strip beside the edge still holds it");
        assert!(preview_left(px(422.), px(400.), reach, height));
        assert!(!preview_left(px(-10.), px(400.), reach, height), "A little past the window's own edge");
        assert!(preview_left(px(-17.), px(400.), reach, height));
        assert!(preview_left(px(200.), px(-17.), reach, height));
        assert!(preview_left(px(200.), px(817.), reach, height));
    }

    #[test]
    fn the_toggle_handles_its_own_click() {
        use super::super::chat_view::toggle_hit;
        for width in [MIN_WIDTH, DEFAULT_WIDTH, MAX_WIDTH].map(px) {
            for padding in [px(0.), crate::ui::theme::CONTENT_EDGE_INSET] {
                let x = width - px(20.);
                assert!(toggle_hit(x, padding + px(29.), width, padding));
                assert!(!toggle_hit(x, padding + px(1.), width, padding));
                assert!(!toggle_hit(x, padding + px(32.), width, padding));
                assert!(!toggle_hit(width - px(50.), padding + px(16.), width, padding));
            }
        }
    }

    #[test]
    fn only_a_departing_preview_keeps_its_border() {
        let mut panel = ChatPanel::default();
        panel.present(true);
        panel.dismiss();
        assert!(!panel.presentation.visible());
        assert!(panel.presentation.floating());
        panel.present(false);
        assert!(!panel.presentation.floating());
    }
}
