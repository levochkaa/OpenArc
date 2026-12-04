//! The GPUI shell as its own executable, for Windows and Linux (docs/gpui-shell.md). It also runs
//! CEF's other processes: CEF starts them from this executable with a `--type` argument.

use std::path::PathBuf;

use openarc_shell::{CefSettings, LaunchOptions};

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let executable = std::env::current_exe().ok();
    let data = data_directory();
    let options = LaunchOptions {
        engine: Default::default(),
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

/// OpenArc's data folder: `%LOCALAPPDATA%\OpenArc` on Windows, `$XDG_DATA_HOME/openarc` elsewhere.
/// `OPENARC_DATA_DIR` replaces it, as an isolated copy for checks does.
fn data_directory() -> PathBuf {
    if let Some(directory) = std::env::var_os("OPENARC_DATA_DIR") {
        return PathBuf::from(directory);
    }
    if cfg!(windows) {
        if let Some(local) = std::env::var_os("LOCALAPPDATA") {
            return PathBuf::from(local).join("OpenArc");
        }
    }
    if let Some(data) = std::env::var_os("XDG_DATA_HOME") {
        return PathBuf::from(data).join("openarc");
    }
    let home = std::env::var_os("HOME").map(PathBuf::from).unwrap_or_default();
    home.join(".local/share/openarc")
}
