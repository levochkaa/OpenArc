//! What the shell's Settings, About and welcome windows need from the system (`shim/openarc_native_settings_mac.m`):
//! the app's stored preferences beyond flags, its pictures, the default browser, open panels and alerts.
//!
//! On macOS the preferences are the app's `NSUserDefaults`, which the AppKit interface reads and writes under the same
//! keys, so a setting changed in either interface shows in the other. Windows and Linux have no such store: there the
//! preferences live in a file of the data folder the shell names at launch ([`set_preferences_file`]), and every
//! `defaults_*` function of this crate reads and writes it.

#[cfg(target_os = "macos")]
mod ffi {
    use std::ffi::c_char;

    unsafe extern "C" {
        pub fn oa_settings_has(key: *const c_char) -> bool;
        pub fn oa_settings_double(key: *const c_char, fallback: f64) -> f64;
        pub fn oa_settings_set_double(key: *const c_char, value: f64);
        pub fn oa_settings_set_string(key: *const c_char, value: *const c_char);
        pub fn oa_settings_string_map(key: *const c_char) -> *mut c_char;
        pub fn oa_settings_set_string_map(key: *const c_char, lines: *const c_char);
        pub fn oa_settings_image_png(name: *const c_char, points: f64, scale: f64, length: *mut usize) -> *mut u8;
        pub fn oa_settings_app_icon_png(
            bundle_identifiers: *const c_char,
            points: f64,
            scale: f64,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_settings_application_icon_png(points: f64, scale: f64, length: *mut usize) -> *mut u8;
        pub fn oa_settings_info_string(key: *const c_char) -> *mut c_char;
        pub fn oa_settings_system_version(
            major: *mut std::ffi::c_long,
            minor: *mut std::ffi::c_long,
            patch: *mut std::ffi::c_long,
        );
        pub fn oa_settings_date_time(seconds_since_1970: f64) -> *mut c_char;
        pub fn oa_settings_is_default_browser() -> bool;
        pub fn oa_settings_opens_at_login() -> bool;
        pub fn oa_settings_set_opens_at_login(on: bool) -> bool;
        pub fn oa_settings_set_default_browser(include_saved_pages: bool);
        pub fn oa_settings_set_email_app(on: bool);
        pub fn oa_settings_current_default_browser() -> *mut c_char;
        pub fn oa_settings_set_default_browser_to(bundle_identifier: *const c_char);
        pub fn oa_settings_choose_directory(start: *const c_char, prompt: *const c_char) -> *mut c_char;
        pub fn oa_settings_choose_file(
            extensions: *const c_char,
            title: *const c_char,
            prompt: *const c_char,
        ) -> *mut c_char;
        pub fn oa_settings_reveal(path: *const c_char);
        pub fn oa_settings_alert(
            title: *const c_char,
            message: *const c_char,
            buttons: *const c_char,
            cancel: i32,
            destructive: i32,
        ) -> i32;
        pub fn oa_settings_observe(changed: extern "C" fn());
        pub fn oa_settings_set_app_icon(name: *const c_char);
        pub fn oa_settings_keychain_accounts(service: *const c_char) -> *mut c_char;
        pub fn oa_settings_keychain_data(service: *const c_char, account: *const c_char, length: *mut usize)
        -> *mut u8;
        pub fn oa_settings_keychain_set(
            service: *const c_char,
            account: *const c_char,
            label: *const c_char,
            bytes: *const u8,
            length: usize,
        ) -> bool;
        pub fn oa_settings_update_lists(
            lists: *const c_char,
            force: bool,
            done: extern "C" fn(*mut std::ffi::c_void, bool),
            context: *mut std::ffi::c_void,
        );
        pub fn oa_settings_authenticate(
            reason: *const std::ffi::c_char,
            done: extern "C" fn(*mut std::ffi::c_void, bool),
            context: *mut std::ffi::c_void,
        );
        pub fn oa_settings_copy_link(url: *const c_char) -> bool;
        pub fn oa_settings_copy_text(text: *const c_char);
        pub fn oa_settings_edit_login(
            view: *mut std::ffi::c_void,
            title: *const c_char,
            username: *const c_char,
            password: *const c_char,
            labels: *const c_char,
            done: extern "C" fn(*mut std::ffi::c_void, i32, *const c_char, *const c_char),
            context: *mut std::ffi::c_void,
        );
        pub fn oa_settings_message_sheet(view: *mut std::ffi::c_void, title: *const c_char);
        pub fn oa_settings_light_window(view: *mut std::ffi::c_void);
        pub fn oa_settings_max_picture_png(
            feature: *const c_char,
            strings: *const c_char,
            red: f64,
            green: f64,
            blue: f64,
            width: f64,
            height: f64,
            scale: f64,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_settings_text_png(
            text: *const c_char,
            size: f64,
            weight: f64,
            rounded: bool,
            red: f64,
            green: f64,
            blue: f64,
            alpha: f64,
            max_width: f64,
            alignment: i32,
            below: f64,
            scale: f64,
            width: *mut f64,
            height: *mut f64,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_settings_framework_version(name: *const c_char) -> *mut c_char;
        pub fn oa_settings_symbol_png(
            name: *const c_char,
            point_size: f64,
            weight: f64,
            symbol_scale: i32,
            scale: f64,
            width: *mut f64,
            height: *mut f64,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_settings_max_banner_png(
            word: *const c_char,
            width: f64,
            height: f64,
            scale: f64,
            dark: bool,
            length: *mut usize,
        ) -> *mut u8;
    }
}

#[cfg(target_os = "macos")]
fn c(value: &str) -> std::ffi::CString {
    std::ffi::CString::new(value.replace('\0', "")).unwrap_or_default()
}

/// Takes bytes the shim allocated.
#[cfg(target_os = "macos")]
fn take_bytes(bytes: *mut u8, length: usize) -> Option<Vec<u8>> {
    if bytes.is_null() {
        return None;
    }
    // SAFETY: the shim returned `length` bytes it allocated with malloc.
    let data = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
    // SAFETY: allocated by the shim with malloc.
    unsafe { crate::ffi::oa_native_free(bytes.cast()) };
    Some(data)
}

/// Takes a string the shim allocated.
#[cfg(target_os = "macos")]
fn take_string(text: *mut std::ffi::c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: a NUL-terminated string the shim made with strdup.
    let value = unsafe { std::ffi::CStr::from_ptr(text) }.to_string_lossy().into_owned();
    // SAFETY: allocated by the shim with strdup.
    unsafe { crate::ffi::oa_native_free(text.cast()) };
    Some(value)
}

/// Whether the preferences hold anything under `key`.
pub fn defaults_has(key: &str) -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string.
    return unsafe { ffi::oa_settings_has(c(key).as_ptr()) };
    #[cfg(not(target_os = "macos"))]
    file::get(key).is_some()
}

/// The number the preferences hold under `key`, or `fallback`.
pub fn defaults_double(key: &str, fallback: f64) -> f64 {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string.
    return unsafe { ffi::oa_settings_double(c(key).as_ptr(), fallback) };
    #[cfg(not(target_os = "macos"))]
    match file::get(key) {
        Some(file::Value::Number(value)) => value,
        _ => fallback,
    }
}

pub fn set_defaults_double(key: &str, value: f64) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string.
    unsafe {
        ffi::oa_settings_set_double(c(key).as_ptr(), value)
    };
    #[cfg(not(target_os = "macos"))]
    file::set(key, Some(file::Value::Number(value)));
}

/// Stores the string under `key`; `None` removes whatever the key holds.
pub fn set_defaults_string(key: &str, value: Option<&str>) {
    #[cfg(target_os = "macos")]
    {
        let value = value.map(c);
        // SAFETY: valid C strings or NULL.
        unsafe { ffi::oa_settings_set_string(c(key).as_ptr(), value.as_ref().map_or(std::ptr::null(), |v| v.as_ptr())) }
    }
    #[cfg(not(target_os = "macos"))]
    file::set(key, value.map(|value| file::Value::Text(value.to_owned())));
}

/// A dictionary of strings such as `browser.settings.siteEngines`, empty for a missing key.
pub fn defaults_string_map(key: &str) -> Vec<(String, String)> {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: a valid C string; the answer is ours to free.
        let lines = take_string(unsafe { ffi::oa_settings_string_map(c(key).as_ptr()) }).unwrap_or_default();
        lines
            .lines()
            .filter_map(|line| line.split_once('\t'))
            .map(|(name, value)| (name.to_owned(), value.to_owned()))
            .collect()
    }
    #[cfg(not(target_os = "macos"))]
    file::string_map(file::get(key))
}

/// Stores `pairs` as a dictionary of strings under `key`; no pairs removes the key.
pub fn set_defaults_string_map(key: &str, pairs: &[(String, String)]) {
    #[cfg(target_os = "macos")]
    {
        let clean = |text: &str| text.replace(['\t', '\n'], " ");
        let lines: String = pairs.iter().map(|(name, value)| format!("{}\t{}\n", clean(name), clean(value))).collect();
        // SAFETY: valid C strings.
        unsafe { ffi::oa_settings_set_string_map(c(key).as_ptr(), c(&lines).as_ptr()) }
    }
    #[cfg(not(target_os = "macos"))]
    file::set(key, file::map_value(pairs));
}

/// Removes whatever the preferences hold under `key`, so its setting goes back to its default.
pub fn remove_default(key: &str) {
    set_defaults_string(key, None);
}

/// macOS: a picture of the app's asset catalog, `points` a side, as PNG.
pub fn app_image_png(name: &str, points: f64, scale: f64) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let mut length = 0;
        // SAFETY: a valid C string and an out-parameter.
        let bytes = unsafe { ffi::oa_settings_image_png(c(name).as_ptr(), points, scale, &mut length) };
        take_bytes(bytes, length)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (name, points, scale);
        None
    }
}

