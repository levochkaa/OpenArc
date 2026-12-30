//! The small window: one page in a window of its own, with its address in a pill and Open in at the trailing end of
//! its bar, as the AppKit interface's standalone `BrowserPeekPanel`. It sits in the screen's top right corner;
//! Open in (⌘O) takes its page into the front browser window as a tab, and closing it closes the page.

use super::panel_actions::{self, Panel as _};
use std::rc::Rc;

use gpui::{
    App, AppContext as _, Bounds, Context, Entity, FocusHandle, Focusable, InteractiveElement as _, KeyBinding, Pixels,
    Role, SharedString, Subscription, Task, TitlebarOptions, Window, WindowBounds, WindowHandle, WindowOptions,
    actions, div, point, prelude::*, px, rgba, size, svg,
};

use crate::ui::settings::ts;
use crate::ui::window::windows::LauncherAction;
use crate::{
    engine::{PageEngine, PageEvent, PageId},
    platform::PageSurface,
    ui::command_bar::{self, CommandBar, CommandBarEvent, CommandBarMode, OpenKind, Suggestion},
    ui::{
        chrome_button::{ButtonStyle, PressEffect, chrome_button},
        find_bar::{self, FindBar, FindEvent},
        page_link,
        settings::{prefs, t, tf},
        small_window_source::SmallWindowSource,
        symbols::{Weight, symbol},
        text_input::{TextInput, TextInputEvent},
        theme::{self, Theme},
        window::{BrowserWindow, CloseTab, CloseWindow, CopyUrl, CopyUrlAsMarkdown, FindInPage, NewTab, OpenLocation},
        window_controls,
        zoom::{self, ZoomNote},
    },
};

actions!(
    openarc,
    [
        NewSmallWindow,
        /// The Dock's Show Small Windows.
        ShowSmallWindows,
        /// The Dock's Close Small Windows.
        CloseSmallWindows,
        OpenSmallWindowInTab,
        CancelSmallWindowAddress,
        SpacePickerUp,
        SpacePickerDown,
        /// ⇧⌘O: Open in's Space picker.
        ShowSmallWindowSpaces
    ]
);

const KEY_CONTEXT: &str = "SmallWindow";
const SPACE_PICKER_CONTEXT: &str = "SmallWindowSpacePicker";
/// The Space picker Open in's chevron shows: 4 pt inside the window's top right corner, its search field over a row
/// per Space.
const PICKER_WIDTH: Pixels = px(244.);
const PICKER_FIELD_HEIGHT: Pixels = px(48.);
const PICKER_ROW_HEIGHT: Pixels = px(46.);
const PICKER_INSET: Pixels = px(4.);
const PICKER_RADIUS: Pixels = px(12.);

/// Leave both window insets clear. Scroll only whole rows below the fixed search field.
fn picker_height(matches: usize, window_height: Pixels) -> Pixels {
    let chrome = PICKER_FIELD_HEIGHT + PICKER_INSET;
    let room = (window_height - PICKER_INSET * 2. - chrome).max(px(0.));
    let visible = (room / PICKER_ROW_HEIGHT).floor() as usize;
    chrome + PICKER_ROW_HEIGHT * matches.min(visible) as f32
}

/// Open in's chevron: the part of the button past its divider.
const OPEN_IN_CHEVRON_WIDTH: Pixels = px(28.);
/// The bar over the page.
const BAR_HEIGHT: Pixels = px(48.);
const WINDOW_CONTROLS_LEADING: Pixels = px(13.);
/// Only macOS places the three window controls to the left of the address.
/// With a native title bar, match the trailing margin of the Space menu.
const PILL_X: Pixels = if cfg!(target_os = "macos") { px(83.) } else { OPEN_IN_TRAILING };
const PILL_TOP: Pixels = px(9.);
const PILL_HEIGHT: Pixels = px(31.);
/// The pill's buttons, square.
const PILL_BUTTON: Pixels = px(28.);
/// Open in: its height, how far below the window's top and from its trailing edge.
const OPEN_IN_HEIGHT: Pixels = px(29.);
const OPEN_IN_TOP: Pixels = px(10.);
const OPEN_IN_TRAILING: Pixels = px(8.);
const PILL_GAP: Pixels = px(9.);
const PILL_TRAILING: Pixels = px(4. + (28. + 2.) * 3.);

struct BarLayout {
    open_gap: Pixels,
    open_limit: Pixels,
    address_leading: Pixels,
}

impl BarLayout {
    fn new(width: Pixels, profile: bool) -> Self {
        let open_gap = if profile { px(6.) } else { PILL_GAP };
        let profile_width = if profile { PILL_GAP + PILL_BUTTON } else { px(0.) };
        let available = width - PILL_X - profile_width - open_gap - OPEN_IN_TRAILING;
        // Keep the address editable between the magnifier and the three actions. Let long Space
        // names use at most 45% of the row, even on a wide window.
        let minimum_pill = px(32.) + px(92.) + PILL_TRAILING;
        let open_limit = (available - minimum_pill).min((available * 0.45).floor()).min(px(320.)).max(px(0.));
        let address_leading = (available - open_limit - PILL_TRAILING - px(92.)).clamp(px(32.), PILL_TRAILING);
        Self { open_gap, open_limit, address_leading }
    }
}

/// The window's share of the screen's visible area (1185 x 832 pt on a 1728 x 1084 pt one), and its distance from
/// the area's top right corner.
const SCREEN_FRACTION: (f32, f32) = (1185. / 1728., 832. / 1084.);
const SCREEN_MARGIN: f32 = 20.;
const MIN_SIZE: (f32, f32) = (480., 360.);
/// How often unused small windows are looked for, the setting of how long one stays open (seconds, 0 for ever),
/// shared with the Mac app, and its default.
const SWEEP_INTERVAL: std::time::Duration = std::time::Duration::from_secs(60);
const LIFETIME_KEY: &str = prefs::key::SMALL_WINDOW_LIFETIME;
const DEFAULT_LIFETIME: std::time::Duration = std::time::Duration::from_secs(12 * 60 * 60);

/// Whether a small window last in front `unused` ago has outlived `lifetime` seconds; 0 keeps it open.
fn unused_too_long(unused: std::time::Duration, lifetime: f64) -> bool {
    lifetime > 0. && unused.as_secs_f64() >= lifetime
}

pub(super) fn page_bindings(primary: &str) -> Vec<KeyBinding> {
    vec![
        KeyBinding::new(crate::ui::keys(format!("{primary}-o")), OpenSmallWindowInTab, Some(KEY_CONTEXT)),
        KeyBinding::new(crate::ui::keys(format!("{primary}-shift-o")), ShowSmallWindowSpaces, Some(KEY_CONTEXT)),
    ]
}

pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    let mut keys = page_bindings(primary);
    keys.extend([
        KeyBinding::new(crate::ui::keys(format!("{primary}-alt-n")), NewSmallWindow, None),
        KeyBinding::new("escape", CancelSmallWindowAddress, Some(KEY_CONTEXT)),
        KeyBinding::new("up", SpacePickerUp, Some(SPACE_PICKER_CONTEXT)),
        KeyBinding::new("down", SpacePickerDown, Some(SPACE_PICKER_CONTEXT)),
    ]);
    keys
}

/// Where a small window opens on a screen's visible area: its share of it, kept between 820 x 640 pt and the area
/// less 80 pt, in the top right corner.
fn frame_in(visible: Bounds<Pixels>, caption: f32) -> Bounds<Pixels> {
    let (area_width, area_height) = (f32::from(visible.size.width), f32::from(visible.size.height));
    let width = (area_width * SCREEN_FRACTION.0).round().max(820.).min(area_width - 80.);
    let height = (area_height * SCREEN_FRACTION.1).round().max(640.).min(area_height - 80.);
    Bounds {
        origin: point(
            visible.origin.x + px((area_width - SCREEN_MARGIN - width).round()),
            visible.origin.y + px(SCREEN_MARGIN + caption),
        ),
        size: size(px(width), px(height - caption)),
    }
}

/// The visible area of the display the app's front window is on, as AppKit takes the browser window's screen; the
/// main display without one.
fn visible_area(cx: &mut App) -> (Bounds<Pixels>, Option<gpui::DisplayId>) {
    let display = crate::ui::front_display(cx);
    let visible = display
        .as_ref()
        .map(|display| display.visible_bounds())
        .unwrap_or_else(|| Bounds::new(point(px(0.), px(0.)), size(px(1280.), px(800.))));
    (visible, display.map(|display| display.id()))
}

/// The launcher's width, and its distance from the visible area's top right corner.
const LAUNCHER_WIDTH: Pixels = px(490.);
const LAUNCHER_MARGIN: Pixels = px(20.);

#[derive(Debug, PartialEq)]
enum LauncherChoice<'a> {
    Page(&'a str),
    Plugin(&'a str, &'a str),
    Browser(LauncherAction),
}

/// The browser window draws a note or an Easel over an empty page. A small window has no such editor.
fn launcher_page(url: &str) -> LauncherChoice<'_> {
    if let Some(note) = crate::notes::note_id(url) {
        LauncherChoice::Browser(LauncherAction::Note(note))
    } else if let Some(easel) = crate::easels::easel_id(url) {
        LauncherChoice::Browser(LauncherAction::Easel(easel))
    } else {
        LauncherChoice::Page(url)
    }
}

fn launcher_choice(row: &Suggestion) -> Option<LauncherChoice<'_>> {
    Some(match row {
        Suggestion::Open { url, .. } | Suggestion::SwitchToTab { url, .. } => launcher_page(url),
        Suggestion::Command { plugin, command, .. } if plugin.is_empty() => {
            LauncherChoice::Browser(LauncherAction::Command(command.clone()))
        }
        Suggestion::Command { plugin, command, .. } => LauncherChoice::Plugin(plugin, command),
        Suggestion::Note { note, .. } => LauncherChoice::Browser(LauncherAction::Note(note.clone())),
        Suggestion::Ask { .. } | Suggestion::Named { .. } => return None,
    })
}

