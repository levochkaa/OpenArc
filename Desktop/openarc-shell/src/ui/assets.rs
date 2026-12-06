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
    "archive.svg",
    "back.svg",
    "boost.svg",
    "chevron.svg",
    "close.svg",
    "document.svg",
    "download.svg",
    "easel.svg",
    "filter.svg",
    "folder.svg",
    "forward.svg",
    "globe.svg",
    "media.svg",
    "more.svg",
    "move.svg",
    "pencil.svg",
    "phone.svg",
    "plus.svg",
    "reload.svg",
    "search.svg",
    "sidebar.svg",
    "space.svg",
    "spaces.svg",
    "stop.svg",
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
