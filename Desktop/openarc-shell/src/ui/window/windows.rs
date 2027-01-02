//! Several browser windows of the profile, as the Mac app's windows (`BrowserProfileWindowGroup`): each has the same
//! Spaces and tabs and its own selected Space and tab; a change in one shows in the others at once. A tab's page
//! lives in one window at a time and moves to the window that shows it. Only the first window saves the session;
//! the others hand it their changes. The windows besides the first come back at the next launch, from the record
//! the Mac app keeps of them.

use std::{collections::HashMap, rc::Rc};

use gpui::{
    AnyElement, App, AppContext as _, Bounds, Context, EntityId, Global, Pixels, Task, TitlebarOptions, WeakEntity,
    Window, WindowBounds, WindowHandle, WindowOptions, actions, div, point, prelude::*, px, size,
};

use super::boosts::BoostsHost as _;
use super::{BrowserWindow, LivePage, SuggestionOrigin, reserve_shortcuts, screen_frames};
use crate::{
    engine::{PageEngine, PageEvent, PageId},
    platform::PageSurface,
    session::{Session, SessionStorage, TabId},
    ui::{small_window_source::SmallWindowSource, theme::Theme},
};

mod private_close;
mod unsaved_close;

actions!(openarc, [NewWindow, NewIncognitoWindow, NewBlankWindow]);

/// The Mac app's record of the windows besides the first (`BrowserAdditionalWindowRecord`), in its defaults.
const ADDITIONAL_WINDOWS_KEY: &str = "browser.windows.additional";
const RESTORE_WINDOWS_KEY: &str = "browser.settings.restoreWindowsOnLaunch";
use crate::profiles::WINDOW_PROFILE as DEFAULT_PROFILE_ID;
/// A new window opens this far right of and below the window it comes from, at its size.
const NEW_WINDOW_OFFSET: f32 = 28.;
/// A window's size where nothing gives it one: the profile's first window before its frame is kept, and a new window
/// from none or a full-screen one.
const WINDOW_SIZE: (f32, f32) = (1360., 860.);
const WINDOW_MIN_SIZE: (f32, f32) = (470., 382.);
/// The opacity of the picture a window shows of its tab's page while another window shows the page.
const MOVED_PAGE_OPACITY: f32 = 0.6;

/// How a window comes to be.
#[derive(Clone, Debug, Default)]
pub struct Opening {
    /// Another window beside the first: it shows no tab until one is picked in it, unless `tab` names one.
    pub additional: bool,
    pub space: Option<String>,
    pub tab: Option<TabId>,
    pub sidebar_size: Option<super::sidebar_width::SidebarSize>,
    /// An incognito window: a session of its own that no one saves, and pages that keep nothing.
    pub incognito: bool,
    /// A Blank Window: a session of its own that no one saves, outside the Spaces, with the profile's pages; tabs
    /// dragged out of every window land in one.
    pub blank: bool,
    /// An X11 drop opens an empty destination first, while the old window still owns the page.
    #[cfg(target_os = "linux")]
    pub(super) x11_drop: bool,
    /// The display its bounds count on: the front window's without one.
    pub display: Option<gpui::DisplayId>,
}

/// What a window knows of its place among the others.
#[derive(Default)]
pub(super) struct WindowRole {
    /// A window besides the first: it hands its session to the others instead of saving it.
    pub(super) additional: bool,
    /// An incognito window: outside the profile's windows, which share their session.
    pub(super) incognito: bool,
    /// A Blank Window: outside them too, with the profile's pages.
    pub(super) blank: bool,
    /// Full screen with the sidebar away: the page fills the screen, as AppKit's `pageFillsScreen`.
    pub(super) fills_screen: bool,
    /// The window draws its own title strip in this frame (`title_strip.rs`), and that strip's menu is open.
    pub(super) strip: bool,
    pub(super) menu_open: bool,
    /// Set only once the download and unsaved changes prompts have allowed closure.
    closing: bool,
    download_close: private_close::DownloadClose,
    unsaved_close: unsaved_close::UnsavedClose,
}

/// The Mac app's record of one window besides the first, as JSON in its defaults.
#[derive(Clone, Debug, Default, PartialEq)]
struct WindowRecord {
    profile_id: String,
    /// The frame as `NSStringFromRect` writes it, in the screen's coordinates (origin at the bottom left).
    frame: String,
    space_id: Option<String>,
    selected_tab_sync_id: Option<String>,
}

impl WindowRecord {
    fn to_json(&self) -> serde_json::Value {
        let mut object = serde_json::Map::new();
        object.insert("profileID".into(), self.profile_id.clone().into());
        object.insert("frame".into(), self.frame.clone().into());
        if let Some(space) = &self.space_id {
            object.insert("spaceID".into(), space.clone().into());
        }
        if let Some(tab) = &self.selected_tab_sync_id {
            object.insert("selectedTabSyncID".into(), tab.clone().into());
        }
        object.into()
    }

    fn from_json(value: &serde_json::Value) -> Option<Self> {
        let text = |key: &str| value.get(key).and_then(serde_json::Value::as_str).map(str::to_owned);
        Some(Self {
            profile_id: text("profileID")?,
            frame: text("frame")?,
            space_id: text("spaceID"),
            selected_tab_sync_id: text("selectedTabSyncID"),
        })
    }
}

fn records_json(records: &[WindowRecord]) -> Vec<u8> {
    serde_json::to_vec(&records.iter().map(WindowRecord::to_json).collect::<Vec<_>>()).unwrap_or_default()
}

fn records_from_json(data: &[u8]) -> Vec<WindowRecord> {
    serde_json::from_slice::<Vec<serde_json::Value>>(data)
        .map(|values| values.iter().filter_map(WindowRecord::from_json).collect())
        .unwrap_or_default()
}

/// A Today tab's page on its way to a window of another session (a Blank Window), which takes it in place of loading
/// its address anew ([`BrowserWindow::adopt_page`]).
#[derive(Default)]
struct PageHandoff(Option<(HandoffTarget, LivePage, (bool, bool, bool))>);

#[derive(PartialEq, Eq, Debug)]
struct HandoffTarget {
    owner: String,
    tab: TabId,
    profile: Option<String>,
    url: String,
}

impl HandoffTarget {
    fn new(session: &Session, id: &str) -> Option<Self> {
        let tab = session.tab(id)?;
        Some(Self {
            owner: session.window_profile().to_owned(),
            tab: id.to_owned(),
            profile: session.tab_profile(tab),
            url: tab.url().to_owned(),
        })
    }
}

/// Plan a cross-session X11 drop before mutating either window. A canceled opening hook or mismatched
/// window profile aborts the drop; a Space profile override or hook redirect skips live page reuse
/// so the destination loads a fresh page in its own store.
#[cfg(any(target_os = "linux", test))]
fn plan_x11_drop(
    destination: &Session,
    source: &Session,
    carried: &[(TabId, String, bool)],
    new: bool,
    can_move: impl Fn(&str) -> bool,
) -> Option<(Session, Option<(TabId, TabId)>)> {
    let mut session = destination.clone();
    let mut moving = None;
    for (tab, url, temporary) in carried {
        let id = session.open_tab(url);
        // An opening hook may reject a row. Never retire its source on rejection.
        let target = HandoffTarget::new(&session, &id)?;
        if *temporary {
            let mut original = HandoffTarget::new(source, tab)?;
            if original.owner != target.owner {
                return None;
            }
            original.tab.clone_from(&id);
            if original == target && moving.is_none() && can_move(tab) {
                moving = Some((tab.clone(), id));
            }
        }
    }
    if new && let Some(first) = session.selected_rows().temporary.last().cloned() {
        session.select_tab(&first);
    }
    Some((session, moving))
}

impl Global for PageHandoff {}

/// Hand off only to the tab just created in the destination session, with the same page store.
fn hand_off_page(from: WindowHandle<BrowserWindow>, tab: &str, target: HandoffTarget, cx: &mut App) {
    let Ok(Some((live, reported))) = from.update(cx, |view, window, cx| {
        let mut source = HandoffTarget::new(&view.session, tab)?;
        source.tab.clone_from(&target.tab);
        if source != target {
            return None;
        }
        view.give_page(tab, window, cx)
    }) else {
        return;
    };
    let page = live.page;
    let engine = cx.global::<Windows>().engine.clone();
    if let Some((_, previous, _)) = cx.default_global::<PageHandoff>().0.replace((target, live, reported)) {
        previous.surface.release();
        engine.close(previous.page);
    }
    cx.spawn(async move |cx| {
        cx.background_executor().timer(std::time::Duration::from_secs(2)).await;
        cx.update(|cx| {
            if cx.default_global::<PageHandoff>().0.as_ref().is_some_and(|(_, live, _)| live.page == page)
                && let Some((_, live, _)) = cx.default_global::<PageHandoff>().0.take()
            {
                live.surface.release();
                engine.close(live.page);
            }
        });
    })
    .detach();
}

/// A small window (`ui/small_window.rs`) or a Peek card (`ui/peek.rs`): its page's events come to it.
struct SmallEntry {
    id: EntityId,
    owns: Box<dyn Fn(PageId, &App) -> bool>,
    events: async_channel::Sender<PageEvent>,
}

struct Entry {
    handle: WindowHandle<BrowserWindow>,
    view: WeakEntity<BrowserWindow>,
    events: async_channel::Sender<PageEvent>,
    incognito: bool,
    profile: String,
    space_profiles: Vec<String>,
    private_downloads: Option<WeakEntity<super::download_history::Histories>>,
    /// When the window last came forward: the largest is the front window.
    forward: u64,
    /// When the window last got the keys, 0 before it has: new windows come from it.
    key: u64,
}

/// Retain the page's link and download destination until the engine confirms closure.
#[derive(Clone)]
struct PanelOwner {
    browser: Option<EntityId>,
    card: Option<EntityId>,
    profile: String,
}

/// The app's browser windows, in the order they opened, and what they share.
pub(crate) struct Windows {
    engine: Rc<dyn PageEngine>,
    storage: Option<Rc<dyn SessionStorage>>,
    activate: bool,
    waiting_for_welcome: bool,
    /// A private-only launch leaves saved regular windows untouched until their profile opens.
    pending_restore: bool,
    entries: Vec<Entry>,
    small: Vec<SmallEntry>,
    panel_owners: HashMap<PageId, PanelOwner>,
    download_pages: super::download_history::SourcePages,
    clearing_archive: std::rc::Weak<()>,
    forward: u64,
    /// Not on the Mac: where the record of the windows besides the first is kept.
    records_file: Option<std::path::PathBuf>,
    _router: Task<()>,
}

impl Global for Windows {}

/// Where the record of the windows besides the first is kept outside the Mac's defaults.
pub(crate) fn set_records_file(path: std::path::PathBuf) {
    RECORDS_FILE.with(|file| *file.borrow_mut() = Some(path));
}

thread_local! {
    static RECORDS_FILE: std::cell::RefCell<Option<std::path::PathBuf>> = const { std::cell::RefCell::new(None) };
}

pub(crate) enum FirstWindow {
    Profile { welcome: bool },
    Incognito,
}

/// The one window of a windowless check ([`crate::ui_check`]), which runs none of the services [`open_first`] starts.
#[cfg(feature = "ui-check")]
pub(crate) fn open_for_check(
    session: Session,
    storage: Rc<dyn SessionStorage>,
    engine: Rc<dyn PageEngine>,
    events: async_channel::Receiver<PageEvent>,
    welcome: bool,
    cx: &mut App,
) -> anyhow::Result<WindowHandle<BrowserWindow>> {
    start(engine, Some(storage), events, true, cx);
    cx.global_mut::<Windows>().waiting_for_welcome = welcome;
    let window = open_profile_first(session, cx)?;
    restore_additional(cx);
    Ok(window)
}

/// The app's first window, and the windows besides it that the last run left open. The app quits when its last
/// window closes. With `activate` false the app stays in the background and the windows open behind other apps'.
pub(crate) fn open_first(
    session: Session,
    storage: Option<Rc<dyn SessionStorage>>,
    engine: Rc<dyn PageEngine>,
    events: async_channel::Receiver<PageEvent>,
    activate: bool,
    first: FirstWindow,
    cx: &mut App,
) -> anyhow::Result<()> {
    start(engine, storage.clone(), events, activate, cx);
    match first {
        FirstWindow::Profile { welcome } => {
            // Imports, Space edits and incoming sync need a real owner even before the first window appears.
            cx.global_mut::<Windows>().waiting_for_welcome = welcome;
            open_profile_first(session, cx)?;
            restore_additional(cx);
        }
        FirstWindow::Incognito => {
            anyhow::ensure!(cx.global::<Windows>().engine.has_private_pages(), "private browsing unavailable");
            cx.global_mut::<Windows>().pending_restore = true;
            let bounds = beside(None, cx);
            let opening = Opening { incognito: true, ..Opening::default() };
            open(Session::new_incognito(), None, bounds, opening, cx)?;
        }
    }
    // Pages can hand off links even without a sync server or an account.
    crate::protocol_handlers::start(cx);
    crate::ui::settings::accounts::take_handed_over_links(cx);
    crate::ui::sync::start(storage.as_ref(), cx);
    crate::ui::usage_mark::start(cx);
    crate::ui::favicons::start_service(cx);
    // Shift-clicks and pinned tabs’ clicks to other sites can each open in Peek.
    #[cfg(not(target_os = "macos"))]
    {
        let (links, clicked) = async_channel::unbounded::<(PageId, String)>();
        openarc_chrome::embed::set_opens_elsewhere(move |page, url, disposition, user_gesture| {
            super::peek::peeks_embedded_link(page, url, disposition, user_gesture, crate::ui::settings::prefs::flag)
                && links.try_send((page, url.to_owned())).is_ok()
        });
        cx.spawn(async move |cx| {
            while let Ok((page, url)) = clicked.recv().await {
                cx.update(|cx| open_peek(page, url, cx));
            }
        })
        .detach();
    }
    // An Option-Command-clicked link the person sends to a small window (macOS, the Chrome engine).
    #[cfg(target_os = "macos")]
    {
        let (links, clicked) = async_channel::unbounded::<String>();
        openarc_chrome::set_small_window_link(move |url| {
            links.try_send(url.to_owned()).ok();
        });
        cx.spawn(async move |cx| {
            while let Ok(url) = clicked.recv().await {
                cx.update(|cx| crate::ui::small_window::open(Some(url), cx));
            }
        })
        .detach();
        crate::ui::forms::install(cx);
        let (failures, failed) = async_channel::unbounded();
        openarc_chrome::set_media_failure(move |page, url, system, reason, native| {
            failures.try_send((page, url, system, reason, native)).ok();
        });
        cx.spawn(async move |cx| {
            while let Ok((page, url, system, reason, native)) = failed.recv().await {
                cx.update(|cx| protected_media_failed(page, &url, system, reason, native, cx));
            }
        })
        .detach();
        // A Shift-clicked link, which opens in Peek over its page's window.
        let (links, clicked) = async_channel::unbounded::<(PageId, String)>();
        let links_for_engines = links.clone();
        openarc_chrome::set_peek_link(move |page, url| {
            links.try_send((page, url.to_owned())).ok();
        });
        // A pinned tab's link to another site, when Settings say so: on the Chrome engine, whose layer opens the card
        // itself, and on WebKit pages, which hand it here.
        openarc_chrome::set_peeks_link(super::peek::peeks_link);
        // Chrome's page menus, laid out as the Mac app's tabs lay out theirs.
        super::page_menu::install_mac_menu(cx);
        let webkit_links = links_for_engines.clone();
        openarc_webkit::set_peeks_link(move |page, from, url| {
            // The id the windows know the page by, tagged only where WebKit runs beside another engine; and only
            // while a card can open (a Chromium engine active): otherwise the link stays in its tab, as the Mac
            // app's WebKit tabs keep it.
            let page = crate::engine::switching::webkit_page_id(page);
            crate::engine::switching::opens_small_windows()
                && super::peek::peeks_link(page, from, url)
                && webkit_links.try_send((page, url.to_owned())).is_ok()
        });
        cx.spawn(async move |cx| {
            while let Ok((page, url)) = clicked.recv().await {
                cx.update(|cx| open_peek(page, url, cx));
            }
        })
        .detach();
        // Ladybird's tabs show the app's openarc:// pages; the passwords page's link opens Settings ▸ Passwords.
        let (opens, opened) = async_channel::unbounded::<()>();
        // WebKit's tabs show them too, as the Mac app's do.
        let webkit_opens = opens.clone();
        crate::engine::webkit::install_internal_pages(move || {
            webkit_opens.try_send(()).ok();
        });
        crate::engine::install_ladybird_scheme_pages(move || {
            opens.try_send(()).ok();
        });
        cx.spawn(async move |cx| {
            while opened.recv().await.is_ok() {
                cx.update(|cx| crate::ui::settings::open(Some(crate::ui::settings::Pane::Passwords), cx));
            }
        })
        .detach();
    }
    // Windows and Linux: the system web view's tabs show the app's openarc:// pages as the Mac's WebKit tabs do; the
    // passwords page's link opens Settings ▸ Passwords.
    #[cfg(not(target_os = "macos"))]
    {
        let (opens, opened) = async_channel::unbounded::<()>();
        crate::engine::webkit::install_internal_pages(move || {
            opens.try_send(()).ok();
        });
        cx.spawn(async move |cx| {
            while opened.recv().await.is_ok() {
                cx.update(|cx| crate::ui::settings::open(Some(crate::ui::settings::Pane::Passwords), cx));
            }
        })
        .detach();
    }
    // Linux and Windows: Ladybird's process reports to the main thread; its tabs show the app's openarc:// pages, and
    // the passwords page's link opens Settings ▸ Passwords.
    #[cfg(any(target_os = "linux", windows))]
    {
        crate::engine::ladybird_host::run_dispatcher(cx);
        let (opens, opened) = async_channel::unbounded::<()>();
        crate::engine::install_ladybird_scheme_pages(move || {
            opens.try_send(()).ok();
        });
        cx.spawn(async move |cx| {
            while opened.recv().await.is_ok() {
                cx.update(|cx| crate::ui::settings::open(Some(crate::ui::settings::Pane::Passwords), cx));
            }
        })
        .detach();
    }
    if activate {
        cx.activate(true);
    }
    Ok(())
}

/// Earlier versions of the shell saved the index in defaults. Once either interface has saved the
/// profile, its SQLite value takes precedence, including an explicit return to the first Space.
fn initial_space_index(stored: Option<&str>, count: usize, legacy: impl FnOnce() -> f64) -> Option<usize> {
    let last = count.checked_sub(1)?;
    let index = match stored {
        Some(value) => value.parse::<isize>().unwrap_or(0).max(0) as usize,
        None => legacy() as usize,
    };
    Some(index.min(last))
}

/// The profile's first window on `session`: where the profile's first window was left (the frame the Mac app keeps
/// under its autosave name), else at 1360 x 860 centered on the primary display (the run's own in a check), as
/// `NSWindow.center` places a window made at the screen's origin. It keeps its frame from then on.
fn open_profile_first(session: Session, cx: &mut App) -> anyhow::Result<WindowHandle<BrowserWindow>> {
    open_profile_with_storage(session, cx.global::<Windows>().storage.clone(), cx)
}

fn space_profiles(session: &Session) -> Vec<String> {
    session.spaces().iter().filter_map(|space| space.profile_directory.clone()).collect()
}

pub(crate) fn can_switch_engine(kind: crate::engine::EngineKind, cx: &App) -> bool {
    cx.try_global::<Windows>().is_none_or(|windows| {
        windows.entries.iter().all(|entry| {
            kind.supports_window_profile(&entry.profile)
                && entry.space_profiles.iter().all(|directory| kind.supports_window_profile(directory))
        })
    })
}

pub(crate) fn front_profile(cx: &App) -> String {
    cx.try_global::<Windows>()
        .and_then(|windows| {
            let source = source(cx, true)?;
            windows.entries.iter().find(|entry| entry.handle == source).map(|entry| entry.profile.clone())
        })
        .unwrap_or_else(|| DEFAULT_PROFILE_ID.to_owned())
}

pub(crate) fn front_page_profile(cx: &App) -> Option<String> {
    Some(source(cx, true)?.read(cx).ok()?.session.shown_page_profile())
}

pub(crate) fn can_open_profile(directory: &str, cx: &App) -> bool {
    let Some(windows) = cx.try_global::<Windows>() else { return false };
    if directory == DEFAULT_PROFILE_ID {
        return true;
    }
    let supported = || {
        crate::engine::engines()
            .map(|engines| engines.active())
            .or_else(|| crate::engine::EngineKind::from_key(windows.engine.name()))
            .is_some_and(|kind| kind.supports_window_profile(directory))
    };
    crate::profiles::session_root().is_some() && (crate::WINDOWLESS || supported())
}

pub(crate) fn open_profile(directory: &str, cx: &mut App) -> anyhow::Result<WindowHandle<BrowserWindow>> {
    anyhow::ensure!(can_open_profile(directory, cx), "profile unavailable");
    let windows = cx.global::<Windows>();
    let activate = windows.activate;
    if let Some(handle) =
        windows.entries.iter().find(|entry| !entry.incognito && entry.profile == directory).map(|entry| entry.handle)
    {
        // On the Mac this selects a window within the app without activating the app itself.
        if activate || cfg!(target_os = "macos") {
            handle.update(cx, |view, window, cx| {
                view.came_forward(cx);
                window.activate_window();
            })?;
        }
        return Ok(handle);
    }
    let (session, storage) = load_profile_session(directory, windows)?;
    let handle = open_profile_with_storage(session, storage, cx)?;
    #[cfg(target_os = "macos")]
    if !activate {
        handle.update(cx, |_, window, _| window.activate_window())?;
    }
    Ok(handle)
}

fn load_profile_session(
    directory: &str,
    windows: &Windows,
) -> anyhow::Result<(Session, Option<Rc<dyn SessionStorage>>)> {
    let storage = if directory == DEFAULT_PROFILE_ID {
        windows.storage.clone()
    } else {
        anyhow::ensure!(crate::profiles::registered(directory), "profile directory unavailable");
        let root = crate::profiles::session_root().ok_or_else(|| anyhow::anyhow!("missing session directory"))?;
        Some(Rc::new(crate::session::ProfileStorage::open_profile(root, directory)?) as Rc<dyn SessionStorage>)
    };
    let snapshot = storage.as_ref().map(|store| store.load()).transpose()?.flatten();
    Ok((Session::for_profile(directory, snapshot), storage))
}

