//! What Quit asks before the app quits: downloads still running would be cancelled, so they are asked about
//! whatever Settings say; open tabs only while Settings ▸ Warn Before Quitting is on. One question at most: a quit
//! the person confirmed over running downloads does not ask about tabs as well.

/// The question Quit asks first, if any.
#[derive(Clone, Copy, Debug, PartialEq, Eq, uniffi::Enum)]
pub enum CoreQuitWarning {
    None,
    /// "Downloads in progress": quitting cancels them.
    Downloads,
    /// "Quit OpenArc?": tabs are open and Warn Before Quitting is on.
    OpenTabs,
}

#[uniffi::export(name = "core_quit_warning")]
pub fn quit_warning(warns_before_quitting: bool, open_tab_count: u64, active_download_count: u64) -> CoreQuitWarning {
    if active_download_count > 0 {
        CoreQuitWarning::Downloads
    } else if warns_before_quitting && open_tab_count > 0 {
        CoreQuitWarning::OpenTabs
    } else {
        CoreQuitWarning::None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn running_downloads_are_asked_about_even_with_the_warning_off() {
        assert_eq!(quit_warning(false, 0, 1), CoreQuitWarning::Downloads);
        assert_eq!(quit_warning(true, 4, 2), CoreQuitWarning::Downloads);
    }

    #[test]
    fn open_tabs_are_asked_about_only_while_the_warning_is_on() {
        assert_eq!(quit_warning(true, 1, 0), CoreQuitWarning::OpenTabs);
        assert_eq!(quit_warning(false, 3, 0), CoreQuitWarning::None);
        assert_eq!(quit_warning(true, 0, 0), CoreQuitWarning::None);
    }
}
