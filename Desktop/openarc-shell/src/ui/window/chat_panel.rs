//! The window's chat panel (docs/chat.md), placed as the AppKit interface places it (`BrowserRootView
//! .refreshChatPanel`, `BrowserWindowChromeLayout.chatFrame`): on the window's edge across from the sidebar, the
//! window's height inside its edge insets, 400 pt wide (320–720 by its inner edge), the page and its bars narrowing
//! beside it by its width and 8 pt once it has slid in from that edge, fading in on the sidebar's curve (0.08 s); it
//! leaves the same way, the page widening at once. It stays whichever tab shows; incognito windows have none. The
//! panel itself is the AppKit interface's `BrowserChatPanelView`, from the Mac app the shell runs in
//! (`openarc_native::chat`).

use gpui::{AnyElement, Context, Focusable as _, NativeView, Pixels, Window, div, prelude::*, px};

use super::BrowserWindow;
use crate::ui::motion::{Animated, Curve};

const DEFAULT_WIDTH: f32 = 400.;
const MIN_WIDTH: f32 = 320.;
const MAX_WIDTH: f32 = 720.;
/// Between the panel and the page's frame (`sidebarOuterPadding`), and the handle's width on its inner edge.
const GAP: f32 = 8.;

struct Hosted {
    panel: openarc_native::chat::Panel,
    container: openarc_native::PageContainer,
    view: NativeView,
}

pub(super) struct ChatPanel {
    hosted: Option<Hosted>,
    chat: Option<String>,
    shown: bool,
    /// How far in the panel is, 0 to 1.
    progress: Animated,
    width: f32,
    /// The width when a drag of the inner edge started, and where.
    resize: Option<(f32, Pixels)>,
    events: Option<async_channel::Sender<openarc_native::chat::PanelEvent>>,
    _listen: Option<gpui::Task<()>>,
}

impl Default for ChatPanel {
    fn default() -> Self {
        Self {
            hosted: None,
            chat: None,
            shown: false,
            progress: Animated::new(0.),
            width: DEFAULT_WIDTH,
            resize: None,
            events: None,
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
        if self.chat_panel.hosted.is_some() {
            return true;
        }
        let events = match &self.chat_panel.events {
            Some(sender) => sender.clone(),
            None => {
                let (sender, receiver) = async_channel::unbounded();
                self.chat_panel._listen = Some(cx.spawn_in(window, async move |this, cx| {
                    while let Ok(event) = receiver.recv().await {
                        if this.update_in(cx, |this, window, cx| this.chat_panel_event(event, window, cx)).is_err() {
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

    fn chat_panel_event(
        &mut self,
        event: openarc_native::chat::PanelEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use openarc_native::chat::PanelEvent;
        match event {
            PanelEvent::Close => self.toggle_chat(window, cx),
            PanelEvent::NewChat => self.show_chat(true, None, window, cx),
            PanelEvent::Select(id) => {
                self.chat_panel.chat = Some(id);
                self.show_chat(false, None, window, cx);
            }
            PanelEvent::Delete(id) => {
                openarc_native::chat::delete(&id);
                if self.chat_panel.chat.as_deref() == Some(id.as_str()) {
                    self.chat_panel.chat = Some(openarc_native::chat::new_chat());
                    self.show_chat(false, None, window, cx);
                }
            }
            PanelEvent::OpenLink(url) => self.open_in_new_tab(&url, window, cx),
        }
    }

    /// View ▸ Show Chat (⌘B): shows the panel with the chat it had, or hides it, the page taking the keyboard.
    pub(super) fn toggle_chat(&mut self, window: &mut Window, cx: &mut Context<Self>) {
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
            return;
        }
        let unwritten = self.chat_panel.chat.as_deref().is_some_and(|chat| !openarc_native::chat::is_written(chat));
        if self.chat_panel.chat.is_none() || new_chat && !unwritten {
            self.chat_panel.chat = Some(openarc_native::chat::new_chat());
        }
        let Some(chat) = self.chat_panel.chat.clone() else { return };
        if let Some(hosted) = &self.chat_panel.hosted {
            hosted.panel.show(&chat);
        }
        if let Some(prompt) = prompt.filter(|prompt| !prompt.trim().is_empty()) {
            openarc_native::chat::send(prompt, &chat);
        }
        if !self.chat_panel.shown {
            self.chat_panel.shown = true;
            self.chat_panel.progress.set(1., Curve::SIDEBAR);
            crate::ui::app_menu::refresh(cx);
        }
        // The message field takes the keyboard once the panel is in the window.
        if let Some(hosted) = &self.chat_panel.hosted {
            window.focus(&hosted.view.focus_handle(cx), cx);
        }
        // The panel's view hands the keyboard to its first control as it takes it; the message field takes it after.
        // Without one (signed out, no agent) the page keeps it, as `BrowserChatPanelView.focus` leaves it there.
        cx.spawn_in(window, async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(50)).await;
            this.update_in(cx, |this, window, cx| {
                if !this.chat_panel.hosted.as_ref().is_some_and(|hosted| hosted.panel.focus()) {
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
        let hosted = self.chat_panel.hosted.as_ref()?;
        let width = px(self.chat_panel.width);
        let on_right = !crate::ui::settings::prefs::sidebar_on_right();
        // Its place, and the window's edge it waits beyond while hidden.
        let shown_left = if on_right { window_width - inset - width } else { inset };
        let hidden_left = if on_right { window_width } else { -width };
        let left = hidden_left + (shown_left - hidden_left) * progress;
        // SAFETY: the container's own view, alive with the panel, on the main thread.
        unsafe { openarc_native::set_view_alpha(hosted.container.view().as_ptr(), f64::from(progress.clamp(0., 1.))) };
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
                        .child(hosted.view.clone()),
                )
                .child(handle)
                .children(tracking)
                .into_any_element(),
        )
    }
}
