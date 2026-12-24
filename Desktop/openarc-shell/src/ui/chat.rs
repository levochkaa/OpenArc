//! The chat panel, commands and settings use the same session on every desktop.
pub use crate::chat::{command, delete, is_written, signed_in};
use gpui::{App, actions};

actions!(openarc, [ToggleChat, NewChat]);

pub fn is_available(cx: &App) -> bool {
    cx.has_global::<crate::chat::Chats>()
}

pub fn available(cx: &mut App) -> bool {
    crate::chat::install(cx);
    is_available(cx)
}

pub fn new_chat(_: &App) -> String {
    crate::chat::new_chat()
}

pub fn send(prompt: &str, chat: &str, cx: &mut App) {
    crate::chat::send(chat, prompt, cx);
}

/// A Settings row of the chat: its title, its detail and its buttons (title, command).
pub struct SettingsRow {
    pub title: String,
    pub detail: String,
    pub buttons: Vec<(String, String)>,
}

/// Settings › Chat & Agents: the agent's row, then the account's.
pub fn settings_rows(cx: &App) -> Vec<SettingsRow> {
    crate::chat::settings_rows(cx)
        .into_iter()
        .map(|(title, detail, buttons)| SettingsRow {
            title,
            detail,
            buttons: buttons.into_iter().map(|(title, command)| (title, command.to_owned())).collect(),
        })
        .collect()
}
