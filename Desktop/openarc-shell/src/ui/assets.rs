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
