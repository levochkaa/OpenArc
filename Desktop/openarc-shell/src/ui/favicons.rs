//! Site icons: the icon each page showed last, as the engine recorded it in the profile's Favicons database, read
//! through the Rust core (`CoreHistoryStore::page_icons`), the way the AppKit interface's `BrowserFaviconCache` gets
//! the recorded ones.

use std::{
    cell::RefCell,
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, OnceLock},
};

use gpui::RenderImage;
use image::Frame;
use openarc_core::search::history::CoreHistoryStore;

static STORE: OnceLock<Arc<CoreHistoryStore>> = OnceLock::new();

thread_local! {
    /// By page address; `None` for a page with no recorded icon yet.
    static ICONS: RefCell<HashMap<String, Option<Arc<RenderImage>>>> = RefCell::default();
}

/// Reads icons from the engine's profile folder from here on.
pub fn set_profile(directory: PathBuf) {
    let _ = STORE.set(CoreHistoryStore::new(vec![directory.to_string_lossy().into_owned()]));
}

/// The page's recorded icon, if the engine has one.
pub fn icon(page_url: &str) -> Option<Arc<RenderImage>> {
    if page_url.is_empty() {
        return None;
    }
    if let Some(known) = ICONS.with(|icons| icons.borrow().get(page_url).cloned()) {
        return known;
    }
    let image = STORE.get().and_then(|store| {
        let data = store.page_icons(vec![page_url.to_owned()]).remove(page_url)?;
        decode(&data)
    });
    ICONS.with(|icons| icons.borrow_mut().insert(page_url.to_owned(), image.clone()));
    image
}

/// Takes the icon a page just showed, fetched from its address.
pub fn store(page_url: &str, data: &[u8]) -> bool {
    let Some(image) = decode(data) else { return false };
    ICONS.with(|icons| icons.borrow_mut().insert(page_url.to_owned(), Some(image)));
    true
}

/// Fetches an icon's address off the main thread (macOS).
pub async fn fetch(icon_url: String, executor: gpui::BackgroundExecutor) -> Option<Vec<u8>> {
    executor.spawn(async move { openarc_native::fetch(&icon_url) }).await
}

/// Forgets what is known of a page's icon, for one that changed or was just recorded.
pub fn forget(page_url: &str) {
    ICONS.with(|icons| icons.borrow_mut().remove(page_url));
}

fn decode(data: &[u8]) -> Option<Arc<RenderImage>> {
    let mut image = image::load_from_memory(data).ok()?.into_rgba8();
    // GPUI takes BGRA.
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}