/// macOS: the icon of the first installed app among `bundle_identifiers`, as PNG; `None` when none is installed.
pub fn installed_app_icon_png(bundle_identifiers: &[&str], points: f64, scale: f64) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let mut length = 0;
        let identifiers = c(&bundle_identifiers.join("\n"));
        // SAFETY: a valid C string and an out-parameter.
        let bytes = unsafe { ffi::oa_settings_app_icon_png(identifiers.as_ptr(), points, scale, &mut length) };
        take_bytes(bytes, length)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (bundle_identifiers, points, scale);
        None
    }
}

/// What each system knows an installed browser by.
#[derive(Clone, Copy, Debug)]
pub struct InstalledBrowser<'a> {
    /// macOS: its bundle identifiers.
    pub bundle_identifiers: &'a [&'a str],
    /// Windows: the name it registers itself under.
    pub name: &'a str,
    /// Windows: its Microsoft Store package, `Name_` before the publisher's hash.
    pub package: Option<&'a str>,
    /// Linux: its desktop entries.
    pub desktop_entries: &'a [&'a str],
    /// Linux: the folders a Firefox browser without a desktop entry ran from.
    pub program_folders: &'a [std::path::PathBuf],
}

/// The icon of an installed browser, taken from the browser itself, as PNG; `None` when it is not installed.
pub fn installed_browser_icon_png(browser: InstalledBrowser, points: f64, scale: f64) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    return installed_app_icon_png(browser.bundle_identifiers, points, scale);
    #[cfg(any(windows, target_os = "linux"))]
    return crate::installed_icon::png(browser, points, scale);
    #[cfg(not(any(windows, target_os = "linux", target_os = "macos")))]
    {
        let _ = (browser, points, scale);
        None
    }
}

/// macOS: the running app's icon, as PNG.
pub fn application_icon_png(points: f64, scale: f64) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let mut length = 0;
        // SAFETY: an out-parameter.
        let bytes = unsafe { ffi::oa_settings_application_icon_png(points, scale, &mut length) };
        take_bytes(bytes, length)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (points, scale);
        None
    }
}

/// macOS: a string of the app's Info.plist, as its version.
pub fn info_string(key: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string; the answer is ours to free.
    return take_string(unsafe { ffi::oa_settings_info_string(c(key).as_ptr()) });
    #[cfg(not(target_os = "macos"))]
    {
        let _ = key;
        None
    }
}

