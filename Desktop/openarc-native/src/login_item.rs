//! Opening OpenArc at login: a login item on macOS (`SMAppService`), a desktop file in the person's autostart folder on
//! Linux, as freedesktop.org's autostart specification keeps it. A Flatpak sees neither folder: the shell asks the
//! desktop's background portal there.

/// A windowless check's own answer: the system's takes its time, and the check is no app to open.
#[cfg(target_os = "macos")]
static CHECK: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);

/// Whether the system opens OpenArc at login.
#[cfg(target_os = "macos")]
pub fn is_on() -> bool {
    if cfg!(feature = "ui-check") {
        return CHECK.load(std::sync::atomic::Ordering::Relaxed);
    }
    crate::settings::opens_at_login()
}

/// Starts or stops opening OpenArc at login; false when the system refused.
#[cfg(target_os = "macos")]
pub fn set(on: bool) -> bool {
    if cfg!(feature = "ui-check") {
        CHECK.store(on, std::sync::atomic::Ordering::Relaxed);
        return true;
    }
    crate::settings::set_opens_at_login(on)
}

#[cfg(target_os = "linux")]
pub use linux::{is_on, sandboxed, set};

#[cfg(target_os = "linux")]
mod linux {
    use std::path::{Path, PathBuf};

    use crate::default_browser_linux::{DESKTOP_FILE, config_home, launcher, starts_program};

    fn file() -> PathBuf {
        config_home().join("autostart").join(DESKTOP_FILE)
    }

    /// Whether this copy runs in a Flatpak, whose autostart folder is its own.
    pub fn sandboxed() -> bool {
        Path::new("/.flatpak-info").exists()
    }

    /// Whether the desktop opens OpenArc at login: its entry starts this copy, and the desktop's own list of startup
    /// apps has not switched it off.
    pub fn is_on() -> bool {
        let (Ok(entry), Some(program)) = (std::fs::read_to_string(file()), launcher()) else { return false };
        enabled(&entry) && starts_program(&entry, &program)
    }

    /// Writes the entry or takes it out; false when the folder cannot be written.
    pub fn set(on: bool) -> bool {
        let file = file();
        if !on {
            return match std::fs::remove_file(&file) {
                Ok(()) => true,
                Err(error) => error.kind() == std::io::ErrorKind::NotFound,
            };
        }
        let Some(program) = launcher() else { return false };
        file.parent().is_some_and(|folder| std::fs::create_dir_all(folder).is_ok())
            && std::fs::write(&file, entry(&program)).is_ok()
    }

    fn enabled(entry: &str) -> bool {
        !entry.lines().filter_map(|line| line.split_once('=')).any(|(key, value)| {
            matches!((key.trim(), value.trim()), ("Hidden", "true") | ("X-GNOME-Autostart-enabled", "false"))
        })
    }

    /// `TryExec` keeps the desktop quiet about an entry left behind by a copy that is gone.
    fn entry(program: &Path) -> String {
        format!(
            "[Desktop Entry]\nVersion=1.5\nType=Application\nName=OpenArc\nTryExec={}\nExec={}\nIcon=openarc\n\
             Terminal=false\nStartupWMClass=openarc\n",
            crate::desktop_entry::value(&program.to_string_lossy()),
            crate::desktop_entry::command(program),
        )
    }

    #[cfg(test)]
    mod tests {
        use super::*;

        #[test]
        fn the_entry_starts_this_copy_until_the_desktop_switches_it_off() {
            let program = Path::new("/home/me/My Apps/OpenArc.AppImage");
            let text = entry(program);
            assert!(enabled(&text) && starts_program(&text, program));
            assert!(!starts_program(&text, Path::new("/opt/openarc/openarc")));
            assert!(!enabled(&format!("{text}Hidden=true\n")));
            assert!(!enabled(&format!("{text}X-GNOME-Autostart-enabled=false\n")));
        }
    }
}
