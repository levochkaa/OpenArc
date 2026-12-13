//! Whether nobody uses the computer now, for updates that install while it is idle (Windows, Linux; the Mac app
//! watches the screen saver and the lock itself, `BrowserIdleMonitor`): the screen saver runs or the session is
//! locked. Blocking, for a background thread: on Linux it asks the desktop over D-Bus.

/// The screen saver runs or the screen is locked; false where it cannot tell.
pub fn computer_idle() -> bool {
    #[cfg(windows)]
    return windows::screen_saver_running() || windows::locked();
    #[cfg(target_os = "linux")]
    return linux::idle();
    #[cfg(not(any(windows, target_os = "linux")))]
    false
}

#[cfg(windows)]
mod windows {
    use windows_sys::Win32::{
        System::RemoteDesktop::{
            WTS_CURRENT_SERVER_HANDLE, WTS_CURRENT_SESSION, WTS_SESSIONSTATE_LOCK, WTSFreeMemory, WTSINFOEXW,
            WTSQuerySessionInformationW, WTSSessionInfoEx,
        },
        UI::WindowsAndMessaging::{SPI_GETSCREENSAVERRUNNING, SystemParametersInfoW},
    };

    pub(super) fn screen_saver_running() -> bool {
        let mut running = 0i32;
        // SAFETY: SPI_GETSCREENSAVERRUNNING writes one BOOL to the pointer.
        let read = unsafe { SystemParametersInfoW(SPI_GETSCREENSAVERRUNNING, 0, (&raw mut running).cast(), 0) };
        read != 0 && running != 0
    }

    /// A secure desktop can also be a UAC prompt. Only a confirmed lock of our session counts.
    pub(super) fn locked() -> bool {
        let mut buffer = std::ptr::null_mut();
        let mut bytes = 0;
        // SAFETY: WTS returns its own allocation. Check the size and level before reading the union, and
        // release every successful query, even if Windows returned a layout we do not recognize.
        unsafe {
            if WTSQuerySessionInformationW(
                WTS_CURRENT_SERVER_HANDLE,
                WTS_CURRENT_SESSION,
                WTSSessionInfoEx,
                &mut buffer,
                &mut bytes,
            ) == 0
                || buffer.is_null()
            {
                return false;
            }
            let info = buffer.cast::<WTSINFOEXW>();
            let locked = bytes as usize >= size_of::<WTSINFOEXW>()
                && (*info).Level == 1
                && (*info).Data.WTSInfoExLevel1.SessionFlags == WTS_SESSIONSTATE_LOCK as i32;
            WTSFreeMemory(buffer.cast());
            locked
        }
    }
}

#[cfg(target_os = "linux")]
mod linux {
    /// The desktop's screen saver interface (GNOME's, then the freedesktop one KDE, Xfce, Cinnamon and MATE answer),
    /// then logind's record of a locked session, which GNOME and KDE keep.
    pub(super) fn idle() -> bool {
        let screen_saver = |destination: &str, path: &str, interface: &str| {
            gdbus(&[
                "--session",
                "--dest",
                destination,
                "--object-path",
                path,
                "--method",
                &format!("{interface}.GetActive"),
            ])
            .is_some_and(|answer| super::answer_is_true(&answer))
        };
        screen_saver("org.gnome.ScreenSaver", "/org/gnome/ScreenSaver", "org.gnome.ScreenSaver")
            || screen_saver(
                "org.freedesktop.ScreenSaver",
                "/org/freedesktop/ScreenSaver",
                "org.freedesktop.ScreenSaver",
            )
            || gdbus(&[
                "--system",
                "--dest",
                "org.freedesktop.login1",
                "--object-path",
                "/org/freedesktop/login1/session/auto",
                "--method",
                "org.freedesktop.DBus.Properties.Get",
                "org.freedesktop.login1.Session",
                "LockedHint",
            ])
            .is_some_and(|answer| super::answer_is_true(&answer))
    }

    fn gdbus(arguments: &[&str]) -> Option<String> {
        let output = std::process::Command::new("gdbus")
            .arg("call")
            .args(arguments)
            .args(["--timeout", "2"])
            .stdin(std::process::Stdio::null())
            .stderr(std::process::Stdio::null())
            .output()
            .ok()?;
        output.status.success().then(|| String::from_utf8_lossy(&output.stdout).into_owned())
    }
}

/// Whether `gdbus call`'s printed answer is a true boolean: `(true,)` from a method, `(<true>,)` from a property.
#[cfg(any(target_os = "linux", test))]
fn answer_is_true(answer: &str) -> bool {
    let inner = answer.trim().trim_start_matches('(').trim_end_matches(')').trim_end_matches(',');
    inner.trim().trim_start_matches('<').trim_end_matches('>') == "true"
}

#[cfg(test)]
mod tests {
    #[test]
    fn reads_gdbus_booleans() {
        assert!(super::answer_is_true("(true,)\n"));
        assert!(super::answer_is_true("(<true>,)\n"));
        assert!(!super::answer_is_true("(false,)\n"));
        assert!(!super::answer_is_true("(<false>,)"));
        assert!(!super::answer_is_true(""));
    }
}