/// macOS: the system's version, major, minor and patch; None elsewhere.
pub fn system_version() -> Option<(u32, u32, u32)> {
    #[cfg(target_os = "macos")]
    {
        let (mut major, mut minor, mut patch) = (0, 0, 0);
        // SAFETY: three valid places for the answer.
        unsafe { ffi::oa_settings_system_version(&mut major, &mut minor, &mut patch) };
        let part = |value: std::ffi::c_long| u32::try_from(value).unwrap_or(0);
        Some((part(major), part(minor), part(patch)))
    }
    #[cfg(not(target_os = "macos"))]
    None
}

/// Whether the app is the system's default browser; true where the shell cannot tell.
pub fn is_default_browser() -> bool {
    // The same on every computer.
    if cfg!(feature = "ui-check") {
        return false;
    }
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments.
    return unsafe { ffi::oa_settings_is_default_browser() };
    #[cfg(windows)]
    return crate::default_browser_windows::is_default();
    #[cfg(target_os = "linux")]
    return crate::default_browser_linux::is_default();
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    true
}

/// Whether the system can name this copy its default browser at all. Windows cannot for one its installer did not
/// register, nor can a Flatpak ask for it; [`is_default_browser`] answers true for both, so it is no sign of ever
/// having been the default.
pub fn can_be_default_browser() -> bool {
    #[cfg(windows)]
    return crate::default_browser_windows::registered();
    #[cfg(target_os = "linux")]
    return crate::default_browser_linux::can_be_default();
    #[cfg(not(any(windows, target_os = "linux")))]
    true
}

#[cfg(target_os = "macos")]
pub(crate) fn opens_at_login() -> bool {
    // SAFETY: takes nothing and returns a flag.
    unsafe { ffi::oa_settings_opens_at_login() }
}

#[cfg(target_os = "macos")]
pub(crate) fn set_opens_at_login(on: bool) -> bool {
    // SAFETY: takes and returns a flag.
    unsafe { ffi::oa_settings_set_opens_at_login(on) }
}

/// Asks the system to make the app the default browser; macOS confirms it with the person.
pub fn set_default_browser() {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    unsafe {
        ffi::oa_settings_set_default_browser(true)
    };
    #[cfg(windows)]
    crate::default_browser_windows::make_default();
    #[cfg(target_os = "linux")]
    crate::default_browser_linux::make_default();
}

/// On macOS the trial can restore only the web schemes, so leave saved pages with their own viewers.
pub fn start_default_browser_trial() {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    unsafe {
        ffi::oa_settings_set_default_browser(false)
    };
    #[cfg(not(target_os = "macos"))]
    set_default_browser();
}

/// Settings ▸ Links' opt-in: on, OpenArc becomes the system's handler of `mailto:` links (Windows: its Default apps
/// page, where the person picks it); off, the system's own mail app takes them back where OpenArc had them.
pub fn set_email_app(on: bool) {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    unsafe {
        ffi::oa_settings_set_email_app(on)
    };
    #[cfg(windows)]
    crate::default_browser_windows::set_email_app(on);
    #[cfg(target_os = "linux")]
    crate::default_browser_linux::set_email_app(on);
}

/// The browser that opens web links now: its bundle identifier on macOS, its desktop file on Linux; none on Windows,
/// where only the system's Default apps changes it.
pub fn current_default_browser() -> Option<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: no arguments; the answer is ours to free.
    return take_string(unsafe { ffi::oa_settings_current_default_browser() });
    #[cfg(target_os = "linux")]
    return crate::default_browser_linux::current_browser();
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    None
}

/// Makes `browser` ([`current_default_browser`]'s answer from before) the default browser again; macOS confirms it
/// with the person.
pub fn set_default_browser_to(browser: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string; AppKit on the main thread.
    unsafe {
        ffi::oa_settings_set_default_browser_to(c(browser).as_ptr())
    };
    #[cfg(target_os = "linux")]
    crate::default_browser_linux::make_default_to(browser);
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = browser;
}

/// A folder the person picks, starting at `start`; `None` when they cancel or where there is no panel. Runs its own
/// event loop: call it outside any GPUI update.
pub fn choose_directory(start: &str, prompt: Option<&str>) -> Option<String> {
    #[cfg(target_os = "macos")]
    {
        let prompt = prompt.map(c);
        // SAFETY: valid C strings or NULL; the answer is ours to free.
        return take_string(unsafe {
            ffi::oa_settings_choose_directory(
                c(start).as_ptr(),
                prompt.as_ref().map_or(std::ptr::null(), |prompt| prompt.as_ptr()),
            )
        });
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (start, prompt);
        None
    }
}

/// A file of one of these extensions the person picks in a panel with this title and default button; `None` when
/// they cancel. Runs its own event loop.
pub fn choose_file(extensions: &[&str], title: &str, prompt: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: valid C strings; the answer is ours to free.
    return take_string(unsafe {
        ffi::oa_settings_choose_file(c(&extensions.join(",")).as_ptr(), c(title).as_ptr(), c(prompt).as_ptr())
    });
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (extensions, title, prompt);
        None
    }
}

