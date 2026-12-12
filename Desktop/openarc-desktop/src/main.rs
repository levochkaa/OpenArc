//! The program for Windows and Linux (docs/gpui-shell.md): it starts OpenArc's Chrome engine from `chrome-engine`
//! beside it, which loads the shell's library (`openarc_chrome_shell`) and runs the process; in a bundle without the
//! Chrome engine it runs the shell itself on the system's web view, on GPUI's own loop. It also answers the command
//! line agents run (`openarc mcp`, `openarc tabs`).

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

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // The command line's own words (`--version`, the agents' commands and their help) answer in the console.
    if args
        .get(1)
        .is_some_and(|arg| !arg.starts_with('-') || ["--version", "--help", "-h", "--json"].contains(&arg.as_str()))
    {
        attach_console();
    }
    if args.get(1).is_some_and(|arg| arg == "--version") {
        println!("OpenArc {} ({})", openarc_update::VERSION, openarc_update::BUILD);
        return;
    }
    // `openarc mcp`, `openarc tabs` and the rest of the command line agents run, as the Mac app's `openarc` tool.
    if let Some(code) = openarc_shell::agent::client::run(&args[1.min(args.len())..]) {
        std::process::exit(code);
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
    // `--openarc-engine=webkit` or `ladybird` opens pages there beside the Chrome engine, as Settings can.
    let engine = if binary.exists() {
        EngineChoice::Chrome { framework_binary: binary.to_string_lossy().into_owned(), arguments: Vec::new() }
    } else {
        EngineChoice::WebKit
    };
    let options =
        LaunchOptions { engine, profile: ProfilePaths::default(), session_directory: Some(data.join("Session")), args };
    std::process::exit(openarc_shell::run(options));
}
