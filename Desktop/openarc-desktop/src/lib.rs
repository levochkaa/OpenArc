//! The GPUI shell's library entries.
//!
//! - macOS: `main()` in `Sources/Browser/BrowserMain.mm` loads this library from the bundle's Frameworks folder
//!   when the app starts with `--openarc-ui=gpui` and hands the process to [`openarc_desktop_main`].
//! - Windows and Linux: OpenArc's Chrome engine loads it (`--openarc-shell`) and calls `openarc_shell_attach`.

use std::ffi::{CStr, c_char, c_int};

use openarc_shell::{CefSettings, EngineChoice, LaunchOptions};

/// Where the Mac app keeps CEF and the profile, as `BrowserRuntimeConfiguration` decides.
#[repr(C)]
pub struct OpenArcDesktopPaths {
    pub framework_dir: *const c_char,
    pub main_bundle: *const c_char,
    pub root_cache: *const c_char,
    pub cache: *const c_char,
    pub session_directory: *const c_char,
    /// The Chrome engine's framework binary when the launch runs on it, null for CEF.
    pub chrome_framework: *const c_char,
    /// The arguments `ChromeMain` gets.
    pub chrome_argc: c_int,
    pub chrome_argv: *const *const c_char,
}

fn text(value: *const c_char) -> Option<String> {
    // SAFETY: the app passes NUL-terminated strings or null.
    (!value.is_null()).then(|| unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned())
}

/// Windows and Linux: starts the shell inside Chrome's process, on its UI thread, with the engine's page table
/// (`Chromium/engine/openarc/openarc_embed.h`). Returns 0 when the shell runs.
///
/// # Safety
///
/// `api` is the engine's table, alive for the process; `argv` holds `argc` NUL-terminated strings.
#[cfg(not(target_os = "macos"))]
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openarc_shell_attach(
    api: *const openarc_chrome::embed::Api,
    argc: c_int,
    argv: *const *const c_char,
) -> c_int {
    // SAFETY: the engine passes its live table.
    if !unsafe { openarc_chrome::embed::install(api) } {
        return 2;
    }
    let args: Vec<String> = (0..argc.max(0) as usize)
        // SAFETY: the caller passes `argc` strings.
        .filter_map(|index| text(unsafe { *argv.add(index) }))
        .collect();
    openarc_chrome::set_process_args(args.clone());
    openarc_shell::attach_to_chrome(args)
}

/// Runs the GPUI shell in this process until it quits and returns the exit code.
///
/// # Safety
///
/// `argv` holds `argc` NUL-terminated strings; `paths` points to live strings or nulls. Call on the main
/// thread before anything made `NSApp`.
#[unsafe(no_mangle)]
pub unsafe extern "C" fn openarc_desktop_main(
    argc: c_int,
    argv: *const *const c_char,
    paths: *const OpenArcDesktopPaths,
) -> c_int {
    let args = (0..argc.max(0) as usize)
        // SAFETY: the caller passes `argc` strings.
        .filter_map(|index| text(unsafe { *argv.add(index) }))
        .collect();
    // SAFETY: the caller passes a live struct.
    let paths = unsafe { &*paths };
    let engine = match text(paths.chrome_framework) {
        Some(framework_binary) => EngineChoice::Chrome {
            framework_binary,
            arguments: (0..paths.chrome_argc.max(0) as usize)
                // SAFETY: the caller passes `chrome_argc` strings.
                .filter_map(|index| text(unsafe { *paths.chrome_argv.add(index) }))
                .collect(),
        },
        None => EngineChoice::Cef,
    };
    let options = LaunchOptions {
        args,
        engine,
        cef: CefSettings {
            framework_dir: text(paths.framework_dir),
            main_bundle: text(paths.main_bundle),
            browser_subprocess: None,
            root_cache: text(paths.root_cache).unwrap_or_default(),
            cache: text(paths.cache).unwrap_or_default(),
            locale: None,
        },
        session_directory: text(paths.session_directory).map(Into::into),
    };
    openarc_shell::run(options)
}
