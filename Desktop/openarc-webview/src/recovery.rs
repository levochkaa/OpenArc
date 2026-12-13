//! Only an uncommitted HTTP(S) GET issued by the shell can run again automatically.
//! Never reload a history entry, a form, a redirect, or an opener's request after a crash.
#[derive(Default)]
pub(super) enum Recovery {
    #[default]
    Idle,
    Requested(String),
    Started(String),
    Lost,
    Rebuilding,
}

impl Recovery {
    pub(super) fn request(&mut self, url: &str) {
        *self = if url.starts_with("https://") || url.starts_with("http://") {
            Self::Requested(url.to_owned())
        } else {
            Self::Idle
        };
    }

    pub(super) fn starting(&mut self, url: &str) {
        if let Self::Requested(request) = std::mem::take(self)
            && request == url
        {
            *self = Self::Started(request);
        }
    }

    /// SourceChanged or ContentLoading can commit before NavigationCompleted.
    pub(super) fn committed(&mut self) {
        *self = Self::Idle;
    }

    pub(super) fn lost(&mut self) -> Option<String> {
        match std::mem::replace(self, Self::Lost) {
            Self::Requested(url) | Self::Started(url) => Some(url),
            _ => None,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::Recovery;

    const ADDRESS: &str = "https://fixture.invalid/article";

    #[test]
    fn a_shell_get_can_recover_only_once_even_if_the_next_browser_also_exits() {
        for started in [false, true] {
            let mut r = Recovery::Idle;
            r.request(ADDRESS);
            if started {
                r.starting(ADDRESS);
            }
            assert_eq!(r.lost().as_deref(), Some(ADDRESS));
            r = Recovery::Rebuilding;
            r.starting(ADDRESS);
            assert_eq!(r.lost(), None);
            r.request("http://fixture.invalid/new");
            assert_eq!(r.lost().as_deref(), Some("http://fixture.invalid/new"));
        }
    }

    #[test]
    fn a_committed_get_does_not_run_again_if_its_completion_has_not_arrived() {
        let mut r = Recovery::Idle;
        r.request(ADDRESS);
        r.starting(ADDRESS);
        r.committed();
        assert_eq!(r.lost(), None);
    }

    #[test]
    fn an_in_page_submission_redirect_or_script_never_replays() {
        let mut r = Recovery::Idle;
        r.starting(ADDRESS);
        assert_eq!(r.lost(), None);
        for next in [ADDRESS, "https://fixture.invalid/redirect"] {
            r.request(ADDRESS);
            r.starting(ADDRESS);
            r.starting(next);
            assert_eq!(r.lost(), None);
        }
        r.request("javascript:example()");
        assert_eq!(r.lost(), None);
    }
}
