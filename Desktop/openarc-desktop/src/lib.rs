//! The GPUI shell's entry for the Mac app. `main()` in `Sources/Browser/BrowserMain.mm` loads this
//! library from the bundle's Frameworks folder when the app starts with `--openarc-ui=gpui` and hands
//! the process to [`openarc_desktop_main`].

use std::ffi::{CStr, c_char, c_int};

use openarc_shell::{CefSettings, LaunchOptions};

/// Where the Mac app keeps CEF and the profile, as `BrowserRuntimeConfiguration` decides.
#[repr(C)]
pub struct OpenArcDesktopPaths {
    pub framework_dir: *const c_char,
    pub main_bundle: *const c_char,
    pub root_cache: *const c_char,
    pub cache: *const c_char,
    pub session_directory: *const c_char,
}

fn text(value: *const c_char) -> Option<String> {
    // SAFETY: the app passes NUL-terminated strings or null.
    (!value.is_null()).then(|| unsafe { CStr::from_ptr(value) }.to_string_lossy().into_owned())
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
    let options = LaunchOptions {
        args,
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