/// Shows the file in the system's file manager.
pub fn reveal(path: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string.
    unsafe {
        ffi::oa_settings_reveal(c(path).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = path;
}

/// Roles are independent of the button text, including after localization.
#[derive(Clone, Copy)]
pub struct AlertActions {
    pub cancel: usize,
    pub destructive: Option<usize>,
}

impl AlertActions {
    /// Cancel is the default as well as the Escape action. Only an explicit click deletes data.
    pub const CANCEL_THEN_DELETE: Self = Self { cancel: 0, destructive: Some(1) };

    /// A conventional OK or OK/Cancel alert.
    pub fn cancel_last(count: usize) -> Self {
        Self { cancel: count.saturating_sub(1), destructive: None }
    }

    /// Neither a window closing nor a failure to show it is consent.
    pub fn resolve(self, answer: Option<usize>, count: usize) -> usize {
        answer.filter(|&index| index < count).unwrap_or_else(|| self.cancel.min(count.saturating_sub(1)))
    }
}

/// The native shim takes one label per line. Keep button indices stable even for empty or multiline labels.
#[cfg(any(target_os = "macos", test))]
pub(crate) fn button_lines(buttons: &[&str]) -> String {
    buttons
        .iter()
        .map(|button| if button.is_empty() { " ".to_owned() } else { button.replace(['\n', '\r', '\0'], " ") })
        .collect::<Vec<_>>()
        .join("\n")
}

/// A modal alert with the first button as the default and the last as Cancel. Runs its own event loop:
/// call it outside any GPUI update.
pub fn alert(title: &str, message: &str, buttons: &[&str]) -> usize {
    alert_with_actions(title, message, buttons, AlertActions::cancel_last(buttons.len()))
}

/// As [`alert`], with explicit roles for the cancel and destructive buttons.
pub fn alert_with_actions(title: &str, message: &str, buttons: &[&str], actions: AlertActions) -> usize {
    #[cfg(target_os = "macos")]
    // SAFETY: valid C strings, copied before the modal session.
    let answer = unsafe {
        ffi::oa_settings_alert(
            c(title).as_ptr(),
            c(message).as_ptr(),
            c(&button_lines(buttons)).as_ptr(),
            actions.cancel as i32,
            actions.destructive.map_or(-1, |index| index as i32),
        )
    };
    #[cfg(target_os = "macos")]
    let answer = usize::try_from(answer).ok();
    #[cfg(not(target_os = "macos"))]
    let answer = {
        let _ = (title, message);
        None
    };
    actions.resolve(answer, buttons.len())
}

#[cfg(test)]
mod alert_tests {
    use super::{AlertActions, button_lines};

    #[test]
    fn delete_requires_an_explicit_choice_when_cancel_is_first() {
        let actions = AlertActions::CANCEL_THEN_DELETE;
        assert_eq!(actions.destructive, Some(1));
        for answer in [None, Some(0), Some(actions.cancel), Some(2)] {
            assert_eq!(actions.resolve(answer, 2), 0);
        }
        assert_eq!(actions.resolve(Some(1), 2), 1);
    }

    #[test]
    fn no_answer_cancels_regardless_of_button_order() {
        for cancel in [0, 1] {
            let actions = AlertActions { cancel, destructive: Some(1 - cancel) };
            assert_eq!(actions.resolve(None, 2), cancel);
            assert_eq!(actions.resolve(Some(2), 2), cancel);
            assert_eq!(actions.resolve(Some(1 - cancel), 2), 1 - cancel);
        }
        assert_eq!(AlertActions::cancel_last(2).resolve(None, 2), 1);
        assert_eq!(AlertActions::cancel_last(0).resolve(None, 0), 0);
    }

    #[test]
    fn native_labels_cannot_shift_the_cancel_index() {
        assert_eq!(button_lines(&["One\nTwo", "", "Abbrechen\0"]), "One Two\n \nAbbrechen ");
    }
}

/// macOS: shows the app icon of the resource `name` in the Dock, `None` for the bundle's own.
pub fn set_app_icon(name: Option<&str>) {
    #[cfg(target_os = "macos")]
    {
        let name = name.map(c);
        // SAFETY: a valid C string or NULL; AppKit on the main thread.
        unsafe { ffi::oa_settings_set_app_icon(name.as_ref().map_or(std::ptr::null(), |name| name.as_ptr())) }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = name;
}

/// Windows: shows the picture (PNG) as the icon of this process's windows, those open and those opened later.
/// Nothing elsewhere: the Mac changes its Dock icon ([`set_app_icon`]), and a Linux desktop takes the icon of the
/// app's launcher.
pub fn set_window_icons(png: &[u8]) {
    #[cfg(windows)]
    crate::app_icon_windows::set_window_icons(png);
    #[cfg(not(windows))]
    let _ = png;
}

/// Windows: shows the icon where the system draws the app besides its windows' own icons: the taskbar's button of its
/// windows, and with `shortcuts` the app's shortcuts, which the Start menu's entry and a button pinned to the taskbar
/// take theirs from. `icon` is an `.ico` in `icons`, the folder the app keeps its icons in, or `None` for the icon of
/// `program` itself, which only a shortcut showing one of those icons goes back to.
pub fn set_shell_icon(
    program: &std::path::Path,
    icon: Option<&std::path::Path>,
    icons: &std::path::Path,
    shortcuts: bool,
) {
    #[cfg(windows)]
    crate::app_icon_windows::set_shell_icon(
        crate::app_id(),
        program.to_owned(),
        icon.map(std::path::Path::to_owned),
        icons.to_owned(),
        shortcuts,
    );
    #[cfg(not(windows))]
    let _ = (program, icon, icons, shortcuts);
}

/// macOS: the accounts of the generic keychain items under `service`, read without their secrets, so without a
/// prompt. Empty elsewhere.
pub fn keychain_accounts(service: &str) -> Vec<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string; the answer is ours to free.
    return take_string(unsafe { ffi::oa_settings_keychain_accounts(c(service).as_ptr()) })
        .map(|lines| lines.lines().map(|line| line.replace('\u{1f}', "\n")).collect())
        .unwrap_or_default();
    #[cfg(not(target_os = "macos"))]
    {
        let _ = service;
        Vec::new()
    }
}

/// A moment as `Date.formatted(.dateTime.month(.abbreviated).day().hour().minute())` writes it in the user's locale,
/// as "Dec 7 at 14:05" or "Dec 7, 2:05 PM"; English with a 12-hour clock outside macOS.
pub fn date_time_text(seconds_since_1970: f64) -> String {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: no pointers in; the answer is ours to free.
        if let Some(text) = take_string(unsafe { ffi::oa_settings_date_time(seconds_since_1970) }) {
            return text;
        }
    }
    let local = seconds_since_1970 + crate::utc_offset_seconds_at(seconds_since_1970.floor() as i64) as f64;
    let days = local.div_euclid(86_400.) as i64;
    let minute_of_day = (local.rem_euclid(86_400.) / 60.) as i64;
    // Days since 1970 to a month and day (Howard Hinnant's algorithm).
    let z = days + 719_468;
    let day_of_era = z - z.div_euclid(146_097) * 146_097;
    let year_of_era = (day_of_era - day_of_era / 1460 + day_of_era / 36_524 - day_of_era / 146_096) / 365;
    let day_of_year = day_of_era - (365 * year_of_era + year_of_era / 4 - year_of_era / 100);
    let month_index = (5 * day_of_year + 2) / 153;
    let day = day_of_year - (153 * month_index + 2) / 5 + 1;
    let month = if month_index < 10 { month_index + 3 } else { month_index - 9 };
    const MONTHS: [&str; 12] = ["Jan", "Feb", "Mar", "Apr", "May", "Jun", "Jul", "Aug", "Sep", "Oct", "Nov", "Dec"];
    let (hour, minute) = (minute_of_day / 60, minute_of_day % 60);
    let twelve = if hour % 12 == 0 { 12 } else { hour % 12 };
    let half = if hour < 12 { "AM" } else { "PM" };
    format!("{} {day}, {twelve}:{minute:02}\u{202f}{half}", MONTHS[(month - 1) as usize])
}

/// macOS: the secret of the generic keychain item `service`/`account`; an empty `account` takes any.
pub fn keychain_data(service: &str, account: &str) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let mut length = 0;
        // SAFETY: valid C strings and an out-parameter.
        let bytes = unsafe { ffi::oa_settings_keychain_data(c(service).as_ptr(), c(account).as_ptr(), &mut length) };
        take_bytes(bytes, length)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (service, account);
        None
    }
}

