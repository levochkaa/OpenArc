//! Linux: the AppImage replaces itself; a .deb or .rpm install only hears of an update. Not yet: updates by hand.

use anyhow::{Result, bail};

use crate::Staged;

pub fn asset_kinds() -> &'static [&'static str] {
    &[]
}

pub fn can_install_in_place() -> bool {
    false
}

pub fn install(_staged: &Staged, _relaunch: bool) -> Result<()> {
    bail!("this build installs updates by hand")
}
