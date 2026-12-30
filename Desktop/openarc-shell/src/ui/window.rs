//! A browser window: the sidebar with the Space's tabs, the shown page, and the command bar over it.

use std::{collections::HashMap, rc::Rc, time::Duration};

use gpui::{
    AnyElement, App, Bounds, Context, DragMoveEvent, Entity, FocusHandle, Focusable, InteractiveElement as _,
    KeyBinding, MouseButton, MouseMoveEvent, NativeView, Pixels, Role, SharedString, Subscription, Task, Window,
    WindowBackgroundAppearance, WindowBounds, WindowHandle, WindowKind, WindowOptions, actions, anchored, deferred,
    div, point, prelude::*, px, size,
};

use crate::ui::settings::ts;
use crate::{
    engine::{PageCommand, PageEngine, PageEvent, PageId},
    platform::PageSurface,
    session::{Session, SessionStorage, TabId},
    ui::{
        command_bar::{self, CommandBar, CommandBarEvent, CommandBarMode, OpenKind, Suggestion},
        downloads, favicons, find_bar, loading_indicator,
        motion::{Animated, Curve},
        page_link, password_prompt, permission_prompt, space_theme,
        theme::{self, Theme},
    },
};

#[cfg(target_os = "macos")]
#[derive(PartialEq)]
struct WindowTheme {
    base: u32,
    current: Option<openarc_core::space_theme::CoreSpaceTheme>,
    incoming: Option<openarc_core::space_theme::CoreSpaceTheme>,
    progress: f32,
}

/// How long after a picked Space's page shows the pages start to slide to it: the slide waits 0.05 s from the pick,
/// most of which the tab switch takes before its page shows.
const SPACE_SLIDE_DELAY: Duration = Duration::from_millis(30);

actions!(
    openarc,
    [
        NewTab,
        OpenLocation,
        CloseTab,
        Reload,
        GoBack,
        GoForward,
        NextSpace,
        PreviousSpace,
        ToggleSidebar,
        Quit,
        FindInPage,
        CloseWindow,
        CopyUrl,
        CopyUrlAsMarkdown,
        StopLoading,
        ExitOrStop,
        NextTab,
        PreviousTab,
        ClearToday,
        TidyTodayTabs,
        UnpinTab,
        HideApp,
        HideOtherApps,
        ShowAllApps,
        MinimizeWindow,
        ZoomWindow,
        BringAllToFront,
        EnterFullScreen,
        RenameSpace,
        EditSpaceTheme,
        ToggleOpenPinnedTabs,
        NewFolder,
        DuplicateTab,
        RenameTab,
        RevealCurrentTab,
        ResetTab,
        CollapseAllFolders,
        ExpandAllFolders,
        ViewDownloads,
        ViewLibrary,
        ViewMedia,
        ManageSpaces,
        NewSpace,
        AddSplitView,
        CloseSplitPane,
        SeparateFromSplit,
        SeparateSplit,
        ToggleSplitOrientation,
        ExpandCurrentSplit,
        NewNote,
        NewNoteInSplitView,
        NewEasel,
        ViewEasels,
        EditBoost,
        ViewBoosts,
    ]
);

/// The small window launcher has its own field and can belong to another profile.
enum SuggestionOrigin {
    Window,
    Launcher { show_known_addresses: bool },
}

/// How long after the shell gave a page the keyboard another page's word that it has it is not a click there.
#[cfg(not(target_os = "macos"))]
const PAGE_TAKES_KEYBOARD: std::time::Duration = std::time::Duration::from_millis(200);

struct OpenDownloadsTray {
    view: Entity<downloads::DownloadsTray>,
    popup: Option<WindowHandle<downloads::DownloadsTray>>,
    _subscriptions: Vec<Subscription>,
}

struct OpenPasswordPrompt {
    page: PageId,
    /// The address of the form an offer to fill is for: the offer goes once the page leaves it. (An offer to keep a
    /// sign-in outlives the navigation the form's sending starts.)
    form_url: Option<String>,
    view: Entity<password_prompt::PasswordPrompt>,
    popup: Option<WindowHandle<password_prompt::PasswordPrompt>>,
    _subscription: Subscription,
}

/// Spaces ▸ a Space, and its Go to Space shortcut (Settings ▸ Shortcuts; ⌃1 to ⌃4 for the first four): selects the
/// Space with that id.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub struct SelectSpace(pub String);

/// Go to Sidebar Item: ⌘1 to ⌘8 show the tab at that place in the sidebar (`Some(0)` is the first), ⌘9 the last
/// (`None`); the Mac app keeps them as hidden Tabs menu items.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub struct GoToSidebarItem(pub Option<usize>);

/// Spaces ▸ Change Profile ▸ a profile, by its folder: the selected Space takes it.
#[derive(Clone, Debug, PartialEq, gpui::Action)]
#[action(namespace = openarc, no_json)]
pub struct ChangeSpaceProfile(pub String);

const SAVE_DELAY: Duration = Duration::from_millis(800);
/// How long after a failed save of the session the next try comes.
const SAVE_RETRY_DELAY: Duration = Duration::from_secs(5);
/// The control file's `save-failure on`: a session's saves fail as they do on a full disk, for the checks.
pub(super) static SAVES_REFUSED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
/// How long a page made under a note or an Easel waits for its empty page before it goes on to the address asked for.
const EDITOR_EXIT_TIMEOUT: Duration = Duration::from_secs(3);
/// The Mac app's setting that asks before a Space or tabs change profile (`confirmsProfileMoves`).
const CONFIRMS_PROFILE_MOVES: &str = "browser.settings.confirmsProfileMoves";

/// The Mac app's setting that shows each Space's title row above its pinned tabs (`showsSpaceHeader`).
const SHOWS_SPACE_HEADER: &str = "browser.settings.showsSpaceHeader";

/// Whether the Spaces show their title rows (the Space menu's Show/Hide Space Header), read as each window lays out.
fn shows_space_header() -> bool {
    openarc_native::defaults_bool(SHOWS_SPACE_HEADER, true)
}
const MAX_TAB_SUGGESTIONS: usize = 6;
/// The pinned sidebar starts sliding in this long after it is asked to show.
const SIDEBAR_SHOW_DELAY: std::time::Duration = std::time::Duration::from_millis(75);
/// How long the pointer rests on the leading edge before the hidden sidebar floats out.
const HOVER_SIDEBAR_DELAY: std::time::Duration = std::time::Duration::from_millis(70);
/// The floating sidebar's gap to the window's edges.
const HOVER_SIDEBAR_INSET: Pixels = px(5.);
/// The floating sidebar's corners.
const FLOATING_SIDEBAR_RADIUS: Pixels = px(12.);
/// How long a pinned floating sidebar's border takes to fade.
const SIDEBAR_PIN_BORDER_FADE: f64 = 0.16;
/// How far past the floating sidebar the pointer may stray before it goes.
const HOVER_SIDEBAR_SAFE_ZONE: Pixels = px(16.);

/// The window's shortcuts; `primary` is "cmd" on macOS and "ctrl" elsewhere.
/// The keys of a folder's or pinned tab's preview list: Up, Down and Escape.
pub fn folder_preview_key_bindings() -> Vec<KeyBinding> {
    folder_preview::key_bindings()
}

pub fn key_bindings(primary: &str) -> Vec<KeyBinding> {
    let alt = "alt";
    let mut bindings = sidebar::key_bindings();
    bindings.extend(FocusSplitPane::bindings());
    bindings.extend([
        KeyBinding::new(crate::ui::keys(format!("{primary}-t")), NewTab, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-l")), OpenLocation, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-w")), CloseTab, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-r")), Reload, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-[")), GoBack, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-]")), GoForward, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-{alt}-right")), NextSpace, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-{alt}-left")), PreviousSpace, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-s")), ToggleSidebar, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-9")), GoToSidebarItem(None), None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-q")), Quit, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-f")), FindInPage, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-e")), OpenExtensions, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-shift-c")), CopyUrl, None),
        KeyBinding::new(crate::ui::keys(format!("{primary}-alt-shift-c")), CopyUrlAsMarkdown, None),
    ]);
    bindings.extend((0..8).map(|index| {
        KeyBinding::new(crate::ui::keys(format!("{primary}-{}", index + 1)), GoToSidebarItem(Some(index)), None)
    }));
    bindings
}

/// Keeps the window's shortcuts from the page: a page can't swallow them.
fn reserve_shortcuts(view: &NativeView) {
    view.reserve_action::<NewTab>();
    view.reserve_action::<OpenLocation>();
    view.reserve_action::<CloseTab>();
    // After Peek closes, the underlying page gets the next key, including Restore.
    view.reserve_action::<menu_commands::RestoreLastClosedTab>();
    super::panel_actions::reserve_navigation(view);
    view.reserve_action::<NextSpace>();
    view.reserve_action::<PreviousSpace>();
    view.reserve_action::<ToggleSidebar>();
    view.reserve_action::<Quit>();
    view.reserve_action::<FindInPage>();
    view.reserve_action::<CloseWindow>();
    view.reserve_action::<CopyUrl>();
    view.reserve_action::<CopyUrlAsMarkdown>();
    view.reserve_action::<NextTab>();
    view.reserve_action::<PreviousTab>();
    view.reserve_action::<ClearToday>();
    view.reserve_action::<SelectSpace>();
    view.reserve_action::<GoToSidebarItem>();
    view.reserve_action::<FocusSplitPane>();
    // Chromium can consume the shifted punctuation and digits before AppKit sees the menu shortcut.
    #[cfg(target_os = "macos")]
    {
        view.reserve_action::<AddSplitView>();
        view.reserve_action::<CloseSplitPane>();
        view.reserve_action::<CaptureArea>();
        // A focused Ladybird view otherwise consumes Command-Y on a plain page.
        view.reserve_action::<menu_commands::ViewHistory>();
    }
    view.reserve_action::<crate::ui::tab_switcher::ShowNextTab>();
    view.reserve_action::<crate::ui::tab_switcher::ShowPreviousTab>();
    view.reserve_action::<crate::ui::tab_switcher::CancelTabSwitcher>();
    crate::ui::zoom::reserve(view);
    // Windows: the keys other browsers keep from pages there too (`standard_keys`).
    if cfg!(target_os = "windows") {
        view.reserve_action::<windows::NewWindow>();
        view.reserve_action::<windows::NewIncognitoWindow>();
    }
}

/// The engine assigns the same shortcut ids to every page, including Peek and small windows.
pub(super) fn dispatch_reserved_key(id: u32, window: &mut Window, cx: &mut App) {
    if let Some(keys) = cx.try_global::<super::page_shortcuts::PageShortcuts>()
        && let Some(action) = keys.action(id)
    {
        window.dispatch_action(action, cx);
    }
}

/// A queued callback from a different address must not displace the current page's warning.
fn record_security(stored: &mut Option<(String, i32)>, current: &str, url: String, level: Option<i32>) -> bool {
    if url != current {
        return false;
    }
    *stored = level.map(|level| (url, level));
    true
}

struct LivePage {
    #[cfg(target_os = "macos")]
    _colors: space_theme::sharing::Registration,
    page: PageId,
    surface: PageSurface,
    /// Scoped to the engine page and the exact address whose connection the engine checked.
    security: Option<(String, i32)>,
    /// Last navigation reported by this engine page, independent of the tab's requested address.
    history: PageHistory,
    /// Linux: gives the page the keyboard when the window focuses its slot. A native view does that itself
    /// on macOS and Windows.
    _focus: Option<Subscription>,
}

// X11 may focus a newly mapped owner after its popup. Without a native page
// there is nothing to cover the field, so keep it in the owner until needed.
fn command_bar_needs_popup(native_pages: bool, managed_linux: bool, showing_page: bool) -> bool {
    native_pages && (!managed_linux || showing_page)
}

/// Whether a page left the document of a password form: the form's address, the page's when the form was reported and
/// the page's now. A script that only changes the query or the fragment leaves the form in place.
fn password_form_left(frame: &str, form: &str, reported: Option<&str>, now: Option<&str>) -> bool {
    let document = |address: &str| address.split(['?', '#']).next().unwrap_or_default().to_owned();
    let now = now.map(document);
    // A frame's form has an address of its own; no frame means the page's.
    now != reported.map(document) || (frame.is_empty() && now.is_some_and(|now| now != document(form)))
}

/// A visible Chromium widget on Windows takes activation inside its constructor.
/// Show it on the message loop instead, where the popup's focus can be preserved.
fn defer_page_show(windows: bool, engine: &str, command_popup: bool) -> bool {
    windows && command_popup && engine == "chrome"
}

/// Diff all visible pages, including the focused pane. Hide pages that left the window,
/// then show newly visible ones with the selected page last. Showing a visible Chromium
/// widget again can activate it and send a focus event back from the other pane.
/// The note for a batch that sent `archived` tabs to the Archive.
fn archive_note(batch: &str, archived: usize) -> Option<&'static str> {
    match archived {
        0 => None,
        _ if batch == crate::session::CLEAR => Some("browser.toast.cleared_tabs"),
        1 => None,
        _ => Some("browser.toast.archived"),
    }
}

fn page_visibility_changes<'a>(
    previous: Option<PageId>,
    other_previous: &'a [PageId],
    selected: Option<PageId>,
    other_selected: &'a [PageId],
) -> impl Iterator<Item = (PageId, bool)> + 'a {
    let leaving = previous
        .into_iter()
        .chain(other_previous.iter().copied())
        .filter(move |id| Some(*id) != selected && !other_selected.contains(id));
    let entering = other_selected
        .iter()
        .copied()
        .chain(selected)
        .filter(move |id| Some(*id) != previous && !other_previous.contains(id));
    leaving.map(|id| (id, true)).chain(entering.map(|id| (id, false)))
}

#[derive(Default)]
struct PageHistory {
    address: String,
    provisional_blank: bool,
}

impl PageHistory {
    fn visit(&mut self, address: &str, chromium_loading: bool) -> bool {
        // Chromium on macOS can report the requested URL, about:blank,
        // then the same URL during a single load.
        self.provisional_blank = chromium_loading && address == "about:blank";
        if self.provisional_blank {
            return false;
        }
        if !address.starts_with("https://") && !address.starts_with("http://") {
            self.address.clear();
            return false;
        }
        if self.address == address {
            return false;
        }
        address.clone_into(&mut self.address);
        true
    }

    fn finish(&mut self) {
        if std::mem::take(&mut self.provisional_blank) {
            self.address.clear();
        }
    }
}

impl LivePage {
    fn new(
        page: PageId,
        surface: PageSurface,
        window: &mut Window,
        cx: &mut Context<BrowserWindow>,
        #[cfg(target_os = "macos")] colors: &space_theme::sharing::WindowColors,
    ) -> Self {
        let focus = cfg!(target_os = "linux").then(|| {
            cx.on_focus(&surface.focus_handle(cx), window, move |this, window, cx| {
                // After the frame that shows the page's window, which takes no focus before; and only while the
                // window is active, since a page taking focus can activate its window. Not while one of the
                // shell's dialogs shows: that frame can come late, after a page's next dialog (a prompt right
                // after its confirm) opened and took the keyboard, which the page would then take from it. The
                // same goes for a pop-up, as the capture card right after its overlay.
                let engine = this.engine.clone();
                let owner = cx.weak_entity();
                let focused = window.focused(cx);
                window.on_next_frame(move |window, cx| {
                    if let Some(dialog) = crate::ui::dialogs::shown_title() {
                        log::debug!("the keyboard stays with the dialog {dialog:?}, not page {page}");
                    } else if window.is_window_active()
                        && !crate::platform::keyboard_is_elsewhere(window)
                        && focused.is_some_and(|focus| focus.is_focused(window))
                        && owner.upgrade().is_some_and(|view| {
                            let view = view.read(cx);
                            view.command_bar.is_none()
                                && (!crate::platform::pages_cover_the_window() || view.tabs_by_page.contains_key(&page))
                        })
                    {
                        engine.set_focus(page, true);
                    }
                });
            })
        });
        Self {
            page,
            surface,
            security: None,
            history: PageHistory::default(),
            _focus: focus,
            #[cfg(target_os = "macos")]
            _colors: colors.attach(page),
        }
    }
}

/// The command bar while it is open, and where it shows.
struct OpenCommandBar {
    /// Only the untouched bar shown automatically when a window starts without a tab.
    startup: bool,
    bar: Entity<CommandBar>,
    mode: CommandBarMode,
    /// The address it opened from, whose place it takes; none for a bar centered over the page.
    anchor: Option<CommandBarAnchor>,
    focus_before: Option<FocusHandle>,
    /// The pop-up window that holds it where pages cover the browser window's own drawing.
    popup: Option<WindowHandle<CommandBar>>,
    #[cfg(target_os = "linux")]
    unmanaged_owner: Option<u64>,
    _subscriptions: Vec<Subscription>,
}

/// The address a click opened the command bar from: the sidebar's or the toolbar's.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum CommandBarAnchor {
    Sidebar,
    Toolbar,
}

/// The tab being dragged in the sidebar: its row as the pointer carries it, as wide as the row. `tabs` are the tabs
/// it carries: itself, or every tab picked with it.
#[derive(Clone)]
struct DraggedTab {
    incognito: bool,
    tab: TabId,
    tabs: Vec<TabId>,
    /// The window the tab was picked up in: let go in another one's list, the first of them shows there.
    source: gpui::EntityId,
    title: SharedString,
    url: String,
    width: Pixels,
    /// A Favorite's tile carries a preview of its own size and look.
    tile: Option<gpui::Size<Pixels>>,
}

/// A folder being dragged in the sidebar, with everything in it. The page shown stays.
#[derive(Clone)]
struct DraggedFolder {
    folder: String,
    title: SharedString,
    width: Pixels,
}

impl Render for DraggedFolder {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let theme = Theme::for_window(window);
        let preview = sidebar_drag::folder_preview(&self.title, self.width, &theme)
            .id("browser.sidebar.drag-preview")
            .accessibility_id("browser.sidebar.drag-preview")
            .role(Role::Image)
            .aria_label(self.title.clone());
        sidebar_drag::clip_to_sidebar(preview.into_any_element(), window)
    }
}

impl Render for DraggedTab {
    fn render(&mut self, window: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let _icons = favicons::private_scope(self.incognito);
        // Over the bar along the window's top the tab itself moves.
        if top_tabs::carries_tab() {
            return div().into_any_element();
        }
        let theme = Theme::for_window(window);
        let preview = match self.tile {
            Some(size) => sidebar_drag::tile_preview(&self.url, size, &theme),
            None => sidebar_drag::tab_preview(&self.title, &self.url, self.width, &theme),
        };
        let preview = preview
            .id("browser.sidebar.drag-preview")
            .accessibility_id("browser.sidebar.drag-preview")
            .role(Role::Image)
            .aria_label(self.title.clone());
        sidebar_drag::clip_to_sidebar(preview.into_any_element(), window).into_any_element()
    }
}

pub(crate) mod agent;
mod archive;
pub(crate) mod area_capture;
#[cfg(target_os = "macos")]
mod automation;
use area_capture::AreaCaptureHost as _;
mod bookmarks_bar;
pub(crate) mod boosts;
mod calendar;
use boosts::BoostsHost as _;
pub(crate) mod auto_archive;
mod list_commands;
pub(crate) use archive::adjacent;
pub(crate) use auto_archive::expiry_scheduling_state;
pub use list_commands::{
    AddBottomSplit, AddLeftSplit, AddRightSplit, AddTopSplit, MuteAllTabs, ShowMobileTabs, TranslatePage, UnmuteAllTabs,
};
mod chat_panel;
mod chat_view;
mod control;
mod developer_toolbar;
pub(crate) use chat_view::key_bindings as chat_view_key_bindings;
#[cfg(target_os = "macos")]
mod chrome_tab;
mod create;
mod devtools_dock;
mod download_history;
mod easels;
mod engine_switch;
mod exit;
pub use exit::Exit;
pub(crate) mod extensions;
pub(crate) mod favorite_numbers;
mod favorites_drag;
mod floating_panel;
mod folder_preview;
mod gesture_check;
mod header;
mod history;
mod import;
mod insecure_downloads;
mod issue;
mod library;
mod library_icon;
mod library_tray;
pub(crate) use library::trash_title;
pub(crate) use library_tray::relative_date;
mod file_viewer;
pub(super) mod link_status;
mod live;
mod mail;
mod max;
pub(crate) use devtools_dock::watch_unrequested as watch_unrequested_devtools;
pub(crate) use max::install as install_max;
pub(crate) mod media;
pub(crate) mod menu_commands;
mod mini_player;
mod mouse_buttons;
mod named_actions;
mod notes;
mod out_of_sight;
pub(crate) mod page_extras;
mod page_fullscreen;
mod page_menu;
mod page_note;
#[cfg(any(target_os = "linux", windows))]
pub(crate) mod page_select;
pub use page_extras::{
    BackToSearchResults, DescribeBoost, HideDistractingItems, HighlightSelection, ReopenClosedTab, WatchPage,
};
pub(crate) mod page_tools;
use page_tools::PageToolsHost as _;
mod asked_close;
mod peek;
mod row_title;
mod sad_tab;
pub(crate) mod screen_frames;
mod share;
mod side_panel;
mod sidebar;
mod sidebar_drag;
mod sidebar_drop;
mod sidebar_pick;
pub(crate) mod sidebar_width;
pub(crate) mod site_controls;
mod site_toolbar;
mod space_wheel;
pub(crate) use site_toolbar::TOOLBAR_KEY as SITE_TOOLBAR_KEY;
pub use site_toolbar::{CustomizeToolbar, ToggleBookmark, ToggleBookmarksBar, ToggleSiteToolbar};
mod title_strip;
mod toolbar_customize;
mod translation;
pub(crate) use translation::reset_choices as reset_translation_choices;

pub use area_capture::CaptureArea;
pub use calendar::JoinMeeting;
pub use engine_switch::OpenPageInOtherEngine;
#[cfg(target_os = "macos")]
pub(crate) use engine_switch::carry_cookies;
pub(crate) use engine_switch::reapply_site_engines;
pub use page_tools::{SummarizePage, ToggleReader, ToggleSiteDarkMode, ToggleVideoViewer};
pub use site_controls::OpenExtensions;
mod web_app_install;
pub use web_app_install::InstallCurrentSiteAsApp;
#[cfg(windows)]
pub(crate) use web_app_install::browser_program;
mod webkit_addons;
pub use webkit_addons::{AddAddonToWebKitPages, RemoveWebKitAddon};
#[cfg(target_os = "macos")]
pub(crate) use webkit_addons::{check_addon_updates, start_addon_updates};
mod plugins;
mod portrait;
mod split;
mod split_focus;
pub use portrait::CaptureInPortraitMode;
pub(crate) use split_focus::FocusSplitPane;
mod scroll_gestures;
mod swipes;
mod switcher;
pub(crate) mod tab_share;
mod tab_sleep;
pub(crate) mod top_tabs;
mod undo;
mod update_toast;
mod whats_new_card;
pub(crate) mod window_drag;
pub mod windows;

impl crate::ui::tooltip::HasTooltips for BrowserWindow {
    fn tooltips(&mut self) -> &mut crate::ui::tooltip::Tooltips {
        &mut self.tooltips
    }
}

// A keystroke interceptor receives events for every window of the app.
fn popup_escape(key: &gpui::Keystroke, target: gpui::WindowId, owner: gpui::WindowId, popup: gpui::WindowId) -> bool {
    (target == owner || target == popup) && key.key == "escape" && !key.modifiers.modified()
}

impl BrowserWindow {
    /// A button's hover callback ([`chrome_button::chrome_button_hovered`]) that shows its tooltip. It updates the
    /// window itself, so it runs outside the window's update (an element's plain `on_hover`); a `cx.listener` calls
    /// [`crate::ui::tooltip::hover`] instead, since a second update of the window panics.
    pub(super) fn button_tooltip(
        &self,
        id: impl Into<SharedString>,
        content: crate::ui::tooltip::TooltipContent,
        cx: &mut Context<Self>,
    ) -> impl Fn(&bool, &mut Window, &mut gpui::App) + 'static {
        let browser = cx.entity().downgrade();
        let id = id.into();
        move |hovered, window, cx| {
            browser
                .update(cx, |this, cx| {
                    // A sliding button can pass under the pointer and unmount before hover-out.
                    if *hovered && !this.sidebar_docked() && this.sidebar_hidden.is_running() {
                        return;
                    }
                    crate::ui::tooltip::hover(
                        this,
                        id.clone(),
                        crate::ui::tooltip::TooltipTarget::Button,
                        content.clone(),
                        *hovered,
                        window,
                        cx,
                    )
                })
                .ok();
        }
    }
}

/// A panel's inner edge. Each panel owns its hover timer and snaps to its own default.
#[derive(Default)]
struct ResizeHandle {
    highlighted: bool,
    hover_task: Option<Task<()>>,
    snapped: bool,
}

impl ResizeHandle {
    fn snap_width(&mut self, proposed: Pixels, default: Pixels) -> Pixels {
        let snap = (proposed - default).abs() <= theme::SIDEBAR_SNAP_THRESHOLD;
        if snap
            && !self.snapped
            && cfg!(target_os = "macos")
            && !cfg!(test)
            && crate::ui::settings::prefs::flag(crate::ui::settings::prefs::key::HAPTIC_FEEDBACK, true)
        {
            openarc_native::haptic_alignment();
        }
        self.snapped = snap;
        if snap { default } else { proposed }
    }