/// macOS: stores (or with `None` deletes) the secret of the generic keychain item `service`/`account`.
pub fn set_keychain_data(service: &str, account: &str, label: &str, data: Option<&[u8]>) -> bool {
    #[cfg(target_os = "macos")]
    {
        let (bytes, length) = data.map_or((std::ptr::null(), 0), |data| (data.as_ptr(), data.len()));
        // SAFETY: valid C strings and `length` readable bytes or NULL.
        unsafe {
            ffi::oa_settings_keychain_set(c(service).as_ptr(), c(account).as_ptr(), c(label).as_ptr(), bytes, length)
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (service, account, label, data);
        false
    }
}

#[cfg(target_os = "macos")]
extern "C" fn finish_flag(context: *mut std::ffi::c_void, ok: bool) {
    // SAFETY: the caller’s boxed callback, given back once.
    let done = unsafe { Box::from_raw(context as *mut Box<dyn FnOnce(bool)>) };
    done(ok);
}

/// Asks the person to prove it is them before a saved password shows: Touch ID or the Mac's password (macOS, through
/// the Mac app; `done` on the main thread), Windows Hello over `window` (an HWND), or the account's password in the
/// system's credential dialog where Hello is not set up (Windows; `done` on a thread of its own). Linux has no such
/// question: `done` gets false.
pub fn authenticate(reason: &str, window: *mut std::ffi::c_void, done: impl FnOnce(bool) + Send + 'static) {
    #[cfg(target_os = "macos")]
    {
        let _ = window;
        let context = Box::into_raw(Box::new(Box::new(done) as Box<dyn FnOnce(bool)>));
        // SAFETY: a valid C string; the context comes back once through `finish_flag`.
        unsafe { ffi::oa_settings_authenticate(c(reason).as_ptr(), finish_flag, context.cast()) };
    }
    #[cfg(windows)]
    {
        // Touch ID puts the app's name before the reason ("copy the password for …"); Windows shows it alone.
        let (reason, window) = (format!("OpenArc is trying to {reason}."), window as usize);
        std::thread::spawn(move || done(crate::credentials_windows::verify(window as *mut std::ffi::c_void, &reason)));
    }
    #[cfg(not(any(target_os = "macos", windows)))]
    {
        let _ = (reason, window);
        done(false);
    }
}

/// Windows: the generic credentials of the Credential Manager whose name starts with `prefix`, as their name and
/// username, read without their secrets. Empty elsewhere.
pub fn credential_accounts(prefix: &str) -> Vec<(String, String)> {
    #[cfg(windows)]
    return crate::credentials_windows::accounts(prefix);
    #[cfg(not(windows))]
    {
        let _ = prefix;
        Vec::new()
    }
}

/// Windows: opens a blob DPAPI sealed for the signed-in user, as another Chromium browser seals its key; `None` where
/// it does not open, and elsewhere.
pub fn dpapi_unprotect(blob: &[u8]) -> Option<Vec<u8>> {
    #[cfg(windows)]
    return crate::credentials_windows::unprotect(blob);
    #[cfg(not(windows))]
    {
        let _ = blob;
        None
    }
}

/// Windows: seals bytes with DPAPI for the signed-in user, as a Chromium browser seals its key in `Local State`. The
/// import's tests make made-up profiles with it. `None` elsewhere.
pub fn dpapi_protect(data: &[u8]) -> Option<Vec<u8>> {
    #[cfg(windows)]
    return crate::credentials_windows::protect(data);
    #[cfg(not(windows))]
    {
        let _ = data;
        None
    }
}

/// What Settings ▸ Passwords' editor shows: the AppKit interface's sheet (`presentPasswordEditor`).
pub struct LoginEditor<'a> {
    pub title: &'a str,
    pub username: &'a str,
    pub password: &'a str,
    pub username_label: &'a str,
    pub password_label: &'a str,
    pub show_label: &'a str,
    pub save: &'a str,
    pub cancel: &'a str,
    pub delete: &'a str,
}

/// The editor's answer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum LoginEdit {
    /// Save, with the username and password as typed.
    Save {
        username: String,
        password: String,
    },
    Cancel,
    Delete,
}