/// File ▸ New Small Window: a command bar at the screen's top right corner, above every window, asks where to go
/// first, as the AppKit interface's `BrowserLittleWindowLauncher`; what it opens goes to a small window. Escape or a
/// click elsewhere closes it.
pub fn launch(cx: &mut App) {
    let source = crate::ui::window::windows::front_small_window_source(cx);
    let (visible, display_id) = visible_area(cx);
    let bar_height = crate::ui::command_bar::panel_height(0, false);
    let origin = point(visible.right() - LAUNCHER_MARGIN - LAUNCHER_WIDTH, visible.top() + LAUNCHER_MARGIN);
    let options = WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::Windowed(Bounds::new(origin, size(LAUNCHER_WIDTH, bar_height)))),
        titlebar: None,
        kind: crate::ui::floating_kind(),
        focus: true,
        show: true,
        is_movable: false,
        is_resizable: false,
        is_minimizable: false,
        window_background: if cfg!(target_os = "linux") {
            gpui::WindowBackgroundAppearance::Transparent
        } else {
            gpui::WindowBackgroundAppearance::Opaque
        },
        app_id: Some(crate::ui::APP_ID.into()),
        ..WindowOptions::default()
    };
    let opened = cx.open_window_sync(options, |popup, cx| {
        let theme = Theme::for_window(popup);
        let bar = cx.new(|cx| {
            let mut bar = CommandBar::new(CommandBarMode::NewTab, String::new(), theme, cx);
            bar.history = match &source {
                SmallWindowSource::Browser { profile, .. } => Some(profile.clone()),
                SmallWindowSource::Detached => Some(prefs::active_profile()),
                SmallWindowSource::Incognito(_) | SmallWindowSource::SignIn => None,
            }
            .and_then(crate::ui::favicons::CommandHistory::open);
            bar.width = LAUNCHER_WIDTH;
            bar.in_popup = true;
            bar.shows_close_button = true;
            bar
        });
        crate::platform::focus_popup_field(popup, &bar.focus_handle(cx), cx);
        // The panel takes the keyboard without bringing the app forward.
        #[cfg(target_os = "macos")]
        if let Some(view) = crate::platform::native_view(popup) {
            // SAFETY: the launcher's own live window, on the main thread.
            unsafe { openarc_native::pip::make_key_window(view) };
        }
        let handle = popup.window_handle();
        let mut target = None;
        cx.subscribe(&bar, move |bar, event: &CommandBarEvent, cx| {
            let close = |cx: &mut App| {
                handle.update(cx, |_, popup, _| popup.remove_window()).ok();
            };
            match event {
                CommandBarEvent::QueryChanged(query) => {
                    let (suggestions, owner) =
                        bar.read(cx).site_rows(query).map(|rows| (rows, None)).unwrap_or_else(|| {
                            crate::ui::window::windows::front_suggestions(query, bar.read(cx), &source, cx)
                        });
                    target = owner;
                    let height = bar.update(cx, |bar, cx| {
                        bar.set_suggestions(suggestions, cx);
                        bar.height()
                    });
                    handle
                        .update(cx, |_, popup, _| crate::platform::fit_popup(popup, size(LAUNCHER_WIDTH, height)))
                        .ok();
                }
                CommandBarEvent::Confirmed(suggestion) | CommandBarEvent::ConfirmedWithInstantLinks(suggestion) => {
                    close(cx);
                    match launcher_choice(suggestion) {
                        Some(LauncherChoice::Page(url)) => {
                            let source = source.clone();
                            let url = url.to_owned();
                            cx.defer(move |cx| {
                                open_from(Some(url), source, cx);
                            });
                        }
                        Some(LauncherChoice::Plugin(plugin, command)) => {
                            crate::plugins::run_from_window(plugin, command, None, cx);
                        }
                        Some(LauncherChoice::Browser(action)) => {
                            if let Some(owner) = target.take() {
                                cx.defer(move |cx| owner.perform(action, cx));
                            }
                        }
                        None => {}
                    }
                }
                CommandBarEvent::OpenAnswer(url) => {
                    let url = url.clone().or_else(|| {
                        let query = bar.read(cx).query(cx);
                        openarc_core::web::navigation::resolve_navigation(query, prefs::search_engine())
                            .map(|resolved| resolved.resolved_url)
                    });
                    close(cx);
                    if let Some(url) = url {
                        let source = source.clone();
                        cx.defer(move |cx| {
                            open_from(Some(url), source, cx);
                        });
                    }
                }
                CommandBarEvent::RemovedSuggestion(suggestion) => {
                    if let Some(history) = &bar.read(cx).history
                        && let Suggestion::Open { url, .. } = suggestion
                    {
                        history.remove(url);
                    }
                    let height = bar.read(cx).height();
                    handle
                        .update(cx, |_, popup, _| crate::platform::fit_popup(popup, size(LAUNCHER_WIDTH, height)))
                        .ok();
                }
                CommandBarEvent::Dismissed => close(cx),
            }
        })
        .detach();
        // Read the source window after its key action has returned and size the launcher to the initial rows.
        let initial = bar.downgrade();
        cx.defer(move |cx| {
            if let Some(bar) = initial.upgrade()
                && bar.read(cx).field(cx).is_empty()
                && !bar.read(cx).searching_site()
            {
                bar.update(cx, |_, cx| cx.emit(CommandBarEvent::QueryChanged(String::new())));
            }
        });
        // A click elsewhere closes it, once it has been the active window.
        bar.update(cx, |_, cx| {
            let was_active = std::cell::Cell::new(false);
            cx.observe_window_activation(popup, move |_, popup, cx| {
                if popup.is_window_active() {
                    was_active.set(true);
                } else if was_active.get() {
                    cx.emit(CommandBarEvent::Dismissed);
                }
            })
            .detach();
        });
        bar
    });
    if let Err(error) = opened {
        log::error!("cannot open the small window's launcher: {error:#}");
    }
}

/// The small windows open now.
pub fn handles(cx: &App) -> Vec<WindowHandle<SmallWindow>> {
    cx.windows().into_iter().filter_map(|window| window.downcast::<SmallWindow>()).collect()
}

/// Show Small Windows (the Dock's menu, the jump list, the desktop file): every small window comes forward.
pub fn show_all(cx: &mut App) {
    for handle in handles(cx) {
        handle.update(cx, |_, window, _| window.activate_window()).ok();
    }
}

/// Close Small Windows: every small window closes, with its page.
pub fn close_all(cx: &mut App) {
    for handle in handles(cx) {
        // Removing the GPUI window skips the platform's close callback. Archive the page once, just as
        // when closing its window individually. Sign-in, private and handed-over pages stay out.
        handle
            .update(cx, |view, window, cx| {
                view.finish_close(cx);
                window.remove_window();
            })
            .ok();
    }
}

/// Opens a small window on `url`, or on an empty page with its address field taking the keyboard.
pub fn open(url: Option<String>, cx: &mut App) -> Option<WindowHandle<SmallWindow>> {
    open_from(url, crate::ui::window::windows::front_small_window_source(cx), cx)
}

/// A provider can redirect to any site. Keep the purpose of the window through the whole sign-in.
pub fn open_sign_in(url: String, cx: &mut App) -> Option<WindowHandle<SmallWindow>> {
    open_from(Some(url), SmallWindowSource::SignIn, cx)
}

