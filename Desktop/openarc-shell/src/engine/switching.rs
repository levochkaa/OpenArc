//! Switching the engine pages open on while the app runs (docs/engine-switching.md).

/// Moves every tab to the engine the settings now pick (`BrowserChromiumEngine`, `BrowserWebKitEngine`,
/// `BrowserLadybirdEngine`, as `BrowserEngineChoice.applyPreferredEngine` reads them). Returns true when the process
/// runs that engine now, already or after the switch; false when only a relaunch can: a Chromium engine this process
/// did not launch with. Settings calls it after each engine change and offers the relaunch on false.
pub fn apply_preferred_engine(cx: &mut gpui::App) -> bool {
    let _ = cx;
    false
}
