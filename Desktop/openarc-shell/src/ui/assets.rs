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
    "back.svg",
    "chevron.svg",
    "close.svg",
    "folder.svg",
    "forward.svg",
    "globe.svg",
    "plus.svg",
    "reload.svg",
    "search.svg",
    "sidebar.svg",
    "space.svg",
    "stop.svg",
];

pub struct Assets;

impl AssetSource for Assets {
    fn load(&self, path: &str) -> Result<Option<Cow<'static, [u8]>>> {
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
