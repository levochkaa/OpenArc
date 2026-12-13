//! The profile's bookmarks: the engine's `Bookmarks` file of the window's profile, read through the Rust core's
//! store (`CoreBookmarkStore`), as the Mac app's `BrowserBookmarksModel` reads it.

use openarc_core::bookmarks::{CoreBookmarkItem, CoreBookmarkStore};

use crate::ui::settings::strings::t;

/// The bookmarks bar's bookmarks and folders, read now; none before the profile's folder is known.
pub fn bar_items(profile: &str) -> Vec<CoreBookmarkItem> {
    store(profile).map(|store| store.bookmark_bar_items()).unwrap_or_default()
}

/// Only the owner's Bookmarks file. Never try another candidate when this profile has disappeared.
fn directory(root: &std::path::Path, profile: &str) -> Option<String> {
    use crate::session::profile::{checked_entry, secondary_directory};

    let primary = profile == crate::profiles::WINDOW_PROFILE;
    if !primary && !secondary_directory(profile) {
        return None;
    }
    let folder = root.join(profile);
    let metadata = root.metadata().ok()?;
    if !checked_entry(&folder, &metadata, true).ok()? && !primary {
        return None;
    }
    checked_entry(&folder.join("Bookmarks"), &metadata, false).ok()?;
    folder.to_str().map(str::to_owned)
}

/// The window profile's bookmarks, read and written in its `Bookmarks` file as the Mac app's store does.
pub fn store(profile: &str) -> Option<std::sync::Arc<CoreBookmarkStore>> {
    let directory = directory(&crate::profiles::root()?, profile)?;
    Some(CoreBookmarkStore::new(vec![directory], t("browser.bookmarks.untitled_folder")))
}

/// When the profile's bookmarks last changed on disk, to read them again only then.
pub fn modified(profile: &str) -> Option<std::time::SystemTime> {
    let directory = directory(&crate::profiles::root()?, profile)?;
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
pub fn matching(profile: &str, query: &str, maximum: u32) -> Vec<(String, String)> {
    if maximum == 0 {
        return Vec::new();
    }
    openarc_core::bookmarks::bookmarks_matching(bar_items(profile), query.to_owned(), maximum)
        .into_iter()
        .map(|item| (display_title(&item), item.url_string.clone().unwrap_or_default()))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_same_bookmark_id_is_local_to_its_window_owner() {
        let root = std::env::temp_dir().join(format!("openarc-bookmark-owners-{}", crate::session::new_id()));
        std::fs::create_dir(&root).unwrap();
        let store = |name| CoreBookmarkStore::new(vec![directory(&root, name).unwrap()], "Untitled".into());
        assert!(directory(&root, "Profile 1").is_none());
        assert!(directory(&root, "Profile 1/../Default").is_none());
        std::fs::create_dir(root.join("Profile 1")).unwrap();
        let a = store("Default");
        let b = store("Profile 1");
        assert!(a.add_bookmark("A".into(), "https://a.example/".into()));
        assert!(b.add_bookmark("B".into(), "https://b.example/".into()));
        let first = a.bookmark_bar_items().remove(0);
        let second = b.bookmark_bar_items().remove(0);
        assert_eq!(first.id, second.id);
        assert_ne!(first.url_string, second.url_string);
        assert!(b.delete_bookmark(second.id));
        assert!(b.bookmark_bar_items().is_empty());
        assert_eq!(a.bookmark_bar_items(), [first]);
        #[cfg(unix)]
        {
            let bookmarks = root.join("Profile 1/Bookmarks");
            std::fs::remove_file(&bookmarks).unwrap();
            std::os::unix::fs::symlink(root.join("Default/Bookmarks"), &bookmarks).unwrap();
            assert!(directory(&root, "Profile 1").is_none());
        }
        std::fs::remove_dir_all(root).unwrap();
    }
}
