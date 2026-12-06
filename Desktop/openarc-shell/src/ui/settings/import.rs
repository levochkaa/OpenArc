//! Importing from another browser, as Settings' import rows and OpenArc ▸ Import from Another Browser… start it: the
//! welcome's import step on its own (`ui::onboarding`).

use gpui::App;
use openarc_core::import::CoreImportSource;

/// Opens the import, the browser picked when it was named.
pub fn start(source: Option<CoreImportSource>, cx: &mut App) {
    let _ = source;
    cx.defer(crate::ui::onboarding::open_import);
}
