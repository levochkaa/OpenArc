//! The profile and Space that opened a small window stay its archive destination, even if the browser
//! changes Space, loses focus or closes before the page does.

use std::rc::Rc;

use crate::session::SessionStorage;

#[derive(Clone, Default)]
pub(crate) enum SmallWindowSource {
    #[default]
    Detached,
    SignIn,
    Incognito,
    Browser {
        storage: Rc<dyn SessionStorage>,
        space_id: String,
    },
}

impl SmallWindowSource {
    pub(crate) fn browser(storage: Option<Rc<dyn SessionStorage>>, space_id: &str, incognito: bool) -> Self {
        if incognito {
            Self::Incognito
        } else if let Some(storage) = storage {
            Self::Browser { storage, space_id: space_id.to_owned() }
        } else {
            Self::Detached
        }
    }

    pub(crate) fn allows_profile_selection(&self) -> bool {
        !matches!(self, Self::SignIn | Self::Incognito)
    }

    pub(crate) fn is_sign_in(&self) -> bool {
        matches!(self, Self::SignIn)
    }

    /// Only an ordinary browser page can leave an archive entry. A sign-in stays private across redirects.
    pub(crate) fn archive_page(&self, url: &str, title: &str) -> anyhow::Result<bool> {
        let Self::Browser { storage, space_id } = self else { return Ok(false) };
        let now =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |since| since.as_secs_f64());
        let Some(entry) = openarc_core::sync::archive::small_window_archive_entry(
            crate::session::new_id(),
            crate::session::new_id(),
            url.to_owned(),
            Some(title.to_owned()),
            Some(space_id.clone()),
            now,
        ) else {
            return Ok(false);
        };
        storage.archive_page(entry)?;
        Ok(true)
    }
}

#[cfg(test)]
mod tests {
    use std::cell::RefCell;

    use openarc_core::sync::model::{CoreSessionSnapshot, CoreTabArchiveEntry};

    use super::*;

    #[derive(Default)]
    struct Archive(RefCell<Vec<CoreTabArchiveEntry>>);

    impl SessionStorage for Archive {
        fn load(&self) -> anyhow::Result<Option<CoreSessionSnapshot>> {
            unreachable!()
        }

        fn save(&self, _: CoreSessionSnapshot) -> anyhow::Result<()> {
            unreachable!()
        }

        fn archive_page(&self, entry: CoreTabArchiveEntry) -> anyhow::Result<()> {
            self.0.borrow_mut().push(entry);
            Ok(())
        }
    }

    #[test]
    fn switching_windows_and_spaces_keeps_the_original_archive() {
        let original = Rc::new(Archive::default());
        let other = Rc::new(Archive::default());
        let mut front = SmallWindowSource::browser(Some(original.clone()), "first", false);
        let source = front.clone();
        front = SmallWindowSource::browser(Some(other.clone()), "second", false);
        assert!(source.archive_page("https://example.test/last", "Last page").unwrap());
        assert!(other.0.borrow().is_empty());
        assert!(front.archive_page("https://other.test/", "Other").unwrap());
        let entries = original.0.borrow();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].tab.space_id.as_deref(), Some("first"));
        assert_eq!(entries[0].tab.url_string, "https://example.test/last");
        assert_eq!(other.0.borrow()[0].tab.space_id.as_deref(), Some("second"));
    }

    #[test]
    fn sign_in_never_archives_the_provider_or_a_redirect() {
        let source = SmallWindowSource::SignIn;
        assert!(source.is_sign_in());
        assert!(!source.archive_page("https://login.test/start?challenge=fixture", "Sign in").unwrap());
        assert!(!source.archive_page("https://example.test/finish?code=fixture", "Done").unwrap());
    }

    #[test]
    fn incognito_and_empty_pages_leave_no_entry() {
        let storage = Rc::new(Archive::default());
        let private = SmallWindowSource::browser(Some(storage.clone()), "private", true);
        let regular = SmallWindowSource::browser(Some(storage.clone()), "first", false);
        assert!(!private.archive_page("https://example.test/", "Private").unwrap());
        assert!(!regular.archive_page("about:blank", "").unwrap());
        assert!(storage.0.borrow().is_empty());
    }
}
