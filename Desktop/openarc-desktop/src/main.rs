//! The program for Windows and Linux (docs/gpui-shell.md): it starts OpenArc's Chrome engine from `chrome-engine`
//! beside it, which loads the shell's library (`openarc_chrome_shell`) and runs the process; in a bundle without the
//! Chrome engine it runs the shell itself on the system's web view, on GPUI's own loop. It also answers the command
//! line agents run (`openarc mcp`, `openarc tabs`).

use openarc_shell::{EngineChoice, LaunchOptions, ProfilePaths, data_directory};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if args.get(1).is_some_and(|arg| arg == "--version") {
        println!("OpenArc {} ({})", openarc_update::VERSION, openarc_update::BUILD);
        return;
    }
    // `openarc mcp`, `openarc tabs` and the rest of the command line agents run, as the Mac app's `openarc` tool.
    if let Some(code) = openarc_shell::agent::client::run(&args[1.min(args.len())..]) {
        std::process::exit(code);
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