fn open_profile_with_storage(
    mut session: Session,
    storage: Option<Rc<dyn SessionStorage>>,
    cx: &mut App,
) -> anyhow::Result<WindowHandle<BrowserWindow>> {
    let profile = session.window_profile().to_owned();
    // It opens on the Space it was left on.
    use crate::ui::settings::prefs;
    let key = prefs::key::SELECTED_SPACE_INDEX;
    let stored = storage.as_ref().and_then(|storage| storage.preference(key));
    if let Some(index) = initial_space_index(stored.as_deref(), session.spaces().len(), || {
        if profile == DEFAULT_PROFILE_ID { prefs::defaults_double(key, 0.) } else { 0. }
    }) {
        session.restore_selected_space(index);
    }
    let (display, bounds) = match screen_frames::saved_first_frame(&profile, cx) {
        Some((display, bounds)) => (Some(display), bounds),
        None => {
            let display = crate::ui::parity_display(cx).or_else(|| cx.primary_display()).map(|display| display.id());
            (display, system_centered(size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), display, cx))
        }
    };
    let bounds = if screen_frames::saved_first_maximized(&profile) {
        WindowBounds::Maximized(bounds)
    } else {
        WindowBounds::Windowed(bounds)
    };
    let session_is_default = profile == DEFAULT_PROFILE_ID;
    let handle = open(session, storage, bounds, Opening { display, ..Opening::default() }, cx)?;
    handle
        .update(cx, |_, window, cx| {
            screen_frames::save_first_frame(&profile, window, cx);
            cx.observe_window_bounds(window, move |_, window, cx| {
                screen_frames::save_first_frame(&profile, window, cx);
            })
            .detach();
        })
        .ok();
    if session_is_default && std::mem::take(&mut cx.global_mut::<Windows>().pending_restore) {
        restore_additional(cx);
    }
    Ok(handle)
}

// The video belongs to Chromium until it quits. Its controls alone must not keep the app alive, nor a tooltip that
// showed as its window closed.
fn should_quit_after_close(windows: impl IntoIterator<Item = gpui::AnyWindowHandle>) -> bool {
    windows.into_iter().all(|window| {
        window.downcast::<crate::ui::pip::PipOverlay>().is_some() || crate::ui::tooltip::is_tooltip(window)
    })
}

#[test]
fn video_controls_do_not_keep_the_last_browser_window_alive() {
    let controls = WindowHandle::<crate::ui::pip::PipOverlay>::new(1.into()).into();
    let browser = WindowHandle::<BrowserWindow>::new(2.into()).into();
    assert!(should_quit_after_close([]));
    assert!(should_quit_after_close([controls]));
    assert!(!should_quit_after_close([controls, browser]));
}

#[test]
fn a_tooltip_does_not_keep_the_last_browser_window_alive() {
    let tooltip = WindowHandle::<crate::ui::tooltip::TooltipView>::new(1.into()).into();
    let browser = WindowHandle::<BrowserWindow>::new(2.into()).into();
    assert!(should_quit_after_close([tooltip]));
    assert!(!should_quit_after_close([tooltip, browser]));
}

/// What every launch sets up before its first window: the windows' list, the route of engine events to them, and
/// quitting once the last window has closed.
fn start(
    engine: Rc<dyn PageEngine>,
    storage: Option<Rc<dyn SessionStorage>>,
    events: async_channel::Receiver<PageEvent>,
    activate: bool,
    cx: &mut App,
) {
    let router = cx.spawn(async move |cx| {
        while let Ok(event) = events.recv().await {
            cx.update(|cx| route(event, cx));
        }
    });
    cx.set_global(Windows {
        engine,
        storage,
        activate,
        waiting_for_welcome: false,
        pending_restore: false,
        entries: Vec::new(),
        small: Vec::new(),
        panel_owners: HashMap::new(),
        download_pages: Default::default(),
        clearing_archive: std::rc::Weak::new(),
        forward: 0,
        records_file: RECORDS_FILE.with(|file| file.borrow().clone()),
        _router: router,
    });
    cx.on_window_closed(|cx, closed| {
        crate::ui::tooltip::window_closed(closed, cx);
        super::super::app_menu::set_dock_menu(cx);
        // A window gone without its close handler leaves the list too.
        let mut browser = None;
        if cx.has_global::<Windows>() {
            let entries = &mut cx.global_mut::<Windows>().entries;
            if let Some(index) = entries.iter().position(|entry| entry.handle.window_id() == closed) {
                browser = Some(entries.remove(index).view);
            }
            #[cfg(target_os = "macos")]
            if !cx.global::<Windows>().entries.iter().any(|entry| entry.incognito) {
                crate::engine::site_engines::forget_private_failures();
            }
        }
        if should_quit_after_close(cx.windows()) {
            cx.quit();
            return;
        }
        // The native window is gone from GPUI's list, but it still owns its root. Don't wait
        // for the last external Entity reference to disappear to retire the remaining pages.
        if let Some(browser) = browser {
            browser
                .update(cx, |view, cx| {
                    view.close_panels(cx);
                    view.close_remaining_pages(cx);
                })
                .ok();
        }
        // A window of ours closing (a small window, Peek, a browser window) leaves the keys with the next browser
        // window in front, as AppKit makes the next window key: GPUI's windows can leave none key, and ⌘R and the
        // like then reached no window. Once the native window is gone.
        cx.spawn(async move |cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(100)).await;
            cx.update(give_keys_to_front_browser_window);
        })
        .detach();
    })
    .detach();
    cx.on_app_quit(|cx| {
        quit(cx);
        async {}
    })
    .detach();
}

/// The browser window's commands that make something new or move to another Space, while no browser window has the
/// keys (Settings, the Task Manager, or none of the app's windows): they go to the browser window in front, which
/// takes the keys without coming forward, as AppKit's menu items reach the main window whichever window has the keys
/// (⌘T over Settings opens the command bar behind it). A browser window with the keys takes them first; these
/// listeners keep the menu items enabled meanwhile. Commands about the page shown (Reload, Next Tab) stay with the
/// window that has the keys.
pub(super) fn install_command_fallbacks(cx: &mut App) {
    use super::{NewEasel, NewNote, NewTab, NextSpace, PreviousSpace, ViewDownloads};
    thread_local! {
        /// While a forwarded command is dispatched: one the browser window leaves unhandled does not come back.
        static FORWARDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    }
    fn forward(action: &dyn gpui::Action, cx: &mut App) {
        if FORWARDING.get() {
            return;
        }
        let action = action.boxed_clone();
        cx.defer(move |cx| {
            let Some(handle) = front_browser_window(cx) else { return };
            handle
                .update(cx, |_, window, cx| {
                    #[cfg(target_os = "macos")]
                    if let Some(view) = crate::platform::native_view(window) {
                        // SAFETY: the window's own view, on the main thread.
                        unsafe { openarc_native::pip::make_key_window(view) };
                    }
                    #[cfg(not(target_os = "macos"))]
                    window.activate_window();
                    FORWARDING.set(true);
                    window.dispatch_action(action, cx);
                    // The dispatch runs once this update is over: the guard stays until it has. Lifted before it,
                    // a command the browser window left unhandled came back here and went to it again, without end.
                    cx.defer(|_| FORWARDING.set(false));
                })
                .ok();
        });
    }
    cx.on_action(|action: &NewTab, cx| forward(action, cx));
    cx.on_action(|action: &NewNote, cx| forward(action, cx));
    cx.on_action(|action: &NewEasel, cx| forward(action, cx));
    cx.on_action(|action: &NextSpace, cx| forward(action, cx));
    cx.on_action(|action: &PreviousSpace, cx| forward(action, cx));
    cx.on_action(|action: &ViewDownloads, cx| forward(action, cx));
    cx.on_action(|action: &super::menu_commands::ViewArchive, cx| forward(action, cx));
    cx.on_action(|action: &super::menu_commands::ClearArchive, cx| forward(action, cx));
}

#[cfg(not(target_os = "macos"))]
pub(crate) fn show_update_progress(message: String, cx: &mut App) {
    cx.defer(move |cx| {
        if let Some(front) = front_browser_window(cx) {
            front.update(cx, |view, _, cx| view.show_page_tool_note(message, cx)).ok();
        }
    });
}

/// The browser window highest on screen, else the one in front last.
fn front_browser_window(cx: &App) -> Option<WindowHandle<BrowserWindow>> {
    let windows = cx.try_global::<Windows>()?;
    let browsers: Vec<WindowHandle<BrowserWindow>> = windows.entries.iter().map(|entry| entry.handle).collect();
    let stacked = cx
        .window_stack()
        .unwrap_or_default()
        .into_iter()
        .find_map(|stacked| browsers.iter().find(|browser| browser.window_id() == stacked.window_id()).copied());
    stacked.or_else(|| front(cx))
}

/// The browser window highest on screen takes the keys when no window of the app has them.
fn give_keys_to_front_browser_window(cx: &mut App) {
    if let Some(handle) = front_browser_window(cx) {
        handle
            .update(cx, |_, window, _| {
                if let Some(view) = crate::platform::native_view(window) {
                    // SAFETY: the window's own view, on the main thread.
                    unsafe { openarc_native::make_key_if_none(view) };
                }
            })
            .ok();
    }
}

/// An installed site's app: its own window alone, no browser windows (`ui/web_app.rs`).
pub(crate) fn open_web_app(
    configuration: openarc_core::web_apps::WebAppConfiguration,
    engine: Rc<dyn PageEngine>,
    events: async_channel::Receiver<PageEvent>,
    activate: bool,
    cx: &mut App,
) {
    start(engine.clone(), None, events, activate, cx);
    crate::ui::web_app::open(configuration, engine, activate, cx);
}

fn window_options(bounds: WindowBounds) -> WindowOptions {
    WindowOptions {
        window_bounds: Some(bounds),
        // macOS draws its window controls over the sidebar, Windows in the shell's own strip (`title_strip.rs`). On
        // Linux the system's title bar stays where it draws one.
        titlebar: Some(TitlebarOptions {
            title: Some("OpenArc".into()),
            appears_transparent: cfg!(any(target_os = "macos", target_os = "windows")),
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        // The window keeps its title bar strip's presses, so the bars' items drag; the places that move the window
        // do so themselves (`window_drag.rs`).
        app_owns_titlebar_drag: true,
        window_min_size: Some(size(px(WINDOW_MIN_SIZE.0), px(WINDOW_MIN_SIZE.1))),
        // A window in the background keeps its motion at the display's rate, as the AppKit window does.
        inactive_frame_interval: None,
        app_id: Some(crate::ui::APP_ID.into()),
        ..WindowOptions::default()
    }
}

/// Opens a browser window on `session`, in front of the app's others.
fn open(
    session: Session,
    storage: Option<Rc<dyn SessionStorage>>,
    bounds: WindowBounds,
    opening: Opening,
    cx: &mut App,
) -> anyhow::Result<WindowHandle<BrowserWindow>> {
    // An incognito or Blank Window keeps a session of its own.
    let incognito = opening.incognito || opening.blank;
    let (engine, profile_storage, activate) = {
        let windows = cx.global::<Windows>();
        (windows.engine.clone(), windows.storage.clone(), windows.activate)
    };
    // An incognito window keeps nothing; the profile's windows share its storage.
    let profile = session.window_profile().to_owned();
    let space_profiles = space_profiles(&session);
    let storage = if incognito {
        None
    } else if profile == DEFAULT_PROFILE_ID {
        storage.or(profile_storage)
    } else {
        anyhow::ensure!(storage.is_some(), "missing secondary profile storage");
        storage
    };
    let (sender, receiver) = async_channel::unbounded();
    // On the display of the app's window in front, as AppKit opens one on the key window's screen, unless it says.
    let display_id = opening.display.or_else(|| crate::ui::front_display(cx).map(|display| display.id()));
    let show = !cx.global::<Windows>().waiting_for_welcome;
    let options = WindowOptions { display_id, show, focus: show, ..window_options(bounds) };
    let handle = cx.open_window_sync(options, |window, cx| {
        cx.new(|cx| BrowserWindow::new(session, storage, engine, receiver, opening, window, cx))
    })?;
    let (view, private_downloads) = handle.update(cx, |view, _, cx| {
        (cx.entity().downgrade(), view.is_incognito().then(|| view.download_history.downgrade()))
    })?;
    let windows = cx.global_mut::<Windows>();
    windows.forward += 1;
    let forward = windows.forward;
    windows.entries.push(Entry {
        handle,
        view,
        events: sender,
        incognito,
        profile,
        space_profiles,
        private_downloads,
        forward,
        key: 0,
    });
    handle.update(cx, |_, window, cx| {
        let view = cx.entity();
        window.on_window_should_close(cx, move |window, cx| {
            view.update(cx, |view, cx| view.window_should_close(window, cx))
        });
        // The window draws its own controls in the sidebar, its Full Screen button too.
        crate::platform::hide_system_window_buttons(window);
        crate::platform::allow_full_screen(window);
        if show && !activate {
            crate::platform::send_to_back(window);
        }
    })?;
    #[cfg(target_os = "macos")]
    super::automation::register(handle, cx);
    Ok(handle)
}

/// File ▸ New Window: another window of the profile beside the one it comes from, at its size a step down and to the
/// right (full screen when it is), on the Space it shows and with its sidebar's width, the command bar open for a page.
/// It comes from the profile window in front of the active app, else the one that was in front last, else the first.
/// With none open (incognito windows alone), the profile's first window opens again, as at launch: on the session as
/// saved, where the first window was left.
pub(crate) fn new_window(cx: &mut App) {
    let Some(source) = source(cx, true) else {
        if let Err(error) = open_profile(DEFAULT_PROFILE_ID, cx) {
            log::error!("cannot open a window: {error:#}");
        }
        return;
    };
    open_new_window(source, None, cx);
}

/// New Tab from the Dock, the taskbar's jump list or the desktop file: the profile window in front (or the one in front
/// last) comes forward with the command bar open for a page; without one, a new window opens, which shows it too.
pub(crate) fn new_tab_from_elsewhere(cx: &mut App) {
    let Some(target) = source(cx, true).or_else(|| open_profile(DEFAULT_PROFILE_ID, cx).ok()) else {
        return;
    };
    target
        .update(cx, |view, window, cx| {
            // A URL can follow immediately, before the OS reports activation.
            view.came_forward(cx);
            if cfg!(target_os = "macos") || !view.command_bar.as_ref().is_some_and(|open| open.popup.is_some()) {
                window.activate_window();
            }
            #[cfg(target_os = "linux")]
            if view.command_bar.is_none()
                && !window.is_window_active()
                && let Some(page) = view.shown_page
            {
                window.focus(&view.focus_handle, cx);
                // Let a restored browser and its child map first. An incoming URL
                // or a field the user has opened in the meantime takes precedence.
                let owner = cx.weak_entity();
                window.on_next_frame(move |window, cx| {
                    owner
                        .update(cx, |view, cx| {
                            if view.command_bar.is_none() && view.shown_page == Some(page) {
                                view.open_command_bar(super::CommandBarMode::NewTab, window, cx);
                            }
                        })
                        .ok();
                });
                return;
            }
            // Unlike the keyboard toggle, a second desktop request should keep the current text.
            view.open_command_bar(super::CommandBarMode::NewTab, window, cx);
        })
        .ok();
}

/// Use the window that owned the menu even if another profile has since come forward.
pub(super) fn open_new_window(source: WindowHandle<BrowserWindow>, url: Option<&str>, cx: &mut App) {
    let Ok((profile, storage, snapshot, today, space, sidebar_size, bounds, visible)) =
        source.update(cx, |view, window, cx| {
            (
                view.session.window_profile().to_owned(),
                view.storage.clone(),
                view.session.snapshot(),
                view.session.today_groups().to_vec(),
                view.session.selected_space().id.clone(),
                view.sidebar_sizing.size,
                window.window_bounds(),
                window.display(cx).map(|display| display.visible_bounds()),
            )
        })
    else {
        return;
    };
    let bounds = beside(Some((bounds, visible)), cx);
    let mut session = Session::for_profile(&profile, Some(snapshot));
    session.set_today_groups(today);
    if url.is_some() {
        session.select_space(&space);
    }
    let tab = url.map(|url| session.open_tab(url));
    let opening = Opening {
        additional: true,
        space: Some(space),
        tab,
        sidebar_size: Some(sidebar_size),
        incognito: false,
        blank: false,
        #[cfg(target_os = "linux")]
        x11_drop: false,
        display: None,
    };
    match open(session, storage, bounds, opening, cx) {
        Ok(handle) if url.is_some() => {
            // Only a registered window has peers. Publish the new tab before the
            // previous window loses focus and shares its older list of tabs.
            if let Err(error) = handle.update(cx, |view, _, cx| view.schedule_save(cx)) {
                log::error!("cannot share the new window's tab: {error:#}");
            }
        }
        Ok(_) => {}
        Err(error) => log::error!("cannot open a window: {error:#}"),
    }
}

/// File ▸ New Incognito Window: a window of its own session, beside the browser window in front of the active app (the
/// first profile window without one) as a new window opens, whose pages keep no data; the command bar asks where to
/// go. Engines without such pages open none.
pub(crate) fn new_incognito_window(cx: &mut App) {
    open_incognito_window(None, cx);
}

/// A bookmark's Open in Incognito Window: a new incognito window showing `url`.
pub(crate) fn new_incognito_window_at(url: &str, cx: &mut App) {
    open_incognito_window(Some(url), cx);
}

fn open_incognito_window(url: Option<&str>, cx: &mut App) {
    let Some((engine, _)) = engine(cx) else { return };
    if !engine.has_private_pages() {
        return;
    }
    let bounds = beside(source_frame(source(cx, false), cx), cx);
    let mut session = Session::new_incognito();
    let tab = url.map(|url| session.open_tab(url));
    let opening = Opening { incognito: true, tab, ..Opening::default() };
    if let Err(error) = open(session, None, bounds, opening, cx) {
        log::error!("cannot open an incognito window: {error:#}");
    }
}

/// File ▸ Blank Window: a window of the profile outside its Spaces, placed as an incognito window, with a session of
/// its own that nothing saves; the command bar asks where to go.
pub(crate) fn new_blank_window(cx: &mut App) {
    open_blank_window(DEFAULT_PROFILE_ID, None, cx);
}

fn blank_session(profile: &str, url: Option<&str>) -> (Session, Opening) {
    let mut session = Session::for_profile(profile, None);
    let tab = url.map(|url| session.open_tab(url));
    (session, Opening { blank: true, tab, ..Opening::default() })
}

pub(super) fn open_blank_window(profile: &str, url: Option<&str>, cx: &mut App) {
    let bounds = beside(source_frame(source(cx, false), cx), cx);
    let (session, opening) = blank_session(profile, url);
    if let Err(error) = open(session, None, bounds, opening, cx) {
        log::error!("cannot open a blank window: {error:#}");
    }
}

/// A window's frame and the visible area of its display.
type SourceFrame = (WindowBounds, Option<Bounds<Pixels>>);

fn source_frame(source: Option<WindowHandle<BrowserWindow>>, cx: &mut App) -> Option<SourceFrame> {
    source?
        .update(cx, |_, window, cx| {
            (window.window_bounds(), window.display(cx).map(|display| display.visible_bounds()))
        })
        .ok()
}

/// Where a new window opens from the window it comes from: a step down and to the right at its size, its top kept
/// under the top of the display's visible area. From a full-screen window, or none, it opens centered at its own size,
/// full screen in the first case.
fn beside(source: Option<SourceFrame>, cx: &mut App) -> WindowBounds {
    match source {
        Some((WindowBounds::Windowed(bounds) | WindowBounds::Maximized(bounds), visible)) => {
            let frame = cascaded(bounds, visible);
            #[cfg(windows)]
            if let Some(area) = visible.map(client_area)
                && (frame.right() > area.right() || frame.bottom() > area.bottom() || frame.top() < area.top())
            {
                return WindowBounds::Windowed(centered_in(area, bounds.size));
            }
            WindowBounds::Windowed(frame)
        }
        Some((WindowBounds::Fullscreen(_), _)) => {
            WindowBounds::Fullscreen(system_centered(size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), None, cx))
        }
        None => WindowBounds::Windowed(system_centered(size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), None, cx)),
    }
}

/// `bounds` a step down and to the right. A window whose top would be above the visible area comes down to its top,
/// and up to its bottom when taller than it; nothing pulls it back from the right or the bottom.
fn cascaded(bounds: Bounds<Pixels>, visible: Option<Bounds<Pixels>>) -> Bounds<Pixels> {
    let mut bounds =
        Bounds { origin: bounds.origin + point(px(NEW_WINDOW_OFFSET), px(NEW_WINDOW_OFFSET)), size: bounds.size };
    if let Some(visible) = visible
        && bounds.origin.y < visible.origin.y
    {
        bounds.origin.y = visible.origin.y;
        if bounds.bottom() > visible.bottom() {
            bounds.origin.y = visible.bottom() - bounds.size.height;
        }
    }
    bounds
}

/// Where the system centers a window of `size` in the visible area of `display` (the front window's without one):
/// across the middle, with a quarter of the free height above it and three quarters below, rounded down to points.
pub(crate) fn system_centered(
    size: gpui::Size<Pixels>,
    display: Option<gpui::DisplayId>,
    cx: &mut App,
) -> Bounds<Pixels> {
    let display = display.and_then(|id| cx.find_display(id)).or_else(|| crate::ui::front_display(cx));
    let Some(visible) = display.map(|display| display.visible_bounds()) else {
        return Bounds { origin: point(px(0.), px(0.)), size };
    };
    centered_in(client_area(visible), size)
}

// Windows positions the client rect. A browser window's caption is inside it, its visible border outside.
pub(super) fn client_area(visible: Bounds<Pixels>) -> Bounds<Pixels> {
    #[cfg(windows)]
    return work_area_for_caption(visible, px(0.));
    #[cfg(not(windows))]
    visible
}

#[cfg(any(windows, test))]
fn work_area_for_caption(visible: Bounds<Pixels>, caption: Pixels) -> Bounds<Pixels> {
    Bounds::new(
        point(visible.left() + px(1.), visible.top() + caption),
        size((visible.size.width - px(2.)).max(px(1.)), (visible.size.height - caption - px(1.)).max(px(1.))),
    )
}

/// Where `NSWindow.center` puts a window of `size` in `visible`: across the middle, a quarter of the free height above
/// it and three quarters below, rounded down to points (so the part above rounds up).
pub(crate) fn centered_in(visible: Bounds<Pixels>, size: gpui::Size<Pixels>) -> Bounds<Pixels> {
    // Computing an offset from a negative remainder can put the title bar off screen.
    let size = gpui::size(size.width.min(visible.size.width), size.height.min(visible.size.height));
    let free_width = f32::from(visible.size.width - size.width);
    let free_height = f32::from(visible.size.height - size.height);
    let below = (free_height * 0.75).floor();
    Bounds {
        origin: point(visible.origin.x + px((free_width / 2.).floor()), visible.origin.y + px(free_height - below)),
        size,
    }
}

/// What the source choice knows of a window: whether it is an incognito or Blank Window, and when it last got the keys
/// (0 before it has).
#[derive(Clone, Copy)]
struct Candidate {
    incognito: bool,
    key: u64,
}

