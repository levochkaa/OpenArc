//! The profile's bookmarks: the engine's `Bookmarks` file of the window's profile, read through the Rust core's
//! store (`CoreBookmarkStore`), as the Mac app's `BrowserBookmarksModel` reads it.

use openarc_core::bookmarks::{CoreBookmarkItem, CoreBookmarkStore};

use crate::ui::settings::strings::t;

/// The bookmarks bar's bookmarks and folders, read now; none before the profile's folder is known.
pub fn bar_items() -> Vec<CoreBookmarkItem> {
    let Some(directory) = crate::profiles::directory(crate::profiles::WINDOW_PROFILE) else { return Vec::new() };
    CoreBookmarkStore::new(vec![directory], t("browser.bookmarks.untitled_folder")).bookmark_bar_items()
}

/// What a bookmark shows: its title, or its site's host without one, or New Tab (`BrowserBookmarkItem.displayTitle`).
pub fn display_title(item: &CoreBookmarkItem) -> String {
    let title = item.title.trim();
    if !title.is_empty() {
        return title.to_owned();
    }
    item.url_string
        .as_deref()
        .and_then(openarc_core::import::foundation::url_host)
        .filter(|host| !host.is_empty())
        .map(openarc_core::web::display::host_display_string)
        .unwrap_or_else(|| t("browser.tab.new"))
}

/// The bookmarks whose title or address holds typed text, as title and address, at most `maximum`, for the command
/// bar's list.
pub fn matching(query: &str, maximum: u32) -> Vec<(String, String)> {
    if maximum == 0 {
        return Vec::new();
    }
    openarc_core::bookmarks::bookmarks_matching(bar_items(), query.to_owned(), maximum)
        .into_iter()
        .map(|item| (display_title(&item), item.url_string.clone().unwrap_or_default()))
        .collect()
}
