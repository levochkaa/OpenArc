//! The Windows and Linux launcher. Chrome loads the shell's library (`openarc_chrome_shell`) and
//! owns the process. For a secondary engine, GPUI runs its own loop. The same program answers
//! command line requests (`openarc mcp`, `openarc tabs`).

// Windows: a desktop program, so starting it from Start or a shortcut shows no console window for its whole life.
#![cfg_attr(windows, windows_subsystem = "windows")]

use openarc_shell::{EngineChoice, LaunchOptions, ProfilePaths, data_directory};

/// Windows: the command line's answers go to the console the program was started from, as a console program's would;
/// a caller that hands it pipes (an agent running `openarc mcp`) keeps them.
#[cfg(windows)]
fn attach_console() {
    const ATTACH_PARENT_PROCESS: u32 = u32::MAX;
    const STD_OUTPUT_HANDLE: u32 = -11i32 as u32;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn AttachConsole(process: u32) -> i32;
        fn GetStdHandle(kind: u32) -> *mut std::ffi::c_void;
    }
    // SAFETY: plain calls without pointers to this process's memory.
    unsafe {
        if GetStdHandle(STD_OUTPUT_HANDLE).is_null() {
            AttachConsole(ATTACH_PARENT_PROCESS);
        }
    }
}

#[cfg(not(windows))]
fn attach_console() {}

/// File associations and desktop links pass the address as the first argument. Decide before
/// parsing commands, since the agent accepts arbitrary method names, including dotted ones.
fn is_command(first: &str) -> bool {
    if first.starts_with('-') {
        return matches!(first, "--headless" | "--version" | "--help" | "-h" | "--json");
    }
    !first.is_empty()
        && !first.contains([':', '/', '\\'])
        && !(first.contains('.') && std::path::Path::new(first).is_file())
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if let Some(first) = args.get(1).filter(|first| is_command(first)) {
        if first != "--headless" {
            attach_console();
        }
        if first == "--version" {
            println!("OpenArc {} ({})", openarc_update::VERSION, openarc_update::BUILD);
            return;
        }
        if let Some(code) = openarc_shell::agent::client::run(&args[1..]) {
            std::process::exit(code);
        }
    }
    // An installed site's app keeps its own data, apart from the browser's (as the Mac app's own runtime suffix
    // keeps it), and runs as a Chrome of its own: its folder in the data folder's `Web App Data`.
    if let Some(app) = openarc_core::web_apps::web_app_bundle_configuration(&args) {
        let folder = data_directory().join("Web App Data").join(&app.identifier);
        // SAFETY: the process has one thread yet; Chrome and the shell in it read the variable.
        unsafe { std::env::set_var("OPENARC_DATA_DIR", folder) };
    }
    let data = data_directory();
    let directory =
        std::env::current_exe().ok().and_then(|path| path.parent().map(|folder| folder.join("chrome-engine")));
    let binary = directory.unwrap_or_default().join(if cfg!(windows) { "chrome.exe" } else { "chrome" });
    // The shell checks launch overrides and stored preferences before starting this engine.
    let engine = if binary.exists() {
        EngineChoice::Chrome { framework_binary: binary.to_string_lossy().into_owned(), arguments: Vec::new() }
    } else {
        EngineChoice::WebKit
    };
    let options =
        LaunchOptions { engine, profile: ProfilePaths::default(), session_directory: Some(data.join("Session")), args };
    std::process::exit(openarc_shell::run(options));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn desktop_targets_start_the_browser() {
        for first in [
            "https://example.test/",
            "file:///C:/Test%20file.html",
            "openarc:settings",
            "about:blank",
            "/tmp/Test file.html",
            "./Test file.html",
            r"C:\Test file.html",
            r"\\server\folder\Test file.html",
            "Cargo.toml",
            "--incognito",
            "--new-window",
            "--openarc-shell-open=https://example.test",
        ] {
            assert!(!is_command(first), "{first}");
        }
    }

    #[test]
    fn agent_verbs_and_console_options_keep_their_arguments() {
        for first in [
            "open",
            "mcp",
            "tabs",
            "space.new",
            "account",
            "serve",
            "service",
            "--headless",
            "--json",
            "--version",
            "-h",
            "--help",
        ] {
            assert!(is_command(first), "{first}");
        }
    }
}