/// Which window opens a new one, by its index in `windows`, `active` the window with the keys: the browser window in
/// front of the active app is that one, or the one that had the keys last while another of the app's windows has
/// them. A new profile window comes from that window when it is a profile window, else the profile window that had
/// the keys last, else the first one open; none without a profile window, when the profile's first window opens
/// again. An incognito or Blank Window comes from that window of any kind, else the first profile window.
fn source_index(windows: &[Candidate], active: Option<Option<usize>>, profile: bool) -> Option<usize> {
    let last_key = |profile_only: bool| {
        windows
            .iter()
            .enumerate()
            .filter(|(_, window)| window.key > 0 && !(profile_only && window.incognito))
            .max_by_key(|(_, window)| window.key)
            .map(|(index, _)| index)
    };
    let in_front = active.and_then(|active| active.or_else(|| last_key(false)));
    if let Some(index) = in_front.filter(|index| !profile || !windows[*index].incognito) {
        return Some(index);
    }
    let first = windows.iter().position(|window| !window.incognito);
    if profile { last_key(true).or(first) } else { first }
}

/// The window a new window comes from ([`source_index`]): `profile` for a profile window, else for an incognito or
/// Blank Window.
fn source(cx: &App, profile: bool) -> Option<WindowHandle<BrowserWindow>> {
    let entries = &cx.try_global::<Windows>()?.entries;
    let candidates: Vec<Candidate> =
        entries.iter().map(|entry| Candidate { incognito: entry.incognito, key: entry.key }).collect();
    // None while the app is in the background; Some(None) while a window of the app that is not a browser window has
    // the keys.
    let active = cx
        .active_window()
        .map(|active| entries.iter().position(|entry| entry.handle.window_id() == active.window_id()));
    // Background keyboard and menu commands still have a front browser window. The app may
    // have no key window while another app is active, or while its Settings window has the keys.
    let active = active
        .flatten()
        .or_else(|| {
            cx.window_stack()?
                .iter()
                .find_map(|window| entries.iter().position(|entry| entry.handle.window_id() == window.window_id()))
        })
        .map(Some)
        .or(active);
    source_index(&candidates, active, profile).map(|index| entries[index].handle)
}

/// The front window: the one that came forward last.
fn front(cx: &App) -> Option<WindowHandle<BrowserWindow>> {
    front_entry(cx).map(|entry| entry.handle)
}

fn front_entry(cx: &App) -> Option<&Entry> {
    cx.try_global::<Windows>()?.entries.iter().max_by_key(|entry| entry.forward)
}

/// The profile's other windows than `this`, in the order they opened: none for an incognito window, which shares
/// nothing with them.
pub(super) fn peers(this: EntityId, cx: &App) -> Vec<WindowHandle<BrowserWindow>> {
    let Some(windows) = cx.try_global::<Windows>() else { return Vec::new() };
    let Some(owner) = windows.entries.iter().find(|entry| entry.view.entity_id() == this && !entry.incognito) else {
        return Vec::new();
    };
    windows
        .entries
        .iter()
        .filter(|entry| entry.view.entity_id() != this && !entry.incognito && owner.profile == entry.profile)
        .map(|entry| entry.handle)
        .collect()
}

/// A request belongs only to its asking page. Never fall through to a different window or leave an engine
/// callback outstanding if the asking window disappeared. Withdrawals already carry no callback.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum PageReply {
    Dialog(u64),
    SignIn(u64),
    Permission(u64),
    DisplayMedia(PageId, u64),
    Withdrawn,
}

impl PageReply {
    fn for_event(event: &PageEvent) -> Option<Self> {
        match event {
            PageEvent::DialogRequested { dialog, kind: crate::engine::PageDialogKind::SignIn, .. } => {
                Some(Self::SignIn(*dialog))
            }
            PageEvent::DialogRequested { dialog, .. } => Some(Self::Dialog(*dialog)),
            PageEvent::PermissionRequested { prompt, .. } => Some(Self::Permission(*prompt)),
            PageEvent::DisplayMediaRequested { page, request, .. } => Some(Self::DisplayMedia(*page, *request)),
            PageEvent::PermissionWithdrawn { .. } | PageEvent::DialogClosed { .. } => Some(Self::Withdrawn),
            _ => None,
        }
    }

    fn dismiss(self, engine: &dyn PageEngine) {
        match self {
            Self::Dialog(dialog) => engine.answer_dialog(dialog, false, None),
            Self::SignIn(dialog) => engine.answer_sign_in(dialog, None),
            Self::Permission(prompt) => engine.answer_permission(prompt, None),
            Self::DisplayMedia(page, request) => engine.answer_display_media(page, request, None),
            Self::Withdrawn => {}
        }
    }
}

/// A window owns its page dialogs for as long as the engine and the page are waiting for them.
/// Dropping the task also dismisses its UI. Only a lost page needs a negative reply.
struct PageDialog {
    page: PageId,
    dialog: u64,
    reply: Option<PageReply>,
    engine: Rc<dyn PageEngine>,
}

impl PageDialog {
    fn keep(&mut self, event: &PageEvent) -> bool {
        match event {
            PageEvent::DialogClosed { page, dialog } if (*page, *dialog) == (self.page, self.dialog) => {
                self.reply = None;
                false
            }
            PageEvent::Closed(page) | PageEvent::RenderProcessGone { page, .. } => *page != self.page,
            PageEvent::AllClosed => false,
            _ => true,
        }
    }
}

impl Drop for PageDialog {
    fn drop(&mut self) {
        if let Some(reply) = self.reply.take() {
            reply.dismiss(&*self.engine);
        }
    }
}

struct DialogTask {
    task: Task<()>,
    request: PageDialog,
}

impl Drop for DialogTask {
    fn drop(&mut self) {
        // A completed task has already sent its response.
        if self.task.is_ready() {
            self.request.reply = None;
        }
    }
}

/// Dispatch in the window where the task started. A different window may have drawn this entity since.
pub(crate) fn listen<T: 'static>(
    receiver: async_channel::Receiver<PageEvent>,
    engine: Rc<dyn PageEngine>,
    window: &mut Window,
    cx: &mut Context<T>,
    owns: fn(&T, PageId) -> bool,
    handle: fn(&mut T, PageEvent, &mut Window, &mut Context<T>),
) -> Task<()> {
    let events = WindowEvents::new(receiver, engine);
    cx.spawn_in(window, async move |this, cx| {
        let mut dialogs = Vec::<DialogTask>::new();
        while let Ok(event) = events.events.recv().await {
            dialogs.retain_mut(|dialog| !dialog.task.is_ready() && dialog.request.keep(&event));
            let reply = PageReply::for_event(&event);
            let result = cx.update(|window, cx| {
                this.update(cx, |owner, cx| {
                    if dismiss_stale(&event, &*events.engine, |page| owns(owner, page)) {
                        return;
                    }
                    if matches!(event, PageEvent::DialogRequested { .. }) {
                        handle(owner, event.clone(), window, cx);
                    }
                    match event {
                        PageEvent::DialogRequested { page, dialog, kind, message, default_text, origin } => {
                            let engine = events.engine.clone();
                            let task = crate::ui::dialogs::answer_page_dialog(
                                engine.clone(),
                                dialog,
                                kind,
                                message,
                                default_text,
                                origin,
                                window,
                                cx,
                            );
                            dialogs.push(DialogTask { task, request: PageDialog { page, dialog, engine, reply } });
                        }
                        PageEvent::DialogClosed { .. } => {}
                        event => handle(owner, event, window, cx),
                    }
                })
            });
            if result.flatten().is_err() {
                if let Some(reply) = reply {
                    reply.dismiss(&*events.engine);
                }
                break;
            }
        }
    })
}

/// Keep an undelivered request from being dropped when a window closes with events still in its channel.
struct WindowEvents {
    events: async_channel::Receiver<PageEvent>,
    engine: Rc<dyn PageEngine>,
}

impl WindowEvents {
    fn new(events: async_channel::Receiver<PageEvent>, engine: Rc<dyn PageEngine>) -> Self {
        Self { events, engine }
    }
}

impl Drop for WindowEvents {
    fn drop(&mut self) {
        self.events.close();
        while let Ok(event) = self.events.try_recv() {
            if let Some(reply) = PageReply::for_event(&event) {
                reply.dismiss(&*self.engine);
            }
        }
    }
}

/// Ownership can change after the router enqueues an event.
fn dismiss_stale(event: &PageEvent, engine: &dyn PageEngine, owns: impl FnOnce(PageId) -> bool) -> bool {
    if let Some(reply) = PageReply::for_event(event)
        && !event_page(event).is_some_and(owns)
    {
        reply.dismiss(engine);
        return true;
    }
    false
}

fn deliver_request(
    event: PageEvent,
    target: Option<&async_channel::Sender<PageEvent>>,
    dismiss: impl FnOnce(PageReply),
) {
    let reply = PageReply::for_event(&event);
    if !target.is_some_and(|target| target.try_send(event).is_ok())
        && let Some(reply) = reply
    {
        dismiss(reply);
    }
}

/// A private page may open a tab only in its own browser, even if another window came forward.
/// Close an unattached engine page if that browser has already gone away.
fn deliver_private_open<'a>(
    event: PageEvent,
    owner: Option<EntityId>,
    mut private_windows: impl Iterator<Item = (EntityId, &'a async_channel::Sender<PageEvent>)>,
    close: impl FnOnce(PageId),
) {
    let child = match &event {
        PageEvent::Opened { page, .. } => Some(*page),
        _ => None,
    };
    let target = private_windows.find(|(id, _)| Some(*id) == owner);
    if !target.is_some_and(|(_, sender)| sender.try_send(event).is_ok())
        && let Some(page) = child
    {
        close(page);
    }
}

/// The page an event is about, or that asked for it.
fn event_page(event: &PageEvent) -> Option<PageId> {
    match event {
        #[cfg(windows)]
        PageEvent::WebViewCreationFailed(page) => Some(*page),
        #[cfg(target_os = "macos")]
        PageEvent::ActionPopup { page, .. } => Some(*page),
        PageEvent::ExtensionPanel { page, .. } => Some(*page),
        PageEvent::Created(page)
        | PageEvent::AddressChanged(page, _)
        | PageEvent::TitleChanged(page, _)
        | PageEvent::FaviconChanged(page, _)
        | PageEvent::Focused(page)
        | PageEvent::ActivateRequested(page)
        | PageEvent::CloseKept(page)
        | PageEvent::Closed(page)
        | PageEvent::ReservedKey(page, _) => Some(*page),
        PageEvent::LoadingChanged { page, .. }
        | PageEvent::AudibleChanged { page, .. }
        | PageEvent::MediaChanged { page, .. }
        | PageEvent::PictureInPictureChanged { page, .. }
        | PageEvent::StatusChanged(page, _)
        | PageEvent::SecurityChanged { page, .. }
        | PageEvent::CaptureChanged { page, .. }
        | PageEvent::FindResult { page, .. }
        | PageEvent::DialogRequested { page, .. }
        | PageEvent::DialogClosed { page, .. }
        | PageEvent::PermissionRequested { page, .. }
        | PageEvent::PermissionWithdrawn { page, .. }
        | PageEvent::PasswordSubmitted { page, .. }
        | PageEvent::PasswordFormFound { page, .. }
        | PageEvent::RenderProcessGone { page, .. }
        | PageEvent::FullscreenChanged { page, .. }
        | PageEvent::KeyOffered { page, .. }
        | PageEvent::DisplayMediaRequested { page, .. }
        | PageEvent::TabShareChanged { page, .. } => Some(*page),
        PageEvent::OpenRequested { opener, .. } | PageEvent::Opened { opener, .. } => Some(*opener),
        _ => None,
    }
}

fn owner_of<'a>(page: PageId, windows: &'a Windows, cx: &App) -> Option<&'a Entry> {
    windows.entries.iter().find(|entry| entry.view.upgrade().is_some_and(|view| view.read(cx).owns_page(page)))
}

pub(super) fn browser_handle(id: EntityId, cx: &App) -> Option<WindowHandle<BrowserWindow>> {
    Some(cx.try_global::<Windows>()?.entries.iter().find(|entry| entry.view.entity_id() == id)?.handle)
}

/// Only entries for live incognito windows carry this history. Blank windows use their regular profile.
pub(super) fn private_downloads(cx: &App) -> Option<gpui::Entity<super::download_history::Histories>> {
    cx.try_global::<Windows>()?.entries.iter().find_map(|entry| entry.private_downloads.as_ref()?.upgrade())
}

/// Where to ask about a download of `page`: the window with the page or with the panel it is in, else the one in front
/// of those as private as the page.
pub(super) fn window_for_download(page: PageId, cx: &App) -> Option<WindowHandle<BrowserWindow>> {
    let windows = cx.try_global::<Windows>()?;
    let panel = || windows.panel_owners.get(&page).and_then(|owner| browser_handle(owner.browser?, cx));
    let front = || {
        let private = crate::userscripts::is_private_page(page);
        let alike = windows.entries.iter().filter(|entry| entry.incognito == private);
        alike.max_by_key(|entry| entry.forward).map(|entry| entry.handle)
    };
    owner_of(page, windows, cx).map(|entry| entry.handle).or_else(panel).or_else(front)
}

/// Cancellation can arrive after the window and even the source page are gone. A known transfer
/// still reaches its owner. Never create a history row for it in an unrelated window.
fn download_can_use_front(page: PageId, state: crate::engine::DownloadState) -> bool {
    if page == 0 {
        return state != crate::engine::DownloadState::Canceled;
    }
    !crate::userscripts::is_private_page(page)
}

thread_local! {
    /// Pages just opened whose real opener DevTools was asked for (`asks_agent_opener`).
    static ASKED_OPENERS: std::cell::RefCell<std::collections::HashSet<PageId>> = std::cell::RefCell::default();
}

/// A field of a page's DevTools target (`targetId`, `openerId`) in `Target.getTargetInfo`'s answer.
fn target_field(answer: Option<&str>, field: &str) -> Option<String> {
    let info: serde_json::Value = serde_json::from_str(answer?).ok()?;
    info.get("targetInfo")?.get(field)?.as_str().filter(|value| !value.is_empty()).map(str::to_owned)
}

/// A page opened without an opener (`noopener`, a form sent to a new tab) is handed by the Chrome engine to the page
/// that had the keyboard last: the person's, or one that has closed since. When an agent's own tab may have opened
/// it, DevTools is asked for the page's real opener first, and the event is routed again with it: true then.
fn asks_agent_opener(opener: PageId, page: PageId, url: &str, foreground: bool, cx: &mut App) -> bool {
    if ASKED_OPENERS.with(|asked| asked.borrow_mut().remove(&page)) {
        return false;
    }
    let chrome = |page: PageId| {
        crate::engine::engines().is_none_or(|engines| engines.kind_of(page) == crate::engine::EngineKind::Chrome)
    };
    let Some(windows) = cx.try_global::<Windows>() else { return false };
    // Every page an agent's session owns, in any window.
    let mut candidates = Vec::new();
    let mut opener_owned = false;
    for entry in &windows.entries {
        let Some(view) = entry.view.upgrade() else { continue };
        for (candidate, tab) in &view.read(cx).tabs_by_page {
            if crate::agent::owner_of_tab(tab, cx).is_some() {
                opener_owned |= *candidate == opener;
                if chrome(*candidate) {
                    candidates.push(*candidate);
                }
            }
        }
    }
    if opener_owned || candidates.is_empty() || !chrome(page) {
        return false;
    }
    ASKED_OPENERS.with(|asked| asked.borrow_mut().insert(page));
    // Every question goes out at once, and the answers have a second: a page on its way out may never answer.
    let engine = windows.engine.clone();
    let (answers, answered) = async_channel::unbounded::<Option<(PageId, Option<String>)>>();
    for (asked, field) in
        std::iter::once((page, "openerId")).chain(candidates.iter().map(|candidate| (*candidate, "targetId")))
    {
        let answers = answers.clone();
        engine.devtools(
            asked,
            "Target.getTargetInfo",
            "{}",
            Box::new(move |answer| {
                answers.try_send(Some((asked, target_field(answer.as_deref(), field)))).ok();
            }),
        );
    }
    let deadline = cx.background_executor().timer(std::time::Duration::from_secs(1));
    cx.background_executor()
        .spawn(async move {
            deadline.await;
            answers.try_send(None).ok();
        })
        .detach();
    let url = url.to_owned();
    cx.spawn(async move |cx| {
        let (mut source, mut targets, mut real) = (None, HashMap::new(), None);
        while real.is_none()
            && let Ok(Some((asked, value))) = answered.recv().await
        {
            if asked == page {
                // A page without an opener in DevTools either: the engine's own answer stands.
                let Some(value) = value else { break };
                source = Some(value);
            } else if let Some(value) = value {
                targets.insert(value, asked);
            }
            real = source.as_ref().and_then(|source| targets.get(source).copied());
            if source.is_some() && targets.len() == candidates.len() {
                break;
            }
        }
        let opener = real.unwrap_or(opener);
        cx.update(|cx| route(PageEvent::Opened { opener, page, url, foreground }, cx));
    })
    .detach();
    true
}

/// Hands an engine event to the window whose page it is about. A page no window holds (an Easel's, an extension's
/// panel, one closing as its window went) reports its coming and going to every window and the rest to the front
/// one. A download goes to the browser window with the source page, including when another window is in front.
fn route(event: PageEvent, cx: &mut App) {
    if let PageEvent::ReservedKey(page, id) = &event
        && super::extensions::handle_page_escape(*page, *id, cx)
    {
        return;
    }
    // Sites' notifications belong to the app, not to a window.
    let mut event = match event {
        PageEvent::NotificationShown(notification) => return crate::ui::site_notifications::show(notification, cx),
        PageEvent::NotificationClosed(id) => return crate::ui::site_notifications::closed(id, cx),
        event => event,
    };
    if let PageEvent::Opened { opener, page, .. } = &event
        && let Some(history) = private_downloads(cx)
        && let Some(owner) = history.read(cx).private_owner(*opener)
    {
        history.update(cx, |store, _| store.note_private_page(*page, owner));
    }
    run_loaded_userscripts(&event, cx);
    #[cfg(target_os = "linux")]
    if let PageEvent::Closed(page) = &event {
        if crate::engine::ladybird_host::released_window(*page) {
            openarc_native::PageHolder::page_closed(*page);
        } else {
            openarc_native::PageHolder::page_closing(*page);
        }
    }
    if let PageEvent::Closed(page) = &event
        && cx.has_global::<Windows>()
    {
        if let Some(engines) = crate::engine::engines() {
            engines.forget_page(*page);
        }
        super::extensions::popup_page_closed(*page, cx);
        cx.global_mut::<Windows>().panel_owners.remove(page);
    }
    if let PageEvent::OpenRequested { opener, .. } | PageEvent::Opened { opener, .. } = &event
        && open_from_panel(*opener, &event, cx)
    {
        return;
    }
    if let PageEvent::Opened { opener, page, url, foreground } = &event
        && asks_agent_opener(*opener, *page, url, *foreground, cx)
    {
        return;
    }
    if let PageEvent::DownloadUpdated(download) = &mut event {
        if cx.has_global::<Windows>() {
            let mut pages = std::mem::take(&mut cx.global_mut::<Windows>().download_pages);
            let windows = cx.global::<Windows>();
            pages.restore(download, |page| {
                windows.panel_owners.contains_key(&page) || owner_of(page, windows, cx).is_some()
            });
            cx.global_mut::<Windows>().download_pages = pages;
        }
        super::insecure_downloads::follow(download, cx);
    }
    let Some(windows) = cx.try_global::<Windows>() else { return };
    // The engine can report a child's own popup before the per-window queue drains.
    // Attach it now so the next event already sees its opener in tabs_by_page.
    if let PageEvent::Opened { opener, page, .. } = &event
        && let Some(owner) = owner_of(*opener, windows, cx)
    {
        let engine = windows.engine.clone();
        let handle = owner.handle;
        let attached = handle
            .update(cx, |view, window, cx| {
                if !view.tabs_by_page.contains_key(opener)
                    || view.is_incognito() != crate::userscripts::is_private_page(*opener)
                {
                    return false;
                }
                view.handle_page_event(event.clone(), window, cx);
                true
            })
            .unwrap_or(false);
        if !attached {
            engine.close(*page);
        }
        return;
    }
    if let PageEvent::OpenRequested { opener, .. } | PageEvent::Opened { opener, .. } = &event
        && crate::userscripts::is_private_page(*opener)
    {
        let owner = owner_of(*opener, windows, cx).map(|entry| entry.view.entity_id());
        let private_windows = windows
            .entries
            .iter()
            .filter(|entry| entry.view.upgrade().is_some_and(|view| view.read(cx).is_incognito()))
            .map(|entry| (entry.view.entity_id(), &entry.events));
        return deliver_private_open(event, owner, private_windows, |page| windows.engine.close(page));
    }
    // Commit private updates in router order. A per-window queue could disappear with the
    // source window or deliver old progress after another window already saw completion.
    if let PageEvent::DownloadUpdated(download) = &event
        && let Some(history) = private_downloads(cx)
    {
        use super::download_history::{self, PrivateRoute};
        match history.read(cx).private_route(download, download_history::public_history(cx)) {
            PrivateRoute::Other => {}
            PrivateRoute::Discard => return,
            PrivateRoute::Session(owner) => {
                if let Some(browser) = owner.and_then(|id| browser_handle(id, cx))
                    && browser
                        .update(cx, |view, _, cx| {
                            view.download_updated_from(download.clone(), crate::profiles::WINDOW_PROFILE, cx)
                        })
                        .is_ok()
                {
                    return;
                }
                return download_history::private_update(history, download.clone(), cx);
            }
        }
    }
    // A download may first arrive after switching Spaces or opening a public window over a
    // private one. Only the browser that opened the card or small window may record this download.
    if let PageEvent::DownloadUpdated(download) = &event
        && let Some(owner) = windows.panel_owners.get(&download.page)
    {
        if let Some(browser) = owner.browser.and_then(|id| browser_handle(id, cx)) {
            let profile = owner.profile.clone();
            if browser.update(cx, |view, _, cx| view.download_updated_from(download.clone(), &profile, cx)).is_ok() {
                return;
            }
        }
        // The panel can outlive its browser. Only an explicit regular profile can own this update.
        return super::download_history::detached(download.clone(), cx);
    }
    if let PageEvent::DownloadUpdated(download) = &event
        && download.profile_path.is_some()
        && owner_of(download.page, windows, cx).is_none()
    {
        return super::download_history::detached(download.clone(), cx);
    }
    // A chat preview has no tab owner. Its window recognizes the page id even if another window came forward.
    let to_all = matches!(event, PageEvent::AllClosed | PageEvent::Created(_) | PageEvent::Closed(_))
        || matches!(&event, PageEvent::TitleChanged(_, title) if title.starts_with(super::chat_view::HEIGHT_PREFIX));
    let page = event_page(&event);
    // A picker may only list tabs from the requesting page's own window. A closing or auxiliary page
    // must never borrow the front window's tabs, including those of another profile.
    if let PageEvent::DisplayMediaRequested { page, request, .. } = &event
        && !windows
            .entries
            .iter()
            .any(|entry| entry.view.upgrade().is_some_and(|view| view.read(cx).tabs_by_page.contains_key(page)))
    {
        windows.engine.answer_display_media(*page, *request, None);
        return;
    }
    // A standalone installed site with no browser handles its own links.
    if let Some(page) = page
        && (windows.entries.is_empty() || !matches!(event, PageEvent::OpenRequested { .. } | PageEvent::Opened { .. }))
        && let Some(small) = windows.small.iter().find(|entry| (entry.owns)(page, cx))
    {
        deliver_request(event, Some(&small.events), |reply| reply.dismiss(&*windows.engine));
        return;
    }
    // A transfer can continue after the source page closes.
    let owner = match &event {
        PageEvent::DownloadUpdated(download) => owner_of(download.page, windows, cx).or_else(|| {
            windows
                .entries
                .iter()
                .find(|entry| entry.view.upgrade().is_some_and(|view| view.read(cx).has_download(download, cx)))
        }),
        _ => page.and_then(|page| owner_of(page, windows, cx)),
    };
    let targets: Vec<async_channel::Sender<PageEvent>> = match owner {
        owner if PageReply::for_event(&event).is_some() => {
            return deliver_request(event, owner.map(|owner| &owner.events), |reply| reply.dismiss(&*windows.engine));
        }
        Some(owner) => vec![owner.events.clone()],
        None if matches!(&event, PageEvent::DownloadUpdated(d) if !download_can_use_front(d.page, d.state)) => return,
        None if to_all => windows.entries.iter().map(|entry| entry.events.clone()).collect(),
        None => windows
            .entries
            .iter()
            .max_by_key(|entry| entry.forward)
            .map(|entry| entry.events.clone())
            .into_iter()
            .collect(),
    };
    for target in targets {
        target.try_send(event.clone()).ok();
    }
}

