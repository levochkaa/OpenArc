//! What the shell's menu commands need from the system: Save Page As's panel, speech, the spelling checker with its
//! panels, Stay On Top and the find pasteboard. Text services use macOS. Window stacking follows the desktop.

#[cfg(target_os = "macos")]
use std::ffi::{CStr, CString, c_char, c_void};

#[cfg(target_os = "macos")]
mod ffi {
    use std::ffi::{c_char, c_void};

    unsafe extern "C" {
        #[allow(clippy::too_many_arguments)]
        pub fn oa_native_save_page_panel(
            view: *mut c_void,
            base_name: *const c_char,
            title: *const c_char,
            prompt: *const c_char,
            format_label: *const c_char,
            complete: *const c_char,
            single_file: *const c_char,
            html_only: *const c_char,
            done: extern "C" fn(*mut c_void, *const c_char, i32),
            context: *mut c_void,
        );
        pub fn oa_native_start_speaking(text: *const c_char);
        pub fn oa_native_stop_speaking();
        pub fn oa_native_is_speaking() -> bool;
        pub fn oa_native_spell_document_tag() -> std::ffi::c_long;
        pub fn oa_native_spell_close_document(tag: std::ffi::c_long);
        pub fn oa_native_beep();
        pub fn oa_native_detect_at(
            text: *const c_char,
            index: usize,
            app_name: *mut *mut c_char,
            action: *mut *mut c_char,
        ) -> *mut c_char;
        pub fn oa_native_check_text(
            text: *const c_char,
            types: u64,
            tag: std::ffi::c_long,
            caret: std::ffi::c_long,
        ) -> *mut c_char;
        pub fn oa_native_spell_guesses(word: *const c_char, tag: std::ffi::c_long) -> *mut c_char;
        pub fn oa_native_spell_ignore(word: *const c_char, tag: std::ffi::c_long);
        pub fn oa_native_spell_learn(word: *const c_char);
        pub fn oa_native_spell_show_panel(word: *const c_char);
        pub fn oa_native_spell_panel_shown() -> bool;
        pub fn oa_native_show_substitutions_panel();
        pub fn oa_native_text_substitution_defaults() -> i32;
        pub fn oa_native_set_window_floating(view: *mut c_void, floating: bool);
        pub fn oa_native_window_floating(view: *mut c_void) -> bool;
        pub fn oa_native_pointer_in_window(view: *mut c_void, x: *mut f64, y: *mut f64) -> bool;
        pub fn oa_native_find_pasteboard_string() -> *mut c_char;
        pub fn oa_native_find_pasteboard_change_count() -> std::ffi::c_long;
        pub fn oa_native_set_find_pasteboard_string(text: *const c_char);
        pub fn oa_native_system_version() -> *mut c_char;
        pub fn oa_native_system_windows() -> *mut c_char;
        pub fn oa_native_watch_page_typing(typed: extern "C" fn());
        pub fn oa_native_watch_command_hold(changed: extern "C" fn(bool));
        pub fn oa_native_look_up(view: *mut c_void, x: f64, y: f64, text: *const c_char);
        pub fn oa_native_share_text(view: *mut c_void, x: f64, y: f64, width: f64, height: f64, text: *const c_char);
        pub fn oa_native_translate(
            view: *mut c_void,
            x: f64,
            y: f64,
            width: f64,
            height: f64,
            text: *const c_char,
        ) -> bool;
        #[allow(clippy::too_many_arguments)]
        pub fn oa_native_show_restore_data(
            title: *const c_char,
            dates: *const c_char,
            note: *const c_char,
            none: *const c_char,
            restore: *const c_char,
            confirm: *const c_char,
            confirm_detail: *const c_char,
            restart: *const c_char,
            cancel: *const c_char,
            chosen: extern "C" fn(*mut c_void, i32),
            context: *mut c_void,
        );
        pub fn oa_native_portrait_compose(
            png: *const u8,
            png_length: usize,
            hue: f64,
            plain: i32,
            watermark: bool,
            width: f64,
            height: f64,
            length: *mut usize,
        ) -> *mut u8;
        pub fn oa_native_portrait_slider(value: f64, width: f64, scale: f64, length: *mut usize) -> *mut u8;
        #[allow(clippy::too_many_arguments)]
        pub fn oa_native_open_panel_sheet(
            view: *mut c_void,
            files: bool,
            multiple: bool,
            extensions: *const c_char,
            prompt: *const c_char,
            message: *const c_char,
            done: extern "C" fn(*mut c_void, *const c_char),
            context: *mut c_void,
        );
        pub fn oa_native_save_panel_sheet(
            view: *mut c_void,
            name: *const c_char,
            types: *const c_char,
            title: *const c_char,
            message: *const c_char,
            done: extern "C" fn(*mut c_void, *const c_char),
            context: *mut c_void,
        );
        pub fn oa_native_file_panel_sheet(
            view: *mut c_void,
            multiple: bool,
            types: *const c_char,
            message: *const c_char,
            done: extern "C" fn(*mut c_void, *const c_char),
            context: *mut c_void,
        );
        pub fn oa_native_alert_sheet(view: *mut c_void, title: *const c_char, message: *const c_char);
        pub fn oa_native_set_file_dates(path: *const c_char, created: f64, modified: f64);
        pub fn oa_native_html_note_paragraphs(bytes: *const u8, length: usize) -> *mut c_char;
        pub fn oa_native_set_tool_tips(
            view: *mut c_void,
            group: *const c_char,
            rects: *const f64,
            texts: *const c_char,
            count: i32,
        );
        pub fn oa_native_handle_spelling_panel(
            handler: extern "C" fn(*mut c_void, i32, *const c_char),
            context: *mut c_void,
        );
    }
}