#[cfg(target_os = "macos")]
extern "C" fn login_edited(
    context: *mut std::ffi::c_void,
    choice: i32,
    username: *const std::ffi::c_char,
    password: *const std::ffi::c_char,
) {
    // SAFETY: the box `edit_login_sheet` leaked, given back once; the strings live through the call.
    let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(LoginEdit)>>()) };
    let text = |value: *const std::ffi::c_char| {
        if value.is_null() {
            String::new()
        } else {
            // SAFETY: a NUL-terminated string from the shim.
            unsafe { std::ffi::CStr::from_ptr(value) }.to_string_lossy().into_owned()
        }
    };
    done(match choice {
        0 => LoginEdit::Save { username: text(username), password: text(password) },
        2 => LoginEdit::Delete,
        _ => LoginEdit::Cancel,
    });
}

/// macOS: Settings ▸ Passwords' editor as a sheet on `view`'s window (a modal alert while another sheet is up), as the
/// AppKit interface shows it: Username and Password, Show Password, then Save, Cancel and Delete. `done` gets the
/// answer on the main thread. Elsewhere `done` gets Cancel at once.
///
/// # Safety
///
/// `view` must be a live NSView.
pub unsafe fn edit_login_sheet(
    view: *mut std::ffi::c_void,
    editor: &LoginEditor<'_>,
    done: impl FnOnce(LoginEdit) + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        let labels = [
            editor.username_label,
            editor.password_label,
            editor.show_label,
            editor.save,
            editor.cancel,
            editor.delete,
        ]
        .map(|label| label.replace('\n', " "))
        .join("\n");
        let done: Box<Box<dyn FnOnce(LoginEdit)>> = Box::new(Box::new(done));
        // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them; the box comes
        // back once through `login_edited`.
        unsafe {
            ffi::oa_settings_edit_login(
                view,
                c(editor.title).as_ptr(),
                c(editor.username).as_ptr(),
                c(editor.password).as_ptr(),
                c(&labels).as_ptr(),
                login_edited,
                Box::into_raw(done).cast(),
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, editor);
        done(LoginEdit::Cancel);
    }
}

/// macOS: a message with OK as a sheet on `view`'s window, as the AppKit interface tells a failed edit. Nothing
/// elsewhere.
///
/// # Safety
///
/// `view` must be a live NSView.
pub unsafe fn message_sheet(view: *mut std::ffi::c_void, title: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: the caller vouches for `view`; the shim copies the string.
    unsafe {
        ffi::oa_settings_message_sheet(view, c(title).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (view, title);
}

/// Write the published URL in both web and plain text formats.
#[cfg(target_os = "macos")]
pub fn copy_link(url: &str) -> bool {
    // SAFETY: the pasteboard copies the string before returning.
    unsafe { ffi::oa_settings_copy_link(c(url).as_ptr()) }
}

/// macOS: puts text on the pasteboard.
pub fn copy_text(text: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string.
    unsafe {
        ffi::oa_settings_copy_text(c(text).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = text;
}

/// macOS: Settings ▸ Max's banner as the Mac app draws it, `width` × `height` points, with `word` on it.
pub fn max_banner_png(word: &str, width: f64, height: f64, scale: f64, dark: bool) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let mut length = 0;
        // SAFETY: a valid C string and an out-parameter; AppKit drawing on the main thread.
        let bytes =
            unsafe { ffi::oa_settings_max_banner_png(c(word).as_ptr(), width, height, scale, dark, &mut length) };
        take_bytes(bytes, length)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (word, width, height, scale, dark);
        None
    }
}

/// macOS: an SF Symbol at a symbol scale (`NSImageSymbolScale`: 1 small, 2 medium, 3 large), as toolbar items draw
/// theirs: black coverage PNG at `scale` pixels a point, and its size in points.
pub fn scaled_symbol_image(
    name: &str,
    point_size: f64,
    weight: f64,
    symbol_scale: i32,
    scale: f64,
) -> Option<(Vec<u8>, f64, f64)> {
    #[cfg(target_os = "macos")]
    {
        let (mut width, mut height, mut length) = (0., 0., 0);
        // SAFETY: a valid C string and out-parameters; AppKit drawing on the main thread.
        let bytes = unsafe {
            ffi::oa_settings_symbol_png(
                c(name).as_ptr(),
                point_size,
                weight,
                symbol_scale,
                scale,
                &mut width,
                &mut height,
                &mut length,
            )
        };
        take_bytes(bytes, length).map(|png| (png, width, height))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (name, point_size, weight, symbol_scale, scale);
        None
    }
}

/// macOS: the version of the app's framework `name`, as the engine's (`OpenArc Framework`).
pub fn framework_version(name: &str) -> Option<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string; the answer is ours to free.
    return take_string(unsafe { ffi::oa_settings_framework_version(c(name).as_ptr()) });
    #[cfg(not(target_os = "macos"))]
    {
        let _ = name;
        None
    }
}

/// How [`text_image`] sets a label.
#[derive(Clone, Copy, Debug)]
pub struct TextLook {
    pub size: f64,
    /// An `NSFontWeight`.
    pub weight: f64,
    pub rounded: bool,
    /// sRGB red, green, blue and alpha.
    pub color: [f64; 4],
    pub max_width: f64,
    pub centered: bool,
}

impl TextLook {
    /// The points of the picture under the label: marks of some scripts (Kannada, Telugu) reach under their line,
    /// where the label itself cuts them.
    pub fn below(&self) -> f64 {
        (self.size * 0.35).ceil()
    }
}

/// macOS: text as AppKit's wrapping label sets it, for faces GPUI cannot pick (the rounded system face): PNG at
/// `scale` pixels a point and its size in points, [`TextLook::below`] with it.
pub fn text_image(text: &str, look: TextLook, scale: f64) -> Option<(Vec<u8>, f64, f64)> {
    #[cfg(target_os = "macos")]
    {
        let (mut width, mut height, mut length) = (0., 0., 0);
        let [red, green, blue, alpha] = look.color;
        // SAFETY: a valid C string and out-parameters; AppKit drawing on the main thread.
        let bytes = unsafe {
            ffi::oa_settings_text_png(
                c(text).as_ptr(),
                look.size,
                look.weight,
                look.rounded,
                red,
                green,
                blue,
                alpha,
                look.max_width,
                i32::from(look.centered),
                look.below(),
                scale,
                &mut width,
                &mut height,
                &mut length,
            )
        };
        take_bytes(bytes, length).map(|png| (png, width, height))
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (text, look, scale);
        None
    }
}

/// macOS: keeps the light appearance on the window holding `view` (a GPUI window's content view), whatever the
/// system's. Does nothing for a null view and elsewhere.
pub fn light_window(view: *mut std::ffi::c_void) {
    #[cfg(target_os = "macos")]
    if !view.is_null() {
        // SAFETY: the caller's live window's view, on the main thread.
        unsafe { ffi::oa_settings_light_window(view) };
    }
    #[cfg(not(target_os = "macos"))]
    let _ = view;
}

/// macOS: a picture of Settings ▸ Max as the Mac app draws it: a feature's scene (`tidyTabs` and the others) with
/// its words, `askAI` (the words, then the assistant's name, in its sRGB `color`), or `badge`.
pub fn max_picture_png(feature: &str, words: &[&str], color: [f64; 3], width: f64, height: f64) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let mut length = 0;
        let [red, green, blue] = color;
        // SAFETY: valid C strings and an out-parameter; AppKit drawing on the main thread.
        let bytes = unsafe {
            ffi::oa_settings_max_picture_png(
                c(feature).as_ptr(),
                c(&words.join("\n")).as_ptr(),
                red,
                green,
                blue,
                width,
                height,
                2.,
                &mut length,
            )
        };
        take_bytes(bytes, length)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (feature, words, color, width, height);
        None
    }
}

