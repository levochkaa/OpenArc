//! The bookmark editor (`shim/openarc_native_bookmarks_mac.m`): a modal alert asking for a bookmark's name, its
//! address and its folder, as the Mac app's `BrowserBookmarkEditor` asks, and the folder panels' Escape. Elsewhere
//! they answer nothing: the shell draws the editor there.

#[cfg(target_os = "macos")]
mod ffi {
    use std::ffi::{c_char, c_void};

    unsafe extern "C" {
        pub fn oa_native_bookmarks_watch_escape(
            view: *mut c_void,
            callback: extern "C" fn(*mut c_void) -> bool,
            context: *mut c_void,
        );
        pub fn oa_native_bookmark_editor(
            title: *const c_char,
            name: *const c_char,
            url: *const c_char,
            folders: *const c_char,
            selected: i32,
            labels: *const c_char,
        ) -> *mut c_char;
    }
}

/// What the editor shows: its title, the fields' values and the folders to choose among.
pub struct Editor<'a> {
    pub title: &'a str,
    pub name: &'a str,
    /// `None` asks for no address, as for a folder.
    pub url: Option<&'a str>,
    /// The folders' titles, after the bar's own entry.
    pub folders: &'a [String],
    /// 0 for the bar, n for the nth folder.
    pub selected: usize,
    /// Name, URL, Folder, the bar's entry, Save and Cancel.
    pub labels: [&'a str; 6],
}

/// What the person saved: the name and address trimmed, and the folder chosen (0 for the bar).
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Edited {
    pub name: String,
    pub url: String,
    pub folder: usize,
}

/// Asks in a modal alert; `None` when cancelled. It runs its own event loop: call it outside any GPUI update.
pub fn edit(editor: &Editor<'_>) -> Option<Edited> {
    #[cfg(target_os = "macos")]
    {
        use std::ffi::CString;
        let text = |value: &str| CString::new(value.replace('\n', " ")).ok();
        let title = text(editor.title)?;
        let name = text(editor.name)?;
        let url = match editor.url {
            Some(url) => Some(text(url)?),
            None => None,
        };
        let folders =
            CString::new(editor.folders.iter().map(|f| f.replace('\n', " ")).collect::<Vec<_>>().join("\n")).ok()?;
        let labels = CString::new(editor.labels.join("\n")).ok()?;
        // SAFETY: valid C strings or NULL; the answer is a string the shim allocated, ours to free.
        let answer = unsafe {
            ffi::oa_native_bookmark_editor(
                title.as_ptr(),
                name.as_ptr(),
                url.as_ref().map_or(std::ptr::null(), |url| url.as_ptr()),
                folders.as_ptr(),
                i32::try_from(editor.selected).unwrap_or(0),
                labels.as_ptr(),
            )
        };
        if answer.is_null() {
            return None;
        }
        // SAFETY: a NUL-terminated string the shim made.
        let reply = unsafe { std::ffi::CStr::from_ptr(answer) }.to_string_lossy().into_owned();
        // SAFETY: allocated by the shim with strdup.
        unsafe { crate::ffi::oa_native_free(answer.cast()) };
        parse(&reply)
    }
    #[cfg(not(target_os = "macos"))]
    {
        let _ = editor;
        None
    }
}

/// macOS: Escape in the window holding `view` goes to `close` before the page or the window's view sees it; when it
/// answers true (a folder panel closed) the key goes no further. `close` lives as long as the app.
///
/// # Safety
///
/// `view` must be a live NSView in a window, on the main thread.
#[cfg(target_os = "macos")]
pub unsafe fn watch_escape(view: *mut std::ffi::c_void, close: impl Fn() -> bool + 'static) {
    type Close = Box<dyn Fn() -> bool>;
    extern "C" fn call(context: *mut std::ffi::c_void) -> bool {
        // SAFETY: the closure leaked below, called on the main thread only.
        let close = unsafe { &*context.cast::<Close>() };
        close()
    }
    let close: Box<Close> = Box::new(Box::new(close));
    // SAFETY: the caller vouches for `view`; the closure is never freed, as the event monitor keeps it.
    unsafe { ffi::oa_native_bookmarks_watch_escape(view, call, Box::into_raw(close).cast()) }
}

#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
fn parse(reply: &str) -> Option<Edited> {
    let mut lines = reply.splitn(3, '\n');
    let name = lines.next()?.to_owned();
    let url = lines.next()?.to_owned();
    let folder = lines.next()?.trim().parse().ok()?;
    Some(Edited { name, url, folder })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_reply_reads_as_name_address_and_folder() {
        assert_eq!(
            parse("News\nhttps://example.com\n2"),
            Some(Edited { name: "News".into(), url: "https://example.com".into(), folder: 2 })
        );
        assert_eq!(parse("Folder\n\n0"), Some(Edited { name: "Folder".into(), url: String::new(), folder: 0 }));
        assert_eq!(parse("broken"), None);
    }
}