#[cfg(target_os = "macos")]
fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

#[cfg(target_os = "macos")]
fn take_string(text: *mut c_char) -> Option<String> {
    if text.is_null() {
        return None;
    }
    // SAFETY: a NUL-terminated string the shim made with strdup.
    let value = unsafe { CStr::from_ptr(text) }.to_string_lossy().into_owned();
    // SAFETY: allocated by the shim with strdup.
    unsafe { crate::ffi::oa_native_free(text.cast()) };
    Some(value)
}

/// The words of Save Page As's panel, in the app's language.
pub struct SavePanelText<'a> {
    pub title: &'a str,
    pub prompt: &'a str,
    pub format: &'a str,
    pub complete: &'a str,
    pub single_file: &'a str,
    pub html_only: &'a str,
}

/// Save Page As's panel as a sheet over the window holding `view`, named `base_name`, with a Format popup: `done`
/// gets the path, with the format's extension, and the format (0 the complete page, 1 a single file, 2 HTML only),
/// or nothing when cancelled. Elsewhere than on the Mac `done` gets nothing.
///
/// # Safety
///
/// `view` must be a live NSView in a window, or null, on the main thread.
pub unsafe fn save_page_panel(
    view: *mut std::ffi::c_void,
    base_name: &str,
    text: &SavePanelText,
    done: impl FnOnce(Option<(String, i32)>) + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        extern "C" fn finish(context: *mut c_void, path: *const c_char, format: i32) {
            // SAFETY: the box `save_page_panel` leaked, handed back once.
            let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<(String, i32)>)>>()) };
            // SAFETY: the shim passes a NUL-terminated path that lives through the call, or NULL.
            let path = (!path.is_null()).then(|| unsafe { CStr::from_ptr(path) }.to_string_lossy().into_owned());
            done(path.map(|path| (path, format)));
        }
        let strings =
            [base_name, text.title, text.prompt, text.format, text.complete, text.single_file, text.html_only].map(c);
        let done: Box<Box<dyn FnOnce(Option<(String, i32)>)>> = Box::new(Box::new(done));
        // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them; the box comes
        // back once through `finish`.
        unsafe {
            ffi::oa_native_save_page_panel(
                view,
                strings[0].as_ptr(),
                strings[1].as_ptr(),
                strings[2].as_ptr(),
                strings[3].as_ptr(),
                strings[4].as_ptr(),
                strings[5].as_ptr(),
                strings[6].as_ptr(),
                finish,
                Box::into_raw(done).cast(),
            )
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, base_name, text);
        done(None);
    }
}

/// Edit ▸ Speech ▸ Start Speaking: the system's voice reads `text`.
pub fn start_speaking(text: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string; AppKit on the main thread.
    unsafe {
        ffi::oa_native_start_speaking(c(text).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = text;
}

pub fn stop_speaking() {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    unsafe {
        ffi::oa_native_stop_speaking()
    };
}

/// Whether the app's voice is reading, which Stop Speaking stops.
pub fn is_speaking() -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    return unsafe { ffi::oa_native_is_speaking() };
    #[cfg(not(target_os = "macos"))]
    false
}

/// A spelling document: words ignored in one stay ignored in it alone. 0 elsewhere.
pub fn spell_document_tag() -> i64 {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    return unsafe { ffi::oa_native_spell_document_tag() } as i64;
    #[cfg(not(target_os = "macos"))]
    0
}

pub fn spell_close_document(tag: i64) {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    unsafe {
        ffi::oa_native_spell_close_document(tag as std::ffi::c_long)
    };
    #[cfg(not(target_os = "macos"))]
    let _ = tag;
}

pub fn beep() {
    #[cfg(target_os = "macos")]
    // SAFETY: called from the UI event loop.
    unsafe {
        ffi::oa_native_beep()
    }
}

/// Display value, application name (if available) and the system action URL at a UTF-16 offset.
pub fn detect_at(text: &str, index: usize) -> Option<[String; 3]> {
    #[cfg(target_os = "macos")]
    {
        let mut name = std::ptr::null_mut();
        let mut url = std::ptr::null_mut();
        // SAFETY: both output slots and the paragraph live through the call. All three strings are owned.
        let result = unsafe { ffi::oa_native_detect_at(c(text).as_ptr(), index, &mut name, &mut url) };
        let [value, app, action] = [result, name, url].map(take_string);
        Some([value?, app?, action?])
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (text, index);
        None
    }
}

#[cfg(all(test, target_os = "macos"))]
#[test]
fn detects_only_the_clicked_phone_number() {
    let text = "📞 Call +1 415 555 0135";
    assert!(detect_at(text, 3).is_none());
    let [label, _, url] = detect_at(text, 12).unwrap();
    assert!(label.contains("415"));
    assert_eq!(url, "tel:+14155550135");
}

/// What a check looks for, as `NSTextCheckingTypes`.
pub mod checking {
    pub const SPELLING: u64 = 1 << 1;
    pub const GRAMMAR: u64 = 1 << 2;
    pub const LINK: u64 = 1 << 5;
    pub const QUOTE: u64 = 1 << 6;
    pub const DASH: u64 = 1 << 7;
    pub const REPLACEMENT: u64 = 1 << 8;
    pub const CORRECTION: u64 = 1 << 9;
}

/// What the spelling checker found in a text.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Finding {
    Misspelling,
    Grammar,
    /// An automatic correction, a smart quote or dash, or a text replacement: the text that goes there.
    Replace(String),
    /// A web address the text names.
    Link(String),
}

