//! Windows: an update is the next per-user installer (`script/windows/installer.nsi`). It runs silently once the app
//! has quit, waits for the app's files to come free, puts the new build into the same folder and the same registry
//! entries, and, when asked, starts the app again with the switches this launch had.
//!
//! While an installer replaces the files it holds a mutex. A launch of the app then would run a program half old and
//! half new and keep files open that are about to be written: it leaves its arguments for the installer instead,
//! which starts the app with them when it is done ([`launch_after_install`]).

use std::{
    os::windows::ffi::OsStrExt as _,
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

/// The app id, which names the data folder and the installer's mutex; a test install has its own (`OPENARC_APP_ID`).
fn app_id() -> &'static str {
    option_env!("OPENARC_APP_ID").unwrap_or("OpenArc")
}

/// Whether an installer is replacing the app's files now: it holds this mutex from before it waits for the files
/// until it is done with them.
fn installing() -> bool {
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE},
    };
    let name: Vec<u16> = format!("Local\\{}-Install", app_id()).encode_utf16().chain([0]).collect();
    // SAFETY: a NUL-terminated name; the handle opened is closed at once.
    unsafe {
        let mutex = OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, 0, name.as_ptr());
        if mutex.is_null() {
            return false;
        }
        CloseHandle(mutex);
    }
    true
}

/// The longest line the installer reads back whole.
const LAUNCH_REQUEST_LIMIT: usize = 900;

/// A launch's arguments (the program first) as the line the installer starts the app with: UTF-16, as it reads
/// it. Arguments too long for it are dropped, and the app starts without them.
fn launch_request(arguments: &[String]) -> Vec<u8> {
    let line = arguments.iter().skip(1).map(|argument| quote(argument)).collect::<Vec<_>>().join(" ");
    let units: Vec<u16> = line.encode_utf16().collect();
    let units = if units.len() > LAUNCH_REQUEST_LIMIT { Vec::new() } else { units };
    units.into_iter().flat_map(u16::to_le_bytes).collect()
}

/// Call when no OpenArc runs on the profile to take the launch. True while an installer is replacing the app's
/// files: the launch's arguments wait in `launch-after-install.txt` in the data folder, the installer starts the
/// app with them when it is done, and the caller ends at once, so that its own program file comes free.
pub fn launch_after_install(arguments: &[String]) -> bool {
    if !installing() {
        return false;
    }
    if let Some(local) = std::env::var_os("LOCALAPPDATA") {
        let folder = PathBuf::from(local).join(app_id());
        std::fs::create_dir_all(&folder).ok();
        std::fs::write(folder.join("launch-after-install.txt"), launch_request(arguments)).ok();
    }
    true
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
    start_installer(&staged.path, &directory, relaunch)
        .with_context(|| format!("cannot start {}", staged.path.display()))?;
    log::info!("started the installer of {} ({}) for {}", staged.version, staged.build, directory.display());
    Ok(())
}

fn installer_command(path: &Path, directory: &Path, relaunch: bool) -> Vec<u16> {
    let mut command = std::ffi::OsString::from("\"");
    command.push(path);
    command.push("\" /S /UPDATE");
    if relaunch {
        command.push(" /RELAUNCH");
    }
    // NSIS reads the folder from the last argument, unquoted, spaces and all.
    command.push(" /D=");
    command.push(directory);
    command.encode_wide().chain([0]).collect()
}

fn start_installer(path: &Path, directory: &Path, relaunch: bool) -> std::io::Result<()> {
    use std::ptr::null;
    use windows_sys::Win32::{
        Foundation::CloseHandle,
        System::Threading::{
            CREATE_NEW_PROCESS_GROUP, CreateProcessW, DETACHED_PROCESS, PROCESS_INFORMATION, STARTUPINFOW,
        },
    };

    let executable: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    let mut command = installer_command(path, directory, relaunch);
    let startup = STARTUPINFOW { cb: size_of::<STARTUPINFOW>() as u32, ..Default::default() };
    let mut process = PROCESS_INFORMATION::default();
    // Inheriting handles from the browser keeps chrome.dll open inside Setup itself.
    // SAFETY: both strings are NUL-terminated and the command buffer is writable. The
    // process receives the current environment but no handles, including standard I/O.
    unsafe {
        if CreateProcessW(
            executable.as_ptr(),
            command.as_mut_ptr(),
            null(),
            null(),
            0,
            DETACHED_PROCESS | CREATE_NEW_PROCESS_GROUP,
            null(),
            null(),
            &startup,
            &mut process,
        ) == 0
        {
            return Err(std::io::Error::last_os_error());
        }
        CloseHandle(process.hThread);
        CloseHandle(process.hProcess);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    #[test]
    fn nsis_reads_the_whole_destination_including_spaces() {
        let app = std::path::Path::new(r"C:\Тест 1\setup.exe");
        let folder = std::path::Path::new(r"C:\Open Arc");
        for (relaunch, flag) in [(false, ""), (true, " /RELAUNCH")] {
            let command = super::installer_command(app, folder, relaunch);
            assert_eq!(
                String::from_utf16(&command).unwrap(),
                format!("\"C:\\Тест 1\\setup.exe\" /S /UPDATE{flag} /D=C:\\Open Arc\0")
            );
        }
    }

    #[test]
    fn a_held_launch_leaves_its_arguments_as_the_installer_reads_them() {
        let arguments = ["openarc.exe", "https://example.com/a b", "--new-window"].map(str::to_owned);
        let expected: Vec<u8> =
            "\"https://example.com/a b\" --new-window".encode_utf16().flat_map(u16::to_le_bytes).collect();
        assert_eq!(super::launch_request(&arguments), expected);
        assert!(super::launch_request(&["openarc.exe".to_owned()]).is_empty());
        // A line the installer would cut short starts the app without arguments.
        let long = ["openarc.exe".to_owned(), format!("https://example.com/{}", "a".repeat(1000))];
        assert!(super::launch_request(&long).is_empty());
    }

    #[test]
    fn arguments_are_quoted_as_windows_reads_them() {
        assert_eq!(super::quote("--no-activate"), "--no-activate");
        assert_eq!(super::quote("--runtime-suffix=a b"), "\"--runtime-suffix=a b\"");
        assert_eq!(super::quote("C:\\a b\\"), "\"C:\\a b\\\\\"");
        assert_eq!(super::quote("say \"hi\""), "\"say \\\"hi\\\"\"");
    }
}
