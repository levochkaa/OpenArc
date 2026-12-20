//! The app's version, build number and update key, from `project.yml` (the Mac app's settings), so every platform
//! reports the same numbers. `OPENARC_MARKETING_VERSION`, `OPENARC_BUILD_NUMBER` and `OPENARC_UPDATE_PUBLIC_KEY`
//! replace them, as a test build for the update flow does.

use std::path::Path;

fn main() {
    // Cargo runs build scripts in the package folder. Keep its dependency relative so a
    // build cache moved between checkouts cannot keep watching the previous project.
    let project = Path::new("../../project.yml");
    println!("cargo:rerun-if-changed={}", project.display());
    let text = std::fs::read_to_string(project).unwrap_or_default();
    let setting = |name: &str| {
        text.lines().find_map(|line| {
            let value = line.trim().strip_prefix(name)?.strip_prefix(':')?;
            Some(value.trim().trim_matches('"').to_owned())
        })
    };
    for (variable, setting_name, fallback) in [
        ("OPENARC_MARKETING_VERSION", "MARKETING_VERSION", "0.0.0"),
        ("OPENARC_BUILD_NUMBER", "CURRENT_PROJECT_VERSION", "0"),
        ("OPENARC_UPDATE_PUBLIC_KEY", "OPENARC_SPARKLE_PUBLIC_KEY", ""),
    ] {
        println!("cargo:rerun-if-env-changed={variable}");
        let value = std::env::var(variable)
            .ok()
            .filter(|value| !value.is_empty())
            .or_else(|| setting(setting_name))
            .unwrap_or_else(|| fallback.to_owned());
        println!("cargo:rustc-env={variable}={value}");
    }
}