/// The checker's findings in `text` with UTF-16 ranges, for `types` (see [`checking`]); `caret` is where the person
/// types, past which corrections wait. Empty elsewhere than on the Mac.
pub fn check_text(text: &str, types: u64, tag: i64, caret: Option<usize>) -> Vec<(std::ops::Range<usize>, Finding)> {
    #[cfg(target_os = "macos")]
    {
        let caret = caret.map_or(std::ffi::c_long::MAX, |caret| caret as std::ffi::c_long);
        // SAFETY: a valid C string; the answer is ours to free.
        let answer =
            take_string(unsafe { ffi::oa_native_check_text(c(text).as_ptr(), types, tag as std::ffi::c_long, caret) })
                .unwrap_or_default();
        parse_findings(&answer)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (text, types, tag, caret);
        Vec::new()
    }
}

/// The shim's lines, "kind start length replacement", as findings.
#[cfg(any(target_os = "macos", test))]
fn parse_findings(answer: &str) -> Vec<(std::ops::Range<usize>, Finding)> {
    answer
        .lines()
        .filter_map(|line| {
            let mut parts = line.splitn(4, ' ');
            let kind = parts.next()?;
            let start: usize = parts.next()?.parse().ok()?;
            let length: usize = parts.next()?.parse().ok()?;
            let rest = parts.next().unwrap_or_default().to_owned();
            let finding = match kind {
                "s" => Finding::Misspelling,
                "g" => Finding::Grammar,
                "l" => Finding::Link(rest),
                "c" | "q" | "d" | "r" => Finding::Replace(rest),
                _ => return None,
            };
            Some((start..start + length, finding))
        })
        .collect()
}

/// The checker's guesses for a misspelled word.
pub fn spell_guesses(word: &str, tag: i64) -> Vec<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string; the answer is ours to free.
    return take_string(unsafe { ffi::oa_native_spell_guesses(c(word).as_ptr(), tag as std::ffi::c_long) })
        .map(|text| text.lines().filter(|line| !line.is_empty()).map(str::to_owned).collect())
        .unwrap_or_default();
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (word, tag);
        Vec::new()
    }
}

/// Ignore Spelling: the word stops counting as misspelled in this document.
pub fn spell_ignore(word: &str, tag: i64) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string; AppKit on the main thread.
    unsafe {
        ffi::oa_native_spell_ignore(c(word).as_ptr(), tag as std::ffi::c_long)
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (word, tag);
}

