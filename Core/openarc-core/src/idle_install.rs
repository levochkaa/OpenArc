//! When a downloaded update installs on its own: while the computer is idle (the screen saver runs, the screen is
//! locked or the display sleeps), nothing plays and no download is under way, besides at quit and from the update
//! toast's button. Every interface asks here: the Mac app over Sparkle's install-now handler, and the GPUI shell's own updater on Windows and
//! Linux, which then quits and relaunches the new build as Restart and Update does.

/// How long the computer stays idle before the update installs, so a lock of a moment does not restart the app.
pub const IDLE_INSTALL_DELAY_SECONDS: f64 = 60.0;

/// How often an interface asks again while an update waits and the computer is idle.
pub const IDLE_INSTALL_CHECK_SECONDS: f64 = 15.0;

/// What an interface knows when it asks.
#[derive(Clone, Copy, Debug, Default, PartialEq, uniffi::Record)]
pub struct CoreIdleInstallState {
    /// An update is downloaded, checked and waits to install.
    pub update_ready: bool,
    /// Seconds since the computer became idle (screen saver, locked screen, display asleep), or none while it is in
    /// use.
    pub idle_seconds: Option<f64>,
    /// A tab plays media (sound or video), records the camera, microphone or screen, or has a video in Picture in
    /// Picture: the install waits until it stops.
    pub media_active: bool,
    /// A download is under way, which the relaunch would cut off: the install waits until it ends.
    pub downloads_active: bool,
}

/// Whether the waiting update installs now.
#[uniffi::export(name = "core_idle_install_due")]
pub fn idle_install_due(state: CoreIdleInstallState) -> bool {
    state.update_ready
        && !state.media_active
        && !state.downloads_active
        && state.idle_seconds.is_some_and(|seconds| seconds.is_finite() && seconds >= IDLE_INSTALL_DELAY_SECONDS)
}

/// [`IDLE_INSTALL_DELAY_SECONDS`] for Swift.
#[uniffi::export(name = "core_idle_install_delay_seconds")]
pub fn idle_install_delay_seconds() -> f64 {
    IDLE_INSTALL_DELAY_SECONDS
}

/// [`IDLE_INSTALL_CHECK_SECONDS`] for Swift.
#[uniffi::export(name = "core_idle_install_check_seconds")]
pub fn idle_install_check_seconds() -> f64 {
    IDLE_INSTALL_CHECK_SECONDS
}

#[cfg(test)]
mod tests {
    use super::*;

    fn state(update_ready: bool, idle_seconds: Option<f64>, media_active: bool) -> CoreIdleInstallState {
        CoreIdleInstallState { update_ready, idle_seconds, media_active, downloads_active: false }
    }

    #[test]
    fn installs_after_a_minute_of_idle_with_nothing_playing() {
        assert!(idle_install_due(state(true, Some(60.0), false)));
        assert!(idle_install_due(state(true, Some(3600.0), false)));
    }

    #[test]
    fn waits_while_in_use_for_a_short_lock_or_without_an_update() {
        assert!(!idle_install_due(state(true, None, false)));
        assert!(!idle_install_due(state(true, Some(59.0), false)));
        assert!(!idle_install_due(state(false, Some(600.0), false)));
        assert!(!idle_install_due(state(true, Some(f64::NAN), false)));
        assert!(!idle_install_due(state(true, Some(f64::INFINITY), false)));
    }

    #[test]
    fn never_installs_while_media_plays_or_a_download_runs() {
        assert!(!idle_install_due(state(true, Some(600.0), true)));
        let downloading = CoreIdleInstallState { downloads_active: true, ..state(true, Some(600.0), false) };
        assert!(!idle_install_due(downloading));
    }
}
