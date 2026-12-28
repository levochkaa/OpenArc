//! Site icons: the icon each page showed last, as the engine recorded it in the profile's Favicons database, read
//! through the Rust core (`CoreHistoryStore::page_own_icon`), the way the AppKit interface's `BrowserFaviconCache` gets
//! the recorded ones.

use std::{
    cell::{Cell, RefCell},
    collections::HashMap,
    path::PathBuf,
    sync::{Arc, OnceLock, Weak},
};

use gpui::RenderImage;
use image::Frame;
use openarc_core::search::history::CoreHistoryStore;

thread_local! {
    /// A private render can draw more views synchronously. None may use the ordinary
    /// window's icon store or queue the address for the icon service.
    static PRIVATE_DEPTH: Cell<usize> = const { Cell::new(0) };
}

#[must_use]
pub(super) struct PrivateIcons(std::marker::PhantomData<std::rc::Rc<()>>);

impl Drop for PrivateIcons {
    fn drop(&mut self) {
        PRIVATE_DEPTH.set(PRIVATE_DEPTH.get() - 1);
    }
}

/// Keep the guard on this UI thread for the lifetime of a synchronous render.
pub(super) fn private_scope(incognito: bool) -> Option<PrivateIcons> {
    incognito.then(|| {
        PRIVATE_DEPTH.set(PRIVATE_DEPTH.get() + 1);
        PrivateIcons(std::marker::PhantomData)
    })
}

fn private_icons() -> bool {
    PRIVATE_DEPTH.get() != 0
}

static STORE: OnceLock<Arc<CoreHistoryStore>> = OnceLock::new();
/// The other profiles' histories, by folder name: one store each, so the pages a profile showed in this session
/// stay searchable beside what the engine has written.
static PROFILE_STORES: std::sync::Mutex<Option<HashMap<String, Arc<CoreHistoryStore>>>> = std::sync::Mutex::new(None);

/// The history of a profile: the window's own, or another profile's, made on first use. None for a profile that is
/// unknown or retired, which must not fall back to the window's history.
pub(super) fn profile_store(profile: &str) -> Option<Arc<CoreHistoryStore>> {
    if profile == crate::profiles::WINDOW_PROFILE {
        return STORE.get().cloned();
    }
    if !crate::profiles::profiles().iter().any(|entry| entry.directory_name == profile) {
        return None;
    }
    let mut stores = PROFILE_STORES.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    let stores = stores.get_or_insert_with(HashMap::new);
    if let Some(store) = stores.get(profile) {
        return Some(store.clone());
    }
    let store = CoreHistoryStore::new(vec![crate::profiles::directory(profile)?]);
    stores.insert(profile.to_owned(), store.clone());
    Some(store)
}

/// How long a page's missing icon is not asked for again.
const MISS_RETRY: std::time::Duration = std::time::Duration::from_secs(3);

thread_local! {
    /// By page address; `None` for a page with no recorded icon yet.
    static ICONS: RefCell<HashMap<String, Option<Arc<RenderImage>>>> = RefCell::default();
    /// By page address: the page's icon, or its site's for a page without one.
    static SITE_ICONS: RefCell<HashMap<String, Option<Arc<RenderImage>>>> = RefCell::default();
    /// By page address: when the profile last had no icon for it.
    static SITE_MISSES: RefCell<HashMap<String, crate::clock::Instant>> = RefCell::default();
    /// By page address: how many times the profile had no icon for it.
    static MISS_COUNTS: RefCell<HashMap<String, u32>> = RefCell::default();
    /// By site (scheme and host): the first icon one of its pages showed in this run, standing in for the site's
    /// recorded one until the engine has written it to the profile.
    static SITE_SHOWN: RefCell<HashMap<String, Arc<RenderImage>>> = RefCell::default();
    /// Share the decoded pixels of identical icons without extending any page's lifetime.
    static DECODED: RefCell<HashMap<[u8; 32], Weak<RenderImage>>> = RefCell::default();
}

/// Decodes a site icon, one picture for all pages with the same data.
fn decode_icon(data: &[u8]) -> Option<Arc<RenderImage>> {
    let digest = openarc_core::sync::archive::sha256(data);
    if let Some(known) = DECODED.with_borrow(|decoded| decoded.get(&digest).and_then(Weak::upgrade)) {
        return Some(known);
    }
    let image = decode(data)?;
    DECODED.with_borrow_mut(|decoded| {
        // Bound the index even if every page has a different icon. Clearing weak entries leaves
        // the pictures in use alone and avoids scanning the entire map for each new icon.
        if decoded.len() >= 2048 {
            decoded.clear();
        }
        decoded.insert(digest, Arc::downgrade(&image));
    });
    Some(image)
}

