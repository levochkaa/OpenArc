//! Chat (docs/chat.md), on the Mac: the chats, their agent, its sign-in and each window's panel view are the AppKit
//! interface's, in the app the shell runs in (`openarc_native::chat`). The shell sets that side up once, serves the
//! chats' browser socket through its own agent service, opens the sign-in page in a tab and redraws its windows and
//! Settings as the chats change. Windows and Linux have no chat.

use gpui::{App, Global, actions};

actions!(openarc, [ToggleChat, NewChat]);

struct Chat {
    /// Whether the app has the chat (the Mac app's bridge answered).
    available: bool,
}

impl Global for Chat {}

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

/// The chats' socket: in the temporary folder, as short as a socket path must be, and the copy's own beside a
/// runtime suffix.
fn socket_path() -> std::path::PathBuf {
    // SAFETY: getuid has no preconditions.
    let uid = unsafe { libc_getuid() };
    let suffix =
        crate::session::runtime_suffix(std::env::args()).map(|suffix| format!("-{suffix}")).unwrap_or_default();
    std::env::temp_dir().join(format!("openarc-chat-{uid}-gpui{suffix}.sock"))
}

unsafe extern "C" {
    #[link_name = "getuid"]
    fn libc_getuid() -> u32;
}

/// Whether the app has the chat, as set up at launch.
pub fn is_available(cx: &App) -> bool {
    cx.try_global::<Chat>().is_some_and(|chat| chat.available)
}

/// Whether the app has the chat, setting it up on first use (at launch): the chats' socket opens then.
pub fn available(cx: &mut App) -> bool {
    if let Some(chat) = cx.try_global::<Chat>() {
        return chat.available;
    }
    let path = socket_path();
    let path = crate::agent::start_chat_socket(&path, cx).then(|| path.to_string_lossy().into_owned());
    let (sender, receiver) = async_channel::unbounded::<Message>();
    let available =
        openarc_native::chat::configure(Host { messages: sender, path, next_page: std::cell::Cell::new(0) });
    cx.set_global(Chat { available });
    if available {
        cx.spawn(async move |cx| {
            // The sign-in pages open, by token, with the window and the tab shown before each.
            let mut pages = std::collections::HashMap::new();
            while let Ok(message) = receiver.recv().await {
                cx.update(|cx| match message {
                    // The sign-in page in a tab of the front window; once the person is back it closes and the tab
                    // shown before shows again.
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
