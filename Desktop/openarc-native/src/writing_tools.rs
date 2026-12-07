//! Writing Tools for text the shell draws itself (macOS 15.2 and later): an `NSWritingToolsCoordinator` on the
//! window's view, whose delegate asks the editor with the keyboard there for its text, its selection and where its
//! text is, and hands it Writing Tools' changes. Elsewhere, and where Writing Tools is unavailable, nothing.

use std::ops::Range;

/// What a text editor answers Writing Tools. Offsets are UTF-16 units of the editor's text; rectangles are points
/// from the window view's top left.
pub trait WritingToolsHost {
    /// The text and the selection.
    fn text(&self) -> Option<(String, Range<usize>)>;
    /// Writing Tools puts `text` in place of `range`.
    fn replace(&self, range: Range<usize>, text: &str);
    fn select(&self, range: Range<usize>);
    /// The rectangles the text of `range` takes, a line's part each.
    fn rects(&self, range: Range<usize>) -> Vec<(f64, f64, f64, f64)>;
    /// The offset nearest a point.
    fn index_at(&self, x: f64, y: f64) -> Option<usize>;
    /// Writing Tools starts or stops working on the text.
    fn set_active(&self, active: bool);
}

#[cfg(target_os = "macos")]
mod mac {
    use std::{
        cell::RefCell,
        collections::HashMap,
        ffi::{CStr, CString, c_char, c_long, c_void},
        rc::Rc,
    };

    use super::WritingToolsHost;

    #[repr(C)]
    struct Callbacks {
        text: extern "C" fn(*mut c_void, *mut c_long, *mut c_long) -> *mut c_char,
        free_text: extern "C" fn(*mut c_char),
        replace: extern "C" fn(*mut c_void, c_long, c_long, *const c_char),
        select: extern "C" fn(*mut c_void, c_long, c_long),
        rects: extern "C" fn(*mut c_void, c_long, c_long, *mut f64, c_long) -> c_long,
        index_at: extern "C" fn(*mut c_void, f64, f64) -> c_long,
        active: extern "C" fn(*mut c_void, i32),
    }

    unsafe extern "C" {
        fn oa_native_writing_tools_callbacks(callbacks: Callbacks);
        fn oa_native_writing_tools_attach(view: *mut c_void) -> bool;
        fn oa_native_writing_tools_text_changed(view: *mut c_void);
        fn oa_native_writing_tools_perform(title: *const c_char) -> bool;
    }

    thread_local! {
        /// The editor that answers for each view, by the view's address.
        static HOSTS: RefCell<HashMap<usize, Rc<dyn WritingToolsHost>>> = RefCell::default();
        static INSTALLED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }

    fn host(view: *mut c_void) -> Option<Rc<dyn WritingToolsHost>> {
        HOSTS.with(|hosts| hosts.borrow().get(&(view as usize)).cloned())
    }

    extern "C" fn text(view: *mut c_void, start: *mut c_long, length: *mut c_long) -> *mut c_char {
        let Some((text, selection)) = host(view).and_then(|host| host.text()) else {
            return std::ptr::null_mut();
        };
        // SAFETY: the shim passes two writable longs.
        unsafe {
            *start = selection.start as c_long;
            *length = selection.len() as c_long;
        }
        CString::new(text.replace('\0', "")).map_or(std::ptr::null_mut(), CString::into_raw)
    }

    extern "C" fn free_text(text: *mut c_char) {
        if !text.is_null() {
            // SAFETY: a string `text` handed out from `CString::into_raw`.
            drop(unsafe { CString::from_raw(text) });
        }
    }

    fn range(start: c_long, length: c_long) -> std::ops::Range<usize> {
        let start = start.max(0) as usize;
        start..start + length.max(0) as usize
    }

    extern "C" fn replace(view: *mut c_void, start: c_long, length: c_long, text: *const c_char) {
        // SAFETY: the shim passes a NUL-terminated string that lives through the call.
        let text = unsafe { CStr::from_ptr(text) }.to_string_lossy();
        if let Some(host) = host(view) {
            host.replace(range(start, length), &text);
        }
    }

    extern "C" fn select(view: *mut c_void, start: c_long, length: c_long) {
        if let Some(host) = host(view) {
            host.select(range(start, length));
        }
    }

