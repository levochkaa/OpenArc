//! The blocker as a C function, which the engine calls for each request without going through Java
//! (`openarc::embed::RequestFilter` in Chromium/engine).

use std::ffi::{c_char, c_void, CStr};

use openarc_core::content_blocking::{blocker::resource_type, request_blocker};

/// Whether a request should not load. `source_url` is null when the frame that asks is no web page.
///
/// # Safety
/// The addresses are C strings, or null.
unsafe extern "C" fn should_block(
    _context: *mut c_void,
    url: *const c_char,
    source_url: *const c_char,
    document_url: *const c_char,
    engine_type: i64,
) -> bool {
    let text = |address: *const c_char| {
        // SAFETY: the caller's strings live through the call.
        (!address.is_null()).then(|| unsafe { CStr::from_ptr(address) }.to_string_lossy().into_owned())
    };
    let kind = i32::try_from(engine_type).ok().and_then(resource_type);
    let (Some(url), Some(document_url), Some(kind)) = (text(url), text(document_url), kind) else {
        return false;
    };
    request_blocker().should_block(url, text(source_url), document_url, kind)
}

/// `RequestFilter.address()` in Kotlin (Android/core).
#[no_mangle]
extern "system" fn Java_com_levochkaa_openarc_core_RequestFilter_address(
    _env: *mut c_void,
    _class: *mut c_void,
) -> i64 {
    should_block as *const () as i64
}

#[cfg(test)]
mod tests {
    use openarc_core::content_blocking::{
        blocker::{CoreContentBlockingSettings, CoreFilterListKind},
        CoreFilterEngine,
    };

    use super::*;

    #[test]
    fn the_engine_asks_the_process_blocker() {
        let blocker = request_blocker();
        blocker.install(CoreFilterListKind::Ads, Some(CoreFilterEngine::from_text("||ads.example^".into())));
        blocker.update(CoreContentBlockingSettings { blocks_ads: true, ..Default::default() });
        let blocks = |url: &CStr, engine_type| unsafe {
            should_block(
                std::ptr::null_mut(),
                url.as_ptr(),
                std::ptr::null(),
                c"https://news.example/".as_ptr(),
                engine_type,
            )
        };
        assert!(blocks(c"https://ads.example/a.js", 3));
        assert!(!blocks(c"https://news.example/a.js", 3));
        assert!(!blocks(c"https://ads.example/", 0));
        assert!(!unsafe {
            should_block(std::ptr::null_mut(), std::ptr::null(), std::ptr::null(), std::ptr::null(), 3)
        });
    }
}
