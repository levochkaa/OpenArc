//! macOS: the screen share picker for a page's getDisplayMedia(), the Mac app's own sheet
//! (`shim/openarc_native_screen_share_mac.m`, `BrowserScreenSharePicker`), with the window's tabs the shell lists.
//! Windows and Linux draw theirs in the shell (`ui::page_sheets`).

/// A tab the picker offers.
pub struct ShareTab {
    pub title: String,
    pub url: String,
    /// Its icon as PNG.
    pub icon_png: Option<Vec<u8>>,
}

/// What the person chose.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ShareChoice {
    /// A screen or window, as Chromium's DesktopMediaID writes it.
    Media(String),
    /// The tab at this place in the list given.
    Tab(usize),
}

/// Shows the picker over the window holding `view` for a page of `origin`; `done` gets the choice, or `None` when
/// the person cancelled or the picker could not show, once.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn pick(
    view: *mut std::ffi::c_void,
    origin: &str,
    tabs: &[ShareTab],
    done: impl FnOnce(Option<ShareChoice>) + 'static,
) {
    use std::ffi::{CStr, CString, c_char, c_void};
    unsafe extern "C" {
        fn oa_screen_share_pick(
            view: *mut c_void,
            origin: *const c_char,
            ids: *const *const c_char,
            titles: *const *const c_char,
            urls: *const *const c_char,
            icons: *const *const u8,
            icon_sizes: *const usize,
            count: usize,
            done: extern "C" fn(*mut c_void, *const c_char),
            context: *mut c_void,
        );
    }
    extern "C" fn finish(context: *mut c_void, media_id: *const c_char) {
        // SAFETY: the box `pick` leaked, handed back once.
        let done = unsafe { Box::from_raw(context.cast::<Box<dyn FnOnce(Option<ShareChoice>)>>()) };
        // SAFETY: NUL-terminated UTF-8 that lives through the call, or NULL.
        let id = (!media_id.is_null()).then(|| unsafe { CStr::from_ptr(media_id) }.to_string_lossy().into_owned());
        done(id.map(|id| parse_choice(&id)));
    }
    let c = |text: &str| CString::new(text.replace('\0', "")).unwrap_or_default();
    let ids: Vec<CString> = (0..tabs.len()).map(|index| c(&format!("tab:{index}"))).collect();
    let titles: Vec<CString> = tabs.iter().map(|tab| c(&tab.title)).collect();
    let urls: Vec<CString> = tabs.iter().map(|tab| c(&tab.url)).collect();
    let pointers = |strings: &[CString]| strings.iter().map(|string| string.as_ptr()).collect::<Vec<_>>();
    let icons: Vec<*const u8> =
        tabs.iter().map(|tab| tab.icon_png.as_ref().map_or(std::ptr::null(), |png| png.as_ptr())).collect();
    let icon_sizes: Vec<usize> = tabs.iter().map(|tab| tab.icon_png.as_ref().map_or(0, Vec::len)).collect();
    let origin = c(origin);
    let done: Box<Box<dyn FnOnce(Option<ShareChoice>)>> = Box::new(Box::new(done));
    // SAFETY: the caller vouches for `view`; the strings and icons live through the call, which copies them; the box
    // comes back once through `finish`.
    unsafe {
        oa_screen_share_pick(
            view,
            origin.as_ptr(),
            pointers(&ids).as_ptr(),
            pointers(&titles).as_ptr(),
            pointers(&urls).as_ptr(),
            icons.as_ptr(),
            icon_sizes.as_ptr(),
            tabs.len(),
            finish,
            Box::into_raw(done).cast(),
        )
    }
}

/// `tab:<n>` names the nth tab given; anything else is a screen or a window.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse_choice(id: &str) -> ShareChoice {
    match id.strip_prefix("tab:").and_then(|index| index.parse().ok()) {
        Some(index) => ShareChoice::Tab(index),
        None => ShareChoice::Media(id.to_owned()),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_the_pickers_answer() {
        assert_eq!(parse_choice("tab:2"), ShareChoice::Tab(2));
        assert_eq!(parse_choice("screen:1:0"), ShareChoice::Media("screen:1:0".into()));
        assert_eq!(parse_choice("tab:x"), ShareChoice::Media("tab:x".into()));
    }
}