    extern "C" fn rects(view: *mut c_void, start: c_long, length: c_long, out: *mut f64, max: c_long) -> c_long {
        let rects = host(view).map(|host| host.rects(range(start, length))).unwrap_or_default();
        let count = rects.len().min(max.max(0) as usize);
        for (index, (x, y, width, height)) in rects.into_iter().take(count).enumerate() {
            // SAFETY: the shim passes room for `max` rectangles of four doubles.
            unsafe {
                let slot = out.add(index * 4);
                *slot = x;
                *slot.add(1) = y;
                *slot.add(2) = width;
                *slot.add(3) = height;
            }
        }
        count as c_long
    }

    extern "C" fn index_at(view: *mut c_void, x: f64, y: f64) -> c_long {
        host(view).and_then(|host| host.index_at(x, y)).map_or(-1, |index| index as c_long)
    }

    extern "C" fn active(view: *mut c_void, active: i32) {
        if let Some(host) = host(view) {
            host.set_active(active != 0);
        }
    }

    /// # Safety
    /// `view` is a live `NSView`, on the main thread.
    pub unsafe fn attach(view: *mut c_void, editor: Rc<dyn WritingToolsHost>) -> bool {
        if !INSTALLED.with(|installed| installed.replace(true)) {
            // SAFETY: plain function pointers, set once on the main thread.
            unsafe {
                oa_native_writing_tools_callbacks(Callbacks {
                    text,
                    free_text,
                    replace,
                    select,
                    rects,
                    index_at,
                    active,
                })
            };
        }
        HOSTS.with(|hosts| {
            let mut hosts = hosts.borrow_mut();
            let same = hosts.get(&(view as usize)).is_some_and(|current| Rc::ptr_eq(current, &editor));
            if !same {
                hosts.insert(view as usize, editor);
            }
        });
        // SAFETY: as the caller promises.
        unsafe { oa_native_writing_tools_attach(view) }
    }

    pub fn detach(view: *mut c_void, editor: &Rc<dyn WritingToolsHost>) {
        HOSTS.with(|hosts| {
            let mut hosts = hosts.borrow_mut();
            if hosts.get(&(view as usize)).is_some_and(|current| Rc::ptr_eq(current, editor)) {
                hosts.remove(&(view as usize));
            }
        });
    }

    /// # Safety
    /// `view` is a live `NSView`, on the main thread.
    pub unsafe fn text_changed(view: *mut c_void) {
        // SAFETY: as the caller promises.
        unsafe { oa_native_writing_tools_text_changed(view) }
    }

    pub fn perform(title: &str) -> bool {
        let Ok(title) = CString::new(title) else { return false };
        // SAFETY: a valid C string, on the main thread.
        unsafe { oa_native_writing_tools_perform(title.as_ptr()) }
    }
}

/// Lets `editor` answer Writing Tools in the window of `view` (its content view), giving the view a coordinator
/// once. False where Writing Tools is unavailable.
///
/// # Safety
/// `view` is a live `NSView`, on the main thread.
pub unsafe fn attach(view: *mut std::ffi::c_void, editor: std::rc::Rc<dyn WritingToolsHost>) -> bool {
    #[cfg(target_os = "macos")]
    // SAFETY: as the caller promises.
    return unsafe { mac::attach(view, editor) };
    #[cfg(not(target_os = "macos"))]
    {
        let _ = (view, editor);
        false
    }
}

/// Stops `editor` answering for the window of `view`, if it still does.
pub fn detach(view: *mut std::ffi::c_void, editor: &std::rc::Rc<dyn WritingToolsHost>) {
    #[cfg(target_os = "macos")]
    mac::detach(view, editor);
    #[cfg(not(target_os = "macos"))]
    let _ = (view, editor);
}

/// The text changed outside Writing Tools: whatever it was doing in the window of `view` ends.
///
/// # Safety
/// `view` is a live `NSView`, on the main thread.
pub unsafe fn text_changed(view: *mut std::ffi::c_void) {
    #[cfg(target_os = "macos")]
    // SAFETY: as the caller promises.
    unsafe {
        mac::text_changed(view)
    };
    #[cfg(not(target_os = "macos"))]
    let _ = view;
}

/// Runs the app menus' Writing Tools item of this title (Show Writing Tools, Proofread, Rewrite…) for the view with
/// the keyboard, as a text view's context menu does. False without one.
pub fn perform(title: &str) -> bool {
    #[cfg(target_os = "macos")]
    return mac::perform(title);
    #[cfg(not(target_os = "macos"))]
    {
        let _ = title;
        false
    }
}
