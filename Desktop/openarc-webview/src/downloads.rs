//! The original profile key is known before WebView2 and WebKitGTK hash it for their own data stores.
//! Keep it for the page's lifetime, but ask Settings for the current folder when each transfer starts.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
};

use crate::PageId;

type Resolver = fn(Option<&str>) -> Option<PathBuf>;

thread_local! {
    static RESOLVER: Cell<Option<Resolver>> = const { Cell::new(None) };
    // A present entry with no key means the primary store. An absent entry has no known owner.
    static PROFILES: RefCell<HashMap<PageId, (Option<String>, bool)>> = RefCell::default();
}

/// Resolves the original profile key passed at page creation, including an opener's key for a popup.
/// A missing result cancels the transfer instead of letting the runtime choose a different destination.
pub fn set_download_directory_resolver(resolve: Resolver) {
    RESOLVER.set(Some(resolve));
}

pub(crate) fn register(page: PageId, key: Option<&str>, private: bool) {
    PROFILES.with_borrow_mut(|profiles| profiles.insert(page, (key.map(str::to_owned), private)));
}

pub(crate) fn inherit(opener: PageId, page: PageId) {
    PROFILES.with_borrow_mut(|profiles| {
        if let Some(key) = profiles.get(&opener).cloned() {
            profiles.insert(page, key);
        }
    });
}

pub(crate) fn forget(page: PageId) {
    PROFILES.with_borrow_mut(|profiles| profiles.remove(&page));
}

/// An explicit regular store key, as supplied at page creation, before hashing.
pub(crate) fn regular_store_matches(page: PageId, profile: &str) -> bool {
    !profile.is_empty()
        && PROFILES.with_borrow(|profiles| matches!(profiles.get(&page), Some((Some(key), false)) if key == profile))
}

#[cfg(any(windows, openarc_webview_gtk, test))]
pub(crate) fn source(page: PageId) -> Option<(PathBuf, Option<String>)> {
    let (key, private) = PROFILES.with_borrow(|profiles| profiles.get(&page).cloned())?;
    let folder = RESOLVER.get()?(key.as_deref()).filter(|folder| folder.is_absolute())?;
    // A private page still has a folder preference, but no persistent history.
    Some((folder, if private { None } else { key }))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn directory(page: PageId) -> Option<PathBuf> {
        source(page).map(|(folder, _)| folder)
    }

    #[test]
    fn permission_checks_reject_unidentified_private_and_closed_stores_including_popups() {
        for (key, private, matches) in [
            (Some("cache/Default"), false, true),
            (Some("cache/Default"), true, false),
            (Some("cache/Profile 1"), false, false),
            (None, false, false),
        ] {
            register(41, key, private);
            inherit(41, 42);
            for page in [41, 42] {
                assert_eq!(regular_store_matches(page, "cache/Default"), matches);
                forget(page);
                assert!(!regular_store_matches(page, "cache/Default"));
            }
        }
    }

    #[test]
    fn a_transfer_keeps_its_owner_after_closed_but_private_popups_supply_no_history_path() {
        set_download_directory_resolver(|_| Some(std::env::temp_dir()));
        let owner = "cache/Profile 1";
        for private in [false, true] {
            register(21, Some(owner), private);
            inherit(21, 22);
            let (folder, path) = source(22).unwrap();
            forget(21);
            forget(22);
            assert_eq!(folder, std::env::temp_dir());
            assert_eq!(path.as_deref(), (!private).then_some(owner));
            assert!(source(22).is_none());
        }
    }

    #[test]
    fn each_transfer_uses_its_own_profile_even_after_a_popup_or_setting_change() {
        thread_local! { static CHANGED: Cell<bool> = const { Cell::new(false) }; }
        set_download_directory_resolver(|key| {
            let name = match key {
                None | Some("cache/Default") => "personal",
                Some("cache/Profile 1") if CHANGED.get() => "work 2",
                Some("cache/Profile 1") => "work",
                _ => return None,
            };
            Some(std::env::temp_dir().join(name))
        });
        register(1, None, false);
        register(2, Some("cache/Profile 1"), false);
        register(3, Some("cache/Default"), false);
        crate::emit(crate::PageEvent::Opened { opener: 2, page: 4, url: String::new(), foreground: false });
        let folder = |name| Some(std::env::temp_dir().join(name));
        assert_eq!(directory(1), folder("personal"));
        assert_eq!(directory(2), folder("work"));
        assert_eq!(directory(3), folder("personal"));
        let in_progress = directory(2);
        crate::emit(crate::PageEvent::Closed(2));
        CHANGED.set(true);
        assert_eq!(directory(2), None);
        assert_eq!(directory(4), folder("work 2"));
        assert_eq!(in_progress, folder("work"));
        assert_eq!(directory(1), folder("personal"));
        inherit(2, 5);
        assert_eq!(directory(5), None);
        register(6, Some("unknown"), false);
        assert_eq!(directory(6), None);
        set_download_directory_resolver(|_| Some("relative".into()));
        assert_eq!(directory(1), None);
    }
}
