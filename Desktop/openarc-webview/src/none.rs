//! A build without the system web view (Linux without WebKitGTK's headers on the build host): nothing runs.

use std::ffi::c_void;

use crate::PageId;

type Callback<T> = Box<dyn FnOnce(T)>;

pub fn installed() -> bool {
    false
}

pub fn available() -> bool {
    false
}

pub fn run_on_main(_work: Box<dyn FnOnce() + Send>) {}

/// # Safety
///
/// Nothing is made.
pub unsafe fn create_page(_: *mut c_void, _: &str, _: bool, _: Option<&str>, _: bool) -> Option<PageId> {
    None
}

/// # Safety
///
/// Nothing is attached.
pub unsafe fn attach_page(_: PageId, _: *mut c_void) -> bool {
    false
}

pub fn load(_: PageId, _: &str) {}
pub fn command(_: PageId, _: i32) {}
pub fn set_hidden(_: PageId, _: bool) {}
pub fn set_focus(_: PageId, _: bool) {}
pub fn set_bounds(_: PageId, _: (i32, i32, i32, i32)) {}
pub fn set_clipboard_sink(_: fn(&str)) {}
pub fn set_device_scale(_: PageId, _: f32) {}
pub fn page_frame(_: PageId) -> Option<(u32, u32, Vec<u8>)> {
    None
}
pub fn page_input(_: PageId, _: crate::PageInput<'_>) {}
pub fn close(_: PageId) {}
pub fn find(_: PageId, _: &str, _: bool) {}
pub fn stop_finding(_: PageId) {}
pub fn zoom(_: PageId) -> f64 {
    1.
}
pub fn set_zoom(_: PageId, _: f64) {}
pub fn evaluate(_: PageId, _: &str, done: Callback<Option<String>>) {
    done(None);
}
pub fn capture_preview(_: PageId, _: f64, done: Callback<Option<Vec<u8>>>) {
    done(None);
}
pub fn capture_region(_: PageId, _: [f64; 4], done: Callback<Option<Vec<u8>>>) {
    done(None);
}
pub fn set_muted(_: PageId, _: bool) {}
pub fn print(_: PageId) {}
pub fn answer_permission(_: u64, _: Option<bool>) {}
pub fn cancel_download(_: u32) {}
pub fn process_id(_: PageId) -> Option<u32> {
    None
}
pub fn certificate_chain(_: PageId) -> Vec<Vec<u8>> {
    Vec::new()
}
pub fn show_devtools(_: PageId, _: Option<&str>) {}
pub fn send_action(_: PageId, _: &str) -> bool {
    false
}
pub fn save_page(_: PageId, _: &str, _: i32) -> bool {
    false
}
pub fn devtools(_: PageId, _: &str, _: &str, done: Callback<Option<String>>) {
    done(None);
}
pub fn set_content_rules(_: &str, _: &str, _: Option<&str>) {}
pub fn has_content_rules(_: &str, done: Callback<bool>) {
    done(false);
}
pub fn answer_dialog(_: u64, _: bool, _: Option<&str>) {}
pub fn context_command(_: PageId, _: &str, _: &str) {}
pub fn set_request_filter(_: crate::RequestFilter) {}
pub fn clear_site_data(_: &str, done: Callback<bool>) {
    done(false);
}
pub fn add_cookies(_: Option<&str>, _: bool, _: &str, done: Box<dyn FnOnce()>) {
    done();
}
