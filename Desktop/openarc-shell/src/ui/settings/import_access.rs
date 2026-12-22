//! Keep a fixture's profile and key source together. A missing stand-in must never select the system store.

#[cfg(any(not(target_os = "macos"), test))]
use std::path::Path;

pub(super) fn fixture_home(explicit: Option<&str>, environment: Option<String>) -> Option<String> {
    explicit.map(str::to_owned).or(environment).filter(|home| !home.trim().is_empty())
}

/// Linux: the config folder other browsers use, where a variable names one. A Flatpak's own `$XDG_CONFIG_HOME` is
/// private to it; the others' folders are where the host has them.
pub(super) fn linux_config_folder(variable: impl Fn(&str) -> Option<String>) -> Option<String> {
    variable(if variable("FLATPAK_ID").is_some() { "HOST_XDG_CONFIG_HOME" } else { "XDG_CONFIG_HOME" })
}

/// Each sealed check writes into a new directory, even when given a home containing an existing profile.
#[cfg(any(not(target_os = "macos"), test))]
pub(super) fn fresh_home(parent: &Path) -> std::io::Result<std::path::PathBuf> {
    let home = parent.join("openarc-sealed-check");
    std::fs::create_dir(&home)?;
    Ok(home)
}

pub(super) enum Keys<T> {
    System,
    Fixture(Option<T>),
}

impl<T> Keys<T> {
    pub(super) async fn resolve(self, system: impl AsyncFnOnce() -> Option<T>) -> Option<T> {
        match self {
            Self::System => system().await,
            Self::Fixture(keys) => keys,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_flatpak_looks_for_browsers_in_the_hosts_config_folder() {
        let folder = |variables: &[(&str, &str)]| {
            linux_config_folder(|name| {
                variables.iter().find(|(key, _)| *key == name).map(|(_, value)| (*value).to_owned())
            })
        };
        let own = ("XDG_CONFIG_HOME", "/home/me/.var/app/su.openarc.OpenArc/config");
        let flatpak = ("FLATPAK_ID", "su.openarc.OpenArc");
        assert_eq!(folder(&[own]).as_deref(), Some(own.1));
        assert_eq!(folder(&[own, flatpak]), None);
        assert_eq!(folder(&[own, flatpak, ("HOST_XDG_CONFIG_HOME", "/conf")]).as_deref(), Some("/conf"));
    }

    #[test]
    fn explicit_home_wins_and_a_missing_home_does_not_select_a_profile() {
        assert_eq!(fixture_home(Some("chosen"), Some("env".into())).as_deref(), Some("chosen"));
        assert_eq!(fixture_home(None, Some("env".into())).as_deref(), Some("env"));
        assert_eq!(fixture_home(None, None), None);
        assert_eq!(fixture_home(Some(" "), Some("env".into())), None);
    }

    #[test]
    fn a_missing_stand_in_never_falls_back_to_system_keys() {
        use std::task::{Context, Poll, Waker};
        let mut cx = Context::from_waker(Waker::noop());
        for key in [None, Some("stand-in")] {
            let result = Keys::Fixture(key).resolve(async || panic!("system key requested"));
            assert_eq!(std::pin::pin!(result).poll(&mut cx), Poll::Ready(key));
        }
        let result = Keys::System.resolve(async || Some("mock"));
        assert_eq!(std::pin::pin!(result).poll(&mut cx), Poll::Ready(Some("mock")));
    }

    #[test]
    fn a_sealed_check_never_reuses_a_directory() {
        let parent = std::env::temp_dir().join(format!("openarc-import-check-{}", std::process::id()));
        std::fs::create_dir(&parent).unwrap();
        let home = fresh_home(&parent).unwrap();
        std::fs::write(home.join("sentinel"), "unchanged").unwrap();
        assert_eq!(fresh_home(&parent).unwrap_err().kind(), std::io::ErrorKind::AlreadyExists);
        assert_eq!(std::fs::read_to_string(home.join("sentinel")).unwrap(), "unchanged");
        std::fs::remove_dir_all(parent).unwrap();
    }
}