/// Learn Spelling: the word joins the person's dictionary.
pub fn spell_learn(word: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string; AppKit on the main thread.
    unsafe {
        ffi::oa_native_spell_learn(c(word).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = word;
}

/// Shows Spelling and Grammar's panel on `word`, empty when nothing is misspelled.
pub fn show_spelling_panel(word: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string; AppKit on the main thread.
    unsafe {
        ffi::oa_native_spell_show_panel(c(word).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = word;
}

pub fn spelling_panel_shown() -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    return unsafe { ffi::oa_native_spell_panel_shown() };
    #[cfg(not(target_os = "macos"))]
    false
}

pub fn show_substitutions_panel() {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    unsafe {
        ffi::oa_native_show_substitutions_panel()
    };
}

/// The system's choices for typing (Keyboard ▸ Text Input), which text views start from.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SubstitutionDefaults {
    pub correction: bool,
    pub quotes: bool,
    pub dashes: bool,
    pub replacement: bool,
}

pub fn substitution_defaults() -> SubstitutionDefaults {
    #[cfg(target_os = "macos")]
    {
        // SAFETY: AppKit on the main thread.
        let bits = unsafe { ffi::oa_native_text_substitution_defaults() };
        SubstitutionDefaults {
            correction: bits & 1 != 0,
            quotes: bits & 2 != 0,
            dashes: bits & 4 != 0,
            replacement: bits & 8 != 0,
        }
    }
    #[cfg(not(target_os = "macos"))]
    SubstitutionDefaults::default()
}

#[cfg(not(target_os = "macos"))]
pub fn supports_stay_on_top() -> bool {
    #[cfg(target_os = "linux")]
    return crate::x11::supports_stay_on_top();
    #[cfg(not(target_os = "linux"))]
    return cfg!(windows);
}

/// Toggle the window in place without moving it or taking focus.
///
/// # Safety
///
/// `window` is this browser's live top-level HWND or X11 ID, on the main thread.
#[cfg(not(target_os = "macos"))]
pub unsafe fn toggle_stay_on_top(window: *mut std::ffi::c_void) {
    #[cfg(target_os = "linux")]
    crate::x11::toggle_stay_on_top(window as u64);
    #[cfg(windows)]
    {
        use windows_sys::Win32::UI::WindowsAndMessaging::{
            GWL_EXSTYLE, GetWindowLongPtrW, HWND_NOTOPMOST, HWND_TOPMOST, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE,
            SetWindowPos, WS_EX_TOPMOST,
        };
        // SAFETY: the caller owns the HWND. Read the actual state, including changes made outside the browser.
        unsafe {
            let topmost = GetWindowLongPtrW(window, GWL_EXSTYLE) as u32 & WS_EX_TOPMOST != 0;
            let order = if topmost { HWND_NOTOPMOST } else { HWND_TOPMOST };
            SetWindowPos(window, order, 0, 0, 0, 0, SWP_NOACTIVATE | SWP_NOMOVE | SWP_NOSIZE);
        }
    }
}

/// Window ▸ Stay On Top: the window holding `view` floats over other apps' windows, or goes back among them.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
pub unsafe fn set_window_floating(view: *mut std::ffi::c_void, floating: bool) {
    #[cfg(target_os = "macos")]
    // SAFETY: the caller vouches for `view`.
    unsafe {
        ffi::oa_native_set_window_floating(view, floating)
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (view, floating);
}

/// Where the pointer is in the window holding `view`, in points from the window's top left, wherever the pointer and
/// the window are; none without a window.
///
/// # Safety
///
/// As [`set_window_floating`].
#[cfg(target_os = "macos")]
pub unsafe fn pointer_in_window(view: *mut std::ffi::c_void) -> Option<(f64, f64)> {
    let (mut x, mut y) = (0., 0.);
    // SAFETY: the caller vouches for `view`; the shim writes two values.
    unsafe { ffi::oa_native_pointer_in_window(view, &mut x, &mut y) }.then_some((x, y))
}

/// Whether the window holding `view` floats.
///
/// # Safety
///
/// As [`set_window_floating`].
pub unsafe fn window_floating(view: *mut std::ffi::c_void) -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: the caller vouches for `view`.
    return unsafe { ffi::oa_native_window_floating(view) };
    #[cfg(not(target_os = "macos"))]
    {
        let _ = view;
        false
    }
}

/// The find pasteboard's text, which Use Selection to Find fills.
pub fn find_pasteboard_string() -> Option<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: the answer is ours to free.
    return take_string(unsafe { ffi::oa_native_find_pasteboard_string() });
    #[cfg(not(target_os = "macos"))]
    None
}

/// The find pasteboard's change count, which moves when a page writes its selection there.
pub fn find_pasteboard_change_count() -> i64 {
    #[cfg(target_os = "macos")]
    // SAFETY: AppKit on the main thread.
    return unsafe { ffi::oa_native_find_pasteboard_change_count() } as i64;
    #[cfg(not(target_os = "macos"))]
    0
}

/// Puts `text` on the find pasteboard.
pub fn set_find_pasteboard_string(text: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string.
    unsafe {
        ffi::oa_native_set_find_pasteboard_string(c(text).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = text;
}

/// What the Spelling and Grammar panel asks of the text with the keyboard.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SpellingPanelRequest {
    /// Change: the selected misspelling becomes this word.
    Change(String),
    /// Ignore: the word stops counting as misspelled in this document.
    Ignore(String),
}

/// Hands the Spelling and Grammar panel's Change and Ignore to `handler`, for text the shell draws itself, which
/// takes no `changeSpelling:` of its own. Set once; it lives as long as the app.
pub fn handle_spelling_panel(handler: impl Fn(SpellingPanelRequest) + 'static) {
    #[cfg(target_os = "macos")]
    {
        extern "C" fn request(context: *mut c_void, kind: i32, word: *const c_char) {
            // SAFETY: the box `handle_spelling_panel` leaked for the app's life.
            let handler = unsafe { &*context.cast::<Box<dyn Fn(SpellingPanelRequest)>>() };
            // SAFETY: the shim passes a NUL-terminated string that lives through the call.
            let word = unsafe { CStr::from_ptr(word) }.to_string_lossy().into_owned();
            handler(if kind == 0 { SpellingPanelRequest::Change(word) } else { SpellingPanelRequest::Ignore(word) });
        }
        let handler: Box<Box<dyn Fn(SpellingPanelRequest)>> = Box::new(Box::new(handler));
        // SAFETY: the box lives as long as the app; AppKit on the main thread.
        unsafe { ffi::oa_native_handle_spelling_panel(request, Box::into_raw(handler).cast()) }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = handler;
}

/// What an open panel offers: files of some extensions and folders, or folders alone.
pub struct OpenPanel<'a> {
    /// Files too, with these extensions; folders alone without.
    pub files: Option<&'a [&'a str]>,
    pub multiple: bool,
    pub prompt: &'a str,
    pub message: &'a str,
}

/// An open panel as a sheet over the window holding `view`: `done` gets the chosen paths, or nothing when cancelled.
/// Elsewhere than on the Mac `done` gets nothing.
///
/// # Safety
///
/// `view` must be a live NSView in a window, or null, on the main thread.
pub unsafe fn open_panel_sheet(
    view: *mut std::ffi::c_void,
    panel: &OpenPanel,
    done: impl FnOnce(Option<Vec<String>>) + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        extern "C" fn finish(context: *mut c_void, paths: *const c_char) {
            // SAFETY: the box `open_panel_sheet` leaked, handed back once.
            let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<Vec<String>>)>>()) };
            // SAFETY: the shim passes a NUL-terminated string that lives through the call, or NULL.
            let paths = (!paths.is_null()).then(|| {
                unsafe { CStr::from_ptr(paths) }.to_string_lossy().lines().map(str::to_owned).collect::<Vec<_>>()
            });
            done(paths);
        }
        let extensions = c(&panel.files.unwrap_or_default().join(","));
        let (prompt, message) = (c(panel.prompt), c(panel.message));
        let done: Box<Box<dyn FnOnce(Option<Vec<String>>)>> = Box::new(Box::new(done));
        // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them; the box comes
        // back once through `finish`.
        unsafe {
            ffi::oa_native_open_panel_sheet(
                view,
                panel.files.is_some(),
                panel.multiple,
                extensions.as_ptr(),
                prompt.as_ptr(),
                message.as_ptr(),
                finish,
                Box::into_raw(done).cast(),
            )
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, panel);
        done(None);
    }
}

