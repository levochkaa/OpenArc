//! What's new after an update, as the Mac app's `BrowserWhatsNew`: at launch the core decides (`whats_new`) whether
//! this run is an update and which version the sidebar's "See what's new" card offers; the card, Help ▸ What's New
//! in OpenArc and its command open the release notes page at that version. The last version run and the card's
//! version live under the AppKit interface's keys, in the app's defaults on macOS and the preferences file elsewhere.

use std::{cell::RefCell, sync::Arc};

use gpui::App;

use crate::ui::settings::prefs;

const LAST_RUN_KEY: &str = "browser.whatsNew.lastRunVersion";
const HINT_KEY: &str = "browser.whatsNew.hintVersion";

thread_local! {
    /// The card's version, read once at launch and changed by the card: every window draws it each frame.
    static HINT: RefCell<Option<String>> = RefCell::new(prefs::text(HINT_KEY));
    static ICON: RefCell<Option<Option<Arc<gpui::Image>>>> = const { RefCell::new(None) };
}

/// The running version and build, as About shows them.
pub fn current_version() -> (String, String) {
    // A check in memory runs outside an app's bundle, and its files name one version on every system.
    if crate::WINDOWLESS {
        return ("1.0.0".into(), "1".into());
    }
    #[cfg(target_os = "macos")]
    {
        use openarc_native::settings::info_string;
        (
            info_string("CFBundleShortVersionString").unwrap_or_default(),
            info_string("CFBundleVersion").unwrap_or_default(),
        )
    }
    #[cfg(not(target_os = "macos"))]
    {
        (openarc_update::VERSION.to_owned(), openarc_update::BUILD.to_string())
    }
}

/// Stores this launch as the last one run and offers the card after an update; before the welcome can mark a new
/// profile done.
pub fn record_launch() {
    let (version, build) = current_version();
    if version.is_empty() {
        return;
    }
    let launch = openarc_core::whats_new::after_launch(
        version,
        build,
        prefs::text(LAST_RUN_KEY),
        prefs::text(HINT_KEY),
        prefs::flag(prefs::key::ONBOARDING_COMPLETED, false),
    );
    prefs::set_text(LAST_RUN_KEY, Some(&launch.last_run_version));
    set_hint(launch.hint_version);
}

/// A launch after `last_run`, as the checks start an update to this build without installing one.
pub fn record_launch_after(last_run: &str) {
    prefs::set_text(LAST_RUN_KEY, Some(last_run));
    record_launch();
}

/// The version the card offers, until it is clicked or closed.
pub fn hint() -> Option<String> {
    HINT.with(|hint| hint.borrow().clone())
}

fn set_hint(version: Option<String>) {
    prefs::set_text(HINT_KEY, version.as_deref());
    HINT.with(|hint| *hint.borrow_mut() = version);
}

/// The card was clicked or closed, in any window: every window drops it.
pub fn dismiss(cx: &mut App) {
    set_hint(None);
    crate::ui::window::windows::redraw_all(cx);
}

/// The release notes page at `version`'s entry, or at the running version's.
pub fn release_notes_url(version: Option<String>) -> String {
    openarc_core::whats_new::release_notes_url(version.or_else(|| Some(current_version().0)))
}

/// The app's icon for the card, read once: the bundle's on macOS, the icon chosen in Settings elsewhere.
pub fn icon() -> Option<Arc<gpui::Image>> {
    ICON.with(|icon| {
        icon.borrow_mut()
            .get_or_insert_with(|| {
                crate::ui::assets::application_icon_png(40., 2.)
                    .or_else(|| {
                        crate::ui::about::packaged_file(crate::ui::about::PACKAGED_ICON)
                            .and_then(|path| std::fs::read(path).ok())
                    })
                    .map(|png| Arc::new(gpui::Image::from_bytes(gpui::ImageFormat::PNG, png)))
            })
            .clone()
    })
}
