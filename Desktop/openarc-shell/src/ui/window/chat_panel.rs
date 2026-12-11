//! The window's chat panel (docs/chat.md), placed as the AppKit interface places it (`BrowserRootView
//! .refreshChatPanel`, `BrowserWindowChromeLayout.chatFrame`): on the window's edge across from the sidebar, the
//! window's height inside its edge insets, 400 pt wide (320–720 by its inner edge), the page and its bars narrowing
//! beside it by its width and 8 pt once it has slid in from that edge, fading in on the sidebar's curve (0.08 s); it
//! leaves the same way, the page widening at once. It stays whichever tab shows; incognito windows have none. On the
//! Mac the panel itself is the AppKit interface's `BrowserChatPanelView`, from the Mac app the shell runs in
//! (`openarc_native::chat`); where the shell runs its own chats, GPUI draws it (`chat_view.rs`).

use gpui::{AnyElement, Context, Entity, Pixels, Window, div, prelude::*, px};
#[cfg(target_os = "macos")]
use gpui::{Focusable as _, NativeView};

use super::{
    BrowserWindow,
    chat_view::{ChatView, ChatViewEvent, HtmlPages},
};
use crate::ui::motion::{Animated, Curve};

const DEFAULT_WIDTH: f32 = 400.;
const MIN_WIDTH: f32 = 320.;
const MAX_WIDTH: f32 = 720.;
/// Between the panel and the page's frame (`sidebarOuterPadding`), and the handle's width on its inner edge.
const GAP: f32 = 8.;

#[cfg(target_os = "macos")]
struct Hosted {
    panel: openarc_native::chat::Panel,
    container: openarc_native::PageContainer,
    view: NativeView,
}

pub(super) struct ChatPanel {
    #[cfg(target_os = "macos")]
    hosted: Option<Hosted>,
    /// The panel GPUI draws, where the shell runs its own chats.
    view: Option<Entity<ChatView>>,
    chat: Option<String>,
    shown: bool,
    /// How far in the panel is, 0 to 1.
    progress: Animated,
    width: f32,
    /// The width when a drag of the inner edge started, and where.
    resize: Option<(f32, Pixels)>,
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
            shown: false,
            progress: Animated::new(0.),
            width: DEFAULT_WIDTH,
            resize: None,
            #[cfg(target_os = "macos")]
            events: None,
            #[cfg(target_os = "macos")]
            _listen: None,
        }
    }
}

impl BrowserWindow {
    /// Whether this window has the chat: not an incognito one, and only where the app has it.
    pub(super) fn supports_chats(&self, cx: &mut Context<Self>) -> bool {
        !self.windows.incognito && crate::ui::chat::available(cx)
    }

    pub(super) fn chat_shown(&self) -> bool {
        self.chat_panel.shown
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

    /// The Chat button, for a window with chats and a person who turned it on (`showsChatButton`).
    pub(super) fn shows_chat_button(&self, cx: &gpui::App) -> bool {
        crate::ui::settings::prefs::flag("browser.settings.chatButtonShown", false)
            && !self.windows.incognito
            && crate::ui::chat::is_available(cx)
    }

    /// The Chat button's look: its foreground the primary text's while the panel shows, as a selected
    /// `BrowserNativeChromeButton`.
    pub(super) fn chat_button_style(
        &self,
        style: crate::ui::chrome_button::ButtonStyle,
        theme: &crate::ui::theme::Theme,
    ) -> crate::ui::chrome_button::ButtonStyle {
        if self.chat_panel.shown {
            crate::ui::chrome_button::ButtonStyle { foreground: theme.primary_text, ..style }
        } else {
            style
        }
    }

    /// The width the page's frame leaves for the panel: its width and gap once it has slid in, as the AppKit page
    /// keeps its size while the panel moves over it (recorded: the page narrows as the panel lands); none from the
    /// moment it leaves.
    pub(super) fn chat_reserve(&self) -> Pixels {
        let panel = &self.chat_panel;
        if panel.shown && !panel.progress.is_running() { px(panel.width + GAP) } else { px(0.) }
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
        self.chat_panel.hosted = Some(Hosted { panel, container, view });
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
            PanelEvent::Close => ChatViewEvent::Close,
            PanelEvent::NewChat => ChatViewEvent::NewChat,
            PanelEvent::Select(id) => ChatViewEvent::Select(id),
            PanelEvent::Delete(id) => ChatViewEvent::Delete(id),
            PanelEvent::OpenLink(url) => ChatViewEvent::OpenLink(url),
        };
        self.chat_view_event(event, window, cx);
    }