/// What a save panel, or an open panel for files, shows besides its own controls.
pub struct FilePanel<'a> {
    /// Uniform type identifiers (`public.png`) or filename extensions (`md`) the panel takes; any when empty.
    pub types: &'a [&'a str],
    /// The panel's title, the system's when empty.
    pub title: &'a str,
    /// The line over the panel's browser, none when empty.
    pub message: &'a str,
}

/// The paths the shim passes to a panel's `done`, a line each, or NULL when cancelled.
#[cfg(target_os = "macos")]
extern "C" fn finish_file_panel(context: *mut c_void, paths: *const c_char) {
    // SAFETY: the box `save_panel_sheet` or `file_panel_sheet` leaked, handed back once.
    let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<Vec<String>>)>>()) };
    // SAFETY: the shim passes a NUL-terminated string that lives through the call, or NULL.
    let paths = (!paths.is_null())
        .then(|| unsafe { CStr::from_ptr(paths) }.to_string_lossy().lines().map(str::to_owned).collect::<Vec<_>>());
    done(paths);
}

/// A save panel as a sheet over the window holding `view`, the file named `name`: `done` gets the chosen path, or
/// nothing when cancelled. Elsewhere than on the Mac `done` gets nothing.
///
/// # Safety
///
/// As [`open_panel_sheet`].
pub unsafe fn save_panel_sheet(
    view: *mut std::ffi::c_void,
    name: &str,
    panel: &FilePanel,
    done: impl FnOnce(Option<String>) + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        let (name, types, title, message) = (c(name), c(&panel.types.join(",")), c(panel.title), c(panel.message));
        let done: Box<dyn FnOnce(Option<Vec<String>>)> =
            Box::new(move |paths: Option<Vec<String>>| done(paths.and_then(|paths| paths.into_iter().next())));
        // SAFETY: the caller vouches for `view`; the strings live through the call, which copies them; the box comes
        // back once through `finish_file_panel`.
        unsafe {
            ffi::oa_native_save_panel_sheet(
                view,
                name.as_ptr(),
                types.as_ptr(),
                title.as_ptr(),
                message.as_ptr(),
                finish_file_panel,
                Box::into_raw(Box::new(done)).cast(),
            )
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, name, panel);
        done(None);
    }
}

/// An open panel for files alone as a sheet over the window holding `view`, several when `multiple`: `done` gets the
/// chosen paths, or nothing when cancelled. The panel's title is the system's. Elsewhere than on the Mac `done` gets
/// nothing.
///
/// # Safety
///
/// As [`open_panel_sheet`].
pub unsafe fn file_panel_sheet(
    view: *mut std::ffi::c_void,
    multiple: bool,
    panel: &FilePanel,
    done: impl FnOnce(Option<Vec<String>>) + 'static,
) {
    #[cfg(target_os = "macos")]
    {
        let (types, message) = (c(&panel.types.join(",")), c(panel.message));
        let done: Box<dyn FnOnce(Option<Vec<String>>)> = Box::new(done);
        // SAFETY: as in `save_panel_sheet`.
        unsafe {
            ffi::oa_native_file_panel_sheet(
                view,
                multiple,
                types.as_ptr(),
                message.as_ptr(),
                finish_file_panel,
                Box::into_raw(Box::new(done)).cast(),
            )
        }
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, multiple, panel);
        done(None);
    }
}

