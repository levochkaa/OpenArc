//! Windows: an update is the next per-user installer (`script/windows/installer.nsi`). It runs silently once the app
//! has quit, waits for the app's files to come free, puts the new build into the same folder and the same registry
//! entries, and, when asked, starts the app again with the switches this launch had.

use std::{
    os::windows::process::CommandExt as _,
    path::{Path, PathBuf},
};

use anyhow::{Context, Result};

use crate::Staged;

/// The folder the installer put the app in: the executable's, or its parent for the Chrome engine's `chrome.exe`
/// in `chrome-engine`.
fn install_directory() -> Option<PathBuf> {
    let executable = std::env::current_exe().ok()?;
    let directory = executable.parent()?;
    let installed = |directory: &Path| directory.join("uninstall.exe").is_file().then(|| directory.to_path_buf());
    if directory.file_name().is_some_and(|name| name.eq_ignore_ascii_case("chrome-engine")) {
        return directory.parent().and_then(installed);
    }
    installed(directory)
}

/// The installer, for an installed app; nothing for a build run from where it was built, which updates by hand.
pub fn asset_kinds() -> &'static [&'static str] {
    if install_directory().is_some() { &["exe"] } else { &[] }
}

/// A per-user install's folder is the user's own.
pub fn can_install_in_place() -> bool {
    install_directory().is_some()
}

/// The switches a relaunch keeps: a check's copy stays the same copy.
fn relaunch_arguments() -> Vec<String> {
    std::env::args()
        .skip(1)
        .filter(|argument| {
            argument.starts_with("--runtime-suffix=")
                || argument.starts_with("--openarc-shell-log")
                || argument == "--no-activate"
                || argument == "--use-mock-keychain"
        })
        .collect()
}

/// A command line's argument, quoted as Windows' own parser reads it back.
fn quote(argument: &str) -> String {
    if !argument.is_empty() && !argument.contains([' ', '\t', '"']) {
        return argument.to_owned();
    }
    let mut quoted = String::from('"');
    let mut backslashes = 0;
    for character in argument.chars() {
        match character {
            '\\' => backslashes += 1,
            '"' => {
                quoted.push_str(&"\\".repeat(backslashes * 2 + 1));
                quoted.push('"');
                backslashes = 0;
                continue;
            }
            _ => {}
        }
        if character != '\\' {
            quoted.push_str(&"\\".repeat(backslashes));
            backslashes = 0;
            quoted.push(character);
        }
    }
    quoted.push_str(&"\\".repeat(backslashes * 2));
    quoted.push('"');
    quoted
}

/// Starts the installer of `staged`, which waits for this process to end. With `relaunch` it starts the app again
/// afterwards, with the switches it reads from `relaunch.txt` beside itself.
pub fn install(staged: &Staged, relaunch: bool) -> Result<()> {
    staged.verify()?;
    let directory = install_directory().context("this build was not installed by the installer")?;
    let relaunch_file = staged.path.with_file_name("relaunch.txt");
    if relaunch {
        let line = relaunch_arguments().iter().map(|argument| quote(argument)).collect::<Vec<_>>().join(" ");
        std::fs::write(&relaunch_file, line).context("cannot write the relaunch's switches")?;
    } else {
        std::fs::remove_file(&relaunch_file).ok();
    }
    const DETACHED_PROCESS: u32 = 0x0000_0008;
    const CREATE_NEW_PROCESS_GROUP: u32 = 0x0000_0200;
    let mut command = std::process::Command::new(&staged.path);
    command.args(["/S", "/UPDATE"]);
    if relaunch {
        command.arg("/RELAUNCH");
    }
    // NSIS reads the folder from the last argument, unquoted, spaces and all.
    command.raw_arg(format!("/D={}", directory.display()));
    command
        .creation_flags(DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP)
        .spawn()
        .with_context(|| format!("cannot start {}", staged.path.display()))?;
    log::info!("started the installer of {} ({}) for {}", staged.version, staged.build, directory.display());
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn arguments_are_quoted_as_windows_reads_them() {
        assert_eq!(super::quote("--no-activate"), "--no-activate");
        assert_eq!(super::quote("--runtime-suffix=a b"), "\"--runtime-suffix=a b\"");
        assert_eq!(super::quote("C:\\a b\\"), "\"C:\\a b\\\\\"");
        assert_eq!(super::quote("say \"hi\""), "\"say \\\"hi\\\"\"");
    }
}