/// Ladybird cannot run a script as a document starts, so its pages run the site's Boost and the userscripts once
/// loaded, at most once per document (`engine::ladybird_scripts_after_load`). A page a private page opened is private
/// too.
fn run_loaded_userscripts(event: &PageEvent, cx: &App) {
    // The separate Ladybird host sends its events directly here. Its scripts run after load.
    event.inherit_page_privacy();
    #[cfg(any(target_os = "macos", target_os = "linux", windows))]
    {
        use crate::engine::{ladybird_note_address, ladybird_note_loading, ladybird_scripts_after_load};
        let ladybird = |page: PageId| page & crate::engine::LADYBIRD_PAGE_TAG != 0;
        match event {
            PageEvent::AddressChanged(page, url) if ladybird(*page) => ladybird_note_address(*page, Some(url)),
            PageEvent::Closed(page) if ladybird(*page) => ladybird_note_address(*page, None),
            PageEvent::LoadingChanged { page, loading, .. } if ladybird(*page) => {
                if !ladybird_note_loading(*page, *loading) {
                    return;
                }
                let Some((engine, _)) = engine(cx) else { return };
                for script in ladybird_scripts_after_load(*page) {
                    engine.evaluate(*page, &script, Box::new(|_| {}));
                }
            }
            _ => {}
        }
    }
    #[cfg(not(any(target_os = "macos", target_os = "linux")))]
    let _ = cx;
}

/// After an engine switch: every browser window's tabs move to the engine pages open on now.
pub(crate) fn move_pages_to_active_engine(only_site: Option<&str>, cx: &mut App) {
    let handles: Vec<WindowHandle<BrowserWindow>> = cx
        .try_global::<Windows>()
        .map(|windows| windows.entries.iter().map(|entry| entry.handle).collect())
        .unwrap_or_default();
    for handle in handles {
        handle.update(cx, |view, window, cx| view.move_pages_to_active_engine(only_site, window, cx)).ok();
    }
    #[cfg(target_os = "macos")]
    for handle in crate::ui::small_window::handles(cx) {
        handle.update(cx, |view, window, cx| view.follow_site_engine(only_site, window, cx)).ok();
    }
}

/// Whether the browser window in front is one agents do not reach.
pub(crate) fn front_is_private(cx: &App) -> bool {
    let Some(windows) = cx.try_global::<Windows>() else { return false };
    let front = windows.entries.iter().max_by_key(|entry| entry.forward);
    front.is_some_and(|entry| entry.incognito || entry.profile != DEFAULT_PROFILE_ID)
}

/// The engine pages are made with, and whether windows come to the front as they open.
/// The profile's windows agents reach, the front one first; incognito and Blank Windows stay out of their reach.
pub(crate) fn agent_windows(cx: &App) -> Vec<WindowHandle<BrowserWindow>> {
    let Some(windows) = cx.try_global::<Windows>() else { return Vec::new() };
    let mut entries: Vec<&Entry> =
        windows.entries.iter().filter(|entry| !entry.incognito && entry.profile == DEFAULT_PROFILE_ID).collect();
    entries.sort_by_key(|entry| std::cmp::Reverse(entry.forward));
    entries.into_iter().map(|entry| entry.handle).collect()
}

/// Each renderer process and the titles of the tabs it shows in every window, sorted: the task manager names a
/// renderer by them, as the Mac app's `taskManagerPages` does.
pub(crate) fn renderer_tabs(cx: &App) -> std::collections::HashMap<u32, Vec<String>> {
    let mut tabs: std::collections::HashMap<u32, Vec<String>> = std::collections::HashMap::new();
    let Some(windows) = cx.try_global::<Windows>() else { return tabs };
    for entry in &windows.entries {
        let Some(view) = entry.view.upgrade() else { continue };
        let view = view.read(cx);
        for (tab, live) in &view.pages {
            let Some(pid) = windows.engine.renderer_process_id(live.page) else { continue };
            let Some(title) = view.session.tab(tab).map(|tab| tab.display_title()) else { continue };
            tabs.entry(pid).or_default().push(title);
        }
    }
    for titles in tabs.values_mut() {
        titles.sort();
    }
    tabs
}

/// Shows the tab of `page` in its window, as the page asking to be shown does (a click on its notification). After
/// the current update, which may be a window's (the control file's click).
pub(crate) fn activate_page(page: PageId, cx: &mut App) {
    cx.defer(move |cx| route(PageEvent::ActivateRequested(page), cx));
}

pub(crate) fn engine(cx: &App) -> Option<(Rc<dyn PageEngine>, bool)> {
    cx.try_global::<Windows>().map(|windows| (windows.engine.clone(), windows.activate))
}

pub(crate) fn add_small_window(
    view: WeakEntity<crate::ui::small_window::SmallWindow>,
    events: async_channel::Sender<PageEvent>,
    cx: &mut App,
) {
    let id = view.entity_id();
    add_page_owner(id, move |page, cx| view.upgrade().is_some_and(|view| view.read(cx).owns_page(page)), events, cx);
}

/// A profile change detaches the old page before the engine reports its closure. Retire its dialogs
/// in the original listener, which no longer receives events routed by page ownership.
pub(crate) fn retire_small_window_page(view: EntityId, page: PageId, cx: &App) {
    if let Some(entry) =
        cx.try_global::<Windows>().and_then(|windows| windows.small.iter().find(|entry| entry.id == view))
    {
        entry.events.try_send(PageEvent::Closed(page)).ok();
    }
}

pub(crate) fn remove_small_window(view: EntityId, cx: &mut App) {
    remove_page_owner(view, cx);
}

/// A view outside the browser windows with a page of its own, whose events go to `events`.
pub(crate) fn add_page_owner(
    id: EntityId,
    owns: impl Fn(PageId, &App) -> bool + 'static,
    events: async_channel::Sender<PageEvent>,
    cx: &mut App,
) {
    if cx.has_global::<Windows>() {
        cx.global_mut::<Windows>().small.push(SmallEntry { id, owns: Box::new(owns), events });
    }
}

pub(crate) fn remove_page_owner(id: EntityId, cx: &mut App) {
    if cx.has_global::<Windows>() {
        cx.global_mut::<Windows>().small.retain(|entry| entry.id != id);
    }
}

/// A tab let go outside its window at `point` (from the primary display's top left): the window under it takes it, as the AppKit sidebar's
/// `finishDragging` hands it over. A window of the same profile lists the same tabs and shows it, its page coming
/// along; a Blank Window opens its address as a tab of its own, and a tab of Today leaves the window it came from.
/// Outside every window the tab goes to a new Blank Window there, at its window's size. Incognito windows neither
/// give nor take tabs.
pub(crate) fn move_tab_out(source: EntityId, tabs: Vec<TabId>, point: gpui::Point<Pixels>, cx: &mut App) {
    let Some(windows) = cx.try_global::<Windows>() else { return };
    let Some(from) = windows.entries.iter().find(|entry| entry.view.entity_id() == source) else { return };
    let from_handle = from.handle;
    let owner = from.profile.clone();
    // Each tab carried (tabs picked together go as one), with its address and whether it is a tab of Today.
    let Ok((incognito, own_session, carried, size)) = from_handle.update(cx, |view, window, _| {
        // In the order the sidebar lists them, as AppKit's snapshot gives them: the first of them shows where they go.
        let rows = view.pick_visible_rows();
        let mut tabs = tabs.clone();
        tabs.sort_by_key(|tab| rows.iter().position(|row| row == tab).unwrap_or(usize::MAX));
        let carried: Vec<(TabId, String, bool)> =
            tabs.iter()
                .filter_map(|tab| {
                    let url = view.session.tab(tab).map(|tab| tab.url().to_owned()).filter(|url| !url.is_empty())?;
                    let temporary = view.session.tab_record(tab).is_some_and(|record| {
                        record.placement == openarc_core::sync::model::CoreTabPlacement::Temporary
                    });
                    Some((tab.clone(), url, temporary))
                })
                .collect();
        (view.windows.incognito, view.windows.blank, carried, window.bounds().size)
    }) else {
        return;
    };
    if incognito || carried.is_empty() {
        return;
    }
    // The other window on top at the point: on the Mac the screen says which, another app's included, and a point
    // under another app's window is outside every window of this one.
    #[cfg(target_os = "macos")]
    let top = openarc_native::window_number_at(f64::from(f32::from(point.x)), f64::from(f32::from(point.y)));
    let mut under: Vec<(u64, WindowHandle<BrowserWindow>, bool, bool)> = Vec::new();
    let others: Vec<(WindowHandle<BrowserWindow>, u64)> = cx
        .global::<Windows>()
        .entries
        .iter()
        .filter(|entry| entry.view.entity_id() != source)
        .map(|entry| (entry.handle, entry.forward))
        .collect();
    for (handle, forward) in others {
        if let Ok((on_top, incognito, blank)) = handle.update(cx, |view, window, _| {
            #[cfg(target_os = "macos")]
            // SAFETY: the window's own live view, on the main thread.
            let on_top = crate::platform::native_view(window)
                .is_some_and(|view| unsafe { openarc_native::window_number(view) } == top);
            #[cfg(not(target_os = "macos"))]
            let on_top = window.bounds().contains(&point);
            (on_top, view.windows.incognito, view.windows.blank)
        }) && on_top
        {
            under.push((forward, handle, incognito, blank));
        }
    }
    let target = under.into_iter().max_by_key(|(forward, ..)| *forward);
    // Tab identifiers, even identical ones, are local to the profile's session.
    if let Some((_, handle, ..)) = target
        && !cx.global::<Windows>().entries.iter().any(|entry| entry.handle == handle && entry.profile == owner)
    {
        return;
    }
    // Tabs of Today leave the window they came from.
    let leaving: Vec<TabId> =
        carried.iter().filter(|(_, _, temporary)| *temporary).map(|(tab, ..)| tab.clone()).collect();
    let leaves = |cx: &mut App| {
        if leaving.is_empty() {
            return;
        }
        from_handle
            .update(cx, |view, window, cx| {
                for tab in &leaving {
                    #[cfg(target_os = "linux")]
                    if !crate::platform::is_wayland() {
                        view.remove_peek(tab, cx);
                        view.unload_page(tab);
                    }
                    view.session.close_tab(tab);
                }
                view.show_current_tab(window, cx);
                view.schedule_save(cx);
                cx.notify();
            })
            .ok();
    };
    #[cfg(target_os = "linux")]
    let drop_x11 = |handle: WindowHandle<BrowserWindow>, new: bool, cx: &mut App| {
        if let Ok(true) = handle.update(cx, |view, window, cx| {
            if !view.take_x11_drop(from_handle, &carried, new, window, cx) {
                if new && view.window_should_close(window, cx) {
                    window.remove_window();
                }
                return false;
            }
            view.show_current_tab(window, cx);
            if new {
                view.load_restored_pages(window, cx);
            }
            view.schedule_save(cx);
            window.activate_window();
            cx.notify();
            true
        }) {
            leaves(cx);
        }
    };
    // The window takes one page as it is, the held tab's; the others load there again.
    let transfer = |session: &mut Session, cx: &mut App| {
        let mut given = false;
        for (tab, url, temporary) in &carried {
            let id = session.open_tab(url);
            if !given
                && *temporary
                && let Some(target) = HandoffTarget::new(session, &id)
            {
                hand_off_page(from_handle, tab, target, cx);
                given = true;
            }
        }
    };
    match target {
        Some((_, _, true, _)) => {}
        Some((_, handle, false, blank)) if !blank && !own_session => {
            // The same tabs: the window shows the first, taking its page, at the line they were let go on in its
            // sidebar.
            let tabs: Vec<TabId> = carried.iter().map(|(tab, ..)| tab.clone()).collect();
            handle
                .update(cx, |view, window, cx| {
                    let local = screen_frames::local_point(window, point, cx);
                    if let Some(row) = view.tab_row_at(local).filter(|row| !tabs.contains(row)) {
                        for tab in &tabs {
                            view.move_tab_before(tab, &row, window, cx);
                        }
                    }
                    view.select_tab(&tabs[0], window, cx);
                    window.activate_window();
                })
                .ok();
        }
        #[cfg(target_os = "linux")]
        Some((_, handle, false, _)) if !crate::platform::is_wayland() => drop_x11(handle, false, cx),
        Some((_, handle, false, _)) => {
            if handle
                .update(cx, |view, window, cx| {
                    transfer(&mut view.session, cx);
                    view.show_current_tab(window, cx);
                    view.schedule_save(cx);
                    window.activate_window();
                    cx.notify();
                })
                .is_ok()
            {
                leaves(cx);
            }
        }
        None => {
            // On the display under the point, counted from its corner as a window's bounds are.
            let (display, bounds) = match screen_frames::display_at(point, cx) {
                Some((display, at, visible)) => (Some(display), dropped_frame(at, size, client_area(visible))),
                None => (None, Bounds::new(point, size)),
            };
            // One new window for all of them, the first shown.
            let mut session = Session::for_profile(&owner, None);
            #[cfg(target_os = "linux")]
            if !crate::platform::is_wayland() {
                let opening = Opening { blank: true, x11_drop: true, display, ..Opening::default() };
                match open(session, None, WindowBounds::Windowed(bounds), opening, cx) {
                    Ok(handle) => drop_x11(handle, true, cx),
                    Err(error) => log::error!("cannot open a window for the tabs: {error:#}"),
                }
                return;
            }
            transfer(&mut session, cx);
            if let Some(first) = session.selected_rows().temporary.last().cloned() {
                session.select_tab(&first);
            }
            let opening = Opening { blank: true, display, ..Opening::default() };
            match open(session, None, WindowBounds::Windowed(bounds), opening, cx) {
                Ok(handle) => {
                    handle.update(cx, |_, window, _| window.activate_window()).ok();
                    leaves(cx);
                }
                Err(error) => log::error!("cannot open a window for the tabs: {error:#}"),
            }
        }
    }
}

/// A window dropped at `point`: 40 pt left of it and its top 20 pt above it, kept on the screen's visible area at
/// `size` (no smaller than a window can be).
fn dropped_frame(point: gpui::Point<Pixels>, size: gpui::Size<Pixels>, visible: Bounds<Pixels>) -> Bounds<Pixels> {
    let width = size.width.max(px(WINDOW_MIN_SIZE.0)).min(visible.size.width);
    let height = size.height.max(px(WINDOW_MIN_SIZE.1)).min(visible.size.height);
    let x = (point.x - px(40.)).max(visible.left()).min(visible.right() - width);
    let y = (point.y - px(20.)).max(visible.top()).min(visible.bottom() - height);
    Bounds::new(gpui::point(x, y), gpui::size(width, height))
}

pub(super) fn note_peek_owner(page: PageId, browser: EntityId, card: EntityId, directory: Option<&str>, cx: &mut App) {
    if cx.has_global::<Windows>() {
        let profile = directory.unwrap_or(crate::profiles::WINDOW_PROFILE).to_owned();
        cx.global_mut::<Windows>()
            .panel_owners
            .insert(page, PanelOwner { browser: Some(browser), card: Some(card), profile });
    }
}

pub(crate) fn note_small_window_owner(page: PageId, source: &SmallWindowSource, profile: &str, cx: &mut App) {
    // The first download event can arrive after Closed has removed the panel owner.
    if let SmallWindowSource::Incognito(owner) = source
        && let Some(history) = private_downloads(cx)
    {
        history.update(cx, |store, _| store.note_private_page(page, *owner));
    }
    let Some(windows) = cx.try_global::<Windows>() else { return };
    let owner = PanelOwner::small_window(source, profile, || {
        windows
            .entries
            .iter()
            .filter(|entry| !entry.incognito)
            .max_by_key(|entry| entry.forward)
            .map(|entry| entry.view.entity_id())
    });
    cx.global_mut::<Windows>().panel_owners.insert(page, owner);
}

impl PanelOwner {
    fn small_window(source: &SmallWindowSource, profile: &str, regular: impl FnOnce() -> Option<EntityId>) -> Self {
        // A missing browser still claims this page, so a download cannot fall through to an unrelated window.
        Self { browser: source.owner().or_else(regular), card: None, profile: profile.to_owned() }
    }

    /// The download destination outlives its page while the engine is closing it.
    /// A link, unlike a download, must still belong to a live panel.
    fn link_browser(&self, owns_page: impl FnOnce() -> bool) -> Option<EntityId> {
        self.browser.filter(|_| owns_page())
    }

    fn accepts_link(&self, private: bool, incognito: bool, space_profile: Option<&str>) -> bool {
        private == incognito && (private || self.profile == space_profile.unwrap_or(crate::profiles::WINDOW_PROFILE))
    }
}

/// Validate the destination in the same window update that attaches the child. The user
/// can bring another window forward or switch profiles while the engine is opening it.
fn open_from_panel(page: PageId, event: &PageEvent, cx: &mut App) -> bool {
    let Some(windows) = cx.try_global::<Windows>() else { return false };
    let Some(panel) = windows.panel_owners.get(&page).cloned() else { return false };
    let browser = panel.link_browser(|| windows.small.iter().any(|entry| (entry.owns)(page, cx)));
    let engine = windows.engine.clone();
    let opened = browser.and_then(|id| browser_handle(id, cx)).is_some_and(|handle| {
        handle
            .update(cx, |view, window, cx| {
                let mut event = event.clone();
                if let Some(card) = panel.card {
                    let Some(source) = view.peek_opener(card) else { return false };
                    match &mut event {
                        PageEvent::OpenRequested { opener, .. } | PageEvent::Opened { opener, .. } => *opener = source,
                        _ => return false,
                    }
                } else if !panel.accepts_link(
                    crate::userscripts::is_private_page(page),
                    view.is_incognito(),
                    Some(&view.session.shown_page_profile()),
                ) {
                    return false;
                }
                view.handle_page_event(event, window, cx);
                true
            })
            .unwrap_or(false)
    });
    if !opened && let PageEvent::Opened { page, .. } = event {
        engine.close(*page);
    }
    true
}

/// A site chosen for a scheme opens for the page that clicked the link. A private page must
/// never get the external-link rules or the plugins of a window that later came forward.
pub(crate) fn open_protocol_target(page: PageId, url: String, cx: &mut App) {
    let Some(windows) = cx.try_global::<Windows>() else { return };
    let private = crate::userscripts::is_private_page(page);
    let panel = windows.panel_owners.get(&page);
    let owner = if let Some(panel) = panel {
        panel
            .link_browser(|| windows.small.iter().any(|entry| (entry.owns)(page, cx)))
            .and_then(|id| browser_handle(id, cx))
    } else {
        owner_of(page, windows, cx).map(|entry| entry.handle)
    };
    let Some(owner) = owner else { return };
    let Ok(view) = owner.read(cx) else { return };
    if private != view.is_incognito() {
        return;
    }
    let opener = if let Some(panel) = panel {
        if let Some(card) = panel.card {
            let Some(source) = view.peek_opener(card) else { return };
            source
        } else {
            if !panel.accepts_link(private, view.is_incognito(), Some(&view.session.shown_page_profile())) {
                return;
            }
            page
        }
    } else {
        if !view.tabs_by_page.contains_key(&page) || view.closing.contains_key(&page) {
            return;
        }
        page
    };
    if private {
        owner
            .update(cx, |view, window, cx| {
                view.handle_page_event(PageEvent::OpenRequested { opener, url, foreground: true }, window, cx);
            })
            .ok();
    } else {
        super::page_extras::route_link(url, Some(owner), cx);
    }
}

/// A Shift-clicked link: Peek over the window whose page it is (the Chrome engine reports them).
fn open_peek(page: PageId, url: String, cx: &mut App) {
    if open_from_panel(page, &PageEvent::OpenRequested { opener: page, url: url.clone(), foreground: true }, cx) {
        return;
    }
    let Some(windows) = cx.try_global::<Windows>() else { return };
    let owner = windows
        .entries
        .iter()
        .find(|entry| entry.view.upgrade().is_some_and(|view| view.read(cx).owns_page(page)))
        .map(|entry| entry.handle);
    if let Some(owner) = owner {
        owner.update(cx, |view, window, cx| view.open_peek(page, url, window, cx)).ok();
    }
}

/// Recheck the tab after crossing the event queue. A late error must not move a new document.
#[cfg(target_os = "macos")]
fn protected_media_failed(page: PageId, url: &str, system: String, reason: String, native: bool, cx: &mut App) {
    let Some(engines) = crate::engine::engines() else { return };
    let Some(windows) = cx.try_global::<Windows>() else { return };
    let Some(private) = windows
        .entries
        .iter()
        .find_map(|entry| {
            let view = entry.view.upgrade()?;
            let view = view.read(cx);
            let tab = view.tabs_by_page.get(&page)?;
            (view.session.tab(tab)?.url() == url).then_some(entry.incognito)
        })
        .or_else(|| {
            crate::ui::small_window::handles(cx)
                .into_iter()
                .find_map(|handle| handle.read(cx).ok()?.media_owner(page, url))
        })
    else {
        return;
    };
    if !engines.supports_site_rules(private) || engines.active() != crate::engine::EngineKind::Chrome {
        return;
    }
    if let Some(site) = crate::engine::site_engines::remember_failure(url, system, reason, native, private) {
        move_pages_to_active_engine(Some(&site), cx);
    }
}

/// Route a click only to its own visible page. Never fall back to another window.
pub(crate) fn open_share_link(id: String, page: PageId, cx: &mut App) {
    let Some(handle) = front(cx) else { return };
    handle.update(cx, |view, window, cx| view.add_shared(id, Some(page), window, cx)).ok();
}