/// Reads icons and the history from the engine's profile folder from here on.
pub fn set_profile(directory: PathBuf) {
    let store = CoreHistoryStore::new(vec![directory.to_string_lossy().into_owned()]);
    // The history is read into memory on another thread now, so the command bar's first typed text finds it.
    store.prepare_search_index();
    let _ = STORE.set(store);
}

/// The pages the profile visited, from the same history the icons come from: the best matches of `query`, or the
/// latest when it is empty, for agents (`openarc history`). The engine keeps its database locked, so this reads a
/// copy of it first and waits for that: call it off the main thread.
#[cfg_attr(not(target_os = "macos"), allow(dead_code))]
pub fn history_pages(query: &str, maximum: u32) -> Vec<openarc_core::import::CoreSearchDocument> {
    let Some(store) = STORE.get() else { return Vec::new() };
    store.prepare_search_index();
    store.wait_for_search_index();
    store.pages(query.to_owned(), maximum)
}

/// Keeps another browser's pages searchable beside the profile's own history, as an import brings them.
pub fn import_history(profile: String, documents: Vec<openarc_core::import::CoreSearchDocument>) {
    if let Some(history) = CommandHistory::open(profile) {
        history.store.import_documents(documents);
    }
}

/// The command bar keeps the history of its source Space, including while a small window has the focus.
/// Incognito and sign-in windows never attach a history.
pub(super) struct CommandHistory {
    pub(super) profile: String,
    store: Arc<CoreHistoryStore>,
}

impl CommandHistory {
    pub(super) fn open(profile: String) -> Option<Self> {
        let store = profile_store(&profile)?;
        // Rebuild a locked profile's index while the bar opens, before its first keystroke.
        store.prepare_search_index();
        Some(Self { profile, store })
    }

    pub(super) fn suggestions(
        &self,
        query: &str,
        maximum: u32,
    ) -> Vec<openarc_core::search::history::CoreHistorySuggestion> {
        if maximum == 0 {
            return Vec::new();
        }
        self.store.prepare_search_index();
        let engine = crate::ui::settings::prefs::profile_search_engine(&self.profile);
        self.store.suggestions(
            query.to_owned(),
            maximum,
            Some(openarc_core::web::search_engine::search_results_prefix(engine)),
        )
    }

    pub(super) fn remove(&self, url: &str) {
        self.store.remove_page(url.to_owned());
    }

    pub(super) fn recent_visits(&self, maximum: u32) -> Vec<openarc_core::search::history::CoreHistorySuggestion> {
        self.store.prepare_search_index();
        self.store.recent_suggestions(maximum)
    }

    pub(super) fn recent_searches(&self, maximum: u32) -> Vec<String> {
        self.store.prepare_search_index();
        self.store.recent_searches(crate::ui::settings::prefs::profile_search_engine(&self.profile), maximum)
    }

    pub(super) fn recent_site_results(&self, prefix: String, maximum: u32) -> Vec<(String, String)> {
        self.store.prepare_search_index();
        self.store
            .recent_suggestions_with_prefix(prefix, maximum)
            .into_iter()
            .map(|page| (page.title, page.url_string))
            .collect()
    }
}

#[test]
fn a_site_row_and_its_removal_stay_in_the_source_profile() {
    let page = "https://example.test/search?q=one";
    let history = |profile: &str| {
        let store = CoreHistoryStore::new(Vec::new());
        store.note_visit(profile.into(), page.into());
        CommandHistory { profile: profile.to_owned(), store }
    };
    let home = history("Default");
    let other = history("Profile 1");
    let prefix = "https://example.test/search?q=";
    assert_eq!(other.recent_site_results(prefix.into(), 5)[0].0, "Profile 1");
    other.remove(page);
    assert!(other.recent_site_results(prefix.into(), 5).is_empty());
    assert_eq!(home.recent_site_results(prefix.into(), 5)[0].0, "Default");
}

