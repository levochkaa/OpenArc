//! Importing from another browser, as Settings' import rows and File ▸ Import from Another Browser… start it.

use gpui::App;
use openarc_core::import::CoreImportSource;

/// Starts an import from `source`, or lets the person pick the browser.
pub fn start(source: Option<CoreImportSource>, cx: &mut App) {
    let _ = (source, cx);
}