impl BrowserWindow {
    /// Also checked after the read and the confirmation. The panel registry can outlive its
    /// page for downloads, so a match there alone is not proof that the card is still open.
    pub(super) fn accepts_share_from(&self, page: PageId, cx: &Context<Self>) -> bool {
        if self.is_spaceless() || self.closing.contains_key(&page) || crate::userscripts::is_private_page(page) {
            return false;
        }
        let Some(windows) = cx.try_global::<Windows>() else { return false };
        let profile = self.session.shown_page_profile();
        if let Some(panel) = windows.panel_owners.get(&page) {
            return panel.browser == Some(cx.entity_id())
                && panel.card.is_some_and(|card| self.peek_opener(card).is_some())
                && panel.accepts_link(false, false, Some(&profile))
                && self
                    .shown_peek_panel()
                    .is_some_and(|handle| handle.read(cx).is_ok_and(|peek| peek.owns_page(page)));
        }
        let Some(tab) = self.tabs_by_page.get(&page) else { return false };
        let Some(shown) = self.session.shown_tab() else { return false };
        self.shown_peek_panel().is_none()
            && self.pages.get(tab).is_some_and(|live| live.page == page)
            && self.session.shown_split_panes(shown.id()).contains(tab)
            && self.page_profile(page) == profile
    }
}

/// A browser that opened the panel remains its only destination. A panel opened independently
/// can use the front profile window. A closed owner never turns into a detached panel.
fn small_window_destination<T>(
    source: &SmallWindowSource,
    find: impl FnOnce(EntityId) -> Option<T>,
    front_profile: impl FnOnce() -> Option<T>,
) -> Option<T> {
    match source.owner() {
        Some(owner) => find(owner),
        None => front_profile(),
    }
}

fn small_window_target(source: &SmallWindowSource, cx: &App) -> Option<WindowHandle<BrowserWindow>> {
    small_window_destination(
        source,
        |id| browser_handle(id, cx),
        || front_entry(cx).filter(|entry| !entry.incognito).map(|entry| entry.handle),
    )
}

/// Only the live, regular owner can supply local results. A site moved to another profile
/// and a panel left behind by its owner both search without browser data.
pub(crate) fn panel_session<'a>(source: &SmallWindowSource, profile: &str, cx: &'a App) -> Option<&'a Session> {
    let SmallWindowSource::Browser { owner, profile: original, .. } = source else { return None };
    if original != profile {
        return None;
    }
    let view = browser_handle(*owner, cx)?.read(cx).ok()?;
    (!view.is_incognito() && view.session.shown_page_profile() == profile).then_some(&view.session)
}

/// The internal Space of an incognito or blank window is never an Open In destination.
/// Opening as a tab still goes to that exact owner through `small_window_target`.
fn small_window_space_target(source: &SmallWindowSource, cx: &App) -> Option<WindowHandle<BrowserWindow>> {
    small_window_target(source, cx).filter(|handle| handle.read(cx).is_ok_and(|view| !view.is_spaceless()))
}

pub(crate) fn small_window_space_title(source: &SmallWindowSource, cx: &App) -> Option<String> {
    let view = small_window_space_target(source, cx)?.read(cx).ok()?;
    let space = view.session.selected_space();
    Some(if space.title.is_empty() { crate::ui::settings::t("browser.share.kind.space") } else { space.title.clone() })
}

pub(crate) fn small_window_spaces(
    source: &SmallWindowSource,
    cx: &App,
) -> (Vec<openarc_core::sync::model::CoreSpaceSnapshot>, Option<String>) {
    small_window_space_target(source, cx).map(|handle| window_spaces(handle, cx)).unwrap_or_default()
}

/// The front window's Spaces and the selected one's ID, for Settings' link rules.
pub(crate) fn front_spaces(cx: &App) -> (Vec<openarc_core::sync::model::CoreSpaceSnapshot>, Option<String>) {
    front(cx).map(|handle| window_spaces(handle, cx)).unwrap_or_default()
}

pub(crate) fn window_spaces(
    handle: WindowHandle<BrowserWindow>,
    cx: &App,
) -> (Vec<openarc_core::sync::model::CoreSpaceSnapshot>, Option<String>) {
    let Ok(view) = handle.read(cx) else { return (Vec::new(), None) };
    (view.session.spaces().to_vec(), Some(view.session.selected_space().id.clone()))
}

/// A missing window during a Settings update must not make a profile eligible for deletion.
pub(crate) fn profile_in_use(directory: &str, cx: &App) -> bool {
    let windows = browser_windows(cx);
    windows.is_empty()
        || crate::ui::small_window::uses_profile(directory, cx)
        || windows.into_iter().any(|handle| {
            handle.read(cx).map_or(true, |view| {
                view.session.window_profile() == directory
                    || view.session.spaces().iter().any(|space| space.profile_directory.as_deref() == Some(directory))
            })
        })
}

/// Reveal the windows staged for first run exactly once. Help and Import never hide existing windows.
pub(crate) fn reveal_after_welcome(cx: &mut App) {
    let windows = cx.global_mut::<Windows>();
    if !std::mem::take(&mut windows.waiting_for_welcome) {
        return;
    }
    let activate = windows.activate;
    for handle in browser_windows(cx) {
        handle
            .update(cx, |_, window, cx| {
                #[cfg(target_os = "linux")]
                if crate::platform::is_wayland() {
                    if let Err(error) = window.map_window() {
                        log::error!("cannot reveal the browser after setup: {error}");
                    }
                } else {
                    openarc_native::overlay::set_visible(crate::platform::native_window(window) as usize as u64, true);
                }
                #[cfg(windows)]
                openarc_native::overlay::set_visible(crate::platform::native_window(window) as usize as u64, true);
                if activate {
                    window.activate_window();
                } else {
                    crate::platform::send_to_back(window);
                }
                cx.notify();
            })
            .ok();
    }
}

/// Only a normal profile window can receive imported sites or a Space theme.
pub(crate) fn onboarding_window(cx: &App) -> Option<WindowHandle<BrowserWindow>> {
    let handle = source(cx, true)?;
    handle.read(cx).is_ok_and(|view| !view.is_spaceless()).then_some(handle)
}

/// A dialog stays with the normal window that opened it. Reopening a profile creates a new handle.
fn owner_window(handle: WindowHandle<BrowserWindow>, cx: &App) -> Option<&BrowserWindow> {
    let entries = &cx.try_global::<Windows>()?.entries;
    let profile =
        dialog_owner(handle, entries.iter().map(|entry| (entry.handle, entry.incognito, entry.profile.as_str())))?;
    let view = handle.read(cx).ok()?;
    (!view.is_spaceless() && view.session.window_profile() == profile).then_some(view)
}

pub(crate) fn import_profile(handle: WindowHandle<BrowserWindow>, cx: &App) -> Option<String> {
    Some(owner_window(handle, cx)?.session.window_profile().to_owned())
}

fn dialog_owner<'a, H: PartialEq>(target: H, windows: impl Iterator<Item = (H, bool, &'a str)>) -> Option<&'a str> {
    windows.into_iter().find(|(handle, private, _)| *handle == target && !private).map(|(_, _, profile)| profile)
}

/// Apply the welcome's theme to the Space in the window that opened it.
pub(crate) fn set_selected_space_theme(
    front: WindowHandle<BrowserWindow>,
    theme: &openarc_core::space_theme::CoreSpaceTheme,
    cx: &mut App,
) {
    if import_profile(front, cx).is_none() {
        return;
    }
    front
        .update(cx, |view, _, cx| {
            let space = view.session.selected_space().id.clone();
            if view.session.set_space_theme(&space, theme) {
                view.schedule_save(cx);
                cx.notify();
            }
        })
        .ok();
}

/// Read the receiving window even if another window came forward while the import ran.
pub(crate) fn suggestion_target(handle: WindowHandle<BrowserWindow>, cx: &App) -> Option<(Vec<String>, u32)> {
    let view = handle.read(cx).ok()?;
    let urls = view
        .session
        .tabs()
        .iter()
        .filter(|tab| tab.is_favorite() || tab.is_pinned())
        .map(|tab| tab.record.pinned_url_string.clone().unwrap_or_else(|| tab.url().to_owned()))
        .collect();
    Some((urls, view.session.available_favorites() as u32))
}

/// The welcome's chosen sites as Favorites and pinned tabs of the front window's selected Space, saved at once.
pub(crate) fn add_suggested_sites(
    front: WindowHandle<BrowserWindow>,
    favorites: &[(String, String)],
    pinned: &[(String, String)],
    cx: &mut App,
) {
    front
        .update(cx, |view, _, cx| {
            if view.session.add_suggested_sites(favorites, pinned) != (0, 0) {
                view.schedule_save(cx);
                cx.notify();
            }
        })
        .ok();
}

/// Archives expired Today tabs in the window that keeps the profile's session, after Settings changed their time.
pub(crate) fn archive_expired_today_tabs(storage: &Rc<dyn SessionStorage>, cx: &mut App) {
    for handle in profile_windows(cx) {
        if window_storage(handle, cx).is_some_and(|owner| Rc::ptr_eq(&owner, storage)) {
            handle.update(cx, |view, window, cx| view.archive_expired_today_tabs(window, cx)).ok();
        }
    }
}

pub(crate) fn window_session_snapshot(
    handle: WindowHandle<BrowserWindow>,
    cx: &App,
) -> Option<openarc_core::sync::model::CoreSessionSnapshot> {
    Some(owner_window(handle, cx)?.session.snapshot())
}

pub(crate) fn window_storage(handle: WindowHandle<BrowserWindow>, cx: &App) -> Option<Rc<dyn SessionStorage>> {
    owner_window(handle, cx)?.storage.clone()
}

/// The profile's windows: every browser window but the incognito and blank ones, which keep sessions of their own.
/// Every browser window, incognito ones too.
pub(crate) fn browser_windows(cx: &App) -> Vec<WindowHandle<BrowserWindow>> {
    cx.try_global::<Windows>()
        .map(|windows| windows.entries.iter().map(|entry| entry.handle).collect())
        .unwrap_or_default()
}

pub(crate) fn profile_windows(cx: &App) -> Vec<WindowHandle<BrowserWindow>> {
    cx.try_global::<Windows>()
        .map(|windows| windows.entries.iter().filter(|entry| !entry.incognito).map(|entry| entry.handle).collect())
        .unwrap_or_default()
}

// The process-wide sync client is attached to the primary store.
pub(super) fn syncing_windows(cx: &App) -> Vec<WindowHandle<BrowserWindow>> {
    cx.try_global::<Windows>()
        .map(|windows| {
            windows
                .entries
                .iter()
                .filter(|entry| crate::ui::sync::receives_primary_sync(&entry.profile, entry.incognito))
                .map(|entry| entry.handle)
                .collect()
        })
        .unwrap_or_default()
}

/// A process-wide limit, announced only in the last active browser window.
#[cfg(target_os = "macos")]
pub(crate) fn follow_battery(cx: &mut App) {
    use crate::ui::settings::{prefs, t};
    static CHANGES: std::sync::OnceLock<async_channel::Sender<bool>> = std::sync::OnceLock::new();
    extern "C" fn changed(active: bool) {
        if let Some(sender) = CHANGES.get() {
            sender.try_send(active).ok();
        }
    }
    let (sender, receiver) = async_channel::unbounded();
    if CHANGES.set(sender).is_err()
        || !openarc_chrome::follow_battery(prefs::flag(prefs::key::BATTERY_SAVER, true), changed)
    {
        return;
    }
    cx.spawn(async move |cx| {
        while let Ok(active) = receiver.recv().await {
            cx.update(|cx| {
                if let Some(handle) = front_browser_window(cx) {
                    handle
                        .update(cx, |view, _, cx| {
                            view.show_action_note(
                                t(if active {
                                    "browser.toast.battery_saver_on"
                                } else {
                                    "browser.toast.battery_saver_off"
                                }),
                                t("browser.toast.edit_setting"),
                                super::page_note::NoteAction::BatterySettings,
                                cx,
                            );
                        })
                        .ok();
                }
            });
        }
    })
    .detach();
}

/// Sync belongs to the primary profile. Do not surface its account state in another window.
pub(crate) fn note_sync_issue(cx: &mut App) {
    use crate::ui::settings::t;
    let Some(entry) = front_entry(cx).filter(|entry| !entry.incognito && entry.profile == DEFAULT_PROFILE_ID) else {
        return;
    };
    let handle = entry.handle;
    handle
        .update(cx, |view, _, cx| {
            view.show_action_note(
                t("browser.toast.sync_issue"),
                t("browser.settings.window_title"),
                super::page_note::NoteAction::SyncSettings,
                cx,
            );
        })
        .ok();
}

/// Saves at once the session a window was about to save, so what sync stores next cannot overwrite its changes.
pub(crate) fn save_pending(cx: &mut App) {
    for handle in syncing_windows(cx) {
        handle
            .update(cx, |view, _, _| {
                if view.save_task.is_some() {
                    view.save_now();
                }
            })
            .ok();
    }
}

/// Whether any window could not save its session.
#[cfg(not(target_os = "macos"))]
pub(crate) fn unsaved(cx: &App) -> bool {
    browser_windows(cx).iter().any(|handle| handle.read(cx).is_ok_and(|view| view.save_watch.failed()))
}

/// Whether a window of the profile could not save its session.
pub(crate) fn save_failed(cx: &mut App) -> bool {
    syncing_windows(cx).iter().any(|handle| handle.read(cx).is_ok_and(|view| view.save_watch.failed()))
}

/// Shows the session as the account has it now in every window of the profile (`applyRemoteSyncSnapshot`). A tab
/// whose page is open here keeps the address and title the page reports; what each window shows stays, unless it is
/// gone. A tab another device made gets its page in the background, in the first window.
/// Spaces took new identities as the device joined its account. The session that has them comes next
/// ([`apply_synced_session`]); each window stays in its Space through it.
pub(crate) fn spaces_renamed(renames: &[openarc_core::store::records::CoreSyncSpaceRename], cx: &mut App) {
    for handle in syncing_windows(cx) {
        handle.update(cx, |view, _, _| view.session.spaces_renamed(renames)).ok();
    }
}

pub(crate) fn apply_synced_session(snapshot: openarc_core::sync::model::CoreSessionSnapshot, cx: &mut App) {
    let handles = syncing_windows(cx);
    let mut live: std::collections::HashMap<TabId, (String, Option<String>)> = std::collections::HashMap::new();
    let mut known: std::collections::HashSet<TabId> = std::collections::HashSet::new();
    for handle in &handles {
        if let Ok(view) = handle.read(cx) {
            for tab in view.pages.keys().filter_map(|tab| view.session.tab(tab)) {
                live.insert(tab.id().to_owned(), (tab.url().to_owned(), tab.record.page_title.clone()));
            }
            known.extend(view.session.tabs().iter().map(|tab| tab.id().to_owned()));
        }
    }
    let (snapshot, arrived) = crate::session::synced_for_windows(snapshot, &live, &known);
    for handle in handles {
        let snapshot = snapshot.clone();
        let arrived = arrived.clone();
        handle
            .update(cx, |view, window, cx| {
                let today = view.session.today_groups().to_vec();
                view.follow_peer(snapshot, today, window, cx);
                if !view.windows.additional {
                    let unloaded: Vec<&TabId> = arrived.iter().filter(|tab| !view.pages.contains_key(*tab)).collect();
                    for tab in unloaded {
                        view.load_page(tab, true, window, cx);
                    }
                }
            })
            .ok();
    }
}

/// A repeated Clear in another browser must not raise a second window over the question.
pub(super) fn archive_prompt_pending(cx: &App) -> bool {
    cx.global::<Windows>().clearing_archive.strong_count() > 0
}

/// All regular windows share one archive. The pending task owns the token until it answers
/// or is dropped, including when the requesting window closes.
pub(super) fn begin_clear_archive(cx: &mut App) -> Option<Rc<()>> {
    claim_archive_prompt(&mut cx.global_mut::<Windows>().clearing_archive)
}

fn claim_archive_prompt(pending: &mut std::rc::Weak<()>) -> Option<Rc<()>> {
    if pending.upgrade().is_some() {
        return None;
    }
    let token = Rc::new(());
    *pending = Rc::downgrade(&token);
    Some(token)
}

/// A local edit runs inside a window update. Wait for it to finish before updating that window again.
pub(super) fn archive_edited(cx: &mut App) {
    cx.defer(archive_did_change);
}

/// The Undo stack belongs to the browser that opened this panel, never the front window.
pub(crate) fn small_window_closed(source: &SmallWindowSource, id: String, profile: String, cx: &mut App) {
    super::menu_commands::note_closed_panel(&id);
    if let SmallWindowSource::Browser { owner, storage: Some(storage), .. } = source
        && let Some(handle) = browser_handle(*owner, cx)
    {
        handle
            .update(cx, |view, _, cx| {
                if !view.is_spaceless() && view.storage.as_ref().is_some_and(|current| Rc::ptr_eq(current, storage)) {
                    view.session.record_small_window_closed(id, profile);
                    cx.notify();
                }
            })
            .ok();
    }
    archive_did_change(cx);
}

/// Both local changes and sync invalidate the Library and recently closed menus in every regular window.
pub(crate) fn archive_did_change(cx: &mut App) {
    for handle in profile_windows(cx) {
        handle
            .update(cx, |view, _, cx| {
                view.library.archive_revision += 1;
                view.refresh_archive(cx);
                cx.notify();
            })
            .ok();
    }
}

#[derive(Debug, PartialEq)]
pub(crate) enum LauncherAction {
    Command(String),
    Note(String),
    Easel(String),
}

/// A command offered for one tab must not act on a different tab when the launcher closes.
pub(crate) struct LauncherTarget {
    window: WindowHandle<BrowserWindow>,
    selection: (String, String, Option<TabId>),
}

impl LauncherTarget {
    fn selection(session: &Session) -> (String, String, Option<TabId>) {
        (
            session.selected_space().id.clone(),
            session.shown_page_profile(),
            session.shown_tab().map(|tab| tab.id().to_owned()),
        )
    }

    pub(crate) fn perform(self, action: LauncherAction, cx: &mut App) {
        self.window
            .update(cx, |view, window, cx| {
                if !view.is_front_window(cx) || Self::selection(&view.session) != self.selection {
                    return;
                }
                match action {
                    LauncherAction::Command(id) => {
                        let state = view.menu_state(window, cx);
                        if !view.command_check(&state)(&id) {
                            return;
                        }
                        let Some(action) = crate::ui::shortcut_overrides::action(&id) else { return };
                        if !window.is_action_available(&*action, cx) {
                            return;
                        }
                        if view.command_bar.is_some() {
                            view.dismiss_command_bar(window, cx);
                        }
                        view.focus_page(window, cx);
                        window.dispatch_action(action, cx);
                    }
                    LauncherAction::Note(id) => {
                        if view.notes.note(&id).is_none() {
                            return;
                        }
                        if view.command_bar.is_some() {
                            view.dismiss_command_bar(window, cx);
                        }
                        view.close_library(cx);
                        view.open_note(&id, window, cx);
                    }
                    LauncherAction::Easel(id) => {
                        if view.command_bar.is_some() {
                            view.dismiss_command_bar(window, cx);
                        }
                        view.open_easel(&id, window, cx);
                    }
                }
            })
            .ok();
    }
}

/// What the front window's command bar suggests for `query` in a new tab, for the small window's launcher.
pub(crate) fn front_suggestions(
    query: &str,
    bar: &crate::ui::command_bar::CommandBar,
    source: &SmallWindowSource,
    cx: &App,
) -> (Vec<crate::ui::command_bar::Suggestion>, Option<LauncherTarget>) {
    use crate::ui::settings::prefs;
    if source.is_sign_in() {
        return (Vec::new(), None);
    }
    let Some(front) = small_window_target(source, cx) else { return (Vec::new(), None) };
    if query.is_empty() {
        use crate::ui::command_bar::{MAXIMUM_VISIBLE_SUGGESTIONS, OpenKind, Suggestion};
        let rows = front
            .read(cx)
            .map(|view| {
                view.session
                    .recent_launcher_tabs(MAXIMUM_VISIBLE_SUGGESTIONS)
                    .into_iter()
                    .map(|tab| Suggestion::Open {
                        url: tab.url().to_owned(),
                        title: tab.display_title(),
                        kind: OpenKind::History,
                        detail: openarc_core::search::text::address_text(tab.url()),
                    })
                    .collect()
            })
            .unwrap_or_default();
        let target = front
            .read(cx)
            .ok()
            .map(|view| LauncherTarget { window: front, selection: LauncherTarget::selection(&view.session) });
        return (bar.with_recent_visits(rows, None), target);
    }
    // The launcher ranks its existing rows by the trimmed query. Only the new row needs the original edit.
    let origin = SuggestionOrigin::Launcher {
        show_known_addresses: bar.field(cx) == query
            && match source {
                SmallWindowSource::Browser { profile, .. } => prefs::profile_settings(profile).search_suggestions,
                SmallWindowSource::Detached => prefs::active_profile_settings().search_suggestions,
                SmallWindowSource::Incognito(_) | SmallWindowSource::SignIn => false,
            },
    };
    let Ok(view) = front.read(cx) else { return (Vec::new(), None) };
    let target = LauncherTarget { window: front, selection: LauncherTarget::selection(&view.session) };
    (view.suggestions(bar, query, origin), Some(target))
}

/// Split with the browser that opened the panel, never an unrelated window that came forward.
pub(crate) fn split_small_window(source: &SmallWindowSource, url: &str, cx: &mut App) -> bool {
    if source.is_sign_in() {
        return false;
    }
    let Some(target) = small_window_target(source, cx) else { return false };
    target
        .update(cx, |view, window, cx| {
            if !view.session.split_with_small_window(url) {
                return false;
            }
            view.show_current_tab(window, cx);
            view.schedule_save(cx);
            cx.notify();
            true
        })
        .unwrap_or(false)
}

/// A settings page acts on its Space's data store. A window's profile alone is not enough:
/// every Space can override it and a Favorite can show a different store from its Space.
fn settings_space(session: &Session, directory: &str) -> Option<String> {
    std::iter::once(session.selected_space()).chain(session.spaces()).find_map(|space| {
        let effective = session.space_profile(&space.id);
        (effective.as_deref().unwrap_or(DEFAULT_PROFILE_ID) == directory).then(|| space.id.clone())
    })
}

/// A profile whose Spaces all use other stores can still open its settings. Prepare the tab before
/// opening the Blank Window so it starts on that page, without a New Tab command bar over it.
fn blank_settings(owner: &Session, directory: &str, url: &str) -> anyhow::Result<(Session, Opening)> {
    anyhow::ensure!(owner.window_profile() == directory, "wrong profile owner");
    anyhow::ensure!(settings_space(owner, directory).is_none(), "profile already has a Space");
    let (session, opening) = blank_session(directory, Some(url));
    anyhow::ensure!(
        session.shown_tab().is_some_and(|shown| Some(shown.id()) == opening.tab.as_deref() && shown.url() == url)
            && session.shown_page_profile() == directory,
        "settings tab unavailable"
    );
    Ok((session, opening))
}