/// The latest pages visited on `host`, as title and address, for a pinned tab's recent pages
/// (`BrowserChromeModel.recentSuggestions(onHost:)`).
pub fn recent_pages(host: &str, maximum: u32) -> Vec<(String, String)> {
    let Some(store) = STORE.get() else { return Vec::new() };
    store.prepare_search_index();
    store
        .suggestions(host.to_owned(), maximum, None)
        .into_iter()
        .filter(|suggestion| {
            openarc_core::web::display::url_host(&suggestion.url_string)
                .is_some_and(|page_host| page_host.eq_ignore_ascii_case(host))
        })
        .map(|suggestion| (suggestion.title, suggestion.url_string))
        .collect()
}

/// The page's recorded icon, if the engine has one.
pub fn icon(page_url: &str) -> Option<Arc<RenderImage>> {
    if private_icons() || page_url.is_empty() {
        return None;
    }
    if let Some(known) = ICONS.with(|icons| icons.borrow().get(page_url).cloned()) {
        return known;
    }
    let image = STORE.get().and_then(|store| decode_icon(&store.page_own_icon(page_url)?));
    ICONS.with(|icons| icons.borrow_mut().insert(page_url.to_owned(), image.clone()));
    image
}

/// The page's recorded icon, or its site's for a page without one, as the Library's archived rows show it.
pub fn page_or_site_icon(page_url: &str) -> Option<Arc<RenderImage>> {
    if private_icons() || page_url.is_empty() {
        return None;
    }
    if let Some(known) = SITE_ICONS.with(|icons| icons.borrow().get(page_url).cloned()) {
        return known;
    }
    // A miss is asked again a moment later: the engine may be writing its database, which then refuses the read,
    // and the core keeps the answers it did read.
    if SITE_MISSES.with(|misses| misses.borrow().get(page_url).is_some_and(|at| at.elapsed() < MISS_RETRY)) {
        return None;
    }
    let image = STORE.get().and_then(|store| {
        let pages = vec![page_url.to_owned()];
        // The core keeps a miss; asked again after a while, it reads the database again, as the engine records a
        // site's icon some seconds after its page showed it (a row of a Space laid out before then kept none).
        store.forget_missing_icons(&pages);
        let icons = store.page_icons(pages);
        decode_icon(&icons.get(page_url)?.0)
    });
    match &image {
        Some(_) => SITE_ICONS.with(|icons| icons.borrow_mut().insert(page_url.to_owned(), image.clone())),
        None => {
            SITE_MISSES.with(|misses| misses.borrow_mut().insert(page_url.to_owned(), crate::clock::Instant::now()));
            // The rows ask again once the retry is due, a few times: nothing else may draw them by then.
            let asked = MISS_COUNTS.with(|counts| {
                let mut counts = counts.borrow_mut();
                let count = counts.entry(page_url.to_owned()).or_insert(0);
                *count += 1;
                *count
            });
            if asked <= MISS_REDRAWS
                && let Some(retry) = RETRY.get()
            {
                retry.try_send(()).ok();
            }
            None
        }
    };
    image
}

/// The pages whose icon the icon service is asked for, each once, and where the answers go.
static SERVICE: OnceLock<async_channel::Sender<String>> = OnceLock::new();
/// A missed site icon's retry coming due: the windows draw again then.
static RETRY: OnceLock<async_channel::Sender<()>> = OnceLock::new();
/// How many times a page's missing site icon brings a redraw: the engine commits a page's icon to the profile some
/// seconds after showing it.
const MISS_REDRAWS: u32 = 5;

thread_local! {
    static REQUESTED: RefCell<std::collections::HashSet<String>> = RefCell::default();
    /// Pages the icon service had no icon for: they keep no icon until they show their own, as the Mac app's
    /// `BrowserFaviconCache` keeps a failed load (a site icon recorded later for another of the site's pages does not
    /// reach them).
    static SERVICE_FAILED: RefCell<std::collections::HashSet<String>> = RefCell::default();
    /// Pages that named an icon address of their own in this run: they show only the icon fetched from it, none
    /// while it loads or when it fails, as a loaded tab in the Mac app shows its `faviconURLString` alone. The site's
    /// recorded icon and the icon service stand in only for pages that named none, such as unloaded tabs.
    static NAMED: RefCell<std::collections::HashSet<String>> = RefCell::default();
    /// Pages that finished loading in this run: one that named no icon shows none, as a loaded tab whose page reported
    /// no icon (a page answering 401) has no `faviconURLString` in the Mac app, rather than its site's recorded one.
    static LOADED: RefCell<std::collections::HashSet<String>> = RefCell::default();
    /// The same two, by tab and address: what a tab's own page did, which the tab keeps after its page is gone, as
    /// the Mac app's tab keeps its `faviconURLString`.
    static NAMED_BY_TAB: RefCell<std::collections::HashSet<(String, String)>> = RefCell::default();
    static LOADED_BY_TAB: RefCell<std::collections::HashSet<(String, String)>> = RefCell::default();
}

