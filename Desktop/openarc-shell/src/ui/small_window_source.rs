//! The profile and Space that opened a small window stay its archive destination, even if the browser
//! changes Space, loses focus or closes before the page does.

use std::rc::Rc;

use crate::session::SessionStorage;
use gpui::EntityId;

#[derive(Clone, Default)]
pub(crate) enum SmallWindowSource {
    #[default]
    Detached,
    SignIn,
    Incognito(EntityId),
    Browser {
        owner: EntityId,
        storage: Option<Rc<dyn SessionStorage>>,
        space_id: String,
        profile: String,
    },
}

impl SmallWindowSource {
    pub(crate) fn owner(&self) -> Option<EntityId> {
        match self {
            Self::Browser { owner, .. } | Self::Incognito(owner) => Some(*owner),
            Self::Detached | Self::SignIn => None,
        }
    }

    pub(crate) fn allows_profile_selection(&self) -> bool {
        matches!(self, Self::Browser { .. } | Self::Detached)
    }

    pub(crate) fn initial_profile(&self, url: &str, stored: Option<String>, profiles: Vec<String>) -> String {
        let fallback = match self {
            Self::Browser { profile, .. } => profile.clone(),
            Self::Detached => crate::ui::settings::prefs::active_profile(),
            Self::Incognito(_) | Self::SignIn => return crate::profiles::WINDOW_PROFILE.to_owned(),
        };
        let fallback = profiles.contains(&fallback).then_some(fallback);
        openarc_core::site_profiles::profile_for_url(stored, url.to_owned(), profiles)
            .or(fallback)
            .unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned())
    }

    pub(crate) fn is_sign_in(&self) -> bool {
        matches!(self, Self::SignIn)
    }

    /// Only an ordinary browser page can leave an archive entry. A sign-in stays private across redirects.
    pub(crate) fn archive_page(&self, url: &str, title: &str) -> anyhow::Result<Option<String>> {
        let Self::Browser { storage: Some(storage), space_id, .. } = self else { return Ok(None) };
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
            return Ok(None);
        };
        let id = entry.id.clone();
        storage.archive_page(entry)?;
        Ok(Some(id))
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

    fn browser(storage: Rc<Archive>, space: &str, owner: u64) -> SmallWindowSource {
        SmallWindowSource::Browser {
            owner: owner.into(),
            storage: Some(storage),
            space_id: space.into(),
            profile: "Profile 1".into(),
        }
    }

    #[test]
    fn only_regular_pages_apply_site_rules_and_keep_their_original_owner() {
        let url = "https://example.test/report";
        let stored = openarc_core::site_profiles::remember(None, url.into(), "Profile 2".into());
        let profiles = vec!["Default".to_string(), "Profile 1".into(), "Profile 2".into()];
        let regular = browser(Rc::new(Archive::default()), "first", 10);
        assert!(regular.allows_profile_selection());
        assert_eq!(regular.initial_profile(url, None, profiles.clone()), "Profile 1");
        assert_eq!(regular.initial_profile(url, Some(stored.clone()), profiles.clone()), "Profile 2");
        assert_eq!(regular.owner(), Some(10.into()));
        let private = SmallWindowSource::Incognito(20.into());
        assert_eq!(private.owner(), Some(20.into()));
        for source in [private, SmallWindowSource::SignIn] {
            assert!(!source.allows_profile_selection());
            assert_eq!(
                source.initial_profile(url, Some(stored.clone()), profiles.clone()),
                crate::profiles::WINDOW_PROFILE
            );
        }
    }

    #[test]
    fn switching_windows_and_spaces_keeps_the_original_archive() {
        let original = Rc::new(Archive::default());
        let other = Rc::new(Archive::default());
        let mut front = browser(original.clone(), "first", 10);
        let source = front.clone();
        front = browser(other.clone(), "second", 20);
        let entry = source.archive_page("https://example.test/last", "Last page").unwrap().unwrap();
        assert!(other.0.borrow().is_empty());
        assert!(front.archive_page("https://other.test/", "Other").unwrap().is_some());
        let entries = original.0.borrow();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].id, entry);
        assert_eq!(entries[0].tab.space_id.as_deref(), Some("first"));
        assert_eq!(entries[0].tab.url_string, "https://example.test/last");
        assert_eq!(other.0.borrow()[0].tab.space_id.as_deref(), Some("second"));
    }

    #[test]
    fn sign_in_never_archives_the_provider_or_a_redirect() {
        let source = SmallWindowSource::SignIn;
        assert!(source.is_sign_in());
        assert!(source.archive_page("https://login.test/start?challenge=fixture", "Sign in").unwrap().is_none());
        assert!(source.archive_page("https://example.test/finish?code=fixture", "Done").unwrap().is_none());
    }

    #[test]
    fn incognito_and_empty_pages_leave_no_entry() {
        let storage = Rc::new(Archive::default());
        let private = SmallWindowSource::Incognito(20.into());
        let regular = browser(storage.clone(), "first", 10);
        assert!(private.archive_page("https://example.test/", "Private").unwrap().is_none());
        assert!(regular.archive_page("about:blank", "").unwrap().is_none());
        assert!(storage.0.borrow().is_empty());
    }
}