fn settings_window(directory: &str, url: &str, cx: &mut App) -> anyhow::Result<WindowHandle<BrowserWindow>> {
    let windows = cx.global::<Windows>();
    let existing = windows
        .entries
        .iter()
        .filter(|entry| !entry.incognito)
        .filter_map(|entry| {
            let session = &entry.handle.read(cx).ok()?.session;
            let space = settings_space(session, directory)?;
            let priority = (entry.profile == directory, session.selected_space().id == space, entry.forward);
            Some((priority, entry.handle))
        })
        .max_by_key(|(priority, _)| *priority);
    if let Some((_, handle)) = existing {
        return Ok(handle);
    }
    // Use a live owner's unsaved Space assignments. For a closed profile, inspect its saved session
    // before opening any windows so we never restore unrelated pages just to show settings.
    let (session, opening) =
        if let Some(owner) = windows.entries.iter().find(|entry| !entry.incognito && entry.profile == directory) {
            blank_settings(&owner.handle.read(cx)?.session, directory, url)?
        } else {
            let (session, storage) = load_profile_session(directory, windows)?;
            if settings_space(&session, directory).is_some() {
                return open_profile_with_storage(session, storage, cx);
            }
            blank_settings(&session, directory, url)?
        };
    let bounds = beside(source_frame(source(cx, false), cx), cx);
    open(session, None, bounds, opening, cx)
}

pub(crate) fn open_profile_settings(directory: &str, url: &str, cx: &mut App) -> anyhow::Result<()> {
    anyhow::ensure!(can_open_profile(directory, cx), "unsupported profile");
    anyhow::ensure!(directory == DEFAULT_PROFILE_ID || crate::profiles::registered(directory), "missing profile");
    let activate = cx.global::<Windows>().activate;
    let handle = settings_window(directory, url, cx)?;
    handle.update(cx, |view, window, cx| {
        if !view.windows.blank {
            let Some(space) = settings_space(&view.session, directory) else {
                anyhow::bail!("no Space uses this profile");
            };
            let previous = view.session.selected_space().id.clone();
            view.session.select_space(&space);
            view.session.open_tab(url);
            view.space_selected(previous, window, cx);
        }
        if activate || cfg!(target_os = "macos") {
            view.came_forward(cx);
            window.activate_window();
        }
        cx.notify();
        Ok(())
    })?
}

/// An address from outside the browser windows opens as a tab of the front window, shown.
pub(crate) fn open_url_as_tab(url: &str, cx: &mut App) {
    let Some(front) = front(cx) else { return };
    open_url_as_tab_in(front, url, cx);
}

/// A menu can outlive the account or front window that supplied it.
pub(crate) fn open_mobile_tab(url: &str, cx: &mut App) {
    let Some(front) = front(cx) else { return };
    let Ok(view) = front.read(cx) else { return };
    let tabs = crate::ui::sync::mobile_tabs(view.session.window_profile(), view.is_incognito());
    if tabs.iter().any(|tab| tab.record.url_string == url) {
        open_url_as_tab_in(front, url, cx);
    }
}

pub(crate) fn open_url_as_tab_in(front: WindowHandle<BrowserWindow>, url: &str, cx: &mut App) -> bool {
    front
        .update(cx, |view, window, cx| {
            view.dismiss_startup_bar(window, cx);
            view.session.open_tab(url);
            view.show_current_tab(window, cx);
            view.schedule_save(cx);
            cx.notify();
        })
        .is_ok()
}

impl BrowserWindow {
    pub(super) fn small_window_source(&self, owner: EntityId) -> SmallWindowSource {
        if self.is_incognito() {
            return SmallWindowSource::Incognito(owner);
        }
        SmallWindowSource::Browser {
            owner,
            storage: self.storage.clone(),
            space_id: self.session.selected_space().id.clone(),
            profile: self.session.shown_page_profile(),
        }
    }
}

pub(crate) fn front_small_window_source(cx: &App) -> SmallWindowSource {
    let Some(entry) = front_entry(cx) else { return SmallWindowSource::Detached };
    entry.handle.read(cx).map(|view| view.small_window_source(entry.view.entity_id())).unwrap_or_default()
}

/// The chat's sign-in page: a tab of the front window, shown; answers the window, the tab shown before and the new
/// one, which [`close_sign_in_tab`] takes away once the person is back (`openChatSignInPage`).
pub(crate) fn open_sign_in_tab(
    url: &str,
    cx: &mut App,
) -> Option<(WindowHandle<BrowserWindow>, Option<String>, String)> {
    let front = front(cx)?;
    front
        .update(cx, |view, window, cx| {
            let previous = view.session.shown_tab().map(|tab| tab.id().to_owned());
            let opened = view.session.open_tab(url);
            view.show_current_tab(window, cx);
            view.schedule_save(cx);
            cx.notify();
            (front, previous, opened)
        })
        .ok()
}

/// Whether the window still has the tab, as a sign-in's tab until it closes.
pub(crate) fn has_tab(handle: WindowHandle<BrowserWindow>, tab: &str, cx: &App) -> bool {
    handle.read(cx).is_ok_and(|view| view.session.tab(tab).is_some())
}

/// Closes the sign-in tab, without an undo, and shows the tab shown before it again.
pub(crate) fn close_sign_in_tab(
    handle: WindowHandle<BrowserWindow>,
    previous: Option<String>,
    opened: String,
    cx: &mut App,
) {
    handle
        .update(cx, |view, window, cx| {
            if previous.as_deref() != Some(opened.as_str()) && view.session.tab(&opened).is_some() {
                // The callback already took the pending sign-in out of the account model.
                view.close_tab_quietly(&opened, window, cx);
            }
            if let Some(previous) = previous.filter(|previous| view.session.tab(previous).is_some()) {
                view.select_tab(&previous, window, cx);
            }
        })
        .ok();
}

/// Open in and the engine fallback both follow the same owner as the picker and the Split command.
pub(crate) fn small_window_tab(source: &SmallWindowSource, url: &str, space: Option<&str>, cx: &mut App) -> bool {
    match space {
        None => small_window_target(source, cx).is_some_and(|target| open_url_as_tab_in(target, url, cx)),
        Some(id) => {
            small_window_space_target(source, cx).is_some_and(|target| open_url_in_window_space(target, url, id, cx))
        }
    }
}

pub(super) fn open_url_in_window_space(
    front: WindowHandle<BrowserWindow>,
    url: &str,
    space: &str,
    cx: &mut App,
) -> bool {
    front
        .update(cx, |view, window, cx| {
            // The person may have removed this Space while the picker was open.
            if !view.session.spaces().iter().any(|candidate| candidate.id == space) {
                return false;
            }
            if view.session.selected_space().id != space {
                view.select_space(space, window, cx);
            }
            view.dismiss_startup_bar(window, cx);
            view.session.open_tab(url);
            view.show_current_tab(window, cx);
            view.schedule_save(cx);
            let title = &view.session.selected_space().title;
            view.show_page_tool_note(crate::ui::settings::tf("browser.toast.new_tab_in", &[title]), cx);
            cx.notify();
            true
        })
        .unwrap_or(false)
}

/// A link the engine handed to the app instead of loading it (a shared Space's link, a web sign-in's callback): the
/// tab whose page went there shows what its page still shows.
pub(crate) fn link_handed_over(page: PageId, url: &str, cx: &mut App) {
    crate::app_links::note_handed_over(url);
    let Some(windows) = cx.try_global::<Windows>() else { return };
    let owner = windows.entries.iter().find_map(|entry| {
        let view = entry.view.upgrade()?;
        view.read(cx).owns_page(page).then_some(view)
    });
    if let Some(view) = owner {
        view.update(cx, |view, cx| view.page_handed_over(page, url, cx));
    }
}

/// The browser windows, oldest first.
pub(crate) fn handles(cx: &App) -> Vec<WindowHandle<BrowserWindow>> {
    cx.try_global::<Windows>()
        .map(|windows| windows.entries.iter().map(|entry| entry.handle).collect())
        .unwrap_or_default()
}

/// Draws every browser window again, as after a setting they read as they lay out changed. Deferred: a menu's action
/// arrives while its window is being updated, which could not be updated again from inside.
pub(crate) fn redraw_all(cx: &mut App) {
    cx.defer(|cx| {
        for handle in handles(cx) {
            handle.update(cx, |_, _, cx| cx.notify()).ok();
        }
    });
}

/// Records the windows besides the first, for the next launch, and lets every window go as the app quits.
fn quit(cx: &mut App) {
    record_additional(cx);
    let handles: Vec<WindowHandle<BrowserWindow>> = cx
        .try_global::<Windows>()
        .map(|windows| windows.entries.iter().map(|entry| entry.handle).collect())
        .unwrap_or_default();
    for handle in handles {
        handle
            .update(cx, |view, _, cx| {
                view.close_command_bar(cx);
                view.dismiss_find_bar(cx);
                view.save_notes(cx);
                view.save_easels(cx);
                view.save_now();
                view.release_pages();
            })
            .ok();
    }
}

/// A quit the system asks for (the Dock's Quit, logout, an AppleScript `quit`) goes the way ⌘Q does: the browser window
/// in front quits as its Quit does, warning about open tabs and saving the session; without one, the app's front
/// window takes the Quit action, and an app without windows quits at once.
pub(crate) fn quit_on_request(cx: &mut App) {
    request_quit(super::QuitIntent::Exit, cx);
}

pub(crate) fn request_quit(intent: super::QuitIntent, cx: &mut App) {
    let entries: Vec<WindowHandle<BrowserWindow>> = cx
        .try_global::<Windows>()
        .map(|windows| windows.entries.iter().map(|entry| entry.handle).collect())
        .unwrap_or_default();
    let stack = cx.window_stack().unwrap_or_else(|| cx.windows());
    let front = stack
        .iter()
        .find_map(|window| entries.iter().find(|entry| entry.window_id() == window.window_id()).copied())
        .or_else(|| entries.first().copied());
    if let Some(handle) = front {
        handle
            .update(cx, |view, window, cx| {
                if intent.restarts() {
                    // Settings may cover the browser that owns the download and recovery prompts.
                    window.activate_window();
                }
                view.request_quit(intent, window, cx);
            })
            .ok();
    } else if intent.restarts() {
        crate::ui::settings::advanced::relaunch_engine(intent, cx);
    } else if let Some(window) = stack.first() {
        window.update(cx, |_, window, cx| window.dispatch_action(Box::new(super::Quit), cx)).ok();
    } else {
        cx.quit();
    }
}

/// Whether a tab of any window plays media, has a video in Picture in Picture or records (`TabMedia::active`).
pub(crate) fn media_active(cx: &App) -> bool {
    browser_windows(cx).into_iter().any(|handle| handle.read(cx).is_ok_and(|view| view.tab_media.active()))
}

/// Quit and idle installs check the shared history even if only a small window remains. Private
/// histories belong to their windows. The window handling Quit also checks itself while borrowed.
pub(crate) fn downloads_active(cx: &App) -> bool {
    super::download_history::regular_downloads_active(cx)
        || browser_windows(cx).into_iter().any(|handle| {
            handle
                .read(cx)
                .is_ok_and(|view| view.is_incognito() && view.download_history.read(cx).has_active_downloads())
        })
}

/// Quits for an update that installs while the computer is idle: as Quit, without Warn Before Quitting's question,
/// since nobody is there to answer it. Every window saves its session as the app quits.
#[cfg(not(target_os = "macos"))]
pub(crate) fn quit_for_update(cx: &mut App) {
    let front = front(cx).or_else(|| browser_windows(cx).first().copied());
    match front {
        Some(handle) => {
            handle.update(cx, |view, _, cx| view.quit_now(cx)).ok();
        }
        None => cx.quit(),
    }
}

fn record_additional(cx: &mut App) {
    if cx.try_global::<Windows>().is_some_and(|windows| windows.pending_restore) {
        return;
    }
    let handles: Vec<WindowHandle<BrowserWindow>> = cx
        .try_global::<Windows>()
        .map(|windows| windows.entries.iter().map(|entry| entry.handle).collect())
        .unwrap_or_default();
    let records: Vec<WindowRecord> = handles
        .into_iter()
        .filter_map(|handle| {
            handle
                .update(cx, |view, window, cx| {
                    let frame = screen_frames::rect_string(window, cx)?;
                    view.windows.additional.then(|| WindowRecord {
                        profile_id: view.session.window_profile().to_owned(),
                        frame,
                        space_id: Some(view.session.selected_space().id.clone()),
                        selected_tab_sync_id: view.session.shown_tab().map(|tab| tab.id().to_owned()),
                    })
                })
                .ok()
                .flatten()
        })
        .collect();
    save_records(&records, cx);
}

fn save_records(records: &[WindowRecord], cx: &App) {
    let data = (!records.is_empty()).then(|| records_json(records));
    if cfg!(target_os = "macos") {
        openarc_native::set_defaults_data(ADDITIONAL_WINDOWS_KEY, data.as_deref());
    } else if let Some(file) = cx.try_global::<Windows>().and_then(|windows| windows.records_file.clone()) {
        let written = match data {
            Some(data) => std::fs::write(&file, data),
            None => std::fs::remove_file(&file)
                .or_else(|error| if error.kind() == std::io::ErrorKind::NotFound { Ok(()) } else { Err(error) }),
        };
        if let Err(error) = written {
            log::error!("cannot keep the windows in {}: {error}", file.display());
        }
    }
}

fn load_records(cx: &App) -> Vec<WindowRecord> {
    let data = if cfg!(target_os = "macos") {
        openarc_native::defaults_data(ADDITIONAL_WINDOWS_KEY)
    } else {
        cx.try_global::<Windows>()
            .and_then(|windows| windows.records_file.as_ref())
            .and_then(|file| std::fs::read(file).ok())
    };
    data.map(|data| records_from_json(&data)).unwrap_or_default()
}

/// Opens the windows besides the first that were open when the app last quit, as the Mac app's
/// `restoreAdditionalWindows`: once, unless the person turned restoring windows off.
fn restore_additional(cx: &mut App) {
    let records = load_records(cx);
    save_records(&[], cx);
    if records.is_empty() || !openarc_native::defaults_bool(RESTORE_WINDOWS_KEY, true) {
        return;
    }
    for record in records {
        let Some(source) = cx
            .global::<Windows>()
            .entries
            .iter()
            .find(|entry| !entry.incognito && entry.profile == record.profile_id)
            .map(|entry| entry.handle)
        else {
            continue;
        };
        let Ok((snapshot, today, sidebar_size, storage)) = source.update(cx, |view, _, _| {
            (
                view.session.snapshot(),
                view.session.today_groups().to_vec(),
                view.sidebar_sizing.size,
                view.storage.clone(),
            )
        }) else {
            return;
        };
        let (display, bounds) = match screen_frames::from_rect_string(&record.frame, cx) {
            Some((display, bounds)) => (Some(display), bounds),
            None => (None, system_centered(size(px(WINDOW_SIZE.0), px(WINDOW_SIZE.1)), None, cx)),
        };
        let mut session = Session::for_profile(&record.profile_id, Some(snapshot));
        session.set_today_groups(today);
        let opening = Opening {
            additional: true,
            space: record.space_id,
            tab: record.selected_tab_sync_id,
            sidebar_size: Some(sidebar_size),
            incognito: false,
            blank: false,
            #[cfg(target_os = "linux")]
            x11_drop: false,
            display,
        };
        if let Err(error) = open(session, storage, WindowBounds::Windowed(bounds), opening, cx) {
            log::error!("cannot restore a window: {error:#}");
        }
    }
}

impl BrowserWindow {
    /// The command bar's suggestions in this window. Before anything is typed, a Blank Window also offers the latest
    /// pages of the profile's windows, as pages to open here, after its own.
    pub(super) fn suggestions_here(
        &self,
        bar: &crate::ui::command_bar::CommandBar,
        query: &str,
        cx: &App,
    ) -> Vec<crate::ui::command_bar::Suggestion> {
        use crate::ui::command_bar::{MAXIMUM_VISIBLE_SUGGESTIONS, OpenKind, Suggestion};
        let mut suggestions = self.suggestions(bar, query, SuggestionOrigin::Window);
        let current = self.session.shown_tab().map(|tab| tab.url());
        if !query.is_empty() {
            if let crate::ui::command_bar::CommandBarMode::Location(tab) = &bar.mode
                && self.session.tab(tab).is_some_and(|page| page.url() == query)
            {
                return bar.with_recent_visits(suggestions, current);
            }
            return suggestions;
        }
        if !self.windows.blank {
            return bar.with_recent_visits(suggestions, current);
        }
        let profile = cx
            .try_global::<Windows>()
            .and_then(|windows| {
                windows
                    .entries
                    .iter()
                    .filter(|entry| !entry.incognito && entry.profile == self.session.window_profile())
                    .max_by_key(|entry| entry.forward)
            })
            .and_then(|entry| entry.view.upgrade());
        let Some(profile) = profile else { return bar.with_recent_visits(suggestions, current) };
        let url_of = |suggestion: &Suggestion| match suggestion {
            Suggestion::Open { url, .. } | Suggestion::SwitchToTab { url, .. } => Some(url.clone()),
            Suggestion::Note { .. }
            | Suggestion::Command { .. }
            | Suggestion::Named { .. }
            | Suggestion::Ask { .. } => None,
        };
        let mut seen: std::collections::HashSet<String> = suggestions.iter().filter_map(url_of).collect();
        let others = profile.read(cx).session.recent_tabs(MAXIMUM_VISIBLE_SUGGESTIONS);
        for tab in others {
            if suggestions.len() >= MAXIMUM_VISIBLE_SUGGESTIONS {
                break;
            }
            if tab.url().is_empty() || !seen.insert(tab.url().to_owned()) {
                continue;
            }
            suggestions.push(Suggestion::Open {
                url: tab.url().to_owned(),
                title: tab.display_title(),
                kind: OpenKind::History,
                detail: openarc_core::search::text::address_text(tab.url()),
            });
        }
        bar.with_recent_visits(suggestions, current)
    }

