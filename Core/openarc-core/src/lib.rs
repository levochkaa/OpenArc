//! OpenArc's platform-neutral browser logic. Every app calls it through UniFFI: Swift on macOS and iOS, and
//! later Kotlin on Android and C++ inside Chromium. See `docs/rust-core.md`.

uniffi::setup_scaffolding!("openarc_core");

pub mod account;
pub mod agent;
pub mod arrangement;
pub mod autofill;
pub mod base64;
pub mod bookmarks;
pub mod boosts;
pub mod bytes;
pub mod calendar;
pub mod captures;
pub mod chat;
pub mod chrome_theme;
pub mod command_actions;
pub mod command_bar;
pub mod config_folder;
pub mod content_blocking;
pub mod default_browser_prompt;
pub mod downloads;
pub mod easels;
pub mod engine_cookies;
pub mod extensions;
pub mod fairplay;
mod fasthash;
pub mod favicons;
pub mod icon_catalog;
pub mod idle_install;
use openarc_foundation_json as foundation_json;
pub mod import;
pub mod instant_answers;
pub mod ladybird_store;
pub mod library;
pub mod link_routing;
pub mod link_status;
pub mod mail_feed;
pub mod max_chatgpt;
pub mod max_text;
pub mod meet;
pub mod mobile_search;
pub mod mobile_workspace;
pub mod new_documents;
pub mod notes;
pub mod overscroll;
pub mod page_engine;
pub mod page_highlights;
pub mod page_menu;
mod pattern;
pub mod pinned_url;
pub mod plugins;
pub mod preferences;
pub mod profile_document;
pub mod profile_settings;
pub mod profiles;
pub mod protocol_handlers;
pub mod quit_warning;
pub mod remote_projection;
pub mod search;
pub mod session_restore;
pub mod share;
pub mod shortcuts;
pub mod sidebar;
pub mod sidebar_drop;
pub mod sidebar_previews;
pub mod sidebar_selection;
pub mod site_controls;
pub mod site_permissions;
pub mod site_profiles;
pub mod site_search;
pub mod space_theme;
pub mod split_view;
pub mod store;
pub mod sync;
pub mod system_requirements;
pub mod tab_moves;
pub mod tab_selection;
pub mod tab_sleep;
pub mod today_groups;
pub mod toolbar;
pub mod top_sites;
pub mod translation;
pub mod usage_mark;
pub mod userscripts;
pub mod web;
pub mod web_apps;
pub mod whats_new;

/// The crate's directory, for tests that read fixtures: `OPENARC_CORE_DIR` where the tests run away from the
/// checkout, as on an Android device.
#[cfg(test)]
pub(crate) fn manifest_dir() -> std::path::PathBuf {
    std::env::var_os("OPENARC_CORE_DIR").map_or_else(|| env!("CARGO_MANIFEST_DIR").into(), Into::into)
}

/// Whether a number the core worked out agrees with one a fixture recorded: equal, or apart only in the last digits.
/// The fixtures were recorded on the Mac, and another system's math library (`powf`, `cbrt`, `atan2`) rounds some
/// results a unit or two differently in the last place.
#[cfg(test)]
pub(crate) fn fixture_numbers_agree(got: f64, recorded: f64) -> bool {
    got == recorded || (got - recorded).abs() <= 1e-12 * got.abs().max(recorded.abs()).max(1.)
}
