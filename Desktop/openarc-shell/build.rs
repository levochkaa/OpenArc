//! The sync server a Windows or Linux build ships with: `OPENARC_SYNC_BASE_URL` in `project.yml`, the build setting
//! the Mac app carries in its Info.plist, so every platform signs in to the same server. Empty there, a build has no
//! accounts and no sync (`account::base_url`).

use std::path::Path;

fn main() {
    // Cargo runs build scripts in the package folder. Keep its dependency relative so a
    // build cache moved between checkouts cannot keep watching the previous project.
    let project = Path::new("../../project.yml");
    println!("cargo:rerun-if-changed={}", project.display());
    let server = std::fs::read_to_string(project)
        .unwrap_or_default()
        .lines()
        .find_map(|line| {
            let value = line.trim().strip_prefix("OPENARC_SYNC_BASE_URL")?.strip_prefix(':')?;
            Some(value.trim().trim_matches('"').to_owned())
        })
        .unwrap_or_default();
    println!("cargo:rustc-env=OPENARC_PACKAGED_SYNC_BASE_URL={server}");
}