static CHANGED: std::sync::Mutex<Vec<Box<dyn Fn() + Send>>> = std::sync::Mutex::new(Vec::new());

#[cfg(target_os = "macos")]
extern "C" fn defaults_changed() {
    for changed in CHANGED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).iter() {
        changed();
    }
}

/// Calls `changed` on the main thread whenever this process changes the preferences.
pub fn observe_defaults(changed: impl Fn() + Send + 'static) {
    let mut observers = CHANGED.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
    #[cfg(target_os = "macos")]
    if observers.is_empty() {
        // SAFETY: a function that lives for the process.
        unsafe { ffi::oa_settings_observe(defaults_changed) };
    }
    observers.push(Box::new(changed));
}

/// Windows and Linux: runs work on the main thread, from [`set_main_thread_dispatch`].
#[cfg(not(target_os = "macos"))]
type Dispatch = Box<dyn Fn(Box<dyn FnOnce() + Send>) + Send + Sync>;

#[cfg(not(target_os = "macos"))]
static MAIN_THREAD: std::sync::OnceLock<(std::thread::ThreadId, Dispatch)> = std::sync::OnceLock::new();

/// Windows and Linux: called on the main thread once, with a way to run work there: a change made on another thread
/// (a watch's check writing its state) then reaches the observers on the main thread, as [`observe_defaults`]
/// promises, instead of on the thread that wrote it. Before it, observers run on the writing thread. Nothing on the
/// Mac, whose defaults tell their observers on the main thread.
pub fn set_main_thread_dispatch(dispatch: impl Fn(Box<dyn FnOnce() + Send>) + Send + Sync + 'static) {
    #[cfg(not(target_os = "macos"))]
    MAIN_THREAD.set((std::thread::current().id(), Box::new(dispatch))).ok();
    #[cfg(target_os = "macos")]
    let _ = dispatch;
}

#[cfg(not(target_os = "macos"))]
fn notify_changed() {
    if let Some((main, dispatch)) = MAIN_THREAD.get()
        && *main != std::thread::current().id()
    {
        dispatch(Box::new(notify_observers));
        return;
    }
    notify_observers();
}

#[cfg(not(target_os = "macos"))]
fn notify_observers() {
    for changed in CHANGED.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).iter() {
        changed();
    }
}

/// The windowless check (`openarc-shell`'s `ui_check`) leaves the person's settings and clipboard alone and runs beside
/// its likes: for the rest of this process the preferences live in `folder`, and on macOS the general pasteboard is one
/// of its own.
#[cfg(feature = "ui-check")]
pub fn keep_apart_from_the_person(folder: &std::path::Path) {
    #[cfg(target_os = "macos")]
    {
        use std::os::unix::ffi::OsStrExt as _;
        unsafe extern "C" {
            fn oa_ui_check_keep_apart(file: *const std::ffi::c_char);
        }
        let file = std::ffi::CString::new(folder.join("Preferences.plist").as_os_str().as_bytes());
        let file = file.expect("a path has no zero byte");
        // SAFETY: called on the main thread before anything reads the defaults; the call copies the path.
        unsafe { oa_ui_check_keep_apart(file.as_ptr()) };
    }
    #[cfg(not(target_os = "macos"))]
    set_preferences_file(folder.join("Preferences"));
}

/// Windows and Linux: the file the preferences live in, which the shell names once at launch. Until then (and on
/// macOS) nothing is stored.
pub fn set_preferences_file(path: std::path::PathBuf) {
    #[cfg(not(target_os = "macos"))]
    file::open(path);
    #[cfg(target_os = "macos")]
    let _ = path;
}

/// The preferences file of Windows and Linux: a line a key, `key<TAB>kind<TAB>value`, escaped so a value keeps its
/// tabs and line breaks. Written whole after each change.
#[cfg(not(target_os = "macos"))]
pub(crate) mod file {
    use std::{collections::BTreeMap, path::PathBuf, sync::Mutex};

    #[derive(Clone, Debug, PartialEq)]
    pub enum Value {
        Flag(bool),
        Number(f64),
        Text(String),
        Texts(Vec<String>),
        Data(Vec<u8>),
    }

    // Alternate keys and values in the existing escaped list format. Older versions preserve the list.
    pub(super) fn map_value(pairs: &[(String, String)]) -> Option<Value> {
        (!pairs.is_empty()).then(|| Value::Texts(pairs.iter().flat_map(|(k, v)| [k.clone(), v.clone()]).collect()))
    }

    pub(super) fn string_map(value: Option<Value>) -> Vec<(String, String)> {
        let Some(Value::Texts(entries)) = value else { return Vec::new() };
        entries.chunks_exact(2).map(|pair| (pair[0].clone(), pair[1].clone())).collect()
    }