    /// Watches where a held sidebar tab is let go: outside the window it moves to the window under it, or to a new
    /// one ([`move_tab_out`]).
    pub(super) fn render_tab_drag_watch(&self, cx: &mut Context<Self>) -> gpui::AnyElement {
        use gpui::{IntoElement as _, ParentElement as _, Styled as _};
        let browser = cx.entity().downgrade();
        gpui::div()
            .absolute()
            .size_full()
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    move |_, _, window, _| {
                        let browser = browser.clone();
                        window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, window, cx| {
                            if phase != gpui::DispatchPhase::Bubble {
                                return;
                            }
                            let Some(view) = browser.upgrade() else { return };
                            let Some(tabs) = view.update(cx, |this, _| {
                                this.tab_before_drag = None;
                                this.tab_drag.take()
                            }) else {
                                return;
                            };
                            let size = window.viewport_size();
                            let inside = event.position.x >= px(0.)
                                && event.position.y >= px(0.)
                                && event.position.x < size.width
                                && event.position.y < size.height;
                            if inside {
                                return;
                            }
                            let point = screen_frames::global_point(window, event.position, cx);
                            let source = view.entity_id();
                            cx.defer(move |cx| move_tab_out(source, tabs, point, cx));
                        });
                    },
                )
                .size_full(),
            )
            .into_any_element()
    }

    /// Sets the window up as `opening` says, as it is made.
    pub(super) fn apply_opening(&mut self, opening: &Opening) {
        self.windows.incognito = opening.incognito;
        self.windows.blank = opening.blank;
        if !opening.additional {
            return;
        }
        self.windows.additional = true;
        self.session.show_nothing();
        if let Some(space) = &opening.space {
            self.session.select_space(space);
        }
        if let Some(size) = opening.sidebar_size {
            self.take_sidebar_size(size);
        }
    }

    /// Whether this is the app's first window: it reads the checks' control file.
    pub(super) fn is_first_window(cx: &App) -> bool {
        cx.try_global::<Windows>().is_none_or(|windows| windows.entries.is_empty())
    }

    /// How far the page sits from the window's edges: none while it fills the screen.
    pub(super) fn content_edge(&self) -> Pixels {
        if self.windows.fills_screen { px(0.) } else { crate::ui::theme::CONTENT_EDGE_INSET }
    }

    /// An incognito window: its session stays its own.
    pub(super) fn is_incognito(&self) -> bool {
        self.windows.incognito
    }

    /// An incognito or Blank Window: its own tabs under a heading, no Spaces.
    pub(super) fn is_spaceless(&self) -> bool {
        self.windows.incognito || self.windows.blank
    }

    /// The window's title while it shows no tab: the Space's, or an incognito window's own.
    pub(super) fn title_without_tab(&self) -> String {
        if self.windows.blank {
            return crate::ui::settings::t("browser.menu.blank_window");
        }
        if self.windows.incognito {
            return crate::ui::settings::t("browser.menu.new_incognito_window");
        }
        self.session.selected_space().title.clone()
    }

    /// Whether an engine event about `page` is this window's.
    pub(super) fn owns_page(&self, page: PageId) -> bool {
        self.tabs_by_page.contains_key(&page) || self.closing.contains_key(&page) || self.extension_page() == Some(page)
    }

    /// Whether this window sets the app menus: the front one.
    pub(super) fn is_front_window(&self, cx: &Context<Self>) -> bool {
        front_entry(cx).is_none_or(|entry| entry.view.entity_id() == cx.entity_id())
    }

    /// The window became active: it is the front one now, and the menus show its state.
    pub(super) fn came_forward(&mut self, cx: &mut Context<Self>) {
        let this = cx.entity_id();
        if !cx.has_global::<Windows>() {
            return;
        }
        let windows = cx.global_mut::<Windows>();
        windows.forward += 1;
        let forward = windows.forward;
        if let Some(entry) = windows.entries.iter_mut().find(|entry| entry.view.entity_id() == this) {
            entry.forward = forward;
            entry.key = forward;
        }
        self.menu_state = None;
        cx.notify();
    }

    /// The front window: the checks' control file speaks to it.
    pub(super) fn front_window(cx: &App) -> Option<WindowHandle<BrowserWindow>> {
        front(cx)
    }

    /// The windows, in the order they opened, separated by `; `: `<index> <front|back> <additional|first> <x> <y> <width>
    /// <height> <title>`, for checks.
    pub(super) fn describe_windows(&self, window: &Window, cx: &mut Context<Self>) -> String {
        let Some(windows) = cx.try_global::<Windows>() else { return String::new() };
        let front = windows.entries.iter().max_by_key(|entry| entry.forward).map(|entry| entry.view.entity_id());
        let entries: Vec<(WindowHandle<BrowserWindow>, EntityId)> =
            windows.entries.iter().map(|entry| (entry.handle, entry.view.entity_id())).collect();
        let this = cx.entity_id();
        let mut lines = Vec::new();
        for (index, (handle, id)) in entries.into_iter().enumerate() {
            let describe = |view: &BrowserWindow, window: &Window| {
                let bounds = window.bounds();
                format!(
                    "{index} {} {} {} {} {} {} {}",
                    if Some(id) == front { "front" } else { "back" },
                    if view.windows.additional { "additional" } else { "first" },
                    f32::from(bounds.origin.x),
                    f32::from(bounds.origin.y),
                    f32::from(bounds.size.width),
                    f32::from(bounds.size.height),
                    view.window_title,
                )
            };
            // Called through the front window's own update: the others are free to update.
            let line = if id == this {
                Some(describe(self, window))
            } else {
                handle.update(cx, |view, window, _| describe(view, window)).ok()
            };
            lines.extend(line);
        }
        lines.join("; ")
    }

    /// Hands what changed in the session to the other windows, which show it at once.
    pub(super) fn share_session(&mut self, cx: &mut Context<Self>) {
        let id = cx.entity_id();
        if cx.has_global::<Windows>()
            && let Some(entry) =
                cx.global_mut::<Windows>().entries.iter_mut().find(|entry| entry.view.entity_id() == id)
        {
            entry.space_profiles = space_profiles(&self.session);
        }
        let peers = peers(id, cx);
        if peers.is_empty() {
            return;
        }
        let snapshot = self.session.snapshot();
        let today = self.session.today_groups().to_vec();
        cx.defer(move |cx| {
            for peer in peers {
                let (snapshot, today) = (snapshot.clone(), today.clone());
                peer.update(cx, |view, window, cx| view.follow_peer(snapshot, today, window, cx)).ok();
            }
        });
    }

    /// Another window changed the session: this one takes it, closes the pages of tabs gone, and saves it if it is
    /// the first window.
    fn follow_peer(
        &mut self,
        snapshot: openarc_core::sync::model::CoreSessionSnapshot,
        today: Vec<openarc_core::today_groups::CoreTodayGroup>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let shown_before = self.session.shown_tab().map(|tab| tab.id().to_owned());
        let space_before = self.session.selected_space().id.clone();
        let profiles = self.session.tab_profiles();
        self.session.follow_peer(snapshot, today);
        self.select_download_profile(cx);
        let changed_profile = self.unload_changed_profiles(&profiles);
        // Max acts on the person's changes in this window, not on what another window or device changed.
        self.max_note_placements();
        let gone: Vec<TabId> = self.pages.keys().filter(|tab| self.session.tab(tab).is_none()).cloned().collect();
        for tab in gone {
            self.remove_peek(&tab, cx);
            self.unload_page(&tab);
        }
        let space = self.session.selected_space().id.clone();
        if space != space_before
            && let Some(index) = self.session.spaces.iter().position(|known| known.id == space)
        {
            self.space_pager.jump(index as f32);
        }
        // The tab shown here went: the Space's next one shows, unless its page is in another window, where it stays
        // until it is picked here.
        if shown_before.is_some()
            && self.session.shown_tab().is_none()
            && let Some(next) = self.session.next_shown_tab()
            && !peers(cx.entity_id(), cx)
                .iter()
                .any(|peer| peer.read(cx).is_ok_and(|view| view.pages.contains_key(&next)))
        {
            self.session.select_tab(&next);
        }
        if changed_profile || self.session.shown_tab().map(|tab| tab.id().to_owned()) != shown_before {
            self.show_current_tab(window, cx);
        }
        self.schedule_store(cx);
        cx.notify();
    }

    /// A drop across sessions on X11. Prepare every row before changing either owner. Keep the first
    /// live Today page in its original holder and transfer directly between two live GPUI windows.
    #[cfg(target_os = "linux")]
    fn take_x11_drop(
        &mut self,
        from: WindowHandle<BrowserWindow>,
        carried: &[(TabId, String, bool)],
        new: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if self.windows.closing {
            return false;
        }
        let destination = &self.session;
        let Ok(Some((session, moved))) = from.update(cx, |source, _, cx| {
            if source.windows.closing {
                return None;
            }
            let (mut session, moving) = plan_x11_drop(destination, &source.session, carried, new, |tab| {
                source.pages.contains_key(tab) && !source.crashes.is_crashed(tab)
            })?;
            let Some((tab, id)) = moving else { return Some((session, None)) };
            let live = source.pages.get(&tab)?;
            let state = source.session.tab(&tab)?;
            session.set_loading(&id, state.loading, state.can_go_back, state.can_go_forward);
            if let Some(title) = source.session.tab_record(&tab).and_then(|record| record.page_title) {
                session.set_title(&id, &title);
            }
            // Repaint even on failure: a rejected reparent may have already unmapped the holder.
            cx.notify();
            let surface = live.surface.move_x11(window, cx)?;
            let live = source.pages.remove(&tab).expect("the source still owns the moved page");
            source.tabs_by_page.remove(&live.page);
            source.pane_pages.retain(|page| *page != live.page);
            source.tab_media.forget(&tab);
            source.audible.remove(&tab);
            let muted = source.muted.remove(&tab);
            let devtools = source.release_tab_devtools(&tab);
            source.permissions.event(&PageEvent::Closed(live.page), &source.engine, None);
            if source.shown_page == Some(live.page) {
                source.shown_page = None;
                source.dismiss_find_bar(cx);
            }
            Some((session, Some((id, live, surface, muted, devtools))))
        }) else {
            return false;
        };
        self.session = session;
        if let Some((id, live, surface, muted, devtools)) = moved {
            let page = live.page;
            let mut next = LivePage::new(page, surface, window, cx);
            next.security = live.security;
            next.history = live.history;
            let shown = self.session.shown_tab().is_some_and(|tab| tab.id() == id);
            if !shown {
                self.engine.set_hidden(page, true);
            }
            if muted {
                self.muted.insert(id.clone());
            }
            if shown && let Some(tools) = devtools {
                self.attach_docked_devtools(id.clone(), tools);
            }
            self.tabs_by_page.insert(page, id.clone());
            self.pages.insert(id, next);
        }
        true
    }

    /// Before the tab's page loads here: the page another window has for it moves here with what it shows (macOS),
    /// or closes there to load here anew where the engine cannot move a page. Returns whether it moved.
    pub(super) fn adopt_page(&mut self, tab: &str, hidden: bool, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.moved_pages.remove(tab);
        // A Today tab's page handed to this window as the tab came over from a window of another session.
        if !self.windows.incognito
            && let Some((target, ..)) = cx.try_global::<PageHandoff>().and_then(|handoff| handoff.0.as_ref())
            && HandoffTarget::new(&self.session, tab).as_ref() == Some(target)
            && let Some((_, live, reported)) = cx.global_mut::<PageHandoff>().0.take()
            && self.take_page(tab, live, reported, hidden, window, cx)
        {
            return true;
        }
        for peer in peers(cx.entity_id(), cx) {
            let given = peer
                .update(cx, |view, window, cx| {
                    if cfg!(target_os = "linux") {
                        // The tab stays shown there without a picture of the page: a click takes the page back.
                        if view
                            .shown_page
                            .is_some_and(|page| view.tabs_by_page.get(&page).is_some_and(|own| own == tab))
                        {
                            view.moved_pages.insert(tab.to_owned(), None);
                        }
                        view.unload_page(tab);
                        cx.notify();
                        None
                    } else {
                        view.give_page(tab, window, cx)
                    }
                })
                .ok()
                .flatten();
            let Some((live, reported)) = given else { continue };
            if self.take_page(tab, live, reported, hidden, window, cx) {
                return true;
            }
        }
        false
    }

    /// Puts a page another window gave up into a surface of this one for `tab`, with what it showed; a page the
    /// engine cannot move closes. Returns whether it moved.
    fn take_page(
        &mut self,
        tab: &str,
        live: LivePage,
        (loading, can_go_back, can_go_forward): (bool, bool, bool),
        hidden: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let page = live.page;
        match PageSurface::new(window, cx, reserve_shortcuts) {
            // SAFETY: the surface's handle is live while the surface is.
            Ok(surface) if unsafe { self.engine.attach_page(page, surface.parent()) } => {
                surface.set_page(page, self.engine.clone());
                surface.set_background(gpui::Hsla::from(Theme::for_window(window).content_background), cx);
                self.engine.set_hidden(page, hidden);
                #[cfg(target_os = "linux")]
                if !hidden {
                    surface.inherit_occlusion();
                }
                self.tabs_by_page.insert(page, tab.to_owned());
                super::page_menu::note_tab_page(page);
                let mut moved = LivePage::new(
                    page,
                    surface,
                    window,
                    cx,
                    #[cfg(target_os = "macos")]
                    &self.page_colors,
                );
                moved.security = live.security.clone();
                self.pages.insert(tab.to_owned(), moved);
                self.moved_pages.remove(tab);
                self.session.set_loading(tab, loading, can_go_back, can_go_forward);
                // The surface the page left goes only now that the page sits in its new one.
                drop(live);
                true
            }
            _ => {
                self.engine.close(page);
                self.closing.insert(page, live.surface);
                false
            }
        }
    }

    /// The tab row of the shown Space at `point` (in the window), from where the rows lay on the last frame: a tab
    /// another window lets go there goes before it.
    fn tab_row_at(&self, point: gpui::Point<Pixels>) -> Option<TabId> {
        let space = self.session.selected_space().id.clone();
        let anchors = self.tooltips.anchors.borrow();
        let rows: Vec<(TabId, Bounds<Pixels>)> = anchors
            .iter()
            .filter_map(|(id, bounds)| {
                let tab = id.strip_prefix("browser.sidebar.tab.")?;
                self.session.tab(tab).is_some_and(|tab| tab.space_id() == space).then(|| (tab.to_owned(), *bounds))
            })
            .collect();
        let (tab, bounds) = rows.iter().find(|(_, bounds)| bounds.contains(&point))?;
        if point.y < bounds.center().y {
            return Some(tab.clone());
        }
        // A row's lower half puts the tabs after it, as a drop in the list does: before the row under it (the last
        // row's keeps them where the session has them).
        rows.iter()
            .filter(|(_, below)| {
                below.top() >= bounds.center().y && below.left() < bounds.right() && below.right() > bounds.left()
            })
            .min_by(|a, b| a.1.top().partial_cmp(&b.1.top()).unwrap_or(std::cmp::Ordering::Equal))
            .map(|(tab, _)| tab.clone())
    }

    /// Another window shows the tab: its page leaves this window, which keeps the row without a page until it is
    /// picked here again. `None` when this window has no page for it.
    fn give_page(
        &mut self,
        tab: &str,
        window: &Window,
        cx: &mut Context<Self>,
    ) -> Option<(LivePage, (bool, bool, bool))> {
        let live = self.pages.remove(tab)?;
        self.remove_peek(tab, cx);
        if self.shown_page == Some(live.page) {
            self.dismiss_find_bar(cx);
        }
        self.tabs_by_page.remove(&live.page);
        super::page_menu::forget_tab_page(live.page);
        live.surface.yield_focus();
        if self.shown_page == Some(live.page) {
            self.shown_page = None;
            // The tab stays shown here, as a faded picture of the page, which the engine takes where it went.
            self.moved_pages.insert(tab.to_owned(), None);
            let width = f32::from(window.viewport_size().width) * window.scale_factor();
            self.capture_moved_page(tab, live.page, width, cx);
        }
        self.engine.set_hidden(live.page, true);
        live.surface.hide();
        let reported = self
            .session
            .tab(tab)
            .map_or((false, false, false), |tab| (tab.loading, tab.can_go_back, tab.can_go_forward));
        self.session.set_loading(tab, false, false, false);
        cx.notify();
        Some((live, reported))
    }

    /// Asks the engine for a picture of a page that went to another window, at the page's size here.
    fn capture_moved_page(&mut self, tab: &str, page: PageId, width: f32, cx: &mut Context<Self>) {
        // The engine may answer at once, inside this update: the answer waits for the next turn.
        let (sender, receiver) = async_channel::bounded(1);
        self.engine.capture_preview(
            page,
            f64::from(width.max(1.)),
            Box::new(move |png| {
                sender.try_send(png).ok();
            }),
        );
        let tab = tab.to_owned();
        cx.spawn(async move |this, cx| {
            let png = receiver.recv().await.ok().flatten();
            let image = cx
                .background_executor()
                .spawn(async move {
                    let mut image = image::load_from_memory(png.as_deref()?).ok()?.into_rgba8();
                    // GPUI takes BGRA.
                    for pixel in image.chunks_exact_mut(4) {
                        pixel.swap(0, 2);
                    }
                    Some(std::sync::Arc::new(gpui::RenderImage::new(vec![image::Frame::new(image)])))
                })
                .await;
            this.update(cx, |this, cx| {
                if let (Some(image), Some(slot)) = (image, this.moved_pages.get_mut(&tab)) {
                    *slot = Some(image);
                    cx.notify();
                }
            })
            .ok();
        })
        .detach();
    }

    /// Whether the shown tab's page is in another window, which took it while this one showed it.
    pub(super) fn shows_moved_page(&self) -> bool {
        self.session
            .shown_tab()
            .is_some_and(|tab| self.moved_pages.contains_key(tab.id()) && !self.pages.contains_key(tab.id()))
    }

    /// The shown tab's page is in another window: its picture at 0.6, over the frame's background and rounded with
    /// its corners (what lies behind them showing, the blur too), which brings the page back here on a click.
    pub(super) fn moved_page_element(&self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let tab = self.session.shown_tab()?.id().to_owned();
        let picture = self.moved_pages.get(&tab)?.clone();
        let fills = self.windows.fills_screen;
        Some(
            div()
                .id("browser.content.moved-page")
                .role(gpui::Role::Button)
                .accessibility_id("browser.content.moved-page")
                .aria_label(crate::ui::settings::strings::t("browser.content.moved_page_show_here"))
                .relative()
                .size_full()
                .children(picture.map(|picture| {
                    gpui::img(gpui::ImageSource::Render(picture))
                        .size_full()
                        .object_fit(gpui::ObjectFit::Cover)
                        .opacity(MOVED_PAGE_OPACITY)
                        .when(!fills, |picture| picture.rounded(crate::ui::theme::CONTENT_RADIUS))
                }))
                .on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(move |this, _, window, cx| {
                        cx.stop_propagation();
                        this.select_tab(&tab, window, cx);
                    }),
                )
                .into_any_element(),
        )
    }

    pub(super) fn window_should_close(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.request_close(&[], window, cx)
    }

    fn request_close(&mut self, approved: &[u32], window: &mut Window, cx: &mut Context<Self>) -> bool {
        use crate::ui::settings::strings::t;
        use gpui::PromptButton;
        use private_close::Decision;

        let last = self.is_incognito()
            && !cx.global::<Windows>().entries.iter().any(|entry| {
                entry.view.entity_id() != cx.entity_id()
                    && entry.private_downloads.is_some()
                    && entry.view.upgrade().is_some()
            });
        let running = self.download_history.read(cx).running().map(|(row, _)| row);
        match self.windows.download_close.request(last, running, approved) {
            Decision::Wait => false,
            Decision::Ask => {
                if window.has_active_prompt() {
                    self.windows.download_close.answer(false);
                    return false;
                }
                let buttons = [
                    PromptButton::cancel(t("browser.action.cancel")),
                    PromptButton::destructive(t("browser.web_app.close_window_action")),
                ];
                let answer = window.prompt(
                    gpui::PromptLevel::Warning,
                    &t("browser.incognito.close.title"),
                    Some(&t("browser.incognito.close.message")),
                    &buttons,
                    cx,
                );
                cx.spawn_in(window, async move |this, cx| {
                    let accepted = answer.await == Ok(1);
                    this.update_in(cx, |this, window, cx| {
                        if let Some(ids) = this.windows.download_close.answer(accepted)
                            && this.request_close(&ids, window, cx)
                        {
                            window.remove_window();
                        }
                    })
                    .ok();
                })
                .detach();
                false
            }
            Decision::Close(ids) => {
                let approved = ids.clone();
                let again = move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| {
                    if this.request_close(&approved, window, cx) {
                        window.remove_window();
                    }
                };
                if !self.stored_or_asks(false, again, window, cx) {
                    return false;
                }
                for id in ids {
                    self.cancel_download(id, cx);
                }
                self.window_closing(cx);
                true
            }
        }
    }

    /// Whether a closure may go on: every session it ends is stored, or the person chose to lose what is not
    /// (the Mac app's `BrowserSessionClosureGuard`). Otherwise the window asks, once, and `again` runs after Retry
    /// or Close Without Saving. `quitting`: the app quits, which ends every window's session.
    pub(super) fn stored_or_asks(
        &mut self,
        quitting: bool,
        again: impl FnOnce(&mut Self, &mut Window, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        use crate::ui::settings::strings::t;
        use gpui::PromptButton;
        use unsaved_close::{Decision, UnsavedClose};

        let stored = self.closure_stored(quitting, cx);
        match self.windows.unsaved_close.request(stored) {
            Decision::Close => true,
            Decision::Wait => false,
            Decision::Ask => {
                let buttons = [
                    PromptButton::cancel(t("browser.action.cancel")),
                    PromptButton::new(t("browser.session.recovery.retry")),
                    PromptButton::destructive(t("browser.session.recovery.close_without_saving")),
                ];
                let answer = window.prompt(
                    gpui::PromptLevel::Warning,
                    &t("browser.session.recovery.close_title"),
                    Some(&t("browser.session.recovery.close_message")),
                    &buttons,
                    cx,
                );
                cx.spawn_in(window, async move |this, cx| {
                    let answer = UnsavedClose::answer_at(answer.await.ok());
                    this.update_in(cx, |this, window, cx| {
                        if this.windows.unsaved_close.answer(answer) {
                            again(this, window, cx);
                        }
                    })
                    .ok();
                })
                .detach();
                false
            }
        }
    }

    /// Saves the sessions a closure ends and says whether all of them are stored: this window's when no other
    /// window of its profile keeps it, every window's as the app quits. A save that fails is tried again as before.
    fn closure_stored(&mut self, quitting: bool, cx: &mut Context<Self>) -> bool {
        let this = cx.entity_id();
        let mut stored = true;
        if self.storage.is_some() && (quitting || peers(this, cx).is_empty()) {
            stored = self.save_for_closure(cx);
        }
        if quitting {
            let others: Vec<WindowHandle<BrowserWindow>> = cx
                .try_global::<Windows>()
                .map(|windows| {
                    windows
                        .entries
                        .iter()
                        .filter(|entry| entry.view.entity_id() != this)
                        .map(|entry| entry.handle)
                        .collect()
                })
                .unwrap_or_default();
            for handle in others {
                stored &= handle.update(cx, |view, _, cx| view.save_for_closure(cx)).unwrap_or(true);
            }
        }
        stored
    }

    pub(super) fn save_for_closure(&mut self, cx: &mut Context<Self>) -> bool {
        self.save_now();
        if self.save_watch.failed() {
            self.schedule_save_retry(cx);
        }
        !self.save_watch.failed()
    }

    /// Stop also the hidden pages that never switch away when their owner closes.
    fn close_embedded_pages(&mut self, cx: &mut App) {
        self.close_extension_popup(cx);
        self.close_side_panel_page();
        self.close_easel_pages(cx);
        self.close_live_fetch();
        self.close_chat_pages(cx);
        // These pages have already received close. Detach before X11 destroys the parent.
        for (_, surface) in self.closing.drain() {
            surface.release();
        }
    }

    /// Settings or a small window kept the app running. Only close pages still here: a tab may
    /// have moved into a new window since the close request, taking its live page with it.
    fn close_remaining_pages(&mut self, cx: &mut App) {
        if !self.windows.closing {
            // An external destroy can bypass the normal close request.
            self.close_embedded_pages(cx);
            self.release_pages();
        }
        for (_, live) in self.pages.drain() {
            self.engine.close(live.page);
        }
        self.tabs_by_page.clear();
    }

    /// The first window saves the session and passes the responsibility to the next window.
    fn window_closing(&mut self, cx: &mut Context<Self>) {
        if std::mem::replace(&mut self.windows.closing, true) {
            return;
        }
        self.close_panels(cx);
        self.close_boost_editor_with_window(cx);
        self.close_command_bar(cx);
        self.dismiss_find_bar(cx);
        self.dispose_file_viewer(cx);
        self.close_peeks(cx);
        self.save_notes(cx);
        self.save_easels(cx);
        self.close_embedded_pages(cx);
        let this = cx.entity_id();
        let others = peers(this, cx);
        let last = cx
            .try_global::<Windows>()
            .is_none_or(|windows| windows.entries.iter().all(|entry| entry.view.entity_id() == this));
        if last {
            self.save_now();
            self.release_pages();
            return;
        }
        if !self.windows.additional {
            self.save_now();
        }
        for (_, live) in self.pages.drain() {
            live.surface.release();
            self.engine.close(live.page);
        }
        self.tabs_by_page.clear();
        if cx.has_global::<Windows>() {
            cx.global_mut::<Windows>().entries.retain(|entry| entry.view.entity_id() != this);
        }
        if !self.windows.additional
            && let Some(next) = others.first()
        {
            next.update(cx, |view, _, cx| {
                view.windows.additional = false;
                view.schedule_store(cx);
            })
            .ok();
        }
    }
}

#[cfg(test)]
mod request_tests {
    use std::{cell::RefCell, ffi::c_void};

    use super::*;
    use crate::engine::{PageCommand, PageDialogKind};

    #[derive(Default)]
    struct Recorder(RefCell<Vec<PageReply>>);