/// Notes that the page at `page_url` named its icon's address (`PageEvent::FaviconChanged`).
pub fn note_named(tab: &str, page_url: &str) {
    NAMED.with(|named| named.borrow_mut().insert(page_url.to_owned()));
    NAMED_BY_TAB.with(|named| named.borrow_mut().insert((tab.to_owned(), page_url.to_owned())));
}

/// Notes that the page at `page_url` finished loading in a tab.
pub fn note_loaded(tab: &str, page_url: &str) {
    LOADED.with(|loaded| loaded.borrow_mut().insert(page_url.to_owned()));
    LOADED_BY_TAB.with(|loaded| loaded.borrow_mut().insert((tab.to_owned(), page_url.to_owned())));
}

/// Asks the icon service for the icons of web pages the profile has no record of, from here on, and draws the
/// windows again as each arrives (`BrowserFaviconCache.loadImageIfNeeded`).
pub fn start_service(cx: &mut gpui::App) {
    let (sender, receiver) = async_channel::unbounded::<String>();
    if SERVICE.set(sender).is_err() {
        return;
    }
    let (retry, retries) = async_channel::unbounded::<()>();
    RETRY.set(retry).ok();
    cx.spawn(async move |cx| {
        while retries.recv().await.is_ok() {
            cx.background_executor().timer(MISS_RETRY + std::time::Duration::from_millis(100)).await;
            while retries.try_recv().is_ok() {}
            cx.update(redraw);
        }
    })
    .detach();
    cx.spawn(async move |cx| {
        while let Ok(page_url) = receiver.recv().await {
            let Some(service) = openarc_core::web::links::site_favicon_service_url(page_url.clone()) else { continue };
            let fetched = cx.background_executor().spawn(async move {
                openarc_native::request("GET", &service, &[], None)
                    .filter(|(status, _)| (200..300).contains(status))
                    .map(|(_, body)| body)
            });
            cx.spawn(async move |cx| {
                if let Some(data) = fetched.await
                    && store(&page_url, &data)
                {
                    cx.update(redraw);
                } else {
                    SERVICE_FAILED.with(|failed| failed.borrow_mut().insert(page_url));
                }
            })
            .detach();
        }
    })
    .detach();
}

/// Draws the browser windows and Settings again, for an icon that arrived.
fn redraw(cx: &mut gpui::App) {
    crate::ui::window::windows::redraw_all(cx);
    crate::ui::settings::redraw(cx);
}

/// The icon a row shows for a page (`Tab.faviconURL`): the page's own, else its site's from the profile's records,
/// else the icon service's for a web page, which arrives later.
pub fn shown_icon(page_url: &str) -> Option<Arc<RenderImage>> {
    tab_icon(page_url, None)
}