pub fn uses_profile(directory: &str, cx: &App) -> bool {
    cx.windows()
        .iter()
        .filter_map(|handle| handle.downcast::<SmallWindow>())
        .any(|handle| handle.read(cx).is_ok_and(|view| view.profile == directory))
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum PanelRestore {
    Opened,
    Stale,
    Retry,
}

/// Reopen on the original profile only. If the page could not be created, or another
/// restore won the archive entry, discard just the new window without archiving again.
pub(crate) fn reopen_from_archive(source: SmallWindowSource, url: String, id: &str, cx: &mut App) -> PanelRestore {
    let SmallWindowSource::Browser { owner, profile, storage: Some(storage), .. } = &source else {
        return PanelRestore::Stale;
    };
    if !crate::engine::switching::opens_small_windows() {
        return PanelRestore::Stale;
    }
    let profiles = crate::profiles::profiles().into_iter().map(|p| p.directory_name).collect();
    if source.initial_profile(&url, prefs::text(prefs::key::SITE_PROFILES), profiles) != *profile
        || handles(cx).into_iter().any(|handle| {
            handle.read(cx).is_ok_and(|view| {
                view.page.is_some()
                    && view.source.owner() == Some(*owner)
                    && view.profile == *profile
                    && view.url == url
            })
        })
    {
        return PanelRestore::Stale;
    }
    let Some(handle) = open_from(Some(url), source.clone(), cx) else { return PanelRestore::Retry };
    let restored = handle
        .update(cx, |view, window, cx| {
            if view.page.is_some() && view.profile == *profile && storage.remove_archived(id) {
                return PanelRestore::Opened;
            }
            view.close(window, cx);
            if view.profile != *profile { PanelRestore::Stale } else { PanelRestore::Retry }
        })
        .unwrap_or(PanelRestore::Retry);
    if restored == PanelRestore::Opened {
        cx.defer(crate::ui::window::windows::archive_did_change);
    }
    restored
}

pub(crate) fn open_from(
    url: Option<String>,
    source: SmallWindowSource,
    cx: &mut App,
) -> Option<WindowHandle<SmallWindow>> {
    if !crate::engine::switching::opens_small_windows() {
        crate::ui::window::windows::small_window_tab(&source, url.as_deref().unwrap_or("about:blank"), None, cx);
        return None;
    }
    let (engine, activate) = crate::ui::window::windows::engine(cx)?;
    let (visible, display_id) = visible_area(cx);
    #[cfg(windows)]
    let caption = openarc_native::caption_inset();
    #[cfg(not(windows))]
    let caption = 0.;
    let options = WindowOptions {
        display_id,
        window_bounds: Some(WindowBounds::Windowed(frame_in(visible, caption))),
        titlebar: Some(TitlebarOptions {
            title: Some(super::window_title("").into()),
            appears_transparent: cfg!(target_os = "macos"),
            traffic_light_position: Some(point(px(16.), px(16.))),
        }),
        window_min_size: Some(size(px(MIN_SIZE.0), px(MIN_SIZE.1))),
        inactive_frame_interval: None,
        app_id: Some(crate::ui::APP_ID.into()),
        ..WindowOptions::default()
    };
    let (sender, receiver) = async_channel::unbounded();
    let focus_address = url.is_none();
    let opened = cx.open_window_sync(options, |window, cx| {
        cx.new(|cx| {
            SmallWindow::new(engine, url.unwrap_or_else(|| "about:blank".to_owned()), source, receiver, window, cx)
        })
    });
    let handle = match opened {
        Ok(handle) => handle,
        Err(error) => {
            log::error!("cannot open a small window: {error:#}");
            return None;
        }
    };
    handle
        .update(cx, |view, window, cx| {
            crate::ui::window::windows::add_small_window(cx.entity().downgrade(), sender, cx);
            let entity = cx.entity();
            window.on_window_should_close(cx, move |_, cx| {
                entity.update(cx, |view, cx| view.finish_close(cx));
                true
            });
            crate::platform::hide_system_window_buttons(window);
            if !activate {
                crate::platform::send_to_back(window);
            }
            if focus_address {
                view.open_search(false, window, cx);
            } else {
                view.focus_page(window, cx);
            }
        })
        .ok();
    super::app_menu::set_dock_menu(cx);
    Some(handle)
}

struct PanelSearch {
    bar: Entity<CommandBar>,
    popup: Option<WindowHandle<CommandBar>>,
    _events: Subscription,
}

/// A small window replaces its own page, even when the result came from a tab in another window.
fn panel_pages(
    session: Option<&crate::session::Session>,
    profile: &str,
    url: &str,
    title: &str,
    edit: bool,
) -> Vec<Suggestion> {
    let mut rows = Vec::new();
    if edit && !url.is_empty() && url != "about:blank" {
        rows.push(Suggestion::Open {
            url: url.to_owned(),
            title: if title.is_empty() { url } else { title }.to_owned(),
            kind: OpenKind::Url,
            detail: None,
        });
    }
    let Some(session) = session else { return rows };
    let mut seen = std::collections::HashSet::from([url]);
    for tab in session.recent_launcher_tabs(session.tabs().len()) {
        if session.tab_profile(tab).as_deref().unwrap_or(crate::profiles::WINDOW_PROFILE) != profile
            || !seen.insert(tab.url())
            || !matches!(launcher_page(tab.url()), LauncherChoice::Page(_))
        {
            continue;
        }
        rows.push(Suggestion::Open {
            url: tab.url().to_owned(),
            title: tab.display_title(),
            kind: OpenKind::History,
            detail: openarc_core::search::text::address_text(tab.url()),
        });
        if rows.len() == command_bar::MAXIMUM_VISIBLE_SUGGESTIONS {
            break;
        }
    }
    rows
}

/// A Space the picker offers.
#[derive(Clone)]
struct PickerSpace {
    id: String,
    title: String,
    icon: String,
    tint: Option<gpui::Rgba>,
}

/// The Space picker while it shows: the Spaces the search keeps and the highlighted one.
struct SpacePicker {
    spaces: Vec<PickerSpace>,
    shown: Vec<PickerSpace>,
    highlighted: usize,
    scroll: gpui::ScrollHandle,
    search: Entity<TextInput>,
    _events: Subscription,
}

pub struct SmallWindow {
    #[cfg(target_os = "macos")]
    form_prompt: Option<crate::ui::forms::Prompt>,
    permissions: crate::ui::permission_prompt::Permissions,
    engine: Rc<dyn PageEngine>,
    /// The profile the page keeps its data in, by folder: the one its site was moved to last, else the active one.
    profile: String,
    extension_popup: Option<gpui::AnyWindowHandle>,
    picker: Option<SpacePicker>,
    page: Option<(PageId, PageSurface)>,
    navigation: panel_actions::Navigation,
    url: String,
    title: String,
    search: Option<PanelSearch>,
    link_copied: Option<Task<()>>,
    /// Find in the page, over its top trailing corner as in a tab.
    find_bar: Option<(Entity<FindBar>, Subscription)>,
    /// The note showing the page's new zoom, and the timer that draws it again as it starts to fade.
    zoom_note: Option<ZoomNote>,
    link_status: crate::ui::window::link_status::LinkStatus,
    zoom_note_task: Option<Task<()>>,
    /// When the window was last in front: an unused one closes after the person's chosen time.
    last_used: crate::clock::Instant,
    /// Open In gave the page to a tab, so closing the window archives nothing.
    handed_over: bool,
    source: SmallWindowSource,
    focus_handle: FocusHandle,
    _events: Task<()>,
    _sweep: Task<()>,
}

impl panel_actions::Panel for SmallWindow {
    fn panel_page(&self) -> Option<panel_actions::Page<'_>> {
        if self.source.is_sign_in() {
            return None;
        }
        Some(panel_actions::Page {
            engine: &self.engine,
            id: self.page.as_ref()?.0,
            url: &self.url,
            title: &self.title,
            find: self.find_bar.as_ref().map(|(bar, _)| bar),
            navigation: self.navigation,
        })
    }
}

impl SmallWindow {
    fn new(
        engine: Rc<dyn PageEngine>,
        url: String,
        source: SmallWindowSource,
        events: async_channel::Receiver<PageEvent>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        panel_actions::watch(window, cx);
        let events =
            crate::ui::window::windows::listen(events, engine.clone(), window, cx, Self::owns_page, Self::page_event);
        // Every minute: a window in front counts as used; one unused for longer than Settings ▸ Links ▸ Close
        // Unused Small Windows After closes, as the Mac app's `sweepSmallWindows`.
        let sweep = cx.spawn_in(window, async move |this, cx| {
            loop {
                cx.background_executor().timer(SWEEP_INTERVAL).await;
                let swept = this.update_in(cx, |this, window, cx| {
                    let lifetime = prefs::defaults_double(LIFETIME_KEY, DEFAULT_LIFETIME.as_secs_f64());
                    if window.is_window_active() {
                        this.last_used = crate::clock::Instant::now();
                    } else if !this.source.is_sign_in() && unused_too_long(this.last_used.elapsed(), lifetime) {
                        this.request_close(window, cx);
                    }
                });
                if swept.is_err() {
                    break;
                }
            }
        });
        let profiles: Vec<String> =
            crate::profiles::profiles().into_iter().map(|profile| profile.directory_name).collect();
        let profile = source.initial_profile(&url, prefs::text(prefs::key::SITE_PROFILES), profiles);
        let mut this = Self {
            #[cfg(target_os = "macos")]
            form_prompt: None,
            permissions: crate::ui::permission_prompt::Permissions::new(cx, |owner| &mut owner.permissions),
            engine,
            profile,
            extension_popup: None,
            picker: None,
            page: None,
            url: url.clone(),
            title: String::new(),
            search: None,
            link_copied: None,
            navigation: Default::default(),
            find_bar: None,
            zoom_note: None,
            link_status: Default::default(),
            zoom_note_task: None,
            last_used: crate::clock::Instant::now(),
            handed_over: false,
            source,
            focus_handle: cx.focus_handle(),
            _events: events,
            _sweep: sweep,
        };
        this.create_page(&url, window, cx);
        this
    }

    fn create_page(&mut self, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let surface = match PageSurface::new(window, cx, |view| {
            view.reserve_action::<NewTab>();
            view.reserve_action::<OpenLocation>();
            view.reserve_action::<CloseTab>();
            view.reserve_action::<CloseWindow>();
            view.reserve_action::<FindInPage>();
            view.reserve_action::<CopyUrl>();
            view.reserve_action::<CopyUrlAsMarkdown>();
            panel_actions::reserve(view);
            zoom::reserve(view);
        }) {
            Ok(surface) => surface,
            Err(error) => {
                log::error!("no page surface: {error:#}");
                return;
            }
        };
        surface.set_background(gpui::Hsla::from(Theme::for_window(window).content_background), cx);
        let size = window.viewport_size();
        let size = (f32::from(size.width) as i32, f32::from(size.height - BAR_HEIGHT) as i32);
        let private = matches!(self.source, SmallWindowSource::Incognito(_));
        let path = crate::profiles::path(Some(&self.profile));
        // SAFETY: the surface's handle is live while the surface is.
        let page = unsafe {
            if cfg!(target_os = "macos")
                && !self.source.is_sign_in()
                && let Some(engines) = crate::engine::engines()
            {
                engines.create_tab_page(surface.parent(), size, url, false, path.as_deref(), private)
            } else if private {
                self.engine.create_private_page(surface.parent(), url, false)
            } else {
                self.engine.create_page_in_profile(surface.parent(), size, url, false, path.as_deref())
            }
        };
        if let Some(page) = page {
            crate::ui::window::windows::note_small_window_owner(page, &self.source, &self.profile, cx);
            surface.set_page(page, self.engine.clone());
            self.link_status = Default::default();
            self.page = Some((page, surface));
        }
    }

    fn close_extension_popup(&mut self, cx: &mut Context<Self>) {
        if let Some(handle) = self.extension_popup.take() {
            crate::ui::window::extensions::close_popup(handle, cx);
        }
    }

