//! OpenArc's GPUI desktop shell: a second desktop interface over the Rust core, the same on macOS,
//! Windows and Linux (docs/gpui-shell.md).

pub mod engine;
mod launch;
pub mod platform;
pub mod session;
pub mod ui;

pub use launch::{EngineChoice, LaunchOptions, run};
pub use openarc_cef::Settings as CefSettings;
