//! A system picker, or a typed path on Linux without a desktop file portal.
use std::{path::PathBuf, process::Command, sync::OnceLock};

/// Cancellation is final. Only a missing or failed picker falls back to entering a path.
pub(crate) async fn choose(
    cx: &mut gpui::AsyncWindowContext,
    options: gpui::PathPromptOptions,
    title: &str,
    message: &str,
) -> Option<Vec<PathBuf>> {
    if cx.background_executor().spawn(async { file_portal_available() }).await {
        let chosen = cx.update(|_, cx| cx.prompt_for_paths(options)).ok()?;
        if let Ok(Ok(paths)) = chosen.await {
            return paths;
        }
    }
    let path = super::prompt_explained(cx, title, message, "").await?;
    let path = path.trim();
    if path.is_empty() {
        return None;
    }
    let path = PathBuf::from(path);
    let expanded = path.strip_prefix("~").ok().and_then(|tail| std::env::home_dir().map(|home| home.join(tail)));
    Some(vec![expanded.unwrap_or(path)])
}

/// Whether GPUI's file dialog can show: a desktop session whose bus offers the desktop portal's file chooser. Outside
/// one (a bare X server) the portal has no display to show its dialog on, and the request would wait forever.
fn file_portal_available() -> bool {
    // Windows and macOS always have their file dialog.
    if !cfg!(target_os = "linux") {
        return true;
    }
    static AVAILABLE: OnceLock<bool> = OnceLock::new();
    *AVAILABLE.get_or_init(|| {
        if std::env::var_os("XDG_CURRENT_DESKTOP").is_none_or(|desktop| desktop.is_empty()) {
            return false;
        }
        let names = |method: &str| {
            Command::new("dbus-send")
                .args(["--session", "--print-reply", "--dest=org.freedesktop.DBus", "/org/freedesktop/DBus"])
                .arg(format!("org.freedesktop.DBus.{method}"))
                .output()
                .map(|output| String::from_utf8_lossy(&output.stdout).into_owned())
                .unwrap_or_default()
        };
        let portal = "org.freedesktop.portal.Desktop";
        names("ListNames").contains(portal) || names("ListActivatableNames").contains(portal)
    })
}