    struct Store {
        path: Option<PathBuf>,
        values: BTreeMap<String, Value>,
    }

    static STORE: Mutex<Store> = Mutex::new(Store { path: None, values: BTreeMap::new() });

    fn escape(text: &str) -> String {
        text.replace('\\', "\\\\").replace('\t', "\\t").replace('\n', "\\n").replace('\r', "\\r")
    }

    fn unescape(text: &str) -> String {
        let mut out = String::with_capacity(text.len());
        let mut chars = text.chars();
        while let Some(char) = chars.next() {
            if char != '\\' {
                out.push(char);
                continue;
            }
            match chars.next() {
                Some('t') => out.push('\t'),
                Some('n') => out.push('\n'),
                Some('r') => out.push('\r'),
                Some('u') => out.push('\u{1f}'),
                Some(other) => out.push(other),
                None => {}
            }
        }
        out
    }

    fn hex(bytes: &[u8]) -> String {
        bytes.iter().map(|byte| format!("{byte:02x}")).collect()
    }

    fn unhex(text: &str) -> Vec<u8> {
        (0..text.len() / 2)
            .filter_map(|index| u8::from_str_radix(text.get(index * 2..index * 2 + 2)?, 16).ok())
            .collect()
    }

    pub(crate) fn parse(text: &str) -> BTreeMap<String, Value> {
        let mut values = BTreeMap::new();
        for line in text.lines() {
            let mut parts = line.splitn(3, '\t');
            let (Some(key), Some(kind), Some(value)) = (parts.next(), parts.next(), parts.next()) else { continue };
            let value = match kind {
                "flag" => Value::Flag(value == "1"),
                "number" => match value.parse() {
                    Ok(number) => Value::Number(number),
                    Err(_) => continue,
                },
                "text" => Value::Text(unescape(value)),
                "texts" => Value::Texts(if value.is_empty() {
                    Vec::new()
                } else {
                    value.split('\u{1f}').map(unescape).collect()
                }),
                "data" => Value::Data(unhex(value)),
                _ => continue,
            };
            values.insert(unescape(key), value);
        }
        values
    }

    pub(crate) fn format(values: &BTreeMap<String, Value>) -> String {
        let mut text = String::new();
        for (key, value) in values {
            let (kind, value) = match value {
                Value::Flag(flag) => ("flag", if *flag { "1" } else { "0" }.to_owned()),
                Value::Number(number) => ("number", number.to_string()),
                Value::Text(value) => ("text", escape(value)),
                Value::Texts(values) => (
                    "texts",
                    values
                        .iter()
                        .map(|value| escape(value).replace('\u{1f}', "\\u"))
                        .collect::<Vec<_>>()
                        .join("\u{1f}"),
                ),
                Value::Data(bytes) => ("data", hex(bytes)),
            };
            text.push_str(&format!("{}\t{kind}\t{value}\n", escape(key)));
        }
        text
    }

    pub fn open(path: PathBuf) {
        let values = std::fs::read_to_string(&path).map(|text| parse(&text)).unwrap_or_default();
        let mut store = STORE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
        store.values = values;
        store.path = Some(path);
    }

    pub fn get(key: &str) -> Option<Value> {
        STORE.lock().unwrap_or_else(|poisoned| poisoned.into_inner()).values.get(key).cloned()
    }

    pub fn set(key: &str, value: Option<Value>) {
        {
            let mut store = STORE.lock().unwrap_or_else(|poisoned| poisoned.into_inner());
            let Some(path) = store.path.clone() else { return };
            if store.values.get(key) == value.as_ref() {
                return;
            }
            match value {
                Some(value) => store.values.insert(key.to_owned(), value),
                None => store.values.remove(key),
            };
            if let Some(parent) = path.parent() {
                let _ = std::fs::create_dir_all(parent);
            }
            let temporary = path.with_extension("tmp");
            if std::fs::write(&temporary, format(&store.values)).is_ok() {
                let _ = std::fs::rename(&temporary, &path);
            }
        }
        super::notify_changed();
    }
}

#[cfg(all(test, not(target_os = "macos")))]
mod tests {
    use super::file::{Value, format, map_value, parse, string_map};

    #[test]
    fn site_rules_survive_a_preferences_rewrite() {
        let key = "browser.settings.siteEngines";
        let rules = vec![
            ("https://site.example:8443".into(), "webkit".into()),
            ("http://site.example".into(), "chromium".into()),
            ("escaped\\key".into(), "a\\b\n\t\u{1f}".into()),
        ];
        let values = [(key.to_owned(), map_value(&rules).unwrap())].into();
        assert_eq!(string_map(parse(&format(&values)).remove(key)), rules);
        assert_eq!(map_value(&[]), None);
        assert!(string_map(Some(Value::Texts(vec!["orphan".into()]))).is_empty());
        assert!(string_map(Some(Value::Flag(true))).is_empty());
    }

    #[test]
    fn keeps_every_kind_of_value() {
        let mut values = std::collections::BTreeMap::new();
        values.insert("a.flag".to_owned(), Value::Flag(true));
        values.insert("a.number".to_owned(), Value::Number(43200.));
        values.insert("a.text".to_owned(), Value::Text("tab\there\nline\\".to_owned()));
        values.insert("a.texts".to_owned(), Value::Texts(vec!["one".to_owned(), "two\tthree".to_owned()]));
        values.insert("a.data".to_owned(), Value::Data(b"{\"x\":1}".to_vec()));
        assert_eq!(parse(&format(&values)), values);
    }
}

/// Check the enabled lists using the app's download cache and validators.
#[cfg(target_os = "macos")]
pub fn update_lists(lists: &str, force: bool, done: impl FnOnce(bool) + 'static) {
    let context = Box::into_raw(Box::new(Box::new(done) as Box<dyn FnOnce(bool)>));
    // SAFETY: the bridge copies the names and returns the context exactly once on the main thread.
    unsafe { ffi::oa_settings_update_lists(c(lists).as_ptr(), force, finish_flag, context.cast()) }
}
