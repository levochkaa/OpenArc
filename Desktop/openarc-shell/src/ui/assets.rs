//! The shell's icons, built into the library.

use std::borrow::Cow;

use anyhow::Result;
use gpui::{AssetSource, SharedString};

macro_rules! icons {
    ($($name:literal),* $(,)?) => {
        &[$(($name, include_bytes!(concat!("../../assets/icons/", $name)))),*]
    };
}

const ICONS: &[(&str, &[u8])] = icons![
    "alert-circle.svg",
    "archive.svg",
    "back.svg",
    "backward-end-fill.svg",
    "bolt-fill.svg",
    "bolt.svg",
    "boost.svg",
    "chat.svg",
    "check-circle.svg",
    "checkmark.svg",
    "chevron-down.svg",
    "chevron.svg",
    "close.svg",
    "compose.svg",
    "document.svg",
    "dotted-circle.svg",
    "download.svg",
    "easel.svg",
    "filter.svg",
    "folder.svg",
    "forward-end-fill.svg",
    "forward.svg",
    "globe.svg",
    "history.svg",
    "info.svg",
    "media.svg",
    "mic-fill.svg",
    "mic-slash-fill.svg",
    "mic.svg",
    "more.svg",
    "move.svg",
    "pause-fill.svg",
    "pencil.svg",
    "phone.svg",
    "pip-enter.svg",
    "play-fill.svg",
    "plus.svg",
    "reload.svg",
    "search.svg",
    "send.svg",
    "sidebar.svg",
    "sliders.svg",
    "space.svg",
    "spaces.svg",
    "speaker-fill.svg",
    "speaker-slash-fill.svg",
    "stop-circle.svg",
    "stop.svg",
    "video-fill.svg",
    "video-slash-fill.svg",
    "warning.svg",
];

const WINDOW_CONTROLS: &[(&str, &[u8])] = &[
    ("CloseNormal.svg", include_bytes!("../../assets/window-controls/CloseNormal.svg")),
    ("CloseHovered.svg", include_bytes!("../../assets/window-controls/CloseHovered.svg")),
    ("ClosePressed.svg", include_bytes!("../../assets/window-controls/ClosePressed.svg")),
    ("MinimizeNormal.svg", include_bytes!("../../assets/window-controls/MinimizeNormal.svg")),
    ("MinimizeHovered.svg", include_bytes!("../../assets/window-controls/MinimizeHovered.svg")),
    ("MinimizePressed.svg", include_bytes!("../../assets/window-controls/MinimizePressed.svg")),
    ("FullscreenNormal.svg", include_bytes!("../../assets/window-controls/FullscreenNormal.svg")),
    ("FullscreenHovered.svg", include_bytes!("../../assets/window-controls/FullscreenHovered.svg")),
    ("FullscreenPressed.svg", include_bytes!("../../assets/window-controls/FullscreenPressed.svg")),
];

/// The app icons Settings ▸ Appearance offers, as pictures for Windows and Linux, where the app has no asset catalog to draw
/// them from: the app's own artwork, 128 pixels a side (the standard one 256, for About and Accounts too).
const APP_ICONS: &[(&str, &[u8])] = &[
    ("standard", include_bytes!("../../assets/app-icons/standard.png")),
    ("candy", include_bytes!("../../assets/app-icons/candy.png")),
    ("neon", include_bytes!("../../assets/app-icons/neon.png")),
    ("hologram", include_bytes!("../../assets/app-icons/hologram.png")),
    ("sunset", include_bytes!("../../assets/app-icons/sunset.png")),
    ("sticker", include_bytes!("../../assets/app-icons/sticker.png")),
    ("monochrome", include_bytes!("../../assets/app-icons/monochrome.png")),
    ("hologramMonochrome", include_bytes!("../../assets/app-icons/hologramMonochrome.png")),
];

/// The PNG of the app icon `name` (`standard`, `candy`, …).
#[cfg_attr(target_os = "macos", allow(dead_code))]
pub fn app_icon(name: &str) -> Option<Vec<u8>> {
    APP_ICONS.iter().find(|(icon, _)| *icon == name).map(|(_, png)| png.to_vec())
}

/// The running app's icon as a PNG: the system's on macOS, the one chosen in Settings ▸ Appearance elsewhere.
pub fn application_icon_png(points: f64, scale: f64) -> Option<Vec<u8>> {
    if cfg!(target_os = "macos") {
        openarc_native::settings::application_icon_png(points, scale)
    } else {
        app_icon(super::settings::chosen_app_icon()).or_else(|| app_icon("standard"))
    }
}

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
        if path.starts_with("folder-icon/") {
            return Ok(super::folder_icon::load(path).map(Cow::Owned));
        }
        if path.starts_with("symbols/") {
            return Ok(super::symbols::load(path).map(Cow::Owned));
        }
        if let Some(name) = path.strip_prefix("window-controls/") {
            return Ok(WINDOW_CONTROLS.iter().find(|(file, _)| *file == name).map(|(_, bytes)| Cow::Borrowed(*bytes)));
        }
        let name = path.strip_prefix("icons/").unwrap_or(path);
        Ok(ICONS.iter().find(|(icon, _)| *icon == name).map(|(_, bytes)| Cow::Borrowed(*bytes)))
    }

    fn list(&self, path: &str) -> Result<Vec<SharedString>> {
        Ok(if path.trim_end_matches('/') == "icons" {
            ICONS.iter().map(|(name, _)| format!("icons/{name}").into()).collect()
        } else {
            Vec::new()
        })
    }
}

/// An icon's asset path.
pub fn icon(name: &str) -> SharedString {
    format!("icons/{name}.svg").into()
}