/// A tab's icon as `shown_icon` gives a page's, for `tab`: only a tab whose own page named an icon shows just that
/// one, or none for one that loaded naming none, as the Mac app's tab keeps its own `faviconURLString`; another tab
/// of the same address that never loaded it shows its site's recorded icon. Without a tab, by address alone.
pub fn tab_icon(page_url: &str, tab: Option<&str>) -> Option<Arc<RenderImage>> {
    if private_icons() {
        return None;
    }
    // What a page named or did when it loaded is its own tab's: another tab of the same address, not loaded, shows
    // its site's recorded icon, as the Mac app's unloaded tab does (`faviconURLString` is per tab).
    let key = |tab: &str| (tab.to_owned(), page_url.to_owned());
    let named = match tab {
        Some(tab) => NAMED_BY_TAB.with(|named| named.borrow().contains(&key(tab))),
        None => NAMED.with(|named| named.borrow().contains(page_url)),
    };
    let loaded = match tab {
        Some(tab) => LOADED_BY_TAB.with(|loaded| loaded.borrow().contains(&key(tab))),
        None => LOADED.with(|loaded| loaded.borrow().contains(page_url)),
    };
    if named {
        return icon(page_url);
    }
    if loaded && !SERVICE_FAILED.with(|failed| failed.borrow().contains(page_url)) {
        return None;
    }
    let Some(store) = STORE.get() else { return address_icon(page_url) };
    // Rows out of sight (another Space's page, laid out for assistive technology) ask nothing: the Mac app's rows ask
    // as they draw.
    if OUT_OF_SIGHT.get() {
        return None;
    }
    // A page no tab of it decides shows what the Mac app's `BrowserFaviconCache` shows for an unloaded tab
    // (`pageIconURL`): the page's own icon once it shows one or the icon service sends it, else the profile's
    // recorded icon of the page or its site as the core first read it, a miss kept as the core keeps it. A site's
    // icon the engine records later, from another of its pages, does not reach it.
    if let Some(image) = icon(page_url) {
        return Some(image);
    }
    if let Some(image) = RECORDED.with(|recorded| recorded.borrow().get(page_url).cloned()) {
        return Some(image);
    }
    let pages = vec![page_url.to_owned()];
    if let Some(image) = store.page_icons(pages).get(page_url).and_then(|data| decode_icon(&data.0)) {
        RECORDED.with(|recorded| recorded.borrow_mut().insert(page_url.to_owned(), image.clone()));
        return Some(image);
    }
    if openarc_core::share::is_web_address(page_url)
        && !SERVICE_FAILED.with(|failed| failed.borrow().contains(page_url))
        && let Some(service) = SERVICE.get()
        && REQUESTED.with(|requested| requested.borrow_mut().insert(page_url.to_owned()))
    {
        service.try_send(page_url.to_owned()).ok();
    }
    None
}

thread_local! {
    /// Whether the rows drawn now are out of sight (another Space's page, laid out for assistive technology).
    static OUT_OF_SIGHT: Cell<bool> = const { Cell::new(false) };
    /// By page address: the recorded icon of the page or its site a row in sight read (`tab_icon`).
    static RECORDED: RefCell<HashMap<String, Arc<RenderImage>>> = RefCell::default();
}

/// Lays out rows out of sight, such as another Space's page that assistive technology reads: their icons are asked
/// for once they come into sight, as the Mac app's rows ask only as they draw.
pub fn out_of_sight<R>(lay_out: impl FnOnce() -> R) -> R {
    let before = OUT_OF_SIGHT.replace(true);
    let result = lay_out();
    OUT_OF_SIGHT.set(before);
    result
}

/// The icon a row shows for an address no tab of it decides, such as a saved sign-in's site
/// (`BrowserFaviconCache.pageIconURL`): the page's own, else its site's from the profile's records, else the icon
/// service's for a web page, which arrives later.
pub fn address_icon(page_url: &str) -> Option<Arc<RenderImage>> {
    if private_icons() {
        return None;
    }
    // The site's icon one of its pages showed in this run, which the engine records a little later: rows laid out
    // right after an import (every Space's, for assistive technology) ask before then, and the icon service has
    // none for a site it cannot reach, where the Mac app's rows, asking later, find the recorded one.
    let site_shown = || site_of(page_url).and_then(|site| SITE_SHOWN.with(|shown| shown.borrow().get(&site).cloned()));
    if SERVICE_FAILED.with(|failed| failed.borrow().contains(page_url)) {
        return icon(page_url).or_else(site_shown);
    }
    if let Some(image) = icon(page_url).or_else(|| page_or_site_icon(page_url)).or_else(site_shown) {
        return Some(image);
    }
    if openarc_core::share::is_web_address(page_url)
        && let Some(service) = SERVICE.get()
        && REQUESTED.with(|requested| requested.borrow_mut().insert(page_url.to_owned()))
    {
        service.try_send(page_url.to_owned()).ok();
    }
    None
}

/// Takes the icon a page just showed, fetched from its address.
pub fn store(page_url: &str, data: &[u8]) -> bool {
    let Some(image) = decode_icon(data) else { return false };
    if let Some(site) = site_of(page_url) {
        SITE_SHOWN.with(|shown| {
            shown.borrow_mut().entry(site).or_insert_with(|| image.clone());
        });
    }
    ICONS.with(|icons| icons.borrow_mut().insert(page_url.to_owned(), Some(image)));
    true
}

