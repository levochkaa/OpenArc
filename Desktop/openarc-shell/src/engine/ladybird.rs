//! Ladybird (macOS), started inside a process another engine runs (docs/engine-switching.md). Its pages are
//! `BrowserChromePage`s, which the Chrome engine's layer (`openarc_chrome`) keeps and drives beside Chrome's: their ids
//! carry [`openarc_chrome::LADYBIRD_PAGE_TAG`] and their events come through that layer's sink.

use std::ffi::c_void;

use super::{ChromeEngine, MediaAction, PageCommand, PageEngine, PageId};

pub struct LadybirdEngine;

impl PageEngine for LadybirdEngine {
    fn name(&self) -> &'static str {
        "ladybird"
    }

    unsafe fn create_page(&self, parent: *mut c_void, size: (i32, i32), url: &str, hidden: bool) -> Option<PageId> {
        // SAFETY: the caller vouches for `parent`.
        unsafe { self.create_page_in_profile(parent, size, url, hidden, None) }
    }

    unsafe fn create_page_in_profile(
        &self,
        parent: *mut c_void,
        _size: (i32, i32),
        url: &str,
        hidden: bool,
        profile_path: Option<&str>,
    ) -> Option<PageId> {
        // SAFETY: the caller vouches for `parent`.
        unsafe { openarc_chrome::create_ladybird_page(parent, url, hidden, profile_path, false) }
    }

    unsafe fn create_private_page(&self, parent: *mut c_void, url: &str, hidden: bool) -> Option<PageId> {
        // SAFETY: the caller vouches for `parent`.
        unsafe { openarc_chrome::create_ladybird_page(parent, url, hidden, None, true) }
    }

    fn has_private_pages(&self) -> bool {
        true
    }

    /// Ladybird takes the address as it is: its layer answers `openarc://` itself.
    fn load(&self, page: PageId, url: &str) {
        openarc_chrome::load_url(page, url);
    }

    fn command(&self, page: PageId, command: PageCommand) {
        ChromeEngine.command(page, command);
    }

    fn set_hidden(&self, page: PageId, hidden: bool) {
        ChromeEngine.set_hidden(page, hidden);
    }

    fn set_focus(&self, page: PageId, focus: bool) {
        ChromeEngine.set_focus(page, focus);
    }

    fn set_bounds(&self, _page: PageId, _bounds: (i32, i32, i32, i32)) {}

    fn close(&self, page: PageId) {
        ChromeEngine.close(page);
    }

    unsafe fn attach_page(&self, page: PageId, parent: *mut c_void) -> bool {
        // SAFETY: the caller vouches for `parent`.
        unsafe { ChromeEngine.attach_page(page, parent) }
    }

    fn find(&self, page: PageId, text: &str, forward: bool, find_next: bool) {
        ChromeEngine.find(page, text, forward, find_next);
    }

    fn stop_finding(&self, page: PageId) {
        ChromeEngine.stop_finding(page);
    }

    fn evaluate(&self, page: PageId, script: &str, done: Box<dyn FnOnce(Option<String>)>) {
        ChromeEngine.evaluate(page, script, done);
    }

    fn renderer_process_id(&self, page: PageId) -> Option<u32> {
        ChromeEngine.renderer_process_id(page)
    }

    fn capture_preview(&self, page: PageId, pixel_width: f64, done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        ChromeEngine.capture_preview(page, pixel_width, done);
    }

    fn capture_region(&self, page: PageId, fraction: [f64; 4], done: Box<dyn FnOnce(Option<Vec<u8>>)>) {
        ChromeEngine.capture_region(page, fraction, done);
    }

    fn set_muted(&self, page: PageId, muted: bool) {
        ChromeEngine.set_muted(page, muted);
    }

    fn control_media(&self, page: PageId, action: MediaAction) {
        ChromeEngine.control_media(page, action);
    }

    fn set_media_volume(&self, page: PageId, volume: f64) {
        ChromeEngine.set_media_volume(page, volume);
    }

    fn set_picture_in_picture(&self, page: PageId, active: bool) {
        ChromeEngine.set_picture_in_picture(page, active);
    }

    fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
        ChromeEngine.answer_permission(prompt, allowed);
    }

    fn cancel_download(&self, id: u32) {
        ChromeEngine.cancel_download(id);
    }

    fn fill_password(&self, page: PageId, frame: &str, url_prefix: &str, username: &str, password: &str) {
        ChromeEngine.fill_password(page, frame, url_prefix, username, password);
    }

    /// Ladybird's layer answers the methods the agent CLI uses (`Runtime.evaluate`, `Page.captureScreenshot`).
    fn devtools(&self, page: PageId, method: &str, params: &str, done: Box<dyn FnOnce(Option<String>)>) {
        ChromeEngine.devtools(page, method, params, done);
    }

    fn reload_ignoring_cache(&self, page: PageId) {
        ChromeEngine.reload_ignoring_cache(page);
    }

    fn zoom_level(&self, page: PageId) -> f64 {
        ChromeEngine.zoom_level(page)
    }

    fn set_zoom_level(&self, page: PageId, level: f64) {
        ChromeEngine.set_zoom_level(page, level);
    }

    fn print(&self, page: PageId) {
        ChromeEngine.print(page);
    }

    fn certificate_chain(&self, page: PageId) -> Vec<Vec<u8>> {
        ChromeEngine.certificate_chain(page)
    }

    /// Ladybird's own remote DevTools, where its layer offers them.
    fn show_devtools(&self, page: PageId, panel: Option<&str>) {
        ChromeEngine.show_devtools(page, panel);
    }

    fn send_action(&self, page: PageId, selector: &str) -> bool {
        ChromeEngine.send_action(page, selector)
    }

    fn save_page(&self, page: PageId, path: &str, format: i32) -> bool {
        ChromeEngine.save_page(page, path, format)
    }

    fn quit(&self) {
        openarc_chrome::quit_ladybird();
    }
}
