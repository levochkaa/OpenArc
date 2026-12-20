//! The GPUI composer owns one native speech session per recording on the main thread.
use std::ffi::{CStr, CString, c_char, c_void};

mod ffi {
    use std::ffi::{c_char, c_void};

    unsafe extern "C" {
        pub fn oa_chat_record() -> *mut c_void;
        pub fn oa_chat_cancel(token: *mut c_void);
        pub fn oa_chat_level(token: *mut c_void) -> f32;
        pub fn oa_chat_finish(token: *mut c_void);
        pub fn oa_chat_result(token: *mut c_void, failed: *mut bool) -> *mut c_char;
        pub fn oa_chat_free(text: *mut c_char);
        pub fn oa_chat_dictation_languages() -> *mut c_char;
        pub fn oa_chat_dictation_key() -> *mut c_char;
        pub fn oa_chat_set_dictation_key(key: *const c_char);
    }
}

fn c(text: &str) -> CString {
    CString::new(text.replace('\0', "")).unwrap_or_default()
}

fn take(pointer: *mut c_char) -> String {
    if pointer.is_null() {
        return String::new();
    }
    // SAFETY: a NUL-terminated string the shim made with strdup, freed once here.
    let text = unsafe { CStr::from_ptr(pointer) }.to_string_lossy().into_owned();
    // SAFETY: as above.
    unsafe { ffi::oa_chat_free(pointer) };
    text
}

pub struct Recorder(std::ptr::NonNull<c_void>);

impl Recorder {
    pub fn start() -> Result<Self, ()> {
        // SAFETY: the shim retains the session until Drop.
        std::ptr::NonNull::new(unsafe { ffi::oa_chat_record() }).map(Self).ok_or(())
    }

    pub fn level(&self) -> f32 {
        // SAFETY: this handle owns the live session.
        unsafe { ffi::oa_chat_level(self.0.as_ptr()) }
    }

    pub fn finish(&self) {
        // SAFETY: this handle owns the live session.
        unsafe { ffi::oa_chat_finish(self.0.as_ptr()) }
    }

    pub fn result(&self) -> Option<Result<String, String>> {
        let mut failed = false;
        // SAFETY: the shim returns a newly allocated string or null while busy.
        let text = unsafe { ffi::oa_chat_result(self.0.as_ptr(), &mut failed) };
        (!text.is_null()).then(|| if failed { Err(take(text)) } else { Ok(take(text)) })
    }
}

impl Drop for Recorder {
    fn drop(&mut self) {
        // SAFETY: releases the shim's retain exactly once.
        unsafe { ffi::oa_chat_cancel(self.0.as_ptr()) }
    }
}

pub fn dictation_languages() -> Vec<(String, String)> {
    // SAFETY: on the main thread.
    let lines = take(unsafe { ffi::oa_chat_dictation_languages() });
    let parts: Vec<&str> = lines.split('\n').collect();
    parts.chunks(2).filter(|pair| pair.len() == 2).map(|pair| (pair[0].to_owned(), pair[1].to_owned())).collect()
}

/// The Whisper key, from this copy's keychain item, or empty.
pub fn dictation_key() -> String {
    // SAFETY: on the main thread.
    take(unsafe { ffi::oa_chat_dictation_key() })
}

/// Keeps the Whisper key, or removes it when empty.
pub fn set_dictation_key(key: &str) {
    // SAFETY: a C string for the call.
    unsafe { ffi::oa_chat_set_dictation_key(c(key).as_ptr()) };
}
