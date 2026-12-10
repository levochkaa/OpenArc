//! Chat (docs/chat.md). On the Mac the chats, their agent, its sign-in and each window's panel view are the AppKit
//! interface's, in the app the shell runs in (`openarc_native::chat`): the shell sets that side up once, serves the
//! chats' browser socket through its own agent service, opens the sign-in page in a tab and redraws its windows and
//! Settings as the chats change. On Windows and Linux the chats are the shell's own (`crate::chat`) and GPUI draws
//! the panel (`window/chat_view.rs`); `OPENARC_GPUI_CHAT=1` picks those on the Mac too, for checking them there.
//! Everything else asks this module, whichever serves.

#[cfg(target_os = "macos")]
use std::sync::atomic::{AtomicBool, Ordering};

use gpui::{App, Global, actions};

/// Whether the Mac app's chats serve, for what asks without the app.
#[cfg(target_os = "macos")]
static NATIVE: AtomicBool = AtomicBool::new(false);

actions!(openarc, [ToggleChat, NewChat]);

struct Chat {
    /// Whether the app has the chat: the Mac app's bridge answered, or the shell's own runs.
    available: bool,
    /// Whether the Mac app's chats serve.
    native: bool,
}

impl Global for Chat {}

/// Whether the app has the chat, as set up at launch.
pub fn is_available(cx: &App) -> bool {
    cx.try_global::<Chat>().is_some_and(|chat| chat.available)
}

/// Whether the Mac app's chats and panel serve, rather than the shell's own.
pub fn is_native(cx: &App) -> bool {
    cx.try_global::<Chat>().is_some_and(|chat| chat.native)
}

/// Whether the app has the chat, setting it up on first use (at launch).
pub fn available(cx: &mut App) -> bool {
    if let Some(chat) = cx.try_global::<Chat>() {
        return chat.available;
    }
    if crate::chat::enabled() {
        crate::chat::install(cx);
        cx.set_global(Chat { available: true, native: false });
        return true;
    }
    #[cfg(target_os = "macos")]
    {
        let available = native::configure(cx);
        NATIVE.store(true, Ordering::Relaxed);
        cx.set_global(Chat { available, native: true });
        available
    }
    #[cfg(not(target_os = "macos"))]
    {
        cx.set_global(Chat { available: false, native: false });
        false
    }
}

/// Whether the person signed in to the chat.
pub fn signed_in() -> bool {
    #[cfg(target_os = "macos")]
    if NATIVE.load(Ordering::Relaxed) {
        return openarc_native::chat::signed_in();
    }
    crate::chat::signed_in()
}

/// A new chat's ID; it is listed once the person writes in it.
pub fn new_chat(cx: &App) -> String {
    #[cfg(target_os = "macos")]
    if is_native(cx) {
        return openarc_native::chat::new_chat();
    }
    let _ = cx;
    crate::chat::new_chat()
}

/// Whether the chat has a message yet.
pub fn is_written(chat: &str, cx: &App) -> bool {
    #[cfg(target_os = "macos")]
    if is_native(cx) {
        return openarc_native::chat::is_written(chat);
    }
    crate::chat::is_written(chat, cx)
}

pub fn send(prompt: &str, chat: &str, cx: &mut App) {
    #[cfg(target_os = "macos")]
    if is_native(cx) {
        openarc_native::chat::send(prompt, chat);
        return;
    }
    crate::chat::send(chat, prompt, cx);
}

pub fn delete(chat: &str, cx: &mut App) {
    #[cfg(target_os = "macos")]
    if is_native(cx) {
        openarc_native::chat::delete(chat);
        return;
    }
    crate::chat::delete(chat, cx);
}

/// A Settings row of the chat: its title, its detail and its buttons (title, command).
pub struct SettingsRow {
    pub title: String,
    pub detail: String,
    pub buttons: Vec<(String, String)>,
}

/// Settings › Advanced › Chat: the agent's row, then the account's.
pub fn settings_rows(cx: &App) -> Vec<SettingsRow> {
    #[cfg(target_os = "macos")]
    if is_native(cx) {
        return openarc_native::chat::settings_rows()
            .into_iter()
            .map(|row| SettingsRow { title: row.title, detail: row.detail, buttons: row.buttons })
            .collect();
    }
    crate::chat::settings_rows(cx)
        .into_iter()
        .map(|(title, detail, buttons)| SettingsRow {
            title,
            detail,
            buttons: buttons.into_iter().map(|(title, command)| (title, command.to_owned())).collect(),
        })
        .collect()
}

/// A Settings button's command ("signIn", "installAgent", …).
pub fn command(name: &str, cx: &mut App) {
    #[cfg(target_os = "macos")]
    if is_native(cx) {
        openarc_native::chat::command(name);
        return;
    }
    crate::chat::command(name, cx);
}

#[cfg(target_os = "macos")]
mod native {
    use gpui::App;

    enum Message {
        OpenPage(u64, String),
        ClosePage(u64),
        Changed,
    }

    struct Host {
        messages: async_channel::Sender<Message>,
        path: Option<String>,
        next_page: std::cell::Cell<u64>,
    }

    impl openarc_native::chat::Host for Host {
        fn start_socket(&self) -> Option<String> {
            self.path.clone()
        }

        fn open_page(&self, url: &str) -> u64 {
            let token = self.next_page.get() + 1;
            self.next_page.set(token);
            self.messages.try_send(Message::OpenPage(token, url.to_owned())).ok();
            token
        }

        fn close_page(&self, token: u64) {
            self.messages.try_send(Message::ClosePage(token)).ok();
        }

        fn changed(&self) {
            self.messages.try_send(Message::Changed).ok();
        }
    }

    /// Sets the Mac app's chats up: the chats' socket opens now; whether the app answered.
    pub(super) fn configure(cx: &mut App) -> bool {
        let path = crate::chat::socket_path();
        let path = crate::agent::start_chat_socket(&path, cx).then(|| path.to_string_lossy().into_owned());
        let (sender, receiver) = async_channel::unbounded::<Message>();
        let available =
            openarc_native::chat::configure(Host { messages: sender, path, next_page: std::cell::Cell::new(0) });
        if available {
            cx.spawn(async move |cx| {
                // The sign-in pages open, by token, with the window and the tab shown before each.
                let mut pages = std::collections::HashMap::new();
                while let Ok(message) = receiver.recv().await {
                    cx.update(|cx| match message {
                        // The sign-in page in a tab of the front window; once the person is back it closes and the
                        // tab shown before shows again.
                        Message::OpenPage(token, url) => {
                            if let Some(opened) = crate::ui::window::windows::open_sign_in_tab(&url, cx) {
                                pages.insert(token, opened);
                            }
                        }
                        Message::ClosePage(token) => {
                            if let Some((handle, previous, opened)) = pages.remove(&token) {
                                crate::ui::window::windows::close_sign_in_tab(handle, previous, opened, cx);
                            }
                        }
                        Message::Changed => {
                            crate::ui::window::windows::redraw_all(cx);
                            crate::ui::settings::redraw(cx);
                        }
                    });
                }
            })
            .detach();
        }
        available
    }
}
