//! The profile's bookmarks: the engine's `Bookmarks` file of the window's profile, read through the Rust core's
//! store (`CoreBookmarkStore`), as the Mac app's `BrowserBookmarksModel` reads it.

use openarc_core::bookmarks::{CoreBookmarkItem, CoreBookmarkStore};

use crate::ui::settings::strings::t;

/// The bookmarks bar's bookmarks and folders, read now; none before the profile's folder is known.
pub fn bar_items() -> Vec<CoreBookmarkItem> {
    store().map(|store| store.bookmark_bar_items()).unwrap_or_default()
}

/// The window profile's bookmarks, read and written in its `Bookmarks` file as the Mac app's store does.
pub fn store() -> Option<std::sync::Arc<CoreBookmarkStore>> {
    let directory = crate::profiles::directory(crate::profiles::WINDOW_PROFILE)?;
    Some(CoreBookmarkStore::new(vec![directory], t("browser.bookmarks.untitled_folder")))
}

/// When the profile's bookmarks last changed on disk, to read them again only then.
pub fn modified() -> Option<std::time::SystemTime> {
    let directory = crate::profiles::directory(crate::profiles::WINDOW_PROFILE)?;
    std::fs::metadata(std::path::Path::new(&directory).join("Bookmarks")).and_then(|meta| meta.modified()).ok()
}

/// The bookmark or folder with `id` among `items`, at any depth.
pub fn find<'a>(items: &'a [CoreBookmarkItem], id: &str) -> Option<&'a CoreBookmarkItem> {
    items.iter().find_map(|item| if item.id == id { Some(item) } else { find(&item.children, id) })
}

/// The folder holding `id`: `Some(None)` for the bar itself, `None` when no item has that id.
pub fn parent_folder(items: &[CoreBookmarkItem], id: &str) -> Option<Option<String>> {
    if items.iter().any(|item| item.id == id) {
        return Some(None);
    }
    items.iter().filter(|item| item.is_folder).find_map(|folder| match parent_folder(&folder.children, id)? {
        None => Some(Some(folder.id.clone())),
        nested => Some(nested),
    })
}

/// Every bookmark's address in a folder and its folders, in order (`flattenedBookmarkURLStrings`).
pub fn addresses(item: &CoreBookmarkItem) -> Vec<String> {
    match &item.url_string {
        Some(url) => vec![url.clone()],
        None => item.children.iter().flat_map(addresses).collect(),
    }
}

/// The folders a bookmark can move into, each as "Parent / Child", leaving out `excluded` and what it holds
/// (`BrowserBookmarkFolderDestination.destinations`).
pub fn folder_destinations(items: &[CoreBookmarkItem], excluded: Option<&str>) -> Vec<(String, String)> {
    items
        .iter()
        .filter(|item| item.is_folder && Some(item.id.as_str()) != excluded)
        .flat_map(|item| {
            let title = display_title(item);
            std::iter::once((item.id.clone(), title.clone())).chain(
                folder_destinations(&item.children, excluded)
                    .into_iter()
                    .map(move |(id, nested)| (id, format!("{title} / {nested}"))),
            )
        })
        .collect()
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