    fn render(
        &self,
        id: &'static str,
        line_center: Pixels,
        theme: &Theme,
        dragging: bool,
        state: fn(&mut BrowserWindow) -> &mut Self,
        cx: &mut Context<BrowserWindow>,
    ) -> gpui::Stateful<gpui::Div> {
        div()
            .id(id)
            .role(Role::Splitter)
            .cursor_col_resize()
            .when(self.highlighted || dragging, |edge| {
                edge.child(
                    div()
                        .absolute()
                        .left(line_center - px(1.))
                        .top(theme::SIDEBAR_OUTER_PADDING)
                        .bottom(theme::SIDEBAR_OUTER_PADDING)
                        .w(px(2.))
                        .bg(if self.highlighted && !dragging {
                            theme.resize_handle_hover
                        } else {
                            theme.resize_handle
                        }),
                )
            })
            .on_hover(cx.listener(move |this, hovered: &bool, window, cx| {
                if *hovered && !dragging && crate::agent::shows_hover(window) {
                    state(this).hover_task = Some(cx.spawn(async move |this, cx| {
                        cx.background_executor().timer(std::time::Duration::from_millis(500)).await;
                        this.update(cx, |this, cx| {
                            state(this).highlighted = true;
                            cx.notify();
                        })
                        .ok();
                    }));
                } else {
                    state(this).hover_task = None;
                    state(this).highlighted = false;
                    cx.notify();
                }
            }))
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum QuitIntent {
    Exit,
    #[cfg(not(target_os = "macos"))]
    InstallUpdate,
    ChangeEngine,
    ClearLadybird,
}

impl QuitIntent {
    fn restarts(self) -> bool {
        matches!(self, Self::ChangeEngine | Self::ClearLadybird)
    }
}

pub struct BrowserWindow {
    #[cfg(target_os = "macos")]
    form_prompt: Option<crate::ui::forms::Prompt>,
    session: Session,
    storage: Option<Rc<dyn SessionStorage>>,
    engine: Rc<dyn PageEngine>,
    pages: HashMap<TabId, LivePage>,
    tabs_by_page: HashMap<PageId, TabId>,
    /// Surfaces of closed tabs, kept until their pages finish closing.
    closing: HashMap<PageId, PageSurface>,
    /// Pages the person closes, while they may still ask to stay (`asked_close.rs`).
    asked_closes: HashMap<PageId, asked_close::Asked>,
    /// Pages made under a note or an Easel, by the address each goes to once that empty page has loaded, so Back
    /// comes to the note or the Easel again, as the Mac app's empty page under them gives it; and whether the page
    /// is at the note's or the Easel's address yet (a new page reports its first empty document before it).
    editor_exits: HashMap<PageId, (String, bool)>,
    /// Untrimmed input for ranking suggestions in the window.
    command_bar_field: String,
    /// The window profile's extensions and the ones pinned beside Copy Link, read again as the window comes forward.
    extensions: Vec<crate::extensions::Extension>,
    pinned_extensions: Vec<crate::extensions::Extension>,
    /// Open Extensions held: when the last ⌘E came, the pinned extension it opened (none: the control center), and
    /// whether Command was let go since.
    extension_cycle: Option<(crate::clock::Instant, Option<String>)>,
    extension_cycle_released: bool,
    /// The open extension action's panel.
    extension_popup: Option<(String, gpui::AnyWindowHandle)>,
    /// The control file distinguishes Escape from losing focus as a background panel is targeted.
    extension_popup_escaped: bool,
    /// The extension whose panel a click outside it just closed: its own button's click must not show it again.
    extension_popup_dismissed: Option<(String, site_controls::PressDismissal)>,
    page_languages: HashMap<TabId, String>,
    private_translation_choices: Option<String>,
    translation_fallbacks: HashMap<TabId, Task<()>>,
    translation_watches: HashMap<TabId, Task<()>>,
    calendars: HashMap<TabId, calendar::CalendarRead>,
    mail_reads: mail::MailReads,
    /// Live folders: the round under way, and when the last one began.
    live_fetch: Option<live::LiveFetch>,
    live_refreshed: Option<crate::clock::Instant>,
    shown_page: Option<PageId>,
    #[cfg(target_os = "macos")]
    chrome_tab: chrome_tab::ChromeTab,
    command_bar: Option<OpenCommandBar>,
    /// Change Icon's picker while it shows, and the tab it picks for.
    icon_picker: Option<(gpui::WindowHandle<crate::ui::icon_picker::IconPicker>, String)>,
    /// Edit Theme Color's editor while it shows, and the Space it edits.
    theme_editor: Option<(gpui::WindowHandle<crate::ui::theme_editor::ThemeEditor>, String)>,
    tooltips: crate::ui::tooltip::Tooltips,
    /// Folder and recent-pages previews on hover (`folder_preview`).
    link_previews: folder_preview::LinkPreviews,
    /// Copy Link just copied: its button shows a check for 1.2 s.
    link_copied: Option<Task<()>>,
    /// The pointer over the sidebar in the key window: the address row shows its actions.
    sidebar_hovered: bool,
    /// How far the address row's actions have faded in.
    address_actions: Animated,
    /// The address row's prompt or address sliding into place, 0 to 1; whether the row showed the search prompt in
    /// this render, and in the render before, when it showed at all.
    address_slide: Animated,
    address_placeholder: Option<bool>,
    address_placeholder_before: Option<bool>,
    /// The divider's Clear: how far it has come, its arrow, its hover color; and the shown tab a first Clear left.
    clear_shown: Animated,
    clear_arrow: Animated,
    clear_hover: Animated,
    clear_kept: Option<sidebar::KeptAfterClear>,
    /// The pinned tab away from its page whose icon the pointer is over, and each row's caption.
    pinned_icon_hovered: Option<TabId>,
    /// When the sidebar's empty place took the first click of a double click.
    empty_place_pressed: Option<crate::clock::Instant>,
    /// The tab a plain press showed at once, whose release then does nothing more (`select_on_press`).
    selected_on_press: Option<TabId>,
    /// The tab shown before that press, which comes back while the pressed tab is dragged past the sidebar.
    shown_before_press: Option<TabId>,
    row_captions: HashMap<TabId, Animated>,
    /// Tabs whose page makes sound now, and tabs silenced.
    audible: std::collections::HashSet<TabId>,
    muted: std::collections::HashSet<TabId>,
    /// Tabs whose renderer went away (`window/sad_tab.rs`).
    crashes: sad_tab::Crashes,
    /// The update toast over the dock (`window/update_toast.rs`).
    update_toast: update_toast::UpdateToastState,
    /// The "See what's new" card above them (`window/whats_new_card.rs`).
    whats_new_card: whats_new_card::WhatsNewCardState,
    /// Developer Tools docked beside their page (`window/devtools_dock.rs`).
    docked_devtools: devtools_dock::DockedDevTools,
    /// An extension's side panel beside the page (`window/side_panel.rs`).
    side_panels: side_panel::SidePanels,
    /// The chat panel on the edge across from the sidebar (`window/chat_panel.rs`).
    chat_panel: chat_panel::ChatPanel,
    /// What the tabs play, and the mini players above the dock (`window/mini_player.rs`).
    tab_media: crate::media::TabMedia,
    /// Background tabs that unloaded or froze.
    tab_sleep: tab_sleep::TabSleep,
    mini_players: mini_player::MiniPlayers,
    /// This window, for what a pop-up of its own does to it.
    window_handle: Option<gpui::AnyWindowHandle>,
    sidebar_visible: bool,
    /// 0 with the sidebar beside the page, 1 with it gone; moves between them.
    sidebar_hidden: Animated,
    /// The tabs along the window's top, when Settings puts them there.
    top_tabs: top_tabs::TopTabs,
    /// The window's background as last set: blurred (Settings' blurred background) and dark, or solid.
    background_mode: Option<(bool, bool, bool)>,
    /// How often the blurred background went away behind the shell's back ([`Self::note_lost_blur`]).
    blur_losses: u8,
    #[cfg(target_os = "macos")]
    window_theme: Option<(WindowTheme, bool)>,
    #[cfg(target_os = "macos")]
    page_colors: space_theme::sharing::WindowColors,
    /// The window's blurred background under the floating sidebar (macOS): a material view over the page.
    #[cfg(target_os = "macos")]
    floating_material: Option<(openarc_native::MaterialView, NativeView)>,
    #[cfg(target_os = "macos")]
    chat_material: Option<(openarc_native::MaterialView, NativeView)>,
    /// The floating sidebar being pinned: where it floated from the sidebar's edge as it began, while it moves into
    /// its place with the floating sidebar's corners and background, and its border fading (1 to 0).
    sidebar_pin: Option<(Pixels, Animated)>,
    /// The hidden sidebar floating out over the page while the pointer is at the window's leading edge, as AppKit's
    /// hover sidebar: 0 away, 1 out.
    hover_sidebar: Animated,
    /// The pointer rests on the leading edge; the sidebar comes out after `HOVER_SIDEBAR_DELAY`.
    hover_sidebar_task: Option<Task<()>>,
    /// Pages' permission requests, oldest first, and the prompt showing the shown page's first one (with its pop-up
    /// window where pages cover the window).
    permissions: permission_prompt::Permissions,
    /// Asking to keep a sign-in or to fill a kept one, over the page it is for.
    password_prompt: Option<OpenPasswordPrompt>,
    /// The selected profile's downloads, newest first, and the tray that lists them.
    download_history: Entity<download_history::Histories>,
    download_profile: String,
    downloads: Vec<download_history::Row>,
    downloads_tray: Option<OpenDownloadsTray>,
    /// The Library button's picture: a box whose star stands up on hover.
    library_glyph: crate::ui::library_glyph::LibraryGlyph,
    /// The downloads tray the Library button's hover shows above it.
    library_tray: library_tray::LibraryTray,
    /// The Library in the sidebar's place (`window/library.rs`).
    library: library::LibraryState,
    archive_window: Option<WindowHandle<archive::ArchiveWindow>>,
    /// The +'s menu while it shows (`window/create.rs`).
    create_menu: Option<gpui::WindowHandle<crate::ui::floating_menu::FloatingMenu>>,
    /// The press of the + that closed its menu, which its click must not show again.
    create_menu_dismissed: site_controls::PressDismissal,
    /// A Space being set up on the page after the last one.
    space_draft: Option<create::SpaceDraft>,
    /// Return in the new Space's name: it is created at the next render.
    pending_space_commit: bool,
    /// A two-finger swipe over the Spaces' pages (`window/sidebar.rs`), and where the pages were laid out in the
    /// frame drawn last with their distance from one to the next (`None` in a frame without them).
    pager_swipe: Option<sidebar::PagerSwipe>,
    pager_frame: Rc<std::cell::Cell<Option<(gpui::Bounds<Pixels>, f32)>>>,
    /// The trackpad gesture under way in the window, for its swipes (`window/swipes.rs`).
    touch: scroll_gestures::Touch,
    /// Gestures a check plays into the window now, the frames it records, and what the last frame laid out
    /// (`window/gesture_check.rs`).
    gestures_playing: usize,
    gesture_record: Option<gesture_check::GestureRecord>,
    motion_trace: Option<gesture_check::MotionTrace>,
    page_layout: Option<gesture_check::PageLayout>,
    /// The circle with a plus that a swipe past the last Space fills (`window/create.rs`).
    space_pull: create::SpacePull,
    /// The pages' top following the address row and the Favorites as the new Space's page hides or shows them,
    /// and whether that page showed at the last render.
    pager_drop: Animated,
    pager_was_creating: Option<bool>,
    /// Split View (`window/split.rs`): the divider held, the panes' area in the window, the pages the panes show
    /// besides the focused one, and Add Split View's tab waiting for the command bar's page.
    split_divider: Option<(String, usize)>,
    split_area: Option<gpui::Bounds<Pixels>>,
    pane_pages: Vec<PageId>,
    pending_split_anchor: Option<String>,
    /// The page opened from a pair of empty panes and the other pane waiting for a click.
    vacant_split: Option<split::VacantSplit>,
    /// Where Add Split View on a side puts the page the command bar opens: before or after the shown one, and how a
    /// new Split View lies.
    pending_split_place: Option<split::SplitPlace>,
    /// The sidebar tabs held now (the held one, or the tabs picked with it): let go outside the window, they go to
    /// another window or a new one.
    tab_drag: Option<Vec<TabId>>,
    /// The tab shown before a single held tab took its place, which comes back while it is past the sidebar.
    tab_before_drag: Option<TabId>,
    /// The tabs picked together in the sidebar with Command- and Shift-clicks (`window/sidebar_pick.rs`).
    sidebar_pick: openarc_core::sidebar_selection::CoreSidebarPick,
    /// The Favorites' tiles moving and the grid's height while tabs are dragged over them.
    favorites_motion: favorites_drag::FavoritesMotion,
    /// Expand Current Split: the pane shown alone while its Split View stays.
    expanded_split_pane: Option<String>,
    /// A pane held by its grip, and the pane it would land on.
    pane_drag: Option<(String, Option<String>)>,
    /// A sidebar tab held over the page: where it would join it.
    page_drop: Option<split::PageDrop>,
    page_aside: split::PageAside,
    /// The tab switcher while Control is held after Control-Tab, and the pictures of the tabs it shows.
    tab_switcher: Option<crate::ui::tab_switcher::TabSwitcher>,
    tab_previews: switcher::TabPreviews,
    /// Tabs whose page another window took while this one showed it, with the page's picture once it comes: the
    /// window shows it faded until the tab is picked here again (`windows.rs`).
    moved_pages: HashMap<String, Option<std::sync::Arc<gpui::RenderImage>>>,
    /// This window's Peek cards by owner tab.
    peek: peek::PeekState,
    /// The file viewer over the window, while a download shows in it.
    file_viewer: file_viewer::FileViewerState,
    /// Follows the window's activation: tabs count as viewed only while it is active.
    _activation: Option<Subscription>,
    /// The person cannot see the window's page (`out_of_sight.rs`).
    out_of_sight: bool,
    sight_check: Option<gpui::Task<()>>,
    /// The profile's notes, and the editors of the note tabs on screen (`window/notes.rs`).
    notes: crate::notes::NotesStore,
    notes_state: notes::NotesState,
    history_tabs: HashMap<String, history::HistoryTab>,
    /// The app's Easels, and the editors of the Easel tabs on screen (`window/easels.rs`).
    easels: std::rc::Rc<std::cell::RefCell<crate::easels::EaselStore>>,
    easels_state: easels::EaselsState,
    /// The app's Boosts, and the editor and zapping of this window (`window/boosts.rs`).
    boosts: std::rc::Rc<std::cell::RefCell<crate::boosts::BoostStore>>,
    boosts_state: boosts::BoostsState,
    /// Instant answers, Recently Closed, Notify Me, Handoff (`window/page_extras.rs`).
    page_extras: page_extras::PageExtrasState,
    /// Max's Apple Intelligence features (`window/max.rs`).
    max: max::MaxState,
    /// The address of the link under the pointer, at the page's bottom corner (`window/link_status.rs`).
    link_status: link_status::LinkStatus,
    /// The site control center and the page tools its keys run.
    site_controls: site_controls::SiteControlsState,
    /// Capture in Portrait Mode's card (`window/portrait.rs`).
    portrait: Option<portrait::PortraitCard>,
    web_app_install: web_app_install::WebAppInstallState,
    /// The site toolbar and the bookmarks bar over the page (`site_toolbar`, `bookmarks_bar`).
    bars: site_toolbar::Bars,
    area_capture: area_capture::AreaCaptureState,
    page_tools: page_tools::PageToolsState,
    /// What the app menus were last set for.
    menu_state: Option<super::app_menu::MenuState>,
    window_title: String,
    /// The Space pages' position, in pages: the selected Space's index at rest.
    space_pager: Animated,
    /// The theme shown before, fading out under the one shown now: the Space selected before, or the new Space's.
    theme_from: Option<Option<openarc_core::space_theme::CoreSpaceTheme>>,
    theme_fade: Animated,
    /// A page in fullscreen through the Fullscreen API fills the window alone.
    page_fullscreen: page_fullscreen::PageFullscreen,
    /// The sidebar's width this frame (`window/sidebar_width.rs`).
    sidebar_width: Pixels,
    sidebar_sizing: sidebar_width::SidebarSizing,
    /// The sidebar stands at the window's right edge (Settings ▸ Appearance ▸ Sidebar Position), as of the last render.
    sidebar_on_right: bool,
    /// When each loading tab started loading: Stop replaces Reload after a moment.
    loading_since: HashMap<TabId, crate::clock::Instant>,
    loading_indicator: loading_indicator::LoadingIndicator,
    /// Find in page, while it shows.
    /// The find bar, its subscription, and the pop-up window it shows in where pages cover the window.
    find_bar: Option<(Entity<find_bar::FindBar>, Subscription, Option<WindowHandle<find_bar::FindBar>>)>,
    /// What the page's Escape watch for Exit reads, once it started.
    exit_watch: Option<std::rc::Rc<exit::ExitWatch>>,
    /// The search engine's suggestions and the text they answer.
    remote_suggestions: Option<(String, Vec<String>)>,
    remote_task: Option<Task<()>>,
    /// Each sidebar row's place in its Space's list, by Space and row.
    row_places: HashMap<String, sidebar::RowPlace>,
    /// Each Space's list of rows, scrolled, and the tab Reveal Tab in Sidebar brings into view there next.
    sidebar_scroll: HashMap<String, gpui::ScrollHandle>,
    /// Each Space's list's elastic edges.
    sidebar_elastic: HashMap<String, scroll_gestures::ElasticScroll>,
    reveal_tab: Option<TabId>,
    /// Where the pointer took the sidebar's resize handle, and the width then.
    resize_grab: Option<(Pixels, Pixels)>,
    /// The curve rows move on after a folder closed or opened, and since when.
    row_curve: Option<(Curve, crate::clock::Instant)>,
    /// Command held alone: the wait before the Favorites show their numbers, and whether they show.
    command_hold: Option<gpui::Task<()>>,
    favorite_numbers: bool,
    /// A tab dragged over the sidebar: the selected Space's rows it can land among, where it would land there, and
    /// the Space whose title it is over, which lights.
    drop_rows: Vec<sidebar_drop::DropRow>,
    empty_today_top: Option<f32>,
    sidebar_drop: Option<sidebar_drop::DropProposal>,
    space_drop_lit: Option<String>,
    /// The dock icon a dragged tab rests on, and the timer that shows its Space.
    dock_drop: Option<(String, Task<()>)>,
    /// A Space's icon held in the dock and moved sideways to reorder the Spaces.
    space_drag: Option<mouse_buttons::SpaceDrag>,
    dock_scroll: gpui::ScrollHandle,
    /// Selection, count and available width at the last reveal. Manual scrolling keeps its place between changes.
    dock_layout: Option<(usize, usize, Pixels)>,
    /// A mouse's sideways scrolling over the sidebar, toward the next Space.
    sidebar_wheel: mouse_buttons::SidebarWheel,
    /// The release that ended a Space icon's drag: its click selects no Space.
    space_drag_released: bool,
    /// A sidebar drag's autoscroll, Space switching in the side margins, and the split it offers (`sidebar_drag`).
    drag_extras: sidebar_drag::SidebarDragExtras,
    /// The note at the window's top trailing corner after a page tool or a copied capture.
    page_note: page_note::PageNoteState,
    /// The rotation and hover reveal of each Space's pinned-section chevron.
    pinned_disclosure: HashMap<String, (Animated, Animated)>,
    /// How far each folder's icon is open.
    folder_openness: HashMap<String, Animated>,
    /// The Spaces whose rows have been laid out once.
    laid_out_spaces: std::collections::HashSet<String>,
    /// The sidebar row under the pointer, by its accessibility id.
    hovered_row: Option<String>,
    /// The split row's chip under the pointer, by its accessibility id; its row is `hovered_row`.
    hovered_chip: Option<SharedString>,
    /// A row shown by the control file's hover command in an inactive window on the test display.
    controlled_hover: Option<String>,
    /// Where the pointer was when a drag ended: the rows show no hover and open no preview until it moves from there,
    /// as AppKit's tracking areas stay still after a dragging session (`window/sidebar.rs`, `row_hovered`).
    hover_rest: Option<gpui::Point<Pixels>>,
    /// Where the pointer was at its last move, and when; and when the list last scrolled under it: a row that comes
    /// under a resting pointer takes no hover until it moves, as AppKit's tracking areas report only movement, and
    /// AppKit's rows follow a still pointer as the list scrolls (`window/sidebar.rs`).
    pointer_moved: Option<(gpui::Point<Pixels>, crate::clock::Instant)>,
    /// Whether that move was movement over the rows: the first move event after the window's activation changed (a
    /// sheet closed over it, the window came forward) only reports where the pointer is.
    pointer_moving: bool,
    pointer_after_activation: bool,
    pointer_scrolled: Option<crate::clock::Instant>,
    /// When a row's close button closed its tab: the rows sliding up under the still pointer take its hover, as
    /// AppKit's rows moving under it do.
    closed_under_pointer: Option<crate::clock::Instant>,
    /// A drag was under way at the last render.
    was_dragging: bool,
    /// The link preview a row's hover asked for while the hover rested, asked for again once the pointer moves.
    rested_preview: Option<(folder_preview::PreviewSource, SharedString)>,
    /// The tab whose title is being renamed in its row.
    renaming: Option<sidebar::Renaming>,
    resizing_sidebar: bool,
    /// The header's buttons in the window's strip, drawn over the open rail this frame.
    lifted_header: Option<AnyElement>,
    sidebar_handle: ResizeHandle,
    /// The interface theme put in effect last that this window took its sidebar width from
    /// (`interface_theme::generation`).
    theme_generation: u64,
    focus_handle: FocusHandle,
    /// The tab `show_current_tab` last gave the keyboard: shown again, it leaves the keyboard where it is.
    keyboard_tab: Option<String>,
    /// A field lost the keyboard to another window: the page takes it when this one is active again.
    page_awaits_keyboard: bool,
    /// Windows and Linux: the page the shell gave the keyboard last, and when. Chrome says around then that the page
    /// left has it too.
    #[cfg(not(target_os = "macos"))]
    page_taking_keyboard: Option<(PageId, crate::clock::Instant)>,
    save_task: Option<Task<()>>,
    /// This window’s events for the shared session log. Private windows record nothing.
    journal: issue::Journal,
    /// Whether the last save of the session failed; it is tried again, and sync waits for it.
    save_watch: crate::sync::SaveWatch,
    renders: u64,
    /// Its place among the app's windows (`window/windows.rs`).
    windows: windows::WindowRole,
    _events: Task<()>,
}

impl BrowserWindow {
    pub fn new(
        session: Session,
        storage: Option<Rc<dyn SessionStorage>>,
        engine: Rc<dyn PageEngine>,
        events: async_channel::Receiver<PageEvent>,
        opening: windows::Opening,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Self {
        cx.on_release(|this, cx| {
            this.close_peeks(cx);
            this.dispose_file_viewer(cx);
        })
        .detach();
        let events = crate::ui::window::windows::listen(
            events,
            engine.clone(),
            window,
            cx,
            Self::owns_page,
            Self::handle_page_event,
        );
        let mut session = session;
        if !opening.additional
            && let Some(storage) = &storage
        {
            session.set_today_groups(storage.load_today_groups());
        }
        let notes = crate::notes::NotesStore::new(storage.clone());
        let mut this = Self {
            notes,
            notes_state: Default::default(),
            history_tabs: Default::default(),
            easels: std::rc::Rc::new(std::cell::RefCell::new(crate::easels::EaselStore::new(
                if opening.incognito || opening.blank { None } else { crate::easels::directory() },
            ))),
            easels_state: Default::default(),
            boosts: if opening.incognito {
                std::rc::Rc::new(std::cell::RefCell::new(crate::boosts::BoostStore::with(Vec::new(), false)))
            } else {
                crate::boosts::shared()
            },
            boosts_state: Default::default(),
            page_extras: Default::default(),
            max: Default::default(),
            link_status: Default::default(),
            site_controls: Default::default(),
            portrait: None,
            web_app_install: Default::default(),
            bars: Default::default(),
            area_capture: Default::default(),
            page_tools: Default::default(),
            session,
            storage,
            engine,
            pages: HashMap::new(),
            tabs_by_page: HashMap::new(),
            closing: HashMap::new(),
            asked_closes: HashMap::new(),
            editor_exits: HashMap::new(),
            command_bar_field: String::new(),
            extensions: Vec::new(),
            pinned_extensions: Vec::new(),
            extension_cycle: None,
            extension_cycle_released: false,
            extension_popup: None,
            extension_popup_escaped: false,
            extension_popup_dismissed: None,
            page_languages: HashMap::new(),
            private_translation_choices: None,
            translation_fallbacks: HashMap::new(),
            translation_watches: HashMap::new(),
            calendars: HashMap::new(),
            mail_reads: mail::MailReads::default(),
            live_fetch: None,
            live_refreshed: None,
            shown_page: None,
            #[cfg(target_os = "macos")]
            chrome_tab: Default::default(),
            command_bar: None,
            icon_picker: None,
            theme_editor: None,
            window_handle: None,
            tooltips: Default::default(),
            link_previews: Default::default(),
            sidebar_hovered: false,
            link_copied: None,
            address_actions: Animated::new(0.),
            address_slide: Animated::new(1.),
            address_placeholder: None,
            address_placeholder_before: None,
            clear_shown: Animated::new(0.),
            clear_arrow: Animated::new(0.),
            clear_hover: Animated::new(0.),
            clear_kept: None,
            pinned_icon_hovered: None,
            empty_place_pressed: None,
            selected_on_press: None,
            shown_before_press: None,
            row_captions: HashMap::new(),
            audible: Default::default(),
            muted: Default::default(),
            crashes: Default::default(),
            update_toast: Default::default(),
            whats_new_card: Default::default(),
            docked_devtools: Default::default(),
            side_panels: Default::default(),
            chat_panel: Default::default(),
            tab_media: Default::default(),
            tab_sleep: Default::default(),
            mini_players: Default::default(),
            sidebar_visible: true,
            sidebar_hidden: Animated::new(if crate::ui::settings::prefs::tabs_on_top() { 1. } else { 0. }),
            top_tabs: top_tabs::TopTabs::default(),
            background_mode: None,
            blur_losses: 0,
            #[cfg(target_os = "macos")]
            window_theme: None,
            #[cfg(target_os = "macos")]
            page_colors: Default::default(),
            #[cfg(target_os = "macos")]
            floating_material: None,
            #[cfg(target_os = "macos")]
            chat_material: None,
            sidebar_pin: None,
            hover_sidebar: Animated::new(0.),
            hover_sidebar_task: None,
            menu_state: None,
            _activation: None,
            out_of_sight: false,
            sight_check: None,
            #[cfg(target_os = "macos")]
            form_prompt: None,
            permissions: permission_prompt::Permissions::new(cx, |owner| &mut owner.permissions),
            password_prompt: None,
            download_history: Self::download_history(opening.incognito, cx),
            download_profile: String::new(),
            downloads: Vec::new(),
            downloads_tray: None,
            library_glyph: Default::default(),
            library_tray: Default::default(),
            library: Default::default(),
            archive_window: None,
            create_menu: None,
            create_menu_dismissed: Default::default(),
            space_draft: None,
            pending_space_commit: false,
            pager_swipe: None,
            pager_frame: Default::default(),
            touch: Default::default(),
            gestures_playing: 0,
            gesture_record: None,
            motion_trace: None,
            page_layout: None,
            space_pull: Default::default(),
            pager_drop: Animated::new(0.),
            pager_was_creating: None,
            split_divider: None,
            split_area: None,
            pane_pages: Vec::new(),
            pending_split_anchor: None,
            vacant_split: None,
            pending_split_place: None,
            tab_drag: None,
            tab_before_drag: None,
            sidebar_pick: Default::default(),
            favorites_motion: Default::default(),
            expanded_split_pane: None,
            pane_drag: None,
            page_drop: None,
            page_aside: Default::default(),
            tab_switcher: None,
            tab_previews: Default::default(),
            moved_pages: HashMap::new(),
            peek: Default::default(),
            file_viewer: Default::default(),
            window_title: String::new(),
            space_pager: Animated::new(0.),
            theme_from: None,
            theme_fade: Animated::new(1.),
            page_fullscreen: Default::default(),
            sidebar_width: theme::SIDEBAR_WIDTH,
            sidebar_sizing: sidebar_width::SidebarSizing::new(sidebar_width::SidebarSize::load()),
            sidebar_on_right: crate::ui::settings::prefs::sidebar_on_right(),
            loading_since: HashMap::new(),
            hovered_row: None,
            hovered_chip: None,
            controlled_hover: None,
            hover_rest: None,
            pointer_moved: None,
            pointer_moving: false,
            pointer_after_activation: false,
            pointer_scrolled: None,
            closed_under_pointer: None,
            was_dragging: false,
            rested_preview: None,
            renaming: None,
            row_places: HashMap::new(),
            sidebar_scroll: HashMap::new(),
            sidebar_elastic: HashMap::new(),
            reveal_tab: None,
            row_curve: None,
            command_hold: None,
            favorite_numbers: false,
            resize_grab: None,
            drop_rows: Vec::new(),
            empty_today_top: None,
            sidebar_drop: None,
            space_drop_lit: None,
            dock_drop: None,
            space_drag: None,
            dock_scroll: gpui::ScrollHandle::new(),
            dock_layout: None,
            sidebar_wheel: Default::default(),
            space_drag_released: false,
            drag_extras: Default::default(),
            page_note: Default::default(),
            folder_openness: HashMap::new(),
            pinned_disclosure: HashMap::new(),
            laid_out_spaces: Default::default(),
            remote_suggestions: None,
            find_bar: None,
            exit_watch: None,
            loading_indicator: Default::default(),
            remote_task: None,
            resizing_sidebar: false,
            lifted_header: None,
            sidebar_handle: ResizeHandle::default(),
            // A theme already in effect leaves the window's own width, as the Mac app's windows keep theirs.
            theme_generation: {
                crate::ui::interface_theme::current();
                crate::ui::interface_theme::generation()
            },
            focus_handle: cx.focus_handle(),
            keyboard_tab: None,
            page_awaits_keyboard: false,
            #[cfg(not(target_os = "macos"))]
            page_taking_keyboard: None,
            save_task: None,
            journal: issue::Journal::new(opening.incognito),
            save_watch: Default::default(),
            renders: 0,
            windows: Default::default(),
            _events: events,
        };
        this.apply_opening(&opening);
        this.note_event(issue::Event::WindowOpened, None);
        cx.on_release(|this, _| this.note_event(issue::Event::WindowClosed, None)).detach();
        if this.is_spaceless() {
            this.library.last = library::LibrarySection::Downloads;
        }
        this.start_tab_sleep(cx);
        this.install_boost_scripts();
        this.session.set_viewing(window.is_window_active());
        if Self::is_first_window(cx) {
            this.start_control(cx);
        }
        Self::start_page_extras(cx);
        Self::observe_sight(window, cx);
        this._activation = Some(cx.observe_window_activation(window, |this, window, cx| {
            this.pointer_after_activation = true;
            if this.note_lost_blur(window) {
                cx.notify();
            }
            this.session.set_viewing(window.is_window_active());
            this.schedule_save(cx);
            crate::ui::sync::activation_changed(cx);
            // A page loading in a background tab can hand the activation to a window nobody sees (Windows); it
            // comes back a moment later.
            if !window.is_window_active() {
                cx.spawn_in(window, async move |_, cx| {
                    cx.background_executor().timer(std::time::Duration::from_millis(80)).await;
                    cx.update(|window, _| crate::platform::reclaim_activation(window)).ok();
                })
                .detach();
            }
            if window.is_window_active() {
                if std::mem::take(&mut this.page_awaits_keyboard)
                    && this.command_bar.is_none()
                    && this.focus_handle.is_focused(window)
                {
                    this.focus_page(window, cx);
                }
                this.publish_active_profile(window);
                this.came_forward(cx);
                this.refresh_live_folders_if_due(window, cx);
                this.refresh_extensions(cx);
                // As the Mac app's window does as it comes forward.
                this.archive_expired_today_tabs(window, cx);
            }
        }));
        // Open pages turn dark or light with the appearance, as Adaptive Dark Mode and a site's exception decide.
        cx.observe_window_appearance(window, |this, window, cx| {
            this.apply_site_dark_mode(window);
            cx.notify();
        })
        .detach();
        // The Boost editor keeps its place on the window's trailing edge.
        cx.observe_window_bounds(window, |this, window, cx| this.place_boost_editor(window, cx)).detach();
        // After the frame that lost it: a focus moved while the window draws schedules no frame of its own, and the
        // page takes the keyboard only in the frame that follows (Linux).
        cx.on_focus_lost(window, |_, window, cx| {
            cx.defer_in(window, |this, window, cx| this.restore_lost_focus(window, cx));
        })
        .detach();
        let selected = this.session.selected_space().id.clone();
        let index = this.session.spaces.iter().position(|space| space.id == selected).unwrap_or(0);
        this.space_pager.jump(index as f32);
        if let Some(tab) = opening.tab.as_deref().filter(|tab| this.session.tab(tab).is_some()) {
            this.session.select_tab(tab);
        }
        this.show_current_tab(window, cx);
        if !opening.additional {
            this.load_restored_pages(window, cx);
        }
        this.refresh_extensions(cx);
        this.start_automatic_archival(window, cx);
        this.start_live_calendars(window, cx);
        #[cfg(target_os = "linux")]
        if opening.x11_drop {
            return this;
        }
        if this.session.shown_tab().is_none() {
            this.open_command_bar(CommandBarMode::NewTab, window, cx);
            if let Some(open) = &mut this.command_bar {
                open.startup = true;
            }
        }
        this
    }

    /// Keeps the pages' own windows alive past this window's, for their engine to close (quit, window closed).
    pub fn release_pages(&self) {
        log::debug!("releasing {} pages from the window", self.pages.len());
        for live in self.pages.values() {
            live.surface.release();
        }
        self.release_devtools();
    }

    /// The session as it stands, for a save at quit.
    pub fn save_now(&mut self) {
        self.save_task = None;
        self.session.prune_today_groups();
        // A window besides the first hands its session to that one, which saves it.
        if let Some(storage) = self.storage.as_ref().filter(|_| !self.windows.additional) {
            let saved = if SAVES_REFUSED.load(std::sync::atomic::Ordering::Relaxed) {
                Err(anyhow::anyhow!("the control file refuses the save"))
            } else {
                storage.save_moved(self.session.snapshot(), self.session.sync_moves())
            };
            match &saved {
                Ok(()) => {
                    self.session.clear_sync_moves();
                    // The index belongs to this snapshot's ordered Spaces, in the same profile as AppKit.
                    storage.set_preference(
                        crate::ui::settings::prefs::key::SELECTED_SPACE_INDEX,
                        Some(&self.session.selected_space_index().to_string()),
                    );
                }
                Err(error) => log::error!("saving the session failed: {error:#}"),
            }
            // Sync sends what was saved, and stops while the window's session is not the stored one.
            if !self.is_incognito() && self.save_watch.failed() != saved.is_err() {
                self.journal
                    .push(if saved.is_err() { issue::Event::SaveFailed } else { issue::Event::SaveRecovered }, None);
            }
            let commands = self.save_watch.note(saved.is_ok());
            if self.session.window_profile() == crate::profiles::WINDOW_PROFILE {
                commands.into_iter().for_each(crate::sync::send);
            }
            storage.save_today_groups(self.session.today_groups());
        }
    }

    fn schedule_save(&mut self, cx: &mut Context<Self>) {
        // Today's groups follow what changed in Today at once: a tab closed or dragged out of a folder leaves it.
        if self.session.prune_today_groups() {
            cx.notify();
        }
        // A tab the person moved from Today to the pinned tabs or the Favorites gets a shorter title (Max).
        self.max_tabs_changed(true, cx);
        self.share_session(cx);
        self.schedule_store(cx);
    }

    /// Saves the session a moment from now, unless this window hands it to the first one.
    pub(super) fn schedule_store(&mut self, cx: &mut Context<Self>) {
        if self.storage.is_none() || self.windows.additional {
            return;
        }
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_DELAY).await;
            this.update(cx, |this, cx| {
                let was_failed = this.save_watch.failed();
                this.save_now();
                if was_failed != this.save_watch.failed() {
                    cx.notify();
                }
                // A save that failed (a full disk, a locked database) is tried again until it takes.
                if this.save_watch.failed() {
                    this.schedule_save_retry(cx);
                }
            })
            .ok();
        }));
    }

    fn schedule_save_retry(&mut self, cx: &mut Context<Self>) {
        self.save_task = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(SAVE_RETRY_DELAY).await;
            this.update(cx, |this, cx| {
                this.save_now();
                if this.save_watch.failed() {
                    this.schedule_save_retry(cx);
                } else {
                    cx.notify();
                }
            })
            .ok();
        }));
    }

    /// Keep a failed save visible while automatic retries continue. Export reads the
    /// live session, including edits made since the last successful write.
    #[cfg(target_os = "macos")]
    fn save_warning(&self, window: &Window) -> Option<gpui::Stateful<gpui::Div>> {
        use crate::ui::settings::{controls, t};
        if !self.save_watch.failed() {
            return None;
        }
        let owner = window.window_handle().downcast::<Self>()?;
        let colors = controls::Colors::new(window);
        let retry = controls::button(
            "browser.session.retry",
            t("browser.session.recovery.retry"),
            true,
            &colors,
            move |_, cx| {
                owner
                    .update(cx, |view, _, cx| {
                        view.save_now();
                        if view.save_watch.failed() {
                            view.schedule_save_retry(cx);
                        }
                        cx.notify();
                    })
                    .ok();
            },
        );
        let export = controls::button(
            "browser.session.save-copy",
            t("browser.session.recovery.save_copy"),
            true,
            &colors,
            move |window, cx| crate::ui::settings::advanced::export_data(owner, window, cx),
        );
        let width = (window.viewport_size().width - px(32.)).min(px(460.));
        let left = (window.viewport_size().width - width) * 0.5;
        Some(
            div()
                .id("browser.session.warning")
                .absolute()
                .bottom(px(20.))
                .left(left)
                .w(width)
                .occlude()
                .flex()
                .flex_col()
                .gap(px(8.))
                .p(px(16.))
                .rounded(px(12.))
                .bg(colors.window)
                .border_1()
                .border_color(colors.separator)
                .shadow_lg()
                .child(controls::text(
                    t("browser.session.recovery.title"),
                    14.,
                    gpui::FontWeight::SEMIBOLD,
                    colors.label,
                ))
                .child(controls::text(
                    t("browser.session.recovery.retry_message"),
                    13.,
                    gpui::FontWeight::NORMAL,
                    colors.label,
                ))
                .child(div().flex().flex_wrap().gap(px(8.)).justify_end().child(retry).child(export)),
        )
    }

    // MARK: Pages

    fn show_pages(&mut self, selected: Option<PageId>, others: Vec<PageId>) {
        for (page, hidden) in page_visibility_changes(self.shown_page, &self.pane_pages, selected, &others) {
            if let Some(tab) = self.tabs_by_page.get(&page)
                && let Some(live) = self.pages.get(tab)
            {
                let hidden = hidden || self.shows_editor(tab);
                if hidden {
                    // X11 leaves the keyboard with no window when the page's window goes before the one that holds it.
                    live.surface.yield_focus();
                }
                self.engine.set_hidden(page, hidden);
                #[cfg(target_os = "linux")]
                if !hidden {
                    live.surface.inherit_occlusion();
                }
                if hidden {
                    live.surface.hide();
                }
            }
        }
        self.sync_extension_panel(selected);
        self.shown_page = selected;
        self.pane_pages = others;
    }

    /// Shows the selected tab's page, creating it the first time, and hides the one shown before.
    fn show_current_tab(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        self.page_colors.update(self.session.selected_space().color_name.as_ref());
        if let Some(vacant) = &self.vacant_split
            && (self.session.shown_tab().is_none_or(|tab| tab.id() != vacant.anchor) || self.shown_split().is_some())
        {
            self.vacant_split = None;
        }
        self.select_download_profile(cx);
        self.publish_active_profile(window);
        let leaving = self.shown_page.and_then(|page| self.tabs_by_page.get(&page).cloned());
        // The tab switcher shows the tab left, with its Split View's panes, as the window last showed it.
        if let Some(left) = &leaving {
            let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
            if shown.is_none_or(|shown| !self.session.shown_split_panes(left).contains(&shown)) {
                self.capture_tab_previews(&left.clone(), cx);
            }
        }
        let kept = self.session.shown_tab().map(|tab| self.session.shown_split_panes(tab.id())).unwrap_or_default();
        self.capture_drawn_previews(&kept, window);
        self.update_picture_in_picture(leaving, cx);
        let Some(tab) = self.session.shown_tab().cloned() else {
            self.dismiss_find_bar(cx);
            self.clear_link_status(cx);
            self.show_pages(None, Vec::new());
            self.history_tabs.clear();
            cx.notify();
            return;
        };
        let tab_id = tab.id().to_owned();
        for pane in self.session.shown_split_panes(&tab_id).into_iter().chain([tab_id.clone()]) {
            self.wake_tab(&pane);
        }
        // A background restore can show a page after typing began in an empty window.
        // Move the same editor above the native child, preserving the query and selection.
        #[cfg(target_os = "linux")]
        if crate::platform::pages_cover_the_window()
            && let Some(open) = self.command_bar.as_ref().filter(|open| open.popup.is_none())
        {
            let position = self.command_bar_place(&open.bar, open.anchor, window, cx);
            let popup = Self::open_command_bar_popup(&open.bar, position, window, cx);
            if let Some(open) = self.command_bar.as_mut() {
                open.popup = popup;
            }
            self.fit_command_bar_popup(cx);
        }
        let command_popup = self.command_bar.as_ref().is_some_and(|open| open.popup.is_some());
        let defer_show = defer_page_show(cfg!(windows), self.engine.name(), command_popup);
        self.load_page(&tab_id, defer_show, window, cx);
        let page = self.pages.get(&tab_id).map(|live| live.page);
        if self.shown_page.is_none() || page.is_none() {
            self.dismiss_find_bar(cx);
        }
        if self.shown_page != page {
            self.clear_link_status(cx);
        }
        // The other panes of a Split View show beside it; pages no longer in it hide.
        // An expanded pane shows alone.
        let expanded = self.expanded_split_pane.as_deref() == Some(tab_id.as_str());
        let panes: Vec<String> = if expanded {
            Vec::new()
        } else {
            self.session.shown_split_panes(&tab_id).into_iter().filter(|pane| *pane != tab_id).collect()
        };
        let mut pane_pages = Vec::new();
        for pane in &panes {
            self.load_page(pane, defer_show, window, cx);
            if let Some(live) = self.pages.get(pane) {
                pane_pages.push(live.page);
            }
        }
        self.show_pages(page, pane_pages);
        self.sync_history_tabs(window, cx);
        self.sync_note_editors(window, cx);
        self.sync_easel_editors(window, cx);
        self.sync_boost_editor(window, cx);
        // A tab shown anew takes the keyboard. Shown again (a page made for a tab in the background, as the chat's
        // agent opens one, redraws the same tab), it leaves the keyboard with what has it, the chat's field say; on
        // nothing, the window or a page, the keyboard comes to the shown page.
        let shown_anew = self.keyboard_tab.as_deref() != Some(tab_id.as_str());
        let elsewhere = window.focused(cx).is_some_and(|focused| {
            focused != self.focus_handle && !self.pages.values().any(|live| live.surface.focus_handle(cx) == focused)
        });
        if self.command_bar.is_none() && (shown_anew || !elsewhere) {
            self.focus_page(window, cx);
        }
        self.keyboard_tab = Some(tab_id.clone());
        self.sync_permission_prompt(window, cx);
        if self.password_prompt.as_ref().is_some_and(|open| Some(open.page) != self.shown_page) {
            self.close_password_prompt(cx);
        }
        self.reveal_crashed_tabs(cx);
        cx.notify();
    }

    /// Whether a download is under way: the Library button shows it.
    pub(super) fn has_active_downloads(&self) -> bool {
        self.downloads.iter().any(|download| download.state == crate::engine::DownloadState::InProgress)
    }

    /// View Downloads: the Library on Downloads, or closed from there, as the Mac app's window with a Library
    /// does; a window without a Library shows the tray.
    fn view_downloads(&mut self, _: &ViewDownloads, window: &mut Window, cx: &mut Context<Self>) {
        if self.is_incognito() {
            return;
        }
        if !self.has_library() {
            self.toggle_downloads(window, cx);
        } else if self.library.section == Some(library::LibrarySection::Downloads) {
            self.close_library(cx);
        } else {
            self.open_library(library::LibrarySection::Downloads, window, cx);
        }
    }

    /// Every window of the shell keeps a session, so each has a Library; the Mac app's web-app windows have none.
    fn has_library(&self) -> bool {
        true
    }

    /// Opens the downloads tray above the Library button, or closes it.
    pub(super) fn toggle_downloads(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.downloads_tray.is_some() {
            self.close_downloads(cx);
            return;
        }
        let theme = Theme::for_window(window);
        let view = cx.new(|_| downloads::DownloadsTray::new(self.tray_downloads(), theme));
        let mut subscriptions = vec![cx.subscribe_in(
            &view,
            window,
            |this, _, event: &downloads::DownloadsEvent, window, cx| match event {
                downloads::DownloadsEvent::Open(path) => {
                    let files = this.library_viewer_files();
                    this.open_download(std::path::Path::new(path), &files, window, cx);
                }
                downloads::DownloadsEvent::Reveal(path) => cx.reveal_path(std::path::Path::new(path)),
                downloads::DownloadsEvent::ClearFinished => {
                    this.remove_downloads(None, cx);
                }
            },
        )];
        let (x, y) = self.downloads_origin(view.read(cx).height(), window);
        let popup = if crate::platform::pages_cover_the_window() {
            let height = view.read(cx).height();
            let options = WindowOptions {
                // On the browser window's display: GPUI places a window on the main one otherwise.
                display_id: window.display(cx).map(|display| display.id()),
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    crate::platform::popup_origin(window) + point(x, y),
                    size(downloads::WIDTH, height),
                ))),
                titlebar: None,
                kind: WindowKind::PopUp,
                focus: true,
                show: true,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Opaque,
                ..WindowOptions::default()
            };
            let owner = crate::platform::native_window(window);
            let root = view.clone();
            let browser = cx.entity().downgrade();
            cx.open_window_sync(options, move |popup, cx| {
                crate::platform::own_popup(popup, owner, x, y);
                // Leaving the tray, as by clicking elsewhere, closes it, as a popover closes.
                let open = browser.clone();
                root.update(cx, |_, cx| {
                    crate::ui::transient::close_when_left(
                        popup,
                        cx,
                        move |cx| open.update(cx, |this, _| this.downloads_tray.is_some()).unwrap_or(false),
                        move |cx| {
                            browser.update(cx, |this, cx| this.close_downloads(cx)).ok();
                        },
                    );
                });
                root
            })
            .map_err(|error| log::error!("cannot open the downloads: {error:#}"))
            .ok()
        } else {
            None
        };
        if popup.is_none() {
            subscriptions.push(cx.observe(&view, |_, _, cx| cx.notify()));
        }
        self.downloads_tray = Some(OpenDownloadsTray { view, popup, _subscriptions: subscriptions });
        cx.notify();
    }

    /// The tray's top left corner in the window: above the Library button, inside the window.
    fn downloads_origin(&self, height: Pixels, window: &Window) -> (Pixels, Pixels) {
        let button = self.tooltips.anchors.borrow().get("browser.sidebar.library").copied();
        let (left, top) = button
            .map_or((theme::SIDEBAR_OUTER_PADDING, window.viewport_size().height - px(40.)), |bounds| {
                (bounds.left(), bounds.top())
            });
        (left.max(px(5.)), (top - px(8.) - height).max(px(5.)))
    }

    fn fit_downloads_popup(&self, cx: &mut Context<Self>) {
        if let Some(open) = &self.downloads_tray
            && let Some(popup) = open.popup
        {
            let height = open.view.read(cx).height();
            popup.update(cx, |_, popup, _| crate::platform::fit_popup(popup, size(downloads::WIDTH, height))).ok();
        }
    }

    fn close_downloads(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = self.downloads_tray.take()
            && let Some(popup) = open.popup
        {
            popup.update(cx, |_, popup, _| popup.remove_window()).ok();
        }
        cx.notify();
    }

    fn close_password_prompt(&mut self, cx: &mut Context<Self>) {
        if let Some(open) = &self.password_prompt {
            log::debug!("closing the password prompt of page {}", open.page);
        }
        if let Some(open) = self.password_prompt.take()
            && let Some(popup) = open.popup
        {
            popup.update(cx, |_, popup, _| popup.remove_window()).ok();
        }
        cx.notify();
    }

    fn password_profile(&self, page: PageId) -> Option<String> {
        password_prompt::for_regular_page(self.is_incognito(), || self.owned_page_profile(page))
    }

    /// Asks about a sign-in over the top trailing corner of the page it is for, while that page shows.
    fn show_password_prompt(
        &mut self,
        page: PageId,
        profile: String,
        ask: password_prompt::PasswordAsk,
        on_choice: impl Fn(&mut Self, password_prompt::PasswordChoice, &mut Context<Self>) + 'static,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.shown_page != Some(page) || self.password_profile(page).as_ref() != Some(&profile) {
            log::debug!("no password prompt for page {page}, which does not show");
            return;
        }
        self.close_password_prompt(cx);
        log::debug!("showing a password prompt for page {page}");
        let theme = Theme::for_window(window);
        let view = cx.new(|_| password_prompt::PasswordPrompt::new(ask, theme));
        let subscription = cx.subscribe(&view, move |this, _, choice: &password_prompt::PasswordChoice, cx| {
            if this.shown_page == Some(page) && this.password_profile(page).as_ref() == Some(&profile) {
                on_choice(this, *choice, cx);
            }
            this.close_password_prompt(cx);
        });
        let popup = if crate::platform::pages_cover_the_window() {
            let (content_left, content_width) = self.page_frame_at_rest(window.viewport_size().width);
            let x = content_left + content_width - password_prompt::INSET - password_prompt::WIDTH;
            let y = self.page_top() + password_prompt::INSET;
            let height = view.read(cx).height();
            let options = WindowOptions {
                // On the browser window's display: GPUI places a window on the main one otherwise.
                display_id: window.display(cx).map(|display| display.id()),
                window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                    crate::platform::popup_origin(window) + point(x, y),
                    size(password_prompt::WIDTH, height),
                ))),
                titlebar: None,
                kind: WindowKind::PopUp,
                focus: false,
                show: true,
                is_movable: false,
                is_resizable: false,
                is_minimizable: false,
                window_background: WindowBackgroundAppearance::Opaque,
                ..WindowOptions::default()
            };
            let owner = crate::platform::native_window(window);
            let root = view.clone();
            cx.open_window_sync(options, move |popup, _| {
                crate::platform::own_popup(popup, owner, x, y);
                root
            })
            .map_err(|error| log::error!("cannot open the password prompt: {error:#}"))
            .ok()
        } else {
            None
        };
        self.password_prompt =
            Some(OpenPasswordPrompt { page, form_url: None, view, popup, _subscription: subscription });
        cx.notify();
    }

    /// A page sent a sign-in: unless one of the site's kept ones is the same, the shell asks whether to keep it. A
    /// sign-in for a username the site has none for yet is kept beside the others.
    fn password_submitted(
        &mut self,
        page: PageId,
        url: String,
        username: String,
        password: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = password_prompt::origin_of(&url) else { return };
        let Some(profile) = self.password_profile(page) else { return };
        let site = password_prompt::credential_key(&profile, &origin);
        if password.is_empty() || password_prompt::never_save(&profile, &origin) {
            return;
        }
        let kept = Self::kept_sign_ins(&origin, &profile, cx);
        cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await;
            if kept.iter().any(|(user, secret)| *user == username && secret.as_slice() == password.as_bytes()) {
                return;
            }
            let update = kept.iter().any(|(user, _)| *user == username);
            // The site's first sign-in, or the one it replaces, keeps the site's key; another goes beside it.
            let key = if kept.first().is_none_or(|(user, _)| *user == username) {
                site.clone()
            } else {
                password_prompt::account_key(&profile, &origin, &username)
            };
            this.update_in(cx, |this, window, cx| {
                // Another window could have answered Never while the store was reading.
                if password_prompt::never_save(&profile, &origin) {
                    return;
                }
                let ask = password_prompt::PasswordAsk::Save {
                    host: password_prompt::host_of(&origin),
                    username: username.clone(),
                    update,
                };
                let origin = origin.clone();
                this.show_password_prompt(
                    page,
                    profile.clone(),
                    ask,
                    move |_, choice, cx| match choice {
                        password_prompt::PasswordChoice::Save if password_prompt::never_save(&profile, &origin) => {}
                        // On macOS where Settings ▸ Passwords and the AppKit interface keep theirs, by profile.
                        #[cfg(target_os = "macos")]
                        password_prompt::PasswordChoice::Save => {
                            let _ = (&key, &cx);
                            if !crate::saved_logins::keep(&origin, &username, &password, &profile) {
                                log::error!("cannot keep the sign-in for {origin}");
                            }
                        }
                        #[cfg(not(target_os = "macos"))]
                        password_prompt::PasswordChoice::Save => {
                            let write = crate::saved_logins::write(&profile, &origin, &username, &password, &key, cx);
                            cx.background_executor()
                                .spawn(async move {
                                    if let Err(error) = write.await {
                                        log::error!("cannot keep the sign-in: {error:#}");
                                    }
                                })
                                .detach();
                        }
                        password_prompt::PasswordChoice::Never => {
                            password_prompt::remember_refusal(&profile, &origin);
                        }
                        _ => {}
                    },
                    window,
                    cx,
                );
            })
            .ok();
        })
        .detach();
    }

    /// The tab's page, at its new address or under its new title, goes into its profile's history for this session,
    /// whatever engine draws it; never from a private window.
    fn note_visit(&mut self, id: &str, page: PageId, address: Option<&str>) {
        if self.is_incognito() {
            return;
        }
        let Some(tab) = self.session.tab(id) else { return };
        let engine = self.engine.page_engine_name(page);
        // Ladybird repeats the address and title after committing the load.
        // A provisional title may still be paired with the preceding URL.
        if tab.loading && engine == "ladybird" {
            return;
        }
        let Some(live) = self.pages.get_mut(id).filter(|live| live.page == page) else { return };
        // The session can keep the requested URL while the engine reports
        // about:blank. Only a real address from the engine records a visit.
        if let Some(url) = address {
            if !live.history.visit(url, engine == "chrome" && tab.loading) {
                return;
            }
        } else if live.history.provisional_blank || live.history.address != tab.url() {
            return;
        }
        if let Some(store) = favicons::profile_store(&self.page_profile(page)) {
            if let Some(url) = address {
                // A Forward navigation out of History can report its address
                // only once. Keep the visit without carrying the editor title.
                let title = if self.shows_editor(id) { String::new() } else { tab.display_title() };
                if engine == "chrome" {
                    store.note_chromium_visit(title, url.to_owned());
                } else {
                    store.note_visit(title, url.to_owned());
                }
            } else {
                store.update_visit_title(tab.display_title(), tab.url(), engine == "chrome");
            }
        }
    }

    /// The profile whose data the page keeps: its Space's, or the window's for a Favorite.
    fn page_profile(&self, page: PageId) -> String {
        self.owned_page_profile(page).unwrap_or_else(|| self.session.window_profile().to_owned())
    }

    /// Never look up passwords on behalf of a closed page or one this window doesn't own.
    fn owned_page_profile(&self, page: PageId) -> Option<String> {
        let (id, _) = self.pages.iter().find(|(_, live)| live.page == page)?;
        let tab = self.session.tab(id)?;
        Some(self.session.tab_profile(tab).unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned()))
    }

    /// The site's kept sign-ins, its first one first: username and password. On macOS the profile's, where Settings
    /// ▸ Passwords and the AppKit interface keep them, then any the shell kept in the keychain's internet passwords
    /// before it kept them there.
    fn kept_sign_ins(origin: &str, profile: &str, cx: &mut Context<Self>) -> Task<Vec<(String, Vec<u8>)>> {
        #[cfg(target_os = "macos")]
        let saved = crate::saved_logins::site_sign_ins(origin, profile);
        // The old internet-password keys were shared. Only Default may inherit them.
        #[cfg(target_os = "macos")]
        if profile != crate::profiles::WINDOW_PROFILE {
            return Task::ready(saved);
        }
        #[cfg(not(target_os = "macos"))]
        let saved = Vec::<(String, Vec<u8>)>::new();
        let mut reads = vec![crate::credentials::read(&password_prompt::credential_key(profile, origin), cx)];
        reads.extend(
            password_prompt::further_accounts(profile, origin)
                .iter()
                .map(|username| crate::credentials::read(&password_prompt::account_key(profile, origin, username), cx)),
        );
        cx.background_executor().spawn(async move {
            let mut kept = saved;
            for read in reads {
                match read.await {
                    Ok(Some(account)) if kept.iter().any(|(username, _)| *username == account.0) => {}
                    Ok(Some(account)) => kept.push(account),
                    Ok(None) => {}
                    Err(error) => log::warn!("cannot read a kept sign-in: {error:#}"),
                }
            }
            kept
        })
    }

    fn page_address(&self, page: PageId) -> Option<String> {
        let tab = self.session.tab(self.tabs_by_page.get(&page)?)?;
        Some(tab.url().to_owned())
    }

    /// A page has a password form: the site's kept sign-ins are offered to fill it, and the one chosen fills it.
    fn password_form_found(
        &mut self,
        page: PageId,
        frame: String,
        url: String,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let Some(origin) = password_prompt::origin_of(&url) else { return };
        let Some(profile) = self.password_profile(page) else { return };
        let address = self.page_address(page);
        if password_form_left(&frame, &url, address.as_deref(), address.as_deref()) {
            return;
        }
        let kept = Self::kept_sign_ins(&origin, &profile, cx);
        cx.spawn_in(window, async move |this, cx| {
            let kept = kept.await;
            if kept.is_empty() {
                log::debug!("no kept sign-in for {origin}");
                return;
            }
            this.update_in(cx, |this, window, cx| {
                // The page can leave the form while the store is read: the offer would stay over the next page.
                if password_form_left(&frame, &url, address.as_deref(), this.page_address(page).as_deref()) {
                    log::debug!("page {page} left its sign-in form");
                    return;
                }
                let ask = password_prompt::PasswordAsk::Fill {
                    host: password_prompt::host_of(&origin),
                    accounts: kept.iter().map(|(username, _)| username.clone()).collect(),
                };
                this.show_password_prompt(
                    page,
                    profile,
                    ask,
                    move |this, choice, _| {
                        if let password_prompt::PasswordChoice::Fill(index) = choice
                            && let Some((username, secret)) = kept.get(index)
                        {
                            let password = String::from_utf8_lossy(secret);
                            this.engine.fill_password(page, &frame, &origin, username, &password);
                        }
                    },
                    window,
                    cx,
                );
                if let Some(open) = this.password_prompt.as_mut().filter(|open| open.page == page) {
                    open.form_url = Some(url);
                }
            })
            .ok();
        })
        .detach();
    }

    /// A prompt follows the page that requested it, even if focus moves to a different split pane.
    fn permission_target(&self, window: &Window) -> Option<(PageId, gpui::Point<Pixels>)> {
        if self.space_draft.is_some()
            || self.shown_peek_panel().is_some()
            || self.command_bar.is_some()
            || self.password_prompt.is_some()
            || self.portrait.is_some()
            || self.area_capture.overlay_open()
        {
            return None;
        }
        let area = self.split_area?;
        let viewport = gpui::Bounds::new(point(px(0.), px(0.)), window.viewport_size());
        if !viewport.intersects(&area) {
            return None;
        }
        // An expanded or fullscreen pane hides the other pages without tearing down the split.
        let split = self.visible_split();
        let visible = |page: &PageId| {
            self.tabs_by_page.get(page).is_some_and(|tab| {
                !self.shows_editor(tab)
                    && self.pages.get(tab).is_some_and(|live| live.page == *page)
                    && match &split {
                        Some(group) => group.tab_ids.contains(tab),
                        None => self.shown_page == Some(*page),
                    }
            })
        };
        let panes: Vec<_> = self.pane_pages.iter().copied().filter(visible).collect();
        let page = self.permissions.prompt_page(self.shown_page.filter(visible), &panes)?;
        let frame = self.capture_page_frame(self.tabs_by_page.get(&page)?, window);
        Some((page, permission_prompt::page_origin(frame.origin, area.origin.x, area.size.width)))
    }

    fn sync_permission_prompt(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if !self.permissions.has_pending() && self.permissions.open.is_none() {
            return;
        }
        let target = self.permission_target(window);
        self.permissions.sync_with(
            target.map(|(page, _)| page),
            target.map(|(_, origin)| origin).unwrap_or_default(),
            window,
            cx,
            |owner| &mut owner.permissions,
            Self::sync_permission_prompt,
        );
    }

    /// Makes the tab's page if it has none yet, shown or hidden.
    fn load_page(&mut self, tab_id: &str, hidden: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.pages.contains_key(tab_id) {
            return;
        }
        // A note or an Easel shows its editor in the page's place: no page loads for it.
        if self.shows_inline_document(tab_id) {
            return;
        }
        // Another window's page for the tab comes here.
        if self.adopt_page(tab_id, hidden, window, cx) {
            return;
        }
        let Some(url) = self.session.tab(tab_id).map(|tab| tab.url().to_owned()) else { return };
        self.create_tab_page(tab_id, &url, hidden || self.shows_history(tab_id), window, cx);
    }

    fn set_editor_visibility(&self, tab: &str) {
        let Some(live) = self.pages.get(tab) else { return };
        let hidden =
            self.shows_editor(tab) || (self.shown_page != Some(live.page) && !self.pane_pages.contains(&live.page));
        if hidden {
            // On X11 an unmap can lose focus before the search field can claim it.
            live.surface.yield_focus();
        }
        self.engine.set_hidden(live.page, hidden);
        #[cfg(target_os = "linux")]
        if !hidden {
            live.surface.inherit_occlusion();
        }
        if hidden {
            live.surface.hide();
        }
    }

    /// Whether GPUI draws the contents of this tab in place of a native page.
    fn shows_editor(&self, tab_id: &str) -> bool {
        self.shows_inline_document(tab_id) || self.shows_history(tab_id)
    }

    // History retains an empty native document so that Back and Forward work immediately.
    fn shows_inline_document(&self, tab_id: &str) -> bool {
        self.session.tab(tab_id).is_some_and(|tab| crate::notes::note_id(tab.url()).is_some())
            || self.easel_of_tab(tab_id).is_some()
    }

    /// Takes a tab to `url`. A note or an Easel without a page first gets the empty page the engine shows at its
    /// address, and goes on to `url` once that has loaded, so Back comes to the note or the Easel again.
    fn navigate_tab(&mut self, tab_id: &str, url: &str, window: &mut Window, cx: &mut Context<Self>) {
        let leaving = (!self.pages.contains_key(tab_id) && self.shows_inline_document(tab_id))
            .then(|| self.session.tab(tab_id).map(|tab| tab.url().to_owned()))
            .flatten();
        if self.shows_history(tab_id) && !crate::engine::history_url(url) {
            // A slow response may commit its address long before sending a title.
            self.session.set_title(tab_id, "");
        }
        self.session.set_url(tab_id, url);
        #[cfg(not(target_os = "macos"))]
        if self.switch_for_address(tab_id, url, window, cx) {
            return;
        }
        if let Some(live) = self.pages.get(tab_id) {
            self.engine.load(live.page, url);
        } else if let Some(editor_url) = leaving {
            let shown = self.session.shown_tab().is_some_and(|tab| tab.id() == tab_id);
            self.create_tab_page(tab_id, &editor_url, !shown, window, cx);
            if let Some(page) = self.pages.get(tab_id).map(|live| live.page) {
                self.editor_exits.insert(page, (url.to_owned(), false));
                // An engine that never shows the empty page still goes on.
                cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(EDITOR_EXIT_TIMEOUT).await;
                    this.update(cx, |this, _| {
                        if let Some((url, _)) = this.editor_exits.remove(&page) {
                            this.engine.load(page, &url);
                        }
                    })
                    .ok();
                })
                .detach();
            }
        }
    }

    /// Makes the tab's page at `url`, shown or hidden.
    fn create_tab_page(&mut self, tab_id: &str, url: &str, hidden: bool, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        self.page_colors.update(self.session.selected_space().color_name.as_ref());
        let Some(tab) = self.session.tab(tab_id).cloned() else { return };
        match PageSurface::new(window, cx, reserve_shortcuts) {
            Ok(surface) => {
                surface.set_background(gpui::Hsla::from(Theme::for_window(window).content_background), cx);
                let size = window.viewport_size();
                let url = if url.is_empty() { "about:blank" } else { url };
                // A Space's pages keep the data of its profile; Favorites belong to every Space and keep the
                // window's, as the Mac app's `createEngineTab` opens them.
                let profile = self.session.tab_profile(&tab);
                let profile_path = crate::profiles::path(profile.as_deref());
                if !self.windows.incognito && profile.is_some() && profile_path.is_none() {
                    return;
                }
                let size = (f32::from(size.width) as i32, f32::from(size.height) as i32);
                // SAFETY: the surface's handle is live while the surface is.
                let page = unsafe {
                    // The engine the address's site opens on (`site_engines`).
                    if let Some(engines) = crate::engine::engines() {
                        engines.create_tab_page(
                            surface.parent(),
                            size,
                            url,
                            hidden,
                            profile_path.as_deref(),
                            self.windows.incognito,
                        )
                    } else if self.windows.incognito {
                        // An incognito window's pages keep nothing.
                        self.engine.create_private_page(surface.parent(), url, hidden)
                    } else {
                        self.engine.create_page_in_profile(surface.parent(), size, url, hidden, profile_path.as_deref())
                    }
                };
                if let Some(page) = page {
                    // Keep the old page until its replacement has a holder and the engine accepts it.
                    if self.pages.contains_key(tab_id) {
                        self.unload_page(tab_id);
                    }
                    surface.set_page(page, self.engine.clone());
                    self.note_event(issue::Event::PageCreated, Some(page));
                    self.note_private_download_page(page, cx);
                    self.tabs_by_page.insert(page, tab_id.to_owned());
                    page_menu::note_tab_page(page);
                    self.pages.insert(
                        tab_id.to_owned(),
                        LivePage::new(
                            page,
                            surface,
                            window,
                            cx,
                            #[cfg(target_os = "macos")]
                            &self.page_colors,
                        ),
                    );
                }
            }
            Err(error) => log::error!("no page surface: {error:#}"),
        }
    }

    /// Loads what a restored session loads at launch: the tabs that are not pinned, and Favorites, which often
    /// notify. Pinned tabs come back unloaded and load when first shown.
    fn load_restored_pages(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        let shown = self.session.shown_tab().map(|tab| tab.id().to_owned());
        let restored: Vec<String> = self
            .session
            .tabs()
            .iter()
            .filter(|tab| !tab.is_pinned() || tab.is_favorite())
            .map(|tab| tab.id().to_owned())
            .filter(|id| Some(id) != shown.as_ref())
            .collect();
        for tab in restored {
            self.load_page(&tab, true, window, cx);
        }
    }

    /// A separate popup has its own GPUI focus. The page can still be the focused view of its owner while the
    /// command bar is opening or the popup has the keyboard. A late load must not move it back to Chrome.
    fn loading_page_has_keyboard(&self, live: &LivePage, window: &Window, cx: &App) -> bool {
        if self.command_bar.is_some() {
            return false;
        }
        #[cfg(target_os = "linux")]
        if !window.is_window_active() {
            return false;
        }
        #[cfg(windows)]
        if live.surface.window_has_active_popup() {
            return false;
        }
        live.surface.focus_handle(cx).is_focused(window)
    }

    fn focus_page(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if self.focus_history(window, cx) || self.focus_shown_note(window, cx) || self.focus_shown_easel(window, cx) {
            return;
        }
        #[cfg(not(target_os = "macos"))]
        {
            let page = self.session.shown_tab().and_then(|tab| self.pages.get(tab.id())).map(|live| live.page);
            self.page_taking_keyboard = page.map(|page| (page, crate::clock::Instant::now()));
        }
        // A crashed page's view has no renderer to take keys: the window keeps them.
        let focus = self
            .session
            .shown_tab()
            .filter(|tab| self.crashes.code(tab.id()).is_none())
            .and_then(|tab| self.pages.get(tab.id()))
            .map(|live| live.surface.focus_handle(cx))
            .unwrap_or_else(|| self.focus_handle.clone());
        window.focus(&focus, cx);
    }

    /// What had the keyboard is no longer among the window's elements: a row's title field gone with the hidden
    /// sidebar or a closed folder. The window's shortcuts and menu commands reach nothing from there, so the rename
    /// ends as it does when its field is left, and the page takes the keyboard, or the window where no page shows.
    /// A pop-up that took the keyboard from the field keeps it: the page would take it back and close the pop-up. The
    /// page has it once this window is active again.
    fn restore_lost_focus(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        if window.focused(cx).is_some_and(|focused| focused.is_rendered(window)) {
            return;
        }
        self.finish_rename(true, window, cx);
        if self.command_bar.is_some() || !window.is_window_active() {
            window.focus(&self.focus_handle, cx);
            self.page_awaits_keyboard = true;
            return;
        }
        self.focus_page(window, cx);
        if !window.focused(cx).is_some_and(|focused| focused.is_rendered(window)) {
            window.focus(&self.focus_handle, cx);
        }
    }

    /// A Split View pane's page frame beside its tab's docked Developer Tools, in its frame `width` by `height`.
    fn pane_devtools_page(&self, tab: &str, width: Pixels, height: Pixels) -> Option<gpui::Bounds<Pixels>> {
        self.pane_page_beside_devtools(tab, width, height)
    }

    /// The page's frame beside the shown tab's docked Developer Tools, in its frame `width` by `height`.
    fn devtools_page(&self, width: Pixels, height: Pixels) -> Option<gpui::Bounds<Pixels>> {
        self.page_beside_devtools(width, height)
    }

    fn shown_page(&self) -> Option<PageId> {
        self.session.shown_tab().and_then(|tab| self.pages.get(tab.id())).map(|live| live.page)
    }

    /// View ▸ Zoom In, Zoom Out and Zoom to Actual Size on the shown page, as the Mac app's `zoomIn`: the engine
    /// keeps the zoom per site, so it is read back from the page each time; the new zoom shows in a note at the
    /// page's top trailing corner.
    fn zoom(&mut self, step: crate::ui::zoom::Step, cx: &mut Context<Self>) {
        use crate::ui::zoom;
        if self.zoom_peek(step, cx) {
            return;
        }
        let Some(page) = self.shown_page() else { return };
        let Some(percent) = zoom::stepped(zoom::percent(self.engine.zoom_level(page)), step) else { return };
        self.engine.set_zoom_level(page, zoom::level(percent));
        self.show_page_note(page_note::PageNoteKind::Zoom(percent), cx);
    }

    /// A typed address can change before the new page loads. Never reuse the old page's lock.
    pub(super) fn tab_security(&self, tab: &str) -> openarc_core::web::security::CorePageSecurity {
        let url = self.session.tab(tab).map(|tab| tab.url().to_owned()).unwrap_or_default();
        let level = self
            .pages
            .get(tab)
            .and_then(|live| live.security.as_ref())
            .filter(|(address, _)| address == &url)
            .map(|(_, level)| *level);
        openarc_core::web::security::page_security(url, level)
    }

    fn handle_page_event(&mut self, event: PageEvent, window: &mut Window, cx: &mut Context<Self>) {
        #[cfg(target_os = "macos")]
        if matches!(
            &event,
            PageEvent::MediaChanged { .. }
                | PageEvent::PictureInPictureChanged { .. }
                | PageEvent::CaptureChanged { .. }
                | PageEvent::TabShareChanged { .. }
                | PageEvent::Closed(_)
                | PageEvent::RenderProcessGone { .. }
        ) {
            // Sparkle can ask immediately after this event. Read all windows once this borrow ends.
            cx.defer(crate::ui::updates::report_activity);
        }
        let tab_of = |page: &PageId| self.tabs_by_page.get(page).cloned();
        match event {
            PageEvent::AddressChanged(page, url) => {
                // An offer to fill a form the page has left (an engine that reports the form again as its sending
                // starts would leave it over the next pages).
                if self
                    .password_prompt
                    .as_ref()
                    .is_some_and(|open| open.page == page && open.form_url.as_ref().is_some_and(|form| *form != url))
                    && let Some(popup) = self.password_prompt.take().and_then(|open| open.popup)
                {
                    popup.update(cx, |_, popup, _| popup.remove_window()).ok();
                }
                // The empty page under a note or an Easel, on its way to the address asked for: the tab shows that.
                if let Some((_, at_editor)) = self.editor_exits.get_mut(&page) {
                    *at_editor = crate::notes::note_id(&url).is_some() || crate::easels::easel_id(&url).is_some();
                    return;
                }
                if let Some(tab) = tab_of(&page) {
                    let showed_editor = self.shows_editor(&tab);
                    self.note_visit(&tab, page, Some(&url));
                    self.session.set_url(&tab, &url);
                    // Even a reload at the same address needs a verdict for the new document.
                    if let Some(live) = self.pages.get_mut(&tab)
                        && live.page == page
                    {
                        live.security = None;
                    }
                    // Back to a note or an Easel, or on from one: its editor takes the page's place, or leaves it.
                    let visible = self.shown_page == Some(page) || self.pane_pages.contains(&page);
                    if showed_editor != self.shows_editor(&tab)
                        || (visible && self.history_tabs.contains_key(&tab) != self.shows_history(&tab))
                    {
                        self.sync_history_tabs(window, cx);
                        self.set_editor_visibility(&tab);
                        self.sync_note_editors(window, cx);
                        self.sync_easel_editors(window, cx);
                        if self.session.shown_tab().is_some_and(|shown| shown.id() == tab) {
                            self.focus_page(window, cx);
                        }
                    }
                    self.schedule_save(cx);
                    // A site of another engine takes the tab there.
                    if self.follow_site_engine(&tab, page, &url, window, cx) {
                        cx.notify();
                        return;
                    }
                    // A page of another site closes the Boost editor.
                    if self.session.shown_tab().is_some_and(|shown| shown.id() == tab) {
                        self.sync_boost_editor(window, cx);
                        self.refresh_site_controls(window, cx);
                    }
                }
            }
            PageEvent::TitleChanged(page, title) => {
                if !self.tabs_by_page.contains_key(&page) && title.starts_with(chat_view::HEIGHT_PREFIX) {
                    self.resize_chat_preview(page, &title, cx);
                    return;
                }
                // A note's or an Easel's tab keeps its own title over its empty page's.
                if let Some(tab) =
                    tab_of(&page).filter(|tab| !self.editor_exits.contains_key(&page) && !self.shows_editor(tab))
                {
                    self.session.set_title(&tab, &title);
                    self.note_visit(&tab, page, None);
                    self.schedule_save(cx);
                }
            }
            PageEvent::LoadingChanged { page, loading, can_go_back, can_go_forward } => {
                if self.extension_page() == Some(page) {
                    if !loading {
                        self.sample_panel_header(Theme::for_window(window).dark, cx);
                    }
                    return;
                }
                // The empty page under a note or an Easel has loaded: on to the address asked for.
                if let Some(at_editor) = self.editor_exits.get(&page).map(|(_, at_editor)| *at_editor) {
                    if let Some((url, _)) = (!loading && at_editor).then(|| self.editor_exits.remove(&page)).flatten() {
                        self.engine.load(page, &url);
                    }
                    return;
                }
                if let Some(tab) = tab_of(&page) {
                    // A crashed page that loads again is back, with the keyboard if it is shown.
                    if loading
                        && self.crashes.forget(&tab)
                        && self.session.shown_tab().is_some_and(|shown| shown.id() == tab)
                    {
                        self.focus_page(window, cx);
                    }
                    // The engine also reports back/forward changes while the same page loads.
                    if self.session.tab(&tab).is_some_and(|current| current.loading != loading) {
                        self.note_event(
                            if loading { issue::Event::LoadStarted } else { issue::Event::LoadFinished },
                            Some(page),
                        );
                    }
                    self.session.set_loading(&tab, loading, can_go_back, can_go_forward);
                    self.note_loading(&tab, loading, cx);
                    #[cfg(target_os = "macos")]
                    if loading {
                        self.chrome_tab.loading(page);
                    }
                    if loading {
                        self.forget_page_language(&tab, cx);
                    } else {
                        self.restore_kept_page_state(&tab);
                    }
                    // The shown page that starts loading with the keyboard takes it again, in the engine too, so the
                    // engine's dialogs for it (the HTTP sign-in prompt) come over this window (`PageSurface::refocus`).
                    if loading
                        && self.shown_page == Some(page)
                        && let Some(live) = self.pages.get(&tab)
                        && self.loading_page_has_keyboard(live, window, cx)
                    {
                        live.surface.refocus();
                        self.engine.set_focus(page, true);
                    }
                    if !loading {
                        if let Some(live) = self.pages.get_mut(&tab).filter(|live| live.page == page) {
                            live.history.finish();
                        }
                        if !self.is_incognito()
                            && let Some(page_tab) = self.session.tab(&tab)
                        {
                            favicons::note_loaded(&tab, page_tab.url());
                        }
                        self.tab_page_loaded(&tab, window, cx);
                        if self.shown_page == Some(page) {
                            self.note_site_search(cx);
                        }
                    }
                }
            }
            PageEvent::OpenRequested { opener, url, foreground } => {
                let tab = if foreground {
                    self.session.open_tab(&url)
                } else {
                    // A link opened behind loads at once, hidden, as the Mac app's tab does: its title, icon and
                    // sound are there before it shows.
                    let tab = self.session.open_background_tab(&url);
                    self.load_page(&tab, true, window, cx);
                    tab
                };
                if let Some(opener) = self.tabs_by_page.get(&opener).cloned() {
                    self.session.place_tab_opened(&tab, &opener);
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
                if !foreground {
                    self.note_opened_in_background(&tab, cx);
                }
            }
            PageEvent::Opened { opener, page, url, foreground } => {
                // What an agent's own tab opens is the agent's too: behind the page the person looks at, silent.
                let agent = self.tabs_by_page.get(&opener).and_then(|opener| crate::agent::owner_of_tab(opener, cx));
                let foreground = foreground && agent.is_none();
                let tab = self.session.open_page_tab(share::opened_page_address(&url), foreground);
                if let Some(opener) = self.tabs_by_page.get(&opener).cloned() {
                    self.session.place_tab_opened(&tab, &opener);
                }
                if let Some(session) = &agent {
                    crate::agent::adopt_child(&tab, session, cx);
                }
                match PageSurface::new(window, cx, reserve_shortcuts) {
                    // SAFETY: the surface's handle is live while the surface is.
                    Ok(surface) if unsafe { self.engine.attach_page(page, surface.parent()) } => {
                        surface.set_page(page, self.engine.clone());
                        surface.set_background(gpui::Hsla::from(Theme::for_window(window).content_background), cx);
                        self.engine.set_hidden(page, !foreground);
                        #[cfg(target_os = "linux")]
                        if foreground {
                            surface.inherit_occlusion();
                        }
                        self.tabs_by_page.insert(page, tab.clone());
                        page_menu::note_tab_page(page);
                        self.pages.insert(
                            tab,
                            LivePage::new(
                                page,
                                surface,
                                window,
                                cx,
                                #[cfg(target_os = "macos")]
                                &self.page_colors,
                            ),
                        );
                    }
                    _ => self.engine.close(page),
                }
                self.show_current_tab(window, cx);
                self.schedule_save(cx);
                let tab = self.tabs_by_page.get(&page).cloned();
                if agent.is_some() {
                    if let Some(tab) = tab {
                        self.agent_mute(&tab, true, cx);
                    }
                } else if !foreground && let Some(tab) = tab {
                    self.note_opened_in_background(&tab, cx);
                }
            }
            PageEvent::PermissionRequested { page, .. } | PageEvent::PermissionWithdrawn { page, .. } => {
                // In a split, the requesting page may not be the selected tab or use its profile.
                let incognito = self.is_incognito();
                let site = self.tabs_by_page.get(&page).and_then(|id| {
                    if incognito || self.pages.get(id)?.page != page {
                        return None;
                    }
                    let tab = self.session.tab(id)?;
                    Some((
                        self.session.tab_profile(tab).unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned()),
                        tab.url(),
                    ))
                });
                self.permissions.event(
                    &event,
                    &self.engine,
                    site.as_ref().map(|(profile, url)| (profile.as_str(), *url)),
                );
                self.sync_permission_prompt(window, cx);
            }
            PageEvent::PasswordSubmitted { page, url, username, password } => {
                self.password_submitted(page, url, username, password, window, cx);
            }
            PageEvent::PasswordFormFound { page, frame, url } => {
                self.password_form_found(page, frame, url, window, cx);
            }
            PageEvent::DownloadUpdated(download) => self.download_updated(download, cx),
            PageEvent::Closed(page) => {
                self.finish_asked_close(page, window, cx);
                self.side_panel_page_closed(page);
                if self.password_prompt.as_ref().is_some_and(|open| open.page == page) {
                    self.close_password_prompt(cx);
                }
                self.permissions.event(&event, &self.engine, None);
                self.sync_permission_prompt(window, cx);
                self.closing.remove(&page);
                self.editor_exits.remove(&page);
                self.easel_page_event(page, true, cx);
                self.chat_page_event(page, true, cx);
                page_menu::forget_tab_page(page);
                if let Some(tab) = self.tabs_by_page.remove(&page) {
                    self.pages.remove(&tab);
                    self.forget_page_language(&tab, cx);
                    self.tab_media.forget(&tab);
                    self.audible.remove(&tab);
                    self.crashes.forget(&tab);
                    // A tab the shell closes has let go of its page by now. This one closed by itself: by its script, by
                    // an extension, or because all it did was start a download.
                    self.tab_page_gone(&tab, window, cx);
                }
                if self.shown_page == Some(page) {
                    self.dismiss_find_bar(cx);
                }
            }
            PageEvent::Created(page) => {
                if let Some(live) = self.pages.values().find(|live| live.page == page) {
                    live.surface.page_created();
                }
                self.easel_page_event(page, false, cx);
                self.chat_page_event(page, false, cx);
            }
            PageEvent::KeyOffered { page, key_code, characters, modifiers, unhandled } => {
                self.page_key_offered(page, key_code, &characters, modifiers, unhandled, window, cx);
            }
            PageEvent::ReservedKey(page, id) => match super::page_shortcuts::history_direction(id, cx) {
                Some(redo) => self.unhandled_page_undo(page, redo, window, cx),
                None => dispatch_reserved_key(id, window, cx),
            },
            PageEvent::FaviconChanged(page, icon_url) => {
                // The page's icon from its address, as the AppKit interface loads it; the engine's own record of it
                // serves restored pages.
                if !self.is_incognito()
                    && let Some((tab, url)) = tab_of(&page)
                        .and_then(|tab| self.session.tab(&tab))
                        .map(|tab| (tab.id().to_owned(), tab.url().to_owned()))
                {
                    favicons::note_named(&tab, &url);
                    let executor = cx.background_executor().clone();
                    cx.spawn(async move |this, cx| {
                        if let Some(data) = favicons::fetch(icon_url, executor).await
                            && favicons::store(&url, &data)
                        {
                            this.update(cx, |_, cx| cx.notify()).ok();
                        }
                    })
                    .detach();
                }
            }
            PageEvent::FindResult { page, matches, active, .. } => {
                if self.shown_page == Some(page)
                    && let Some((bar, ..)) = &self.find_bar
                {
                    bar.update(cx, |bar, cx| bar.set_matches(matches, active, cx));
                }
            }
            PageEvent::AudibleChanged { page, audible } => {
                if let Some(tab) = tab_of(&page) {
                    if audible {
                        self.audible.insert(tab);
                    } else {
                        self.audible.remove(&tab);
                    }
                }
            }
            PageEvent::MediaChanged { page, audible, playing, paused, video, title } => {
                if let Some(tab) = tab_of(&page) {
                    let end = self.tab_media.media_changed(&tab, audible, playing, paused, video, title);
                    self.picture_in_picture_ended(&tab, end, window, cx);
                }
            }
            PageEvent::PictureInPictureChanged { page, active } => {
                if let Some(tab) = tab_of(&page) {
                    let end = self.tab_media.picture_in_picture_changed(&tab, active);
                    self.picture_in_picture_ended(&tab, end, window, cx);
                }
            }
            PageEvent::CaptureChanged { page, video, audio } => {
                if let Some(tab) = tab_of(&page) {
                    self.tab_media.capture_changed(&tab, video || audio);
                }
            }
            PageEvent::DisplayMediaRequested { page, request, origin, sources_json } => {
                self.display_media_requested(page, request, origin, sources_json, window, cx);
            }
            PageEvent::TabShareChanged { page, shared } => {
                if let Some(capturer) = tab_of(&page) {
                    self.tab_media.tab_share_changed(capturer, shared.map(|page| tab_of(&page).unwrap_or_default()));
                }
            }
            #[cfg(target_os = "macos")]
            PageEvent::ActionPopup { page, url, request } => self.requested_popup(page, &url, request, window, cx),
            PageEvent::ExtensionPanel { page, url, open, contextual } => {
                self.request_extension_panel(page, &url, open, contextual, window, cx);
            }
            PageEvent::Focused(page) => {
                let tab = tab_of(&page);
                // A click in a tab's page closes an extension's popup, as a click anywhere else in the window does.
                if tab.is_some() {
                    self.close_extension_popup(cx);
                }
                #[cfg(not(target_os = "macos"))]
                if self
                    .page_taking_keyboard
                    .is_some_and(|(taking, since)| taking != page && since.elapsed() < PAGE_TAKES_KEYBOARD)
                {
                    return;
                }
                // A click in a pane's page focuses that pane.
                if let Some(tab) = tab
                    && self.session.shown_tab().is_some_and(|shown| shown.id() != tab)
                    && self.shown_split().is_some_and(|group| group.tab_ids.contains(&tab))
                {
                    self.focus_split_pane(&tab, window, cx);
                }
            }
            PageEvent::SecurityChanged { page, url, level } => {
                if let Some(tab) = tab_of(&page)
                    && let Some(current) = self.session.tab(&tab)
                    && let Some(live) = self.pages.get_mut(&tab)
                    && live.page == page
                    && record_security(&mut live.security, current.url(), url, level)
                {
                    if self.session.shown_tab().is_some_and(|shown| shown.id() == tab) {
                        self.refresh_site_controls(window, cx);
                    }
                    cx.notify();
                }
            }
            PageEvent::StatusChanged(page, url) => {
                self.link_status_changed(page, &url, cx);
                self.max_link_status(page, &url, cx);
            }
            #[cfg(windows)]
            PageEvent::WebViewCreationFailed(page) => {
                let Some(tab) = tab_of(&page) else { return };
                if crate::engine::engines().is_some_and(|engines| engines.fallback_to_chrome()) {
                    self.unload_page(&tab);
                    self.load_page(&tab, true, window, cx);
                    self.show_current_tab(window, cx);
                } else {
                    self.page_gone(page, -1, window, cx);
                }
            }
            PageEvent::RenderProcessGone { page, status } => {
                if self.tabs_by_page.contains_key(&page) {
                    self.note_event(issue::Event::RendererExited, Some(page));
                }
                self.permissions.event(&event, &self.engine, None);
                self.sync_permission_prompt(window, cx);
                self.page_gone(page, status, window, cx)
            }
            PageEvent::FullscreenChanged { page, fullscreen } => {
                self.page_fullscreen_changed(page, fullscreen, window, cx)
            }
            // The page's context menu on Windows and Linux.
            PageEvent::ContextMenu(page, params) => self.show_page_context_menu(page, params, window, cx),
            // The shared window listener handles these before dispatching the page's other events.
            PageEvent::DialogRequested { page, .. } => self.page_asks_before_closing(page),
            PageEvent::CloseKept(page) => {
                self.asked_closes.remove(&page);
            }
            PageEvent::DialogClosed { .. } => {}
            // window.focus(), a notification's click handler: the tab shows and the window comes forward, unless the
            // app started in the background (`--no-activate`).
            PageEvent::ActivateRequested(page) => {
                if let Some(tab) = tab_of(&page) {
                    if self.session.shown_tab().is_none_or(|shown| shown.id() != tab) {
                        self.select_tab(&tab, window, cx);
                    }
                    self.come_forward(window, cx);
                }
            }
            // The app posts these itself (`ui::site_notifications`), before any window.
            PageEvent::NotificationShown(_) | PageEvent::NotificationClosed(_) => {}
            // The tab switcher watches Control's state itself (`switcher.rs`).
            PageEvent::ModifierReleased(_) => {}
            PageEvent::AllClosed => {}
        }
        cx.notify();
    }

    // MARK: Actions

    fn select_tab(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.note_event(issue::Event::TabSelected, None);
        self.session.select_tab(tab);
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    /// The tab's video left Picture in Picture. Back to Tab shows the tab and brings the window to the front of every
    /// app, also when the tab is the shown one behind another app. A video that came back by itself brings its tab
    /// forward only when another one shows: selecting a tab takes its video out too, and an agent selecting it in the
    /// background must not take the person's keyboard.
    fn picture_in_picture_ended(
        &mut self,
        tab: &str,
        end: crate::media::PictureInPictureEnd,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::media::PictureInPictureEnd;

        if end == PictureInPictureEnd::Stays || self.session.tab(tab).is_none() {
            return;
        }
        if self.session.shown_tab().is_none_or(|shown| shown.id() != tab) {
            self.select_tab(tab, window, cx);
        } else if end == PictureInPictureEnd::Returned {
            return;
        }
        self.come_forward(window, cx);
    }

    /// The window comes to the front of every app with the keyboard, unless the app started in the background
    /// (`--no-activate`).
    fn come_forward(&self, window: &Window, cx: &mut Context<Self>) {
        if !crate::launch::args().iter().any(|argument| argument == "--no-activate") {
            window.activate_window();
            cx.activate(true);
        }
    }

    /// Mute or Unmute: the tab's page goes silent or plays again, as the AppKit row's speaker does.
    fn set_tab_muted(&mut self, tab: &str, muted: bool, cx: &mut Context<Self>) {
        if muted {
            self.muted.insert(tab.to_owned());
        } else {
            self.muted.remove(tab);
        }
        if let Some(live) = self.pages.get(tab) {
            self.engine.set_muted(live.page, muted);
        }
        cx.notify();
    }

    /// Closes a tab as a person does: a tab of Today goes to the Archive, as the Mac app archives it.
    fn close_tab_id(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.close_tab_id_with(tab, true, window, cx);
    }

    fn note_archive_edit(&mut self, before: Option<u64>, key: &str, cx: &mut Context<Self>) {
        if let Some(token) = self.session.archive_undo_token()
            && Some(token) != before
        {
            self.show_archive_note(crate::ui::settings::t(key), token, cx);
        }
    }

    /// One batch has one Undo step. Publish its final token only once, after all closes. Like one closed tab, a batch
    /// that archives one tab is quiet; Clear always answers.
    fn archive_batch(
        &mut self,
        name: &'static str,
        tabs: impl IntoIterator<Item = impl AsRef<str>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let before = self.session.archive_undo_token();
        self.session.begin_undo_batch(name);
        let mut archived = 0;
        for tab in tabs {
            archived += usize::from(self.close_tab_id_with(tab.as_ref(), true, window, cx));
        }
        self.session.end_undo_batch();
        if let Some(key) = archive_note(name, archived) {
            self.note_archive_edit(before, key, cx);
        }
    }

    /// Closes a tab, a Today tab into the Archive; Undo brings it back when `registers_undo`, as for every tab the
    /// person closes, and not for one archived by itself.
    fn close_tab_id_with(
        &mut self,
        tab: &str,
        registers_undo: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        if crate::ui::settings::accounts::is_sign_in_tab(tab, cx) {
            self.close_tab_quietly(tab, window, cx);
            return false;
        }
        self.note_event(issue::Event::TabClosed, None);
        let archived = self
            .session
            .tab_record(tab)
            .filter(|record| record.placement == openarc_core::sync::model::CoreTabPlacement::Temporary)
            // An empty note leaves nothing to restore.
            .filter(|_| !self.is_empty_note_tab(tab))
            .zip(self.session.tab(tab).map(|tab| tab.display_title()));
        // The store archives only a tab it holds as it is now: a tab closed before the next save (opened, renamed or
        // gone to another page a moment ago) is saved first.
        if archived.is_some() && self.save_task.is_some() {
            self.save_now();
        }
        // Where it was: Undo brings it back there, and so does a write that fails.
        let place = archived.as_ref().and_then(|_| self.session.place_of(tab));
        self.close_tab_quietly(tab, window, cx);
        let Some((record, title)) = archived else { return false };
        if self.session.tab(tab).is_some() {
            return false;
        }
        let Some(storage) = self.storage.clone() else {
            if let Some(place) = place.filter(|_| registers_undo) {
                self.session.record_closed(record, place, None);
            }
            return false;
        };
        match self.session.archive_closed(storage.as_ref(), record, title, place, registers_undo) {
            Ok(_) => {
                windows::archive_edited(cx);
                true
            }
            Err(error) => {
                // The tab is back in its row when its place was known: nothing was stored, lost or sent.
                log::error!("archiving the tab failed: {error:#}");
                self.show_current_tab(window, cx);
                cx.notify();
                false
            }
        }
    }

    /// Delete Space or Delete Folder from its menu: one with tabs asks first, then goes to the Archive with them, as
    /// the Mac app's `BrowserContainerDeletion`.
    pub(super) fn request_delete_container(
        &mut self,
        kind: openarc_core::sync::model::CoreTabArchiveGroupKind,
        id: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        use crate::ui::settings::{t, tf};
        use openarc_core::sync::model::CoreTabArchiveGroupKind;
        let (name, tabs, message) = match kind {
            CoreTabArchiveGroupKind::Space => {
                let Some(space) = self.session.spaces.iter().find(|space| space.id == id) else { return };
                (space.title.clone(), self.session.space_tabs(id), t("browser.delete_space.message"))
            }
            CoreTabArchiveGroupKind::Folder => {
                let Some(folder) = self.session.folders.iter().find(|folder| folder.id == id) else { return };
                (folder.title.clone(), self.session.folder_tabs(id), t("browser.delete_folder.message"))
            }
        };
        if tabs.is_empty() {
            self.delete_container_to_archive(kind, id, true, window, cx);
            return;
        }
        let title = tf("browser.delete_container.title", &[&name]);
        let id = id.to_owned();
        cx.spawn_in(window, async move |this, cx| {
            let question = openarc_native::Confirmation {
                title: &title,
                message: &message,
                confirm: &t("browser.delete_container.confirm"),
                cancel: &t("browser.action.cancel"),
                suppression: None,
            };
            if !crate::ui::dialogs::confirm_removal(cx, &question, "trash").await.0 {
                return;
            }
            this.update_in(cx, |this, window, cx| {
                // A peer or sync can add tabs while the question is open.
                let current = match kind {
                    CoreTabArchiveGroupKind::Space => this.session.space_tabs(&id),
                    CoreTabArchiveGroupKind::Folder => this.session.folder_tabs(&id),
                };
                if current != tabs {
                    this.request_delete_container(kind, &id, window, cx);
                } else {
                    this.delete_container_to_archive(kind, &id, true, window, cx);
                }
            })
            .ok();
        })
        .detach();
    }

    /// Deletes a Space or folder: its tabs close and go to the Archive as one entry, in the session write that
    /// removes them, and `records` puts its Undo on the stack. What went, for Undo, with the entry's id.
    pub(super) fn delete_container_to_archive(
        &mut self,
        kind: openarc_core::sync::model::CoreTabArchiveGroupKind,
        id: &str,
        records: bool,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<(openarc_core::sync::model::CoreTabArchiveGroup, Option<String>)> {
        use openarc_core::sync::model::CoreTabArchiveGroupKind;
        if kind == CoreTabArchiveGroupKind::Space && self.session.spaces.len() < 2 {
            return None;
        }
        let archived_at =
            std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0., |since| since.as_secs_f64());
        let entry = openarc_core::sync::archive::tab_archive_group_entry(
            self.session.snapshot(),
            kind,
            id.to_owned(),
            crate::session::new_id(),
            archived_at,
        )?;
        let group = entry.group.clone()?;
        let previous = self.session.selected_space().id.clone();
        let tabs = openarc_core::sync::archive::archived_tab_ids(&entry);
        let archive_id = (!tabs.is_empty()).then(|| entry.id.clone());
        let storage = self.storage.as_deref();
        self.session.commit_container_edit(|next| {
            for tab in &tabs {
                next.close_tab(tab);
            }
            let deleted = match kind {
                CoreTabArchiveGroupKind::Space => next.delete_space(id),
                CoreTabArchiveGroupKind::Folder => next.delete_folder(id),
            };
            if !deleted {
                return None;
            }
            if archive_id.is_some() {
                storage?
                    .archive(next.snapshot(), entry)
                    .inspect_err(|error| log::error!("archiving the deleted tabs failed: {error:#}"))
                    .ok()?;
            }
            Some(())
        })?;
        for tab in &tabs {
            self.unload_page(tab);
            self.tab_media.forget(tab);
        }
        if archive_id.is_some() {
            self.container_archive_changed(cx);
        }
        if records {
            let before = self.session.archive_undo_token();
            self.session.record_deleted_group(group.clone(), archive_id.clone());
            let key = match kind {
                CoreTabArchiveGroupKind::Space => "browser.toast.deleted_space",
                CoreTabArchiveGroupKind::Folder => "browser.toast.deleted_folder",
            };
            self.note_archive_edit(before, key, cx);
        }
        self.space_selected(previous, window, cx);
        cx.notify();
        Some((group, archive_id))
    }

    fn container_archive_changed(&mut self, cx: &mut Context<Self>) {
        if self.session.window_profile() == crate::profiles::WINDOW_PROFILE {
            crate::sync::send(crate::sync::SyncCommand::LocalSaved);
        }
        windows::archive_edited(cx);
    }

    fn restore_container(
        &mut self,
        group: &openarc_core::sync::model::CoreTabArchiveGroup,
        archive_id: Option<&str>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<String> {
        let previous = self.session.selected_space().id.clone();
        let storage = self.storage.as_deref();
        let id = self.session.commit_container_edit(|next| {
            let id = next.restore_archive_group(group, None)?;
            if let Some(archive) = archive_id {
                let snapshot = next.snapshot();
                let first = snapshot.tabs.len().checked_sub(group.tabs.len())?;
                let tab = snapshot.tabs.get(first)?.id.clone()?;
                storage?
                    .restore_archived(snapshot, archive, &tab)
                    .inspect_err(|error| log::error!("restoring the deleted tabs failed: {error:#}"))
                    .ok()?;
            }
            Some(id)
        })?;
        if archive_id.is_some() {
            self.container_archive_changed(cx);
        }
        self.space_selected(previous, window, cx);
        use crate::ui::settings::{t, tf};
        if group.kind == openarc_core::sync::model::CoreTabArchiveGroupKind::Space {
            self.show_page_tool_note(t("browser.toast.restored_space"), cx);
        } else if let Some(folder) = self.session.folders.iter().find(|folder| folder.id == id)
            && folder.space_id != self.session.selected_space().id
            && let Some(space) = self.session.spaces().iter().find(|space| space.id == folder.space_id)
        {
            self.show_action_note(
                tf("browser.toast.restored_folder_to", &[&space.title]),
                t("browser.toast.go_to_space"),
                page_note::NoteAction::ViewFolder(id.clone()),
                cx,
            );
        } else {
            self.show_page_tool_note(t("browser.toast.restored_folder"), cx);
        }
        cx.notify();
        Some(id)
    }

    /// Set Profile chosen: asks first, as the Mac app does unless told not to, then moves the Space.
    pub(super) fn request_space_profile(
        &mut self,
        space_id: &str,
        directory: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        let current = self.session.space_profile(space_id);
        if current.as_deref().unwrap_or(crate::profiles::WINDOW_PROFILE) == directory
            || !windows::can_open_profile(directory, cx)
        {
            return;
        }
        let Some(space) = self.session.spaces.iter().find(|space| space.id == space_id) else { return };
        let space_title = if space.title.is_empty() {
            crate::ui::settings::t("browser.share.kind.space")
        } else {
            space.title.clone()
        };
        let profile_name = crate::profiles::profiles()
            .iter()
            .find(|profile| profile.directory_name == directory)
            .map_or_else(|| directory.to_owned(), crate::profiles::name);
        if !openarc_native::defaults_bool(CONFIRMS_PROFILE_MOVES, true) {
            self.set_space_profile(space_id, directory, window, cx);
            return;
        }
        let title = crate::ui::settings::tf("browser.profile_move.space_title", &[&space_title]);
        let message = crate::ui::settings::tf("browser.profile_move.space_message", &[&space_title, &profile_name]);
        let (space_id, directory) = (space_id.to_owned(), directory.to_owned());
        cx.spawn_in(window, async move |this, cx| {
            let question = openarc_native::Confirmation {
                title: &title,
                message: &message,
                confirm: ts("browser.profile_move.space_confirm"),
                cancel: ts("browser.action.cancel"),
                suppression: Some(ts("browser.profile_move.dont_ask")),
            };
            let (confirmed, suppressed) = crate::ui::dialogs::confirm(cx, &question).await;
            if !confirmed {
                return;
            }
            if suppressed {
                openarc_native::set_defaults_bool(CONFIRMS_PROFILE_MOVES, false);
            }
            this.update_in(cx, |this, window, cx| this.set_space_profile(&space_id, &directory, window, cx)).ok();
        })
        .detach();
    }

    /// Set Profile ▸ New Profile…: a profile named after the Space, which takes it at once, as the Mac app's
    /// `moveSpaceToNewProfile`.
    pub(super) fn move_space_to_new_profile(&mut self, space_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.session.spaces.iter().find(|space| space.id == space_id) else { return };
        let name = if space.title.is_empty() {
            crate::ui::settings::t("browser.share.kind.space")
        } else {
            space.title.clone()
        };
        if let Some(directory) = crate::profiles::create(&name) {
            self.set_space_profile(space_id, &directory, window, cx);
        }
    }

    /// The Space takes another profile; its open pages close and load again there when shown, since a page cannot
    /// change where it keeps its data.
    fn set_space_profile(&mut self, space_id: &str, directory: &str, window: &mut Window, cx: &mut Context<Self>) {
        if !windows::can_open_profile(directory, cx) || !self.session.set_space_profile(space_id, directory) {
            return;
        }
        for tab in self.session.space_tabs(space_id) {
            if self.session.tab(&tab).is_some_and(|tab| !tab.is_favorite()) {
                self.remove_peek(&tab, cx);
                self.unload_page(&tab);
            }
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
        cx.notify();
    }

    /// The tab's page goes; the tab stays, to load again when shown. The closing page no longer speaks for the tab,
    /// so its last events (closed among them) leave a page the tab gets meanwhile alone.
    pub(super) fn unload_page(&mut self, tab: &str) {
        self.translation_fallbacks.remove(tab);
        self.translation_watches.remove(tab);
        self.page_languages.remove(tab);
        if let Some(live) = self.pages.remove(tab) {
            self.tabs_by_page.remove(&live.page);
            self.tab_media.forget(tab);
            self.audible.remove(tab);
            page_menu::forget_tab_page(live.page);
            live.surface.yield_focus();
            // X11 keeps the holder alive during close. An empty mapped holder covers the next page.
            live.surface.hide();
            self.engine.close(live.page);
            if self.shown_page == Some(live.page) {
                self.shown_page = None;
            }
            self.closing.insert(live.page, live.surface);
        }
    }

    fn remove_tab_with_undo(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.remove_tab_with_undo(tab) {
            self.remove_peek(tab, cx);
            self.unload_page(tab);
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    /// The tab goes with a page that closed by itself. One that only downloaded a file leaves nothing in the Archive.
    fn tab_page_gone(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        let source = self.session.tab(tab).map(|tab| tab.url().to_owned()).unwrap_or_default();
        if self.session.can_close_download_tab(tab, &source) {
            self.session.restore_download_favorite(tab);
            self.close_tab_quietly(tab, window, cx);
        } else {
            self.close_tab_id(tab, window, cx);
        }
    }

    /// Closes a tab without creating an individual Archive entry.
    fn close_tab_quietly(&mut self, tab: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.remove_peek(tab, cx);
        self.unload_page(tab);
        if self.session.close_tab(tab) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    fn new_tab(&mut self, _: &NewTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.opens_new_tab() {
            self.dismiss_command_bar(window, cx);
        } else {
            self.open_command_bar(CommandBarMode::NewTab, window, cx);
        }
    }

    fn open_location(&mut self, _: &OpenLocation, window: &mut Window, cx: &mut Context<Self>) {
        match self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            Some(tab) => self.open_command_bar(CommandBarMode::Location(tab), window, cx),
            None => self.open_command_bar(CommandBarMode::NewTab, window, cx),
        }
    }

    fn close_tab(&mut self, _: &CloseTab, window: &mut Window, cx: &mut Context<Self>) {
        if self.command_bar.is_some() {
            self.dismiss_command_bar(window, cx);
            return;
        }
        // Several tabs picked in the sidebar leave together.
        if self.archive_picked(window, cx) {
            return;
        }
        if let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            self.close_tab_asking(&tab, window, cx);
        }
    }

    fn page_command(&mut self, command: PageCommand) {
        if let Some(page) = self.shown_page() {
            self.engine.command(page, command);
        }
    }

    fn reload(&mut self, _: &Reload, _: &mut Window, _: &mut Context<Self>) {
        let loading = self.session.shown_tab().is_some_and(|tab| tab.loading);
        self.page_command(if loading { PageCommand::Stop } else { PageCommand::Reload });
    }

    fn go_back(&mut self, _: &GoBack, _: &mut Window, _: &mut Context<Self>) {
        self.page_command(PageCommand::Back);
    }

    fn go_forward(&mut self, _: &GoForward, _: &mut Window, _: &mut Context<Self>) {
        self.page_command(PageCommand::Forward);
    }

    /// What the app menus show for this window; they are set again when it changes.
    pub(crate) fn menu_state(&self, window: &Window, cx: &Context<Self>) -> super::app_menu::MenuState {
        let space = self.session.selected_space();
        super::app_menu::MenuState {
            sidebar_visible: self.sidebar_shows(),
            sidebar_on_right: self.sidebar_on_right,
            sidebar_rail: self.sidebar_sizing.size.rail,
            pinned_collapsed: space.is_pinned_section_collapsed,
            shown_pinned: self.session.shown_tab().is_some_and(|tab| tab.is_pinned()),
            spaces: self.session.spaces().iter().map(|space| space.title.clone()).collect(),
            space_ids: self.session.spaces().iter().map(|space| space.id.clone()).collect(),
            can_add_split: self
                .session
                .shown_tab()
                .is_some_and(|tab| self.session.split_panes(tab.id()).len() < openarc_core::split_view::MAXIMUM_PANES),
            in_split: self.shown_split().is_some(),
            split_vertical: self
                .shown_split()
                .is_some_and(|group| group.orientation == openarc_core::sync::model::CoreTabSplitOrientation::Vertical),
            split_expanded: self.shown_split().is_some()
                && self.expanded_split_pane == self.session.shown_tab().map(|tab| tab.id().to_owned()),
            profiles: crate::profiles::profiles()
                .iter()
                .map(|profile| (profile.directory_name.clone(), crate::profiles::name(profile)))
                .collect(),
            space_profile: self
                .session
                .space_profile(&space.id)
                .unwrap_or_else(|| crate::profiles::WINDOW_PROFILE.to_owned()),
            can_edit_boost: self.current_boost_host().is_some(),
            site_has_boost: self.current_site_has_boost(),
            recently_closed: self.recently_closed(),
            mobile_tabs: crate::ui::sync::mobile_groups(self.session.window_profile(), self.is_incognito())
                .into_iter()
                .flat_map(|group| {
                    group.tabs.into_iter().take(50).map(move |tab| {
                        let url = tab.record.url_string;
                        let address = openarc_core::search::text::page_address(url.clone());
                        let title = tab.record.title.or(address).unwrap_or_else(|| url.clone());
                        let label = match &group.name {
                            Some(name) => format!("{name} · {title}"),
                            None => title,
                        };
                        (label, url)
                    })
                })
                .collect(),
            can_watch_page: self.can_watch_page(),
            can_describe_boost: self.can_describe_boost(),
            can_use_page_tools: self.can_use_page_tools(),
            can_capture_area: self.can_capture_area(),
            reader_shown: self.is_reader_shown(),
            site_dark_mode_on: self.is_site_dark_mode_on(),
            can_install_site: self.can_install_site(),
            can_highlight_selection: self.can_highlight_selection(),
            can_go_back: self.session.shown_tab().is_some_and(|tab| tab.can_go_back),
            site_toolbar: self.site_toolbar_enabled(),
            bookmarks_bar: self.shows_bookmarks_bar(),
            extra: self.menu_extras(window, cx),
        }
    }

    fn close_window(&mut self, _: &CloseWindow, window: &mut Window, cx: &mut Context<Self>) {
        // Elsewhere than on the Mac the window goes without asking its close handler.
        if cfg!(target_os = "macos") || self.window_should_close(window, cx) {
            crate::platform::perform_close(window, cx);
        }
    }

    fn copy_url(&mut self, _: &CopyUrl, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_page_link(false, cx);
    }

    fn copy_url_as_markdown(&mut self, _: &CopyUrlAsMarkdown, _: &mut Window, cx: &mut Context<Self>) {
        self.copy_page_link(true, cx);
    }

    fn copy_page_link(&mut self, markdown: bool, cx: &mut Context<Self>) {
        if let Some(panel) = self.shown_peek_panel() {
            panel.update(cx, |panel, _, cx| panel.copy_link(markdown, cx)).ok();
            return;
        }
        if let Some(tab) = self.session.shown_tab() {
            let title = markdown.then(|| tab.display_title());
            let url = tab.url().to_owned();
            self.copy_tab_link(&url, title.as_deref(), cx);
        }
    }

    fn copy_tab_link(&mut self, url: &str, markdown_title: Option<&str>, cx: &mut Context<Self>) -> bool {
        use crate::ui::settings::t;
        let Some(address) = page_link::clean_address(url) else { return false };
        let text = match markdown_title {
            Some(title) => openarc_core::web::links::markdown_link(title.to_owned(), address.clone()),
            None => address.clone(),
        };
        page_link::copy_plain(text, cx);
        let note =
            if address == url { t("browser.toast.copied_current_url") } else { t("browser.toast.copied_clean_url") };
        if crate::platform::SHARES && openarc_core::share::is_web_address(&address) {
            self.show_action_note(note, t("browser.tab.share_action"), page_note::NoteAction::ShareUrl(address), cx);
        } else {
            self.show_page_tool_note(note, cx);
        }
        true
    }

    fn copy_download(&mut self, path: &std::path::Path, picture: bool, cx: &mut Context<Self>) {
        if crate::platform::copy_file(path, picture, cx) {
            let key = if picture { "browser.toast.copied_image" } else { "browser.toast.copied_file" };
            self.show_page_tool_note(crate::ui::settings::t(key), cx);
        }
    }

    fn stop_loading(&mut self, _: &StopLoading, _: &mut Window, _: &mut Context<Self>) {
        self.page_command(PageCommand::Stop);
    }

    /// Escape returned by a native page. A menu click or Ctrl+. always means Stop Loading.
    fn exit_or_stop(&mut self, _: &ExitOrStop, window: &mut Window, cx: &mut Context<Self>) {
        if !self.perform_exit(window, cx) {
            self.page_command(PageCommand::Stop);
        }
    }

    fn next_tab(&mut self, _: &NextTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.session.tab_at_offset(1) {
            self.select_tab(&tab, window, cx);
        }
    }

    fn go_to_sidebar_item(&mut self, action: &GoToSidebarItem, window: &mut Window, cx: &mut Context<Self>) {
        let items = self.session.sidebar_item_tabs();
        let tab = match action.0 {
            Some(index) => items.get(index),
            None => items.last(),
        };
        if let Some(tab) = tab.cloned() {
            self.select_tab(&tab, window, cx);
        }
    }

    fn previous_tab(&mut self, _: &PreviousTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.session.tab_at_offset(-1) {
            self.select_tab(&tab, window, cx);
        }
    }

    /// Tidy Today Tabs: Max's Tidy Tabs for the shown Space.
    fn tidy_today_tabs(&mut self, _: &TidyTodayTabs, _: &mut Window, cx: &mut Context<Self>) {
        self.tidy_shown_space(cx);
    }

    fn clear_today(&mut self, _: &ClearToday, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.session.selected_space().id.clone();
        self.clear_temporary_tabs(&space, window, cx);
    }

    fn pin_location(&self, tab: &str) -> Option<(String, Option<String>)> {
        self.session
            .tab(tab)
            .filter(|tab| tab.is_pinned())
            .map(|tab| (tab.space_id().to_owned(), tab.record.pinned_folder_id.clone()))
    }

    fn note_pin_change(&mut self, tab: &str, previous: Option<(String, Option<String>)>, cx: &mut Context<Self>) {
        let Some(current) = self.session.tab(tab).filter(|tab| !tab.is_favorite()) else { return };
        if current.is_pinned()
            && let Some(id) = current.record.pinned_folder_id.as_ref()
            && previous.as_ref().and_then(|(_, folder)| folder.as_ref()) != Some(id)
            && let Some(folder) = self.session.folders.iter().find(|folder| &folder.id == id)
        {
            if current.space_id() != self.session.selected_space().id || !self.sidebar_shows_tab_changes() {
                self.show_page_tool_note(
                    crate::ui::settings::tf("browser.toast.pinned_to_folder", &[&folder.title]),
                    cx,
                );
            }
            return;
        }
        let (key, space) = match (previous.as_ref().map(|(space, _)| space.as_str()), current.is_pinned()) {
            (None, true) => ("browser.toast.pinned", current.space_id()),
            (Some(source), false) => ("browser.toast.unpinned", source),
            _ => return,
        };
        if space == self.session.selected_space().id && self.sidebar_shows_tab_changes() {
            return;
        }
        if let Some(space) = self.session.spaces().iter().find(|candidate| candidate.id == space) {
            self.show_page_tool_note(crate::ui::settings::tf(key, &[&space.title]), cx);
        }
    }

    fn unpin_tab(&mut self, _: &UnpinTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        let previous = self.pin_location(&tab);
        if self.session.unpin(&tab) {
            self.note_pin_change(&tab, previous, cx);
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    fn select_space_at(&mut self, action: &SelectSpace, window: &mut Window, cx: &mut Context<Self>) {
        let Some(space) = self.session.spaces().iter().find(|space| space.id == action.0).map(|space| space.id.clone())
        else {
            return;
        };
        let previous = self.session.selected_space().id.clone();
        if space != previous {
            self.session.select_space(&space);
            self.space_selected(previous, window, cx);
        }
    }

    fn rename_space(&mut self, _: &RenameSpace, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.session.selected_space().id.clone();
        self.begin_rename_space(&space, window, cx);
    }

    fn edit_space_theme(&mut self, _: &EditSpaceTheme, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.session.selected_space().id.clone();
        self.open_theme_editor(&space, window, cx);
    }

    fn toggle_open_pinned_tabs(&mut self, _: &ToggleOpenPinnedTabs, _: &mut Window, cx: &mut Context<Self>) {
        let space = self.session.selected_space().id.clone();
        self.session.toggle_pinned_section(&space);
        self.schedule_save(cx);
        cx.notify();
    }

    /// New Folder (⌥⌘N): an empty folder after the selected Space's pinned rows, its name ready to type over, as
    /// the Mac app's `createFolderInSelectedSpace`.
    fn new_folder(&mut self, _: &NewFolder, window: &mut Window, cx: &mut Context<Self>) {
        let space = self.session.selected_space().id.clone();
        self.new_empty_folder(&space, window, cx);
    }

    pub(super) fn new_empty_folder(&mut self, space_id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let folder = self.session.create_empty_folder(space_id);
        self.schedule_save(cx);
        self.begin_rename_folder(&folder, window, cx);
        cx.notify();
    }

    fn duplicate_shown_tab(&mut self, _: &DuplicateTab, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        if self.session.duplicate_tab(&tab).is_some() {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    fn rename_shown_tab(&mut self, _: &RenameTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            self.begin_rename(&tab, window, cx);
        }
    }

    /// Tabs ▸ Reveal Tab in Sidebar, as the Mac app's `revealSelectedTabInSidebar`: a pinned tab's closed section
    /// opens, a hidden sidebar floats out as the hover sidebar, staying until the pointer moves, and the tab's row
    /// scrolls into view.
    fn reveal_current_tab(&mut self, _: &RevealCurrentTab, _: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab().cloned() else { return };
        let space = self.session.selected_space();
        if tab.is_pinned() && space.is_pinned_section_collapsed {
            let space = space.id.clone();
            self.session.toggle_pinned_section(&space);
            self.schedule_save(cx);
        }
        if !self.sidebar_docked() {
            self.hover_sidebar_task = None;
            self.hover_sidebar.set(1., Curve::FLOATING_SIDEBAR);
        }
        self.reveal_tab = Some(tab.id().to_owned());
        cx.notify();
    }

    fn reset_shown_tab(&mut self, _: &ResetTab, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) {
            self.back_to_pinned_page(&tab, window, cx);
        }
    }

    fn set_all_folders_expanded(&mut self, expanded: bool, cx: &mut Context<Self>) {
        let space = self.session.selected_space().id.clone();
        if self.session.set_folders_expanded(&space, expanded) {
            self.schedule_save(cx);
            cx.notify();
        }
    }

    fn next_space(&mut self, _: &NextSpace, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.session.selected_space().id.clone();
        self.session.select_space_offset(1);
        self.space_selected(previous, window, cx);
    }

    fn previous_space(&mut self, _: &PreviousSpace, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.session.selected_space().id.clone();
        self.session.select_space_offset(-1);
        self.space_selected(previous, window, cx);
    }

    pub(super) fn select_space(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        let previous = self.session.selected_space().id.clone();
        self.session.select_space(id);
        self.space_selected(previous, window, cx);
    }

    /// The pages slide to the selected Space a moment after its page shows, and its theme fades in a moment after
    /// they start.
    fn space_selected(&mut self, previous: String, window: &mut Window, cx: &mut Context<Self>) {
        let selected = self.session.selected_space().id.clone();
        if selected != previous {
            if self.pending_split_place.is_some() || self.pending_split_anchor.is_some() {
                self.dismiss_command_bar(window, cx);
            }
            let index = self.session.spaces.iter().position(|space| space.id == selected).unwrap_or(0);
            self.space_pager.set_after(index as f32, Curve::SPACE_SELECT, SPACE_SLIDE_DELAY);
            let from = self.session.spaces.iter().find(|space| space.id == previous).and_then(space_theme::theme);
            self.fade_theme_from(from, SPACE_SLIDE_DELAY);
        }
        self.show_current_tab(window, cx);
        self.schedule_save(cx);
    }

    /// While the window is in front, its shown Space's profile is the active one, whose search engine, download
    /// folder and new-documents app apply (Settings ▸ Profiles).
    pub(super) fn publish_active_profile(&self, window: &Window) {
        if !window.is_window_active() || self.is_spaceless() {
            return;
        }
        let profile = self.session.shown_page_profile();
        crate::ui::settings::prefs::set_active_profile(&profile);
    }

    /// The theme shown now fades in over `from` 0.02 s after the pages start to slide, `slide_delay` from now.
    pub(super) fn fade_theme_from(
        &mut self,
        from: Option<openarc_core::space_theme::CoreSpaceTheme>,
        slide_delay: Duration,
    ) {
        self.theme_from = Some(from);
        self.theme_fade.jump(0.);
        self.theme_fade.set_after(1., Curve::SPACE_THEME, slide_delay + Duration::from_millis(20));
    }

    /// The window's theme: the selected Space's, or while a new Space is set up its draft theme.
    pub(super) fn shown_space_theme(&self) -> Option<openarc_core::space_theme::CoreSpaceTheme> {
        match &self.space_draft {
            Some(draft) => draft.theme.clone().filter(|theme| !theme.colors.is_empty()),
            None => space_theme::theme(self.session.selected_space()),
        }
    }

    /// Shows or hides the sidebar, or keeps the open rail as the sidebar with titles.
    fn toggle_sidebar(&mut self, _: &ToggleSidebar, window: &mut Window, cx: &mut Context<Self>) {
        if self.keeps_tabs_on_top() {
            self.toggle_floating_sidebar(cx);
            return;
        }
        if self.keeps_rail_titles() {
            self.toggle_sidebar_rail(&sidebar_width::ToggleSidebarRail, window, cx);
            return;
        }
        self.sidebar_visible = !self.sidebar_visible;
        // The floating sidebar gives way to the pinned one.
        let floating = self.hover_sidebar.value();
        self.close_rail_for_toggle(floating > 0., window);
        self.drop_hover_sidebar();
        self.sidebar_pin = None;
        if self.sidebar_visible {
            self.restore_sidebar_size();
        }
        if self.sidebar_visible && floating > 0. {
            // Pinned while it floats out over the page, it moves from there into its place at once, keeping the
            // floating look on the way while its border fades (AppKit's `isSidebarOverlayPinning`), and the page
            // makes room beside it.
            let from = -self.sidebar_width + (HOVER_SIDEBAR_INSET + self.sidebar_width) * floating;
            let mut border = Animated::new(1.);
            border.set(0., Curve::EaseOut(SIDEBAR_PIN_BORDER_FADE));
            self.sidebar_pin = Some((from, border));
            self.sidebar_hidden.set(0., Curve::SIDEBAR);
        } else if self.sidebar_visible {
            // The pinned sidebar starts sliding in a moment after it is asked to show.
            self.sidebar_hidden.set_after(0., Curve::SIDEBAR, SIDEBAR_SHOW_DELAY);
        } else {
            // Its rows leave with it: a tooltip one of them shows, or is about to, goes too.
            crate::ui::tooltip::dismiss(self, cx);
            self.sidebar_hidden.set(1., Curve::SIDEBAR);
        }
        cx.notify();
    }

    /// A Find popup can outlive the page or its owner. Remove it even when no page can stop finding.
    fn dismiss_find_bar(&mut self, cx: &mut Context<Self>) {
        let Some((_, _, popup)) = self.find_bar.take() else { return };
        self.clear_page_answer();
        if let Some(page) = self.shown_page.filter(|page| self.tabs_by_page.contains_key(page)) {
            self.engine.stop_finding(page);
        }
        if let Some(popup) = popup {
            popup.update(cx, |_, popup, _| popup.remove_window()).ok();
        }
        cx.notify();
    }

    /// Shows the find bar over the page, or gives it the keyboard again.
    fn find_in_page(&mut self, _: &FindInPage, window: &mut Window, cx: &mut Context<Self>) {
        if self.shown_page.is_none() {
            return;
        }
        if let Some((bar, _, popup)) = &self.find_bar {
            bar.update(cx, |bar, cx| bar.select_text(cx));
            let focus = bar.focus_handle(cx);
            match popup {
                Some(popup) => {
                    popup.update(cx, |_, popup, cx| crate::platform::focus_popup_field(popup, &focus, cx)).ok();
                }
                None => window.focus(&focus, cx),
            }
            return;
        }
        let theme = Theme::for_window(window);
        let bar = cx.new(|cx| find_bar::FindBar::new(theme, cx));
        let subscription = cx.subscribe_in(&bar, window, |this, _, event: &find_bar::FindEvent, window, cx| {
            match event {
                find_bar::FindEvent::Find { text, forward, next } => {
                    let Some(page) = this.shown_page else { return };
                    // New text: Ask on Page's answer to the old goes.
                    if !*next {
                        this.clear_page_answer();
                    }
                    if text.is_empty() {
                        this.engine.stop_finding(page);
                    } else {
                        this.engine.find(page, text, *forward, *next);
                    }
                }
                // Command-Return, or Return without a match: Ask on Page for a question, else the next match.
                find_bar::FindEvent::Ask(text) => {
                    let Some(page) = this.shown_page else { return };
                    if this.offers_ask_on_page(text) {
                        this.ask_on_page(text, window, cx);
                    } else if !text.is_empty() {
                        this.engine.find(page, text, true, true);
                    }
                }
                find_bar::FindEvent::Dismissed => {
                    this.dismiss_find_bar(cx);
                    this.focus_page(window, cx);
                }
            }
        });
        let popup = if crate::platform::pages_cover_the_window() {
            self.open_find_bar_popup(&bar, window, cx)
        } else {
            window.focus(&bar.focus_handle(cx), cx);
            None
        };
        self.find_bar = Some((bar, subscription, popup));
        cx.notify();
    }

    /// Where pages cover the window (Windows, Linux), the find bar shows in a pop-up window the browser window
    /// owns, 10 pt inside the page's top trailing corner, as the command bar does.
    fn open_find_bar_popup(
        &self,
        bar: &Entity<find_bar::FindBar>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<WindowHandle<find_bar::FindBar>> {
        let (content_left, content_width) = self.page_frame_at_rest(window.viewport_size().width);
        let x = content_left + content_width - find_bar::INSET - find_bar::WIDTH;
        let y = self.page_top() + find_bar::INSET;
        let options = WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(WindowBounds::Windowed(Bounds::new(
                crate::platform::popup_origin(window) + point(x, y),
                size(find_bar::WIDTH, find_bar::HEIGHT),
            ))),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: WindowBackgroundAppearance::Opaque,
            ..WindowOptions::default()
        };
        let owner = crate::platform::native_window(window);
        let root = bar.clone();
        cx.open_window_sync(options, move |popup, cx| {
            crate::platform::own_popup(popup, owner, x, y);
            let weak = root.downgrade();
            popup.on_window_should_close(cx, move |_, cx| {
                weak.update(cx, |_, cx| cx.emit(find_bar::FindEvent::Dismissed)).ok();
                true
            });
            crate::platform::focus_popup_field(popup, &root.focus_handle(cx), cx);
            root
        })
        .map_err(|error| log::error!("cannot open the find bar: {error:#}"))
        .ok()
    }

    fn quit(&mut self, _: &Quit, window: &mut Window, cx: &mut Context<Self>) {
        self.request_quit(QuitIntent::Exit, window, cx);
    }

    fn request_quit(&mut self, intent: QuitIntent, window: &mut Window, cx: &mut Context<Self>) {
        use crate::ui::settings::{prefs, t};
        use openarc_core::quit_warning::{CoreQuitWarning, quit_warning};
        thread_local! {
            /// Whether the quit warning shows, so another Quit waits for its answer.
            static ASKING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
        }
        if ASKING.get() {
            return;
        }
        // The Mac app quits to put an update in place, or to start the build now on disk: the toast's Restart was
        // the answer already, as in the AppKit interface.
        if openarc_native::updates::installing() {
            self.quit_stored(intent, window, cx);
            return;
        }
        // Downloads under way in any window would be cancelled, so Quit asks about them first; Settings' Warn Before
        // Quitting asks while tabs are open. One sheet on the window, as the Mac app's quit warning.
        let warning = quit_warning(
            // The engine dialog already asked to restart. Downloads still need a separate warning.
            !intent.restarts() && prefs::flag(prefs::key::WARN_BEFORE_QUITTING, true),
            self.session.tabs().len() as u64,
            u64::from(self.download_history.read(cx).has_active_downloads() || windows::downloads_active(cx)),
        );
        let (title, message) = match warning {
            CoreQuitWarning::None => {
                self.quit_stored(intent, window, cx);
                return;
            }
            CoreQuitWarning::Downloads => {
                (t("browser.quit_warning.downloads.title"), t("browser.quit_warning.downloads.message"))
            }
            CoreQuitWarning::OpenTabs => {
                (t("browser.settings.quit_warning.title"), t("browser.settings.quit_warning.message"))
            }
        };
        ASKING.set(true);
        let quit = t("browser.settings.quit_warning.quit");
        let cancel = t("browser.settings.quit_warning.cancel");
        let answer =
            window.prompt(gpui::PromptLevel::Warning, &title, Some(&message), &[quit.as_str(), cancel.as_str()], cx);
        cx.spawn_in(window, async move |this, cx| {
            let quits = answer.await == Ok(0);
            ASKING.set(false);
            if quits {
                this.update_in(cx, |this, window, cx| this.quit_stored(intent, window, cx)).ok();
            }
        })
        .detach();
    }

    /// Quits once every window's session is stored; while one cannot be saved, asks whether to save again or to
    /// quit without what is not stored.
    fn quit_stored(&mut self, intent: QuitIntent, window: &mut Window, cx: &mut Context<Self>) {
        let again =
            move |this: &mut Self, window: &mut Window, cx: &mut Context<Self>| this.quit_stored(intent, window, cx);
        if self.stored_or_asks(true, again, window, cx) {
            // A cancelled warning or session recovery must not turn a later ordinary Quit into Restart.
            match intent {
                QuitIntent::Exit => self.quit_now(cx),
                #[cfg(not(target_os = "macos"))]
                QuitIntent::InstallUpdate => {
                    crate::ui::updates::mark_relaunch(cx);
                    self.quit_now(cx);
                }
                QuitIntent::ChangeEngine | QuitIntent::ClearLadybird => {
                    crate::ui::settings::advanced::relaunch_engine(intent, cx)
                }
            }
        }
    }

    pub(super) fn quit_now(&mut self, cx: &mut Context<Self>) {
        self.save_notes(cx);
        self.save_easels(cx);
        self.save_now();
        cx.quit();
    }

    // MARK: Command bar

    fn open_command_bar(&mut self, mode: CommandBarMode, window: &mut Window, cx: &mut Context<Self>) {
        self.open_command_bar_at(mode, None, window, cx);
    }

    /// A click on the address in the sidebar or the toolbar: the command bar on the page shown opens in the
    /// address's place, its address selected (Command-L centers it instead). Without a tab it does nothing.
    fn open_location_from_address(&mut self, anchor: CommandBarAnchor, window: &mut Window, cx: &mut Context<Self>) {
        let Some(tab) = self.session.shown_tab().map(|tab| tab.id().to_owned()) else { return };
        let anchor = self.address_frame(anchor).map(|_| anchor);
        self.open_command_bar_at(CommandBarMode::Location(tab), anchor, window, cx);
    }

    fn address_frame(&self, anchor: CommandBarAnchor) -> Option<Bounds<Pixels>> {
        let id = match anchor {
            CommandBarAnchor::Sidebar => "browser.sidebar.url",
            CommandBarAnchor::Toolbar => "browser.site-toolbar.url",
        };
        self.tooltips.anchors.borrow().get(id).copied()
    }

    fn open_command_bar_at(
        &mut self,
        mode: CommandBarMode,
        anchor: Option<CommandBarAnchor>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        log::debug!("opening the command bar for {mode:?} at {anchor:?}");
        // The command bar takes the place of what the sidebar picked, as AppKit's `toggleCommandBar` drops it.
        self.clear_pick();
        // A shortcut while editing an address opens its own centered field.
        if self.command_bar.as_ref().is_some_and(|open| open.mode != mode || open.anchor != anchor) {
            self.dismiss_command_bar(window, cx);
        }
        if let Some(open) = &self.command_bar {
            let focus = open.bar.focus_handle(cx);
            match open.popup {
                Some(popup) => {
                    popup.update(cx, |_, popup, cx| crate::platform::focus_popup_field(popup, &focus, cx)).ok();
                }
                None => window.focus(&focus, cx),
            }
            return;
        }
        let theme = Theme::for_window(window);
        let text = match &mode {
            CommandBarMode::Location(tab) => self.session.tab(tab).map(|tab| tab.url().to_owned()).unwrap_or_default(),
            CommandBarMode::NewTab => String::new(),
        };
        let bar = cx.new(|cx| CommandBar::new(mode, text, theme, cx));
        let position @ (_, _, width) = self.command_bar_place(&bar, anchor, window, cx);
        // Black and unthemed Spaces use the neutral selection.
        let space = self.shown_space_theme();
        let selection =
            space.as_ref().and_then(space_theme::command_selection).unwrap_or(theme.command_bar_neutral_selection);
        let incognito = self.is_incognito();
        bar.update(cx, |bar, _| {
            bar.width = width;
            bar.compact = anchor.is_some();
            bar.selection = Some(selection);
            bar.search_menu = true;
            if !incognito {
                let profile = self.session.shown_page_profile();
                bar.history = favicons::CommandHistory::open(profile);
            }
        });
        let events = command_bar::subscribe(&bar, window, cx, |this, bar, event, window, cx| match event {
            CommandBarEvent::QueryChanged(query) => {
                if let Some(open) = &mut this.command_bar {
                    open.startup = false;
                }
                this.command_bar_field = bar.read(cx).field(cx);
                if let Some(rows) = bar.read(cx).site_rows(query) {
                    // Scoped text stays local until Return. Cancel any work for the original keyword.
                    this.remote_task = None;
                    this.remote_suggestions = None;
                    this.update_instant_answer(bar, "", cx);
                    bar.update(cx, |bar, cx| bar.set_suggestions(rows, cx));
                } else {
                    let suggestions = this.suggestions_here(bar.read(cx), query, cx);
                    bar.update(cx, |bar, cx| bar.set_suggestions(suggestions, cx));
                    this.update_instant_answer(bar, query, cx);
                    this.load_remote_suggestions(query.clone(), cx);
                }
                this.reposition_command_bar_popup(window, cx);
                this.fit_command_bar_popup(cx);
            }
            CommandBarEvent::OpenAnswer(url) => this.open_instant_answer(url.clone(), window, cx),
            CommandBarEvent::RemovedSuggestion(suggestion) => {
                if let Some(history) = &bar.read(cx).history
                    && let crate::ui::command_bar::Suggestion::Open { url, .. } = suggestion
                {
                    history.remove(url);
                }
                this.fit_command_bar_popup(cx);
            }
            CommandBarEvent::Confirmed(suggestion) => this.confirm_suggestion(suggestion.clone(), window, cx),
            CommandBarEvent::ConfirmedWithInstantLinks(suggestion) => {
                this.confirm_with_instant_links(suggestion.clone(), window, cx)
            }
            CommandBarEvent::Dismissed if this.new_tab_closes_bar() => {}
            CommandBarEvent::Dismissed => {
                if bar.read(cx).left && this.opens_new_tab() {
                    this.note_new_tab_left();
                }
                this.dismiss_command_bar(window, cx);
            }
        });
        // Mouse down on an address can focus the window root before the click opens the field.
        // Dismissing that field should send keys back to the shown pane. A shortcut still
        // restores the original control, including a text field elsewhere in the window.
        let focus_before = if anchor.is_some() { None } else { window.focused(cx) };
        // With no X11 window manager the popup itself must request keyboard focus.
        #[cfg(target_os = "linux")]
        let managed_linux =
            crate::platform::native_window(window).is_null() || openarc_native::x11_has_window_manager();
        #[cfg(not(target_os = "linux"))]
        let managed_linux = false;
        let popup = if command_bar_needs_popup(
            crate::platform::pages_cover_the_window(),
            managed_linux,
            self.shown_page.is_some(),
        ) {
            Self::open_command_bar_popup(&bar, position, window, cx)
        } else {
            window.focus(&bar.focus_handle(cx), cx);
            None
        };
        #[cfg(target_os = "linux")]
        if !managed_linux && let Some(handle) = popup {
            let owner = crate::platform::native_window(window) as u64;
            handle
                .update(cx, |_, popup, _| {
                    openarc_native::stack_popup_owner(crate::platform::native_window(popup) as u64, owner);
                })
                .ok();
        }
        let query = bar.read(cx).query(cx);
        let mode = bar.read(cx).mode.clone();
        self.command_bar_field = bar.read(cx).field(cx);
        let suggestions = self.suggestions_here(bar.read(cx), &query, cx);
        bar.update(cx, |bar, cx| bar.set_suggestions(suggestions, cx));
        self.command_bar = Some(OpenCommandBar {
            startup: false,
            bar,
            mode,
            anchor,
            focus_before,
            popup,
            #[cfg(target_os = "linux")]
            unmanaged_owner: (!managed_linux).then(|| crate::platform::native_window(window) as u64),
            _subscriptions: vec![events],
        });
        self.fit_command_bar_popup(cx);
        cx.notify();
    }

    pub(crate) fn shows_extension_popup(&self) -> bool {
        self.extension_popup.is_some()
    }

    /// Whether the command bar is open for a new tab.
    pub(super) fn opens_new_tab(&self) -> bool {
        self.command_bar.as_ref().is_some_and(|open| open.mode == CommandBarMode::NewTab)
    }

    /// The command bar's left edge, top and width: in the place of the address it opened from (as wide as its text
    /// there, or as the toolbar's address), else centered over the page.
    fn command_bar_place(
        &self,
        bar: &Entity<CommandBar>,
        anchor: Option<CommandBarAnchor>,
        window: &Window,
        cx: &App,
    ) -> (Pixels, Pixels, Pixels) {
        if let Some(anchor) = anchor
            && let Some(frame) = self.address_frame(anchor)
        {
            if anchor == CommandBarAnchor::Toolbar && self.bar_has_page_buttons() {
                return command_bar::tab_frame(frame, window.viewport_size().width);
            }
            return command_bar::compact_frame(
                frame,
                window.viewport_size().width,
                self.sidebar_width,
                bar.read(cx).text_width(window, cx),
                anchor == CommandBarAnchor::Toolbar,
            );
        }
        let viewport = window.viewport_size();
        if let Some(place) = self.pending_split_place
            && let Some(index) = place.pair_index
        {
            let (left, width) = self.page_frame_at_rest(viewport.width);
            let top = self.page_top();
            let gap = theme::CONTENT_EDGE_INSET;
            let panes = split::pane_frames(
                width.into(),
                (viewport.height - top - gap).into(),
                gap.into(),
                2,
                place.orientation == openarc_core::sync::model::CoreTabSplitOrientation::Vertical,
                None,
            );
            let pane = &panes[index];
            let width =
                theme::COMMAND_BAR_WIDTH.min((px(pane.size.width) - theme::SIDEBAR_OUTER_PADDING * 2.).max(px(0.)));
            let x = left + px(pane.origin.x) + (px(pane.size.width) - width) / 2.;
            let y = top + px(pane.origin.y) + command_bar::top_inset(px(pane.size.height)).max(px(split::PANE_BAR));
            return (x, y.min((viewport.height - bar.read(cx).height()).max(px(0.))), width);
        }
        let width = theme::COMMAND_BAR_WIDTH.min((viewport.width - theme::SIDEBAR_OUTER_PADDING * 2.).max(px(0.)));
        ((viewport.width - width) / 2., command_bar::top_inset(viewport.height), width)
    }

    /// Follow the address width or keep the suggestions in view when typing in the bottom pane.
    fn reposition_command_bar_popup(&self, window: &Window, cx: &mut Context<Self>) {
        let Some(open) = self.command_bar.as_ref() else { return };
        if open.anchor.is_none() && self.pending_split_place.is_none_or(|place| place.pair_index.is_none()) {
            return;
        }
        let Some(popup) = open.popup else { return };
        let (x, y, width) = self.command_bar_place(&open.bar, open.anchor, window, cx);
        open.bar.update(cx, |bar, _| bar.width = width);
        let margin = open.bar.read(cx).popup_margin();
        let owner = crate::platform::native_window(window);
        popup.update(cx, |_, popup, _| crate::platform::own_popup(popup, owner, x - margin.left, y - margin.top)).ok();
    }

    /// Opens the command bar in a pop-up window the browser window owns, over the page.
    pub(super) fn open_command_bar_popup(
        bar: &Entity<CommandBar>,
        (x, top, width): (Pixels, Pixels, Pixels),
        window: &mut Window,
        cx: &mut App,
    ) -> Option<WindowHandle<CommandBar>> {
        // Windows rounds a window's corners by 8 pt, less than the panel's: its window is clear around the panel,
        // which draws its own corners, as over the page on the Mac.
        #[cfg(target_os = "linux")]
        let clear = crate::platform::native_window(window).is_null() || openarc_native::x11_compositing();
        #[cfg(not(target_os = "linux"))]
        let clear = cfg!(target_os = "windows");
        bar.update(cx, |bar, _| {
            bar.in_popup = true;
            bar.clear_popup = clear;
        });
        let height = bar.read(cx).height();
        // The panel's place in the browser window; its pop-up is larger by the room for the panel's shadow.
        let margin = bar.read(cx).popup_margin();
        let (x, top) = (x - margin.left, top - margin.top);
        let bounds = Bounds::new(
            crate::platform::popup_origin(window) + point(x, top),
            size(width + margin.left + margin.right, height + margin.top + margin.bottom),
        );
        let options = WindowOptions {
            // On the browser window's display: GPUI places a window on the main one otherwise.
            display_id: window.display(cx).map(|display| display.id()),
            window_bounds: Some(WindowBounds::Windowed(bounds)),
            titlebar: None,
            kind: WindowKind::PopUp,
            focus: true,
            show: true,
            is_movable: false,
            is_resizable: false,
            is_minimizable: false,
            window_background: if clear {
                WindowBackgroundAppearance::Transparent
            } else {
                WindowBackgroundAppearance::Opaque
            },
            ..WindowOptions::default()
        };
        let owner = crate::platform::native_window(window);
        let root = bar.clone();
        let popup = cx
            .open_window_sync(options, move |popup, cx| {
                crate::platform::own_popup(popup, owner, x, top);
                if clear {
                    crate::platform::clear_popup_frame(popup);
                }
                crate::platform::focus_popup_field(popup, &root.focus_handle(cx), cx);
                // Leaving the pop-up, as by clicking elsewhere, dismisses it. A pop-up that never became active
                // (an app in the background cannot take the front) stays until it is used or dismissed.
                root.update(cx, |_, cx| {
                    let was_active = std::cell::Cell::new(false);
                    cx.observe_window_activation(popup, move |bar: &mut CommandBar, popup, cx| {
                        if popup.is_window_active() {
                            was_active.set(true);
                        } else if was_active.get() {
                            #[cfg(windows)]
                            if openarc_native::is_active_popup(crate::platform::native_window(popup) as usize) {
                                return;
                            }
                            bar.leave(cx);
                        }
                    })
                    .detach();
                });
                root
            })
            .map_err(|error| log::error!("cannot open the command bar: {error:#}"))
            .ok()?;
        Some(popup)
    }

    /// What a click in this window does first where the command bar has a window of its own: it takes the keyboard
    /// from it. For a click given inside the app, which moves no keyboard.
    pub(crate) fn leave_command_bar_popup(&self, cx: &mut Context<Self>) {
        if let Some(open) = self.command_bar.as_ref().filter(|open| open.popup.is_some()) {
            open.bar.update(cx, |bar, cx| bar.leave(cx));
        }
    }

    /// Fits the pop-up window to the command bar's suggestions.
    fn fit_command_bar_popup(&self, cx: &mut Context<Self>) {
        let Some(open) = &self.command_bar else {
            return;
        };
        let Some(popup) = open.popup else {
            return;
        };
        let bar = open.bar.read(cx);
        let margin = bar.popup_margin();
        let size = size(bar.width + margin.left + margin.right, bar.height() + margin.top + margin.bottom);
        popup.update(cx, |_, popup, _| crate::platform::fit_popup(popup, size)).ok();
    }

    /// What typed text would open: its address or a search, then open tabs that match it.
    fn suggestions(&self, bar: &CommandBar, query: &str, origin: SuggestionOrigin) -> Vec<Suggestion> {
        let mode = &bar.mode;
        // The address the bar opened with, unedited: that page, then the latest ones.
        if let CommandBarMode::Location(tab) = mode
            && let Some(page) = self.session.tab(tab)
            && query == page.url()
        {
            let mut suggestions = vec![Suggestion::Open {
                url: page.url().to_owned(),
                title: page.display_title(),
                kind: OpenKind::Url,
                detail: None,
            }];
            suggestions.extend(
                self.session
                    .recent_tabs(command_bar::MAXIMUM_VISIBLE_SUGGESTIONS - 1)
                    .into_iter()
                    .filter(|recent| recent.id() != page.id())
                    .map(|recent| Suggestion::SwitchToTab {
                        tab: recent.id().to_owned(),
                        title: recent.display_title(),
                        url: recent.url().to_owned(),
                        space: self.other_space_title(recent),
                    }),
            );
            return suggestions;
        }
        // Before anything is typed, the latest pages are one key away.
        if query.is_empty() {
            return self
                .session
                .recent_tabs(command_bar::MAXIMUM_VISIBLE_SUGGESTIONS)
                .into_iter()
                .map(|tab| Suggestion::SwitchToTab {
                    tab: tab.id().to_owned(),
                    title: tab.display_title(),
                    url: tab.url().to_owned(),
                    space: self.other_space_title(tab),
                })
                .collect();
        }
        self.typed_suggestions(bar, query, origin)
    }

    /// The list for typed text, as the AppKit interface makes it: the text's own page or search, open tabs that
    /// match it, and the search engine's suggestions, put in order by the Rust core (`core_command_bar_assemble`).
    fn typed_suggestions(&self, bar: &CommandBar, query: &str, origin: SuggestionOrigin) -> Vec<Suggestion> {
        let mode = &bar.mode;
        use openarc_core::{
            command_bar::{
                CoreCommandBarInput, CoreCommandSuggestion, CoreCommandSuggestionKind, CoreCommandSuggestionSource,
                command_bar_assemble,
            },
            import::CoreSearchDocument,
            web::navigation::CoreNavigationKind,
        };
        let suggestion =
            |kind, display_text: String, resolved_url: String, tab_ids: Vec<String>| CoreCommandSuggestion {
                kind,
                display_text,
                resolved_url,
                command_id: None,
                tab_ids,
                is_action: false,
                completion_text: None,
            };
        let primary = self.session.resolve(query).map(|resolution| {
            let kind = if resolution.kind == CoreNavigationKind::Search {
                CoreCommandSuggestionKind::Search
            } else {
                CoreCommandSuggestionKind::Url
            };
            suggestion(kind, resolution.display_text, resolution.resolved_url, Vec::new())
        });
        // Open tabs, this Space's first, the one on screen left out; tabs leave room for history.
        let shown = match mode {
            CommandBarMode::Location(tab) => Some(tab.clone()),
            CommandBarMode::NewTab => self.session.shown_tab().map(|tab| tab.id().to_owned()),
        };
        let space = self.session.selected_space().id.clone();
        let mut candidates: Vec<&crate::session::Tab> = self
            .session
            .tabs()
            .iter()
            // Notes come as notes, matched by their text too.
            .filter(|tab| {
                Some(tab.id()) != shown.as_deref()
                    && !tab.url().is_empty()
                    && crate::notes::note_id(tab.url()).is_none()
            })
            .collect();
        candidates.sort_by_key(|tab| tab.space_id() != space);
        let documents = candidates
            .iter()
            .map(|tab| CoreSearchDocument {
                title: tab.display_title(),
                url_string: tab.url().to_owned(),
                visit_count: 0,
                typed_count: 0,
                last_visit: 0.,
            })
            .collect();
        let mut local: Vec<CoreCommandSuggestion> = bar
            .tab_search
            .borrow_mut()
            .search(documents, query, MAX_TAB_SUGGESTIONS as u32)
            .into_iter()
            .filter_map(|position| candidates.get(position as usize))
            .map(|tab| {
                suggestion(
                    CoreCommandSuggestionKind::OpenTab,
                    tab.display_title(),
                    tab.url().to_owned(),
                    vec![tab.id().to_owned()],
                )
            })
            .collect();
        // Notes after the open tabs, four at most.
        let notes = self.note_suggestions(query, 4);
        local.extend(notes.iter().map(|(id, title, _)| {
            suggestion(CoreCommandSuggestionKind::Note, title.clone(), crate::notes::url(id), Vec::new())
        }));
        // What a page row shows after its title: its address, or where a phone's tab comes from.
        let mut details = std::collections::HashMap::<String, String>::new();
        // Then the tabs open on the account's phones and tablets, three at most, matched by the Rust core.
        if !self.is_incognito() {
            let mobile = crate::ui::sync::mobile_tabs(self.session.window_profile(), self.is_incognito());
            let texts = mobile
                .iter()
                .map(|tab| openarc_core::command_bar::CoreMobileTabText {
                    title: tab.record.title.clone(),
                    url_string: tab.record.url_string.clone(),
                })
                .collect();
            for index in openarc_core::command_bar::command_bar_mobile_tabs(query.to_owned(), texts, 3) {
                let Some(tab) = mobile.get(index as usize) else { continue };
                let url = tab.record.url_string.clone();
                let title = tab.record.title.clone().unwrap_or_else(|| {
                    openarc_core::search::text::page_address_text(url.clone()).unwrap_or_else(|| url.clone())
                });
                details.insert(
                    url.clone(),
                    format!(
                        "{} · {}",
                        crate::ui::settings::strings::t("browser.menu.from_iphone"),
                        openarc_core::search::text::address_text(&url).unwrap_or_else(|| url.clone())
                    ),
                );
                local.push(suggestion(CoreCommandSuggestionKind::History, title, url, Vec::new()));
            }
        }
        // Then bookmarks and the profile's history, up to the core's count of pages.
        let room = |local: &Vec<CoreCommandSuggestion>| {
            openarc_core::command_bar::MAXIMUM_PAGES.saturating_sub(local.len()) as u32
        };
        let bookmarks = bar.bookmarks.borrow_mut().matching(self.session.window_profile(), query, room(&local));
        for (title, url) in bookmarks {
            if let Some(address) = openarc_core::search::text::address_text(&url) {
                details.entry(url.clone()).or_insert(address);
            }
            local.push(suggestion(CoreCommandSuggestionKind::Bookmark, title, url, Vec::new()));
        }
        if let Some(history) = &bar.history {
            for page in history.suggestions(query, room(&local)) {
                details.entry(page.url_string.clone()).or_insert_with(|| page.detail.unwrap_or_default());
                local.push(suggestion(CoreCommandSuggestionKind::History, page.title, page.url_string, Vec::new()));
            }
        }
        // Actions on things the text names (Focus on Work, Pin to Reading) first, then the app's commands, then the
        // actions found by their verb alone (Undo Close Tab for "undo"), then those of plugins that are on, as
        // actions after the pages.
        let in_window = matches!(origin, SuggestionOrigin::Window);
        let maximum_actions = openarc_core::command_actions::action_limit(query.to_owned()) as usize;
        let named = if in_window { self.named_action_rows(query, maximum_actions) } else { Vec::new() };
        let (named_first, named_after): (Vec<_>, Vec<_>) = named.into_iter().partition(|action| action.names_target);
        let mut app_commands = self.command_rows(query);
        app_commands.truncate(maximum_actions.saturating_sub(named_first.len()));
        let named_after: Vec<_> = named_after
            .into_iter()
            .take(maximum_actions.saturating_sub(named_first.len() + app_commands.len()))
            .collect();
        let named: Vec<_> = named_first.into_iter().chain(named_after).collect();
        let named_row = |index: usize, action: &openarc_core::command_actions::CoreNamedAction| CoreCommandSuggestion {
            command_id: action.preferred_command_id.clone(),
            is_action: true,
            ..suggestion(
                CoreCommandSuggestionKind::Command,
                action.title.clone(),
                openarc_core::command_actions::named_action_row(index as u32),
                Vec::new(),
            )
        };
        let first_count = named.iter().take_while(|action| action.names_target).count();
        local.extend(named.iter().take(first_count).enumerate().map(|(index, action)| named_row(index, action)));
        local.extend(app_commands.iter().map(|command| CoreCommandSuggestion {
            is_action: true,
            ..suggestion(
                CoreCommandSuggestionKind::Command,
                command.title.clone(),
                format!("{}{}", menu_commands::command_rows::ROW_PREFIX, command.id),
                Vec::new(),
            )
        }));
        local.extend(named.iter().enumerate().skip(first_count).map(|(index, action)| named_row(index, action)));
        let mut plugin_commands = crate::plugins::command_rows(query);
        plugin_commands.truncate(maximum_actions.saturating_sub(app_commands.len() + named.len()));
        local.extend(plugin_commands.iter().map(|command| CoreCommandSuggestion {
            is_action: true,
            ..suggestion(
                CoreCommandSuggestionKind::Command,
                command.title.clone(),
                crate::plugins::command_url(command),
                Vec::new(),
            )
        }));
        // Then new documents and the internal pages (Open Settings…) the text names, each with its address.
        let room = maximum_actions.saturating_sub(app_commands.len() + named.len() + plugin_commands.len());
        for (title, url, detail) in menu_commands::command_rows::document_and_page_rows(query).into_iter().take(room) {
            if let Some(detail) = detail {
                details.insert(url.clone(), detail);
            }
            local.push(CoreCommandSuggestion {
                is_action: true,
                ..suggestion(CoreCommandSuggestionKind::Url, title, url, Vec::new())
            });
        }
        let remote: Vec<CoreCommandSuggestion> = self
            .remote_suggestions
            .iter()
            .filter(|(for_query, _)| {
                query.starts_with(for_query.as_str())
                    && crate::ui::settings::prefs::search_suggestions_enabled(self.is_incognito())
            })
            .flat_map(|(_, texts)| texts.iter())
            .filter_map(|text| {
                let resolution = self.session.resolve(text)?;
                let kind = if resolution.kind == CoreNavigationKind::Url {
                    CoreCommandSuggestionKind::Url
                } else {
                    CoreCommandSuggestionKind::GoogleSuggestion
                };
                Some(suggestion(kind, text.clone(), resolution.resolved_url, Vec::new()))
            })
            .collect();
        let ask =
            command_bar::ask_suggestion(query, in_window, !self.is_incognito() && crate::ui::chat::signed_in(), || {
                use crate::ui::settings::prefs;
                prefs::flag(prefs::key::SHOW_AI_SEARCH, false).then(|| {
                    let (provider, _, title) = prefs::ai_search_provider();
                    (provider, title)
                })
            });
        let rows = command_bar_assemble(CoreCommandBarInput {
            query: query.to_owned(),
            field: if in_window { self.command_bar_field.clone() } else { query.to_owned() },
            completion_removed: bar.completion_removed(),
            show_known_addresses: !self.is_incognito()
                && match origin {
                    SuggestionOrigin::Window => {
                        crate::ui::settings::prefs::active_profile_settings().search_suggestions
                    }
                    SuggestionOrigin::Launcher { show_known_addresses } => show_known_addresses,
                },
            local: local.clone(),
            primary: primary.clone(),
            ai_search: ask.as_ref().map(|ask| ask.ranked.clone()),
            remote: remote.clone(),
        });
        rows.into_iter()
            .filter_map(|row| {
                let chosen = match row.source {
                    CoreCommandSuggestionSource::Local { index } => local.get(index as usize)?,
                    CoreCommandSuggestionSource::Primary => primary.as_ref()?,
                    CoreCommandSuggestionSource::Remote { index } => remote.get(index as usize)?,
                    CoreCommandSuggestionSource::KnownAddress { display_text, resolved_url } => {
                        return Some(Suggestion::Open {
                            url: resolved_url,
                            title: display_text,
                            kind: OpenKind::KnownAddress,
                            detail: None,
                        });
                    }
                    CoreCommandSuggestionSource::AiSearch => {
                        return Some(command_bar::ask_row(ask.as_ref()?, query));
                    }
                };
                Some(match chosen.kind {
                    CoreCommandSuggestionKind::Note => {
                        let id = crate::notes::note_id(&chosen.resolved_url)?;
                        let detail =
                            notes.iter().find(|(note, _, _)| *note == id).and_then(|(_, _, detail)| detail.clone());
                        Suggestion::Note { note: id, title: chosen.display_text.clone(), detail }
                    }
                    CoreCommandSuggestionKind::Command
                        if chosen.resolved_url.starts_with(openarc_core::command_actions::ROW_PREFIX) =>
                    {
                        let index = openarc_core::command_actions::named_action_index(chosen.resolved_url.clone())?;
                        let action = named.get(index as usize)?.clone();
                        let shortcut = if action.kind == openarc_core::command_actions::CoreNamedActionKind::PinTab {
                            menu_commands::command_rows::command_badge("togglePinTab")
                        } else {
                            None
                        };
                        Suggestion::Named { symbol: named_actions::symbol(action.kind), action, shortcut }
                    }
                    CoreCommandSuggestionKind::Command
                        if chosen.resolved_url.starts_with(menu_commands::command_rows::ROW_PREFIX) =>
                    {
                        let id = &chosen.resolved_url[menu_commands::command_rows::ROW_PREFIX.len()..];
                        let command = app_commands.iter().find(|command| command.id == id)?;
                        Suggestion::Command {
                            plugin: String::new(),
                            command: command.id.clone(),
                            title: command.title.clone(),
                            detail: String::new(),
                            symbol: command.symbol.clone(),
                            shortcut: command.shortcut.clone(),
                        }
                    }
                    CoreCommandSuggestionKind::Command => {
                        let command = plugin_commands
                            .iter()
                            .find(|command| crate::plugins::command_url(command) == chosen.resolved_url)?;
                        Suggestion::Command {
                            plugin: command.plugin.clone(),
                            command: command.name.clone(),
                            title: command.title.clone(),
                            detail: command.plugin_title.clone(),
                            symbol: command.symbol.clone(),
                            shortcut: None,
                        }
                    }
                    CoreCommandSuggestionKind::OpenTab => {
                        let tab = row.tab_ids.first().cloned().or_else(|| chosen.tab_ids.first().cloned())?;
                        Suggestion::SwitchToTab {
                            space: self.session.tab(&tab).and_then(|tab| self.other_space_title(tab)),
                            tab,
                            title: chosen.display_text.clone(),
                            url: chosen.resolved_url.clone(),
                        }
                    }
                    kind => Suggestion::Open {
                        url: chosen.resolved_url.clone(),
                        title: chosen.display_text.clone(),
                        kind: match kind {
                            CoreCommandSuggestionKind::Url if chosen.is_action => OpenKind::ActionUrl,
                            CoreCommandSuggestionKind::Url => OpenKind::Url,
                            CoreCommandSuggestionKind::History => OpenKind::History,
                            CoreCommandSuggestionKind::Bookmark => OpenKind::Bookmark,
                            CoreCommandSuggestionKind::GoogleSuggestion => OpenKind::SearchSuggestion,
                            _ => OpenKind::Search,
                        },
                        // An internal page's address follows its name, as a page's does its title.
                        detail: (matches!(
                            kind,
                            CoreCommandSuggestionKind::History | CoreCommandSuggestionKind::Bookmark
                        ) || chosen.is_action)
                            .then(|| details.get(&chosen.resolved_url).cloned())
                            .flatten(),
                    },
                })
            })
            .collect()
    }

    /// Asks the search engine for suggestions for typed text, and lists them when they arrive.
    fn load_remote_suggestions(&mut self, query: String, cx: &mut Context<Self>) {
        // With Settings ▸ Search ▸ Search Engine Suggestions off, or another engine, nothing is asked and none listed.
        if !crate::ui::settings::prefs::search_suggestions_enabled(self.is_incognito()) {
            self.remote_task = None;
            self.remote_suggestions = None;
            return;
        }
        if query.is_empty() || self.remote_suggestions.as_ref().is_some_and(|(asked, _)| *asked == query) {
            return;
        }
        let Some(url) = openarc_core::web::links::search_suggestions_url(query.clone()) else { return };
        let executor = cx.background_executor().clone();
        self.remote_task = Some(cx.spawn(async move |this, cx| {
            // The AppKit interface waits a moment after the last key.
            cx.background_executor().timer(std::time::Duration::from_millis(120)).await;
            let body = executor.spawn(async move { openarc_native::fetch(&url) }).await;
            let texts = body.map(|data| openarc_core::web::links::search_suggestions(data.into())).unwrap_or_default();
            this.update(cx, |this, cx| {
                this.remote_suggestions = Some((query, texts));
                this.refresh_command_bar_suggestions(cx);
            })
            .ok();
        }));
    }

    fn refresh_command_bar_suggestions(&mut self, cx: &mut Context<Self>) {
        let Some(open) = &self.command_bar else { return };
        let bar = open.bar.clone();
        if bar.read(cx).searching_site() {
            return;
        }
        let query = bar.read(cx).query(cx);
        self.command_bar_field = bar.read(cx).field(cx);
        let suggestions = self.suggestions_here(bar.read(cx), &query, cx);
        bar.update(cx, |bar, cx| bar.set_suggestions(suggestions, cx));
        self.fit_command_bar_popup(cx);
    }

    /// The window is gone: what it opened in windows of their own would stay on the screen with nothing behind it.
    pub(super) fn close_panels(&mut self, cx: &mut Context<Self>) {
        self.close_create_menu(cx);
        self.close_site_controls(cx);
        self.close_icon_picker(cx);
        self.close_theme_editor(cx);
        self.close_downloads(cx);
        self.close_command_bar(cx);
    }

    fn close_command_bar(&mut self, cx: &mut Context<Self>) -> Option<OpenCommandBar> {
        let open = self.command_bar.take()?;
        self.command_bar_field.clear();
        open.bar.update(cx, |bar, cx| bar.hide_tooltip(cx));
        if let Some(popup) = open.popup {
            popup
                .update(cx, |_, popup, _| {
                    #[cfg(target_os = "linux")]
                    if let Some(owner) = open.unmanaged_owner {
                        openarc_native::return_popup_focus(crate::platform::native_window(popup) as u64, owner);
                    }
                    popup.remove_window();
                })
                .ok();
        }
        cx.notify();
        Some(open)
    }

    /// Shift-Return in the command bar: a search opens its top results through Instant Links where Max runs it,
    /// anything else goes as with Return (`submitSelectionWithInstantLinks`).
    fn confirm_with_instant_links(&mut self, suggestion: Suggestion, window: &mut Window, cx: &mut Context<Self>) {
        let searches =
            matches!(&suggestion, Suggestion::Open { kind, title, .. } if kind.is_search() && !title.trim().is_empty());
        if !searches || !self.max_active("instantLinks") {
            self.confirm_suggestion(suggestion, window, cx);
            return;
        }
        if self.close_command_bar(cx).is_none() {
            return;
        }
        self.pending_split_anchor = None;
        self.pending_split_place = None;
        self.close_library(cx);
        self.open_instant_links(&suggestion, window, cx);
        self.focus_page(window, cx);
    }

    fn confirm_suggestion(&mut self, suggestion: Suggestion, window: &mut Window, cx: &mut Context<Self>) {
        log::debug!("confirming {suggestion:?}");
        let Some(open) = self.close_command_bar(cx) else {
            return;
        };
        let mode = open.bar.read(cx).mode.clone();
        let choosing_pane = matches!(&suggestion, Suggestion::Command { plugin, command, .. }
            if plugin.is_empty() && matches!(command.as_str(),
                "addSplitView" | "addTopSplit" | "addBottomSplit" | "addLeftSplit" | "addRightSplit"));
        if !choosing_pane {
            self.close_library(cx);
        }
        let anchor = self.pending_split_anchor.take();
        let place = self.pending_split_place.take();
        let other_pane = match suggestion {
            Suggestion::Open { .. } | Suggestion::SwitchToTab { .. } => {
                place.and_then(|place| Some((place.other_pane?, place.orientation)))
            }
            _ => None,
        };
        match suggestion {
            Suggestion::Open { url, .. } => match mode {
                CommandBarMode::Location(tab) => {
                    self.navigate_tab(&tab, &url, window, cx);
                    self.show_current_tab(window, cx);
                }
                CommandBarMode::NewTab => {
                    // At the top of Today, as AppKit's command bar places it (`placesAtTop`); beside a split's tab
                    // where Add Split View asked.
                    let opened =
                        if anchor.is_some() { self.session.open_tab(&url) } else { self.session.open_tab_at_top(&url) };
                    // Add Split View: the page joins the tab it was asked beside, on the side asked for.
                    if let Some(anchor) = anchor {
                        match place {
                            Some(place) => {
                                self.session.open_in_split_at_now(&opened, &anchor, place.insertion, place.orientation);
                            }
                            None => {
                                self.session.open_in_split(&opened, &anchor);
                            }
                        }
                    }
                    self.show_current_tab(window, cx);
                }
            },
            Suggestion::Note { note, .. } => {
                self.open_note(&note, window, cx);
            }
            Suggestion::Ask { prompt } => {
                self.show_chat(true, Some(&prompt), window, cx);
            }
            Suggestion::Command { plugin, command, .. } if plugin.is_empty() => {
                // The app's own command, as its menu item does it, once the bar is gone.
                if let Some(action) = super::shortcut_overrides::action(&command) {
                    self.focus_page(window, cx);
                    window.dispatch_action(action, cx);
                    return;
                }
            }
            Suggestion::Command { plugin, command, .. } => {
                crate::plugins::run_from_window(&plugin, &command, None, cx);
            }
            Suggestion::Named { action, .. } => {
                self.focus_page(window, cx);
                self.perform_named_action(action, window, cx);
                return;
            }
            Suggestion::SwitchToTab { tab, .. } => match anchor {
                Some(anchor) if self.session.can_open_in_split(&tab, &anchor) => {
                    match place {
                        Some(place) => {
                            self.session.open_in_split_at_now(&tab, &anchor, place.insertion, place.orientation);
                        }
                        None => {
                            self.session.open_in_split(&tab, &anchor);
                        }
                    }
                    self.show_current_tab(window, cx);
                }
                _ => {
                    self.select_tab(&tab, window, cx);
                }
            },
        }
        if let Some((insertion, orientation)) = other_pane
            && let Some(tab) = self.session.shown_tab()
            && self.shown_split().is_none()
        {
            self.vacant_split = Some(split::VacantSplit { anchor: tab.id().to_owned(), insertion, orientation });
        }
        self.focus_page(window, cx);
        self.schedule_save(cx);
    }

    fn dismiss_command_bar(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.pending_split_anchor = None;
        self.pending_split_place = None;
        if let Some(open) = self.close_command_bar(cx) {
            match open.focus_before {
                Some(focus) if open.popup.is_none() => window.focus(&focus, cx),
                _ => self.focus_page(window, cx),
            }
        }
    }

    // MARK: Rendering

    fn move_tab_before(&mut self, dragged: &str, target: &str, window: &mut Window, cx: &mut Context<Self>) {
        if self.session.move_tab_before(dragged, target) {
            self.show_current_tab(window, cx);
            self.schedule_save(cx);
        }
    }

    /// Native views sit behind the Metal surface. Put the theme below both so that a transparent
    /// native panel reveals the same pixels as the margins, without repainting it as the panel moves.
    #[cfg(target_os = "macos")]
    fn update_window_theme(&mut self, window: &mut Window, base: u32) -> bool {
        #[cfg(target_os = "macos")]
        self.page_colors.update(self.session.selected_space().color_name.as_ref());
        let Some(view) = crate::platform::native_view(window) else { return false };
        let fade = self.theme_fade.value();
        if self.theme_fade.is_running() {
            window.request_animation_frame();
        }
        let selected = self.shown_space_theme();
        let theme = match &self.theme_from {
            Some(from) if fade < 1. => WindowTheme { base, current: from.clone(), incoming: selected, progress: fade },
            _ => WindowTheme { base, current: selected, incoming: None, progress: 0. },
        };
        if let Some((last, native)) = &self.window_theme
            && *last == theme
        {
            return *native;
        }
        let current = theme.current.clone().and_then(openarc_core::space_theme::stored).unwrap_or_default();
        let incoming = theme.incoming.clone().and_then(openarc_core::space_theme::stored).unwrap_or_default();
        // SAFETY: the window's live content view, on the main thread.
        let native = unsafe { openarc_native::window_theme(view, base, &current, &incoming, theme.progress) };
        self.window_theme = Some((theme, native));
        native
    }

    /// The selected Space's theme behind the window, cross-fading from the Space selected before.
    fn render_theme_background(&self, theme: &Theme, window: &mut Window) -> AnyElement {
        let size = window.viewport_size();
        let fade = self.theme_fade.value();
        if self.theme_fade.is_running() {
            window.request_animation_frame();
        }
        let layer = |space_theme: Option<openarc_core::space_theme::CoreSpaceTheme>, opacity: f32| {
            space_theme::background_layer(space_theme.as_ref()?, size, theme.dark, opacity, px(0.))
        };
        let previous = self.theme_from.clone().filter(|_| fade < 1.);
        let fading = previous.is_some();
        div()
            .absolute()
            .inset_0()
            .children(previous.and_then(|theme| layer(theme, 1. - fade)))
            .children(layer(self.shown_space_theme(), if fading { fade } else { 1. }))
            .into_any_element()
    }

    /// The colors [`Self::render_theme_background`] lays over the window at `position`, bottom first, each with its
    /// own opacity: the Space's theme, and under it the one it fades from. None for a Space without a theme.
    fn theme_tints_at(
        &self,
        theme: &Theme,
        size: gpui::Size<Pixels>,
        position: gpui::Point<Pixels>,
    ) -> Vec<gpui::Rgba> {
        let (width, height) = (f32::from(size.width).max(1.), f32::from(size.height).max(1.));
        let (u, v) = (f32::from(position.x) / width, f32::from(position.y) / height);
        let fade = self.theme_fade.value();
        let previous = self.theme_from.clone().filter(|_| fade < 1.);
        let fading = previous.is_some();
        let tint = |space_theme: Option<openarc_core::space_theme::CoreSpaceTheme>, opacity: f32| {
            let space_theme = space_theme?;
            let dark = space_theme::draws_dark(&space_theme, theme.dark);
            let tint = space_theme::tint_at(&space_theme, width / height, dark, u.clamp(0., 1.), v.clamp(0., 1.));
            Some(gpui::Rgba { a: tint.a * opacity, ..tint })
        };
        [
            previous.and_then(|theme| tint(theme, 1. - fade)),
            tint(self.shown_space_theme(), if fading { fade } else { 1. }),
        ]
        .into_iter()
        .flatten()
        .collect()
    }

    fn content_frame(&self, left: Pixels, width: Pixels) -> gpui::Stateful<gpui::Div> {
        div().id("content").absolute().left(left).w(width).top(self.page_top()).bottom(self.content_edge())
    }

    /// An attached bar owns the two upper corners. A separate toolbar leaves a gap above the page.
    fn page_meets_toolbar(&self) -> bool {
        self.bars.developer || (self.shows_site_toolbar() && self.page_toolbar())
    }

    fn content_backdrop(&self, fill: Option<gpui::Rgba>) -> gpui::Div {
        div()
            .size_full()
            .when(!self.windows.fills_screen, |frame| {
                if self.page_meets_toolbar() {
                    frame.rounded_b(theme::CONTENT_RADIUS)
                } else {
                    frame.rounded(theme::CONTENT_RADIUS)
                }
            })
            .when_some(fill, |frame, color| frame.bg(color))
            // The page's shadow: 25 % black, a Gaussian of 3 pt, offset 1 pt, upward as a layer of an unflipped
            // view takes it.
            .shadow(vec![gpui::BoxShadow {
                color: gpui::hsla(0., 0., 0., 0.25),
                offset: point(px(0.), px(-1.)),
                blur_radius: px(3.),
                spread_radius: px(0.),
                inset: false,
            }])
    }

    /// The page at `left`, `width` wide.
    fn render_content(
        &self,
        theme: &Theme,
        corners: [gpui::Rgba; 4],
        cover_corners: [gpui::Rgba; 4],
        erases_corners: bool,
        left: Pixels,
        width: Pixels,
        window_height: Pixels,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        // A note's editor fills the page's frame, clipped to its corners as a page is not.
        let height = window_height - self.page_top() - self.content_edge();
        // Behind a Peek card the page steps back about its middle, its view scaled by the compositor.
        let behind = self.peek_page_behind(width, height);
        let (page_alpha, dimmed) = peek::page_fade(behind, cfg!(target_os = "macos"));
        // A page not split moves aside for a tab held over it, clipped as it goes.
        let aside = self.page_aside.clip(width, height);
        // A page whose renderer went away shows the crash page in its place; GPUI hides the view it does not paint.
        let crashed = self.session.shown_tab().and_then(|tab| self.sad_tab_element(tab.id(), theme, cx));
        // A note or an Easel shows its editor over its empty page.
        let live = self
            .session
            .shown_tab()
            .filter(|tab| crashed.is_none() && !self.shows_editor(tab.id()))
            .and_then(|tab| self.pages.get(tab.id()));
        let fills = self.windows.fills_screen;
        // The page's view (its holder on Windows and Linux) rounds its own corners where they are the frame's (not
        // beside docked tools, nor moved aside into a clip of its own), so the window's background shows around
        // them, blurred too.
        let beside = self.devtools_page(width, height);
        let native_corners = aside.is_none() && !fills;
        let joined = self.page_meets_toolbar();
        let page = live.map(|live| {
            let (inset, scale) = behind.map_or((point(px(0.), px(0.)), 1.), |(inset, scale, _)| (inset, scale));
            // The card moves on its native layer. Fade the page on its layer too, instead of
            // waiting for a second Metal frame to cover it. Reset a returning page to full opacity.
            #[cfg(target_os = "macos")]
            {
                // Fade into black, independent of the window theme. Restore the ordinary slot color on close.
                let color = if page_alpha < 1. { gpui::rgb(0) } else { theme.content_background };
                live.surface.set_background(color.into(), cx);
            }
            live.surface.set_alpha(page_alpha);
            live.surface.set_scale(scale, cx);
            live.surface.set_offset(inset, cx);
            let radii =
                if native_corners { frame_corners(beside, width, height, joined) } else { gpui::Corners::default() };
            live.surface.set_corner_radii(radii, cx);
            live.surface.element()
        });
        let note = match &page {
            None => crashed.or_else(|| {
                self.session.shown_tab().map(|tab| tab.id().to_owned()).and_then(|tab| {
                    self.history_element(&tab).or_else(|| self.note_element(&tab, gpui::size(width, height), cx))
                })
            }),
            Some(_) => None,
        };
        // An Easel's canvas fills it too, cut to its corners as a page is: over the blur only where its objects reach.
        let easel_corners = self
            .session
            .shown_tab()
            .and_then(|tab| self.easel_editor(tab.id()))
            .map(|editor| editor.read(cx).corner_hits.clone());
        let easel = match (&page, &note) {
            (None, None) => self
                .session
                .shown_tab()
                .map(|tab| tab.id().to_owned())
                .and_then(|tab| self.easel_element(&tab, gpui::size(width, height), cx)),
            _ => None,
        };
        // The page another window took: its picture, faded, a click bringing the page back.
        let moved = match (&page, &note, &easel) {
            (None, None, None) => self.moved_page_element(cx),
            _ => None,
        };
        let note = note.or(moved).or(easel.map(|easel| {
            div()
                .relative()
                .size_full()
                .child(easel)
                .when(!fills, |frame| frame.child(frame_corners_cover(cover_corners, erases_corners, easel_corners)))
                .into_any_element()
        }));
        self.content_frame(left, width).child(
            self.content_backdrop(aside.is_none().then_some(theme.content_background))
                // A page moved aside for a held tab has a clip of its own.
                .when(page.is_none(), |frame| frame.overflow_hidden())
                .map(|frame| match (page, note) {
                    (_, Some(note)) => frame.child(note),
                    (Some(page), None) => frame
                        .relative()
                        .map(|frame| match aside {
                            // Aside, the page keeps its size at its clip's top left and the clip takes the frame's
                            // corners.
                            Some(clip) => frame.child(
                                div()
                                    .absolute()
                                    .left(clip.origin.x)
                                    .top(clip.origin.y)
                                    .w(clip.size.width)
                                    .h(clip.size.height)
                                    .overflow_hidden()
                                    .bg(theme.content_background)
                                    .child(div().absolute().left(px(0.)).top(px(0.)).w(width).h(height).child(page))
                                    .when(!fills, |clip| {
                                        clip.child(frame_corners_cover(cover_corners, erases_corners, None))
                                    }),
                            ),
                            None => match beside {
                                // Beside docked Developer Tools the page takes the rest of its frame.
                                Some(beside) => frame.child(
                                    div()
                                        .absolute()
                                        .top(beside.origin.y)
                                        .left(beside.origin.x)
                                        .w(beside.size.width)
                                        .h(beside.size.height)
                                        .child(page),
                                ),
                                None => frame.child(
                                    div().absolute().top(px(0.)).bottom(px(0.)).left(px(0.)).w(width).child(page),
                                ),
                            },
                        })
                        // Where the page stays opaque, paint the dimming over it instead.
                        .children(dimmed.map(|(inset, scale, opacity)| {
                            let dim = gpui::Rgba { a: 1. - opacity, ..theme.content_background };
                            div()
                                .absolute()
                                .left(inset.x)
                                .top(inset.y)
                                .w(width * scale)
                                .h(height * scale)
                                .bg(dim)
                                .when(!fills, |page| page.child(rounded_corners([theme.content_background; 4])))
                        }))
                        .when(!fills && !native_corners, |frame| {
                            let mut cover = corners;
                            if joined {
                                cover[..2].fill(gpui::transparent_black().into());
                            }
                            frame.child(rounded_corners(cover))
                        }),
                    // No tab shown: the page's frame stays empty, as the AppKit window's does.
                    (None, None) => frame,
                }),
        )
    }

    /// Whether the window shows Settings' blurred background (on by default as in the Mac app): an incognito window
    /// keeps its slate, and Linux the solid background unless its compositor blurs (Windows shows Mica).
    fn blurred_background(&self, window: &Window, dark: bool) -> bool {
        !crate::WINDOWLESS
            && self.blur_losses < 2
            && crate::platform::window_blur(window, dark)
            && !self.windows.incognito
            && crate::ui::settings::prefs::flag(crate::ui::settings::prefs::key::BLURRED_BACKGROUND, true)
    }

    /// Notices that the blurred background the window has set is gone, and whether it just did. The window paints
    /// nothing under the Space's theme over a blurred background, so the windows behind it would show through. The
    /// next frame asks for the blur again the first time. A program that takes it once more would go on doing so:
    /// the window keeps its solid color from then on.
    fn note_lost_blur(&mut self, window: &Window) -> bool {
        let set = matches!(self.background_mode, Some((true, _, false)));
        if !set || !crate::platform::window_blur_lost(window) {
            return false;
        }
        self.blur_losses += 1;
        self.background_mode = None;
        log::warn!("the window's blurred background is gone ({} times)", self.blur_losses);
        true
    }

    /// The hidden sidebar's leading edge, and the sidebar floating out over the page from it, as AppKit's hover
    /// sidebar: the pointer resting on the edge 0.07 s brings it out on a spring (0.17 s, 0.8), 5 pt from the window's
    /// edges with rounded corners and a border, and it goes once the pointer is 16 pt past it.
    fn render_hover_sidebar(
        &mut self,
        theme: &Theme,
        sidebar_theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let progress = self.hover_sidebar.value();
        if self.hover_sidebar.is_running() {
            window.request_animation_frame();
        }
        let width = self.sidebar_covered();
        let on_right = self.sidebar_on_right;
        let window_width = window.viewport_size().width;
        let edge = div()
            .id("browser.sidebar.reveal-edge")
            .absolute()
            .left(if on_right { window_width - theme::CONTENT_EDGE_INSET } else { px(0.) })
            .top(self.strip_height())
            .bottom(px(0.))
            .w(theme::CONTENT_EDGE_INSET)
            // A press on the edge moves the window, as AppKit's `BrowserNativeSidebarRevealEdge` does.
            .child(window_drag::area(window_drag::BarPress::Drag))
            .on_hover(cx.listener(|this, hovered: &bool, window, cx| {
                if !*hovered || !crate::agent::shows_hover(window) {
                    this.hover_sidebar_task = None;
                    return;
                }
                if this.hover_sidebar.target() == 1. {
                    return;
                }
                this.hover_sidebar_task = Some(cx.spawn(async move |this, cx| {
                    cx.background_executor().timer(HOVER_SIDEBAR_DELAY).await;
                    this.update(cx, |this, cx| {
                        this.hover_sidebar_task = None;
                        this.hover_sidebar.set(1., Curve::FLOATING_SIDEBAR);
                        cx.notify();
                    })
                    .ok();
                }));
            }));
        if progress <= 0. && self.hover_sidebar.target() == 0. {
            return edge.into_any_element();
        }
        let left = self.from_sidebar_edge(-width + (HOVER_SIDEBAR_INSET + width) * progress, width, window_width);
        let top = self.floating_top();
        let height = window.viewport_size().height - top - HOVER_SIDEBAR_INSET;
        let panel = self.floating_panel(
            theme,
            false,
            gpui::Bounds::new(point(left, top), gpui::size(width, height)),
            FLOATING_SIDEBAR_RADIUS,
            Some(theme.sidebar_overlay_border),
            window,
            cx,
        );
        let sidebar = self.render_sidebar(sidebar_theme, window, cx);
        // The pointer going past the sidebar and the strip beyond it sends it away, as AppKit's
        // `pointerLeftHoverSidebar` decides: wherever it moves in the window, over the page too.
        let limit = HOVER_SIDEBAR_INSET + width + HOVER_SIDEBAR_SAFE_ZONE;
        let view = cx.entity().downgrade();
        let watcher = gpui::canvas(
            |_, _, _| {},
            move |_, _, window, _| {
                let view = view.clone();
                window.on_mouse_event(move |event: &MouseMoveEvent, phase, _, cx| {
                    let from_edge = if on_right { window_width - event.position.x } else { event.position.x };
                    if phase != gpui::DispatchPhase::Capture {
                        return;
                    }
                    view.update(cx, |this, cx| {
                        if this.holds_floating_sidebar(from_edge <= limit) || from_edge <= limit {
                            return;
                        }
                        if this.hover_sidebar.target() == 1. && !this.resizing_sidebar {
                            this.hover_sidebar.set(0., Curve::FLOATING_SIDEBAR);
                            cx.notify();
                        }
                    })
                    .ok();
                });
            },
        )
        .absolute()
        .size(px(1.));
        // Its resize handle reaches past its edge into the safe zone, where the pointer can overshoot without sending
        // the sidebar away; the line stays on the inner strip.
        let hit = theme::SIDEBAR_OUTER_PADDING;
        let handle = self.render_sidebar_edge(
            if on_right { left - HOVER_SIDEBAR_SAFE_ZONE } else { left + width - hit },
            hit + HOVER_SIDEBAR_SAFE_ZONE,
            if on_right { HOVER_SIDEBAR_SAFE_ZONE + hit / 2. } else { hit / 2. },
            (top, HOVER_SIDEBAR_INSET),
            theme,
            cx,
        );
        div()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .bottom(px(0.))
            .w(px(0.))
            .child(watcher)
            .child(edge)
            .child(
                div()
                    .id("browser.sidebar.floating")
                    .role(gpui::Role::Group)
                    .accessibility_id("browser.sidebar.floating")
                    .occlude()
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(width)
                    .h(height)
                    .overflow_hidden()
                    .child(panel.under)
                    // Over the material view the sidebar takes the pointer, which would otherwise go to the view.
                    .child(div().absolute().inset_0().occlude().child(sidebar))
                    .child(panel.over),
            )
            .child(handle.occlude())
            .into_any_element()
    }

    /// The rail open over the page: the docked sidebar's `content` on the window's background as far as it has come,
    /// with a line toward the page. What the rail showed stays in its place (`window/sidebar_width.rs`).
    fn render_open_rail(
        &mut self,
        content: AnyElement,
        left: Pixels,
        theme: &Theme,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let on_right = self.sidebar_on_right;
        let width = self.sidebar_covered();
        let sidebar_top = self.sidebar_top();
        // The strip and what lies in it stay over the page's part of the window.
        let top = sidebar_top.max(if on_right { px(0.) } else { self.strip_height() });
        let height = window.viewport_size().height - top;
        let bounds = gpui::Bounds::new(point(left, top), gpui::size(width, height));
        let panel = self.floating_panel(theme, false, bounds, px(0.), None, window, cx);
        let line = div()
            .absolute()
            .top_0()
            .bottom_0()
            .w(px(1.))
            .map(|line| if on_right { line.left_0() } else { line.right_0() })
            .bg(theme.sidebar_overlay_border);
        let header = self.lifted_header.take().map(|buttons| {
            let padding = theme::SIDEBAR_OUTER_PADDING;
            div().absolute().left(left + padding).top(sidebar_top + padding).child(buttons)
        });
        let hit = theme::SIDEBAR_OUTER_PADDING;
        let edge_left = if on_right { left } else { left + width - hit };
        let handle = self.render_sidebar_edge(edge_left, hit, hit / 2., (top, px(0.)), theme, cx);
        // The pointer on its way to the strip's buttons is still over the sidebar.
        let strip = (top > sidebar_top).then(|| {
            div().id("browser.sidebar.strip").absolute().left(left).top(px(0.)).w(width).h(top).on_hover(
                cx.listener(|this, hovered: &bool, window, cx| this.set_sidebar_hovered(*hovered, window, cx)),
            )
        });
        div()
            .absolute()
            .left(px(0.))
            .top(px(0.))
            .bottom(px(0.))
            .w(px(0.))
            .child(
                div()
                    .absolute()
                    .left(left)
                    .top(top)
                    .w(width)
                    .h(height)
                    .overflow_hidden()
                    .child(panel.under)
                    // Over the material view the sidebar takes the pointer, which would otherwise go to the view.
                    .child(
                        div()
                            .absolute()
                            .inset_0()
                            .occlude()
                            .child(div().absolute().left_0().top(sidebar_top - top).bottom_0().child(content)),
                    )
                    .child(line)
                    .child(panel.over),
            )
            .children(header)
            .children(strip)
            .child(handle)
            .into_any_element()
    }

    /// The sidebar's resize handle, `width` wide at `left` and `insets` from the window's top and bottom, its line
    /// `line_center` into it: the line, 2 pt wide, shows once the pointer has rested there (0.5 s) or while it drags,
    /// as AppKit's `BrowserNativeResizeHandle` draws it; a double click restores the default width.
    fn render_sidebar_edge(
        &self,
        left: Pixels,
        width: Pixels,
        line_center: Pixels,
        (top, bottom): (Pixels, Pixels),
        theme: &Theme,
        cx: &mut Context<Self>,
    ) -> gpui::Stateful<gpui::Div> {
        self.sidebar_handle
            .render("sidebar-edge", line_center, theme, self.resizing_sidebar, |this| &mut this.sidebar_handle, cx)
            .accessibility_id("browser.sidebar.resize")
            .aria_value(f32::from(self.sidebar_width).round().to_string())
            .absolute()
            .top(top)
            .bottom(bottom)
            .left(left)
            .w(width)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(|this, event: &gpui::MouseDownEvent, window, cx| {
                    if event.click_count == 2 {
                        this.reset_sidebar_width();
                    } else {
                        this.sidebar_handle = ResizeHandle::default();
                        this.resizing_sidebar = true;
                        this.resize_grab = Some((event.position.x, this.sidebar_width));
                        this.begin_sidebar_drag();
                    }
                    window.refresh();
                    cx.notify();
                }),
            )
    }

    /// `x`, measured from the sidebar's window edge, of a box `width` wide: the same place in the window with the
    /// sidebar on the left, mirrored across it with the sidebar on the right, as AppKit's layout places its views.
    pub(super) fn from_sidebar_edge(&self, x: Pixels, width: Pixels, window_width: Pixels) -> Pixels {
        if self.sidebar_on_right { window_width - x - width } else { x }
    }

    /// A place `x` from the sidebar's own left edge, in the window, with the sidebar docked where it stands.
    pub(super) fn in_sidebar(&self, x: Pixels, window: &Window) -> Pixels {
        if self.sidebar_on_right { window.viewport_size().width - self.sidebar_covered() + x } else { x }
    }

    /// The page's left edge and width at rest, beside the sidebar where it stands.
    pub(super) fn page_frame_at_rest(&self, window_width: Pixels) -> (Pixels, Pixels) {
        let inset = self.content_edge();
        let leading = if self.sidebar_docked() { self.sidebar_rest_width() } else { inset };
        let width = window_width - leading - inset;
        let left = self.from_sidebar_edge(leading, width, window_width);
        let chat = if self.is_page_fullscreen() { px(0.) } else { self.chat_reserve() };
        self.beside_panels(left, width, chat + self.trailing_panel_reserve())
    }

    /// Chat sits on the outer edge and the extension sits between it and the page.
    fn beside_panels(&self, left: Pixels, width: Pixels, reserve: Pixels) -> (Pixels, Pixels) {
        let offset = if self.sidebar_on_right { reserve } else { px(0.) };
        (left + offset, (width - reserve).max(px(0.)))
    }

    /// What the side panels take of the page's frame at its trailing end.
    fn trailing_panel_reserve(&self) -> Pixels {
        if self.is_page_fullscreen() { px(0.) } else { self.side_panel_reserve() }
    }

    /// The command bar over the page, where the window draws it itself (macOS).
    fn render_command_bar(&self, window: &Window, cx: &mut Context<Self>) -> Option<AnyElement> {
        let open = self.command_bar.as_ref().filter(|open| open.popup.is_none())?;
        let (x, y, width) = self.command_bar_place(&open.bar, open.anchor, window, cx);
        open.bar.update(cx, |bar, _| bar.width = width);
        // Centered, the bar can start half a point in, as AppKit's panel does; `anchored` places on whole points, so
        // the fraction goes in as padding.
        let whole = point(px(f32::from(x).floor()), px(f32::from(y).floor()));
        Some(
            deferred(anchored().position(whole).child(div().pl(x - whole.x).pt(y - whole.y).child(open.bar.clone())))
                .with_priority(1)
                .into_any_element(),
        )
    }
}

impl Focusable for BrowserWindow {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

#[cfg(target_os = "macos")]
impl crate::ui::forms::Host for BrowserWindow {
    fn form_site(&self, page: PageId) -> Option<(&str, String)> {
        if self.windows.incognito
            || self.shown_page != Some(page)
            || self.shown_peek_panel().is_some()
            || self.password_prompt.is_some()
        {
            return None;
        }
        let id = self.tabs_by_page.get(&page)?;
        Some((self.session.tab(id)?.url(), self.owned_page_profile(page)?))
    }
    fn form_prompt(&mut self) -> &mut Option<crate::ui::forms::Prompt> {
        &mut self.form_prompt
    }
}

/// Whether a window is a popover that has the keyboard while it is open, over whichever window opened it.
pub(crate) fn is_popover(handle: &gpui::AnyWindowHandle) -> bool {
    handle.downcast::<super::floating_menu::FloatingMenu>().is_some()
        || handle.downcast::<super::icon_picker::IconPicker>().is_some()
        || handle.downcast::<super::theme_editor::ThemeEditor>().is_some()
        || handle.downcast::<folder_preview::PreviewList>().is_some()
        || handle.downcast::<site_controls::SiteControls>().is_some()
}

impl Render for BrowserWindow {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        #[cfg(target_os = "macos")]
        let form_overlay = crate::ui::forms::overlay(self);
        #[cfg(target_os = "macos")]
        let save_warning = self.save_warning(window);
        #[cfg(not(target_os = "macos"))]
        let save_warning = None::<gpui::Div>;
        #[cfg(not(target_os = "macos"))]
        let form_overlay = None::<gpui::Entity<crate::ui::password_prompt::PasswordPrompt>>;
        let _icons = favicons::private_scope(self.is_incognito());
        // Where a swipe may begin is told anew by what this frame draws (`window/swipes.rs`).
        self.pager_frame.set(None);
        self.forget_library_swipe_area();
        // GPUI attaches the page hidden until it draws this frame. Chrome needs a visible active tab for
        // permission prompts, even in a window without keyboard focus. Recheck ownership after the frame.
        #[cfg(target_os = "macos")]
        if let Some(page) = self.chrome_tab.render(self.shown_page)
            && self.engine.page_engine_name(page) == "chrome"
        {
            let owner = cx.entity().downgrade();
            window.on_next_frame(move |_, cx| {
                if let Some(owner) = owner.upgrade() {
                    let this = owner.read(cx);
                    if this.shown_page() == Some(page) {
                        this.engine.set_hidden(page, false);
                    }
                }
            });
        }
        self.track_open_notes(cx);
        self.track_peek(window, cx);
        self.track_file_viewer(window, cx);
        self.keep_keyboard_from_crashed_pages(window, cx);
        self.watch_capture_drag(window, cx);
        // A drag let go or given up leaves the hover where it was until the pointer moves.
        let dragging = cx.has_active_drag();
        if self.was_dragging && !dragging {
            self.hover_rest = Some(window.mouse_position());
            // The row the drag kept hovered takes its hover again only from the pointer.
            self.hovered_row = None;
        }
        self.was_dragging = dragging;
        // A drag let go or given up leaves no drop zone behind.
        if self.page_drop.is_some() && !cx.has_active_drag() {
            self.page_drop = None;
            self.update_page_aside();
        }
        if self.page_aside.is_running() {
            window.request_animation_frame();
        }
        self.renders += 1;
        self.sidebar_on_right = crate::ui::settings::prefs::sidebar_on_right();
        self.track_top_tabs(cx);
        // The address row notes in this render whether it shows the search prompt (`window/header.rs`).
        self.address_placeholder_before = self.address_placeholder.take();
        if self.renders % 100 == 1 {
            log::debug!("rendering the window ({} times)", self.renders);
        }
        // An incognito window is a dark slate, set apart from the profile's windows.
        let theme = Theme::for_browser_window(window, self.is_incognito());
        // Linux already shows the page title in the toolbar just under the system title bar.
        let title = if cfg!(target_os = "linux") && !self.is_incognito() {
            "OpenArc".to_owned()
        } else {
            self.session.shown_tab().map_or_else(|| self.title_without_tab(), |tab| tab.display_title())
        };
        if self.window_title != title {
            window.set_window_title(&title);
            self.window_title = title;
        }
        self.update_handoff(window);
        // The pages of pinned tabs and Favorites, whose links to other sites may open in Peek.
        for (tab, live) in &self.pages {
            let pinned = self
                .session
                .tab(tab)
                .filter(|tab| tab.record.placement != openarc_core::sync::model::CoreTabPlacement::Temporary)
                .map(|tab| (tab.url(), tab.record.pinned_url_string.as_deref()));
            peek::note_pinned_page(live.page, pinned);
        }
        // A theme put in effect while the window is open sets its sidebar width, where it names one, as the Mac
        // app's `onActivate` does.
        let theme_generation = crate::ui::interface_theme::generation();
        if self.theme_generation != theme_generation {
            self.theme_generation = theme_generation;
            if let Some(width) = crate::ui::interface_theme::current().and_then(|theme| theme.sidebar_width) {
                self.set_sidebar_full_width(px(width as f32));
            }
        }
        self.track_sidebar_width(window);
        // The front window's state sets the menus; a window behind it leaves them, Edit's undo names included.
        if self.is_front_window(cx) {
            let menus = self.menu_state(window, cx);
            if self.menu_state.as_ref() != Some(&menus) {
                // Go to Space's keys follow the front window's Spaces.
                let spaces = menus.space_ids.iter().cloned().zip(menus.spaces.iter().cloned()).collect();
                if crate::ui::settings::shortcuts::set_spaces(spaces) {
                    crate::ui::shortcut_overrides::apply(cx);
                }
                super::app_menu::set(&menus, cx);
                self.menu_state = Some(menus);
            }
        }
        // The keys and the menus act from the focused element up: focus left on a page no longer shown (its Space
        // left the screen, or a Space without pages is shown), or on nothing, would reach none of the window's
        // actions, so it comes back to the shown page, or to the window. A field just given focus is not drawn yet
        // and keeps it.
        let shown_tab = self.session.shown_tab().map(|tab| tab.id().to_owned());
        let stale = window.focused(cx).is_none_or(|focused| {
            self.pages
                .iter()
                .any(|(tab, live)| Some(tab) != shown_tab.as_ref() && live.surface.focus_handle(cx) == focused)
        });
        if stale {
            self.focus_page(window, cx);
        }
        let command_bar = self.render_command_bar(window, cx);
        let tab_switcher = self.render_tab_switcher(&theme, window);
        // The sidebar and the page's near edge slide together. The far edge stays where it is, so the page and its bars
        // take a new width each frame, as they do beside the chat panel.
        // A page in fullscreen fills the window alone: no docked sidebar, Library, bars or panels around it.
        self.follow_page_fullscreen(window, cx);
        // The sidebar that floated over such a page gives way to the docked one.
        if self.sidebar_docked() {
            self.drop_hover_sidebar();
        }
        let page_fullscreen = self.is_page_fullscreen();
        let split = self.visible_split();
        self.bars.developer = !page_fullscreen
            && !self.bars.customizing
            && self.space_draft.is_none()
            && split.is_none()
            && self.session.shown_tab().is_some_and(|tab| site_controls::developer_mode_on(tab.url()) == Some(true));
        self.track_strip(page_fullscreen, window, cx);
        let hidden = if page_fullscreen { 1. } else { self.sidebar_hidden.value() };
        let moving = !page_fullscreen && self.sidebar_hidden.is_running();
        if moving {
            window.request_animation_frame();
        }
        // The Library slides in over the sidebar's place while the sidebar fades, and the page makes room for it.
        let library_shown = if page_fullscreen { 0. } else { self.library.shown.value() };
        let library_moving = !page_fullscreen && self.library.shown.is_running();
        if library_moving || self.library.spaces.is_running() {
            window.request_animation_frame();
        }
        // A floating sidebar being pinned shows from its first frame, where it floated.
        if self.sidebar_pin.as_ref().is_some_and(|(_, border)| !moving && hidden == 0. && !border.is_running()) {
            self.sidebar_pin = None;
        }
        let pin = self
            .sidebar_pin
            .as_ref()
            .filter(|_| !page_fullscreen)
            .map(|(from, border)| (*from, border.value(), border.is_running()));
        if pin.is_some_and(|(_, _, running)| running) {
            window.request_animation_frame();
        }
        let sidebar_shown = (hidden < 1. || pin.is_some()) && library_shown < 1.;
        let window_width = window.viewport_size().width;
        // Laid out from the sidebar's edge: a sidebar on the right mirrors every place across the window.
        let from = pin.map_or(-self.sidebar_width, |(from, _, _)| from);
        let sidebar_left = self.from_sidebar_edge(from * hidden, self.sidebar_covered(), window_width);
        // In full screen with the sidebar away the page fills the screen, without the window's insets and corners.
        self.windows.fills_screen = page_fullscreen
            || (window.is_fullscreen() && !self.sidebar_docked() && library_shown == 0. && !self.tabs_on_top());
        let inset = self.content_edge();
        let sidebar_content_left = self.sidebar_room() + (inset - self.sidebar_room()) * hidden;
        let (library_reserved, library_width_edge) = self.library_page_edges(window_width, sidebar_content_left);
        let content_left = sidebar_content_left + (library_reserved - sidebar_content_left) * library_shown;
        // The page's width comes from an edge of its own: a page Spaces move off the window keeps the width it has
        // beside the sidebar.
        let width_edge = sidebar_content_left + (library_width_edge - sidebar_content_left) * library_shown;
        let panel = self.trailing_panel_reserve();
        let chat = if page_fullscreen { px(0.) } else { self.chat_reserve() };
        let content_width = window_width - width_edge - inset;
        let content_left = self.from_sidebar_edge(content_left, content_width, window_width);
        // An extension's side panel takes the frame's trailing end, and the chat panel the window's edge across from
        // the sidebar.
        let (content_left, content_width) = self.beside_panels(content_left, content_width, chat + panel);
        {
            let width = self.library_width(window_width);
            let left = self.from_sidebar_edge(-width * (1. - library_shown), width, window_width);
            let library_edge = if self.sidebar_on_right { left } else { left + width };
            let layout = gesture_check::PageLayout {
                shown: library_shown,
                moving: library_moving,
                library_edge,
                page_left: content_left,
                page_width: content_width,
            };
            self.note_page_layout(layout, window, cx);
        }
        let selected_theme = self.shown_space_theme();
        // The sidebar's text and fills follow the selected Space's theme.
        let sidebar_theme =
            selected_theme.as_ref().map_or(theme, |space| space_theme::sidebar_theme(space, theme.dark));
        // Settings' blurred background, on by default as in the Mac app: what lies behind the window shows blurred
        // under the theme, as `BrowserChromeBackgroundNSView` draws it; an incognito window keeps its slate. Linux
        // keeps the solid background unless its compositor blurs.
        self.note_lost_blur(window);
        let blurred = self.blurred_background(window, theme.dark);
        #[cfg(target_os = "macos")]
        let native_theme = self.update_window_theme(window, if blurred { 0 } else { theme.solid_background.into() });
        #[cfg(not(target_os = "macos"))]
        let native_theme = false;
        let background = (!native_theme).then(|| self.render_theme_background(&theme, window));
        // Over a background that shows through, what GPUI draws in the page's frame is cut to the frame's corners by
        // erasing what lies outside them (`frame_corners_cover`); an opaque window paints its color there instead.
        let erases_corners = blurred || native_theme;
        // What lies behind the page's corners: the Space's theme there, or the window's background. Where the corners
        // are erased, only what the window painted there itself: the theme over the window's own fill.
        let corner_colors = |erased: bool| {
            if native_theme {
                return [gpui::transparent_black().into(); 4];
            }
            let size = window.viewport_size();
            let (width, height) = (f32::from(size.width).max(1.), f32::from(size.height).max(1.));
            let aspect = width / height;
            let (left, right) = (f32::from(content_left), f32::from(content_left + content_width));
            let (top, bottom) = (f32::from(self.page_top()), height - f32::from(inset));
            let fill =
                floating_panel::window_fill(&theme, blurred).unwrap_or(gpui::Rgba { r: 0., g: 0., b: 0., a: 0. });
            [(left, top), (right, top), (right, bottom), (left, bottom)].map(|(x, y)| match &selected_theme {
                Some(space_theme) if erased => space_theme::over(
                    space_theme::tint_at(
                        space_theme,
                        aspect,
                        space_theme::draws_dark(space_theme, theme.dark),
                        x / width,
                        y / height,
                    ),
                    fill,
                ),
                None if erased => fill,
                Some(space_theme) => space_theme::color_at(
                    space_theme,
                    aspect,
                    space_theme::draws_dark(space_theme, theme.dark),
                    x / width,
                    y / height,
                    theme.solid_background,
                ),
                None => theme.solid_background,
            })
        };
        let cover_corners = corner_colors(erases_corners);
        // What paints over the corners of a page's own window, which nothing can erase (Windows, Linux), keeps the
        // window's color.
        let corners = if cfg!(target_os = "macos") { cover_corners } else { corner_colors(false) };
        let mut sidebar = if sidebar_shown { Some(self.render_sidebar(&sidebar_theme, window, cx)) } else { None };
        // A floating sidebar being pinned moves into place over the page, as it floated, with the floating look:
        // its inset, corners, the Space's theme behind it and its fading border.
        let pinned = match (pin, sidebar_shown && library_shown == 0.) {
            (Some((_, border, _)), true) => {
                let docked = self.sidebar_top();
                let top = docked + (self.floating_top() - docked) * hidden;
                let bottom = HOVER_SIDEBAR_INSET * hidden;
                let border = gpui::Rgba { a: theme.sidebar_overlay_border.a * border, ..theme.sidebar_overlay_border };
                let panel = self.floating_panel(
                    &theme,
                    false,
                    gpui::Bounds::new(
                        point(sidebar_left, top),
                        gpui::size(self.sidebar_width, window.viewport_size().height - top - bottom),
                    ),
                    FLOATING_SIDEBAR_RADIUS,
                    Some(border),
                    window,
                    cx,
                );
                sidebar.take().map(|sidebar| {
                    div()
                        .absolute()
                        .top(top)
                        .bottom(bottom)
                        .left(sidebar_left)
                        .w(self.sidebar_width)
                        .overflow_hidden()
                        .child(panel.under)
                        .child(div().absolute().inset_0().occlude().child(sidebar))
                        .child(panel.over)
                })
            }
            _ => None,
        };
        let open_rail = (self.rail_open() && library_shown == 0.)
            .then(|| sidebar.take())
            .flatten()
            .map(|sidebar| self.render_open_rail(sidebar, sidebar_left, &theme, window, cx));
        // The open rail lies over the page's bars, and under the strip's buttons as the closed one does.
        let strip_buttons = self.render_strip_buttons(&sidebar_theme, window, cx);
        let (strip_buttons, buttons_over_rail) =
            if open_rail.is_some() { (Vec::new(), strip_buttons) } else { (strip_buttons, Vec::new()) };
        let hover_sidebar = (!self.sidebar_docked() && hidden == 1. && library_shown == 0.)
            .then(|| self.render_hover_sidebar(&theme, &sidebar_theme, window, cx));
        let mut sidebar = sidebar;
        let library_panel = (library_shown > 0.).then(|| {
            let width = self.library_width(window_width);
            let top = self.strip_height();
            let height = window.viewport_size().height - top;
            let panel = self.render_library(width, height, &sidebar_theme, window, cx);
            let left = self.from_sidebar_edge(-width * (1. - library_shown), width, window_width);
            // While it slides in, the sidebar's rows still lie under it: they take no press meant for a section.
            div()
                .absolute()
                .top(top)
                .bottom(px(0.))
                .left(left)
                .w(width)
                .occlude()
                .child(window_drag::area(window_drag::BarPress::DragOrDoubleClick))
                .child(panel)
        });
        // The bar above the page while it loads, in the theme's title color or the window's text color.
        let loading = self.session.shown_tab().is_some_and(|tab| tab.loading);
        self.loading_indicator.set_loading(loading);
        let indicator_color = selected_theme.as_ref().map_or(
            if theme.dark {
                gpui::Rgba { r: 1., g: 1., b: 1., a: 1. }
            } else {
                gpui::Rgba { r: 0., g: 0., b: 0., a: 1. }
            },
            |_| sidebar_theme.sidebar_row_text,
        );
        let page_frame = gpui::Bounds::new(
            point(content_left, self.page_top()),
            gpui::size(content_width, window.viewport_size().height - self.page_top() - inset),
        );
        // The page's top moves the window while nothing lies above it (`pageTopDragRegion`).
        let page_top_strip =
            (crate::ui::settings::prefs::flag(crate::ui::settings::prefs::key::WINDOW_DRAGGING_FROM_PAGE_TOP, true)
                && !window.is_fullscreen()
                && !self.shows_site_toolbar()
                && !self.shows_bookmarks_bar()
                && !self.bars.developer
                && !self.tabs_on_top()
                && split.is_none()
                && self.shown_page().is_some())
            .then(|| gpui::Bounds::new(page_frame.origin, gpui::size(content_width, px(window_drag::PAGE_TOP_STRIP))));
        window_drag::set_page_top(window, page_top_strip);
        sidebar_drag::forget_sidebar_bounds(window);
        if self.background_mode != Some((blurred, theme.dark, native_theme)) {
            self.background_mode = Some((blurred, theme.dark, native_theme));
            if native_theme {
                window.set_background_appearance(WindowBackgroundAppearance::Transparent);
            } else {
                crate::platform::set_window_blur(window, blurred, theme.dark);
                // A program that restyles new windows gets to this one a moment later, when nothing may draw it.
                if cfg!(target_os = "windows") && blurred {
                    cx.spawn_in(window, async move |this, cx| {
                        for wait in [300, 1_000, 4_000] {
                            cx.background_executor().timer(std::time::Duration::from_millis(wait)).await;
                            let noticed = this.update_in(cx, |this, window, cx| {
                                if this.note_lost_blur(window) {
                                    cx.notify();
                                }
                            });
                            if noticed.is_err() {
                                return;
                            }
                        }
                    })
                    .detach();
                }
            }
        }
        // The page's color starts with its toolbar; under tabs along the top the bookmarks bar lies on it too.
        let page_color_top = if self.toolbar_leads() { self.bars_top() } else { self.page_top() - px(32.) };
        let root = div()
            .id("browser-window")
            // The tab switcher's Escape works while it is open.
            .key_context(if self.tab_switcher.is_some() { "BrowserWindow TabSwitcher" } else { "BrowserWindow" })
            .track_focus(&self.focus_handle)
            .when(crate::ui::wayland_popups(), crate::ui::menu_owner)
            .size_full()
            .relative()
            .overflow_hidden()
            // A theme drawn under the window's content (macOS) lies on the window's own background.
            .when_some(floating_panel::window_fill(&theme, blurred).filter(|_| !native_theme), |root, fill| {
                root.bg(fill)
            })
            .child(crate::platform::over_pages::frame_start())
            .child(self.swipe_events(cx))
            .children(background)
            // The window's margins around the page move it, and a double click there zooms it.
            .when(!window.is_fullscreen(), |root| {
                root.child(window_drag::area_except(window_drag::BarPress::DragOrDoubleClick, Some(page_frame)))
            })
            .font_family(theme::ui_font_family())
            .text_color(theme.primary_text)
            .map(|root| Self::page_extra_actions(root, cx))
            .map(|root| Self::menu_command_actions(root, cx))
            .map(|root| Self::list_command_actions(root, cx))
            .map(|root| Self::undo_actions(root, cx))
            .map(|root| Self::toolbar_drop_actions(Self::bar_actions(root, cx), cx))
            .on_action(cx.listener(Self::new_tab))
            .on_action(cx.listener(Self::join_meeting))
            .on_action(cx.listener(Self::new_note))
            .on_action(cx.listener(Self::new_note_in_split_view))
            .on_action(cx.listener(Self::new_easel))
            .on_action(cx.listener(Self::view_easels))
            .on_action(cx.listener(Self::edit_current_site_boost))
            .on_action(cx.listener(Self::view_boosts))
            .on_action(cx.listener(Self::open_extensions_held))
            .on_modifiers_changed(cx.listener(|this, event: &gpui::ModifiersChangedEvent, _, cx| {
                if !event.modifiers.secondary(cx) {
                    this.extension_cycle_released = true;
                }
            }))
            .on_action(cx.listener(Self::install_current_site))
            .on_action(cx.listener(Self::toggle_reader))
            .on_action(cx.listener(Self::capture_area))
            .on_action(cx.listener(Self::summarize_page))
            .on_action(cx.listener(Self::toggle_video_viewer))
            .on_action(cx.listener(Self::toggle_site_dark_mode))
            .on_action(cx.listener(Self::open_location))
            .on_action(cx.listener(Self::close_tab))
            .on_action(cx.listener(Self::reload))
            .on_action(cx.listener(Self::go_back))
            .on_action(cx.listener(Self::go_forward))
            .on_action(cx.listener(Self::next_space))
            .on_action(cx.listener(Self::previous_space))
            .on_action(cx.listener(Self::toggle_sidebar))
            .on_action(cx.listener(Self::toggle_sidebar_rail))
            .on_action(cx.listener(Self::quit))
            .on_action(cx.listener(Self::find_in_page))
            .on_action(cx.listener(Self::view_downloads))
            .on_action(cx.listener(|this, _: &ViewLibrary, window, cx| this.toggle_library(window, cx)))
            .on_action(cx.listener(|this, _: &NewSpace, window, cx| this.begin_creating_space(window, cx)))
            .on_action(cx.listener(Self::add_split_view))
            .on_action(cx.listener(Self::close_split_pane))
            .on_action(cx.listener(Self::separate_from_split))
            .on_action(cx.listener(Self::separate_split))
            .on_action(cx.listener(Self::toggle_split_orientation))
            .on_action(cx.listener(Self::expand_current_split))
            .on_action(cx.listener(Self::exit))
            .on_key_down(cx.listener(Self::exit_key_down))
            .on_action(cx.listener(|this, _: &ManageSpaces, window, cx| {
                this.open_library(library::LibrarySection::Spaces, window, cx)
            }))
            .on_action(cx.listener(|this, _: &ViewMedia, window, cx| {
                this.open_library(library::LibrarySection::Media, window, cx)
            }))
            .on_action(cx.listener(Self::close_window))
            .on_action(cx.listener(Self::copy_url))
            .on_action(cx.listener(Self::copy_url_as_markdown))
            .on_action(cx.listener(Self::stop_loading))
            .on_action(cx.listener(Self::exit_or_stop))
            .on_action(cx.listener(Self::next_tab))
            .on_action(cx.listener(Self::go_to_sidebar_item))
            .on_action(cx.listener(|this, action: &FocusSplitPane, window, cx| {
                if let Some(tab) = action.target(&this.session) {
                    this.focus_split_pane(&tab, window, cx);
                } else {
                    cx.propagate();
                }
            }))
            .on_action(cx.listener(Self::previous_tab))
            .on_action(cx.listener(Self::show_next_tab_in_switcher))
            .on_action(cx.listener(Self::show_previous_tab_in_switcher))
            .on_action(cx.listener(Self::cancel_tab_switcher))
            .on_modifiers_changed(cx.listener(Self::tab_switcher_modifiers_changed))
            // macOS observes these through the app's event monitor.
            .when(!cfg!(target_os = "macos"), |root| {
                root.on_modifiers_changed(cx.listener(|this, event: &gpui::ModifiersChangedEvent, window, cx| {
                    let modifiers = crate::intelligence::InputEvent::Modifiers { shift: event.modifiers.shift };
                    this.max_input(modifiers, true, window, cx);
                }))
                .capture_key_down(cx.listener(Self::preview_key_down))
            })
            .on_modifiers_changed(cx.listener(Self::command_hold_modifiers_changed))
            .on_action(cx.listener(Self::clear_today))
            .on_action(cx.listener(Self::tidy_today_tabs))
            .on_action(cx.listener(Self::unpin_tab))
            .on_action(cx.listener(|_, _: &MinimizeWindow, window, _| window.minimize_window()))
            .on_action(cx.listener(|_, _: &ZoomWindow, window, _| window.zoom_window()))
            .on_action(cx.listener(|_, _: &EnterFullScreen, window, _| window.toggle_fullscreen()))
            // A mouse's side buttons go through the page's history outside the page too (a page takes them itself).
            .on_mouse_up(
                MouseButton::Navigate(gpui::NavigationDirection::Back),
                cx.listener(move |this, event: &gpui::MouseUpEvent, _, _| {
                    this.navigation_button(false, event.position, page_frame)
                }),
            )
            .on_mouse_up(
                MouseButton::Navigate(gpui::NavigationDirection::Forward),
                cx.listener(move |this, event: &gpui::MouseUpEvent, _, _| {
                    this.navigation_button(true, event.position, page_frame)
                }),
            )
            .on_action(cx.listener(Self::select_space_at))
            .on_action(cx.listener(|this, action: &ChangeSpaceProfile, window, cx| {
                let space = this.session.selected_space().id.clone();
                this.request_space_profile(&space, &action.0, window, cx);
            }))
            .on_action(cx.listener(Self::rename_space))
            .on_action(cx.listener(Self::edit_space_theme))
            .on_action(cx.listener(Self::toggle_open_pinned_tabs))
            .on_action(cx.listener(Self::new_folder))
            .on_action(cx.listener(Self::duplicate_shown_tab))
            .on_action(cx.listener(Self::rename_shown_tab))
            .on_action(cx.listener(Self::reveal_current_tab))
            // Zoom has a page to work on only while one shows.
            .when(self.shown_page().is_some(), |root| {
                root.on_action(
                    cx.listener(|this, _: &crate::ui::zoom::ZoomIn, _, cx| this.zoom(crate::ui::zoom::Step::In, cx)),
                )
                .on_action(
                    cx.listener(|this, _: &crate::ui::zoom::ZoomOut, _, cx| this.zoom(crate::ui::zoom::Step::Out, cx)),
                )
                .on_action(cx.listener(|this, _: &crate::ui::zoom::ZoomToActualSize, _, cx| {
                    this.zoom(crate::ui::zoom::Step::ActualSize, cx)
                }))
            })
            .on_action(cx.listener(Self::reset_shown_tab))
            .on_action(cx.listener(|this, _: &CollapseAllFolders, _, cx| this.set_all_folders_expanded(false, cx)))
            .on_action(cx.listener(|this, _: &ExpandAllFolders, _, cx| this.set_all_folders_expanded(true, cx)))
            .on_drag_move(cx.listener(|this, event: &DragMoveEvent<DraggedTab>, window, cx| {
                // Over the page, a held tab shows the half it would take; over the sidebar, none. Tabs picked together
                // split no page.
                let tab = event.drag(cx).tab.clone();
                let single = event.drag(cx).tabs.len() == 1;
                this.tab_drag = Some(event.drag(cx).tabs.clone());
                // A single held tab shows its page while over the sidebar; past it the page shown before comes
                // back, as AppKit's `showPageUnderDrag` does, so a drop on the page can open the tab beside it.
                if single && let Some(previous) = this.tab_before_drag.clone() {
                    let over_sidebar = event.event.position.y < this.strip_height()
                        || sidebar_drag::last_sidebar_bounds(window)
                            .is_some_and(|sidebar| sidebar.contains(&event.event.position));
                    let wanted = if over_sidebar { tab.clone() } else { previous };
                    // Only a page of the Space shown: once the held tab has switched Spaces at the sidebar's edge,
                    // its page and the one before stay in the Space it left.
                    let selected_space = this.session.selected_space().id.clone();
                    if this.session.shown_tab().is_some_and(|shown| shown.id() != wanted)
                        && this
                            .session
                            .tab(&wanted)
                            .is_some_and(|wanted| wanted.is_favorite() || wanted.space_id() == selected_space)
                    {
                        this.select_tab(&wanted, window, cx);
                    }
                }
                let over_page = single
                    && this.split_area.is_some_and(|area| {
                        let gpui::Point { x, y } = event.event.position;
                        x >= area.origin.x && x <= area.right() && (y >= area.origin.y || !this.tabs_on_top())
                    });
                let drop = over_page.then(|| this.page_drop_at(&tab, event.event.position)).flatten();
                if this.page_drop != drop {
                    this.page_drop = drop;
                    this.update_page_aside();
                }
                cx.notify();
            }))
            .capture_any_mouse_down(cx.listener(|this, event: &gpui::MouseDownEvent, _, cx| {
                log::debug!("mouse down at {:?}", event.position);
                // Mouse-down can arrive before the popup's queued loss of focus.
                this.extension_mouse_down(event, cx);
                // The place pressed says who has the keyboard now.
                this.page_awaits_keyboard = false;
                // A press hides the tooltip and stops one about to show, as in AppKit: a button that opens a popover
                // otherwise left its tooltip, still waiting on the hover, over the popover and after it.
                crate::ui::tooltip::dismiss(this, cx);
            }))
            .capture_any_mouse_up(|event, _, _| log::debug!("mouse up at {:?}", event.position))
            .child(
                gpui::canvas(
                    |_, _, _| {},
                    |_, _, window, _| {
                        window.on_mouse_event(|event: &gpui::MouseExitEvent, phase, _, _| {
                            if phase == gpui::DispatchPhase::Bubble {
                                log::debug!("pointer left at {:?}", event.position);
                            }
                        });
                    },
                )
                .absolute(),
            )
            .children(self.render_strip(content_left, &sidebar_theme, window, cx))
            .when(sidebar_shown && library_shown > 0., |root| {
                // The sidebar keeps its place while it fades under the Library.
                root.child(
                    div()
                        .absolute()
                        .top(self.sidebar_top())
                        .bottom(px(0.))
                        .left(sidebar_left)
                        .opacity(library::sidebar_opacity_under_library(library_shown))
                        .child(sidebar.take().unwrap_or_else(|| div().into_any_element())),
                )
            })
            .when(sidebar_shown && library_shown == 0. && open_rail.is_none(), |root| {
                let sidebar = sidebar.take().unwrap_or_else(|| div().into_any_element());
                // The edge that resizes the sidebar: its inner 8 pt.
                let edge_left = if self.sidebar_on_right {
                    sidebar_left
                } else {
                    sidebar_left + self.sidebar_width - theme::SIDEBAR_OUTER_PADDING
                };
                let placed = div().absolute().top(self.sidebar_top()).bottom(px(0.)).left(sidebar_left).child(sidebar);
                root.child(placed).child(self.render_sidebar_edge(
                    edge_left,
                    theme::SIDEBAR_OUTER_PADDING,
                    theme::SIDEBAR_OUTER_PADDING / 2.,
                    (self.strip_height(), px(0.)),
                    &theme,
                    cx,
                ))
            })
            // The page color also fills the cutouts behind the rounded page corners.
            .when(self.shows_site_toolbar() && self.page_toolbar(), |root| {
                root.child(
                    div()
                        .absolute()
                        .left(content_left)
                        .top(page_color_top)
                        .w(content_width)
                        .h(self.page_top() - page_color_top + theme::CONTENT_RADIUS)
                        .when(!self.windows.fills_screen, |d| d.rounded_t(theme::CONTENT_RADIUS))
                        .bg(self.toolbar_color()),
                )
            })
            .child(
                // An expanded pane shows as a page alone, without its split bar.
                match split {
                    _ if self.space_draft.is_some() => {
                        window.set_titlebar_opaque_rect(None);
                        self.split_area = None;
                        self.place_devtools(None, false, window);
                        // On Windows and Linux the previous page could otherwise cover the theme preview.
                        for page in self.shown_page.iter().chain(self.pane_pages.iter()) {
                            if let Some(live) = self.tabs_by_page.get(page).and_then(|tab| self.pages.get(tab)) {
                                live.surface.hide();
                            }
                        }
                        // A draft shows the new Space's empty page, never the current tab or its overlays.
                        self.content_frame(content_left, content_width)
                            .child(self.content_backdrop(Some(theme.content_background)))
                            .into_any_element()
                    }
                    Some(group) => {
                        let height = window.viewport_size().height - self.page_top() - inset;
                        self.split_area = Some(gpui::Bounds::new(
                            point(content_left, self.page_top()),
                            gpui::size(content_width, height),
                        ));
                        // The pane bars take their own clicks: a press on one never drags the window, as the
                        // AppKit bars refuse to move it.
                        window.set_titlebar_opaque_rect(Some(gpui::Bounds::new(
                            point(content_left, self.page_top()),
                            gpui::size(content_width, px(split::PANE_BAR)),
                        )));
                        let controls_in_split = !sidebar_shown
                            && library_shown == 0.
                            && self.hover_sidebar.value() <= 0.
                            && self.hover_sidebar.target() == 0.
                            && !page_fullscreen
                            && !self.tabs_on_top();
                        let split = self.render_split(
                            &group,
                            &theme,
                            content_left,
                            content_width,
                            height,
                            controls_in_split,
                            window,
                            cx,
                        );
                        // A held divider follows the pointer anywhere in the window.
                        let browser = cx.entity().downgrade();
                        let dragging = self.split_divider.is_some() || self.pane_drag.is_some();
                        div()
                            .absolute()
                            .size_full()
                            .child(split)
                            .when(dragging, |area| {
                                area.child(
                                    gpui::canvas(
                                        |_, _, _| {},
                                        move |_, _, window, _| {
                                            let moved = browser.clone();
                                            window.on_mouse_event(move |event: &gpui::MouseMoveEvent, phase, _, cx| {
                                                if phase == gpui::DispatchPhase::Bubble {
                                                    moved
                                                        .update(cx, |this, cx| {
                                                            this.drag_split_divider(event.position, false, cx);
                                                            this.drag_split_pane(event.position, false, cx);
                                                        })
                                                        .ok();
                                                }
                                            });
                                            let up = browser.clone();
                                            window.on_mouse_event(move |event: &gpui::MouseUpEvent, phase, _, cx| {
                                                if phase == gpui::DispatchPhase::Bubble {
                                                    up.update(cx, |this, cx| {
                                                        this.drag_split_divider(event.position, true, cx);
                                                        this.drag_split_pane(event.position, true, cx);
                                                    })
                                                    .ok();
                                                }
                                            });
                                        },
                                    )
                                    .absolute()
                                    .size_full(),
                                )
                            })
                            .into_any_element()
                    }
                    None => {
                        window.set_titlebar_opaque_rect(self.bars.developer.then(|| {
                            gpui::Bounds::new(
                                point(content_left, self.page_top() - px(developer_toolbar::HEIGHT)),
                                gpui::size(content_width, px(developer_toolbar::HEIGHT)),
                            )
                        }));
                        let height = window.viewport_size().height - self.page_top() - inset;
                        self.split_area = Some(gpui::Bounds::new(
                            point(content_left, self.page_top()),
                            gpui::size(content_width, height),
                        ));
                        let window_height = window.viewport_size().height;
                        self.place_devtools(
                            (!page_fullscreen).then(|| {
                                gpui::Bounds::new(
                                    point(content_left, self.page_top()),
                                    gpui::size(content_width, window_height - self.page_top() - self.content_edge()),
                                )
                            }),
                            !self.windows.fills_screen,
                            window,
                        );
                        self.render_content(
                            &theme,
                            corners,
                            cover_corners,
                            erases_corners,
                            content_left,
                            content_width,
                            window_height,
                            cx,
                        )
                        .into_any_element()
                    }
                },
            )
            // Windows and Linux: the docked Developer Tools' handles, on the window beside their windows.
            .map(|root| {
                #[cfg(not(target_os = "macos"))]
                let root = root.children(self.render_devtools_handles(cx));
                root
            })
            // An extension's side panel beside the page's frame.
            .children({
                if page_fullscreen {
                    None
                } else {
                    self.render_side_panel(
                        if self.sidebar_on_right { content_left } else { content_left + content_width },
                        window.viewport_size().height - self.content_edge(),
                        if self.sidebar_on_right { [corners[0], corners[3]] } else { [corners[1], corners[2]] },
                        &theme,
                        window,
                        cx,
                    )
                }
            })
            // The site toolbar and the bookmarks bar over the page, along its frame.
            .children(self.render_site_toolbar(content_left, content_width, &theme, window, cx))
            .children({
                let theme = if self.toolbar_leads() { self.page_bar_theme() } else { theme };
                self.render_bookmarks_bar(content_left, content_width, &theme, window, cx)
            })
            .when(self.bars.developer, |root| {
                let Some(tab) = self.session.shown_tab() else { return root };
                let height = px(developer_toolbar::HEIGHT);
                let frame =
                    gpui::Bounds::new(point(content_left, self.page_top() - height), gpui::size(content_width, height));
                root.child(self.render_developer_bar(tab.id(), frame, None, window, cx))
            })
            // The chat panel on the window's edge across from the sidebar.
            .children(if page_fullscreen {
                None
            } else {
                // Spaces that take the window move it off with the page.
                let away = self.library_page_away(window_width, sidebar_content_left, library_shown);
                self.render_chat_panel(&theme, &sidebar_theme, selected_theme, away, window, cx)
            })
            .children(self.render_top_tabs(&sidebar_theme, window, cx))
            // Over the tabs' bar, which fills the strip and would take their presses.
            .children(strip_buttons)
            .children(self.render_toolbar_palette(&theme, window, cx))
            .children(self.render_bookmark_panels(&theme, window, cx))
            .children(self.render_page_drop(cx))
            .children(self.render_toolbar_page_drop(page_frame, cx))
            .child(self.render_tab_drag_watch(cx))
            .children(self.hover_rest_watch(cx))
            .child(self.pointer_watch(cx))
            .children(library_panel)
            .children(hover_sidebar)
            .children(pinned)
            .children(open_rail)
            .children(buttons_over_rail)
            .children({
                // With tabs along the top, at the shown one. Else over the address where the toolbar shows one, or over
                // the page beside the panels, at the place the sidebar leaves it.
                let (tab, tab_top) = self.loading_place(loading_indicator::HEIGHT).unzip();
                let address = self.toolbar_item_bounds("address").filter(|frame| frame.size.width > px(0.));
                let center = address.map_or_else(
                    || {
                        let room = self.sidebar_room();
                        let leading = room + (inset - room) * self.sidebar_hidden.target();
                        let width = window_width - leading - inset;
                        let left = self.from_sidebar_edge(leading, width, window_width);
                        let (left, width) = self.beside_panels(left, width, chat + panel);
                        left + width / 2.
                    },
                    |frame| frame.center().x,
                );
                let center = tab.flatten().unwrap_or(center);
                // In the window's strip, along the page under it.
                let top = tab_top.unwrap_or(if self.has_strip() {
                    self.strip_height() - px(loading_indicator::HEIGHT + 1.)
                } else {
                    px(loading_indicator::TOP)
                });
                self.loading_indicator.render(center, top, indicator_color, window)
            })
            .children({
                // A divider, focus change or overlay can move, hide or reveal a pending prompt.
                self.sync_permission_prompt(window, cx);
                self.watch_exit_escape(window, cx);
                self.permissions.open.as_ref().filter(|open| open.popup.is_none()).map(|open| {
                    let position = open.origin + point(permission_prompt::INSET, permission_prompt::INSET);
                    deferred(anchored().position(position).snap_to_window().child(open.view.clone())).with_priority(1)
                })
            })
            .children(self.downloads_tray.as_ref().filter(|open| open.popup.is_none()).map(|open| {
                let (x, y) = self.downloads_origin(open.view.read(cx).height(), window);
                let browser = cx.entity().downgrade();
                deferred(
                    anchored().position(point(x, y)).child(
                        div()
                            .on_mouse_down_out(move |_, _, cx| {
                                browser.update(cx, |this, cx| this.close_downloads(cx)).ok();
                            })
                            .child(open.view.clone()),
                    ),
                )
                .with_priority(1)
            }))
            .children(form_overlay.map(|prompt| {
                let x = content_left + content_width - password_prompt::INSET - password_prompt::WIDTH;
                let y = self.page_top() + password_prompt::INSET;
                deferred(anchored().position(point(x, y)).child(prompt)).with_priority(1)
            }))
            .children(self.password_prompt.as_ref().filter(|open| open.popup.is_none()).map(|open| {
                // Over the page's top trailing corner, 12 pt in, as AppKit's prompt sits.
                let x = content_left + content_width - password_prompt::INSET - password_prompt::WIDTH;
                let y = self.page_top() + password_prompt::INSET;
                deferred(anchored().position(point(x, y)).child(open.view.clone())).with_priority(1)
            }))
            .children(save_warning)
            .children(self.render_agent_presence(content_left, content_width, window, cx))
            .children(self.render_page_note(content_left, content_width, window, cx))
            .children(self.render_portrait(window, cx))
            .children(self.render_plugin_toast(window, cx))
            .children(self.find_bar.as_ref().filter(|(_, _, popup)| popup.is_none()).map(|(bar, ..)| {
                // 10 pt inside the page's top trailing corner.
                let x = content_left + content_width - find_bar::INSET - find_bar::WIDTH;
                let y = self.page_top() + find_bar::INSET;
                deferred(anchored().position(point(x, y)).child(bar.clone())).with_priority(1)
            }))
            .children(self.render_link_status(content_left, content_width, window))
            .children(self.render_download_flight(&theme, window, cx))
            .children(self.render_max_overlays(content_left, content_width, window, cx))
            .children(command_bar)
            .children(tab_switcher)
            // The page takes the mouse wherever it shows, so a resize follows the pointer with an
            // element in front of it.
            .when(self.resizing_sidebar, |root| {
                root.child(
                    div()
                        .id("sidebar-resize")
                        .absolute()
                        .inset_0()
                        .occlude()
                        .cursor_col_resize()
                        .on_mouse_move(cx.listener(|this, event: &MouseMoveEvent, window, cx| {
                            // The edge follows the pointer from where its handle was taken, which lies beside it.
                            let Some((grab, width)) = this.resize_grab else { return };
                            let moved = event.position.x - grab;
                            let x = width + if this.sidebar_on_right { -moved } else { moved };
                            if this.drag_sidebar_edge(x) {
                                // Dragged far enough in, the sidebar hides.
                                this.resizing_sidebar = false;
                                if this.sidebar_visible {
                                    this.toggle_sidebar(&ToggleSidebar, window, cx);
                                    this.show_action_note(
                                        crate::ui::settings::shortcuts::command_label("toggleSidebar")
                                            .map(|keys| crate::ui::settings::tf("browser.toast.sidebar_tip", &[&keys]))
                                            .unwrap_or_else(|| crate::ui::settings::t("browser.toast.sidebar_hidden")),
                                        crate::ui::settings::t("browser.menu.show_sidebar"),
                                        page_note::NoteAction::ShowSidebar,
                                        cx,
                                    );
                                }
                            }
                            cx.notify();
                        }))
                        .on_mouse_up(
                            MouseButton::Left,
                            cx.listener(|this, event: &gpui::MouseUpEvent, window, cx| {
                                this.resizing_sidebar = false;
                                let x = event.position.x;
                                let x = if this.sidebar_on_right { window.viewport_size().width - x } else { x };
                                this.end_sidebar_drag(x < this.sidebar_width);
                                cx.notify();
                            }),
                        ),
                )
            });
        self.follow_peek(window, cx);
        #[cfg(target_os = "macos")]
        self.present_closing_peek(window, cx);
        root
    }
}

/// AppKit tracks the pointer in its own loop while a menu or popover is up. Once the owner has the keys
/// again, hit-test the live pointer, even if the page took the last move or a click ended tracking.
#[cfg(target_os = "macos")]
pub(crate) fn resume_hover(window: &Window) {
    window.on_next_frame(|window, cx| {
        if !window.is_window_active() || window.last_input_was_keyboard() || cx.has_active_drag() {
            return;
        }
        let (x, y) = openarc_native::pip::mouse_location();
        let position = screen_frames::local_point(window, point(px(x as f32), px(y as f32)), cx);
        let moved = MouseMoveEvent { position, pressed_button: None, modifiers: window.modifiers() };
        window.dispatch_event(gpui::PlatformInput::MouseMove(moved), cx);
    });
}

/// Gives a window the keys back once the update that runs now has ended. A window cannot be reached through its handle
/// while it is being updated, so an activation asked for from inside its own update (a click, a menu's answer) would
/// be lost, and the window would stay without the keys once the popover that had them goes.
pub(crate) fn activate_after_update(window: gpui::AnyWindowHandle, cx: &mut App) {
    cx.defer(move |cx| {
        window
            .update(cx, |_, window, _| {
                window.activate_window();
                #[cfg(target_os = "macos")]
                resume_hover(window);
            })
            .ok();
    });
}

/// Round only the outer corners of the page, keeping joins with a toolbar or docked tools square.
fn frame_corners(
    beside: Option<gpui::Bounds<Pixels>>,
    width: Pixels,
    height: Pixels,
    joined: bool,
) -> gpui::Corners<Pixels> {
    let radius = theme::CONTENT_RADIUS;
    let page = beside.unwrap_or_else(|| gpui::Bounds::new(point(px(0.), px(0.)), gpui::size(width, height)));
    let near = |a: Pixels, b: Pixels| (a - b).abs() < px(0.5);
    let corner = |x: Pixels, y: Pixels, frame_x: Pixels, frame_y: Pixels| {
        if near(x, frame_x) && near(y, frame_y) { radius } else { px(0.) }
    };
    gpui::Corners {
        top_left: if joined { px(0.) } else { corner(page.left(), page.top(), px(0.), px(0.)) },
        top_right: if joined { px(0.) } else { corner(page.right(), page.top(), width, px(0.)) },
        bottom_right: corner(page.right(), page.bottom(), width, height),
        bottom_left: corner(page.left(), page.bottom(), px(0.), height),
    }
}

#[test]
fn joining_a_toolbar_only_squares_the_top_of_the_page() {
    let radius = theme::CONTENT_RADIUS;
    let page = |joined| frame_corners(None, px(602.), px(418.), joined);
    assert_eq!(page(false), gpui::Corners::all(radius));
    assert_eq!(page(true), gpui::Corners { top_left: px(0.), top_right: px(0.), ..page(false) });
}

/// What covers the corners of what GPUI draws in the page's frame: the window's background color there, or over a
/// background that shows through (`erases`: the Mac's material, Mica, a compositor's blur) the corners something
/// reaches (`reached`, as an Easel tells; all four without it) have what was drawn outside them taken away
/// ([`Window::erase_outside_corners`]) and what the window itself paints there laid again (`backgrounds`); the others
/// are the frame's own rounded fill.
fn frame_corners_cover(
    backgrounds: [gpui::Rgba; 4],
    erases: bool,
    reached: Option<Rc<std::cell::Cell<[bool; 4]>>>,
) -> AnyElement {
    if !erases {
        return rounded_corners(backgrounds).into_any_element();
    }
    gpui::canvas(
        |_, _, _| {},
        move |bounds, _, window, _| {
            let reached = reached.as_ref().map_or([true; 4], |reached| reached.get());
            let radius = |corner: usize| if reached[corner] { theme::CONTENT_RADIUS } else { px(0.) };
            window.erase_outside_corners(
                bounds,
                gpui::Corners {
                    top_left: radius(0),
                    top_right: radius(1),
                    bottom_right: radius(2),
                    bottom_left: radius(3),
                },
            );
            let mut index = 0;
            paint_corner_paths(
                bounds,
                backgrounds.map(|background| {
                    index += 1;
                    reached[index - 1].then_some(background)
                }),
                window,
            );
        },
    )
    .absolute()
    .inset_0()
    .into_any_element()
}

/// Paints each corner outside the page frame's rounded corner of `bounds` in its color, where it has one.
fn paint_corner_paths(bounds: gpui::Bounds<Pixels>, backgrounds: [Option<gpui::Rgba>; 4], window: &mut Window) {
    let radius = theme::CONTENT_RADIUS;
    // A cubic curve this far along the tangents draws a quarter circle closely.
    let handle = radius * 0.4477;
    let corners = [
        (bounds.origin, (1., 1.)),
        (point(bounds.right(), bounds.top()), (-1., 1.)),
        (point(bounds.right(), bounds.bottom()), (-1., -1.)),
        (point(bounds.left(), bounds.bottom()), (1., -1.)),
    ];
    for ((corner, direction), background) in corners.into_iter().zip(backgrounds) {
        let Some(background) = background else { continue };
        let along = |x: Pixels, y: Pixels| point(corner.x + x * direction.0, corner.y + y * direction.1);
        let mut path = gpui::PathBuilder::fill();
        path.move_to(corner);
        path.line_to(along(radius, px(0.)));
        path.cubic_bezier_to(along(px(0.), radius), along(handle, px(0.)), along(px(0.), handle));
        path.close();
        if let Ok(path) = path.build() {
            window.paint_path(path, background);
        }
    }
}

/// Covers the corners of the page area with the window's background, so the page, which the platform
/// composites as a plain rectangle, shows with rounded corners. GPUI paints it after the page, over it.
pub(crate) fn rounded_corners(backgrounds: [gpui::Rgba; 4]) -> impl IntoElement {
    gpui::canvas(|_, _, _| {}, move |bounds, _, window, _| paint_corner_paths(bounds, backgrounds.map(Some), window))
        .absolute()
        .inset_0()
}

#[cfg(test)]
mod split_visibility_tests {
    use super::{command_bar_needs_popup, defer_page_show, page_visibility_changes};

    #[test]
    fn linux_keeps_the_first_field_in_its_owner_until_a_native_page_appears() {
        assert!(!command_bar_needs_popup(true, true, false));
        assert!(command_bar_needs_popup(true, true, true));
        assert!(command_bar_needs_popup(true, false, false));
        assert!(!command_bar_needs_popup(false, false, true));
        // A Wayland page is composited in GPUI, including after the first navigation.
        assert!(!command_bar_needs_popup(false, true, false));
        assert!(!command_bar_needs_popup(false, true, true));
    }

    #[test]
    fn a_windows_command_popup_keeps_focus_while_new_chromium_panes_are_attached() {
        assert!(defer_page_show(true, "chrome", true));
        assert!(!defer_page_show(true, "chrome", false));
        assert!(!defer_page_show(true, "webkit", true));
        assert!(!defer_page_show(false, "chrome", true));
        // Neither pane is stranded hidden. The focused page is revealed last.
        assert_eq!(page_visibility_changes(None, &[], Some(1), &[2]).collect::<Vec<_>>(), [(2, false), (1, false)]);
    }

    #[test]
    fn moving_focus_inside_a_split_does_not_hide_or_reactivate_either_page() {
        assert!(page_visibility_changes(Some(1), &[2], Some(2), &[1]).next().is_none());
        assert!(page_visibility_changes(Some(1), &[2], Some(1), &[2]).next().is_none());
    }

    #[test]
    fn opening_expanding_and_leaving_split_only_change_affected_pages() {
        assert_eq!(page_visibility_changes(Some(1), &[], Some(2), &[1]).collect::<Vec<_>>(), [(2, false)]);
        assert_eq!(page_visibility_changes(Some(2), &[1], Some(1), &[]).collect::<Vec<_>>(), [(2, true)]);
        assert_eq!(page_visibility_changes(Some(2), &[1], None, &[]).collect::<Vec<_>>(), [(2, true), (1, true)]);
        assert_eq!(
            page_visibility_changes(Some(3), &[], Some(2), &[1]).collect::<Vec<_>>(),
            [(3, true), (1, false), (2, false)]
        );
    }
}

#[test]
fn repeated_address_events_do_not_restore_a_deleted_visit() {
    let mut history = PageHistory::default();
    let url = "https://example.test/page";
    assert!(history.visit(url, false));
    assert!(!history.visit(url, false));
    assert!(!history.visit("about:blank", false));
    assert!(history.visit(url, false));
}

#[test]
fn a_provisional_chromium_blank_is_not_a_second_visit() {
    let mut history = PageHistory::default();
    let url = "https://example.test/page";
    assert!(history.visit(url, true));
    assert!(!history.visit("about:blank", true));
    assert!(!history.visit(url, true));
    history.finish();
    assert!(!history.visit(url, false));

    // A blank document that actually finishes loading breaks the sequence.
    assert!(!history.visit("about:blank", true));
    history.finish();
    assert!(history.visit(url, true));
    assert!(!history.visit("openarc://history/", true));
    assert!(history.visit(url, true));
}

#[cfg(test)]
mod archive_note_tests {
    use super::archive_note;
    use crate::session::{ARCHIVE_TAB, CLEAR};

    #[test]
    fn one_archived_tab_is_quiet_and_clear_always_answers() {
        assert_eq!([0, 1, 2].map(|count| archive_note(ARCHIVE_TAB, count)), [None, None, Some("browser.toast.archived")]);
        let cleared = Some("browser.toast.cleared_tabs");
        assert_eq!([0, 1, 2].map(|count| archive_note(CLEAR, count)), [None, cleared, cleared]);
    }
}

#[cfg(test)]
mod password_form_tests {
    use super::password_form_left;

    #[test]
    fn a_form_is_offered_only_on_the_page_that_has_it() {
        let login = "https://site.example/login";
        let next = "https://site.example/home";
        assert!(!password_form_left("", login, Some(login), Some(login)));
        assert!(!password_form_left("", login, Some(login), Some("https://site.example/login?step=1#form")));
        assert!(password_form_left("", login, Some(login), Some(next)));
        // Reported once the page has left it.
        assert!(password_form_left("", login, Some(next), Some(next)));
        // Another site's sign-in in a frame.
        let framed = "https://accounts.example/";
        assert!(!password_form_left("frame", framed, Some(login), Some(login)));
        assert!(password_form_left("frame", framed, Some(login), Some(next)));
        // A page of no tab.
        assert!(!password_form_left("", login, None, None));
    }
}

#[cfg(test)]
mod security_tests {
    use super::record_security;
    use openarc_core::web::security::{ENGINE_SECURITY_DANGEROUS, ENGINE_SECURITY_SECURE};

    #[test]
    fn a_late_security_report_cannot_replace_the_warning_for_another_address() {
        let old = "https://site.example/original";
        let current = "https://site.example/away";
        let mut stored = None;
        assert!(record_security(&mut stored, current, current.into(), Some(ENGINE_SECURITY_DANGEROUS)));
        for level in [Some(ENGINE_SECURITY_SECURE), None] {
            assert!(!record_security(&mut stored, current, old.into(), level));
            assert_eq!(stored, Some((current.into(), ENGINE_SECURITY_DANGEROUS)));
        }
        assert!(record_security(&mut stored, current, current.into(), None));
        assert_eq!(stored, None);
    }
}

#[cfg(test)]
mod copy_shortcut_tests {
    use super::*;

    #[cfg(target_os = "macos")]
    #[test]
    fn split_and_capture_actions_have_priority_in_the_browser_keymap() {
        let mut bindings = key_bindings("cmd");
        bindings.extend(crate::ui::app_menu::key_bindings("cmd"));
        let map = gpui::Keymap::new(bindings);
        let stack = [gpui::KeyContext::parse("BrowserWindow").unwrap()];
        for (shortcut, action) in [
            ("ctrl-shift-=", &AddSplitView as &dyn gpui::Action),
            ("ctrl-shift--", &CloseSplitPane),
            ("cmd-shift-2", &CaptureArea),
            ("ctrl-shift-2", &FocusSplitPane::Index(1)),
        ] {
            let (matches, _) = map.bindings_for_input(&[gpui::Keystroke::parse(shortcut).unwrap()], &stack);
            assert!(matches.first().is_some_and(|binding| binding.action().partial_eq(action)), "{shortcut}");
        }
    }

    #[test]
    fn engine_shortcuts_include_plain_and_markdown_links() {
        for primary in ["cmd", "ctrl"] {
            let bindings = key_bindings(primary);
            for (action, alt) in [(&CopyUrl as &dyn gpui::Action, false), (&CopyUrlAsMarkdown, true)] {
                let binding = bindings.iter().find(|b| b.action().partial_eq(action)).unwrap();
                assert!(binding.predicate().is_none());
                let [key] = binding.keystrokes() else { panic!("expected one keystroke") };
                let key = key.inner();
                assert_eq!(key.key, "c");
                assert!(key.modifiers.shift);
                assert_eq!(key.modifiers.alt, alt);
                assert_eq!(key.modifiers.platform, primary == "cmd");
                assert_eq!(key.modifiers.control, primary == "ctrl");
            }
        }
    }
}