    fn show_extensions(&mut self, event: &gpui::ClickEvent, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;

        let Some(&(page, _)) = self.page.as_ref() else { return };
        let Some(profile) = crate::profiles::directory(&self.profile) else { return };
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        self.close_extension_popup(cx);
        let installed =
            self.engine.installed_extensions(&profile).map(|json| crate::extensions::parse(&json)).unwrap_or_default();
        let enabled: Vec<_> = installed.into_iter().filter(|extension| extension.enabled).collect();
        let items = if enabled.is_empty() {
            vec![MenuItem::new(t("browser.extensions.add"), true)]
        } else {
            enabled.iter().map(|extension| MenuItem::new(extension.name.clone(), true)).collect()
        };
        let position = point(event.position().x.max(PILL_X), PILL_TOP + PILL_HEIGHT + px(4.));
        cx.spawn_in(window, async move |this, cx| {
            let Some(index) = anchor.show(cx, position, &items).await else { return };
            this.update_in(cx, |this, window, cx| {
                if !this.owns_page(page) {
                    return;
                }
                if enabled.is_empty() {
                    this.navigate("https://chromewebstore.google.com/", window, cx);
                    return;
                }
                let Some(extension) = enabled.get(index) else { return };
                this.focus_page(window, cx);
                this.engine.set_focus(page, true);
                let owner = cx.entity().downgrade();
                this.extension_popup = crate::ui::window::extensions::open_popup_in_profile(
                    this.engine.clone(),
                    &this.profile,
                    crate::ui::window::extensions::PopupSource::Toolbar(&extension.id),
                    Some((this.url.clone(), this.title.clone())),
                    window,
                    cx,
                    move |_, cx| {
                        owner.update(cx, |view, cx| view.close_extension_popup(cx)).ok();
                    },
                )
                .ok();
            })
            .ok();
        })
        .detach();
    }