/// A web page's site, as its scheme and host: `https://example.com`.
fn site_of(page_url: &str) -> Option<String> {
    let (scheme, rest) = page_url.split_once("://")?;
    let host = rest.split(['/', '?', '#']).next().filter(|host| !host.is_empty())?;
    matches!(scheme, "http" | "https").then(|| format!("{scheme}://{}", host.to_ascii_lowercase()))
}

/// The page's recorded icon as the engine stored it, for a picture drawn outside GPUI.
pub fn icon_data(page_url: &str) -> Option<Vec<u8>> {
    if private_icons() {
        return None;
    }
    STORE.get()?.page_own_icon(page_url)
}

/// The page's recorded icon, or its site's, drawn into a PNG at most `side` pixels a side, for a shared link
/// (`BrowserShareConversion.png`).
pub fn png(page_url: &str, side: u32) -> Option<Vec<u8>> {
    if private_icons() {
        return None;
    }
    let store = STORE.get()?;
    let data = store.page_own_icon(page_url).or_else(|| {
        let mut icons = store.page_icons(vec![page_url.to_owned()]);
        icons.remove(page_url).map(|data| data.0)
    })?;
    let image = match image::load_from_memory(&data) {
        Ok(image) => image,
        Err(_) => image::DynamicImage::ImageRgba8(rasterize_svg(&data)?),
    };
    encode_png(image, side)
}

/// An icon a row shows, as a PNG for a menu's row, sharp on a Retina screen.
pub(crate) fn menu_png(icon: &RenderImage) -> Option<Vec<u8>> {
    let size = icon.size(0);
    let mut pixels = icon.as_bytes(0)?.to_vec();
    // GPUI keeps BGRA.
    for pixel in pixels.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    let image = image::RgbaImage::from_raw(size.width.0 as u32, size.height.0 as u32, pixels)?;
    encode_png(image::DynamicImage::ImageRgba8(image), 32)
}

/// `image` fitted into `side` pixels a side, keeping its shape, as a PNG.
pub(crate) fn encode_png(image: image::DynamicImage, side: u32) -> Option<Vec<u8>> {
    let image =
        if image.width() > side || image.height() > side { image.thumbnail(side, side) } else { image }.into_rgba8();
    let mut png = Vec::new();
    image.write_to(&mut std::io::Cursor::new(&mut png), image::ImageFormat::Png).ok()?;
    Some(png)
}

/// Fetches an icon's address off the main thread.
pub async fn fetch(icon_url: String, executor: gpui::BackgroundExecutor) -> Option<Vec<u8>> {
    executor.spawn(async move { openarc_native::fetch(&icon_url) }).await
}

/// Forgets what is known of a page's icon, for one that changed or was just recorded.
pub fn forget(page_url: &str) {
    ICONS.with(|icons| icons.borrow_mut().remove(page_url));
}

/// The icon Chromium's own pages show (`ChromiumWebUIFavicon` in the Mac app's assets).
pub(crate) fn web_ui_icon() -> Option<Arc<RenderImage>> {
    thread_local! {
        static ICON: Option<Arc<RenderImage>> = decode(include_bytes!("../../assets/icons/webui-favicon.png"));
    }
    ICON.with(Clone::clone)
}

pub(crate) fn decode(data: &[u8]) -> Option<Arc<RenderImage>> {
    let mut image = match image::load_from_memory(data) {
        Ok(image) => image.into_rgba8(),
        Err(_) => rasterize_svg(data)?,
    };
    // GPUI takes BGRA.
    for pixel in image.chunks_exact_mut(4) {
        pixel.swap(0, 2);
    }
    Some(Arc::new(RenderImage::new(vec![Frame::new(image)])))
}

/// Draws an SVG icon at 64 pixels a side, enough for a 32 pt tile on a Retina screen.
fn rasterize_svg(data: &[u8]) -> Option<image::RgbaImage> {
    const SIDE: u32 = 64;
    let tree = resvg::usvg::Tree::from_data(data, &resvg::usvg::Options::default()).ok()?;
    let mut pixmap = resvg::tiny_skia::Pixmap::new(SIDE, SIDE)?;
    let size = tree.size();
    let scale = SIDE as f32 / size.width().max(size.height());
    let transform = resvg::tiny_skia::Transform::from_scale(scale, scale)
        .post_translate((SIDE as f32 - size.width() * scale) / 2., (SIDE as f32 - size.height() * scale) / 2.);
    resvg::render(&tree, transform, &mut pixmap.as_mut());
    // tiny-skia keeps premultiplied colors; the image keeps straight ones.
    let mut pixels = pixmap.take();
    for pixel in pixels.chunks_exact_mut(4) {
        let alpha = pixel[3];
        if alpha != 0 && alpha != 255 {
            for channel in &mut pixel[..3] {
                *channel = ((*channel as u32 * 255 + alpha as u32 / 2) / alpha as u32).min(255) as u8;
            }
        }
    }
    image::RgbaImage::from_raw(SIDE, SIDE, pixels)
}

