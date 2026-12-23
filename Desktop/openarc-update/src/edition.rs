//! Release editions (docs/releasing.md#editions): the same app with other engines beside it. An edition is what the
//! app's folder holds, `chrome-engine` and `ladybird`, so nothing else has to record it. Every edition also runs the
//! system's web view (WebView2, WebKitGTK), the `webkit` edition's only engine.

use std::path::{Path, PathBuf};

/// The editions, the default first.
pub const EDITIONS: [&str; 4] = [DEFAULT_EDITION, "full", "ladybird", "webkit"];
/// What the website offers, the package repositories install as `openarc` and the Microsoft Store carries.
pub const DEFAULT_EDITION: &str = "chrome";

/// The edition whose engines lie in `directory`, the program's folder.
pub fn edition_of(directory: &Path) -> &'static str {
    let holds = |path: &str| directory.join(format!("{path}{}", std::env::consts::EXE_SUFFIX)).is_file();
    match (holds("chrome-engine/chrome"), holds("ladybird/bin/openarc-ladybird")) {
        (true, true) => "full",
        (true, false) => "chrome",
        (false, true) => "ladybird",
        (false, false) => "webkit",
    }
}

/// The program's folder: the executable's, or its parent for the Chrome engine's process in `chrome-engine`.
pub(crate) fn app_directory() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    if directory.file_name().is_some_and(|name| name.eq_ignore_ascii_case("chrome-engine")) {
        return directory.parent().map(Path::to_path_buf);
    }
    Some(directory.to_path_buf())
}

/// The edition this install is, which updates keep unless Settings picks another. Read once: an update replaces the
/// folder under a running app.
pub fn installed_edition() -> &'static str {
    static EDITION: std::sync::OnceLock<&str> = std::sync::OnceLock::new();
    EDITION.get_or_init(|| app_directory().map_or(DEFAULT_EDITION, |directory| edition_of(&directory)))
}

/// The editions releases carry for this processor and install: Ladybird is built for x64 alone, and Arch, Nix and
/// Flatpak package the default edition alone.
pub fn offered_editions() -> &'static [&'static str] {
    #[cfg(target_os = "linux")]
    if crate::linux::single_edition() {
        return &[DEFAULT_EDITION];
    }
    if cfg!(target_arch = "aarch64") { &[DEFAULT_EDITION, "webkit"] } else { &EDITIONS }
}

/// The edition updates install: the stored choice where releases carry it, else the installed one.
pub fn resolve_edition(stored: Option<&str>, installed: &'static str) -> &'static str {
    offered_editions().iter().copied().find(|edition| Some(*edition) == stored).unwrap_or(installed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_engines_beside_the_program_name_the_edition() {
        let root = std::env::temp_dir().join(format!("openarc-edition-{}", std::process::id()));
        std::fs::remove_dir_all(&root).ok();
        for (edition, files) in [
            ("webkit", &[][..]),
            ("chrome", &["chrome-engine/chrome"][..]),
            ("ladybird", &["ladybird/bin/openarc-ladybird"][..]),
            ("full", &["chrome-engine/chrome", "ladybird/bin/openarc-ladybird"][..]),
        ] {
            let folder = root.join(edition);
            std::fs::create_dir_all(&folder).unwrap();
            for file in files {
                let path = folder.join(format!("{file}{}", std::env::consts::EXE_SUFFIX));
                std::fs::create_dir_all(path.parent().unwrap()).unwrap();
                std::fs::write(path, b"").unwrap();
            }
            assert_eq!(edition_of(&folder), edition);
        }
        std::fs::remove_dir_all(&root).ok();
    }

    #[test]
    fn a_choice_no_release_carries_keeps_the_installed_edition() {
        assert_eq!(resolve_edition(None, "full"), "full");
        assert_eq!(resolve_edition(Some("webkit"), "chrome"), "webkit");
        assert_eq!(resolve_edition(Some("cef"), "chrome"), "chrome");
        let ladybird = resolve_edition(Some("ladybird"), "chrome");
        assert_eq!(ladybird, if cfg!(target_arch = "aarch64") { "chrome" } else { "ladybird" });
    }
}
