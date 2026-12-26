//! OpenArc's GPUI desktop shell: a second desktop interface over the Rust core, the same on macOS,
//! Windows and Linux (docs/gpui-shell.md).

pub mod account;
pub mod agent;
pub mod app_links;
pub mod bookmarks;
pub mod boosts;
pub mod chat;
pub mod clock;
pub mod content_blocking;
mod credentials;
pub mod easels;
pub mod engine;
mod extensions;
pub mod headless;
mod instance;
pub mod instant_answers;
pub mod intelligence;
mod launch;
pub mod media;
pub mod notes;
mod one_password;
pub mod page_watches;
pub mod platform;
pub mod plugins;
mod profiles;
pub mod protocol_handlers;
#[cfg(target_os = "linux")]
mod sandbox;
pub mod saved_logins;
pub mod session;
pub mod share;
#[cfg(feature = "ui-check")]
mod stand_in_chat;
#[cfg(feature = "ui-check")]
mod stand_in_model;
#[cfg(any(test, feature = "ui-check"))]
mod stand_in_pages;
pub mod sync;
#[cfg(test)]
mod sync_http_tests;
pub mod ui;
#[cfg(feature = "ui-check")]
pub mod ui_check;
pub mod userscripts;

/// Whether this is the windowless check ([`ui_check`]): no window of the system's is behind the shell's, so the shell
/// draws every menu and question itself, and nobody types into it.
pub(crate) const WINDOWLESS: bool = cfg!(feature = "ui-check");

#[cfg(not(target_os = "macos"))]
pub use launch::attach_to_chrome;
pub use launch::{EngineChoice, LaunchOptions, ProfilePaths, data_directory, run};