    /// The profile button's menu, with more than one profile: the page's checked; another one asks first while
    /// Settings say so, then moves the page there (the AppKit small window's `showProfileMenu`).
    fn show_profile_menu(&mut self, position: gpui::Point<Pixels>, window: &mut Window, cx: &mut Context<Self>) {
        use openarc_native::MenuItem;
        let profiles = crate::profiles::profiles();
        if !self.source.allows_profile_selection() || profiles.len() < 2 {
            return;
        }
        let Some(anchor) = crate::platform::MenuAnchor::of(window) else { return };
        let address = self.url.clone();
        let mut items = vec![MenuItem::header(t("browser.small_window.profile_menu"))];
        items.extend(profiles.iter().map(|profile| MenuItem {
            checked: profile.directory_name == self.profile,
            ..MenuItem::new(crate::profiles::name(profile), true)
        }));
        cx.spawn_in(window, async move |this, cx| {
            let Some(chosen) = anchor.show(cx, position, &items).await else { return };
            let Some(profile) = chosen.checked_sub(1).and_then(|index| profiles.get(index)) else { return };
            let directory = profile.directory_name.clone();
            let name = crate::profiles::name(profile);
            if this.read_with(cx, |this, _| this.profile == directory).unwrap_or(true) {
                return;
            }
            let confirms = prefs::flag(prefs::key::CONFIRMS_PROFILE_MOVES, true);
            if confirms {
                let title = tf("browser.small_window.profile_change_title", &[&name]);
                let message = t("browser.small_window.profile_change_message");
                let confirm = t("browser.profile_move.space_confirm");
                let cancel = t("browser.profile_move.cancel");
                let suppression = t("browser.profile_move.dont_ask");
                let question = openarc_native::Confirmation {
                    title: &title,
                    message: &message,
                    confirm: &confirm,
                    cancel: &cancel,
                    suppression: Some(&suppression),
                };
                let (confirmed, suppressed) = crate::ui::dialogs::confirm(cx, &question).await;
                if !confirmed {
                    return;
                }
                if suppressed {
                    prefs::set_flag(prefs::key::CONFIRMS_PROFILE_MOVES, false);
                }
            }
            this.update_in(cx, |this, window, cx| {
                if this.url == address && crate::profiles::profiles().iter().any(|p| p.directory_name == directory) {
                    this.move_to_profile(directory, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// The page loads again in another profile, since a page cannot change where it keeps its data, and its site
    /// opens there from now on.
    fn move_to_profile(&mut self, profile: String, window: &mut Window, cx: &mut Context<Self>) {
        if !self.source.allows_profile_selection() || profile == self.profile {
            return;
        }
        let old_profile = std::mem::replace(&mut self.profile, profile);
        if !self.replace_page(window, cx) {
            self.profile = old_profile;
            return;
        }
        if !self.url.is_empty() && self.url != "about:blank" {
            let stored = openarc_core::site_profiles::remember(
                prefs::text(prefs::key::SITE_PROFILES),
                self.url.clone(),
                self.profile.clone(),
            );
            prefs::set_text(prefs::key::SITE_PROFILES, Some(&stored));
        }
    }

    /// Keep the old surface until a replacement in the new profile or engine is ready.
    fn replace_page(&mut self, window: &mut Window, cx: &mut Context<Self>) -> bool {
        self.close_search(cx);
        let previous = self.page.take();

        let url = if self.url.is_empty() { "about:blank".to_owned() } else { self.url.clone() };
        self.create_page(&url, window, cx);
        if self.page.is_none() {
            self.page = previous;
            return false;
        }
        self.close_extension_popup(cx);
        self.permissions.clear(cx);
        self.title.clear();
        window.set_window_title(super::window_title(""));
        if let Some((page, surface)) = previous {
            crate::ui::window::windows::retire_small_window_page(cx.entity_id(), page, cx);
            surface.release();
            self.engine.close(page);
        }
        self.focus_page(window, cx);
        cx.notify();
        true
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn media_owner(&self, page: PageId, url: &str) -> Option<bool> {
        (self.owns_page(page) && self.url == url && !self.source.is_sign_in())
            .then_some(matches!(self.source, SmallWindowSource::Incognito(_)))
    }

    #[cfg(target_os = "macos")]
    pub(crate) fn follow_site_engine(&mut self, site: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        use crate::engine::EngineKind;
        let Some(engines) = crate::engine::engines() else { return };
        let Some((page, _)) = self.page.as_ref() else { return };
        let page = *page;
        let Some(private) = self.media_owner(page, &self.url) else { return };
        if engines.active() != EngineKind::Chrome
            || site.is_some_and(|site| openarc_core::page_engine::site(self.url.clone()).as_deref() != Some(site))
        {
            return;
        }
        let target = engines.kind_for_url(&self.url, private);
        if target == engines.kind_of(page) {
            return;
        }
        if target != EngineKind::WebKit {
            self.replace_page(window, cx);
            return;
        }
        let url = self.url.clone();
        let path = crate::profiles::path(Some(&self.profile));
        let carried = crate::ui::window::carry_cookies(&engines, page, &url, path.as_deref(), private, cx);
        cx.spawn_in(window, async move |this, cx| {
            carried.recv().await.ok();
            this.update_in(cx, |this, window, cx| {
                if this.media_owner(page, &url) == Some(private) && engines.kind_for_url(&url, private) == target {
                    this.replace_page(window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    fn render_profile_button(
        &self,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<gpui::AnyElement> {
        let profiles = crate::profiles::profiles();
        if !self.source.allows_profile_selection() || profiles.len() < 2 {
            return None;
        }
        let name = profiles
            .iter()
            .find(|profile| profile.directory_name == self.profile)
            .map(crate::profiles::name)
            .unwrap_or_default();
        let button = chrome_button(
            "browser.peek.profile",
            "person.crop.circle",
            ButtonStyle::current_url(theme),
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
        )
        .role(Role::Button)
        .accessibility_id("browser.peek.profile")
        .aria_label(t("browser.small_window.profile"))
        .flex_none()
        .ml(PILL_GAP)
        .mt(OPEN_IN_TOP + (OPEN_IN_HEIGHT - PILL_BUTTON) / 2.)
        .aria_description(tf("browser.small_window.profile_tooltip", &[&name]))
        .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
            // Under the button's leading edge, as AppKit's menu pops up 4 points below it; a press without a pointer
            // takes the place left of Open in.
            let x = match event.position().x {
                x if x > px(0.) => x - PILL_BUTTON / 2.,
                _ => window.viewport_size().width - px(240.),
            };
            let position = gpui::point(x, OPEN_IN_TOP + (OPEN_IN_HEIGHT + PILL_BUTTON) / 2. + px(4.));
            this.show_profile_menu(position, window, cx);
        }));
        Some(button.into_any_element())
    }

    /// Whether an engine event about `page` is this window's.
    pub fn owns_page(&self, page: PageId) -> bool {
        self.page.as_ref().is_some_and(|(own, _)| *own == page)
    }

    fn page_event(&mut self, event: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        let site = match &event {
            PageEvent::PermissionRequested { page, .. }
                if self.owns_page(*page)
                    && !matches!(self.source, SmallWindowSource::Incognito(_) | SmallWindowSource::SignIn) =>
            {
                Some((self.profile.as_str(), self.url.as_str()))
            }
            _ => None,
        };
        self.permissions.event(&event, &self.engine, site);
        match event {
            PageEvent::StatusChanged(page, status) if self.owns_page(page) => {
                self.link_status.update(&status, cx, |panel| &mut panel.link_status);
            }
            PageEvent::AddressChanged(page, url)
                if self.owns_page(page) && (url != "about:blank" || self.url.is_empty()) =>
            {
                self.url = url;
            }
            PageEvent::TitleChanged(page, title) if self.owns_page(page) => {
                window.set_window_title(super::window_title(&title));
                self.title = title;
            }
            PageEvent::ReservedKey(page, id) if self.owns_page(page) => {
                super::page_shortcuts::Panel::Small.dispatch(id, window, cx)
            }
            PageEvent::Created(page) => {
                if let Some((own, surface)) = &self.page
                    && *own == page
                {
                    surface.page_created();
                }
            }
            PageEvent::Closed(page) => {
                // The page closed by itself: the window lets go of a page before it closes one.
                if self.owns_page(page) {
                    self.close(window, cx);
                    return;
                }
            }
            // A crashed page would leave an empty window: it closes, as the Mac app's small window does.
            PageEvent::RenderProcessGone { page, .. } if self.owns_page(page) => {
                self.close(window, cx);
                return;
            }
            PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward } if self.owns_page(page) => {
                self.navigation = panel_actions::Navigation { loading, back: can_go_back, forward: can_go_forward };
            }
            PageEvent::FindResult { page, matches, active, .. } => {
                if self.owns_page(page)
                    && let Some((bar, _)) = &self.find_bar
                {
                    bar.update(cx, |bar, cx| bar.set_matches(matches, active, cx));
                }
            }
            _ => {}
        }
        let shown = self.page.as_ref().map(|(id, _)| *id);
        let origin = point(px(0.), BAR_HEIGHT);
        self.permissions.sync(shown, origin, window, cx, |owner| &mut owner.permissions);
        cx.notify();
    }

    /// ⌘F: the find bar over the page's top trailing corner, or the keyboard back in it, as in a tab.
    fn find_in_page(&mut self, _: &FindInPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.page.is_none() {
            return;
        }
        self.close_search(cx);
        if let Some((_, surface)) = &self.page {
            surface.yield_focus();
        }
        if let Some((bar, _)) = &self.find_bar {
            bar.update(cx, |bar, cx| bar.select_text(cx));
            crate::platform::focus_popup_field(window, &bar.focus_handle(cx), cx);
            return;
        }
        let bar = cx.new(|cx| FindBar::new(Theme::for_window(window), cx));
        let subscription = cx.subscribe_in(&bar, window, |this, _, event: &FindEvent, window, cx| {
            let Some(page) = this.page.as_ref().map(|(page, _)| *page) else { return };
            match event {
                FindEvent::Find { text, forward, next } => {
                    if text.is_empty() {
                        this.engine.stop_finding(page);
                    } else {
                        this.engine.find(page, text, *forward, *next);
                    }
                }
                // No Ask on Page here: Command-Return finds the next match.
                FindEvent::Ask(text) => {
                    if !text.is_empty() {
                        this.engine.find(page, text, true, true);
                    }
                }
                FindEvent::Dismissed => {
                    this.engine.stop_finding(page);
                    this.find_bar = None;
                    this.focus_page(window, cx);
                    cx.notify();
                }
            }
        });
        crate::platform::focus_popup_field(window, &bar.focus_handle(cx), cx);
        self.find_bar = Some((bar, subscription));
        cx.notify();
    }

    /// Zoom In, Zoom Out and Zoom to Actual Size on the page, its new zoom in a note at the page's top trailing
    /// corner, as AppKit's small window shows it (`BrowserPeekPanel.zoom(step:)`).
    fn zoom(&mut self, step: zoom::Step, cx: &mut Context<Self>) {
        let Some((page, _)) = &self.page else { return };
        let page = *page;
        let Some(percent) = zoom::stepped(zoom::percent(self.engine.zoom_level(page)), step) else { return };
        self.engine.set_zoom_level(page, zoom::level(percent));
        self.zoom_note = Some(ZoomNote::new(percent));
        self.zoom_note_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(ZoomNote::hold()).await;
            this.update(cx, |_, cx| cx.notify()).ok();
        }));
        cx.notify();
    }

    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let focus =
            self.page.as_ref().map_or_else(|| self.focus_handle.clone(), |(_, surface)| surface.focus_handle(cx));
        window.focus(&focus, cx);
    }

    /// Both shortcuts and the address pill belong to this window. Never ask the front window
    /// for its command bar, suggestions or destination.
    fn open_search(&mut self, edit: bool, window: &mut Window, cx: &mut Context<Self>) {
        self.close_search(cx);
        self.picker = None;
        let theme = Theme::for_window(window);
        let text = if edit && self.url != "about:blank" { self.url.clone() } else { String::new() };
        let session = crate::ui::window::windows::panel_session(&self.source, &self.profile, cx);
        let rows = panel_pages(session, &self.profile, &self.url, &self.title, edit);
        let history = session.and_then(|_| crate::ui::favicons::CommandHistory::open(self.profile.clone()));
        let (x, y, width) = Self::search_bounds(window);
        let bar = cx.new(|cx| {
            let mut bar = CommandBar::new(CommandBarMode::NewTab, text, theme, cx);
            bar.width = width;
            bar.shows_close_button = true;
            bar.history = history;
            bar.show_page_icons = false;
            let rows = bar.with_recent_visits(rows, Some(&self.url));
            bar.set_suggestions(rows, cx);
            bar
        });
        let events = command_bar::subscribe(&bar, window, cx, |this, bar, event, window, cx| {
            match event {
                CommandBarEvent::QueryChanged(query) => {
                    let rows = this.search_rows(bar.read(cx), query, cx);
                    bar.update(cx, |bar, cx| bar.set_suggestions(rows, cx));
                }
                CommandBarEvent::Confirmed(Suggestion::Open { url, .. })
                | CommandBarEvent::ConfirmedWithInstantLinks(Suggestion::Open { url, .. }) => {
                    this.navigate(url, window, cx);
                }
                CommandBarEvent::RemovedSuggestion(Suggestion::Open { url, .. }) => {
                    if let Some(history) = &bar.read(cx).history {
                        history.remove(url);
                    }
                }
                CommandBarEvent::Dismissed => this.cancel_address(&CancelSmallWindowAddress, window, cx),
                // This panel has no browser commands, tab switching or instant answers.
                _ => {}
            }
            if let Some(popup) = this.search.as_ref().and_then(|search| search.popup) {
                let bar = bar.read(cx);
                let size = size(bar.width, bar.height());
                popup.update(cx, |_, popup, _| crate::platform::fit_popup(popup, size)).ok();
            }
        });
        let popup = if crate::platform::pages_cover_the_window() {
            BrowserWindow::open_command_bar_popup(&bar, (x, y, width), window, cx)
        } else {
            window.focus(&bar.focus_handle(cx), cx);
            None
        };
        self.search = Some(PanelSearch { bar, popup, _events: events });
        cx.notify();
    }

    fn search_rows(&self, bar: &CommandBar, query: &str, cx: &App) -> Vec<Suggestion> {
        if let Some(rows) = bar.site_rows(query) {
            return rows;
        }
        if query.is_empty() {
            let session = crate::ui::window::windows::panel_session(&self.source, &self.profile, cx);
            let rows = panel_pages(session, &self.profile, &self.url, &self.title, false);
            return bar.with_recent_visits(rows, Some(&self.url));
        }
        use openarc_core::web::navigation::{CoreNavigationKind, resolve_navigation};
        let Some(page) = resolve_navigation(query.to_owned(), prefs::profile_search_engine(&self.profile)) else {
            return Vec::new();
        };
        let kind = if page.kind == CoreNavigationKind::Search { OpenKind::Search } else { OpenKind::Url };
        let mut rows =
            vec![Suggestion::Open { url: page.resolved_url.clone(), title: page.display_text, kind, detail: None }];
        if let Some(history) = &bar.history {
            for entry in history.suggestions(query, (command_bar::MAXIMUM_VISIBLE_SUGGESTIONS - 1) as u32) {
                if entry.url_string != page.resolved_url {
                    rows.push(Suggestion::Open {
                        url: entry.url_string,
                        title: entry.title,
                        kind: OpenKind::History,
                        detail: entry.detail,
                    });
                }
            }
        }
        rows
    }

    fn search_bounds(window: &Window) -> (Pixels, Pixels, Pixels) {
        let size = window.viewport_size();
        let width = LAUNCHER_WIDTH.min((size.width - theme::SIDEBAR_OUTER_PADDING * 2.).max(px(0.)));
        ((size.width - width) / 2., command_bar::top_inset(size.height), width)
    }

    fn close_search(&mut self, cx: &mut Context<Self>) {
        if let Some(popup) = self.search.take().and_then(|search| search.popup) {
            popup.update(cx, |_, popup, _| popup.remove_window()).ok();
        }
    }

    /// Typed text goes to its address, or to a search with it.
    fn navigate(&mut self, text: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(resolved) = openarc_core::web::navigation::resolve_navigation(
            text.to_owned(),
            prefs::profile_search_engine(&self.profile),
        ) else {
            return;
        };
        self.url = resolved.resolved_url.clone();
        self.title.clear();
        match &self.page {
            Some((page, _)) => self.engine.load(*page, &self.url),
            None => {
                let url = self.url.clone();
                self.create_page(&url, window, cx);
            }
        }
        self.close_search(cx);
        self.focus_page(window, cx);
        cx.notify();
    }

    fn cancel_address(&mut self, _: &CancelSmallWindowAddress, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.is_some() {
            self.dismiss_picker(window, cx);
            return;
        }
        if self.search.is_some() {
            self.close_search(cx);
            self.focus_page(window, cx);
            cx.notify();
        }
    }

    fn open_in_tab(&mut self, _: &OpenSmallWindowInTab, window: &mut Window, cx: &mut Context<Self>) {
        self.hand_over(None, window, cx);
    }

    /// Keep the page here if its browser or the chosen Space disappeared.
    fn hand_over(&mut self, space: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        if !self.url.is_empty()
            && self.url != "about:blank"
            && !crate::ui::window::windows::small_window_tab(&self.source, &self.url, space, cx)
        {
            self.dismiss_picker(window, cx);
            return;
        }
        self.picker = None;
        self.handed_over = true;
        self.request_close(window, cx);
    }

    /// Open in's chevron lists the owning window's Spaces, highlighting the selected one.
    fn show_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let (spaces, selected) = crate::ui::window::windows::small_window_spaces(&self.source, cx);
        // With no Spaces the chevron still opens the empty search field and its collapse button.
        self.close_search(cx);
        let spaces: Vec<PickerSpace> = spaces
            .iter()
            .map(|space| PickerSpace {
                id: space.id.clone(),
                title: if space.title.is_empty() {
                    crate::ui::settings::t("browser.share.kind.space")
                } else {
                    space.title.clone()
                },
                icon: space.system_image_name.clone(),
                tint: crate::ui::space_theme::theme(space).and_then(|theme| {
                    theme.colors.first().map(|key| gpui::Rgba {
                        r: key.red as f32,
                        g: key.green as f32,
                        b: key.blue as f32,
                        a: 1.,
                    })
                }),
            })
            .collect();
        let highlighted = spaces.iter().position(|space| Some(&space.id) == selected.as_ref()).unwrap_or(0);
        let search = cx.new(|cx| {
            let mut input = TextInput::new(ts("browser.peek.search_spaces"), cx);
            input.name("browser.peek.search-spaces", "");
            input.text_color = gpui::white().into();
            input.placeholder_color = gpui::Hsla::from(gpui::Rgba { r: 1., g: 1., b: 1., a: 0.45 });
            input
        });
        let events = cx.subscribe_in(&search, window, |this, input, event, window, cx| match event {
            TextInputEvent::Changed { .. } => {
                let query = input.read(cx).text().trim().to_lowercase();
                if let Some(picker) = &mut this.picker {
                    picker.shown = picker
                        .spaces
                        .iter()
                        .filter(|space| query.is_empty() || space.title.to_lowercase().contains(&query))
                        .cloned()
                        .collect();
                    picker.highlighted = 0;
                    picker.scroll.scroll_to_item(0);
                }
                cx.notify();
            }
            TextInputEvent::Confirmed => {
                let chosen = this.picker.as_ref().and_then(|picker| picker.shown.get(picker.highlighted)).cloned();
                if let Some(space) = chosen {
                    this.open_in_space(&space.id, window, cx);
                }
            }
        });
        let focus = search.focus_handle(cx);
        let scroll = gpui::ScrollHandle::new();
        scroll.scroll_to_item(highlighted);
        self.picker = Some(SpacePicker { shown: spaces.clone(), spaces, highlighted, scroll, search, _events: events });
        if let Some((_, surface)) = &self.page {
            surface.yield_focus();
        }
        crate::platform::focus_popup_field(window, &focus, cx);
        cx.notify();
    }

    fn dismiss_picker(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.picker.take().is_some() {
            self.focus_page(window, cx);
            cx.notify();
        }
    }

    fn move_highlight(&mut self, by: isize, cx: &mut Context<Self>) {
        if let Some(picker) = &mut self.picker {
            let last = picker.shown.len().saturating_sub(1) as isize;
            picker.highlighted = (picker.highlighted as isize + by).clamp(0, last) as usize;
            picker.scroll.scroll_to_item(picker.highlighted);
            cx.notify();
        }
    }

    fn open_in_space(&mut self, space: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.hand_over(Some(space), window, cx);
    }

    fn render_picker(&self, window: &Window, cx: &mut Context<Self>) -> Option<gpui::AnyElement> {
        let picker = self.picker.as_ref()?;
        let height = picker_height(picker.shown.len(), window.viewport_size().height);
        let magnifier = symbol("magnifyingglass", 14., Weight::Medium);
        let rows = picker.shown.iter().enumerate().map(|(index, space)| {
            let id = space.id.clone();
            div()
                .id(SharedString::from(format!("browser.peek.space-picker.{}", space.id)))
                .role(Role::Button)
                .aria_label(SharedString::from(space.title.clone()))
                .h(PICKER_ROW_HEIGHT)
                .flex_none()
                .w_full()
                .flex()
                .items_center()
                .when(index == picker.highlighted, |row| row.bg(gpui::Rgba { r: 1., g: 1., b: 1., a: 0.07 }))
                .on_click(cx.listener(move |this, _, window, cx| this.open_in_space(&id, window, cx)))
                .child(
                    div()
                        .ml(px(10.))
                        .size(px(26.))
                        .rounded(px(6.))
                        .flex()
                        .items_center()
                        .justify_center()
                        .bg(space.tint.unwrap_or(gpui::Rgba { r: 0., g: 0., b: 0., a: 1. }))
                        .child(crate::ui::icon_picker::icon(&space.icon, 13., Weight::Regular, gpui::white().into())),
                )
                .child(
                    div()
                        .ml(px(10.))
                        .mr(px(10.))
                        .flex_1()
                        .min_w(px(0.))
                        .overflow_hidden()
                        .whitespace_nowrap()
                        .text_ellipsis()
                        .text_size(px(14.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(gpui::Rgba { r: 1., g: 1., b: 1., a: 0.9 })
                        .child(SharedString::from(space.title.clone())),
                )
        });
        let collapse = div()
            .id("browser.peek.space-picker.collapse")
            .role(Role::Button)
            .aria_label(crate::ui::settings::strings::t("browser.peek.open_in_prefix").trim_end().to_owned())
            .absolute()
            .right(px(12.))
            .top((PICKER_FIELD_HEIGHT - px(24.)) / 2.)
            .size(px(24.))
            .rounded(px(6.))
            .flex()
            .items_center()
            .justify_center()
            .bg(gpui::Rgba { r: 1., g: 1., b: 1., a: 0.085 })
            .hover(|button| button.bg(gpui::Rgba { r: 1., g: 1., b: 1., a: 0.145 }))
            .on_click(cx.listener(|this, _, window, cx| this.dismiss_picker(window, cx)))
            .child({
                let chevron = symbol("chevron.up", 11., Weight::Semibold);
                svg().path(chevron.path).w(chevron.size.width).h(chevron.size.height).text_color(gpui::Rgba {
                    r: 1.,
                    g: 1.,
                    b: 1.,
                    a: 0.6,
                })
            });
        Some(
            div()
                .id("browser.peek.space-picker")
                .key_context(SPACE_PICKER_CONTEXT)
                .accessibility_id("browser.peek.space-picker")
                .absolute()
                .top(PICKER_INSET)
                .right(PICKER_INSET)
                .w(PICKER_WIDTH)
                .h(height)
                .rounded(PICKER_RADIUS)
                .overflow_hidden()
                .bg(gpui::Rgba { r: 0.06, g: 0.06, b: 0.06, a: 1. })
                .border_1()
                .border_color(gpui::Rgba { r: 1., g: 1., b: 1., a: 0.1 })
                // The search field's Up and Down move the highlight, not its caret.
                .capture_action(cx.listener(|this, _: &crate::ui::text_input::MoveUp, _, cx| {
                    this.move_highlight(-1, cx);
                    cx.stop_propagation();
                }))
                .capture_action(cx.listener(|this, _: &crate::ui::text_input::MoveDown, _, cx| {
                    this.move_highlight(1, cx);
                    cx.stop_propagation();
                }))
                .on_action(cx.listener(|this, _: &SpacePickerUp, _, cx| this.move_highlight(-1, cx)))
                .on_action(cx.listener(|this, _: &SpacePickerDown, _, cx| this.move_highlight(1, cx)))
                // A click in the picker stays there; one elsewhere in the window closes it.
                .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                .child(
                    div()
                        .relative()
                        .h(PICKER_FIELD_HEIGHT)
                        .w_full()
                        .child(
                            svg()
                                .path(magnifier.path)
                                .absolute()
                                .left(px(16.))
                                .top((PICKER_FIELD_HEIGHT - px(18.)) / 2.)
                                .size(px(18.))
                                .text_color(gpui::Rgba { r: 1., g: 1., b: 1., a: 0.5 }),
                        )
                        .child(
                            div()
                                .absolute()
                                .left(px(44.))
                                .right(px(12.) + px(24.) + px(8.))
                                .top((PICKER_FIELD_HEIGHT - px(20.)) / 2.)
                                .h(px(20.))
                                .text_size(px(15.))
                                .font_weight(gpui::FontWeight::MEDIUM)
                                .child(picker.search.clone()),
                        )
                        .child(collapse),
                )
                .child(
                    div()
                        .id("browser.peek.space-picker.list")
                        .w_full()
                        .h(height - PICKER_FIELD_HEIGHT - PICKER_INSET)
                        .overflow_y_scroll()
                        .track_scroll(&picker.scroll)
                        .children(rows),
                )
                .child(crate::platform::over_pages::marker_rounded(PICKER_RADIUS))
                .into_any_element(),
        )
    }

    /// Closes the window and its page, as a web sign-in's window once the sign-in came back, or once its page crashed.
    pub(crate) fn close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.close_page(cx);
        window.remove_window();
    }

    fn request_close(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        // Outside macOS perform_close removes the window directly, bypassing on_window_should_close.
        if cfg!(not(target_os = "macos")) || crate::WINDOWLESS {
            self.finish_close(cx);
        }
        crate::platform::perform_close(window, cx);
    }

    fn finish_close(&mut self, cx: &mut Context<Self>) {
        if self.page.is_some() && !self.handed_over {
            match self.source.archive_page(&self.url, &self.title) {
                Ok(Some(id)) => {
                    // Updating the owner and its Library can read the list of small windows again.
                    // Let this window release its page and finish updating first.
                    let source = self.source.clone();
                    let profile = self.profile.clone();
                    cx.defer(move |cx| crate::ui::window::windows::small_window_closed(&source, id, profile, cx));
                }
                Ok(None) => {}
                Err(error) => log::error!("archiving the small window's page failed: {error:#}"),
            }
        }
        self.close_page(cx);
    }

    /// The window is closing: its page goes with it.
    fn close_page(&mut self, cx: &mut Context<Self>) {
        self.close_search(cx);
        self.close_extension_popup(cx);
        self.permissions.clear(cx);
        if let Some((page, surface)) = self.page.take() {
            surface.release();
            self.engine.close(page);
        }
        crate::ui::window::windows::remove_small_window(cx.entity_id(), cx);
    }

    fn copy_link(&mut self, markdown: bool, cx: &mut Context<Self>) {
        if !page_link::copy(&self.url, markdown.then_some(self.title.as_str()), cx) {
            return;
        }
        self.link_copied = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(std::time::Duration::from_millis(1200)).await;
            this.update(cx, |this, cx| {
                this.link_copied = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    fn render_open_in(&self, theme: &Theme, layout: &BarLayout, cx: &mut Context<Self>) -> gpui::AnyElement {
        let space = crate::ui::window::windows::small_window_space_title(&self.source, cx);
        let secondary = theme.secondary_text;
        let prefix = t("browser.peek.open_in_prefix");
        let as_tab = t("browser.peek.open_in_tab");
        let label_text = space.as_ref().map_or_else(|| as_tab.clone(), |name| format!("{prefix}{name}"));
        let title = match space {
            Some(space) => div()
                .flex()
                .min_w(px(0.))
                .child(div().flex_none().text_color(secondary).font_weight(gpui::FontWeight::MEDIUM).child(prefix))
                .child(
                    div()
                        .min_w(px(0.))
                        .truncate()
                        .text_color(theme.primary_text)
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .child(space),
                ),
            None => {
                div().truncate().text_color(theme.primary_text).font_weight(gpui::FontWeight::SEMIBOLD).child(as_tab)
            }
        };
        let label = rgba(if theme.dark { 0xffffffff } else { 0x000000ff });
        let tint = |alpha: f32| gpui::Rgba { a: alpha, ..label };
        let chevron = symbol("chevron.down", 11., Weight::Semibold);
        div()
            .id("browser.peek.open-in")
            .role(Role::Button)
            .accessibility_id("browser.peek.open-in")
            .aria_label(label_text)
            .flex_none()
            .min_w(px(0.))
            .max_w(layout.open_limit)
            .overflow_hidden()
            .mt(OPEN_IN_TOP)
            .mr(OPEN_IN_TRAILING)
            .ml(layout.open_gap)
            .h(OPEN_IN_HEIGHT)
            .flex()
            .items_center()
            .rounded(px(8.))
            .bg(gpui::Rgba { r: 0., g: 0., b: 0., a: 0.35 })
            .text_size(px(13.))
            .on_click(cx.listener(|this, event: &gpui::ClickEvent, window, cx| {
                // Past the divider, the chevron picks a Space; elsewhere the page opens in the shown one.
                let chevron_from = window.viewport_size().width - OPEN_IN_TRAILING - OPEN_IN_CHEVRON_WIDTH;
                if event.position().x >= chevron_from && event.position().x > px(0.) {
                    this.show_picker(window, cx);
                } else {
                    this.open_in_tab(&OpenSmallWindowInTab, window, cx);
                }
            }))
            // The title's cell draws its text a few points inside its frame.
            .child(div().min_w(px(0.)).overflow_hidden().pl(px(12.)).pr(px(6.)).child(title))
            .when(layout.open_limit >= px(200.), |button| {
                button.child(
                    div()
                        .flex_none()
                        .ml(px(8.))
                        .h(px(20.))
                        .px(px(5.))
                        .flex()
                        .items_center()
                        .rounded(px(5.))
                        .bg(tint(0.1))
                        .text_size(px(12.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(secondary)
                        .child(crate::ui::shortcut_text::from_mac("⌘O")),
                )
            })
            .child(div().flex_none().ml(px(8.)).w(px(1.)).h(OPEN_IN_HEIGHT - px(12.)).bg(tint(0.12)))
            .child(
                div()
                    .flex_none()
                    .w(OPEN_IN_CHEVRON_WIDTH)
                    .h_full()
                    .flex()
                    .items_center()
                    .justify_center()
                    .child(svg().path(chevron.path).w(chevron.size.width).h(chevron.size.height).text_color(secondary)),
            )
            .into_any_element()
    }

    fn render_pill(
        &mut self,
        theme: &Theme,
        layout: &BarLayout,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> gpui::AnyElement {
        let label = rgba(if theme.dark { 0xffffffff } else { 0x000000ff });
        let magnifier = symbol("magnifyingglass", 13., Weight::Medium);
        let style = ButtonStyle::current_url(theme);
        let button_top = (PILL_HEIGHT - PILL_BUTTON) / 2.;
        let copy_symbol = if self.link_copied.is_some() { "checkmark" } else { "link" };
        let copy = chrome_button(
            "browser.peek.copy-link",
            copy_symbol,
            style.clone(),
            PressEffect::Compress,
            true,
            theme,
            window,
            cx,
        )
        .role(Role::Button)
        .accessibility_id("browser.peek.copy-link")
        .aria_label(crate::ui::settings::strings::t("browser.settings.shared_links.copy"))
        .absolute()
        .top(button_top)
        .right(px(4.))
        .on_click(cx.listener(|this, _, _, cx| this.copy_link(false, cx)));
        let can_split = !self.source.is_sign_in() && !self.url.is_empty() && self.url != "about:blank";
        let split = chrome_button(
            "browser.peek.open-in-split",
            "rectangle.split.2x1",
            style.clone(),
            PressEffect::Compress,
            can_split,
            theme,
            window,
            cx,
        )
        .role(Role::Button)
        .aria_label(t("browser.peek.open_in_split_view"))
        .accessibility_id("browser.peek.open-in-split")
        .when(can_split, |button| {
            button.on_click(cx.listener(|this, _, window, cx| {
                if crate::ui::window::windows::split_small_window(&this.source, &this.url, cx) {
                    this.handed_over = true;
                    this.request_close(window, cx);
                }
            }))
        })
        .absolute()
        .top(button_top)
        .right(px(4.) + PILL_BUTTON + px(2.));
        let can_run_extensions = self.source.allows_profile_selection() && self.page.is_some();
        let extensions = chrome_button(
            "browser.peek.extensions",
            "puzzlepiece.extension",
            style,
            PressEffect::Compress,
            can_run_extensions,
            theme,
            window,
            cx,
        )
        .role(Role::Button)
        .aria_label(t("browser.extensions.section.title"))
        .accessibility_id("browser.peek.extensions")
        .when(can_run_extensions, |button| button.on_click(cx.listener(Self::show_extensions)))
        .absolute()
        .top(button_top)
        .right(px(4.) + (PILL_BUTTON + px(2.)) * 2.);
        let address = {
            let host = SharedString::from(page_link::panel_address(&self.url));
            div()
                .id("browser.peek.address")
                .role(Role::TextInput)
                .accessibility_id("browser.peek.address")
                .aria_label(ts("browser.command_bar.placeholder"))
                .aria_value(host)
                .w_full()
                .h_full()
                .flex()
                .items_center()
                .justify_center()
                .overflow_hidden()
                .text_size(px(12.))
                .font_weight(gpui::FontWeight::MEDIUM)
                .text_color(theme.secondary_text)
                .on_click(cx.listener(|this, _, window, cx| this.open_search(true, window, cx)))
                .child(page_link::panel_label(&self.url))
                .into_any_element()
        };
        div()
            .relative()
            .flex_1()
            .min_w(px(0.))
            .mt(PILL_TOP)
            .h(PILL_HEIGHT)
            .rounded(px(8.))
            .bg(gpui::Rgba { a: 0.08, ..label })
            .child(
                svg()
                    .path(magnifier.path)
                    .absolute()
                    .left(px(9.))
                    .top(px(7.5))
                    .w(px(16.))
                    .h(px(16.))
                    .text_color(theme.secondary_text),
            )
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .bottom(px(0.))
                    .left(layout.address_leading)
                    .right(PILL_TRAILING)
                    .overflow_hidden()
                    .flex()
                    .items_center()
                    .child(address),
            )
            .child(extensions)
            .child(split)
            .child(copy)
            .into_any_element()
    }
}

impl Focusable for SmallWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(target_os = "macos")]
impl crate::ui::forms::Host for SmallWindow {
    fn form_site(&self, page: PageId) -> Option<(&str, String)> {
        if self.media_owner(page, &self.url) != Some(false) {
            return None;
        }
        Some((&self.url, self.profile.clone()))
    }
    fn form_prompt(&mut self) -> &mut Option<crate::ui::forms::Prompt> {
        &mut self.form_prompt
    }
}

impl Render for SmallWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "macos")]
        let form_overlay = crate::ui::forms::overlay(self);
        #[cfg(not(target_os = "macos"))]
        let form_overlay = None::<gpui::Entity<crate::ui::password_prompt::PasswordPrompt>>;
        let theme = Theme::for_window(window);
        // The window's own background, as its bar shows it.
        let background = if theme.dark { rgba(0x1b1b1bff) } else { rgba(0xececebff) };
        let controls = window_controls::window_controls(window, cx);
        let profile_button = self.render_profile_button(&theme, window, cx);
        let layout = BarLayout::new(window.viewport_size().width, profile_button.is_some());
        let pill = self.render_pill(&theme, &layout, window, cx);
        let open_in = self.render_open_in(&theme, &layout, cx);
        let picker = self.render_picker(window, cx);
        #[cfg(target_os = "linux")]
        if let Some((_, surface)) = &self.page {
            surface.pass_input(
                self.picker.is_some()
                    || self.find_bar.as_ref().is_some_and(|(bar, _)| bar.focus_handle(cx).is_focused(window)),
            );
        }
        let page = self.page.as_ref().map(|(_, surface)| surface.element());
        if self.zoom_note.is_some_and(|note| note.fading()) {
            window.request_animation_frame();
        }
        let zoom_note = self.zoom_note.and_then(|note| note.render_panel(theme.dark));
        if zoom_note.is_none() {
            self.zoom_note = None;
        }
        div()
            .id("browser.peek")
            .when(crate::ui::wayland_popups(), crate::ui::menu_owner)
            .key_context(KEY_CONTEXT)
            .track_focus(&self.focus_handle)
            .size_full()
            .child(crate::platform::over_pages::frame_start())
            .relative()
            .bg(background)
            .font_family(theme::ui_font_family())
            .text_color(theme.primary_text)
            .on_action(cx.listener(Self::open_in_tab))
            .on_action(cx.listener(|this, _: &NewTab, window, cx| this.open_search(false, window, cx)))
            .on_action(cx.listener(|this, _: &OpenLocation, window, cx| this.open_search(true, window, cx)))
            .on_action(cx.listener(Self::cancel_address))
            .on_action(cx.listener(|this, _: &CloseTab, window, cx| this.request_close(window, cx)))
            .on_action(cx.listener(|this, _: &CloseWindow, window, cx| this.request_close(window, cx)))
            .on_action(cx.listener(|this, _: &ShowSmallWindowSpaces, window, cx| this.show_picker(window, cx)))
            .on_action(cx.listener(|this, _: &CopyUrl, _, cx| this.copy_link(false, cx)))
            .on_action(cx.listener(|this, _: &CopyUrlAsMarkdown, _, cx| this.copy_link(true, cx)))
            .on_action(cx.listener(Self::find_in_page))
            .map(|root| self.page_actions(root, window, cx))
            .when(self.page.is_some(), |root| {
                root.on_action(cx.listener(|this, _: &zoom::ZoomIn, _, cx| this.zoom(zoom::Step::In, cx)))
                    .on_action(cx.listener(|this, _: &zoom::ZoomOut, _, cx| this.zoom(zoom::Step::Out, cx)))
                    .on_action(
                        cx.listener(|this, _: &zoom::ZoomToActualSize, _, cx| this.zoom(zoom::Step::ActualSize, cx)),
                    )
            })
            .when(self.picker.is_some(), |root| {
                root.on_mouse_down(
                    gpui::MouseButton::Left,
                    cx.listener(|this, _, window, cx| this.dismiss_picker(window, cx)),
                )
            })
            .child(
                div()
                    .absolute()
                    .top(BAR_HEIGHT)
                    .left(px(0.))
                    .right(px(0.))
                    .bottom(px(0.))
                    .bg(theme.content_background)
                    .children(page),
            )
            .children(controls.map(|controls| {
                div()
                    .absolute()
                    .left(WINDOW_CONTROLS_LEADING)
                    .top(px(0.))
                    .h(BAR_HEIGHT)
                    .flex()
                    .items_center()
                    .child(controls)
            }))
            .child(
                div()
                    .absolute()
                    .top(px(0.))
                    .left(PILL_X)
                    .right(px(0.))
                    .h(BAR_HEIGHT)
                    .flex()
                    .items_start()
                    .child(pill)
                    .children(profile_button)
                    .child(open_in),
            )
            .children(self.find_bar.as_ref().map(|(bar, _)| {
                div().absolute().top(BAR_HEIGHT + find_bar::INSET).right(find_bar::INSET).child(find_bar::panel(bar))
            }))
            .children(self.link_status.render_panel(
                px(0.),
                window.viewport_size().width,
                window.viewport_size().height,
                window,
            ))
            .children(zoom_note)
            .children(self.permissions.overlay(px(0.), BAR_HEIGHT))
            .children(form_overlay.map(|prompt| {
                div()
                    .absolute()
                    .right(crate::ui::password_prompt::INSET)
                    .top(BAR_HEIGHT + crate::ui::password_prompt::INSET)
                    .child(prompt)
            }))
            .children(picker)
            .children(self.search.as_ref().filter(|search| search.popup.is_none()).map(|search| {
                let (x, y, width) = Self::search_bounds(window);
                search.bar.update(cx, |bar, _| bar.width = width);
                div().absolute().left(x).top(y).child(search.bar.clone())
            }))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn launcher_routes_rows_by_kind_even_when_a_plugin_reuses_a_command_name() {
        let command = |plugin: &str| Suggestion::Command {
            plugin: plugin.into(),
            command: "newTab".into(),
            title: "New Tab".into(),
            detail: String::new(),
            symbol: String::new(),
            shortcut: None,
        };
        assert_eq!(
            launcher_choice(&command("")),
            Some(LauncherChoice::Browser(LauncherAction::Command("newTab".into())))
        );
        assert_eq!(launcher_choice(&command("demo")), Some(LauncherChoice::Plugin("demo", "newTab")));
        let note = Suggestion::Note { note: "id".into(), title: "New Tab".into(), detail: None };
        assert_eq!(launcher_choice(&note), Some(LauncherChoice::Browser(LauncherAction::Note("id".into()))));
        let tab = Suggestion::SwitchToTab {
            tab: "tab".into(),
            title: "New Tab".into(),
            url: "about:blank".into(),
            space: None,
        };
        assert_eq!(launcher_choice(&tab), Some(LauncherChoice::Page("about:blank")));
        assert_eq!(launcher_choice(&Suggestion::Ask { prompt: "new tab".into() }), None);
    }

    #[test]
    fn recent_notes_and_easels_return_to_the_window_that_can_draw_them() {
        let mut session = crate::session::Session::new(None);
        for url in ["https://one.test/", "openarc://notes/N1", "openarc://easel/E1"] {
            session.open_page_tab(url, true);
        }
        let listed: Vec<_> = session.recent_launcher_tabs(9).iter().map(|tab| tab.url().to_owned()).collect();
        for (url, expected) in [
            ("https://one.test/", LauncherChoice::Page("https://one.test/")),
            ("openarc://notes/N1", LauncherChoice::Browser(LauncherAction::Note("N1".into()))),
            ("openarc://easel/E1", LauncherChoice::Browser(LauncherAction::Easel("E1".into()))),
        ] {
            assert!(listed.iter().any(|tab| tab == url), "the empty launcher lists {url}");
            let recent =
                Suggestion::Open { url: url.into(), title: String::new(), kind: OpenKind::History, detail: None };
            assert_eq!(launcher_choice(&recent), Some(expected));
        }
    }

    #[test]
    fn filtering_spaces_only_covers_the_rows_still_shown() {
        assert_eq!(picker_height(2, px(360.)), px(144.));
        assert_eq!(picker_height(1, px(360.)), px(98.));
        assert_eq!(picker_height(0, px(360.)), px(52.));
    }

    #[test]
    fn the_smallest_window_scrolls_after_six_whole_space_rows() {
        assert_eq!(picker_height(6, px(360.)), px(328.));
        assert_eq!(picker_height(7, px(360.)), px(328.));
        assert_eq!(picker_height(15, px(360.)), px(328.));
        assert_eq!(picker_height(15, px(750.)), px(742.));
        assert_eq!(picker_height(15, px(749.)), px(696.));
    }

    #[test]
    fn panel_search_only_edits_the_current_url_and_never_switches_to_a_recent_tab() {
        let current = "https://example.test/current";
        assert!(panel_pages(None, "Default", current, "Current", false).is_empty());
        assert!(panel_pages(None, "Default", "about:blank", "", true).is_empty());
        let rows = panel_pages(None, "Default", current, "Current", true);
        assert!(
            matches!(&rows[..], [Suggestion::Open { kind: OpenKind::Url, url, title, detail: None }] if url == current && title == "Current")
        );

        let mut session = crate::session::Session::new(None);
        let work = session.create_space("Work", None, None).unwrap();
        session.set_space_profile(&work, "Profile 1");
        let other = "https://example.test/work";
        session.open_page_tab(other, true);
        session.open_page_tab(current, true);
        // Only a browser window draws these.
        session.open_page_tab("openarc://notes/N1", true);
        session.open_page_tab("openarc://easel/E1", true);
        session.create_space("Home", None, None).unwrap();
        for i in 0..8 {
            session.open_page_tab(&format!("https://example.test/home/{i}"), true);
        }
        let rows = panel_pages(Some(&session), "Profile 1", current, "Current", false);
        assert!(matches!(&rows[..], [Suggestion::Open { kind: OpenKind::History, url, .. }] if url == other));
    }

    #[test]
    fn narrow_bars_keep_the_address_and_space_menu_clear_of_the_controls() {
        for width in [480., 526., 740., 1185.] {
            for profile in [false, true] {
                let layout = BarLayout::new(px(width), profile);
                let profile_and_gaps = if profile { px(9. + 28. + 6.) } else { px(9.) };
                let pill = px(width) - PILL_X - profile_and_gaps - OPEN_IN_TRAILING - layout.open_limit;
                assert!(layout.address_leading >= px(32.));
                assert!(pill - layout.address_leading - PILL_TRAILING >= px(92.));
                assert!(layout.open_limit - OPEN_IN_CHEVRON_WIDTH >= px(100.));
                assert!(layout.open_limit <= px(320.));
                if !cfg!(target_os = "macos") {
                    // Even with the profile switcher, keep space for “Open in Space 1” and its chevron.
                    assert!(layout.open_limit - OPEN_IN_CHEVRON_WIDTH >= px(130.));
                }
                assert_eq!(layout.open_gap, if profile { px(6.) } else { px(9.) });
            }
        }
    }

    #[test]
    fn a_small_window_takes_the_screens_top_right_corner() {
        // A 1728 x 1117 pt screen with a 33 pt menu bar.
        let visible = Bounds { origin: point(px(0.), px(33.)), size: size(px(1728.), px(1084.)) };
        let frame = frame_in(visible, 0.);
        assert_eq!(frame, Bounds { origin: point(px(523.), px(53.)), size: size(px(1185.), px(832.)) });
    }

    #[test]
    fn windows_caption_fits_above_the_client_within_the_work_area() {
        // A 45-pixel caption at 150% DPI used to put the top of the window 15 pixels off screen.
        let visible = Bounds::new(point(px(-1280.), px(0.)), size(px(1280.), px(720.)));
        let client = frame_in(visible, 30.);
        assert_eq!(client.top() * 1.5 - px(45.), px(30.));
        assert_eq!(client.bottom(), frame_in(visible, 0.).bottom());
        assert_eq!(client.right(), visible.right() - px(20.));
    }

    #[test]
    fn an_unused_small_window_closes_after_its_lifetime_unless_kept() {
        let hour = std::time::Duration::from_secs(3600);
        assert!(!unused_too_long(hour / 2, 3600.));
        assert!(unused_too_long(hour, 3600.));
        assert!(!unused_too_long(hour * 100, 0.));
    }

    #[test]
    fn the_pill_shows_the_host() {
        assert_eq!(
            page_link::panel_address("http://openarc-parity.localhost:47731/green.html"),
            "openarc-parity.localhost"
        );
        assert_eq!(page_link::panel_address("about:blank"), "");
    }
}
