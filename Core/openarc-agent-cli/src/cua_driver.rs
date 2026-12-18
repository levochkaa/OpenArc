//! Cua Driver (github.com/trycua/cua), a separate app that sees and controls the computer's other apps with its own
//! permissions. OpenArc does not carry it: `openarc computer` runs it and the chat connects its MCP server
//! (`openarc-chat.ts`) where it is installed; without it, both point the person to its installer.

use std::path::{Path, PathBuf};

/// Where the person reads about the driver and installs it.
pub const DOCS: &str = "https://cua.ai/docs/cua-driver";

/// Cua Driver's executable when it is installed: where its installer puts it, or on the inherited `PATH` outside the
/// Mac, where the app with its permissions is the only copy that counts.
pub fn find(os: &str, home: &Path, inherited: &[(String, String)], exists: impl Fn(&Path) -> bool) -> Option<PathBuf> {
    let variable =
        |name: &str| inherited.iter().find(|(key, _)| key.eq_ignore_ascii_case(name)).map(|(_, value)| value.as_str());
    let windows = os == "windows";
    let program = if windows { "cua-driver.exe" } else { "cua-driver" };
    let mut candidates = Vec::new();
    match os {
        "macos" => {
            let bundle = Path::new("CuaDriver.app/Contents/MacOS/cua-driver");
            candidates.extend([Path::new("/Applications").join(bundle), home.join("Applications").join(bundle)]);
        }
        "windows" => {
            if let Some(local) = variable("LOCALAPPDATA") {
                let folder = ["Programs", "trycua", "cua-driver-rs", "bin"]
                    .iter()
                    .fold(PathBuf::from(local), |path, part| path.join(part));
                candidates.push(folder.join(program));
            }
        }
        _ => candidates.push(home.join(".local/bin").join(program)),
    }
    if os != "macos" {
        let separator = if windows { ';' } else { ':' };
        let folders = variable("PATH").unwrap_or_default().split(separator).filter(|folder| !folder.is_empty());
        candidates.extend(folders.map(|folder| Path::new(folder).join(program)));
    }
    candidates.into_iter().find(|path| exists(path))
}

/// The driver on this machine, from this process's environment.
pub fn installed() -> Option<PathBuf> {
    let inherited: Vec<(String, String)> = std::env::vars().collect();
    let home = std::env::var_os("HOME").or_else(|| std::env::var_os("USERPROFILE")).unwrap_or_default();
    find(std::env::consts::OS, Path::new(&home), &inherited, Path::is_file)
}

/// `openarc computer`'s driver for the Swift tool: its path, when installed.
#[uniffi::export(name = "core_agent_cli_computer_driver")]
pub fn installed_path() -> Option<String> {
    installed().map(|path| path.to_string_lossy().into_owned())
}

/// What `openarc computer` says on this machine when the driver is missing.
#[uniffi::export(name = "core_agent_cli_computer_missing")]
pub fn missing_here() -> String {
    missing(std::env::consts::OS)
}

/// What `openarc computer` says when the driver is missing: what it is and how to install it on `os`.
pub fn missing(os: &str) -> String {
    let install = if os == "windows" {
        "In PowerShell:\n\n    irm https://cua.ai/driver/install.ps1 | iex"
    } else {
        "In a terminal:\n\n    /bin/bash -c \"$(curl -fsSL https://cua.ai/driver/install.sh)\""
    };
    format!(
        "openarc computer runs Cua Driver, a separate app that controls the other apps with its own permissions, \
and it is not installed. Install it from {DOCS}. {install}\n"
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cua_driver_is_found_where_its_installer_puts_it() {
        let home = Path::new("/home/me");
        let found = |os: &str, inherited: &[(String, String)], installed: &[&str]| {
            find(os, home, inherited, |path| installed.iter().any(|file| path == Path::new(file)))
        };
        let app = "/Applications/CuaDriver.app/Contents/MacOS/cua-driver";
        assert_eq!(found("macos", &[], &[app]), Some(PathBuf::from(app)));
        let own = "/home/me/Applications/CuaDriver.app/Contents/MacOS/cua-driver";
        assert_eq!(found("macos", &[], &[own]), Some(PathBuf::from(own)));
        // The Mac's app holds the driver's permissions; a copy on PATH does not.
        let path = vec![("PATH".to_owned(), "/usr/local/bin".to_owned())];
        assert_eq!(found("macos", &path, &["/usr/local/bin/cua-driver"]), None);
        assert_eq!(
            found("linux", &path, &["/home/me/.local/bin/cua-driver"]),
            Some("/home/me/.local/bin/cua-driver".into())
        );
        assert_eq!(found("linux", &path, &["/usr/local/bin/cua-driver"]), Some("/usr/local/bin/cua-driver".into()));
        assert_eq!(found("linux", &[], &[]), None);
        let windows = vec![
            ("LocalAppData".to_owned(), "C:/Users/me/AppData/Local".to_owned()),
            ("Path".to_owned(), "C:/Windows;C:/Tools".to_owned()),
        ];
        let installed = Path::new("C:/Users/me/AppData/Local/Programs/trycua/cua-driver-rs/bin/cua-driver.exe");
        assert_eq!(found("windows", &windows, &[installed.to_str().unwrap()]), Some(installed.to_owned()));
        assert_eq!(found("windows", &windows, &["C:/Tools/cua-driver.exe"]), Some("C:/Tools/cua-driver.exe".into()));
    }

    #[test]
    fn the_missing_driver_names_the_installer_for_the_platform() {
        assert!(missing("macos").contains("curl -fsSL https://cua.ai/driver/install.sh"));
        assert!(missing("windows").contains("irm https://cua.ai/driver/install.ps1 | iex"));
        assert!(missing("linux").contains(DOCS));
    }
}