#[cfg(test)]
mod tests {
    #[test]
    fn private_render_skips_the_shared_cache_and_service_even_in_nested_views() {
        use super::*;

        let url = "https://example.test/fixture";
        let image = Arc::new(RenderImage::new(vec![Frame::new(image::RgbaImage::new(1, 1))]));
        ICONS.with_borrow_mut(|icons| icons.insert(url.to_owned(), Some(image)));
        assert!(icon(url).is_some());
        {
            let _outer = private_scope(true);
            assert!(icon(url).is_none());
            {
                let _child = private_scope(false);
                let _nested = private_scope(true);
                assert!(tab_icon(url, Some("private")).is_none());
                assert!(shown_icon(url).is_none());
                assert!(address_icon(url).is_none());
                assert!(page_or_site_icon(url).is_none());
                assert!(icon_data(url).is_none());
                assert!(png(url, 16).is_none());
            }
            assert!(icon(url).is_none());
            assert!(!REQUESTED.with_borrow(|requests| requests.contains(url)));
        }
        assert!(icon(url).is_some());
        forget(url);
    }

    #[test]
    fn a_menus_icon_keeps_its_colors() {
        let mut data = Vec::new();
        image::RgbaImage::from_pixel(64, 64, image::Rgba([200, 100, 50, 255]))
            .write_to(&mut std::io::Cursor::new(&mut data), image::ImageFormat::Png)
            .expect("a PNG encodes");
        let icon = super::decode(&data).expect("the icon decodes");
        let menu = image::load_from_memory(&super::menu_png(&icon).expect("a PNG")).expect("it decodes").into_rgba8();
        assert_eq!((menu.width(), menu.height()), (32, 32));
        assert_eq!(menu.get_pixel(16, 16).0, [200, 100, 50, 255]);
    }

    #[test]
    fn pages_with_the_same_icon_share_one_picture() {
        use super::*;

        let png = |color: [u8; 4]| {
            let mut data = Vec::new();
            image::RgbaImage::from_pixel(32, 32, image::Rgba(color))
                .write_to(&mut std::io::Cursor::new(&mut data), image::ImageFormat::Png)
                .expect("a PNG encodes");
            data
        };
        let shown = |page: &str| ICONS.with_borrow(|icons| icons[page].clone()).expect("the page has an icon");
        let (one, two, other) = ("https://shared.test/one", "https://shared.test/two", "https://other.test/");
        assert!(store(one, &png([1, 2, 3, 255])) && store(two, &png([1, 2, 3, 255])));
        assert!(store(other, &png([4, 5, 6, 255])));
        assert!(Arc::ptr_eq(&shown(one), &shown(two)));
        assert!(!Arc::ptr_eq(&shown(one), &shown(other)));

        // Nothing keeps the picture once no page shows it.
        let gone = Arc::downgrade(&shown(one));
        forget(one);
        forget(two);
        SITE_SHOWN.with_borrow_mut(|sites| sites.remove("https://shared.test"));
        assert!(gone.upgrade().is_none());
        forget(other);
        SITE_SHOWN.with_borrow_mut(|sites| sites.remove("https://other.test"));
        let fresh = decode_icon(&png([1, 2, 3, 255])).unwrap();
        assert!(gone.upgrade().is_none());
        assert!(Arc::ptr_eq(&fresh, &decode_icon(&png([1, 2, 3, 255])).unwrap()));
        assert!(decode_icon(b"invalid icon").is_none());
    }

    #[test]
    fn decodes_an_svg_icon() {
        let svg = br#"<svg xmlns='http://www.w3.org/2000/svg' viewBox='0 0 16 16'><circle cx='8' cy='8' r='7' fill='teal'/></svg>"#;
        let image = super::rasterize_svg(svg).expect("an SVG icon decodes");
        let middle = image.get_pixel(32, 32);
        assert_eq!(middle.0, [0, 128, 128, 255]);
        assert_eq!(image.get_pixel(0, 0).0[3], 0);
    }
}