    impl PageEngine for Recorder {
        fn name(&self) -> &'static str {
            "test"
        }
        unsafe fn create_page(&self, _: *mut c_void, _: (i32, i32), _: &str, _: bool) -> Option<PageId> {
            None
        }
        fn load(&self, _: PageId, _: &str) {}
        fn command(&self, _: PageId, _: PageCommand) {}
        fn set_hidden(&self, _: PageId, _: bool) {}
        fn set_focus(&self, _: PageId, _: bool) {}
        fn set_bounds(&self, _: PageId, _: (i32, i32, i32, i32)) {}
        fn close(&self, _: PageId) {}
        fn quit(&self) {}
        fn answer_dialog(&self, dialog: u64, accepted: bool, text: Option<String>) {
            assert!(!accepted && text.is_none());
            self.0.borrow_mut().push(PageReply::Dialog(dialog));
        }
        fn answer_sign_in(&self, dialog: u64, credentials: Option<(String, String)>) {
            assert!(credentials.is_none());
            self.0.borrow_mut().push(PageReply::SignIn(dialog));
        }
        fn answer_permission(&self, prompt: u64, allowed: Option<bool>) {
            assert_eq!(allowed, None);
            self.0.borrow_mut().push(PageReply::Permission(prompt));
        }
        fn answer_display_media(&self, page: PageId, request: u64, source: Option<crate::engine::DisplaySource>) {
            assert!(source.is_none());
            self.0.borrow_mut().push(PageReply::DisplayMedia(page, request));
        }
    }

    fn dialog(kind: PageDialogKind) -> PageEvent {
        PageEvent::DialogRequested {
            page: 17,
            dialog: 3,
            kind,
            message: "test".into(),
            default_text: String::new(),
            origin: "https://example.test".into(),
        }
    }

    fn permission() -> PageEvent {
        PageEvent::PermissionRequested {
            page: 17,
            prompt: 5,
            origin: "https://example.test".into(),
            kinds: vec!["camera".into()],
        }
    }

    #[test]
    fn late_private_downloads_cannot_fall_back_to_a_public_window() {
        use crate::engine::DownloadState;
        crate::userscripts::note_private_page(51);
        assert!(!download_can_use_front(51, DownloadState::Canceled));
        assert!(!download_can_use_front(51, DownloadState::Complete));
        assert!(!download_can_use_front(0, DownloadState::Canceled));
        assert!(download_can_use_front(23, DownloadState::InProgress));
    }

    #[test]
    fn keys_security_and_sharing_follow_the_requesting_page_after_engine_mapping() {
        for event in [
            PageEvent::KeyOffered { page: 17, key_code: 8, characters: "c".into(), modifiers: 0, unhandled: true },
            PageEvent::SecurityChanged { page: 17, url: "https://example.test".into(), level: Some(3) },
            PageEvent::DisplayMediaRequested {
                page: 17,
                request: 8,
                origin: "https://example.test".into(),
                sources_json: "[]".into(),
            },
            PageEvent::TabShareChanged { page: 17, shared: Some(99) },
        ] {
            assert_eq!(event_page(&event.map_pages(|page| page + 100)), Some(117));
        }
    }

    #[test]
    fn page_dialogs_and_permissions_follow_the_asking_page() {
        let (target, receiver) = async_channel::unbounded();
        for event in [
            dialog(PageDialogKind::Prompt),
            dialog(PageDialogKind::SignIn),
            permission(),
            PageEvent::PermissionWithdrawn { page: 17, prompt: 5 },
            PageEvent::DialogClosed { page: 17, dialog: 3 },
        ] {
            assert_eq!(event_page(&event), Some(17));
            deliver_request(event.clone(), Some(&target), |_| panic!("a live owner must receive the event"));
            assert_eq!(receiver.try_recv(), Ok(event));
        }
    }

    #[test]
    fn missing_stale_and_closed_owners_dismiss_without_consent() {
        let recorder = Recorder::default();
        let (sender, receiver) = async_channel::unbounded();
        drop(receiver);
        deliver_request(dialog(PageDialogKind::BeforeUnload), None, |reply| reply.dismiss(&recorder));
        deliver_request(dialog(PageDialogKind::SignIn), Some(&sender), |reply| reply.dismiss(&recorder));
        assert!(dismiss_stale(&permission(), &recorder, |page| page == 23));
        assert!(!dismiss_stale(&permission(), &recorder, |page| page == 17));
        dismiss_stale(&PageEvent::PermissionWithdrawn { page: 17, prompt: 5 }, &recorder, |_| false);
        assert_eq!(*recorder.0.borrow(), [PageReply::Dialog(3), PageReply::SignIn(3), PageReply::Permission(5)]);
    }

    #[test]
    fn lost_display_requests_never_open_a_picker_in_another_window() {
        let recorder = Recorder::default();
        let request = |request| PageEvent::DisplayMediaRequested {
            page: 17,
            request,
            origin: "https://example.test".into(),
            sources_json: "[]".into(),
        };
        assert!(!dismiss_stale(&request(22), &recorder, |page| page == 17));
        assert!(dismiss_stale(&request(23), &recorder, |page| page == 19));
        deliver_request(request(24), None, |reply| reply.dismiss(&recorder));
        assert_eq!(*recorder.0.borrow(), [PageReply::DisplayMedia(17, 23), PageReply::DisplayMedia(17, 24)]);
    }

    #[test]
    fn a_withdrawal_finishes_silently_and_a_closed_page_dismisses_once() {
        let recorder = Rc::new(Recorder::default());
        let engine: Rc<dyn PageEngine> = recorder.clone();
        let mut permissions = crate::ui::permission_prompt::Permissions::default();
        permissions.event(&permission(), &engine, None);
        permissions.event(&PageEvent::PermissionWithdrawn { page: 17, prompt: 5 }, &engine, None);
        permissions.event(&PageEvent::Closed(17), &engine, None);
        assert!(recorder.0.borrow().is_empty());

        permissions.event(&permission(), &engine, None);
        permissions.event(&permission(), &engine, None);
        permissions.event(&PageEvent::PermissionWithdrawn { page: 23, prompt: 5 }, &engine, None);
        permissions.event(&PageEvent::Closed(17), &engine, None);
        drop(permissions);
        assert_eq!(*recorder.0.borrow(), [PageReply::Permission(5)]);
    }

    #[test]
    fn withdrawing_a_dialog_never_answers_it_or_closes_another_pages_question() {
        let recorder = Rc::new(Recorder::default());
        let pending =
            |page| PageDialog { page, dialog: 3, engine: recorder.clone(), reply: Some(PageReply::SignIn(3)) };
        let mut questions = vec![pending(17), pending(19)];
        questions.retain_mut(|dialog| dialog.keep(&PageEvent::DialogClosed { page: 17, dialog: 4 }));
        assert_eq!(questions.len(), 2);
        questions.retain_mut(|dialog| dialog.keep(&PageEvent::DialogClosed { page: 17, dialog: 3 }));
        assert_eq!(questions.len(), 1);
        assert!(recorder.0.borrow().is_empty());
        questions.retain_mut(|dialog| dialog.keep(&PageEvent::Closed(19)));
        assert!(questions.is_empty());
        assert_eq!(*recorder.0.borrow(), [PageReply::SignIn(3)]);
    }

    #[test]
    fn closing_an_owner_drains_pending_requests_once() {
        let recorder = Rc::new(Recorder::default());
        let (sender, receiver) = async_channel::unbounded();
        let events = WindowEvents::new(receiver, recorder.clone());
        sender.try_send(permission()).unwrap();
        sender.try_send(dialog(PageDialogKind::Confirm)).unwrap();
        drop(events);
        assert_eq!(*recorder.0.borrow(), [PageReply::Permission(5), PageReply::Dialog(3)]);
        assert!(sender.is_closed());
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clear_archive_allows_one_prompt_until_the_request_finishes_or_is_cancelled() {
        let mut pending = std::rc::Weak::new();
        let prompt = claim_archive_prompt(&mut pending).unwrap();
        assert!(claim_archive_prompt(&mut pending).is_none());
        drop(prompt);
        assert!(claim_archive_prompt(&mut pending).is_some());
    }

    #[test]
    fn private_opens_stay_with_the_owner_even_when_another_window_is_in_front() {
        let source = SmallWindowSource::Incognito(10.into());
        let owner = PanelOwner::small_window(&source, "Default", || Some(20.into())).browser;
        let (sender, receiver) = async_channel::unbounded();
        let (other, unrelated) = async_channel::unbounded();
        let targets = [(20.into(), &other), (10.into(), &sender)];
        let url = "https://test.invalid/";
        for event in [
            PageEvent::OpenRequested { opener: 3, url: url.into(), foreground: false },
            PageEvent::Opened { opener: 3, page: 7, url: url.into(), foreground: true },
        ] {
            deliver_private_open(event.clone(), owner, targets.into_iter(), |_| panic!("live owner"));
            assert_eq!(receiver.try_recv().unwrap(), event);
            assert!(unrelated.is_empty());
        }
    }

    #[test]
    fn lost_private_open_closes_the_child_and_never_redirects_the_address() {
        let (sender, receiver) = async_channel::unbounded();
        let (other, unrelated) = async_channel::unbounded();
        drop(receiver);
        for owner in [None, Some(10.into()), Some(30.into())] {
            let targets = [(20.into(), &other), (10.into(), &sender)];
            let mut closed = Vec::new();
            for event in [
                PageEvent::OpenRequested { opener: 3, url: String::new(), foreground: false },
                PageEvent::Opened { opener: 3, page: 7, url: String::new(), foreground: true },
            ] {
                deliver_private_open(event, owner, targets.into_iter(), |page| closed.push(page));
            }
            assert_eq!(closed, [7]);
            assert!(unrelated.is_empty());
        }
    }

    #[test]
    fn small_window_links_require_the_live_source_page_and_a_browser() {
        let owner = PanelOwner::small_window(&SmallWindowSource::Detached, "Default", || Some(10u64.into()));
        let page: PageId = 3;
        let target = |current| owner.link_browser(|| current == Some(page));
        assert_eq!(target(Some(page)), Some(10u64.into()));
        assert_eq!(target(Some(4)), None); // Replaced during a profile change.
        assert_eq!(target(None), None); // Closed before the engine acknowledged it.
        assert_eq!(owner.browser, Some(10u64.into())); // Late downloads keep their destination.

        let standalone = PanelOwner::small_window(&SmallWindowSource::Detached, "Default", || None);
        assert_eq!(standalone.link_browser(|| true), None);
    }

    #[test]
    fn small_window_links_cannot_attach_a_child_to_another_profile_or_privacy_mode() {
        let source = SmallWindowSource::Browser {
            owner: 10.into(),
            storage: None,
            space_id: "work".into(),
            profile: "Profile 1".into(),
        };
        let owner = PanelOwner::small_window(&source, "Profile 1", || Some(20.into()));
        assert_eq!(owner.browser, Some(10.into()));
        assert!(owner.accepts_link(false, false, Some("Profile 1")));
        assert!(!owner.accepts_link(false, false, None));
        assert!(!owner.accepts_link(false, false, Some("Profile 2")));
        assert!(!owner.accepts_link(false, true, Some("Profile 1")));
        let default = PanelOwner::small_window(&source, crate::profiles::WINDOW_PROFILE, || None);
        assert!(default.accepts_link(false, false, None));
        assert!(!default.accepts_link(false, true, None));
        let private = PanelOwner::small_window(&SmallWindowSource::Incognito(10.into()), "Default", || None);
        assert!(private.accepts_link(true, true, None));
        assert!(!private.accepts_link(true, false, None));
    }

    #[test]
    fn launcher_selection_follows_the_shown_tab_and_space() {
        let mut session = Session::new(None);
        let first = session.open_page_tab("https://first.test/", true);
        let before = LauncherTarget::selection(&session);
        session.open_page_tab("https://second.test/", true);
        assert_ne!(LauncherTarget::selection(&session), before);
        session.select_tab(&first);
        assert_eq!(LauncherTarget::selection(&session), before);
        session.create_space("Other", None, None).unwrap();
        assert_ne!(LauncherTarget::selection(&session), before);
    }

    #[test]
    fn small_window_open_in_requires_its_original_owner() {
        let neighbor = || Some(20.into());
        for source in [
            SmallWindowSource::Incognito(10.into()),
            SmallWindowSource::Browser {
                owner: 10.into(),
                storage: None,
                space_id: "work".into(),
                profile: "Profile 1".into(),
            },
        ] {
            assert_eq!(small_window_destination(&source, Some, neighbor), Some(10.into()));
            assert_eq!(small_window_destination(&source, |_| None, neighbor), None);
        }
        assert_eq!(small_window_destination(&SmallWindowSource::Detached, Some, neighbor), Some(20.into()));
    }

    #[test]
    fn small_window_downloads_keep_each_pages_profile_and_private_owner() {
        let first = SmallWindowSource::Browser {
            owner: 10.into(),
            storage: None,
            space_id: "work".into(),
            profile: "Profile 1".into(),
        };
        let other = || Some(20.into());
        let original = PanelOwner::small_window(&first, "Profile 1", other);
        let moved = PanelOwner::small_window(&first, "Profile 2", other);
        assert_eq!(original.browser, Some(10.into()));
        assert_eq!(moved.browser, original.browser);
        assert_eq!(original.profile, "Profile 1");
        assert_eq!(moved.profile, "Profile 2");
        assert!(moved.card.is_none());
        let private = SmallWindowSource::Incognito(30.into());
        assert_eq!(PanelOwner::small_window(&private, "Default", other).browser, Some(30.into()));
        assert!(PanelOwner::small_window(&SmallWindowSource::SignIn, "Default", || None).browser.is_none());
    }

    #[test]
    fn settings_follow_the_requested_store_even_when_a_space_overrides_its_window() {
        let mut session = Session::for_profile("Profile 2", None);
        let work = session.selected_space().id.clone();
        let other = session.create_space("Other", None, None).unwrap();
        assert_eq!(settings_space(&session, "Profile 2").as_deref(), Some(other.as_str()));
        assert!(session.set_space_profile(&other, DEFAULT_PROFILE_ID));
        assert_eq!(settings_space(&session, DEFAULT_PROFILE_ID), Some(other.clone()));
        assert_eq!(settings_space(&session, "Profile 2"), Some(work.clone()));
        assert_eq!(settings_space(&session, "Profile 3"), None);
        assert_eq!(session.selected_space().id, other);
        session.select_space(&work);
        let id = session.open_tab("openarc://settings/clearBrowserData");
        assert_eq!(session.tab_profile(session.tab(&id).unwrap()).as_deref(), Some("Profile 2"));
        assert!(session.set_space_profile(&work, "Profile 3"));
        assert_eq!(settings_space(&session, "Profile 2"), None);
    }

    #[test]
    fn settings_use_a_blank_window_only_when_the_owners_spaces_all_use_other_stores() {
        let url = "openarc://settings/clearBrowserData";
        for (directory, other) in [("Profile 2", DEFAULT_PROFILE_ID), (DEFAULT_PROFILE_ID, "Profile 2")] {
            let mut owner = Session::for_profile(directory, None);
            let first = owner.selected_space().id.clone();
            let second = owner.create_space("Other", None, None).unwrap();
            assert!(owner.set_space_profile(&second, other));
            assert!(blank_settings(&owner, directory, url).is_err());
            assert!(owner.set_space_profile(&first, "Profile 3"));
            let original = owner.open_tab("https://example.test/");
            let restored = Session::for_profile(directory, Some(owner.snapshot()));
            for source in [&owner, &restored] {
                assert!(blank_settings(source, "Profile 4", url).is_err());
                let (blank, opening) = blank_settings(source, directory, url).unwrap();
                assert!(opening.blank && !opening.incognito);
                let tab = blank.shown_tab().unwrap();
                assert_eq!(opening.tab.as_deref(), Some(tab.id()));
                assert_eq!(tab.url(), url);
                assert_eq!(blank.tab_profile(tab).as_deref().unwrap_or(DEFAULT_PROFILE_ID), directory);
                assert_eq!(source.tabs().len(), 1);
                assert!(source.tab(&original).is_some());
                assert_eq!(settings_space(source, directory), None);
            }
        }
    }

    #[test]
    fn handoff_needs_the_destination_tab_and_both_profile_identities() {
        let mut work = Session::for_profile("Profile 1", None);
        let id = work.open_tab("https://example.test/");
        let target = HandoffTarget::new(&work, &id).unwrap();
        assert_eq!(target.profile.as_deref(), Some("Profile 1"));
        let peer = Session::for_profile("Profile 1", Some(work.snapshot()));
        assert_eq!(HandoffTarget::new(&peer, &id).as_ref(), Some(&target));
        let another = work.open_tab("https://example.test/");
        assert_ne!(HandoffTarget::new(&work, &another).as_ref(), Some(&target));
        let space = work.selected_space().id.clone();
        assert!(work.set_space_profile(&space, DEFAULT_PROFILE_ID));
        let changed = HandoffTarget::new(&work, &id).unwrap();
        assert_eq!(changed.profile, None);
        assert_ne!(changed, target);
        let primary = Session::new(Some(work.snapshot()));
        assert_ne!(HandoffTarget::new(&primary, &id).as_ref(), Some(&changed));
    }

    #[test]
    fn x11_drop_plan_respects_profiles_crashes_and_opening_hooks() {
        let mut source = Session::for_profile(DEFAULT_PROFILE_ID, None);
        let url = "https://example.test/";
        let tab = source.open_tab(url);
        let carried = vec![(tab.clone(), url.to_owned(), true)];
        let blank = Session::for_profile(DEFAULT_PROFILE_ID, None);

        // Same profile + live page: direct handoff.
        let (next, moving) = plan_x11_drop(&blank, &source, &carried, true, |_| true).unwrap();
        let (src, dst) = moving.expect("same-profile live tab moves directly");
        assert_eq!(src, tab);
        assert_eq!(next.shown_tab().map(|tab| tab.id()), Some(dst.as_str()));

        // Crashed or unloaded page: still opens in destination without moving a dead page.
        let (next, moving) = plan_x11_drop(&blank, &source, &carried, true, |_| false).unwrap();
        assert!(moving.is_none());
        assert_eq!(next.tabs().len(), 1);

        // Space-override profile dragged to a Blank Window: succeeds without cross-profile live reuse.
        let space = source.selected_space().id.clone();
        assert!(source.set_space_profile(&space, "Profile 1"));
        let (next, moving) = plan_x11_drop(&blank, &source, &carried, true, |_| true).unwrap();
        assert!(moving.is_none());
        assert_eq!(next.tabs().len(), 1);
        assert_eq!(next.tab_profile(&next.tabs()[0]), None);

        // Different window profile: rejected.
        let other_window = Session::for_profile("Profile 1", None);
        assert!(plan_x11_drop(&other_window, &source, &carried, true, |_| true).is_none());

        // Restore matching Space profile and check opening hook cancel vs redirect.
        assert!(source.set_space_profile(&space, DEFAULT_PROFILE_ID));
        struct ResetHook;
        impl Drop for ResetHook {
            fn drop(&mut self) {
                crate::session::set_tab_opening_hook(None);
            }
        }
        let _reset = ResetHook;
        crate::session::set_tab_opening_hook(Some(Box::new(|_| crate::session::TabOpening::Cancel)));
        assert!(plan_x11_drop(&blank, &source, &carried, true, |_| true).is_none());

        crate::session::set_tab_opening_hook(Some(Box::new(|_| {
            crate::session::TabOpening::Redirect("https://redirected.test/".to_owned())
        })));
        let (next, moving) = plan_x11_drop(&blank, &source, &carried, true, |_| true).unwrap();
        assert!(moving.is_none());
        assert_eq!(next.shown_tab().map(|tab| tab.url()), Some("https://redirected.test/"));
    }

    #[test]
    fn switching_interfaces_prefers_the_profile_even_when_its_index_is_zero() {
        let legacy = || 1.;
        assert_eq!(initial_space_index(None, 2, legacy), Some(1));
        assert_eq!(initial_space_index(Some("0"), 2, legacy), Some(0));
        assert_eq!(initial_space_index(Some("1"), 2, || 0.), Some(1));
        // Match BrowserSQLiteSessionStore when Spaces were deleted or the preference is invalid.
        assert_eq!(initial_space_index(Some("12"), 3, legacy), Some(2));
        assert_eq!(initial_space_index(Some("-1"), 2, legacy), Some(0));
        assert_eq!(initial_space_index(Some("bad"), 2, legacy), Some(0));
        assert_eq!(initial_space_index(Some("0"), 0, legacy), None);
    }

    fn rect(x: f32, y: f32, width: f32, height: f32) -> Bounds<Pixels> {
        Bounds { origin: point(px(x), px(y)), size: size(px(width), px(height)) }
    }

    #[test]
    fn a_new_window_steps_down_and_right_past_the_screen_edges() {
        let visible = Some(rect(0., 30., 2560., 1410.));
        assert_eq!(cascaded(rect(80., 60., 1280., 820.), visible), rect(108., 88., 1280., 820.));
        // Nothing pulls it back from the right or the bottom.
        assert_eq!(cascaded(rect(2000., 1000., 1280., 820.), visible), rect(2028., 1028., 1280., 820.));
        // Its top stays under the menu bar; a window taller than the area keeps its bottom at the area's.
        assert_eq!(cascaded(rect(80., -100., 1280., 820.), visible), rect(108., 30., 1280., 820.));
        assert_eq!(cascaded(rect(80., -100., 1280., 1500.), visible), rect(108., -60., 1280., 1500.));
    }

    #[test]
    fn native_caption_fits_above_the_first_and_dropped_windows() {
        for (x, y) in [(0., 0.), (-800., 52.)] {
            let area = work_area_for_caption(rect(x, y, 800., 552.), px(31.));
            let expected = rect(x + 1., y + 31., 798., 520.);
            let requested = size(px(1360.), px(860.));
            assert_eq!(centered_in(area, requested), expected);
            assert_eq!(dropped_frame(point(px(x), px(y)), requested, area), expected);
        }
    }

    #[test]
    fn first_window_fits_small_work_areas() {
        let requested = size(px(1360.), px(860.));
        for visible in [rect(0., 0., 800., 552.), rect(-1280., 24., 1280., 720.)] {
            assert_eq!(centered_in(visible, requested), visible);
        }
        assert_eq!(centered_in(rect(0., 40., 1600., 720.), requested), rect(120., 40., 1360., 720.));
    }

    #[test]
    fn a_centered_window_sits_a_quarter_of_the_free_height_down() {
        let visible = rect(0., 30., 2560., 1410.);
        assert_eq!(centered_in(visible, size(px(1120.), px(760.))), rect(720., 193., 1120., 760.));
        assert_eq!(centered_in(visible, size(px(1360.), px(860.))), rect(600., 168., 1360., 860.));
        assert_eq!(centered_in(visible, size(px(1121.), px(761.))), rect(719., 193., 1121., 761.));
    }

    #[test]
    fn a_new_window_comes_from_the_window_the_mac_app_picks() {
        let window = |incognito: bool, key: u64| Candidate { incognito, key };
        // A profile window, an incognito window with the keys, a second profile window that had them before.
        let windows = [window(false, 0), window(true, 3), window(false, 2)];
        assert_eq!(source_index(&windows, Some(Some(1)), true), Some(2));
        assert_eq!(source_index(&windows, Some(Some(1)), false), Some(1));
        assert_eq!(source_index(&windows, Some(Some(0)), true), Some(0));
        // Settings has the keys: the browser window that had them last is in front.
        assert_eq!(source_index(&windows, Some(None), false), Some(1));
        // In the background: the profile window that had the keys last, or the first profile window.
        assert_eq!(source_index(&windows, None, true), Some(2));
        assert_eq!(source_index(&windows, None, false), Some(0));
    }

    #[test]
    fn import_stays_with_the_original_window_until_it_closes() {
        let home = (1, false, "Default");
        let work = (2, false, "Profile 1");
        let private = (3, true, "Default");
        let reopened = (4, false, "Profile 1");
        assert_eq!(dialog_owner(2, [work, home].into_iter()), Some("Profile 1"));
        assert_eq!(dialog_owner(2, [home, work].into_iter()), Some("Profile 1"));
        assert_eq!(dialog_owner(2, [home, reopened].into_iter()), None);
        assert_eq!(dialog_owner(2, [].into_iter()), None);
        assert_eq!(dialog_owner(3, [private, home].into_iter()), None);
    }

    #[test]
    fn without_a_profile_window_the_first_one_opens_again() {
        let windows = [Candidate { incognito: true, key: 4 }];
        assert_eq!(source_index(&windows, Some(Some(0)), true), None);
        assert_eq!(source_index(&windows, None, true), None);
        assert_eq!(source_index(&[], None, true), None);
        // An incognito window still comes from the incognito one in front.
        assert_eq!(source_index(&windows, Some(Some(0)), false), Some(0));
    }

    #[test]
    fn the_mac_apps_record_reads() {
        let json = r#"[{"profileID":"Default","frame":"{{40.5, 60}, {900, 700}}","spaceID":"S"}]"#;
        let records = records_from_json(json.as_bytes());
        assert_eq!(records[0].space_id.as_deref(), Some("S"));
        assert_eq!(records[0].selected_tab_sync_id, None);
        assert_eq!(records_from_json(&records_json(&records)), records);
    }
}
