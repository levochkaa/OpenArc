//! The GPUI shell as its own executable, for Windows and Linux (docs/gpui-shell.md). It also runs
//! CEF's other processes: CEF starts them from this executable with a `--type` argument.

use openarc_shell::{CefSettings, EngineChoice, LaunchOptions, data_directory};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    // `openarc mcp`, `openarc tabs` and the rest of the command line agents run, as the Mac app's `openarc` tool.
    if let Some(code) = openarc_shell::agent::client::run(&args[1.min(args.len())..]) {
        std::process::exit(code);
    }
    let executable = std::env::current_exe().ok();
    let data = data_directory();
    // `--openarc-engine=chrome` runs OpenArc's Chrome engine from `chrome-engine` beside this executable instead of
    // CEF.
    let engine = if args.iter().any(|arg| arg == "--openarc-engine=chrome") {
        let directory = executable.as_deref().and_then(|path| path.parent()).map(|path| path.join("chrome-engine"));
        let binary = directory.unwrap_or_default().join(if cfg!(windows) { "chrome.exe" } else { "chrome" });
        EngineChoice::Chrome { framework_binary: binary.to_string_lossy().into_owned(), arguments: Vec::new() }
    } else {
        EngineChoice::Cef
    };
    let options = LaunchOptions {
        engine,
        cef: CefSettings {
            framework_dir: None,
            main_bundle: None,
            browser_subprocess: executable.map(|path| path.to_string_lossy().into_owned()),
            root_cache: data.join("CEF").to_string_lossy().into_owned(),
            cache: data.join("CEF").join("Default").to_string_lossy().into_owned(),
            locale: None,
        },
        session_directory: Some(data.join("Session")),
        args,
    };
    std::process::exit(openarc_shell::run(options));
}