/// An alert with OK as a sheet over the window holding `view`.
///
/// # Safety
///
/// As [`open_panel_sheet`].
pub unsafe fn alert_sheet(view: *mut std::ffi::c_void, title: &str, message: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: the caller vouches for `view`; valid C strings.
    unsafe {
        ffi::oa_native_alert_sheet(view, c(title).as_ptr(), c(message).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (view, title, message);
}

/// Sets a file's creation and modification dates, in seconds since 1970.
pub fn set_file_dates(path: &str, created: f64, modified: f64) {
    #[cfg(target_os = "macos")]
    // SAFETY: a valid C string.
    unsafe {
        ffi::oa_native_set_file_dates(c(path).as_ptr(), created, modified)
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (path, created, modified);
}

/// An HTML file read as a note's rich text, as JSON (see the shim), by the system's HTML reader; `None` for data that
/// is no HTML, or elsewhere than on the Mac.
pub fn html_note_paragraphs(data: &[u8]) -> Option<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: the bytes live through the call; the answer is ours to free.
    return take_string(unsafe { ffi::oa_native_html_note_paragraphs(data.as_ptr(), data.len()) });
    #[cfg(not(target_os = "macos"))]
    {
        let _ = data;
        None
    }
}

/// The system's tooltips over parts of the view holding `view`'s window content: each rectangle (x, y, width,
/// height from its top left, in points) with its text, for one `group` of controls, in place of the group's earlier
/// ones, as an AppKit view's `toolTip` shows them.
///
/// # Safety
///
/// `view` must be a live NSView, on the main thread.
pub unsafe fn set_tool_tips(view: *mut std::ffi::c_void, group: &str, tips: &[([f64; 4], String)]) {
    #[cfg(target_os = "macos")]
    {
        let rects: Vec<f64> = tips.iter().flat_map(|(rect, _)| rect.iter().copied()).collect();
        let texts = c(&tips.iter().map(|(_, text)| text.replace('\n', " ")).collect::<Vec<_>>().join("\n"));
        // SAFETY: the caller vouches for `view`; the buffers live through the call, which copies them.
        unsafe {
            ffi::oa_native_set_tool_tips(view, c(group).as_ptr(), rects.as_ptr(), texts.as_ptr(), tips.len() as i32)
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (view, group, tips);
}

/// The system's name as Copy OpenArc Info writes it before its version: "macOS", "Windows 11", or the Linux
/// distribution's (`PRETTY_NAME` of `/etc/os-release`).
pub fn system_name() -> String {
    #[cfg(target_os = "macos")]
    return "macOS".to_owned();
    #[cfg(windows)]
    return if windows_build().is_some_and(|build| build >= 22000) { "Windows 11" } else { "Windows 10" }.to_owned();
    #[cfg(target_os = "linux")]
    return std::fs::read_to_string("/etc/os-release")
        .ok()
        .and_then(|release| {
            release.lines().find_map(|line| {
                Some(line.strip_prefix("PRETTY_NAME=")?.trim_matches('"').to_owned()).filter(|name| !name.is_empty())
            })
        })
        .unwrap_or_else(|| "Linux".to_owned());
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    String::new()
}

/// The titles of the system's own windows open in the app (save, open and print panels, alerts), which the shell does
/// not draw. Only macOS shows them in the app's process.
pub fn system_windows() -> Vec<String> {
    #[cfg(target_os = "macos")]
    // SAFETY: the answer is ours to free.
    if let Some(titles) = take_string(unsafe { ffi::oa_native_system_windows() }).filter(|titles| !titles.is_empty()) {
        return titles.split('\n').map(str::to_owned).collect();
    }
    Vec::new()
}

/// The system's version as Copy OpenArc Info writes it, such as "Version 26.1 (Build 25B78)" on macOS, "Build 26100"
/// on Windows and "Kernel 6.8.0-49-generic" on Linux.
pub fn system_version() -> String {
    #[cfg(target_os = "macos")]
    // SAFETY: the answer is ours to free.
    return take_string(unsafe { ffi::oa_native_system_version() }).unwrap_or_default();
    #[cfg(windows)]
    return windows_build().map(|build| format!("Build {build}")).unwrap_or_default();
    #[cfg(target_os = "linux")]
    return std::fs::read_to_string("/proc/sys/kernel/osrelease")
        .map(|kernel| format!("Kernel {}", kernel.trim()))
        .unwrap_or_default();
    #[cfg(not(any(target_os = "macos", windows, target_os = "linux")))]
    String::new()
}

/// Windows' build number, as `RtlGetVersion` gives it (`GetVersionEx` answers what the manifest claims).
#[cfg(windows)]
pub fn windows_build() -> Option<u32> {
    use windows_sys::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
    /// `RTL_OSVERSIONINFOW`.
    #[repr(C)]
    struct VersionInfo {
        size: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        service_pack: [u16; 128],
    }
    let ntdll: Vec<u16> = "ntdll.dll".encode_utf16().chain(Some(0)).collect();
    // SAFETY: ntdll is loaded in every process; the function's signature is `RtlGetVersion`'s, and the structure
    // says its size.
    unsafe {
        let module = GetModuleHandleW(ntdll.as_ptr());
        let function = GetProcAddress(module, c"RtlGetVersion".as_ptr().cast())?;
        let get_version: unsafe extern "system" fn(*mut VersionInfo) -> i32 = std::mem::transmute(function);
        let mut info = VersionInfo {
            size: std::mem::size_of::<VersionInfo>() as u32,
            major: 0,
            minor: 0,
            build: 0,
            platform: 0,
            service_pack: [0; 128],
        };
        (get_version(&mut info) == 0).then_some(info.build)
    }
}

/// macOS: a text view's Look Up for `text`, the system's definition panel with its baseline at (`x`, `y`) points from
/// the top left of `view`. Elsewhere a no-op.
///
/// # Safety
/// `view` is a live `NSView`, on the main thread.
pub unsafe fn look_up(view: *mut std::ffi::c_void, x: f64, y: f64, text: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: as the caller promises; the shim copies the string.
    unsafe {
        ffi::oa_native_look_up(view, x, y, c(text).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (view, x, y, text);
}

/// A text view's Share… for selected text: the system's share picker for `text` under `rect` (x, y, width, height in
/// points from the view's top left).
///
/// # Safety
/// `view` is a live `NSView`, on the main thread.
pub unsafe fn share_text(view: *mut std::ffi::c_void, rect: (f64, f64, f64, f64), text: &str) {
    #[cfg(target_os = "macos")]
    // SAFETY: as the caller promises; the shim copies the string.
    unsafe {
        ffi::oa_native_share_text(view, rect.0, rect.1, rect.2, rect.3, c(text).as_ptr())
    };
    #[cfg(not(target_os = "macos"))]
    let _ = (view, rect, text);
}

/// A text view's Translate for selected text: the system's translation popover for `text`, anchored to `rect` (x, y,
/// width, height in points from the view's top left). False where the system offers none.
///
/// # Safety
/// `view` is a live `NSView`, on the main thread.
pub unsafe fn translate(view: *mut std::ffi::c_void, rect: (f64, f64, f64, f64), text: &str) -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: as the caller promises; the shim copies the string.
    unsafe {
        ffi::oa_native_translate(view, rect.0, rect.1, rect.2, rect.3, c(text).as_ptr())
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, rect, text);
        false
    }
}

/// Help ▸ Restore Data's texts, in the app's language.
pub struct RestoreDataText<'a> {
    pub title: &'a str,
    pub note: &'a str,
    pub none: &'a str,
    pub restore: &'a str,
    /// "Go back to %@?", the copy's date in place of `%@`.
    pub confirm: &'a str,
    pub confirm_detail: &'a str,
    pub restart: &'a str,
    pub cancel: &'a str,
}

/// macOS: Help ▸ Restore Data's window over the copies, newest first (each its date in seconds since 1970, or its
/// file's name without one), as the Mac app's: `chosen` gets the copy's index once the person confirmed it. One
/// window at a time: while it is open, it comes to the front. Elsewhere a no-op.
pub fn show_restore_data(text: &RestoreDataText, copies: &[(Option<f64>, String)], chosen: impl Fn(usize) + 'static) {
    #[cfg(target_os = "macos")]
    {
        extern "C" fn answer(context: *mut c_void, index: i32) {
            // SAFETY: the context is the leaked box below, which lives as long as the app.
            let chosen = unsafe { &*context.cast::<Box<dyn Fn(usize)>>() };
            if let Ok(index) = usize::try_from(index) {
                chosen(index);
            }
        }
        let dates: String = copies
            .iter()
            .map(|(date, name)| format!("{}\t{name}\n", date.map(|date| date.to_string()).unwrap_or_default()))
            .collect();
        let strings = [
            text.title,
            dates.as_str(),
            text.note,
            text.none,
            text.restore,
            text.confirm,
            text.confirm_detail,
            text.restart,
            text.cancel,
        ]
        .map(|value| CString::new(value.replace('\0', "")).unwrap_or_default());
        let chosen: Box<Box<dyn Fn(usize)>> = Box::new(Box::new(chosen));
        let context = Box::into_raw(chosen).cast::<c_void>();
        // SAFETY: valid C strings the shim copies; the context lives for the app (a window shown again keeps the first
        // one's, and this one is leaked, a few bytes).
        unsafe {
            ffi::oa_native_show_restore_data(
                strings[0].as_ptr(),
                strings[1].as_ptr(),
                strings[2].as_ptr(),
                strings[3].as_ptr(),
                strings[4].as_ptr(),
                strings[5].as_ptr(),
                strings[6].as_ptr(),
                strings[7].as_ptr(),
                strings[8].as_ptr(),
                answer,
                context,
            );
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = (text, copies, chosen);
}

/// Capture in Portrait Mode's backdrop: a gradient of a hue, a plain gray or black, the desktop picture, or the color
/// along the page's top edge.
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PortraitBackdrop {
    Hue(f64),
    Gray,
    Black,
    Wallpaper,
    SiteColor,
}

#[cfg(any(not(target_os = "macos"), test))]
mod portrait;

/// Capture in Portrait Mode's hue slider with its knob at `value`, `width` by 30 points at `scale`, as a PNG.
pub fn portrait_slider(value: f64, width: f64, scale: f64) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let mut length = 0usize;
        // SAFETY: the answer is `length` bytes the shim allocated.
        let bytes = unsafe { ffi::oa_native_portrait_slider(value, width, scale, &mut length) };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: as above; freed once after the copy.
        let png = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        unsafe { crate::ffi::oa_native_free(bytes.cast()) };
        Some(png)
    }
    #[cfg(not(target_os = "macos"))]
    {
        portrait::slider(value, width, scale)
    }
}

/// Capture in Portrait Mode's picture of a page's PNG on `backdrop`, with the
/// OpenArc mark in its corner when `watermark`, `canvas` points large, or at the copy's size from the page's without
/// one. `None` when the picture does not read.
pub fn portrait_compose(
    page_png: &[u8],
    backdrop: PortraitBackdrop,
    watermark: bool,
    canvas: Option<(f64, f64)>,
) -> Option<Vec<u8>> {
    #[cfg(target_os = "macos")]
    {
        let (hue, plain) = match backdrop {
            PortraitBackdrop::Hue(hue) => (hue, 0),
            PortraitBackdrop::Gray => (0., 1),
            PortraitBackdrop::Black => (0., 2),
            PortraitBackdrop::Wallpaper => (0., 3),
            PortraitBackdrop::SiteColor => (0., 4),
        };
        let (width, height) = canvas.unwrap_or((0., 0.));
        let mut length = 0usize;
        // SAFETY: the slice outlives the call; the answer is `length` bytes the shim allocated.
        let bytes = unsafe {
            ffi::oa_native_portrait_compose(
                page_png.as_ptr(),
                page_png.len(),
                hue,
                plain,
                watermark,
                width,
                height,
                &mut length,
            )
        };
        if bytes.is_null() {
            return None;
        }
        // SAFETY: as above; freed once after the copy.
        let png = unsafe { std::slice::from_raw_parts(bytes, length) }.to_vec();
        unsafe { crate::ffi::oa_native_free(bytes.cast()) };
        Some(png)
    }
    #[cfg(not(target_os = "macos"))]
    {
        portrait::compose(page_png, backdrop, watermark, canvas)
    }
}

#[cfg(target_os = "macos")]
thread_local! {
    static PAGE_TYPING: std::cell::RefCell<Option<Box<dyn Fn()>>> = const { std::cell::RefCell::new(None) };
}

/// macOS: calls `changed` on the main thread with whether Command alone is held now, as modifiers change in any of
/// the app's windows (a page with the keyboard too), and with false at each key or click. Once per process; a later
/// call changes nothing. Elsewhere it never calls.
pub fn watch_command_hold(changed: impl Fn(bool) + 'static) {
    #[cfg(target_os = "macos")]
    {
        thread_local! {
            static COMMAND_HOLD: std::cell::RefCell<Option<Box<dyn Fn(bool)>>> = const { std::cell::RefCell::new(None) };
        }
        extern "C" fn hold_changed(alone: bool) {
            COMMAND_HOLD.with(|changed| {
                if let Some(changed) = changed.borrow().as_ref() {
                    changed(alone);
                }
            });
        }
        let first = COMMAND_HOLD.with(|slot| {
            let first = slot.borrow().is_none();
            if first {
                slot.replace(Some(Box::new(changed)));
            }
            first
        });
        if first {
            // SAFETY: the callback lives for the process; the shim calls it on the main thread.
            unsafe { ffi::oa_native_watch_command_hold(hold_changed) };
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = changed;
}

/// macOS: calls `typed` for each key typed without Command or Control into a view of the app that is not GPUI's,
/// a web page's own, as the Mac app's Undo notes typing in a page to let the page undo it. Elsewhere it never
/// calls.
pub fn watch_page_typing(typed: impl Fn() + 'static) {
    #[cfg(target_os = "macos")]
    {
        extern "C" fn page_typed() {
            PAGE_TYPING.with(|typed| {
                if let Some(typed) = typed.borrow().as_ref() {
                    typed();
                }
            });
        }
        let first = PAGE_TYPING.with(|slot| slot.replace(Some(Box::new(typed))).is_none());
        if first {
            // SAFETY: the callback lives for the process; the shim calls it on the main thread.
            unsafe { ffi::oa_native_watch_page_typing(page_typed) };
        }
    }
    #[cfg(not(target_os = "macos"))]
    let _ = typed;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn findings_read_from_the_shims_lines() {
        let findings = parse_findings("s 0 4 \nq 5 1 \u{201c}\nl 7 11 https://a.b/\nx 1 1 \n");
        assert_eq!(
            findings,
            vec![
                (0..4, Finding::Misspelling),
                (5..6, Finding::Replace("\u{201c}".into())),
                (7..18, Finding::Link("https://a.b/".into())),
            ]
        );
    }
}