    fn chat_view_event(&mut self, event: ChatViewEvent, window: &mut Window, cx: &mut Context<Self>) {
        match event {
            ChatViewEvent::Close => self.toggle_chat(window, cx),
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
        log::debug!("toggling the chat panel: shown {}, incognito {}", self.chat_panel.shown, self.windows.incognito);
        if !self.supports_chats(cx) {
            return;
        }
        if self.chat_panel.shown {
            self.chat_panel.shown = false;
            self.chat_panel.progress.set(0., Curve::SIDEBAR);
            self.focus_page(window, cx);
            crate::ui::app_menu::refresh(cx);
            cx.notify();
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
        if !self.chat_panel.shown {
            self.chat_panel.shown = true;
            self.chat_panel.progress.set(1., Curve::SIDEBAR);
            crate::ui::app_menu::refresh(cx);
        }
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

    /// The panel and its inner edge's handle in a window `window_width` by `window_height`, `inset` from its edges.
    pub(super) fn render_chat_panel(
        &mut self,
        window_width: Pixels,
        window_height: Pixels,
        inset: Pixels,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        let progress = self.chat_panel.progress.value();
        if self.chat_panel.progress.is_running() {
            window.request_animation_frame();
        } else if !self.chat_panel.shown {
            return None;
        }
        let width = px(self.chat_panel.width);
        let on_right = !crate::ui::settings::prefs::sidebar_on_right();
        // Its place, and the window's edge it waits beyond while hidden.
        let shown_left = if on_right { window_width - inset - width } else { inset };
        let hidden_left = if on_right { window_width } else { -width };
        let left = hidden_left + (shown_left - hidden_left) * progress;
        let opacity = progress.clamp(0., 1.);
        #[cfg(target_os = "macos")]
        let native = self.chat_panel.hosted.as_ref().map(|hosted| {
            // SAFETY: the container's own view, alive with the panel, on the main thread.
            unsafe { openarc_native::set_view_alpha(hosted.container.view().as_ptr(), f64::from(opacity)) };
            hosted.view.clone().into_any_element()
        });
        #[cfg(not(target_os = "macos"))]
        let native: Option<AnyElement> = None;
        let content = match &self.chat_panel.view {
            Some(view) if native.is_none() => div().size_full().opacity(opacity).child(view.clone()).into_any_element(),
            _ => native?,
        };
        let height = (window_height - inset * 2.).max(px(0.));
        let handle_left = if on_right { left - px(GAP) } else { left + width };
        let browser = cx.entity().downgrade();
        let handle = div()
            .id("browser.chat-panel.resize")
            .absolute()
            .left(handle_left)
            .top(inset)
            .w(px(GAP))
            .h(height)
            .cursor(gpui::CursorStyle::ResizeLeftRight)
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                    if event.click_count == 2 {
                        this.chat_panel.width = DEFAULT_WIDTH;
                        cx.notify();
                        return;
                    }
                    this.chat_panel.resize = Some((this.chat_panel.width, event.position.x));
                    cx.stop_propagation();
                }),
            )
            .into_any_element();
        let resizing = self.chat_panel.resize.is_some();
        let tracking = resizing.then(|| {
            // A held edge follows the pointer anywhere in the window.
            div()
                .absolute()
                .inset_0()
                .cursor(gpui::CursorStyle::ResizeLeftRight)
                .on_mouse_move(move |event: &gpui::MouseMoveEvent, _, cx| {
                    browser
                        .update(cx, |this, cx| {
                            let Some((start_width, start_x)) = this.chat_panel.resize else { return };
                            let moved = f32::from(event.position.x - start_x);
                            let width = if on_right { start_width - moved } else { start_width + moved };
                            this.chat_panel.width = width.clamp(MIN_WIDTH, MAX_WIDTH);
                            cx.notify();
                        })
                        .ok();
                })
                .on_mouse_up(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, _, cx| {
                        this.chat_panel.resize = None;
                        cx.notify();
                    }),
                )
                .into_any_element()
        });
        Some(
            div()
                .absolute()
                .inset_0()
                .child(
                    div()
                        .id("browser.chat-panel.frame")
                        .absolute()
                        .left(left)
                        .top(inset)
                        .w(width)
                        .h(height)
                        .child(content)
                        // Pages draw over the window elsewhere: while it slides over the page, the page gives way.
                        .child(crate::platform::over_pages::marker()),
                )
                .child(handle)
                .children(tracking)
                .into_any_element(),
        )
    }
}
